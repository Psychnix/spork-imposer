// SPDX-License-Identifier: GPL-3.0-or-later

//! What all commands share: the global options, language, render context, library, the error
//! type with its exit codes (spec `cli` 2) and the report (spec `cli` 4).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use clap::{Args, ValueEnum};
use serde_json::{Map, Value, json};
use spork_i18n::{I18n, Lang};
use spork_library::{Library, LibraryDirs, TeamDir};
use spork_model::{Issue, IssueLoc, JobStats, RenderContext, Severity, analysis::sha256_of};

/// Exit code: everything fine.
pub const EXIT_OK: u8 = 0;
/// Exit code: a finding with severity error (or warning with `--fail-on warning`).
pub const EXIT_CHECK: u8 = 1;
/// Exit code: wrong arguments, missing or unreadable input.
pub const EXIT_INPUT: u8 = 2;
/// Exit code: the output cannot be written.
pub const EXIT_IO: u8 = 3;
/// Exit code: a crash of a worker or an unexpected error.
pub const EXIT_INTERNAL: u8 = 4;

/// The severity from which findings fail the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum FailOn {
    /// Only errors (the default).
    Error,
    /// Warnings as well.
    Warning,
}

/// Options of every command.
#[derive(Clone, Debug, Args)]
pub struct Global {
    /// Print one JSON object on stdout instead of text.
    #[arg(long, global = true)]
    pub json: bool,
    /// Language of messages: de or en (default: from LC_ALL, LC_MESSAGES, LANG, else de).
    #[arg(long, global = true, value_name = "LANG")]
    pub lang: Option<String>,
    /// Team folder of the library; may be repeated.
    #[arg(long = "library-dir", global = true, value_name = "DIR")]
    pub library_dir: Vec<PathBuf>,
    /// Do not read the user folder of the library (reproducible runs).
    #[arg(long, global = true)]
    pub no_user_library: bool,
    /// Time of the run as ISO 8601 with Z or an offset, e.g. 2026-12-09T14:30:00+01:00
    /// (default: SOURCE_DATE_EPOCH, else the system clock).
    #[arg(long, global = true, value_name = "TIME")]
    pub now: Option<String>,
    /// User name for the marks.
    #[arg(long, global = true, value_name = "NAME")]
    pub user: Option<String>,
    /// Host name for the marks.
    #[arg(long, global = true, value_name = "NAME")]
    pub host: Option<String>,
    /// Severity from which the run fails with exit code 1.
    #[arg(long = "fail-on", global = true, value_enum, value_name = "SEVERITY")]
    pub fail_on: Option<FailOn>,
}

/// A failed command: the exit code, the message and the findings that go with it.
#[derive(Debug)]
pub struct Failure {
    /// Exit code 1 to 4.
    pub code: u8,
    /// What went wrong, for stderr and the JSON report.
    pub message: String,
    /// Findings that explain it.
    pub issues: Vec<Issue>,
}

impl Failure {
    fn new(code: u8, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            issues: Vec::new(),
        }
    }

    /// Exit code 1: findings with severity error; the message is empty.
    #[must_use]
    pub fn check(issues: Vec<Issue>) -> Self {
        Self {
            code: EXIT_CHECK,
            message: String::new(),
            issues,
        }
    }

    /// Exit code 1: a check without findings that fails the run.
    #[must_use]
    pub fn unmet(message: impl Into<String>) -> Self {
        Self::new(EXIT_CHECK, message)
    }

    /// Exit code 2: wrong arguments or input.
    #[must_use]
    pub fn input(message: impl Into<String>) -> Self {
        Self::new(EXIT_INPUT, message)
    }

    /// Exit code 3: the output cannot be written.
    #[must_use]
    pub fn io(message: impl Into<String>) -> Self {
        Self::new(EXIT_IO, message)
    }

    /// Exit code 4: an unexpected failure.
    #[must_use]
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(EXIT_INTERNAL, message)
    }

    /// Adds findings.
    #[must_use]
    pub fn with_issues(mut self, issues: Vec<Issue>) -> Self {
        self.issues = issues;
        self
    }

    /// A command that comes with a later milestone.
    #[must_use]
    pub fn later(what: &str, milestone: &str) -> Self {
        Self::input(format!(
            "{what} comes with {milestone} and is not available yet"
        ))
    }
}

