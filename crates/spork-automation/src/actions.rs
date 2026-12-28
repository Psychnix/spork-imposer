// SPDX-License-Identifier: GPL-3.0-or-later

//! Post actions and error actions of a job (spec `hotfolder` 7.1).
//!
//! [`perform`] runs one action on the files of a finished job: the outputs after success, the
//! inputs in the error folder after a failure. It blocks; the runtime calls it from a thread
//! of its own, one job after the other action by action. A stop of the runtime ends a running
//! program and gives `None`: the action is not recorded and runs again after a restart.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::config::Action;
use crate::exec::{drain, free_path, inherit_env, move_file, placing};
use crate::journal::{Issues, JobError, JobState};
use crate::names::{Vars, argument_uses, expand_argument};
use crate::webhook;

/// Bytes of the output of a program that go into the job log, per stream.
const RUN_OUTPUT_LIMIT: usize = 4 * 1024;

/// How often a waiting program is looked at.
const RUN_POLL: Duration = Duration::from_millis(50);

/// How long the output of a program that has ended is still read.
const RUN_READ_GRACE: Duration = Duration::from_secs(2);

/// The files an action works on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject {
    /// The folder the files are named relative to: `output_dir` after success, `error_dir`
    /// after a failure.
    pub base: PathBuf,
    /// Where the files are now; a `move` changes it for the actions after it.
    pub files: Vec<PathBuf>,
    /// The name of each file relative to the folder it came from, kept across a `move`, also
    /// one that failed partway and left the files in two places. Empty: relative to `base`.
    pub names: Vec<String>,
}

impl Subject {
    /// The name of the file at `index`, relative, with `/`.
    #[must_use]
    pub fn name(&self, index: usize) -> String {
        self.names
            .get(index)
            .cloned()
            .unwrap_or_else(|| relative(&self.base, &self.files[index]))
    }
}

/// What an action needs to know about the job.
#[derive(Clone, Debug)]
pub struct Context {
    /// Name of the hotfolder.
    pub hotfolder: String,
    /// Id of the job.
    pub job: String,
    /// `Done` or `Error`.
    pub state: JobState,
    /// Names of the inputs.
    pub inputs: Vec<String>,
    /// Findings of the command line.
    pub issues: Issues,
    /// Why the job failed.
    pub error: Option<JobError>,
    /// Values of the file name variables (spec 6.3).
    pub vars: Vars,
    /// Input folders of the hotfolders, for `chain`.
    pub input_dirs: BTreeMap<String, PathBuf>,
    /// Parameters known only shortened (from the journal after a restart): a `run` that
    /// passes one fails instead of running with a changed argument.
    pub params_cut: Vec<String>,
}

/// How an action ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// Whether it succeeded.
    pub ok: bool,
    /// Short text for the journal.
    pub message: String,
    /// Longer text for the job log, such as the output of a program; may be empty.
    pub detail: String,
}

impl Outcome {
    fn ok(message: String) -> Self {
        Self {
            ok: true,
            message,
            detail: String::new(),
        }
    }

    fn failed(message: String) -> Self {
        Self {
            ok: false,
            message,
            detail: String::new(),
        }
    }
}

/// The name of an action as the log shows it.
#[must_use]
pub fn kind(action: &Action) -> &'static str {
    match action {
        Action::Copy { .. } => "copy",
        Action::Move { .. } => "move",
        Action::Run { .. } => "run",
        Action::Webhook { .. } => "webhook",
        Action::Chain { .. } => "chain",
    }
}

