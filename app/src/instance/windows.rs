// SPDX-License-Identifier: GPL-3.0-or-later

//! The channel on Windows: a named pipe only the user can open, from this computer only.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr;
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    EqualSid, GetTokenInformation, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, TOKEN_QUERY,
    TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION, WriteFile,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeServerProcessId,
    PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES,
    PIPE_WAIT, PeekNamedPipe,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};

use super::{Deliver, Sent, Start, WAIT, answer, message, reply};

/// How often a waiting side looks again.
const PAUSE: Duration = Duration::from_millis(10);

fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    text.encode_wide().chain(Some(0)).collect()
}

/// A `TOKEN_USER` with the SID behind it; `u64` for the alignment of its pointer.
struct User([u64; 32]);

impl User {
    /// The SID, which points into this buffer.
    #[allow(unsafe_code, reason = "reading the TOKEN_USER the system wrote")]
    fn sid(&self) -> PSID {
        // SAFETY: `user_of` only returns a buffer that the system filled with a TOKEN_USER.
        unsafe { (*self.0.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    }
}

/// The user `process` runs as; `None` when the system does not say.
#[allow(
    unsafe_code,
    reason = "the Win32 calls that name the user of a process"
)]
fn user_of(process: HANDLE) -> Option<Box<User>> {
    let mut token: HANDLE = ptr::null_mut();
    // SAFETY: `token` receives a handle that `OwnedHandle` closes.
    let token = unsafe {
        if OpenProcessToken(process, TOKEN_QUERY, &raw mut token) == 0 {
            return None;
        }
        OwnedHandle::from_raw_handle(token)
    };
    let mut user = Box::new(User([0; 32]));
    let mut length = 0;
    // SAFETY: the buffer is writable for the size that is passed.
    let read = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            user.0.as_mut_ptr().cast(),
            size_of_val(&user.0) as u32,
            &raw mut length,
        )
    };
    (read != 0).then_some(user)
}

#[allow(unsafe_code, reason = "the pseudo handle of this process")]
fn current_user() -> Option<Box<User>> {
    // SAFETY: the pseudo handle needs no closing.
    user_of(unsafe { GetCurrentProcess() })
}

/// The SID of the user of this process as text.
#[allow(unsafe_code, reason = "ConvertSidToStringSidW")]
pub(super) fn user_sid() -> Option<String> {
    let user = current_user()?;
    let mut text: *mut u16 = ptr::null_mut();
    // SAFETY: the SID lives in `user`; `text` is a NUL-terminated string that is freed with
    // `LocalFree`.
    unsafe {
        if ConvertSidToStringSidW(user.sid(), &raw mut text) == 0 {
            return None;
        }
        let mut length = 0;
        while *text.add(length) != 0 {
            length += 1;
        }
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        Some(sid)
    }
}

/// Whether the process `id` runs as the user of this process. Everything that fails says no.
#[allow(unsafe_code, reason = "OpenProcess and EqualSid")]
fn runs_as_current_user(id: u32) -> bool {
    // SAFETY: only asks for a handle, which `OwnedHandle` closes.
    let process = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return false;
        }
        OwnedHandle::from_raw_handle(process)
    };
    let (Some(theirs), Some(own)) = (user_of(process.as_raw_handle()), current_user()) else {
        return false;
    };
    // SAFETY: both SIDs live in their buffers for the call.
    unsafe { EqualSid(theirs.sid(), own.sid()) != 0 }
}

/// Whether the other end of the client handle `pipe` belongs to this user: the name of a pipe
/// can be taken by anyone who is first.
#[allow(unsafe_code, reason = "GetNamedPipeServerProcessId")]
fn served_by_current_user(pipe: HANDLE) -> bool {
    let mut id = 0;
    // SAFETY: a valid pipe handle; only the number is written.
    let known = unsafe { GetNamedPipeServerProcessId(pipe, &raw mut id) != 0 };
    known && runs_as_current_user(id)
}

pub(super) fn start(name: &Path, message: &[u8], deliver: Deliver) -> Start {
    if let Some(done) = send(name, message).start() {
        return done;
    }
    match listen(name, deliver) {
        Ok(()) => Start::Listening,
        // Another instance made the pipe in between.
        Err(error) => send(name, message)
            .start()
            .unwrap_or(Start::Alone(Some(error.to_string()))),
    }
}

/// `None` when nobody answers.
fn send(name: &Path, message: &[u8]) -> Sent {
    let deadline = Instant::now() + WAIT;
    let mut pipe: File = loop {
        let opened = OpenOptions::new()
            .read(true)
            .write(true)
            // The other side may learn who we are, not act as us.
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(name);
        match opened {
            Ok(pipe) => break pipe,
            Err(e)
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32)
                    && Instant::now() < deadline =>
            {
                thread::sleep(PAUSE);
            }
            Err(_) => return Sent::Nobody,
        }
    };
    if !served_by_current_user(pipe.as_raw_handle()) {
        // Nothing is sent. This runs before the log is open, so stderr says it too.
        let warning = "the pipe of the first instance does not belong to this user";
        tracing::warn!("{warning}");
        eprintln!("{warning}");
        return Sent::Nobody;
    }
    // Writing blocks only while the other side does not read; it is read within its own wait.
    let _ = pipe.write_all(message);
    reply(message, receive(pipe.as_raw_handle(), 64))
}