/// A file a command wrote.
#[derive(Clone, Debug, PartialEq)]
pub struct FileReport {
    /// Path as given or relative to the working folder.
    pub path: String,
    /// What it is: `pdf`, `png`, `job`, `jdf` …
    pub kind: &'static str,
    /// Pages of a PDF.
    pub pages: Option<u64>,
    /// SHA-256 of the content, lowercase hex; `None` for a file that is only planned.
    pub sha256: Option<String>,
}

impl FileReport {
    /// Describes the file at `path`, hashing its content.
    ///
    /// # Errors
    /// Exit code 3 when the file cannot be read back.
    pub fn of(path: &Path, kind: &'static str, pages: Option<u64>) -> Result<Self, Failure> {
        let file = std::fs::File::open(path)
            .map_err(|e| Failure::io(format!("cannot read back {}: {e}", path.display())))?;
        let (sha256, _) = sha256_of(file)
            .map_err(|e| Failure::io(format!("cannot read back {}: {e}", path.display())))?;
        Ok(Self {
            path: path.display().to_string(),
            kind,
            pages,
            sha256: Some(sha256),
        })
    }

    /// Describes a file that `--dry-run` plans but does not write.
    #[must_use]
    pub fn planned(path: &Path, kind: &'static str, pages: Option<u64>) -> Self {
        Self {
            path: path.display().to_string(),
            kind,
            pages,
            sha256: None,
        }
    }

    fn json(&self) -> Value {
        let mut file = Map::new();
        file.insert("path".into(), json!(self.path));
        file.insert("kind".into(), json!(self.kind));
        if let Some(pages) = self.pages {
            file.insert("pages".into(), json!(pages));
        }
        if let Some(sha256) = &self.sha256 {
            file.insert("sha256".into(), json!(sha256));
        }
        Value::Object(file)
    }
}

/// What a command achieved.
#[derive(Debug, Default)]
pub struct Outcome {
    /// Files written.
    pub files: Vec<FileReport>,
    /// Findings of the command.
    pub issues: Vec<Issue>,
    /// Statistics of the imposition, if there was one.
    pub stats: Option<JobStats>,
    /// Command-specific fields of the JSON report.
    pub extra: Map<String, Value>,
    /// The text for stdout (one entry per line) when not in JSON mode.
    pub text: Vec<String>,
}

impl Outcome {
    /// Adds a text line.
    pub fn line(&mut self, line: impl Into<String>) {
        self.text.push(line.into());
    }

    /// Adds a command-specific JSON field.
    pub fn field(&mut self, name: &str, value: Value) {
        self.extra.insert(name.to_owned(), value);
    }
}

/// The settings every command needs.
#[derive(Debug)]
pub struct Ctx {
    /// The global options.
    pub global: Global,
    /// Language of messages.
    pub lang: Lang,
    /// All messages.
    pub i18n: I18n,
    /// Time, user and host of the run.
    pub context: RenderContext,
    /// Name of the command, for the report.
    pub command: &'static str,
}

impl Ctx {
    /// Reads the global options.
    ///
    /// # Errors
    /// Exit code 2 for a language, time or similar value that cannot be read.
    pub fn new(global: Global, command: &'static str) -> Result<Self, Failure> {
        let lang = language(global.lang.as_deref())?;
        let context = render_context(&global)?;
        Ok(Self {
            global,
            lang,
            i18n: I18n::new(),
            context,
            command,
        })
    }

    /// The text of a finding in the language of the run.
    #[must_use]
    pub fn message(&self, issue: &Issue) -> String {
        self.i18n.issue(self.lang, issue)
    }

    /// The library of the run: built-in, team folders from `--library-dir`, user folder.
    #[must_use]
    pub fn library(&self) -> Library {
        Library::load(&self.library_dirs())
    }

    /// The folders of the library of the run.
    #[must_use]
    pub fn library_dirs(&self) -> LibraryDirs {
        LibraryDirs {
            team: self
                .global
                .library_dir
                .iter()
                .map(|path| TeamDir {
                    path: path.clone(),
                    read_only: false,
                })
                .collect(),
            user: if self.global.no_user_library {
                None
            } else {
                user_library_dir()
            },
        }
    }

    /// Whether the findings fail the run.
    #[must_use]
    pub fn fails(&self, issues: &[Issue]) -> bool {
        let level = match self.global.fail_on {
            Some(FailOn::Warning) => Severity::Warning,
            _ => Severity::Error,
        };
        issues.iter().any(|i| i.severity >= level)
    }
}

