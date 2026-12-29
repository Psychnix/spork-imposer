// SPDX-License-Identifier: GPL-3.0-or-later

//! The journal of a hotfolder (spec `hotfolder` 5.2): one JSON line per change of state in
//! `<state_dir>/journal/<hotfolder>.jsonl`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use spork_expr::DateTime;

/// Longest text of a parameter value in the journal, in characters.
pub const MAX_PARAM_CHARS: usize = 200;

const DAY_SECONDS: i64 = 86_400;

/// State of a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    /// Stable and queued.
    Waiting,
    /// The command line runs.
    Running,
    /// Finished.
    Done,
    /// Failed.
    Error,
}

/// One input of a job.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputRecord {
    /// File name relative to the input folder.
    pub name: String,
    /// Size in bytes.
    pub size: u64,
    /// Modification time in nanoseconds since 1970 (UTC).
    #[serde(deserialize_with = "any_integer")]
    pub mtime_ns: i128,
    /// SHA-256 of the content, hexadecimal.
    pub sha256: String,
}

/// Reads an `i128` from any JSON integer, also through the buffer of `#[serde(flatten)]`
/// (`JobSummary` of the control calls), which has no `i128`.
fn any_integer<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<i128, D::Error> {
    struct Visitor;

    impl serde::de::Visitor<'_> for Visitor {
        type Value = i128;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an integer")
        }

        fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<i128, E> {
            Ok(i128::from(v))
        }

        fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<i128, E> {
            Ok(i128::from(v))
        }

        fn visit_i128<E: serde::de::Error>(self, v: i128) -> Result<i128, E> {
            Ok(v)
        }

        fn visit_u128<E: serde::de::Error>(self, v: u128) -> Result<i128, E> {
            i128::try_from(v).map_err(|_| E::custom("integer out of range"))
        }
    }

    deserializer.deserialize_any(Visitor)
}

/// Why a job failed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobError {
    /// Code such as `E_HF_IO`.
    pub code: String,
    /// Values for the message text.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub args: BTreeMap<String, String>,
}

/// Number of findings of a job by severity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issues {
    /// Errors.
    pub error: u32,
    /// Warnings.
    pub warning: u32,
    /// Notes.
    pub info: u32,
}

/// Outcome of a post or error action.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionResult {
    /// Position in `post_actions` or `on_error`.
    pub index: usize,
    /// Whether it succeeded.
    pub ok: bool,
    /// What happened.
    pub message: String,
}

/// One line of the journal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Running number in the file; set by [`Journal::append`].
    pub seq: u64,
    /// Time of the change, UTC, `2026-12-28T14:00:00Z`.
    pub at: String,
    /// Id of the job (UUID v7).
    pub job: String,
    /// The new state.
    pub state: JobState,
    /// Attempt, from 1; 0 before the first.
    pub attempt: u32,
    /// The inputs.
    pub inputs: Vec<InputRecord>,
    /// Time the job became stable, seconds since 1970; `--now` of every attempt.
    pub now: i64,
    /// Resolved parameters.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, String>,
    /// Template of the job.
    pub template: String,
    /// Results, relative to the output folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<String>,
    /// Exit code of the command line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// Why it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<JobError>,
    /// Findings by severity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issues: Option<Issues>,
    /// Duration of the attempt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    /// Actions done so far.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<ActionResult>,
    /// Number of post or error actions the job has to run; set with `Done` or `Error`. A
    /// restart runs those without a result (spec 5.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actions_planned: Option<usize>,
    /// The files the next action works on: the outputs or the inputs in the error folder,
    /// after a `move` at their new place.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub action_files: Vec<String>,
    /// The folder `action_files` are named relative to, once a `move` changed it; without it
    /// the output folder or the error folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_base: Option<String>,
    /// The names of `action_files` relative to the folder they came from, once a `move` (also
    /// one that failed partway) moved them; without them relative to `action_base`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub action_names: Vec<String>,
    /// The error actions wait for the inputs to reach the error folder.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub actions_wait: bool,
    /// The parameters whose values the journal keeps shortened (longer than
    /// [`MAX_PARAM_CHARS`]): an action resumed after a restart must not use them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params_cut: Vec<String>,
    /// The failed job whose inputs this job runs again (`retry`, spec 10.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_of: Option<String>,
    /// Where the inputs, sidecars and data source of a failed job went in the error folder;
    /// set with `Error`. A name already taken there gets a number (`retry` takes them back).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub error_files: Vec<MovedFile>,
    /// `retry` put the inputs of this failed job back: the id their new job gets. A restart
    /// keeps them in the input folder for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retried: Option<String>,
}

/// A file moved out of the input folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovedFile {
    /// Its name in the input folder.
    pub name: String,
    /// Its name in the folder it went to.
    pub to: String,
}

