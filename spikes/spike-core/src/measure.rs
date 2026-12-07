// SPDX-License-Identifier: GPL-3.0-or-later

//! Measurements of the spike: time since process start, a fixed pan/zoom drive, frame stats
//! and the report both front ends show and print.

use std::fmt;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

static START: OnceLock<Instant> = OnceLock::new();

/// Marks the process start. Call first thing in `main`.
pub fn mark_start() {
    let _ = START.get_or_init(Instant::now);
}

/// Time since [`mark_start`] (or since the first call of this function).
#[must_use]
pub fn since_start() -> Duration {
    START.get_or_init(Instant::now).elapsed()
}

/// Where the camera should be during the benchmark.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// Zoom relative to "sheet fits the view" (1.0 = fit, 4.0 = four times larger).
    pub zoom: f64,
    /// View centre as fraction of sheet width and height (0.5, 0.5 = middle).
    pub center: (f64, f64),
}

/// A fixed pan/zoom drive of a few seconds that records frame times.
#[derive(Debug, Clone)]
pub struct Benchmark {
    length: Duration,
    started: Option<Instant>,
    last: Option<Instant>,
    frames: Vec<Duration>,
}

impl Benchmark {
    /// A drive of `seconds` length.
    #[must_use]
    pub fn new(seconds: f64) -> Self {
        Self {
            length: Duration::from_secs_f64(seconds.max(0.5)),
            started: None,
            last: None,
            frames: Vec::new(),
        }
    }

    /// Call once per rendered frame. Returns the pose for this frame, or `None` once the
    /// drive is over (then read [`Benchmark::stats`]).
    pub fn frame(&mut self) -> Option<Pose> {
        let now = Instant::now();
        let started = *self.started.get_or_insert(now);
        if let Some(last) = self.last.replace(now) {
            self.frames.push(now - last);
        }
        let t = (now - started).as_secs_f64() / self.length.as_secs_f64();
        (t <= 1.0).then(|| pose(t))
    }

    /// Statistics of the recorded frames.
    #[must_use]
    pub fn stats(&self) -> FrameStats {
        FrameStats::from_intervals(&self.frames)
    }
}

/// The pose at `t` in `0.0..=1.0`: zoom 1 → 4 → 1 while the centre circles the sheet.
#[must_use]
pub fn pose(t: f64) -> Pose {
    let tau = std::f64::consts::TAU;
    Pose {
        zoom: 1.0 + 3.0 * (0.5 - 0.5 * (tau * t).cos()),
        center: (
            0.5 + 0.3 * (tau * t).sin(),
            0.5 + 0.3 * (2.0 * tau * t).sin(),
        ),
    }
}

/// Frame time statistics.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FrameStats {
    /// Number of frame intervals.
    pub frames: usize,
    /// Average frames per second.
    pub fps: f64,
    /// Median frame time in ms.
    pub p50_ms: f64,
    /// 95th percentile frame time in ms.
    pub p95_ms: f64,
    /// Longest frame time in ms.
    pub max_ms: f64,
}

impl FrameStats {
    /// Statistics of the given frame intervals.
    #[must_use]
    pub fn from_intervals(intervals: &[Duration]) -> Self {
        if intervals.is_empty() {
            return Self::default();
        }
        let mut ms: Vec<f64> = intervals.iter().map(|d| d.as_secs_f64() * 1000.0).collect();
        ms.sort_by(f64::total_cmp);
        let total: f64 = ms.iter().sum();
        let at = |q: f64| ms[((ms.len() - 1) as f64 * q).round() as usize];
        Self {
            frames: ms.len(),
            fps: if total > 0.0 {
                ms.len() as f64 * 1000.0 / total
            } else {
                0.0
            },
            p50_ms: at(0.5),
            p95_ms: at(0.95),
            max_ms: ms[ms.len() - 1],
        }
    }
}