/// The user folder of the library: `<data folder>/spork-imposer/library`, where the data
/// folder is `$XDG_DATA_HOME` or `~/.local/share` (Linux), `~/Library/Application Support`
/// (macOS) or `%APPDATA%` (Windows). `None` when the home folder is unknown.
#[must_use]
pub fn user_library_dir() -> Option<PathBuf> {
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(windows) {
        var("APPDATA")?
    } else if cfg!(target_os = "macos") {
        var("HOME")?.join("Library").join("Application Support")
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local").join("share")))?
    };
    Some(base.join("spork-imposer").join("library"))
}

fn language(option: Option<&str>) -> Result<Lang, Failure> {
    if let Some(tag) = option {
        return Lang::from_tag(tag)
            .ok_or_else(|| Failure::input(format!("unknown language `{tag}`; use de or en")));
    }
    for name in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(name)
            && !value.is_empty()
        {
            let tag = value.split(['.', '@']).next().unwrap_or_default();
            return Ok(Lang::from_tag(tag).unwrap_or_default());
        }
    }
    Ok(Lang::De)
}

fn render_context(global: &Global) -> Result<RenderContext, Failure> {
    let (now, offset) = if let Some(text) = &global.now {
        parse_iso8601(text).map_err(|e| Failure::input(format!("--now: {e}")))?
    } else if let Ok(text) = std::env::var("SOURCE_DATE_EPOCH") {
        let seconds = text
            .trim()
            .parse::<i64>()
            .map_err(|_| Failure::input("SOURCE_DATE_EPOCH is not a number of seconds"))?;
        (seconds, 0)
    } else {
        // The only place of the programme that reads the system clock (spec `cli` 1): the
        // fallback for runs without `--now`.
        let elapsed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
        (elapsed, 0)
    };
    Ok(RenderContext {
        now,
        utc_offset_minutes: offset,
        user: global.user.clone().unwrap_or_default(),
        host: global.host.clone().unwrap_or_default(),
    })
}

/// Reads `YYYY-MM-DD`, `YYYY-MM-DDTHH:MM[:SS[.f]]Z` or the same with `±hh[:mm]`. Returns the
/// seconds since 1970 (UTC) and the offset in minutes. A date without time means midnight UTC;
/// a time without zone is refused, because the run would depend on the machine.
///
/// # Errors
/// A text that is not one of these forms.
pub fn parse_iso8601(text: &str) -> Result<(i64, i32), String> {
    let bad = || format!("`{text}` is not an ISO 8601 time like 2026-12-09T14:30:00+01:00");
    let text = text.trim();
    let number = |s: &str, digits: usize| -> Result<i64, String> {
        if s.len() == digits && s.bytes().all(|b| b.is_ascii_digit()) {
            s.parse().map_err(|_| bad())
        } else {
            Err(bad())
        }
    };
    let (date, rest) = match text.split_once(['T', 't', ' ']) {
        Some((d, r)) => (d, Some(r)),
        None => (text, None),
    };
    let mut parts = date.split('-');
    let (Some(y), Some(m), Some(d), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(bad());
    };
    let (year, month, day) = (number(y, 4)?, number(m, 2)?, number(d, 2)?);
    if !(1..=12).contains(&month) || !(1..=days_in_month(year, month)).contains(&day) {
        return Err(bad());
    }
    let Some(rest) = rest else {
        return Ok((days_from_civil(year, month, day) * 86_400, 0));
    };
    let (clock, offset) = if let Some(clock) = rest.strip_suffix(['Z', 'z']) {
        (clock, 0)
    } else if let Some(at) = rest.rfind(['+', '-']) {
        let (clock, zone) = rest.split_at(at);
        let sign = if zone.starts_with('-') { -1 } else { 1 };
        let zone = &zone[1..];
        let (h, m) = match zone.split_once(':') {
            Some((h, m)) => (number(h, 2)?, number(m, 2)?),
            None if zone.len() == 4 => (number(&zone[..2], 2)?, number(&zone[2..], 2)?),
            None => (number(zone, 2)?, 0),
        };
        if h > 23 || m > 59 {
            return Err(bad());
        }
        (clock, sign * i32::try_from(h * 60 + m).map_err(|_| bad())?)
    } else {
        return Err(format!("{} (the zone is missing)", bad()));
    };
    let mut fields = clock.split(':');
    let hour = number(fields.next().ok_or_else(bad)?, 2)?;
    let minute = number(fields.next().ok_or_else(bad)?, 2)?;
    let second = match fields.next() {
        Some(s) => {
            // A fraction of a second is allowed and dropped.
            let whole = s.split_once(['.', ',']).map_or(s, |(w, _)| w);
            number(whole, 2)?
        }
        None => 0,
    };
    if fields.next().is_some() || hour > 23 || minute > 59 || second > 60 {
        return Err(bad());
    }
    let local = days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second;
    Ok((local - i64::from(offset) * 60, offset))
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 31,
    }
}

