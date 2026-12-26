// SPDX-License-Identifier: GPL-3.0-or-later

//! The diagnostics package (`docs/specs/ui/files.md` 9.1, 9.3): `system.json`, `settings.json`,
//! the logs of the last seven days and the crash files of the last thirty, every text redacted.
//! It never holds jobs, sources, data, images, recovery files, library assets, environment
//! variables, credentials or program arguments: only these files are read.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::Serialize;
use serde_json::{Value, json};
use spork_session::Settings;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::redact::Redactor;
use crate::platform;

/// Days a log file is taken along.
const LOG_DAYS: i64 = 7;
/// Seconds a crash file is taken along.
const CRASH_SECONDS: i64 = 30 * 86_400;

/// What the graphics adapter says about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Graphics {
    /// Name of the adapter.
    pub adapter: String,
    /// Backend (Vulkan, DirectX 12, Metal …).
    pub backend: String,
}

/// How the render worker started.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct WorkerReport {
    /// The program is there.
    pub found: bool,
    /// Program and version as the worker announced them.
    pub version: Option<String>,
    /// `ok`, or why it does not run.
    pub result: String,
}

/// The content of `system.json`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SystemInfo {
    version: &'static str,
    commit: &'static str,
    os: String,
    arch: &'static str,
    cpu_cores: Option<usize>,
    memory_bytes: Option<u64>,
    language: String,
    graphics: Value,
    scales: Vec<f32>,
    render_worker: Value,
}

impl SystemInfo {
    /// This computer and this program.
    #[must_use]
    pub fn here(
        language: &str,
        graphics: Option<&Graphics>,
        scales: Vec<f32>,
        worker: Option<&WorkerReport>,
    ) -> Self {
        let unknown = || Value::from("unbekannt");
        Self {
            version: env!("CARGO_PKG_VERSION"),
            commit: option_env!("SPORK_COMMIT").unwrap_or("unknown"),
            os: platform::os_version(),
            arch: std::env::consts::ARCH,
            cpu_cores: std::thread::available_parallelism()
                .ok()
                .map(std::num::NonZeroUsize::get),
            memory_bytes: memory(),
            language: language.to_owned(),
            graphics: graphics.map_or_else(unknown, |g| json!(g)),
            scales,
            render_worker: worker.map_or_else(unknown, |w| json!(w)),
        }
    }
}

/// The memory of the computer, where it can be read without a further library.
fn memory() -> Option<u64> {
    let text = fs::read_to_string("/proc/meminfo").ok()?;
    let line = text.lines().find_map(|l| l.strip_prefix("MemTotal:"))?;
    let kib: u64 = line.trim().trim_end_matches("kB").trim().parse().ok()?;
    kib.checked_mul(1024)
}

/// What the package is made from.
#[derive(Debug)]
pub struct Input {
    /// The data folder with `logs` and `crash`.
    pub data_dir: Option<PathBuf>,
    /// The settings of the session.
    pub settings: Settings,
    /// The computer and the program.
    pub system: SystemInfo,
    /// Name of the user, to be removed.
    pub user: String,
    /// Name of the computer, to be removed.
    pub host: String,
    /// The clock of the app.
    pub now: Timestamp,
}

/// A file of the package, redacted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Path in the archive.
    pub name: String,
    /// The text, or why it could not be read.
    pub text: Result<String, String>,
}

/// Builds the files of the package; one redactor numbers the paths of all of them.
#[must_use]
pub fn build(input: &Input) -> Vec<Entry> {
    let mut redactor = Redactor::new(&input.user, &input.host);
    let mut entries = vec![
        json_entry("system.json", json!(input.system), &mut redactor),
        settings_entry(&input.settings, &mut redactor),
    ];
    if let Some(data) = &input.data_dir {
        let today = input.now.to_zoned(TimeZone::UTC).date();
        let logs = files_in(&data.join("logs"), |name| is_recent_log(name, today));
        let crashes = files_in(&data.join("crash"), |name| {
            is_recent_crash(name, input.now.as_second())
        });
        for (folder, files) in [("logs", logs), ("crash", crashes)] {
            for (name, path) in files {
                let text = fs::read(&path)
                    .map(|bytes| redactor.redact(&String::from_utf8_lossy(&bytes)))
                    .map_err(|e| redactor.redact(&e.to_string()));
                entries.push(Entry {
                    name: format!("{folder}/{name}"),
                    text,
                });
            }
        }
    }
    entries
}

/// The settings without the recent files, the team folders by their number.
fn settings_entry(settings: &Settings, redactor: &mut Redactor) -> Entry {
    let mut value = json!(settings);
    let mut teams = Vec::new();
    if let Some(object) = value.as_object_mut() {
        object.remove("recent_files");
        if let Some(Value::Array(list)) = object.remove("team_libraries") {
            teams = list;
        }
    }
    redact_strings(&mut value, redactor);
    if !teams.is_empty() {
        for (index, team) in teams.iter_mut().enumerate() {
            if let Some(path) = team.get_mut("path") {
                *path = Value::from(format!("<team {}>", index + 1));
            }
        }
        value["team_libraries"] = Value::Array(teams);
    }
    pretty("settings.json", &value)
}

fn json_entry(name: &str, mut value: Value, redactor: &mut Redactor) -> Entry {
    redact_strings(&mut value, redactor);
    pretty(name, &value)
}

