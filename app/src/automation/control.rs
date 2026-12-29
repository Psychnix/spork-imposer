// SPDX-License-Identifier: GPL-3.0-or-later

//! Starting and stopping the installed hot folder service from the app (spec `hotfolder.md`
//! 9.3, `automation.service_start` and `automation.service_stop`).
//!
//! What to do is decided by [`plan`] from the system, what is installed and where the app is
//! connected; [`carry_out`] finds out what is installed and runs the steps, on a thread of the
//! shell. Commands that need an administrator are not run: the app shows them to copy. A
//! Windows service is started and stopped through `spork-hotfolderd service start|stop`, for
//! which the system asks for administrator rights.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::link::Mode;
use crate::commands::keymap::Os;

/// The name of the systemd units.
pub const UNIT: &str = "spork-hotfolderd";
/// The label of the launchd jobs.
pub const LABEL: &str = "spork-imposer.hotfolderd";
/// The name of the Windows service.
pub const WINDOWS_SERVICE: &str = "SporkImposerHotfolder";

/// Start or stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// `automation.service_start`.
    Start,
    /// `automation.service_stop`.
    Stop,
}

/// Which services are installed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Installed {
    /// A service of the user: systemd user unit, LaunchAgent.
    pub user: bool,
    /// That service of the user runs now. A connection to the user address may also be a
    /// runtime in a terminal (`spork hotfolder run`), which stopping the unit does not end.
    pub user_running: bool,
    /// A service of the system: Windows service, systemd system unit, LaunchDaemon.
    pub system: bool,
}

/// One program to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// The program.
    pub program: PathBuf,
    /// Its arguments.
    pub args: Vec<String>,
    /// A failure does not stop the steps after it (`launchctl bootstrap` of a job that is
    /// already loaded).
    pub may_fail: bool,
}

impl Step {
    fn new(program: impl Into<PathBuf>, args: &[&str]) -> Self {
        Self {
            program: program.into(),
            args: args.iter().map(|&a| a.to_owned()).collect(),
            may_fail: false,
        }
    }
}

/// What the app does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Run these programs one after the other.
    Run(Vec<Step>),
    /// Only an administrator can do it: the command to copy.
    Hint(String),
    /// The service runs in a terminal (`spork hotfolder run`): it is stopped there.
    Foreground,
    /// No service is installed: offer to run the hot folders in the app.
    OfferInApp,
}

/// What came of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The steps ran.
    Done(Op),
    /// A step failed: its message.
    Failed(String),
    /// See [`Plan::Hint`].
    Hint(String),
    /// See [`Plan::Foreground`].
    Foreground,
    /// See [`Plan::OfferInApp`].
    OfferInApp,
}

/// The places the plan needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places {
    /// `spork-hotfolderd` next to the app.
    pub hotfolderd: PathBuf,
    /// The LaunchAgent of the user.
    pub launch_agent: PathBuf,
    /// The numeric id of the user, for the launchd domain `gui/<uid>`.
    pub uid: Option<String>,
}

/// What to do for `op` on `os`, with `installed` services, while connected to `connected`.
/// The runtime in the app and a service that runs already are handled by the shell.
#[must_use]
pub fn plan(
    os: Os,
    op: Op,
    connected: Option<Mode>,
    installed: Installed,
    places: &Places,
) -> Plan {
    match (os, op) {
        (Os::Windows, Op::Start) if installed.system => {
            Plan::Run(vec![elevated(&places.hotfolderd, "start")])
        }
        (Os::Windows, Op::Stop) if connected == Some(Mode::Service) => {
            Plan::Run(vec![elevated(&places.hotfolderd, "stop")])
        }
        (Os::Linux, Op::Start) if installed.user => {
            Plan::Run(vec![Step::new("systemctl", &["--user", "start", UNIT])])
        }
        (Os::Linux, Op::Start) if installed.system => {
            Plan::Hint(format!("sudo systemctl start {UNIT}"))
        }
        (Os::Linux, Op::Stop) if connected == Some(Mode::Service) => {
            Plan::Hint(format!("sudo systemctl stop {UNIT}"))
        }
        (Os::Linux, Op::Stop) if connected == Some(Mode::User) && installed.user_running => {
            Plan::Run(vec![Step::new("systemctl", &["--user", "stop", UNIT])])
        }
        (Os::Mac, Op::Start) if installed.user => match &places.uid {
            Some(uid) => {
                let domain = format!("gui/{uid}");
                let agent = places.launch_agent.display().to_string();
                let mut bootstrap = Step::new("launchctl", &["bootstrap", &domain, &agent]);
                bootstrap.may_fail = true;
                let job = format!("{domain}/{LABEL}");
                Plan::Run(vec![
                    bootstrap,
                    Step::new("launchctl", &["kickstart", &job]),
                ])
            }
            None => Plan::Hint(format!(
                "launchctl bootstrap gui/$(id -u) {}",
                places.launch_agent.display()
            )),
        },
        (Os::Mac, Op::Start) if installed.system => {
            Plan::Hint(format!("sudo launchctl kickstart system/{LABEL}"))
        }
        (Os::Mac, Op::Stop) if connected == Some(Mode::Service) => {
            Plan::Hint(format!("sudo launchctl bootout system/{LABEL}"))
        }
        (Os::Mac, Op::Stop) if connected == Some(Mode::User) && installed.user_running => {
            match &places.uid {
                Some(uid) => Plan::Run(vec![Step::new(
                    "launchctl",
                    &["bootout", &format!("gui/{uid}/{LABEL}")],
                )]),
                None => Plan::Hint(format!("launchctl bootout gui/$(id -u)/{LABEL}")),
            }
        }
        (_, Op::Start) => Plan::OfferInApp,
        (_, Op::Stop) => Plan::Foreground,
    }
}