/// Days since 1970-01-01 of a civil date (proleptic Gregorian calendar).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

// ---------------------------------------------------------------------------------------------
// Report

/// A short description of where a finding sits.
#[must_use]
pub fn describe_location(location: &IssueLoc) -> String {
    match location {
        IssueLoc::Job => "job".to_owned(),
        IssueLoc::Source { id } => format!("source {id}"),
        IssueLoc::Page { id } => format!("page {id}"),
        IssueLoc::Product { id } => format!("product {id}"),
        IssueLoc::Part { id } => format!("part {id}"),
        IssueLoc::Layout { id } => format!("layout {id}"),
        IssueLoc::Sheet { layout, index } => format!("layout {layout}, sheet {}", index + 1),
        IssueLoc::Slot {
            layout,
            sheet,
            slot,
        } => format!(
            "layout {layout}, sheet {}, slot {} {:?}",
            sheet + 1,
            slot.index,
            slot.side
        ),
        IssueLoc::Mark { layout, id } => format!("layout {layout}, mark {id}"),
        IssueLoc::Field { path } => format!("{:?} {}", path.target, path.pointer),
    }
}

fn severity_word(severity: Severity) -> &'static str {
    match severity {
        Severity::Info => "info",
        Severity::Warning => "warning",
        Severity::Error => "error",
    }
}

/// The finding as a JSON object with its text in the language of the run.
fn issue_json(ctx: &Ctx, issue: &Issue) -> Value {
    let mut map = Map::new();
    map.insert("severity".into(), json!(severity_word(issue.severity)));
    map.insert("code".into(), json!(issue.code.as_str()));
    map.insert("message".into(), json!(ctx.message(issue)));
    map.insert(
        "location".into(),
        serde_json::to_value(&issue.location).unwrap_or(Value::Null),
    );
    map.insert("args".into(), json!(issue.args));
    Value::Object(map)
}

/// The report of spec `cli` 4 as one JSON object, and the exit code it stands for.
fn report(ctx: &Ctx, result: &Result<Outcome, Failure>) -> (Value, u8) {
    let mut out = Map::new();
    out.insert("command".into(), json!(ctx.command));
    let (code, files, issues, stats, extra, error) = match result {
        Ok(outcome) => {
            let code = if ctx.fails(&outcome.issues) {
                EXIT_CHECK
            } else {
                EXIT_OK
            };
            (
                code,
                outcome.files.as_slice(),
                outcome.issues.as_slice(),
                outcome.stats,
                Some(&outcome.extra),
                None,
            )
        }
        Err(failure) => (
            failure.code,
            [].as_slice(),
            failure.issues.as_slice(),
            None,
            None,
            Some(failure.message.as_str()),
        ),
    };
    out.insert("ok".into(), json!(code == EXIT_OK));
    out.insert("exit_code".into(), json!(code));
    if let Some(message) = error.filter(|m| !m.is_empty()) {
        out.insert("error".into(), json!(message));
    }
    out.insert(
        "files".into(),
        Value::Array(files.iter().map(FileReport::json).collect()),
    );
    out.insert(
        "issues".into(),
        Value::Array(issues.iter().map(|i| issue_json(ctx, i)).collect()),
    );
    if let Some(stats) = stats {
        out.insert(
            "stats".into(),
            serde_json::to_value(stats).unwrap_or(Value::Null),
        );
    }
    for (name, value) in extra.into_iter().flatten() {
        out.insert(name.clone(), value.clone());
    }
    (Value::Object(out), code)
}

