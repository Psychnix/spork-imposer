// SPDX-License-Identifier: GPL-3.0-or-later

//! The channel on Linux and macOS: a Unix socket with the rights 0600.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Instant;

use super::{Deliver, Sent, Start, WAIT, answer, message, reply};

pub(super) fn start(socket: &Path, message: &[u8], deliver: Deliver) -> Start {
    if let Some(done) = send(socket, message).start() {
        return done;
    }
    if let Some(folder) = socket.parent()
        && let Err(error) = fs::create_dir_all(folder)
    {
        return Start::Alone(Some(error.to_string()));
    }
    // Only one of two instances that start at once replaces the socket; the other one then
    // finds it answering. The lock is held until this function returns.
    let lock = File::create(suffixed(socket, ".lock")).and_then(|file| {
        file.lock()?;
        Ok(file)
    });
    let _lock = match lock {
        Ok(file) => file,
        Err(error) => return Start::Alone(Some(error.to_string())),
    };
    if let Some(done) = send(socket, message).start() {
        return done;
    }
    // The listener holds this lock as long as it lives. Held by someone else, the socket is
    // not stale: its listener is only slow to answer, and replacing it would leave two.
    let owner = match File::create(suffixed(socket, ".owner")) {
        Ok(file) => file,
        Err(error) => return Start::Alone(Some(error.to_string())),
    };
    match owner.try_lock() {
        Ok(()) => {}
        Err(fs::TryLockError::WouldBlock) => return Start::Alone(None),
        Err(fs::TryLockError::Error(error)) => return Start::Alone(Some(error.to_string())),
    }
    match listen(socket, owner, deliver) {
        Ok(()) => Start::Listening,
        Err(error) => Start::Alone(Some(error.to_string())),
    }
}

fn suffixed(socket: &Path, suffix: &str) -> PathBuf {
    let mut path = socket.as_os_str().to_owned();
    path.push(suffix);
    PathBuf::from(path)
}

fn send(socket: &Path, message: &[u8]) -> Sent {
    let Ok(mut stream) = UnixStream::connect(socket) else {
        return Sent::Nobody;
    };
    let _ = stream.set_write_timeout(Some(WAIT));
    // A receiver that refuses a long message may answer before it has taken all of it.
    let _ = stream.write_all(message);
    reply(message, receive(&mut stream, 64).ok())
}