/// Everything a front end measured.
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// `egui` or `slint`.
    pub toolkit: &'static str,
    /// Renderer and graphics adapter as the toolkit reports them.
    pub renderer: String,
    /// Scale factor of the main window.
    pub scale_factor: f32,
    /// Time from process start until the first frame was drawn, with or without thumbnails
    /// (window and graphics set up).
    pub first_frame: Option<Duration>,
    /// Time from process start until the render worker ran and had the document open.
    pub worker_ready: Option<Duration>,
    /// Time from process start until the first frame that showed a thumbnail.
    pub first_image: Option<Duration>,
    /// Time from process start until all thumbnails were loaded into textures.
    pub all_images: Option<Duration>,
    /// Result of the last pan/zoom drive.
    pub frames: Option<FrameStats>,
    /// Thumbnails that were loaded when the last pan/zoom drive started.
    pub drive_images: Option<usize>,
    /// Error of the thumbnail loader, if any.
    pub loader_error: Option<String>,
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ms = |d: Option<Duration>| {
            d.map_or_else(
                || "–".to_owned(),
                |d| format!("{:.0} ms", d.as_secs_f64() * 1000.0),
            )
        };
        writeln!(
            f,
            "Toolkit: {} · {} {} · Skalierung {:.2}",
            self.toolkit,
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.scale_factor
        )?;
        writeln!(f, "Renderer: {}", self.renderer)?;
        writeln!(f, "Erstes Bild: {}", ms(self.first_frame))?;
        writeln!(f, "Worker bereit: {}", ms(self.worker_ready))?;
        writeln!(f, "Erstes Vorschaubild: {}", ms(self.first_image))?;
        writeln!(f, "Alle Vorschaubilder: {}", ms(self.all_images))?;
        match self.frames {
            Some(s) => writeln!(
                f,
                "Pan/Zoom: {:.1} fps · Median {:.1} ms · 95 % {:.1} ms · max {:.1} ms ({} Bilder)",
                s.fps, s.p50_ms, s.p95_ms, s.max_ms, s.frames
            )?,
            None => writeln!(f, "Pan/Zoom: noch nicht gemessen (F9)")?,
        }
        if let Some(n) = self.drive_images {
            writeln!(f, "Vorschaubilder bei Messbeginn: {n}")?;
        }
        if let Some(e) = &self.loader_error {
            writeln!(f, "Vorschau-Fehler: {e}")?;
        }
        Ok(())
    }
}

impl Report {
    /// Why an unattended run (`--bench`) is not a valid measurement, if it is not: the loader
    /// failed, no drive finished, or the drive started before all `expected` thumbnails were
    /// loaded (it would then have measured placeholder cells).
    #[must_use]
    pub fn bench_failure(&self, expected: usize) -> Option<String> {
        if let Some(e) = &self.loader_error {
            return Some(format!("Vorschau-Fehler: {e}"));
        }
        if self.frames.is_none() {
            return Some("keine Pan/Zoom-Messung abgeschlossen".to_owned());
        }
        match self.drive_images {
            Some(n) if n >= expected => None,
            Some(n) => Some(format!(
                "Messung mit {n} von {expected} Vorschaubildern begonnen"
            )),
            None => Some("Vorschaubilder bei Messbeginn unbekannt".to_owned()),
        }
    }

    /// One machine-readable line for logs and the CI summary.
    #[must_use]
    pub fn result_line(&self) -> String {
        let ms = |d: Option<Duration>| d.map_or(-1.0, |d| d.as_secs_f64() * 1000.0);
        let s = self.frames.unwrap_or_default();
        format!(
            "SPIKE-RESULT toolkit={} os={} arch={} scale={:.2} first_frame_ms={:.1} worker_ready_ms={:.1} first_image_ms={:.1} all_images_ms={:.1} fps={:.1} p50_ms={:.2} p95_ms={:.2} max_ms={:.2} frames={} renderer={:?}",
            self.toolkit,
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.scale_factor,
            ms(self.first_frame),
            ms(self.worker_ready),
            ms(self.first_image),
            ms(self.all_images),
            s.fps,
            s.p50_ms,
            s.p95_ms,
            s.max_ms,
            s.frames,
            self.renderer
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_of_known_intervals() {
        let intervals: Vec<Duration> = [10, 10, 10, 20, 50]
            .iter()
            .map(|&ms| Duration::from_millis(ms))
            .collect();
        let s = FrameStats::from_intervals(&intervals);
        assert_eq!(s.frames, 5);
        assert!((s.fps - 5000.0 / 100.0).abs() < 1e-9);
        assert!((s.p50_ms - 10.0).abs() < 1e-9);
        assert!((s.max_ms - 50.0).abs() < 1e-9);
        assert_eq!(FrameStats::from_intervals(&[]), FrameStats::default());
    }

    #[test]
    fn bench_needs_all_thumbnails_and_no_loader_error() {
        let measured = Report {
            frames: Some(FrameStats::default()),
            drive_images: Some(64),
            ..Report::default()
        };
        assert_eq!(measured.bench_failure(64), None);

        let placeholders = Report {
            drive_images: Some(12),
            ..measured.clone()
        };
        assert!(
            placeholders
                .bench_failure(64)
                .is_some_and(|r| r.contains("12 von 64"))
        );

        let failed = Report {
            loader_error: Some("PDFium fehlt".to_owned()),
            ..measured.clone()
        };
        assert!(
            failed
                .bench_failure(64)
                .is_some_and(|r| r.contains("PDFium fehlt"))
        );

        let unmeasured = Report {
            frames: None,
            ..measured
        };
        assert!(unmeasured.bench_failure(64).is_some());
        assert!(Report::default().bench_failure(64).is_some());
    }

    #[test]
    fn drive_starts_and_ends_at_fit() {
        let start = pose(0.0);
        let end = pose(1.0);
        assert!((start.zoom - 1.0).abs() < 1e-9 && (end.zoom - 1.0).abs() < 1e-9);
        assert!((pose(0.5).zoom - 4.0).abs() < 1e-9);
    }
}
