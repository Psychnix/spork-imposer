// SPDX-License-Identifier: GPL-3.0-or-later

//! One attempt of a job (spec `hotfolder` 5.3): the call of `spork impose`, its limits, the
//! takeover of the results and the files of a failed job.
//!
//! The service reads no PDF. It knows the command line only by its arguments, exit code and
//! JSON report.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::config::{Language, ServiceConfig};
use crate::journal::{Issues, format_utc};
use crate::params::Origin;
use crate::retry::Outcome;

/// The report of a successful attempt in the staging folder; it marks the attempt as done.
pub const RESULT_FILE: &str = "result.json";
/// Where [`commit`] notes which result goes where, so that it can be repeated.
const COMMIT_FILE: &str = "commit.json";
/// The folder below `staging` that the CLI writes into. The files of the runtime stay beside it,
/// so a result named like one of them cannot clash.
const OUT_DIR: &str = "out";

/// The folder of an attempt that the CLI writes its results into.
#[must_use]
pub fn out_dir(staging: &Path) -> PathBuf {
    staging.join(OUT_DIR)
}
/// The key of the commit note that holds the folder of the results; no result has this name.
const SET_KEY: &str = "";
/// Stderr that is kept, in bytes.
const MAX_STDERR: usize = 64 * 1024;
/// Stdout that is kept, in bytes.
const MAX_STDOUT: usize = 64 * 1024 * 1024;
/// Time between two looks at the child.
const POLL: Duration = Duration::from_millis(50);
/// The variables of the service that the command line gets, if they are set.
const INHERITED: &[&str] = &[
    "PATH",
    "HOME",
    "TMPDIR",
    "LANG",
    // The user folder of the library of the service account (`spork` finds it there).
    #[cfg(windows)]
    "APPDATA",
    #[cfg(all(unix, not(target_os = "macos")))]
    "XDG_DATA_HOME",
    #[cfg(windows)]
    "SYSTEMROOT",
    #[cfg(windows)]
    "TEMP",
    #[cfg(windows)]
    "TMP",
];

/// Everything one attempt of a job needs. All paths are absolute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobSpec {
    /// Name of the hotfolder.
    pub hotfolder: String,
    /// Id of the job.
    pub job: String,
    /// The inputs, in the order of the command line.
    pub inputs: Vec<PathBuf>,
    /// Asset id or path of the template.
    pub template: String,
    /// Parameter values, not cut.
    pub params: BTreeMap<String, String>,
    /// Output profile.
    pub profile: Option<String>,
    /// Data source for variable data.
    pub data: Option<PathBuf>,
    /// Page selection by input file name.
    pub pages: BTreeMap<String, String>,
    /// File name pattern with the hotfolder variables already filled in.
    pub output_pattern: Option<String>,
    /// Time the job became stable; `--now` of every attempt.
    pub now: i64,
    /// Number of the attempt, from 1.
    pub attempt: u32,
    /// Folder below the output folder.
    pub output_subdir: Option<String>,
    /// Folder where the inputs lie after the job: `done.dir`, or `input_dir` when they are
    /// deleted. Job tickets name the sources there (`--source-dir`).
    pub source_dir: Option<PathBuf>,
}

/// The limits of one attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Longest duration.
    pub timeout: Duration,
    /// Largest memory use in MB; 0 means no limit.
    pub memory_mb: u64,
}

/// How an attempt ended.
#[derive(Clone, Debug)]
pub struct AttemptResult {
    /// `Exit(0)` is success.
    pub outcome: Outcome,
    /// The JSON report of the command line, if stdout held one.
    pub json: Option<Value>,
    /// How long it ran.
    pub duration: Duration,
    /// The first 64 KB of stderr. It never goes into a file.
    pub stderr: Vec<u8>,
}

impl AttemptResult {
    /// A result of an attempt that did not start.
    #[must_use]
    pub fn without_run(outcome: Outcome) -> Self {
        Self {
            outcome,
            json: None,
            duration: Duration::ZERO,
            stderr: Vec::new(),
        }
    }
}