/// How many bytes can be read without blocking; `None` when the other side is gone.
#[allow(unsafe_code, reason = "PeekNamedPipe")]
fn available(pipe: HANDLE) -> Option<u32> {
    let mut count = 0;
    // SAFETY: a valid pipe handle; only the count is asked for.
    let ok = unsafe {
        PeekNamedPipe(
            pipe,
            ptr::null_mut(),
            0,
            ptr::null_mut(),
            &raw mut count,
            ptr::null_mut(),
        )
    };
    (ok != 0).then_some(count)
}

/// Reads up to a newline or more than `limit` bytes, at most [`WAIT`].
#[allow(unsafe_code, reason = "ReadFile")]
fn receive(pipe: HANDLE, limit: usize) -> Option<Vec<u8>> {
    let deadline = Instant::now() + WAIT;
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 4096];
    while bytes.len() <= limit && !bytes.ends_with(b"\n") {
        if Instant::now() >= deadline {
            return None;
        }
        let Some(count) = available(pipe) else {
            break;
        };
        if count == 0 {
            thread::sleep(PAUSE);
            continue;
        }
        let mut read = 0;
        // SAFETY: the chunk is writable for the length that is passed; the call does not
        // block, because bytes are there.
        let ok = unsafe {
            ReadFile(
                pipe,
                chunk.as_mut_ptr(),
                chunk.len() as u32,
                &raw mut read,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..read as usize]);
    }
    Some(bytes)
}

/// One instance of the pipe, which the user alone may open.
#[allow(unsafe_code, reason = "CreateNamedPipeW with a security descriptor")]
fn create(name: &Path) -> io::Result<OwnedHandle> {
    let sid = user_sid().ok_or_else(io::Error::last_os_error)?;
    // A protected DACL with one entry: all rights for the user.
    let sddl = wide(format!("D:P(A;;GA;;;{sid})").as_ref());
    let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: `sddl` is NUL-terminated; the descriptor is freed below.
    let converted = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &raw mut descriptor,
            ptr::null_mut(),
        )
    };
    if converted == 0 {
        return Err(io::Error::last_os_error());
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let name = wide(name.as_os_str());
    // SAFETY: name and attributes live through the call, which copies the descriptor.
    let pipe = unsafe {
        let pipe = CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            4096,
            4096,
            0,
            &raw const attributes,
        );
        let error = io::Error::last_os_error();
        LocalFree(descriptor);
        if pipe == INVALID_HANDLE_VALUE {
            return Err(error);
        }
        OwnedHandle::from_raw_handle(pipe)
    };
    Ok(pipe)
}

fn listen(name: &Path, deliver: Deliver) -> io::Result<()> {
    let pipe = create(name)?;
    thread::Builder::new()
        .name("instance-listener".to_owned())
        .spawn(move || {
            loop {
                serve(&pipe, &deliver);
            }
        })?;
    Ok(())
}

/// Waits for one sender and answers it. The same handle serves the next one.
#[allow(unsafe_code, reason = "the calls on the server end of the pipe")]
fn serve(pipe: &OwnedHandle, deliver: &Deliver) {
    let handle = pipe.as_raw_handle();
    // SAFETY: a valid pipe handle without overlapped access.
    let connected = unsafe {
        ConnectNamedPipe(handle, ptr::null_mut()) != 0 || GetLastError() == ERROR_PIPE_CONNECTED
    };
    if connected {
        let reply = match receive(handle, message::MAX_LEN) {
            Some(received) => answer(&received, deliver),
            None => {
                tracing::warn!("message of another instance not complete in time");
                message::REFUSED
            }
        };
        let mut written = 0;
        // SAFETY: the reply is readable for its length; it fits the buffer of the pipe.
        unsafe {
            WriteFile(
                handle,
                reply.as_ptr(),
                reply.len() as u32,
                &raw mut written,
                ptr::null_mut(),
            );
        }
        // Until the sender has read the answer and closed; what it still sends is taken.
        let deadline = Instant::now() + WAIT;
        while Instant::now() < deadline && available(handle).is_some() {
            if receive_rest(handle) {
                thread::sleep(PAUSE);
            }
        }
    } else {
        thread::sleep(PAUSE);
    }
    // SAFETY: a valid pipe handle.
    unsafe {
        DisconnectNamedPipe(handle);
    }
}

/// Throws away what is waiting; `true` when there was nothing.
#[allow(unsafe_code, reason = "ReadFile")]
fn receive_rest(pipe: HANDLE) -> bool {
    if available(pipe).is_none_or(|n| n == 0) {
        return true;
    }
    let mut chunk = [0u8; 4096];
    let mut read = 0;
    // SAFETY: as in `receive`.
    unsafe {
        ReadFile(
            pipe,
            chunk.as_mut_ptr(),
            chunk.len() as u32,
            &raw mut read,
            ptr::null_mut(),
        );
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_process_of_this_user_counts() {
        assert!(runs_as_current_user(std::process::id()));
        // The idle process cannot be opened.
        assert!(!runs_as_current_user(0));
    }
}