/// A new job id (UUID v7).
#[must_use]
pub fn new_job_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// The first [`MAX_PARAM_CHARS`] characters of a parameter value.
#[must_use]
pub fn cut_param(value: &str) -> String {
    value.chars().take(MAX_PARAM_CHARS).collect()
}

/// `2026-12-28T14:00:00Z` for seconds since 1970.
#[must_use]
pub fn format_utc(unix: i64) -> String {
    DateTime::from_unix(unix, 0)
        .format("%Y-%m-%dT%H:%M:%SZ")
        .unwrap_or_default()
}

/// Seconds since 1970 of a text as [`format_utc`] writes it.
#[must_use]
pub fn parse_utc(text: &str) -> Option<i64> {
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    // Days since 1970 (proleptic Gregorian; H. Hinnant's algorithm).
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let unix = days * DAY_SECONDS + hour * 3600 + minute * 60 + second;
    // Rejects other layouts and dates that do not exist.
    (format_utc(unix) == text).then_some(unix)
}

/// SHA-256 of a file, hexadecimal.
///
/// # Errors
/// If the file cannot be read.
pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buffer[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn journal_path(state_dir: &Path, hotfolder: &str) -> PathBuf {
    state_dir.join("journal").join(format!("{hotfolder}.jsonl"))
}

/// What a journal file holds.
struct Content {
    entries: Vec<Entry>,
    /// Bytes up to the end of the last good line.
    valid_len: u64,
    /// Whether the last good line has no line end.
    unterminated: bool,
}

fn read(path: &Path) -> io::Result<Content> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    let mut content = Content {
        entries: Vec::new(),
        valid_len: 0,
        unterminated: false,
    };
    let mut lines = bytes
        .split_inclusive(|&b| b == b'\n')
        .enumerate()
        .peekable();
    let mut end = 0_u64;
    while let Some((number, line)) = lines.next() {
        end += line.len() as u64;
        match serde_json::from_slice::<Entry>(line) {
            Ok(entry) => {
                content.entries.push(entry);
                content.valid_len = end;
                content.unterminated = !line.ends_with(b"\n");
            }
            // A crash while writing leaves only the last line broken.
            Err(_) if lines.peek().is_none() => {}
            Err(e) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{}: line {}: {e}", path.display(), number + 1),
                ));
            }
        }
    }
    Ok(content)
}

fn next_seq(entries: &[Entry]) -> u64 {
    entries.iter().map(|e| e.seq).max().map_or(1, |s| s + 1)
}

/// Makes a new or renamed file name durable; Windows has no such call for folders.
fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

/// The callback of a [`JournalListener`]: name of the hotfolder and the line.
pub type OnLine = dyn Fn(&str, &Entry) + Send + Sync;

/// Told of every line a journal wrote, with the name of the hotfolder.
#[derive(Clone)]
pub struct JournalListener(pub Arc<OnLine>);

impl std::fmt::Debug for JournalListener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("JournalListener")
    }
}

/// The open journal of one hotfolder. Only the owner of the state folder writes it.
#[derive(Debug)]
pub struct Journal {
    state_dir: PathBuf,
    name: String,
    /// `None` after a compaction that could not open the file again.
    file: Option<File>,
    len: u64,
    next_seq: u64,
    listener: Option<JournalListener>,
}