/// The call of `spork impose` for one attempt. The CLI writes into and works in
/// [`out_dir`] of `staging`, and the
/// environment holds only the variables of spec 5.3.2.
#[must_use]
pub fn command(
    service: &ServiceConfig,
    cli: &Path,
    extra_args: &[String],
    spec: &JobSpec,
    staging: &Path,
) -> Command {
    let mut command = Command::new(cli);
    command.arg("impose");
    // `=` keeps a value that starts with `-` from being read as an option.
    command.arg(format!("--template={}", spec.template));
    command.args(&spec.inputs);
    command.arg("-o").arg(out_dir(staging));
    command.arg("--json");
    command.arg("--now").arg(format_utc(spec.now));
    command.arg("--lang").arg(match service.language {
        Language::De => "de",
        Language::En => "en",
    });
    if let Some(profile) = &spec.profile {
        command.arg(format!("--profile={profile}"));
    }
    if let Some(data) = &spec.data {
        command.arg("--data").arg(data);
    }
    if let Some(dir) = &spec.source_dir {
        command.arg("--source-dir").arg(dir);
    }
    for dir in &service.library_dirs {
        command.arg("--library-dir").arg(dir);
    }
    if !service.password_file.as_os_str().is_empty() {
        command.arg("--password-file").arg(&service.password_file);
    }
    for (name, value) in &spec.params {
        // A name that starts with `/` would change a field of the job.
        if !name.starts_with('/') {
            command.arg(format!("--set={name}={value}"));
        }
    }
    if let Some(pattern) = &spec.output_pattern {
        let json = Value::String(pattern.clone()).to_string();
        command.arg(format!("--set=/output/file_name={json}"));
    }
    for (file, range) in &spec.pages {
        command.arg(format!("--pages={file}={range}"));
    }
    command.args(extra_args);
    command.current_dir(out_dir(staging));
    inherit_env(&mut command);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// Clears the environment of `command` and passes on only the variables of spec 5.3.2.
pub(crate) fn inherit_env(command: &mut Command) {
    command.env_clear();
    for name in INHERITED {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
}

/// Reads a pipe to its end so that the child never blocks; keeps at most `limit` bytes.
pub(crate) fn drain(
    pipe: Option<impl Read + Send + 'static>,
    limit: usize,
) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut kept = Vec::new();
        if let Some(mut pipe) = pipe {
            let mut buffer = [0_u8; 8192];
            loop {
                match pipe.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => {
                        let room = limit.saturating_sub(kept.len());
                        kept.extend_from_slice(&buffer[..n.min(room)]);
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        }
        kept
    })
}

#[cfg(target_os = "linux")]
#[allow(unsafe_code, reason = "setrlimit between fork and exec")]
fn limit_before_spawn(command: &mut Command, memory_mb: u64) {
    use std::os::unix::process::CommandExt as _;
    if memory_mb == 0 {
        return;
    }
    let bytes = memory_mb.saturating_mul(1024 * 1024);
    let limit = libc::rlimit {
        rlim_cur: bytes as libc::rlim_t,
        rlim_max: bytes as libc::rlim_t,
    };
    // SAFETY: the closure only calls `setrlimit`, which is async-signal-safe, and reads the
    // errno; it allocates nothing.
    unsafe {
        command.pre_exec(move || {
            if libc::setrlimit(libc::RLIMIT_AS, &raw const limit) == 0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        });
    }
}

#[cfg(not(target_os = "linux"))]
fn limit_before_spawn(_command: &mut Command, _memory_mb: u64) {}

/// The job object that holds the memory limit of a child; closing it ends the child.
#[cfg(windows)]
struct JobObject(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for JobObject {
    #[allow(unsafe_code, reason = "closes the handle of the job object")]
    fn drop(&mut self) {
        // SAFETY: the handle is valid and closed once.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

/// Puts a child into a job object with a memory limit. The child runs for a short moment
/// before it is assigned; what it allocates then is not counted against the limit.
#[cfg(windows)]
#[allow(unsafe_code, reason = "the Win32 calls of job objects")]
fn limit_after_spawn(child: &Child, memory_mb: u64) -> io::Result<Option<JobObject>> {
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
    };
    if memory_mb == 0 {
        return Ok(None);
    }
    let bytes = usize::try_from(memory_mb.saturating_mul(1024 * 1024)).unwrap_or(usize::MAX);
    // SAFETY: the handles are checked or owned, and the structure outlives the call that
    // reads it, with its size given.
    unsafe {
        let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = JobObject(handle);
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        info.ProcessMemoryLimit = bytes;
        if SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            u32::try_from(size_of_val(&info)).unwrap_or(u32::MAX),
        ) == 0
            || AssignProcessToJobObject(job.0, child.as_raw_handle().cast()) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Some(job))
    }
}

#[cfg(not(windows))]
#[allow(clippy::unnecessary_wraps)] // the same shape as on Windows
fn limit_after_spawn(_child: &Child, _memory_mb: u64) -> io::Result<Option<()>> {
    Ok(None)
}

/// The physical memory footprint of a process in bytes.
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "proc_pid_rusage reads the memory of the child")]
fn footprint(pid: u32) -> Option<u64> {
    let pid = libc::c_int::try_from(pid).ok()?;
    // SAFETY: the structure is plain numbers of the flavour that is asked for and outlives the
    // call.
    unsafe {
        let mut info: libc::rusage_info_v2 = std::mem::zeroed();
        let result = libc::proc_pid_rusage(
            pid,
            libc::RUSAGE_INFO_V2,
            (&raw mut info).cast::<libc::rusage_info_t>(),
        );
        (result == 0).then_some(info.ri_phys_footprint)
    }
}