/// Runs one action. `None` if `cancel` was set while it ran.
pub fn perform(
    action: &Action,
    subject: &mut Subject,
    context: &Context,
    cancel: &AtomicBool,
) -> Option<Outcome> {
    let outcome = match action {
        Action::Copy { to, subdir } => {
            let mut dir = absolute(to);
            if let Some(subdir) = subdir {
                dir.push(subdir);
            }
            transfer(subject, &dir, Transfer::Copy, &context.job)
        }
        Action::Move { to } => transfer(subject, &absolute(to), Transfer::Move, &context.job),
        Action::Chain { hotfolder } => match context.input_dirs.get(hotfolder) {
            Some(dir) => transfer(subject, dir, Transfer::Chain, &context.job),
            None => Outcome::failed(format!("unknown hotfolder {hotfolder}")),
        },
        Action::Run {
            program,
            args,
            timeout_seconds,
        } => run(
            program,
            args,
            Duration::from_secs(*timeout_seconds),
            subject,
            context,
            cancel,
        )?,
        Action::Webhook {
            url,
            header,
            header_env,
            timeout_seconds,
        } => {
            let header = match (header, header_env) {
                (Some(name), Some(variable)) => {
                    match webhook::header_value(variable).filter(|v| !v.is_empty()) {
                        Some(value) => Some((name.as_str(), value)),
                        // The name of the variable is configuration, not a secret.
                        None => {
                            return Some(Outcome::failed(format!(
                                "environment variable {variable} is not set"
                            )));
                        }
                    }
                }
                _ => None,
            };
            let body = body(subject, context);
            let request = webhook::Request {
                url,
                header,
                body: &body,
                timeout: Duration::from_secs(*timeout_seconds),
            };
            let result = webhook::send(&request, &|pause| pause_unless(cancel, pause));
            if cancel.load(Ordering::SeqCst) {
                return None;
            }
            match result {
                Ok(status) => Outcome::ok(format!("HTTP {status}")),
                Err(message) => Outcome::failed(message),
            }
        }
    };
    Some(outcome)
}

