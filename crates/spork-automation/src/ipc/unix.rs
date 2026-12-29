// SPDX-License-Identifier: GPL-3.0-or-later

//! Unix sockets (spec `hotfolder` 10.1): the folder of the socket gets `0700` or `0770`, the
//! socket `0600` or `0660`. The folder guards the moment between `bind` and `chmod`.

use std::fs::{self, DirBuilder, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};

use super::{Access, Address};

/// A connected socket.
pub(super) struct Stream(UnixStream);

impl Stream {
    /// Reading and writing halves.
    pub(super) fn split(self) -> io::Result<(Box<dyn Read + Send>, Box<dyn Write + Send>)> {
        let read = self.0.try_clone()?;
        Ok((Box::new(read), Box::new(self.0)))
    }
}

/// A listening socket.
pub(super) struct Listener(UnixListener);

impl Listener {
    /// Waits for the next connection.
    pub(super) fn accept(&mut self) -> io::Result<Stream> {
        self.0.accept().map(|(stream, _)| Stream(stream))
    }
}

fn modes(access: Access) -> (u32, u32) {
    match access {
        Access::User => (0o700, 0o600),
        Access::Service => (0o770, 0o660),
    }
}

/// Prepares the folder and binds the socket.
pub(super) fn bind(address: &Address, access: Access) -> io::Result<Listener> {
    let path = address.path();
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{address}: the socket needs a folder"),
            )
        })?;
    let (dir_mode, socket_mode) = modes(access);
    if let Some(up) = dir.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(up)?;
    }
    match DirBuilder::new().mode(dir_mode).create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    if !fs::symlink_metadata(dir)?.file_type().is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{}: not a folder", dir.display()),
        ));
    }
    // Fails when another account owns the folder.
    fs::set_permissions(dir, Permissions::from_mode(dir_mode)).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!(
                "{}: cannot set the access of the folder (another account owns it?): {e}",
                dir.display()
            ),
        )
    })?;
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_socket() => {
            if UnixStream::connect(path).is_ok() {
                return Err(io::Error::new(
                    io::ErrorKind::AddrInUse,
                    format!("{address}: another service answers there"),
                ));
            }
            fs::remove_file(path)?;
        }
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{address}: another file lies there"),
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let listener = UnixListener::bind(path)?;
    fs::set_permissions(path, Permissions::from_mode(socket_mode))?;
    Ok(Listener(listener))
}

/// Connects to the service.
pub(super) fn connect(address: &Address) -> io::Result<Stream> {
    UnixStream::connect(address.path()).map(Stream)
}

/// Removes the socket file.
pub(super) fn remove(address: &Address) {
    let path = address.path();
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_socket()) {
        let _ = fs::remove_file(path);
    }
}