impl Journal {
    /// Opens or creates the journal. A broken last line is cut off.
    ///
    /// # Errors
    /// If the file cannot be opened, or `InvalidData` for a broken line before the last.
    pub fn open(state_dir: &Path, hotfolder_name: &str) -> io::Result<Self> {
        let path = journal_path(state_dir, hotfolder_name);
        let dir = state_dir.join("journal");
        fs::create_dir_all(&dir)?;
        let content = read(&path)?;
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)?;
        let mut len = content.valid_len;
        file.set_len(len)?;
        if content.unterminated {
            file.seek(SeekFrom::Start(len))?;
            file.write_all(b"\n")?;
            len += 1;
        }
        file.sync_all()?;
        sync_dir(&dir)?;
        Ok(Self {
            state_dir: state_dir.to_path_buf(),
            name: hotfolder_name.to_owned(),
            file: Some(file),
            len,
            next_seq: next_seq(&content.entries),
            listener: None,
        })
    }

    /// Sets who is told of every line written from now on.
    pub fn set_listener(&mut self, listener: Option<JournalListener>) {
        self.listener = listener;
    }

    /// Reads a journal without changing it: the entries and the next `seq`.
    ///
    /// # Errors
    /// As [`Journal::open`].
    pub fn load(state_dir: &Path, hotfolder_name: &str) -> io::Result<(Vec<Entry>, u64)> {
        let entries = read(&journal_path(state_dir, hotfolder_name))?.entries;
        let next = next_seq(&entries);
        Ok((entries, next))
    }

    /// Writes an entry with the next `seq` and cut parameter values, and syncs it.
    ///
    /// # Errors
    /// If it cannot be written; the file then stays as before.
    pub fn append(&mut self, mut entry: Entry) -> io::Result<()> {
        entry.seq = self.next_seq;
        for (name, value) in &mut entry.params {
            if value.chars().count() > MAX_PARAM_CHARS {
                *value = cut_param(value);
                if !entry.params_cut.contains(name) {
                    entry.params_cut.push(name.clone());
                }
            }
        }
        entry.params_cut.sort();
        let mut line = serde_json::to_vec(&entry)?;
        line.push(b'\n');
        let Some(file) = self.file.as_mut() else {
            return Err(io::Error::other("journal closed"));
        };
        let written = file
            .seek(SeekFrom::Start(self.len))
            .and_then(|_| file.write_all(&line))
            .and_then(|()| file.sync_data());
        if let Err(e) = written {
            // A partial line would end up in the middle of the file.
            let _ = file.set_len(self.len);
            return Err(e);
        }
        self.len += line.len() as u64;
        self.next_seq += 1;
        if let Some(listener) = &self.listener {
            (listener.0)(&self.name, &entry);
        }
        Ok(())
    }

    /// [`compact`] for an open journal; `seq` goes on counting.
    ///
    /// The journal is closed first, because Windows does not replace a file that is open.
    ///
    /// # Errors
    /// As [`compact`]; the journal is then closed and has to be opened again.
    pub fn compact(mut self, retention_days: u32, now_unix: i64) -> io::Result<Self> {
        self.compact_open(retention_days, now_unix)?;
        Ok(self)
    }

    /// [`compact`] for a journal that stays in use; `seq` goes on counting.
    ///
    /// # Errors
    /// As [`compact`]. If the file cannot be opened again, every later [`Journal::append`]
    /// fails until a restart.
    pub fn compact_open(&mut self, retention_days: u32, now_unix: i64) -> io::Result<()> {
        // Windows does not replace a file that is open.
        drop(self.file.take());
        let compacted = compact(&self.state_dir, &self.name, retention_days, now_unix);
        let reopened = Self::open(&self.state_dir, &self.name)?;
        self.file = reopened.file;
        self.len = reopened.len;
        self.next_seq = self.next_seq.max(reopened.next_seq);
        compacted
    }
}

/// The last entry of every job, in the order in which the jobs first appear. For waiting jobs
/// that is the order in which they became stable.
#[must_use]
pub fn last_states(entries: &[Entry]) -> Vec<Entry> {
    let mut at: BTreeMap<&str, usize> = BTreeMap::new();
    let mut out: Vec<Entry> = Vec::new();
    for entry in entries {
        match at.get(entry.job.as_str()) {
            Some(&i) => out[i] = entry.clone(),
            None => {
                at.insert(&entry.job, out.len());
                out.push(entry.clone());
            }
        }
    }
    out
}

/// Whether actions of a finished or failed job still have to run: they wait for the inputs, or
/// a planned action has no result.
#[must_use]
pub fn actions_unfinished(entry: &Entry) -> bool {
    entry.actions_wait
        || entry.actions_planned.is_some_and(|planned| {
            (0..planned).any(|i| !entry.actions.iter().any(|a| a.index == i))
        })
}

/// Rewrites a journal without the finished and failed jobs whose last entry is older than
/// `retention_days` and whose actions are all done; 0 keeps everything. A [`Journal`] that is open for this file must use
/// [`Journal::compact`] instead.
///
/// # Errors
/// If the file cannot be read or replaced.
pub fn compact(
    state_dir: &Path,
    hotfolder_name: &str,
    retention_days: u32,
    now_unix: i64,
) -> io::Result<()> {
    if retention_days == 0 {
        return Ok(());
    }
    let path = journal_path(state_dir, hotfolder_name);
    let entries = read(&path)?.entries;
    let limit = now_unix.saturating_sub(i64::from(retention_days) * DAY_SECONDS);
    let dropped: BTreeSet<String> = last_states(&entries)
        .into_iter()
        .filter(|e| matches!(e.state, JobState::Done | JobState::Error))
        // An unreadable time keeps the job.
        .filter(|e| parse_utc(&e.at).is_some_and(|at| at < limit))
        // A restart still has to run its missing actions.
        .filter(|e| !actions_unfinished(e))
        .map(|e| e.job)
        .collect();
    if dropped.is_empty() {
        return Ok(());
    }
    let temporary = path.with_extension("jsonl.tmp");
    let mut file = File::create(&temporary)?;
    for entry in entries.iter().filter(|e| !dropped.contains(&e.job)) {
        let mut line = serde_json::to_vec(entry)?;
        line.push(b'\n');
        file.write_all(&line)?;
    }
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, &path)?;
    sync_dir(&state_dir.join("journal"))
}