/// The JSON a webhook sends (spec 7.1).
#[must_use]
pub fn body(subject: &Subject, context: &Context) -> Value {
    let outputs: Vec<String> = if context.state == JobState::Done {
        (0..subject.files.len()).map(|i| subject.name(i)).collect()
    } else {
        Vec::new()
    };
    let state = if context.state == JobState::Done {
        "done"
    } else {
        "error"
    };
    let mut body = json!({
        "hotfolder": context.hotfolder,
        "job": context.job,
        "state": state,
        "inputs": context.inputs,
        "outputs": outputs,
        "issues": {
            "error": context.issues.error,
            "warning": context.issues.warning,
            "info": context.issues.info,
        },
    });
    if let Some(error) = &context.error {
        body["error"] = json!({ "code": error.code, "args": error.args });
    }
    body
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Transfer {
    Copy,
    Move,
    /// Into an input folder: written under `.spork-<job>.part`, then renamed, so that the
    /// stability check there sees only whole files.
    Chain,
}

fn transfer(subject: &mut Subject, dir: &Path, how: Transfer, job: &str) -> Outcome {
    let mut done = Vec::new();
    let names: Vec<String> = (0..subject.files.len()).map(|i| subject.name(i)).collect();
    for (file, logical) in subject.files.iter().zip(&names) {
        // An input folder is flat; elsewhere the subfolders of the outputs stay.
        let name = if how == Transfer::Chain {
            file_name(file)
        } else {
            logical.clone()
        };
        let result = (|| -> io::Result<PathBuf> {
            let wanted = dir.join(&name);
            if let Some(parent) = wanted.parent() {
                fs::create_dir_all(parent)?;
            }
            if how == Transfer::Move {
                let _placing = placing();
                let target = free_path(&wanted);
                move_file(file, &target)?;
                return Ok(target);
            }
            copy_whole(file, &wanted, job)
        })();
        match result {
            Ok(target) => done.push(target),
            Err(e) => {
                if how == Transfer::Move {
                    // What has moved is gone from the old place.
                    let moved = done.len();
                    subject.files.splice(..moved, done);
                    subject.names = names;
                }
                return Outcome::failed(format!("{name}: {e}"));
            }
        }
    }
    let count = done.len();
    if how == Transfer::Move {
        subject.files = done;
        // The files keep their names relative to the new folder.
        subject.base = dir.to_path_buf();
        subject.names = names;
    }
    Outcome::ok(format!("{count} → {}", dir.display()))
}

/// Copies under a temporary name of this job next to `wanted`, then renames it to a free name
/// and returns that. The temporary name does not grow with the output name: a long valid name
/// must not exceed the limit of the file system.
fn copy_whole(from: &Path, wanted: &Path, job: &str) -> io::Result<PathBuf> {
    let temporary = wanted.with_file_name(format!(".spork-{job}.part"));
    let placed = fs::copy(from, &temporary).and_then(|_| {
        let _placing = placing();
        let target = free_path(wanted);
        fs::rename(&temporary, &target)?;
        Ok(target)
    });
    if placed.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    placed
}

fn run(
    program: &Path,
    args: &[String],
    timeout: Duration,
    subject: &Subject,
    context: &Context,
    cancel: &AtomicBool,
) -> Option<Outcome> {
    if let Some(name) = context.params_cut.iter().find(|name| {
        args.iter()
            .any(|a| argument_uses(a, &format!("param.{name}")))
    }) {
        return Some(Outcome::failed(format!(
            "parameter {name} is longer than the journal keeps; after the restart the \
             program does not run with a shortened value"
        )));
    }
    let base = subject.base.to_string_lossy().into_owned();
    // With `{output}` the program runs once per file.
    let calls: Vec<Option<String>> = if args.iter().any(|a| argument_uses(a, "output")) {
        subject
            .files
            .iter()
            .map(|f| Some(f.to_string_lossy().into_owned()))
            .collect()
    } else {
        vec![None]
    };
    let mut detail = String::new();
    for output in calls {
        let vars = Vars {
            output,
            outputs_dir: Some(base.clone()),
            ..context.vars.clone()
        };
        let expanded: Result<Vec<String>, _> =
            args.iter().map(|a| expand_argument(a, &vars)).collect();
        let expanded = match expanded {
            Ok(expanded) => expanded,
            Err(finding) => return Some(Outcome::failed(format!("argument: {}", finding.code))),
        };
        let mut command = Command::new(program);
        command.args(&expanded);
        inherit_env(&mut command);
        if subject.base.is_dir() {
            command.current_dir(&subject.base);
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let ended = wait(&mut command, timeout, cancel)?;
        let (status, out, err) = match ended {
            Ok(ended) => ended,
            Err(message) => {
                return Some(Outcome {
                    ok: false,
                    message,
                    detail,
                });
            }
        };
        for (stream, bytes) in [("stdout", out), ("stderr", err)] {
            if !bytes.is_empty() {
                detail.push_str(stream);
                detail.push_str(":\n");
                detail.push_str(String::from_utf8_lossy(&bytes).trim_end());
                detail.push('\n');
            }
        }
        if status != Some(0) {
            let message = match status {
                Some(code) => format!("exit code {code}"),
                None => "ended by a signal".to_owned(),
            };
            return Some(Outcome {
                ok: false,
                message,
                detail,
            });
        }
    }
    Some(Outcome {
        ok: true,
        message: "exit code 0".to_owned(),
        detail,
    })
}

type Ended = Result<(Option<i32>, Vec<u8>, Vec<u8>), String>;

/// Starts the program and waits for it. `None` on a stop.
fn wait(command: &mut Command, timeout: Duration, cancel: &AtomicBool) -> Option<Ended> {
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) => return Some(Err(format!("cannot start: {e}"))),
    };
    let out = drain(child.stdout.take(), RUN_OUTPUT_LIMIT);
    let err = drain(child.stderr.take(), RUN_OUTPUT_LIMIT);
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status.code()),
            Ok(None) => {}
            Err(e) => break Err(format!("cannot wait: {e}")),
        }
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            break Err(format!("time limit of {} s", timeout.as_secs()));
        }
        thread::sleep(RUN_POLL);
    };
    // After a kill a grandchild may still hold the pipes; the readers end with it, unwaited.
    let Ok(code) = status else {
        return Some(status.map(|code| (code, Vec::new(), Vec::new())));
    };
    // A program that leaves a process behind with its pipes would hold the readers forever.
    let read_until = Instant::now() + RUN_READ_GRACE;
    while !(out.is_finished() && err.is_finished()) && Instant::now() < read_until {
        thread::sleep(RUN_POLL);
    }
    let take = |reader: thread::JoinHandle<Vec<u8>>| {
        if reader.is_finished() {
            reader.join().unwrap_or_default()
        } else {
            Vec::new()
        }
    };
    Some(Ok((code, take(out), take(err))))
}