/// Classifies the end of a child. Under a memory limit a child that could not allocate ends
/// abnormally, and the system does not say why. So this is a guess: on Linux SIGABRT or
/// SIGSEGV, on Windows the status `0xC0000409` (abort) or `0xC0000017` (no memory) count as
/// [`Outcome::Memory`]. Another signal or abnormal status is [`Outcome::Crashed`], a normal
/// end is [`Outcome::Exit`].
fn classify(status: ExitStatus, limited: bool) -> Outcome {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt as _;
        if let Some(signal) = status.signal() {
            return if cfg!(target_os = "linux")
                && limited
                && matches!(signal, libc::SIGABRT | libc::SIGSEGV)
            {
                Outcome::Memory
            } else {
                Outcome::Crashed
            };
        }
    }
    let Some(code) = status.code() else {
        return Outcome::Crashed;
    };
    if cfg!(windows) {
        let status = code.cast_unsigned();
        if limited && matches!(status, 0xC000_0409 | 0xC000_0017) {
            return Outcome::Memory;
        }
        if status >= 0xC000_0000 {
            return Outcome::Crashed;
        }
    }
    Outcome::Exit(code)
}

/// Waits for the child and ends it on time out, memory limit or cancel.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables, unused_mut))]
fn supervise(child: &mut Child, limits: Limits, cancel: &AtomicBool, start: Instant) -> Outcome {
    let mut last_look = Instant::now();
    loop {
        let ended = match child.try_wait() {
            Ok(Some(status)) => return classify(status, limits.memory_mb > 0),
            Ok(None) => None,
            Err(_) => Some(Outcome::Crashed),
        };
        let mut ended = ended.or_else(|| {
            if cancel.load(Ordering::SeqCst) {
                Some(Outcome::Cancelled)
            } else {
                (start.elapsed() >= limits.timeout).then_some(Outcome::Timeout)
            }
        });
        #[cfg(target_os = "macos")]
        if ended.is_none()
            && limits.memory_mb > 0
            && last_look.elapsed() >= Duration::from_millis(500)
        {
            last_look = Instant::now();
            if footprint(child.id())
                .is_some_and(|used| used > limits.memory_mb.saturating_mul(1024 * 1024))
            {
                ended = Some(Outcome::Memory);
            }
        }
        if let Some(outcome) = ended {
            let _ = child.kill();
            let _ = child.wait();
            return outcome;
        }
        thread::sleep(POLL);
    }
}

/// Writes a file through a temporary file in the same folder.
fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    let mut file = fs::File::create(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, path)
}

