// SPDX-License-Identifier: GPL-3.0-or-later

//! Named Pipes (spec `hotfolder` 10.1): a DACL for system, administrators and the owner (for
//! the service also the operators group), the first instance exclusive (no foreign pipe of the same name), no remote clients. A fresh
//! instance always waits, so the name never falls free while the server runs.

use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE,
    LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    LookupAccountNameW, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, SID_NAME_USE,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_GENERIC_READ, FILE_WRITE_DATA, PIPE_ACCESS_DUPLEX,
    SECURITY_IDENTIFICATION,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};

use super::{Access, Address};

/// System, administrators, owner (spec 10.1).
const SDDL: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)";

/// The local group whose members may connect to the service (spec 9.2); the Windows service
/// creates it when it is installed.
pub const OPERATORS_GROUP: &str = "Spork Imposer Operators";

/// The SID of an account or group in SDDL form (`S-1-…`); `None` if the name is unknown.
#[allow(unsafe_code, reason = "LookupAccountNameW and ConvertSidToStringSidW")]
#[must_use]
pub fn account_sid(name: &str) -> Option<String> {
    let name = wide(OsStr::new(name));
    let mut sid_len = 0u32;
    let mut domain_len = 0u32;
    let mut kind: SID_NAME_USE = 0;
    // SAFETY: a size query; null buffers with zero lengths are allowed.
    unsafe {
        LookupAccountNameW(
            ptr::null(),
            name.as_ptr(),
            ptr::null_mut(),
            &mut sid_len,
            ptr::null_mut(),
            &mut domain_len,
            &mut kind,
        );
    }
    if sid_len == 0 {
        return None;
    }
    let mut sid = vec![0u8; sid_len as usize];
    let mut domain = vec![0u16; domain_len as usize];
    // SAFETY: the buffers have the sizes the first call asked for.
    let found = unsafe {
        LookupAccountNameW(
            ptr::null(),
            name.as_ptr(),
            sid.as_mut_ptr().cast(),
            &mut sid_len,
            domain.as_mut_ptr(),
            &mut domain_len,
            &mut kind,
        )
    };
    if found == 0 {
        return None;
    }
    let mut text: *mut u16 = ptr::null_mut();
    // SAFETY: `sid` holds a valid SID; the string is freed below.
    if unsafe { ConvertSidToStringSidW(sid.as_mut_ptr().cast::<std::ffi::c_void>(), &mut text) }
        == 0
    {
        return None;
    }
    // SAFETY: a NUL-terminated wide string allocated by ConvertSidToStringSidW.
    let result = unsafe {
        let len = (0..).take_while(|&i| *text.add(i) != 0).count();
        let value = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        value
    };
    Some(result)
}

/// What a client asks for and what the operators get: read and write the stream, but not
/// `FILE_CREATE_PIPE_INSTANCE` (part of generic write), which would let them serve the
/// service's name themselves.
const CLIENT_ACCESS: u32 = FILE_GENERIC_READ | FILE_WRITE_DATA;

/// The DACL of the pipe: for the service also the operators group, if it exists.
fn sddl(access: Access) -> String {
    match access {
        Access::Service => match account_sid(OPERATORS_GROUP) {
            Some(sid) => operators_sddl(&sid),
            None => SDDL.to_owned(),
        },
        Access::User => SDDL.to_owned(),
    }
}

fn operators_sddl(sid: &str) -> String {
    format!("{SDDL}(A;;{CLIENT_ACCESS:#x};;;{sid})")
}
const BUFFER: u32 = 64 * 1024;

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(std::iter::once(0)).collect()
}

/// A connected pipe instance.
pub(super) struct Stream(File);

impl Stream {
    /// Reading and writing halves (two handles of the same instance; the protocol never reads
    /// and writes at the same time on one connection).
    pub(super) fn split(self) -> io::Result<(Box<dyn Read + Send>, Box<dyn Write + Send>)> {
        let read = self.0.try_clone()?;
        Ok((Box::new(read), Box::new(self.0)))
    }
}

/// The pipe name with the instance that waits for the next client.
pub(super) struct Listener {
    name: Vec<u16>,
    sddl: String,
    waiting: Option<File>,
}

