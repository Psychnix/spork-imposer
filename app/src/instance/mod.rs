// SPDX-License-Identifier: GPL-3.0-or-later

//! One application per user (`docs/specs/ui/files.md` 13, 13.1).
//!
//! The first instance listens on a local channel: a Unix socket, or a named pipe on Windows.
//! A second one hands it the files of its command line and ends. The channel takes exactly one
//! message ([`message`]) and never runs anything; it is no network access and no part of the
//! session.

pub mod message;

#[cfg(unix)]
#[path = "unix.rs"]
mod channel;
#[cfg(windows)]
#[path = "windows.rs"]
mod channel;

use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long one side waits for the other.
const WAIT: Duration = Duration::from_secs(2);

/// Where the instances of a user meet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address(#[cfg_attr(not(any(unix, windows)), allow(dead_code))] PathBuf);

/// Takes the files of an accepted message, in the listener thread. An empty list only asks for
/// the window.
pub type Deliver = Box<dyn Fn(Vec<String>) + Send>;

/// How a start went.
#[derive(Debug)]
pub enum Start {
    /// A running instance has taken the files: this one is done.
    Handed,
    /// A running instance refused them.
    Refused(String),
    /// This is the first instance; it listens for as long as the process runs.
    Listening,
    /// No channel: this instance runs on its own.
    Alone(Option<String>),
}

/// The address for these folders. `explicit` is the folder of `--data-dir`, which keeps a
/// profile of its own; `runtime` is `$XDG_RUNTIME_DIR`. `None` when there is nowhere to meet.
#[must_use]
pub fn address(
    explicit: Option<&Path>,
    data: Option<&Path>,
    runtime: Option<PathBuf>,
) -> Option<Address> {
    let absolute = |dir: &Path| std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
    let explicit = explicit.map(absolute);
    #[cfg(windows)]
    {
        let _ = (data, runtime);
        let sid = channel::user_sid()?;
        Some(Address(PathBuf::from(pipe_name(&sid, explicit.as_deref()))))
    }
    #[cfg(not(windows))]
    {
        const NAME: &str = "spork-imposer.sock";
        let folder = explicit
            .or_else(|| runtime.filter(|dir| dir.is_absolute()))
            .or_else(|| data.map(absolute))?;
        Some(Address(folder.join(NAME)))
    }
}

/// The name of the pipe on Windows: the hash of the user's SID, and with a data folder of its
/// own the hash of that folder.
#[cfg_attr(not(windows), allow(dead_code))]
fn pipe_name(sid: &str, data: Option<&Path>) -> String {
    let short = |bytes: &[u8]| blake3::hash(bytes).to_hex()[..16].to_owned();
    let mut name = format!(r"\\.\pipe\spork-imposer-{}", short(sid.as_bytes()));
    if let Some(data) = data {
        name.push('-');
        name.push_str(&short(data.to_string_lossy().as_bytes()));
    }
    name
}

/// Hands `paths` to the running instance, or becomes the first one, which gets every later
/// message through `deliver`.
#[must_use]
pub fn start(address: &Address, paths: &[String], deliver: Deliver) -> Start {
    #[cfg(any(unix, windows))]
    {
        channel::start(&address.0, &message::encode(paths), deliver)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (address, paths, deliver);
        Start::Alone(None)
    }
}

/// How sending a message went.
#[cfg_attr(not(any(unix, windows)), allow(dead_code))]
enum Sent {
    /// Nobody took the connection: nothing was sent.
    Nobody,
    /// A running instance took the connection and the message, but did not answer in time. It
    /// gets the message when it catches up, so the message must not be sent again.
    Unanswered,
    /// The running instance answered.
    Answered(Start),
}

impl Sent {
    /// What a start makes of it; `None` when nobody took the connection.
    #[cfg_attr(not(any(unix, windows)), allow(dead_code))]
    fn start(self) -> Option<Start> {
        match self {
            Self::Nobody => None,
            Self::Unanswered => {
                // This runs before the log is open.
                eprintln!("the running instance did not answer in time; it has the files");
                Some(Start::Handed)
            }
            Self::Answered(start) => Some(start),
        }
    }
}

/// What the answer of the running instance to `message` means, once the message was sent.
#[cfg_attr(not(any(unix, windows)), allow(dead_code))]
fn reply(message: &[u8], answer: Option<Vec<u8>>) -> Sent {
    answer
        .and_then(|answer| outcome(message, &answer))
        .map_or(Sent::Unanswered, Sent::Answered)
}

/// What the answer of the running instance to `message` means. `None` when it is no answer.
fn outcome(message: &[u8], answer: &[u8]) -> Option<Start> {
    if answer == message::ACCEPTED {
        Some(Start::Handed)
    } else if answer == message::REFUSED {
        // The answer carries no reason; the same check on this side finds it.
        let reason = message::parse(message).err().map_or_else(
            || "the running instance refused the files".to_owned(),
            |why| why.to_string(),
        );
        Some(Start::Refused(reason))
    } else {
        None
    }
}

/// Checks a received message, hands the files on and returns the answer.
fn answer(received: &[u8], deliver: &Deliver) -> &'static [u8] {
    match message::parse(received) {
        Ok(paths) => {
            deliver(paths);
            message::ACCEPTED
        }
        Err(why) => {
            // The content is not logged.
            tracing::warn!("message of another instance refused: {why}");
            message::REFUSED
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pipe_is_named_after_the_user_and_a_data_folder_of_its_own() {
        let plain = pipe_name("S-1-5-21-1", None);
        let hash = blake3::hash(b"S-1-5-21-1").to_hex();
        assert_eq!(plain, format!(r"\\.\pipe\spork-imposer-{}", &hash[..16]));
        assert_ne!(plain, pipe_name("S-1-5-21-2", None));
        let own = pipe_name("S-1-5-21-1", Some(Path::new(r"C:\profile")));
        assert!(own.starts_with(&format!("{plain}-")), "{own}");
        assert_eq!(own.len(), plain.len() + 17);
        assert_ne!(own, pipe_name("S-1-5-21-1", Some(Path::new(r"C:\other"))));
    }

    #[cfg(unix)]
    #[test]
    fn the_socket_lies_in_the_runtime_folder_unless_a_data_folder_is_given() {
        let at = |explicit: Option<&str>, data: Option<&str>, runtime: Option<&str>| {
            address(
                explicit.map(Path::new),
                data.map(Path::new),
                runtime.map(PathBuf::from),
            )
            .map(|a| a.0)
        };
        let sock = |dir: &str| Some(Path::new(dir).join("spork-imposer.sock"));
        assert_eq!(at(None, Some("/data"), Some("/run/u")), sock("/run/u"));
        assert_eq!(at(None, Some("/data"), None), sock("/data"));
        assert_eq!(at(None, Some("/data"), Some("")), sock("/data"));
        assert_eq!(at(Some("/own"), Some("/own"), Some("/run/u")), sock("/own"));
        assert_eq!(at(None, None, None), None);
    }
}