/// Runs the command with its limits until it ends or `cancel` is set. On exit 0 the report is
/// written to [`RESULT_FILE`] in `staging`.
#[must_use]
pub fn run(
    mut command: Command,
    staging: &Path,
    limits: Limits,
    cancel: &AtomicBool,
) -> AttemptResult {
    let start = Instant::now();
    limit_before_spawn(&mut command, limits.memory_mb);
    let Ok(mut child) = command.spawn() else {
        return AttemptResult::without_run(Outcome::Crashed);
    };
    // Without the limit the job must not run.
    let guard = limit_after_spawn(&child, limits.memory_mb);
    if guard.is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return AttemptResult::without_run(Outcome::Crashed);
    }
    let stdout = drain(child.stdout.take(), MAX_STDOUT);
    let stderr = drain(child.stderr.take(), MAX_STDERR);
    let mut outcome = supervise(&mut child, limits, cancel, start);
    drop(guard);
    let stdout = stdout.join().unwrap_or_default();
    let stderr = stderr.join().unwrap_or_default();
    let json = serde_json::from_slice::<Value>(&stdout)
        .ok()
        .filter(Value::is_object);
    if outcome == Outcome::Exit(0) {
        match &json {
            None => outcome = Outcome::Crashed,
            Some(_) => {
                if write_atomic(&staging.join(RESULT_FILE), &stdout).is_err() {
                    outcome = Outcome::Exit(3);
                }
            }
        }
    }
    AttemptResult {
        outcome,
        json,
        duration: start.elapsed(),
        stderr,
    }
}

/// The report that a successful attempt left in `staging`.
#[must_use]
pub fn read_result(staging: &Path) -> Option<Value> {
    serde_json::from_slice::<Value>(&fs::read(staging.join(RESULT_FILE)).ok()?)
        .ok()
        .filter(Value::is_object)
}

fn issue_list(json: &Value) -> impl Iterator<Item = &Value> {
    json.get("issues")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// Whether the report says that an input is encrypted.
#[must_use]
pub fn is_encrypted(json: &Value) -> bool {
    issue_list(json).any(|i| i["code"] == "E_SOURCE_ENCRYPTED")
}

/// The findings of the report by severity.
#[must_use]
pub fn count_issues(json: &Value) -> Issues {
    let mut issues = Issues::default();
    for issue in issue_list(json) {
        match issue["severity"].as_str() {
            Some("error") => issues.error += 1,
            Some("warning") => issues.warning += 1,
            Some("info") => issues.info += 1,
            _ => {}
        }
    }
    issues
}

/// `name` with `-n` before the extension: `a.pdf` gives `a-2.pdf`.
fn numbered_name(name: &str, n: u32) -> String {
    match name.rfind('.').filter(|&dot| dot > 0) {
        Some(dot) => format!("{}-{n}{}", &name[..dot], &name[dot..]),
        None => format!("{name}-{n}"),
    }
}

/// Whether something is at `path`, also a broken link.
#[must_use]
pub fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Held while a free name is picked and taken: the control thread and the action threads of
/// several jobs may put the same name into one folder at once.
static PLACING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Takes [`PLACING`]; a poisoned lock still serves, it guards no data.
pub(crate) fn placing() -> std::sync::MutexGuard<'static, ()> {
    PLACING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `path`, or with a number if something has that name already.
pub(crate) fn free_path(path: &Path) -> PathBuf {
    if !exists(path) {
        return path.to_path_buf();
    }
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let mut n = 2;
    loop {
        let candidate = path.with_file_name(numbered_name(&name, n));
        if !exists(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// Renames; over the boundary of a file system it copies and deletes.
pub(crate) fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            // A name that no hotfolder takes as an input while it is written.
            let mut name = std::ffi::OsString::from(".");
            name.push(to.file_name().unwrap_or_default());
            name.push(".part");
            let temporary = to.with_file_name(name);
            fs::copy(from, &temporary)?;
            fs::rename(&temporary, to)?;
            fs::remove_file(from)
        }
        other => other,
    }
}

/// Whether `dir`, after links and junctions, still lies in `root`.
fn stays_inside(root: &Path, dir: &Path) -> io::Result<bool> {
    Ok(fs::canonicalize(dir)?.starts_with(fs::canonicalize(root)?))
}

/// Whether `subdir` of `output_dir` leads out of it through a link or junction that already
/// exists. Only the part that exists is resolved; the rest is created plainly.
#[must_use]
pub fn subdir_escapes(output_dir: &Path, subdir: &str) -> bool {
    let mut dir = output_dir.to_path_buf();
    for part in subdir.split(['/', '\\']).filter(|p| !p.is_empty()) {
        dir.push(part);
        if fs::symlink_metadata(&dir).is_err() {
            break;
        }
        if !stays_inside(output_dir, &dir).unwrap_or(false) {
            return true;
        }
    }
    false
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_owned())
}