#[allow(unsafe_code, reason = "the Win32 calls that create a pipe instance")]
fn create(name: &[u16], sddl: &str, first: bool) -> io::Result<File> {
    let sddl = wide(OsStr::new(sddl));
    let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: `sddl` is a NUL-terminated wide string; the descriptor is freed below.
    let converted = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            ptr::null_mut(),
        )
    };
    if converted == 0 {
        return Err(io::Error::last_os_error());
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(u32::MAX),
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let mut open_mode = PIPE_ACCESS_DUPLEX;
    if first {
        open_mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    // SAFETY: `name` is NUL-terminated, `attributes` lives across the call.
    let handle: HANDLE = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            open_mode,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            BUFFER,
            BUFFER,
            0,
            &attributes,
        )
    };
    let error = io::Error::last_os_error();
    // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW above.
    unsafe { LocalFree(descriptor) };
    if handle == INVALID_HANDLE_VALUE {
        let taken = [ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY]
            .iter()
            .any(|code| error.raw_os_error() == i32::try_from(*code).ok());
        if first && taken {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                format!(
                    "{}: another process holds the pipe",
                    String::from_utf16_lossy(&name[..name.len() - 1])
                ),
            ));
        }
        return Err(error);
    }
    // SAFETY: a valid handle that nothing else owns.
    Ok(File::from(unsafe { OwnedHandle::from_raw_handle(handle) }))
}

#[allow(unsafe_code, reason = "ConnectNamedPipe waits for a client")]
fn wait_for_client(pipe: &File) -> io::Result<()> {
    // SAFETY: the handle of `pipe` is valid while `pipe` lives; synchronous call.
    let connected = unsafe { ConnectNamedPipe(pipe.as_raw_handle() as HANDLE, ptr::null_mut()) };
    if connected != 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == i32::try_from(ERROR_PIPE_CONNECTED).ok() {
        Ok(())
    } else {
        Err(error)
    }
}

impl Listener {
    /// Waits for the next client; a new instance waits before this one is handed out.
    pub(super) fn accept(&mut self) -> io::Result<Stream> {
        let pipe = match self.waiting.take() {
            Some(pipe) => pipe,
            None => create(&self.name, &self.sddl, false)?,
        };
        let connected = wait_for_client(&pipe);
        match create(&self.name, &self.sddl, false) {
            Ok(next) => self.waiting = Some(next),
            Err(e) => tracing::warn!("ipc: next pipe instance: {e}"),
        }
        connected.map(|()| Stream(pipe))
    }
}

/// Creates the first instance of the pipe.
pub(super) fn bind(address: &Address, access: Access) -> io::Result<Listener> {
    let name = wide(address.path().as_os_str());
    let sddl = sddl(access);
    let first = create(&name, &sddl, true)?;
    Ok(Listener {
        name,
        sddl,
        waiting: Some(first),
    })
}

/// Connects to the service; waits a moment while every instance is busy. The service may
/// only identify the client, not act as it.
pub(super) fn connect(address: &Address) -> io::Result<Stream> {
    let busy = i32::try_from(ERROR_PIPE_BUSY).ok();
    let mut attempts = 0;
    loop {
        match OpenOptions::new()
            .access_mode(CLIENT_ACCESS)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(address.path())
        {
            Ok(file) => return Ok(Stream(file)),
            Err(e) if e.raw_os_error() == busy && attempts < 40 => {
                attempts += 1;
                thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e),
        }
    }
}

/// Nothing to remove: the pipe goes with its last handle.
pub(super) fn remove(address: &Address) {
    let _ = address;
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Storage::FileSystem::FILE_CREATE_PIPE_INSTANCE;

    #[test]
    fn operators_may_use_the_pipe_but_not_serve_its_name() {
        assert_eq!(CLIENT_ACCESS & FILE_CREATE_PIPE_INSTANCE, 0);
        let sddl = operators_sddl("S-1-5-21-1-2-3-1001");
        assert!(
            sddl.ends_with("(A;;0x12008b;;;S-1-5-21-1-2-3-1001)"),
            "{sddl}"
        );
        assert!(!sddl.contains("GW"), "{sddl}");
    }
}