/// `spork-hotfolderd service <action>` with the question of the system for administrator
/// rights (PowerShell `Start-Process -Verb RunAs`), with its exit code.
fn elevated(hotfolderd: &Path, action: &str) -> Step {
    let path = hotfolderd.display().to_string().replace('\'', "''");
    let script = format!(
        "$p = Start-Process -FilePath '{path}' -ArgumentList 'service','{action}' \
         -Verb RunAs -Wait -PassThru -WindowStyle Hidden; exit $p.ExitCode"
    );
    Step::new(
        "powershell.exe",
        &["-NoProfile", "-NonInteractive", "-Command", &script],
    )
}

/// The places of this computer.
#[must_use]
pub fn places(os: Os) -> Places {
    let name = format!("spork-hotfolderd{}", std::env::consts::EXE_SUFFIX);
    let hotfolderd = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(&name)))
        .unwrap_or_else(|| PathBuf::from(name));
    let home = std::env::home_dir().unwrap_or_default();
    Places {
        hotfolderd,
        launch_agent: home
            .join("Library/LaunchAgents")
            .join(format!("{LABEL}.plist")),
        uid: if os == Os::Mac { uid() } else { None },
    }
}

/// The numeric id of the user (`id -u`).
fn uid() -> Option<String> {
    let output = quiet(Command::new("id").arg("-u")).output().ok()?;
    let uid = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (output.status.success() && !uid.is_empty() && uid.bytes().all(|b| b.is_ascii_digit()))
        .then_some(uid)
}

/// Which services are installed on this computer.
#[must_use]
pub fn installed(os: Os, places: &Places) -> Installed {
    match os {
        Os::Windows => Installed {
            user: false,
            user_running: false,
            system: quiet(Command::new("sc.exe").args(["query", WINDOWS_SERVICE]))
                .status()
                .is_ok_and(|s| s.success()),
        },
        Os::Mac => {
            let user = places.launch_agent.is_file();
            Installed {
                user,
                user_running: user
                    && places.uid.as_ref().is_some_and(|uid| {
                        quiet(
                            Command::new("launchctl")
                                .args(["print", &format!("gui/{uid}/{LABEL}")]),
                        )
                        .output()
                        .is_ok_and(|o| {
                            o.status.success()
                                && launchd_running(&String::from_utf8_lossy(&o.stdout))
                        })
                    }),
                system: Path::new("/Library/LaunchDaemons")
                    .join(format!("{LABEL}.plist"))
                    .is_file(),
            }
        }
        Os::Linux => {
            let unit = format!("{UNIT}.service");
            let config = std::env::var_os("XDG_CONFIG_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .or_else(|| std::env::home_dir().map(|h| h.join(".config")));
            let user_dirs = config.map(|c| c.join("systemd/user")).into_iter().chain(
                [
                    "/etc/systemd/user",
                    "/usr/local/lib/systemd/user",
                    "/usr/lib/systemd/user",
                    "/lib/systemd/user",
                ]
                .map(PathBuf::from),
            );
            let system_dirs = [
                "/etc/systemd/system",
                "/usr/local/lib/systemd/system",
                "/usr/lib/systemd/system",
                "/lib/systemd/system",
            ]
            .map(PathBuf::from);
            let user = user_dirs.into_iter().any(|d| d.join(&unit).is_file());
            Installed {
                user,
                user_running: user
                    && quiet(Command::new("systemctl").args([
                        "--user",
                        "is-active",
                        "--quiet",
                        UNIT,
                    ]))
                    .status()
                    .is_ok_and(|s| s.success()),
                system: system_dirs.iter().any(|d| d.join(&unit).is_file()),
            }
        }
    }
}

/// The output of `launchctl print` says the job runs.
fn launchd_running(text: &str) -> bool {
    text.lines().any(|l| l.trim() == "state = running")
}

/// Finds out what is installed and does `op`; blocks, so the shell calls it on a thread.
#[must_use]
pub fn carry_out(os: Os, op: Op, connected: Option<Mode>) -> Outcome {
    let places = places(os);
    let installed = installed(os, &places);
    match plan(os, op, connected, installed, &places) {
        Plan::Run(steps) => run(&steps).map_or_else(Outcome::Failed, |()| Outcome::Done(op)),
        Plan::Hint(command) => Outcome::Hint(command),
        Plan::Foreground => Outcome::Foreground,
        Plan::OfferInApp => Outcome::OfferInApp,
    }
}

/// Runs the steps one after the other.
///
/// # Errors
/// The message of the first step that failed and may not fail.
pub fn run(steps: &[Step]) -> Result<(), String> {
    for step in steps {
        let output = quiet(Command::new(&step.program).args(&step.args))
            .output()
            .map_err(|e| format!("{}: {e}", step.program.display()));
        let failure = match output {
            Ok(output) if output.status.success() => None,
            Ok(output) => Some(failure_text(&output.stderr, output.status.code())),
            Err(e) => Some(e),
        };
        if let Some(message) = failure
            && !step.may_fail
        {
            return Err(message);
        }
    }
    Ok(())
}

/// The last line a program wrote to stderr, or its exit code.
fn failure_text(stderr: &[u8], code: Option<i32>) -> String {
    let text = String::from_utf8_lossy(stderr);
    text.lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map_or_else(
            || {
                code.map_or_else(
                    || "ended by a signal".to_owned(),
                    |c| format!("exit code {c}"),
                )
            },
            str::to_owned,
        )
}

/// A command without a console window and without input.
fn quiet(command: &mut Command) -> &mut Command {
    command.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        /// `CREATE_NO_WINDOW`.
        const NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(NO_WINDOW);
    }
    command
}

#[cfg(test)]
#[path = "control_tests.rs"]
mod tests;