fn pretty(name: &str, value: &Value) -> Entry {
    Entry {
        name: name.to_owned(),
        text: serde_json::to_string_pretty(value)
            .map(|text| text + "\n")
            .map_err(|e| e.to_string()),
    }
}

/// Redacts every text of `value`; the keys are ours.
fn redact_strings(value: &mut Value, redactor: &mut Redactor) {
    match value {
        Value::String(text) => *text = redactor.redact(text),
        Value::Array(items) => items.iter_mut().for_each(|v| redact_strings(v, redactor)),
        Value::Object(map) => map.values_mut().for_each(|v| redact_strings(v, redactor)),
        _ => {}
    }
}

/// The files of `folder` that `wanted` takes, by name.
fn files_in(folder: &Path, wanted: impl Fn(&str) -> bool) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(name, _)| wanted(name))
        .collect();
    found.sort();
    found
}

/// `spork-app.<YYYY-MM-DD>.log` of the last seven days.
fn is_recent_log(name: &str, today: Date) -> bool {
    name.strip_prefix("spork-app.")
        .and_then(|rest| rest.strip_suffix(".log"))
        .and_then(|day| day.parse::<Date>().ok())
        .is_some_and(|day| {
            day.until(today)
                .is_ok_and(|span| i64::from(span.get_days()) <= LOG_DAYS)
        })
}

/// `crash-<unix seconds>-<pid>.txt` of the last thirty days.
fn is_recent_crash(name: &str, now: i64) -> bool {
    name.strip_prefix("crash-")
        .and_then(|rest| rest.strip_suffix(".txt"))
        .and_then(|rest| rest.split('-').next())
        .and_then(|seconds| seconds.parse::<i64>().ok())
        .is_some_and(|seconds| now.saturating_sub(seconds) <= CRASH_SECONDS)
}

/// Writes the files with a text into a ZIP at `path`; a half-written file is not left there.
///
/// # Errors
/// When the file cannot be written.
pub fn write(path: &Path, entries: &[&Entry]) -> io::Result<()> {
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let written = write_zip(&part, entries).and_then(|()| fs::rename(&part, path));
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written
}

fn write_zip(path: &Path, entries: &[&Entry]) -> io::Result<()> {
    let mut zip = ZipWriter::new(File::create(path)?);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for entry in entries {
        let Ok(text) = &entry.text else { continue };
        zip.start_file(&entry.name, options)?;
        zip.write_all(text.as_bytes())?;
    }
    zip.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(data: &Path, settings: Settings) -> Input {
        Input {
            data_dir: Some(data.to_owned()),
            settings,
            system: SystemInfo::here("de", None, vec![1.0], None),
            user: "maria".into(),
            host: "press-pc".into(),
            now: "2026-12-26T12:00:00Z".parse().expect("a time"),
        }
    }

    #[test]
    fn only_recent_logs_and_crashes_are_taken_and_all_is_redacted() {
        let dir = tempfile::tempdir().expect("a folder");
        let logs = dir.path().join("logs");
        let crash = dir.path().join("crash");
        fs::create_dir_all(&logs).expect("logs");
        fs::create_dir_all(&crash).expect("crash");
        for day in ["2026-12-18", "2026-12-19", "2026-12-26"] {
            fs::write(
                logs.join(format!("spork-app.{day}.log")),
                "/x/a.pdf maria\n",
            )
            .expect("log");
        }
        fs::write(logs.join("other.txt"), "x").expect("other");
        let now = 1_798_286_400; // 2026-12-26T12:00:00Z
        let old = now - 31 * 86_400;
        fs::write(crash.join(format!("crash-{old}-1.txt")), "old").expect("crash");
        fs::write(crash.join(format!("crash-{now}-2.txt")), "at /x/a.pdf").expect("crash");
        let mut settings = Settings {
            recent_files: vec!["/x/secret.spork".into()],
            ..Settings::default()
        };
        settings.team_libraries = vec![spork_session::TeamLibrary {
            path: "/srv/team".into(),
            read_only: true,
        }];

        let entries = build(&input(dir.path(), settings));
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "system.json",
                "settings.json",
                "logs/spork-app.2026-12-19.log",
                "logs/spork-app.2026-12-26.log",
                &format!("crash/crash-{now}-2.txt"),
            ]
        );
        let text = |name: &str| {
            entries
                .iter()
                .find(|e| e.name == name)
                .and_then(|e| e.text.clone().ok())
                .expect(name)
        };
        let settings = text("settings.json");
        assert!(!settings.contains("recent_files"));
        assert!(!settings.contains("secret"));
        assert!(settings.contains("<team 1>"), "{settings}");
        assert_eq!(
            text("logs/spork-app.2026-12-26.log"),
            "<datei-1>.pdf <user>\n"
        );
        assert!(text(&format!("crash/crash-{now}-2.txt")).contains("<datei-1>.pdf"));
        assert!(text("system.json").contains("\"graphics\": \"unbekannt\""));

        let zip = dir.path().join("package.zip");
        write(&zip, &entries.iter().collect::<Vec<_>>()).expect("written");
        let archive = zip::ZipArchive::new(File::open(&zip).expect("there")).expect("a zip");
        assert_eq!(archive.len(), 5);
        assert!(!dir.path().join("package.zip.part").exists());
    }
}
