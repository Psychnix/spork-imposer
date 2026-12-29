// SPDX-License-Identifier: GPL-3.0-or-later

//! The service log (spec `hotfolder` 10.2): `tracing` events as plain lines into
//! `<state_dir>/logs/service.log` (rolled over by [`ServiceLog`]), in the foreground also on
//! stderr. Callers keep secrets, parameter values and record contents out of the events.

use std::io::{self, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use spork_automation::service_log::ServiceLog;
use tracing::Level;
use tracing_subscriber::fmt::MakeWriter;

/// Where the lines go.
#[derive(Clone)]
struct Sinks {
    file: Option<Arc<Mutex<ServiceLog>>>,
    stderr: bool,
}

/// One event: the formatter writes the whole line at once.
struct Line<'a>(&'a Sinks);

impl Write for Line<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Some(file) = &self.0.file {
            let mut file = file.lock().unwrap_or_else(PoisonError::into_inner);
            // A failing log must not stop the service.
            let _ = file.write_all(buf).and_then(|()| file.flush());
        }
        if self.0.stderr {
            let _ = io::stderr().write_all(buf);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Sinks {
    type Writer = Line<'a>;

    fn make_writer(&'a self) -> Self::Writer {
        Line(self)
    }
}

/// Installs the log for the process; `state_dir` is `None` when the configuration cannot be
/// read yet (the start then fails with its findings on stderr).
pub(crate) fn install(state_dir: Option<&Path>, stderr: bool) {
    let file = state_dir.and_then(|dir| match ServiceLog::open(dir) {
        Ok(log) => Some(Arc::new(Mutex::new(log))),
        Err(e) => {
            eprintln!("service log in {}: {e}", dir.display());
            None
        }
    });
    let sinks = Sinks { file, stderr };
    // Fails only when a subscriber is already set (a second run in the same process).
    let _ = tracing_subscriber::fmt()
        .with_writer(sinks)
        .with_ansi(false)
        .with_target(false)
        .with_max_level(Level::INFO)
        .try_init();
}