/// Sleeps for `pause`, but wakes up early on a stop; `false` after a stop.
fn pause_unless(cancel: &AtomicBool, pause: Duration) -> bool {
    let until = Instant::now() + pause;
    while !cancel.load(Ordering::SeqCst) {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return true;
        }
        thread::sleep(left.min(Duration::from_millis(100)));
    }
    false
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// `file` relative to `base`, with `/`; the bare name if it lies elsewhere.
fn relative(base: &Path, file: &Path) -> String {
    match file.strip_prefix(base) {
        Ok(rest) => rest
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => file_name(file),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(state: JobState) -> Context {
        Context {
            hotfolder: "a".to_owned(),
            job: "0190-job".to_owned(),
            state,
            inputs: vec!["x.pdf".to_owned()],
            issues: Issues {
                error: 0,
                warning: 1,
                info: 2,
            },
            error: None,
            vars: Vars {
                name: "x".to_owned(),
                ext: "pdf".to_owned(),
                hotfolder: "a".to_owned(),
                job_id: "0190-job".to_owned(),
                ..Vars::default()
            },
            input_dirs: BTreeMap::new(),
            params_cut: Vec::new(),
        }
    }

    fn subject(dir: &Path, names: &[&str]) -> Subject {
        let base = dir.join("out");
        let files = names
            .iter()
            .map(|name| {
                let path = base.join(name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(&path, name.as_bytes()).unwrap();
                path
            })
            .collect();
        Subject {
            base,
            files,
            names: Vec::new(),
        }
    }

    fn go(action: &Action, subject: &mut Subject, context: &Context) -> Outcome {
        perform(action, subject, context, &AtomicBool::new(false)).unwrap()
    }

    #[test]
    fn copy_keeps_the_subfolders_and_numbers_a_taken_name() {
        let dir = tempfile::tempdir().unwrap();
        let mut subject = subject(dir.path(), &["a.pdf", "job/b.pdf"]);
        let target = dir.path().join("copies");
        fs::create_dir_all(target.join("sub")).unwrap();
        fs::write(target.join("sub/a.pdf"), b"old").unwrap();
        let action = Action::Copy {
            to: target.clone(),
            subdir: Some("sub".to_owned()),
        };
        let outcome = go(&action, &mut subject, &context(JobState::Done));
        assert!(outcome.ok, "{outcome:?}");
        assert_eq!(fs::read(target.join("sub/a-2.pdf")).unwrap(), b"a.pdf");
        assert_eq!(
            fs::read(target.join("sub/job/b.pdf")).unwrap(),
            b"job/b.pdf"
        );
        assert!(subject.files[0].exists(), "a copy leaves the file");
        let names: Vec<_> = fs::read_dir(target.join("sub")).unwrap().collect();
        assert_eq!(names.len(), 3, "no temporary file stays");
    }

    #[test]
    fn a_copy_after_a_move_keeps_the_subfolders() {
        let dir = tempfile::tempdir().unwrap();
        let mut subject = subject(dir.path(), &["sub/a.pdf"]);
        let archive = dir.path().join("archive");
        let backup = dir.path().join("backup");
        let context = context(JobState::Done);
        assert!(
            go(
                &Action::Move {
                    to: archive.clone()
                },
                &mut subject,
                &context
            )
            .ok
        );
        assert_eq!(subject.base, archive);
        let copy = Action::Copy {
            to: backup.clone(),
            subdir: None,
        };
        assert!(go(&copy, &mut subject, &context).ok);
        assert!(archive.join("sub/a.pdf").is_file());
        assert!(backup.join("sub/a.pdf").is_file());
    }

    #[test]
    fn a_copy_after_a_partial_move_keeps_the_subfolders() {
        let dir = tempfile::tempdir().unwrap();
        let mut subject = subject(dir.path(), &["sub/a.pdf", "b/c.pdf"]);
        let archive = dir.path().join("archive");
        let backup = dir.path().join("backup");
        // A file where the folder `b` would go: the second file cannot move.
        fs::create_dir_all(&archive).unwrap();
        fs::write(archive.join("b"), b"blocker").unwrap();
        let context = context(JobState::Done);
        let moved = go(
            &Action::Move {
                to: archive.clone(),
            },
            &mut subject,
            &context,
        );
        assert!(!moved.ok, "{moved:?}");
        assert!(archive.join("sub/a.pdf").is_file());
        let copy = Action::Copy {
            to: backup.clone(),
            subdir: None,
        };
        assert!(go(&copy, &mut subject, &context).ok);
        assert!(
            backup.join("sub/a.pdf").is_file(),
            "the moved file keeps its subfolder"
        );
        assert!(backup.join("b/c.pdf").is_file());
    }

    #[test]
    fn copies_of_several_jobs_at_once_keep_every_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("in");
        let threads: Vec<_> = (0..8)
            .map(|i| {
                let source = dir.path().join(format!("job{i}"));
                fs::create_dir_all(&source).unwrap();
                fs::write(source.join("a.pdf"), format!("{i}")).unwrap();
                let mut subject = Subject {
                    files: vec![source.join("a.pdf")],
                    base: source,
                    names: Vec::new(),
                };
                let target = target.clone();
                thread::spawn(move || {
                    let mut context = context(JobState::Done);
                    context.job = format!("job{i}");
                    let copy = Action::Copy {
                        to: target,
                        subdir: None,
                    };
                    assert!(go(&copy, &mut subject, &context).ok);
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        let mut contents: Vec<_> = fs::read_dir(&target)
            .unwrap()
            .map(|e| fs::read_to_string(e.unwrap().path()).unwrap())
            .collect();
        contents.sort();
        assert_eq!(contents, ["0", "1", "2", "3", "4", "5", "6", "7"]);
    }

    #[test]
    fn move_hands_the_new_places_to_the_next_action() {
        let dir = tempfile::tempdir().unwrap();
        let mut subject = subject(dir.path(), &["a.pdf"]);
        let target = dir.path().join("moved");
        let action = Action::Move { to: target.clone() };
        assert!(go(&action, &mut subject, &context(JobState::Done)).ok);
        assert_eq!(subject.files, vec![target.join("a.pdf")]);
        assert!(!dir.path().join("out/a.pdf").exists());
    }

    #[test]
    fn chain_puts_whole_files_into_the_input_folder() {
        let dir = tempfile::tempdir().unwrap();
        let mut subject = subject(dir.path(), &["job/a.pdf"]);
        let input = dir.path().join("b-in");
        fs::create_dir_all(&input).unwrap();
        let mut context = context(JobState::Done);
        context.input_dirs.insert("b".to_owned(), input.clone());
        let action = Action::Chain {
            hotfolder: "b".to_owned(),
        };
        assert!(go(&action, &mut subject, &context).ok);
        let names: Vec<String> = fs::read_dir(&input)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["a.pdf".to_owned()]);
        let unknown = Action::Chain {
            hotfolder: "c".to_owned(),
        };
        assert!(!go(&unknown, &mut subject, &context).ok);
    }

    #[test]
    fn a_failed_copy_says_which_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut subject = subject(dir.path(), &["a.pdf"]);
        fs::remove_file(&subject.files[0]).unwrap();
        let action = Action::Copy {
            to: dir.path().join("copies"),
            subdir: None,
        };
        let outcome = go(&action, &mut subject, &context(JobState::Done));
        assert!(!outcome.ok);
        assert!(outcome.message.starts_with("a.pdf:"), "{}", outcome.message);
    }

    #[test]
    fn the_body_names_outputs_only_after_success() {
        let dir = tempfile::tempdir().unwrap();
        let subject = subject(dir.path(), &["job/a.pdf"]);
        let body = body(&subject, &context(JobState::Done));
        assert_eq!(body["outputs"], json!(["job/a.pdf"]));
        assert_eq!(body["state"], "done");
        assert_eq!(body["issues"]["warning"], 1);
        assert!(body.get("error").is_none());
        let mut failed = context(JobState::Error);
        failed.error = Some(JobError {
            code: "E_HF_ENCRYPTED".to_owned(),
            args: BTreeMap::new(),
        });
        let body = super::body(&subject, &failed);
        assert_eq!(body["outputs"], json!([]));
        assert_eq!(body["state"], "error");
        assert_eq!(body["error"]["code"], "E_HF_ENCRYPTED");
    }

    #[test]
    fn a_webhook_without_its_variable_fails_without_a_request() {
        let dir = tempfile::tempdir().unwrap();
        let mut subject = subject(dir.path(), &["a.pdf"]);
        let action = Action::Webhook {
            // Nothing listens there; the action must fail before it tries.
            url: "http://127.0.0.1:9/hook".to_owned(),
            header: Some("Authorization".to_owned()),
            header_env: Some("SPORK_TEST_UNSET_VARIABLE_7F3A".to_owned()),
            timeout_seconds: 1,
        };
        let outcome = go(&action, &mut subject, &context(JobState::Done));
        assert!(!outcome.ok);
        assert!(outcome.message.contains("SPORK_TEST_UNSET_VARIABLE_7F3A"));
    }

    #[cfg(unix)]
    #[test]
    fn run_once_per_output_with_the_variables() {
        let dir = tempfile::tempdir().unwrap();
        let mut subject = subject(dir.path(), &["a.pdf", "b.pdf"]);
        let log = dir.path().join("calls.txt");
        let script = dir.path().join("note.sh");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\necho \"$1 $2\" >> {}\necho said\n",
                log.display()
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let action = Action::Run {
            program: script,
            args: vec!["{name}".to_owned(), "{output}".to_owned()],
            timeout_seconds: 10,
        };
        let outcome = go(&action, &mut subject, &context(JobState::Done));
        assert!(outcome.ok, "{outcome:?}");
        assert!(outcome.detail.contains("said"));
        let calls = fs::read_to_string(&log).unwrap();
        let out = dir.path().join("out");
        assert_eq!(
            calls,
            format!(
                "x {}\nx {}\n",
                out.join("a.pdf").display(),
                out.join("b.pdf").display()
            )
        );
    }

    #[test]
    fn run_refuses_a_parameter_the_journal_shortened() {
        let dir = tempfile::tempdir().unwrap();
        let mut subject = subject(dir.path(), &["a.pdf"]);
        let mut context = context(JobState::Done);
        context.params_cut = vec!["text".to_owned()];
        let marker = dir.path().join("ran");
        let action = Action::Run {
            program: PathBuf::from("/bin/sh"),
            args: vec![
                "-c".to_owned(),
                format!("touch '{}'", marker.display()),
                "{param.text}".to_owned(),
            ],
            timeout_seconds: 10,
        };
        let outcome = go(&action, &mut subject, &context);
        assert!(!outcome.ok, "{outcome:?}");
        assert!(outcome.message.contains("text"), "{outcome:?}");
        assert!(!marker.exists(), "the program does not run");
    }

    #[cfg(unix)]
    #[test]
    fn run_fails_on_an_exit_code_and_on_the_time_limit() {
        let dir = tempfile::tempdir().unwrap();
        let mut subject = subject(dir.path(), &["a.pdf"]);
        let failing = Action::Run {
            program: PathBuf::from("/bin/sh"),
            args: vec!["-c".to_owned(), "echo nope >&2; exit 3".to_owned()],
            timeout_seconds: 10,
        };
        let outcome = go(&failing, &mut subject, &context(JobState::Done));
        assert_eq!(outcome.message, "exit code 3");
        assert!(outcome.detail.contains("nope"));
        let slow = Action::Run {
            program: PathBuf::from("/bin/sh"),
            args: vec!["-c".to_owned(), "sleep 5".to_owned()],
            timeout_seconds: 0,
        };
        let outcome = go(&slow, &mut subject, &context(JobState::Done));
        assert!(!outcome.ok);
        assert!(
            outcome.message.contains("time limit"),
            "{}",
            outcome.message
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_stop_ends_a_running_program_unrecorded() {
        let dir = tempfile::tempdir().unwrap();
        let mut subject = subject(dir.path(), &["a.pdf"]);
        let cancel = AtomicBool::new(true);
        let slow = Action::Run {
            program: PathBuf::from("/bin/sh"),
            args: vec!["-c".to_owned(), "sleep 5".to_owned()],
            timeout_seconds: 60,
        };
        let started = Instant::now();
        assert!(perform(&slow, &mut subject, &context(JobState::Done), &cancel).is_none());
        assert!(started.elapsed() < Duration::from_secs(3));
    }
}