/// Only names, no `..`, root or drive.
fn is_plain_relative(path: &Path) -> bool {
    path.components().all(|c| matches!(c, Component::Normal(_)))
}

fn slashed(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Takes the files of the report from `staging` into `output_dir`, below `subdir` if given,
/// and returns their paths relative to `output_dir` with `/`.
///
/// A file that exists is never replaced: the new one gets a number. The service does not know
/// the `on_conflict` of the job, so it always numbers (spec 5.3.5 reads `ask` the same way).
/// The call can be repeated after an interruption: files that are moved already are skipped,
/// and their names are taken from the note in `staging`.
///
/// # Errors
/// If a file cannot be moved, or the report names a file outside `staging`.
pub fn commit(
    staging: &Path,
    output_dir: &Path,
    subdir: Option<&str>,
    result_json: &Value,
) -> io::Result<Vec<String>> {
    let note = staging.join(COMMIT_FILE);
    let mut done: BTreeMap<String, String> = fs::read(&note)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let base: PathBuf = subdir
        .into_iter()
        .flat_map(|s| s.split(['/', '\\']))
        .collect();
    if !is_plain_relative(&base) {
        return Err(invalid_data("the output subfolder is not valid"));
    }
    let files = result_json["files"]
        .as_array()
        .ok_or_else(|| invalid_data("the report has no list of files"))?;
    let results = out_dir(staging);
    let mut relatives = Vec::new();
    for file in files {
        let path = Path::new(
            file["path"]
                .as_str()
                .ok_or_else(|| invalid_data("a file of the report has no path"))?,
        );
        let relative = if path.is_absolute() {
            path.strip_prefix(&results)
                .map_err(|_| invalid_data("a result lies outside the staging folder"))?
        } else {
            path
        };
        if !is_plain_relative(relative) {
            return Err(invalid_data("a result lies outside the staging folder"));
        }
        relatives.push(relative.to_path_buf());
    }
    // The folder the results go to, decided once and kept in the note. Files of one result can
    // name each other (a JDF names its PDF), so they are never numbered one by one: when a name
    // of a result with several files is taken, the whole result goes to a folder of the job.
    // Actions of other jobs may put files into this folder at the same time: the choice of the
    // folder for the whole result and every file placed in it happen under one lock.
    let _placing = placing();
    let prefix = match done.get(SET_KEY) {
        Some(prefix) => PathBuf::from(prefix),
        None => {
            let taken = |folder: &Path| {
                relatives.iter().any(|relative| {
                    exists(&results.join(relative))
                        && exists(&output_dir.join(folder).join(relative))
                })
            };
            let prefix = if relatives.len() > 1 && taken(&base) {
                // The whole job ID: its first characters are only a time and repeat.
                let job = staging
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let mut folder = base.join(&job);
                let mut n = 2u32;
                while taken(&folder) {
                    folder = base.join(format!("{job}-{n}"));
                    n += 1;
                }
                folder
            } else {
                base.clone()
            };
            done.insert(SET_KEY.to_owned(), slashed(&prefix));
            write_atomic(&note, &serde_json::to_vec(&done)?)?;
            prefix
        }
    };
    let mut outputs = Vec::new();
    for relative in &relatives {
        let key = slashed(relative);
        let source = results.join(relative);
        if exists(&source) {
            let wanted = output_dir.join(&prefix).join(relative);
            if let Some(parent) = wanted.parent() {
                // The output folder itself must exist: a share that is not mounted must not be
                // replaced by a local folder.
                fs::metadata(output_dir)?;
                fs::create_dir_all(parent)?;
                if !stays_inside(output_dir, parent)? {
                    return Err(invalid_data(
                        "the output subfolder leads out of the output folder",
                    ));
                }
            }
            let target = free_path(&wanted);
            let shown = target.strip_prefix(output_dir).unwrap_or(&target);
            done.insert(key.clone(), slashed(shown));
            write_atomic(&note, &serde_json::to_vec(&done)?)?;
            move_file(&source, &target)?;
        }
        let output = done
            .get(&key)
            .cloned()
            .unwrap_or_else(|| slashed(&prefix.join(relative)));
        if !exists(&output_dir.join(&output)) {
            return Err(invalid_data("a result has vanished"));
        }
        outputs.push(output);
    }
    Ok(outputs)
}

/// Moves files into a folder, numbered if the name is taken. A file that is gone is skipped.
/// Returns the new paths.
///
/// # Errors
/// If a file cannot be moved; the files before it are moved.
pub fn move_inputs(paths: &[PathBuf], target_dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut moved = Vec::new();
    move_into(paths, target_dir, &mut moved)?;
    Ok(moved)
}

/// Like [`move_inputs`], but adds each new path to `moved` as soon as the file is there, so a
/// caller still knows them after an error.
///
/// # Errors
/// If a file cannot be moved; the files before it are moved and in `moved`.
pub fn move_into(paths: &[PathBuf], target_dir: &Path, moved: &mut Vec<PathBuf>) -> io::Result<()> {
    for path in paths {
        if !exists(path) {
            continue;
        }
        let Some(name) = path.file_name() else {
            continue;
        };
        let _placing = placing();
        let target = free_path(&target_dir.join(name));
        move_file(path, &target)?;
        // The retention counts from the move, not from when the file was made (spec 8).
        touch(&target);
        moved.push(target);
    }
    Ok(())
}

/// Sets the modification time to now; a file that refuses keeps its time.
fn touch(path: &Path) {
    if let Ok(file) = fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(std::time::SystemTime::now());
    }
}

