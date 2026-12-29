// SPDX-License-Identifier: GPL-3.0-or-later

//! Named Pipes (spec `hotfolder` 10.1): a DACL for system, administrators and the owner, the
//! first instance exclusive (no foreign pipe of the same name), no remote clients. A fresh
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
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};

use super::{Access, Address};

/// System, administrators, owner (spec 10.1).
const SDDL: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)";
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
    waiting: Option<File>,
}

#[allow(unsafe_code, reason = "the Win32 calls that create a pipe instance")]
fn create(name: &[u16], first: bool) -> io::Result<File> {
    let sddl = wide(OsStr::new(SDDL));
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
            None => create(&self.name, false)?,
        };
        let connected = wait_for_client(&pipe);
        match create(&self.name, false) {
            Ok(next) => self.waiting = Some(next),
            Err(e) => tracing::warn!("ipc: next pipe instance: {e}"),
        }
        connected.map(|()| Stream(pipe))
    }
}

/// Creates the first instance of the pipe.
pub(super) fn bind(address: &Address, access: Access) -> io::Result<Listener> {
    // The operators group of `Access::Service` comes with the Windows service (M12d3).
    let _ = access;
    let name = wide(address.path().as_os_str());
    let first = create(&name, true)?;
    Ok(Listener {
        name,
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
            .read(true)
            .write(true)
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