/// Prints the result and returns the exit code: the JSON report on stdout with `--json`,
/// otherwise the text of the command on stdout; findings and errors on stderr.
pub fn finish(ctx: &Ctx, result: &Result<Outcome, Failure>) -> u8 {
    let (value, code) = report(ctx, result);
    let issues = match result {
        Ok(outcome) => outcome.issues.as_slice(),
        Err(failure) => failure.issues.as_slice(),
    };
    if ctx.global.json {
        let mut text = serde_json::to_string_pretty(&value).unwrap_or_default();
        text.push('\n');
        print_stdout(&text);
    } else if let Ok(outcome) = result {
        let mut text = String::new();
        for line in &outcome.text {
            let _ = writeln!(text, "{line}");
        }
        print_stdout(&text);
    }
    // Findings and errors are diagnostics: stderr, in both modes.
    if !ctx.global.json {
        for issue in issues {
            eprintln!(
                "{}: {}: {} ({})",
                severity_word(issue.severity),
                issue.code,
                ctx.message(issue),
                describe_location(&issue.location)
            );
        }
    }
    if let Err(failure) = result
        && !failure.message.is_empty()
    {
        eprintln!("spork {}: {}", ctx.command, failure.message);
    }
    if code == EXIT_CHECK && result.is_ok() && !ctx.global.json {
        eprintln!("spork {}: the findings above fail the run", ctx.command);
    }
    code
}

fn print_stdout(text: &str) {
    use std::io::Write as _;
    let mut out = std::io::stdout().lock();
    // A closed pipe is not an error of ours.
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
}

/// Whether any finding is an error.
#[must_use]
pub fn has_errors(issues: &[Issue]) -> bool {
    issues.iter().any(|i| i.severity == Severity::Error)
}

/// The findings without repeats, in the order they first occur.
#[must_use]
pub fn dedup_issues(issues: impl IntoIterator<Item = Issue>) -> Vec<Issue> {
    let mut out: Vec<Issue> = Vec::new();
    for issue in issues {
        if !out.contains(&issue) {
            out.push(issue);
        }
    }
    out
}

/// A line that counts the findings by severity, e.g. `1 error, 2 warnings, 0 notes`.
#[must_use]
pub fn count_line(issues: &[Issue]) -> String {
    let n = |s: Severity| issues.iter().filter(|i| i.severity == s).count();
    format!(
        "{} error(s), {} warning(s), {} note(s)",
        n(Severity::Error),
        n(Severity::Warning),
        n(Severity::Info)
    )
}

/// Reads a text file; exit code 2 when it is missing or unreadable.
///
/// # Errors
/// See above.
pub fn read_text(path: &Path, what: &str) -> Result<String, Failure> {
    std::fs::read_to_string(path)
        .map_err(|e| Failure::input(format!("cannot read {what} {}: {e}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_times() {
        // 2026-12-09 14:30:00 at +01:00 is 13:30:00 UTC.
        assert_eq!(
            parse_iso8601("2026-12-09T14:30:00+01:00"),
            Ok((1_796_823_000, 60))
        );
        assert_eq!(
            parse_iso8601("2026-12-09T13:30:00Z"),
            Ok((1_796_823_000, 0))
        );
        assert_eq!(parse_iso8601("2026-12-09T13:30Z"), Ok((1_796_823_000, 0)));
        assert_eq!(
            parse_iso8601("2026-12-09T08:30:00-0500"),
            Ok((1_796_823_000, -300))
        );
        assert_eq!(
            parse_iso8601("2026-12-09T14:30:00.250+01"),
            Ok((1_796_823_000, 60))
        );
        assert_eq!(parse_iso8601("1970-01-01"), Ok((0, 0)));
        assert_eq!(parse_iso8601("1970-01-02T00:00:00Z"), Ok((86_400, 0)));
        assert_eq!(
            parse_iso8601("2024-02-29T00:00:00Z").unwrap().0,
            1_709_164_800
        );
        for bad in [
            "",
            "gestern",
            "2026-12-09T14:30:00",
            "2026-13-09T00:00:00Z",
            "2026-02-30T00:00:00Z",
            "2026-12-09T25:00:00Z",
            "2026-12-09T14:30:00+25:00",
            "2026-12-9T14:30Z",
        ] {
            assert!(parse_iso8601(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn languages() {
        assert_eq!(language(Some("en")).unwrap(), Lang::En);
        assert_eq!(language(Some("de_DE")).unwrap(), Lang::De);
        assert!(language(Some("fr")).is_err());
    }
}