/// Path of the log of a job: `<state_dir>/logs/<hotfolder>/<YYYY-MM-DD>/<job>.log`, by the
/// day the job became stable (UTC).
#[must_use]
pub fn log_path(state_dir: &Path, hotfolder: &str, now_unix: i64, job: &str) -> PathBuf {
    let day: String = format_utc(now_unix).chars().take(10).collect();
    state_dir
        .join("logs")
        .join(hotfolder)
        .join(day)
        .join(format!("{job}.log"))
}

/// Writes the log of a job, replacing an older one.
///
/// # Errors
/// If the folder or the file cannot be written.
pub fn write_log(path: &Path, text: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, text)
}

/// Adds text at the end of the log of a job.
///
/// # Errors
/// If the file cannot be written.
pub fn append_log(path: &Path, text: &str) -> io::Result<()> {
    use std::io::Write as _;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(text.as_bytes())
}

/// Deletes files; a file that is gone is skipped.
///
/// # Errors
/// If a file cannot be deleted.
pub fn delete_inputs(paths: &[PathBuf]) -> io::Result<()> {
    for path in paths {
        match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// What the log of a job says (spec 10.2); the error file of a failed job is a copy.
#[derive(Clone, Copy, Debug)]
pub struct Report<'a> {
    /// Error code of a failed job.
    pub code: Option<&'a str>,
    /// Values of the message.
    pub args: &'a BTreeMap<String, String>,
    /// Names and sizes of the inputs.
    pub inputs: &'a [(String, u64)],
    /// Template.
    pub template: &'a str,
    /// Parameters with their origin.
    pub params: &'a BTreeMap<String, (String, Origin)>,
    /// The arguments of the command line call; empty if none ran.
    pub call: &'a [String],
    /// Exit code of the command line.
    pub exit_code: Option<i32>,
    /// Its report.
    pub json: Option<&'a Value>,
    /// Results, relative to the output folder.
    pub outputs: &'a [String],
    /// Duration of the attempt.
    pub duration_ms: Option<u64>,
    /// Language of the words.
    pub language: Language,
    /// Leave out message texts and values: with variable data they could hold records.
    pub without_texts: bool,
}

fn origin_word(origin: Origin, language: Language) -> &'static str {
    match (origin, language) {
        (Origin::Sidecar, Language::De) => "Sidecar",
        (Origin::Sidecar, Language::En) => "sidecar",
        (Origin::FileName, Language::De) => "Dateiname",
        (Origin::FileName, Language::En) => "file name",
        (Origin::Hotfolder, Language::De) => "Hotfolder",
        (Origin::Hotfolder, Language::En) => "hotfolder",
    }
}

