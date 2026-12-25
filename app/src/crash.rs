// SPDX-License-Identifier: GPL-3.0-or-later

//! Crash files and the run marker (`files.md` 3.3).

use std::any::Any;
use std::backtrace::Backtrace;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::platform;

/// Name of the run marker in the data folder.
pub const MARKER: &str = "instance.json";

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The text of a crash file. It holds no environment variables and no program arguments.
fn report(thread: &str, message: &str, location: &str, backtrace: &Backtrace) -> String {
    format!(
        "version: {}\ncommit: {}\nos: {}\narch: {}\nthread: {thread}\nmessage: {message}\n\
         location: {location}\n\nbacktrace:\n{backtrace}\n",
        env!("CARGO_PKG_VERSION"),
        option_env!("SPORK_COMMIT").unwrap_or("unknown"),
        platform::os_version(),
        std::env::consts::ARCH,
    )
}

/// The message of a panic, if it is a text.
fn message(payload: &(dyn Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("(no text)")
}

/// Makes a panic of any thread leave a file `crash-<unix seconds>-<pid>.txt` in `dir`; the hook
/// that was there before runs afterwards.
pub fn install_panic_hook(dir: PathBuf) {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let text = report(
            thread.name().unwrap_or("unnamed"),
            message(info.payload()),
            &info.location().map(ToString::to_string).unwrap_or_default(),
            &Backtrace::force_capture(),
        );
        let _ = fs::create_dir_all(&dir);
        let path = dir.join(format!("crash-{}-{}.txt", now(), std::process::id()));
        let _ = fs::write(path, text);
        before(info);
    }));
}

/// The content of the run marker.
#[derive(Debug, Serialize, Deserialize)]
struct Instance {
    pid: u32,
    host: String,
    started: u64,
    version: String,
}

/// The mark this run leaves while it lives.
#[derive(Debug)]
pub struct RunMarker {
    path: PathBuf,
}

impl RunMarker {
    /// Writes the marker of this run into `data`. The second value says whether the run before
    /// ended unexpectedly: it left a marker of this computer, and its process is gone.
    #[must_use]
    pub fn start(data: &Path, host: &str) -> (Self, bool) {
        let path = data.join(MARKER);
        let unexpected =
            read(&path).is_some_and(|old| old.host == host && !platform::is_running(old.pid));
        let this = Instance {
            pid: std::process::id(),
            host: host.to_owned(),
            started: now(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
        };
        let written = fs::create_dir_all(data).and_then(|()| {
            fs::write(
                &path,
                serde_json::to_vec(&this).map_err(std::io::Error::other)?,
            )
        });
        if let Err(error) = written {
            tracing::warn!("run marker not written: {error}");
        }
        (Self { path }, unexpected)
    }

    /// The run ends in the regular way: its marker goes. A marker a later run wrote stays.
    pub fn finish(self) {
        if read(&self.path).is_some_and(|marker| marker.pid == std::process::id()) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn read(path: &Path) -> Option<Instance> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marker_of_a_process_that_is_gone_means_an_unexpected_end() {
        let dir = tempfile::tempdir().expect("a folder");
        let (first, unexpected) = RunMarker::start(dir.path(), "here");
        assert!(!unexpected, "no run before");
        // Still running: this process.
        assert!(!RunMarker::start(dir.path(), "here").1);
        first.finish();
        assert!(!dir.path().join(MARKER).exists());

        let exe = std::env::current_exe().expect("the test program");
        let mut child = std::process::Command::new(exe)
            .arg("--help")
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("a child");
        let pid = child.id();
        child.wait().expect("it ends");
        let dead =
            |host: &str| format!(r#"{{"pid":{pid},"host":"{host}","started":1,"version":"0"}}"#);
        fs::write(dir.path().join(MARKER), dead("elsewhere")).expect("a marker");
        assert!(!RunMarker::start(dir.path(), "here").1, "another computer");
        fs::write(dir.path().join(MARKER), dead("here")).expect("a marker");
        assert!(RunMarker::start(dir.path(), "here").1);
    }

    #[test]
    fn a_crash_report_names_the_program_and_the_panic() {
        let text = report(
            "main",
            message(&"boom"),
            "a.rs:1:2",
            &Backtrace::force_capture(),
        );
        for part in [
            concat!("version: ", env!("CARGO_PKG_VERSION")),
            "commit: ",
            "os: ",
            "arch: ",
            "thread: main",
            "message: boom",
            "backtrace:",
        ] {
            assert!(text.contains(part), "{part} in {text}");
        }
    }
}