/// Reads up to a newline, the end of the stream or more than `limit` bytes, at most [`WAIT`].
fn receive(stream: &mut UnixStream, limit: usize) -> io::Result<Vec<u8>> {
    let deadline = Instant::now() + WAIT;
    let mut bytes = Vec::new();
    let mut chunk = [0; 4096];
    while bytes.len() <= limit && !bytes.ends_with(b"\n") {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        // macOS refuses the option once the other side has closed; a read then does not block.
        let _ = stream.set_read_timeout(Some(left));
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => bytes.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(bytes)
}

fn listen(socket: &Path, owner: File, deliver: Deliver) -> io::Result<()> {
    // What is left of an instance that is gone. Anything but a socket is not ours to remove.
    if fs::symlink_metadata(socket).is_ok_and(|m| m.file_type().is_socket()) {
        fs::remove_file(socket)?;
    }
    let listener = bind_private(socket)?;
    thread::Builder::new()
        .name("instance-listener".to_owned())
        .spawn(move || {
            let _owner = owner;
            for stream in listener.incoming() {
                match stream {
                    Ok(stream) => serve(stream, &deliver),
                    Err(error) => {
                        tracing::warn!("instance channel: {error}");
                        thread::sleep(WAIT);
                    }
                }
            }
        })?;
    Ok(())
}

/// Binds `socket` so that no other user can connect at any moment: the socket is made in a
/// folder only this user can enter, gets the rights 0600 and is then renamed into place.
fn bind_private(socket: &Path) -> io::Result<UnixListener> {
    use std::os::unix::fs::DirBuilderExt;
    // Anything else in the way is not ours to replace.
    if fs::symlink_metadata(socket).is_ok() {
        return Err(ErrorKind::AlreadyExists.into());
    }
    let folder = socket.parent().unwrap_or_else(|| Path::new("."));
    let private = folder.join(format!(".spork-imposer-{}", std::process::id()));
    // A folder of that name from an earlier process with the same id is ours to clear.
    let _ = fs::remove_dir_all(&private);
    fs::DirBuilder::new().mode(0o700).create(&private)?;
    let made = private.join("s");
    let bound = UnixListener::bind(&made).and_then(|listener| {
        fs::set_permissions(&made, fs::Permissions::from_mode(0o600))?;
        fs::rename(&made, socket)?;
        Ok(listener)
    });
    let _ = fs::remove_dir_all(&private);
    bound
}

fn serve(mut stream: UnixStream, deliver: &Deliver) {
    let Ok(received) = receive(&mut stream, message::MAX_LEN) else {
        tracing::warn!("message of another instance not complete in time");
        let _ = stream.write_all(message::REFUSED);
        return;
    };
    let reply = answer(&received, deliver);
    let _ = stream.set_write_timeout(Some(WAIT));
    let _ = stream.write_all(reply);
    if received.len() > message::MAX_LEN {
        // Take the rest, so the sender is not cut off before it has read the answer.
        let _ = stream.shutdown(Shutdown::Write);
        let deadline = Instant::now() + WAIT;
        let mut chunk = [0; 4096];
        let _ = stream.set_read_timeout(Some(WAIT));
        while Instant::now() < deadline && matches!(stream.read(&mut chunk), Ok(n) if n > 0) {}
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    fn deliver() -> (Deliver, mpsc::Receiver<crate::instance::Wish>) {
        let (sender, receiver) = mpsc::channel();
        (
            Box::new(move |paths| {
                let _ = sender.send(paths);
            }),
            receiver,
        )
    }

    #[test]
    fn a_socket_nobody_listens_on_is_replaced_and_a_second_start_hands_over() {
        let dir = tempfile::tempdir().expect("a folder");
        let socket = dir.path().join("s.sock");
        drop(UnixListener::bind(&socket).expect("bound"));
        assert!(socket.exists(), "left behind");

        let (first, received) = deliver();
        let empty = message::encode(&crate::instance::Wish::default());
        assert!(matches!(start(&socket, &empty, first), Start::Listening));
        let mode = fs::metadata(&socket).expect("there").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        // The private folder the socket was made in is gone.
        let left: Vec<_> = fs::read_dir(dir.path())
            .expect("listed")
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(".spork-imposer-")
            })
            .collect();
        assert!(left.is_empty(), "{left:?}");

        let (second, _) = deliver();
        assert!(matches!(start(&socket, &empty, second), Start::Handed));
        assert_eq!(received.try_recv(), Ok(crate::instance::Wish::default()));

        let (third, _) = deliver();
        let wrong = message::encode(&crate::instance::Wish {
            files: vec!["relative".to_owned()],
            workspace: None,
        });
        match start(&socket, &wrong, third) {
            Start::Refused(reason) => assert_eq!(reason, "a path is not absolute"),
            other => panic!("{other:?}"),
        }
        assert!(received.try_recv().is_err());
    }

    #[test]
    fn a_file_in_the_way_is_left_alone() {
        let dir = tempfile::tempdir().expect("a folder");
        let socket = dir.path().join("s.sock");
        fs::write(&socket, "mine").expect("written");
        let (first, _) = deliver();
        let empty = message::encode(&crate::instance::Wish::default());
        assert!(matches!(
            start(&socket, &empty, first),
            Start::Alone(Some(_))
        ));
        assert_eq!(fs::read_to_string(&socket).expect("there"), "mine");
    }

    #[test]
    fn a_listener_that_is_slow_to_answer_keeps_its_socket_and_gets_the_message_once() {
        let dir = tempfile::tempdir().expect("a folder");
        let socket = dir.path().join("s.sock");
        // A first instance that holds the owner lock and does not accept in time.
        let busy = UnixListener::bind(&socket).expect("bound");
        let owner = File::create(suffixed(&socket, ".owner")).expect("created");
        owner.lock().expect("locked");

        let (second, _) = deliver();
        let empty = message::encode(&crate::instance::Wish::default());
        // The message waits there; the first instance gets it when it catches up.
        assert!(matches!(start(&socket, &empty, second), Start::Handed));
        // The socket is still the first instance's: a new connection reaches it.
        let _client = UnixStream::connect(&socket).expect("connected");
        busy.set_nonblocking(true).expect("set");
        // One attempt of the second start, not two, and the client above.
        let mut waiting = 0;
        while busy.accept().is_ok() {
            waiting += 1;
        }
        assert_eq!(waiting, 2);
    }
}