/// The report without what could hold record contents.
fn without_texts(json: &Value) -> Value {
    let mut json = json.clone();
    if let Some(object) = json.as_object_mut() {
        object.remove("error");
        if let Some(issues) = object.get_mut("issues").and_then(Value::as_array_mut) {
            for issue in issues.iter_mut().filter_map(Value::as_object_mut) {
                issue.remove("message");
                issue.remove("args");
            }
        }
    }
    json
}

impl Report<'_> {
    fn json(&self) -> Option<Value> {
        self.json.map(|j| {
            if self.without_texts {
                without_texts(j)
            } else {
                j.clone()
            }
        })
    }

    /// The text of the log.
    #[must_use]
    pub fn text(&self) -> String {
        let german = self.language == Language::De;
        let word = |de: &'static str, en: &'static str| if german { de } else { en };
        let mut text = String::new();
        if let Some(code) = self.code {
            let _ = writeln!(text, "{}: {code}", word("Fehler", "Error"));
            for (key, value) in self.args {
                let _ = writeln!(text, "  {key}: {value}");
            }
        }
        let _ = writeln!(text, "{}:", word("Eingaben", "Inputs"));
        for (input, size) in self.inputs {
            let _ = writeln!(text, "  {input} ({size} {})", word("Byte", "bytes"));
        }
        let _ = writeln!(text, "{}: {}", word("Vorlage", "Template"), self.template);
        let _ = writeln!(text, "{}:", word("Parameter", "Parameters"));
        for (key, (value, origin)) in self.params {
            let origin = origin_word(*origin, self.language);
            let _ = writeln!(text, "  {key} = {value} ({origin})");
        }
        if !self.call.is_empty() {
            // Paths only: the content of the password file never is an argument.
            let _ = writeln!(
                text,
                "{}: spork {}",
                word("Aufruf", "Call"),
                self.call.join(" ")
            );
        }
        if let Some(code) = self.exit_code {
            let _ = writeln!(text, "Exit-Code: {code}");
        }
        if let Some(json) = &self.json() {
            let _ = writeln!(text, "{}:", word("Meldungen", "Messages"));
            if let Some(message) = json["error"].as_str() {
                let _ = writeln!(text, "  {message}");
            }
            for issue in issue_list(json) {
                let part = |key: &str| issue[key].as_str().unwrap_or_default().to_owned();
                let _ = write!(text, "  {} {}", part("severity"), part("code"));
                if let Some(message) = issue["message"].as_str() {
                    let _ = write!(text, ": {message}");
                }
                if let Some(location) = issue.get("location").filter(|l| !l.is_null()) {
                    let _ = write!(text, " {location}");
                }
                text.push('\n');
            }
        }
        if !self.outputs.is_empty() {
            let _ = writeln!(text, "{}:", word("Ausgaben", "Outputs"));
            for output in self.outputs {
                let _ = writeln!(text, "  {output}");
            }
        }
        if let Some(ms) = self.duration_ms {
            let _ = writeln!(text, "{}: {ms} ms", word("Dauer", "Duration"));
        }
        text
    }
}

/// Writes `text` as `<name>.error.txt` and, with a report of the command line,
/// `<name>.error.json` into `error_dir`.
///
/// # Errors
/// If a file cannot be written.
pub fn write_error_files(
    error_dir: &Path,
    name: &str,
    report: &Report<'_>,
    text: &str,
) -> io::Result<()> {
    let json = report.json();
    let _placing = placing();
    let txt = free_path(&error_dir.join(format!("{name}.error.txt")));
    fs::write(txt, text)?;
    if let Some(json) = &json {
        let path = free_path(&error_dir.join(format!("{name}.error.json")));
        fs::write(path, serde_json::to_vec_pretty(json)?)?;
    }
    Ok(())
}
