// SPDX-License-Identifier: GPL-3.0-or-later

//! Start-up measurement (`docs/specs/ui/shell.md` section 1, ADR-0013).
//!
//! Every phase of the start runs inside a `tracing` span and is recorded here. With
//! `--startup-report <file>` the app writes the phases as JSON after the first frame:
//! `{ "phases": [{ "name", "ms", "end_ms" }] }`. `ms` is how long the phase took, `end_ms`
//! when it ended, counted from the start of the process; the targets of the spec (window
//! visible, render worker ready, first thumbnail, each within 300 ms) are values of `end_ms`.
//! A phase that failed carries `error`.

use std::io;
use std::path::Path;
use std::time::Instant;

use serde::Serialize;

/// Names of the phases, in the order of the start.
pub mod phase {
    /// The session is built and the settings are read.
    pub const SETTINGS: &str = "settings";
    /// The render worker is started and answers.
    pub const RENDER_WORKER: &str = "render-worker";
    /// The window and the graphics are created.
    pub const WINDOW: &str = "window";
    /// Fonts and the design are installed.
    pub const FONTS: &str = "fonts";
    /// The first frame is drawn.
    pub const FIRST_FRAME: &str = "first-frame";
}

/// One measured phase.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Phase {
    /// Name, see [`phase`].
    pub name: String,
    /// Duration in milliseconds.
    pub ms: f64,
    /// End, in milliseconds since the start of the process.
    pub end_ms: f64,
    /// What went wrong, if the phase failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The recorder.
#[derive(Debug)]
pub struct Startup {
    origin: Instant,
    phases: Vec<Phase>,
}

#[derive(Serialize)]
struct Report<'a> {
    phases: &'a [Phase],
}

fn millis(from: Instant, to: Instant) -> f64 {
    to.saturating_duration_since(from).as_secs_f64() * 1000.0
}

impl Startup {
    /// Starts counting now.
    #[must_use]
    pub fn new() -> Self {
        Self::from(Instant::now())
    }

    /// Starts counting at `origin`.
    #[must_use]
    pub fn from(origin: Instant) -> Self {
        Self {
            origin,
            phases: Vec::new(),
        }
    }

    /// The start of the process as far as the app can tell.
    #[must_use]
    pub fn origin(&self) -> Instant {
        self.origin
    }

    /// Records a phase that began at `start` and ends now.
    pub fn finish(&mut self, name: &str, start: Instant, error: Option<String>) {
        self.record(name, start, Instant::now(), error);
    }

    /// Records a phase from `start` to `end` (for work that ran in another thread).
    pub fn record(&mut self, name: &str, start: Instant, end: Instant, error: Option<String>) {
        self.phases.push(Phase {
            name: name.to_owned(),
            ms: millis(start, end),
            end_ms: millis(self.origin, end),
            error,
        });
    }

    /// Runs `work` as the phase `name`: inside a span, and recorded.
    pub fn measure<T>(&mut self, name: &str, work: impl FnOnce() -> T) -> T {
        let _span = tracing::info_span!("startup", phase = name).entered();
        let start = Instant::now();
        let out = work();
        self.finish(name, start, None);
        out
    }

    /// The phases, sorted by their end.
    #[must_use]
    pub fn phases(&self) -> Vec<Phase> {
        let mut phases = self.phases.clone();
        phases.sort_by(|a, b| a.end_ms.total_cmp(&b.end_ms).then(a.name.cmp(&b.name)));
        phases
    }

    /// The report as JSON.
    ///
    /// # Panics
    /// Never: the phases always serialise.
    #[must_use]
    pub fn json(&self) -> String {
        let phases = self.phases();
        let mut text =
            serde_json::to_string_pretty(&Report { phases: &phases }).expect("phases serialise");
        text.push('\n');
        text
    }

    /// Writes the report to `path`.
    ///
    /// # Errors
    /// If the file cannot be written.
    pub fn write(&self, path: &Path) -> io::Result<()> {
        std::fs::write(path, self.json())
    }
}

impl Default for Startup {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn phases_carry_duration_and_end_since_the_origin() {
        let origin = Instant::now();
        let mut s = Startup::from(origin);
        let a = origin + Duration::from_millis(10);
        let b = origin + Duration::from_millis(40);
        s.record(phase::SETTINGS, a, b, None);
        let p = &s.phases()[0];
        assert!((p.ms - 30.0).abs() < 1e-6, "{p:?}");
        assert!((p.end_ms - 40.0).abs() < 1e-6, "{p:?}");
    }

    #[test]
    fn report_lists_phases_by_end_and_marks_failures() {
        let origin = Instant::now();
        let at = |ms| origin + Duration::from_millis(ms);
        let mut s = Startup::from(origin);
        s.record(phase::WINDOW, at(5), at(80), None);
        s.record(
            phase::RENDER_WORKER,
            at(0),
            at(20),
            Some("no pdfium".to_owned()),
        );
        let json: serde_json::Value = serde_json::from_str(&s.json()).expect("json");
        let phases = json["phases"].as_array().expect("array");
        assert_eq!(phases.len(), 2);
        assert_eq!(phases[0]["name"], "render-worker");
        assert_eq!(phases[0]["error"], "no pdfium");
        assert_eq!(phases[1]["name"], "window");
        assert!(phases[1].get("error").is_none());
        assert!(phases[1]["ms"].is_number() && phases[1]["end_ms"].is_number());
    }

    #[test]
    fn measure_returns_the_result_and_records_one_phase() {
        let mut s = Startup::new();
        let v = s.measure(phase::FONTS, || 7);
        assert_eq!(v, 7);
        assert_eq!(s.phases().len(), 1);
        assert_eq!(s.phases()[0].name, "fonts");
    }

    #[test]
    fn the_report_file_is_written() {
        let dir = std::env::temp_dir().join(format!("spork-startup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("report.json");
        let mut s = Startup::new();
        s.measure(phase::SETTINGS, || ());
        s.write(&path).expect("write");
        let text = std::fs::read_to_string(&path).expect("read");
        assert!(text.contains("\"phases\""));
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }
}
