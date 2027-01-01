// SPDX-License-Identifier: GPL-3.0-or-later

//! The hotfolder service put together (spec `hotfolder` 2, 9, 10): the checks against the
//! templates of the library, the service log, the runtime with its [`Service`] and the IPC
//! server, until Ctrl+C or SIGTERM. `spork-hotfolderd run` and `spork hotfolder run` both call
//! [`run`]; `spork-hotfolderd status` calls [`status`].

mod log;
mod templates;
pub mod tray;
#[cfg(windows)]
pub mod winsvc;

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread;

use serde_json::json;
use spork_automation::config::{self, RealEnvironment};
use spork_automation::control::{
    AutomationClient, Notification, Service, ServiceOptions, Status, Validator,
};
use spork_automation::finding::{Severity, codes};
use spork_automation::ipc::{self, Access, Address, ConnectError, IpcClient};
use spork_automation::runtime::RuntimeOptions;
use spork_automation::{Finding, SystemClock};
use spork_library::{Library, LibraryDirs, TeamDir};

pub use templates::template_info;

/// Version of the service program.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How [`run`] runs.
#[derive(Clone, Debug)]
pub struct RunOptions {
    /// `hotfolders.toml`.
    pub config: PathBuf,
    /// The places of the system service (spec 3.1, 9.2) instead of those of the user.
    pub service: bool,
    /// Where the IPC server listens.
    pub address: Address,
    /// The `spork` program, unless the configuration names one.
    pub cli: PathBuf,
    /// Team folders of the library from the command line, besides those of the configuration.
    pub library_dirs: Vec<PathBuf>,
    /// Leave the user folder of the library out (also for the jobs).
    pub no_user_library: bool,
    /// Copy the service log to stderr (foreground).
    pub log_to_stderr: bool,
}

/// Why [`run`] or [`status`] failed; [`RunError::exit_code`] follows the command line.
#[derive(Debug)]
pub enum RunError {
    /// The configuration has errors (exit code 1).
    Config(Vec<Finding>),
    /// Wrong arguments (exit code 2).
    Usage(String),
    /// A file, the address or the owner lock (exit code 3).
    Io(String),
}

impl RunError {
    /// The exit code of spec `cli` 2.
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Config(_) => 1,
            Self::Usage(_) => 2,
            Self::Io(_) => 3,
        }
    }

    /// The text for stderr.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::Config(findings) => {
                let mut text = String::from("the configuration has errors:");
                for finding in findings {
                    let _ = write!(text, "\n  {}", finding_line(finding));
                }
                text
            }
            Self::Usage(message) | Self::Io(message) => message.clone(),
        }
    }
}

/// One line for a finding: code, hotfolder, field and values (no secrets are in findings).
#[must_use]
pub fn finding_line(finding: &Finding) -> String {
    let mut line = finding.code.clone();
    if let Some(hotfolder) = &finding.hotfolder {
        let _ = write!(line, " [{hotfolder}]");
    }
    if let Some(field) = &finding.field {
        let _ = write!(line, " {field}");
    }
    for (name, value) in &finding.args {
        let _ = write!(line, " {name}={value}");
    }
    line
}

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// The folder of the system service on Windows and macOS (spec 3.1).
fn system_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        Some(var("PROGRAMDATA")?.join("Spork Imposer"))
    } else if cfg!(target_os = "macos") {
        Some(PathBuf::from("/Library/Application Support/Spork Imposer"))
    } else {
        None
    }
}

/// The configuration folder of the user, as the app uses it.
#[must_use]
pub fn user_config_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        var("APPDATA")?
    } else if cfg!(target_os = "macos") {
        var("HOME")?.join("Library").join("Application Support")
    } else {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))?
    };
    Some(base.join("spork-imposer"))
}

/// The data folder of the user, as the app uses it.
fn user_data_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        var("APPDATA")?
    } else if cfg!(target_os = "macos") {
        var("HOME")?.join("Library").join("Application Support")
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local").join("share")))?
    };
    Some(base.join("spork-imposer"))
}

/// Where `hotfolders.toml` lies when no path is given (spec 3.1).
#[must_use]
pub fn default_config(service: bool) -> Option<PathBuf> {
    if service {
        system_dir()
            .map(|d| d.join("hotfolders.toml"))
            .or_else(|| Some(PathBuf::from("/etc/spork-imposer/hotfolders.toml")))
    } else {
        user_config_dir().map(|d| d.join("hotfolders.toml"))
    }
}

/// The state folder when the configuration names none (spec 3.1).
#[must_use]
pub fn default_state_dir(service: bool) -> Option<PathBuf> {
    if service {
        system_dir()
            .map(|d| d.join("state"))
            .or_else(|| Some(PathBuf::from("/var/lib/spork-imposer")))
    } else {
        user_data_dir().map(|d| d.join("state"))
    }
}

/// The `spork` program next to the running one.
#[must_use]
pub fn sibling_cli() -> PathBuf {
    let name = format!("spork{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(&name)))
        .unwrap_or_else(|| PathBuf::from(name))
}

/// The library for the checks: the team folders of the configuration and of the command
/// line, and the user folder unless left out.
fn library(config: &config::Config, extra: &[PathBuf], no_user_library: bool) -> Library {
    let team = config
        .service
        .library_dirs
        .iter()
        .chain(extra)
        .map(|path| TeamDir {
            path: path.clone(),
            read_only: true,
        })
        .collect();
    Library::load(&LibraryDirs {
        team,
        user: if no_user_library {
            None
        } else {
            spork_library::user_dir()
        },
    })
}

/// The checks of spec 3.3 with the templates of the library the configuration names.
fn validator(service: bool, extra: Vec<PathBuf>, no_user_library: bool) -> Validator {
    Arc::new(move |config: &config::Config| {
        let library = library(config, &extra, no_user_library);
        let environment = RealEnvironment::new(service, |reference: &str| {
            templates::lookup(&library, reference)
        });
        config::validate(config, &environment)
    })
}

/// The folders against the working folder of the service; the jobs run in another one.
fn absolute_dirs(dirs: &[PathBuf]) -> Vec<PathBuf> {
    dirs.iter()
        .map(|dir| std::path::absolute(dir).unwrap_or_else(|_| dir.clone()))
        .collect()
}

/// The arguments every job gets from the command line of the service.
fn job_args(options: &RunOptions) -> Vec<String> {
    let mut args = Vec::new();
    for dir in &options.library_dirs {
        args.push("--library-dir".to_owned());
        args.push(dir.display().to_string());
    }
    if options.no_user_library {
        args.push("--no-user-library".to_owned());
    }
    args
}

/// The state folder the configuration file names, for the log before the runtime starts.
fn state_dir_of(path: &Path, default: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(path).ok()?;
    let config = config::parse(&text).ok()?;
    Some(if config.service.state_dir.as_os_str().is_empty() {
        default.to_path_buf()
    } else {
        config.service.state_dir
    })
}

/// The folder of `service.log`: the state folder of the configuration. When the file cannot
/// be read and nothing goes to stderr (a service), the default state folder, so the reason
/// the service stops is written somewhere.
fn log_dir(options: &RunOptions, default: &Path) -> Option<PathBuf> {
    state_dir_of(&options.config, default)
        .or_else(|| (!options.log_to_stderr).then(|| default.to_path_buf()))
}

/// Reads and checks the configuration file without side effects.
fn precheck(path: &Path, validate: &Validator) -> Result<(), RunError> {
    let text =
        fs::read_to_string(path).map_err(|e| RunError::Io(format!("{}: {e}", path.display())))?;
    let findings = match config::parse(&text) {
        Ok(config) => validate(&config),
        Err(finding) => vec![finding],
    };
    if findings.iter().any(|f| f.severity == Severity::Error) {
        return Err(RunError::Config(findings));
    }
    Ok(())
}

fn is_io(finding: &Finding) -> bool {
    finding.code == codes::IO || finding.code == codes::OWNED
}

/// Runs the hotfolders of `options.config` until Ctrl+C or SIGTERM.
///
/// # Errors
/// The configuration has errors, another process owns it, the address is taken, or the
/// signal handler cannot be installed.
pub fn run(options: &RunOptions) -> Result<(), RunError> {
    let (stop_sender, stop) = channel();
    ctrlc::set_handler(move || {
        let _ = stop_sender.send(());
    })
    .map_err(|e| RunError::Io(format!("cannot handle Ctrl+C: {e}")))?;
    run_until(options, &stop, || {})
}

/// Runs the hotfolders of `options.config` until `stop` gets a message or its sender goes;
/// `started` is called once the address is served (a service manager reports it running).
///
/// # Errors
/// As [`run`], without the signal handler.
pub fn run_until(
    options: &RunOptions,
    stop: &Receiver<()>,
    started: impl FnOnce(),
) -> Result<(), RunError> {
    // Relative folders would change their meaning in the jobs, which run elsewhere.
    let options = &RunOptions {
        library_dirs: absolute_dirs(&options.library_dirs),
        ..options.clone()
    };
    let default_state = default_state_dir(options.service)
        .ok_or_else(|| RunError::Io("the state folder of the user is unknown".to_owned()))?;
    log::install(
        log_dir(options, &default_state).as_deref(),
        options.log_to_stderr,
    );

    let access = if options.service {
        Access::Service
    } else {
        Access::User
    };
    let validate = validator(
        options.service,
        options.library_dirs.clone(),
        options.no_user_library,
    );
    // A configuration with errors is refused before anything is taken or touched; the
    // runtime checks the file again when it starts.
    precheck(&options.config, &validate)?;
    // The address comes first: a second service must not touch the state or the inputs.
    let reserved = ipc::reserve(&options.address, access)
        .map_err(|e| RunError::Io(format!("{}: {e}", options.address)))?;
    let service = Arc::new(launch(options, default_state, validate)?);
    let client: Arc<dyn AutomationClient> = Arc::clone(&service) as Arc<dyn AutomationClient>;
    let server = match reserved.serve(client, VERSION) {
        Ok(server) => server,
        Err(e) => {
            service.halt();
            return Err(RunError::Io(format!("{}: {e}", options.address)));
        }
    };
    tracing::info!(
        version = VERSION,
        config = %options.config.display(),
        address = %options.address,
        state_dir = %service.current_state_dir().display(),
        "hotfolder service started"
    );
    log_jobs(&service);
    started();
    let _ = stop.recv();
    tracing::info!("hotfolder service stops");
    server.stop();
    service.halt();
    tracing::info!("hotfolder service stopped");
    Ok(())
}

/// Starts the runtime of `options.config` in this process, without an IPC server and without
/// a service log: the app runs the hotfolders itself and talks to the returned [`Service`]
/// through [`AutomationClient`] (spec 9.2 "In der App"). `options.address` and
/// `options.log_to_stderr` are not used. The runtime ends when the service is halted or
/// dropped.
///
/// # Errors
/// The configuration has errors, or another process owns its state folder.
pub fn start_in_process(options: &RunOptions) -> Result<Service, RunError> {
    let options = &RunOptions {
        library_dirs: absolute_dirs(&options.library_dirs),
        ..options.clone()
    };
    let default_state = default_state_dir(options.service)
        .ok_or_else(|| RunError::Io("the state folder of the user is unknown".to_owned()))?;
    let validate = validator(
        options.service,
        options.library_dirs.clone(),
        options.no_user_library,
    );
    precheck(&options.config, &validate)?;
    launch(options, default_state, validate)
}

/// Starts the runtime; findings about files or the owner are IO errors.
fn launch(
    options: &RunOptions,
    default_state: PathBuf,
    validate: Validator,
) -> Result<Service, RunError> {
    let mut runtime = RuntimeOptions::new(options.cli.clone(), Arc::new(SystemClock::new()));
    runtime.extra_args = job_args(options);
    Service::start(ServiceOptions {
        config_path: options.config.clone(),
        default_state_dir: default_state,
        runtime,
        validate,
    })
    .map_err(|findings| {
        if findings.iter().any(is_io) {
            RunError::Io(
                findings
                    .iter()
                    .map(finding_line)
                    .collect::<Vec<_>>()
                    .join("; "),
            )
        } else {
            RunError::Config(findings)
        }
    })
}

/// Writes the states of the jobs into the service log: hotfolder, job, state and error code,
/// no parameter values or file contents.
fn log_jobs(service: &Service) {
    let notifications = service.subscribe();
    let spawned = thread::Builder::new()
        .name("spork-service-log".to_owned())
        .spawn(move || {
            for notification in notifications {
                if let Notification::JobChanged { hotfolder, entry } = notification {
                    let code = entry.error.as_ref().map_or("", |e| e.code.as_str());
                    tracing::info!(
                        hotfolder = %hotfolder,
                        job = %entry.job,
                        state = ?entry.state,
                        code,
                        "job"
                    );
                }
            }
        });
    if let Err(e) = spawned {
        tracing::warn!("no thread for the job log: {e}");
    }
}

/// What [`status`] found.
#[derive(Debug)]
pub struct Found {
    /// Where the service answered.
    pub address: Address,
    /// Version of the service program.
    pub server_version: String,
    /// Its status.
    pub status: Status,
}

impl Found {
    /// The short status for people: one line per hotfolder.
    #[must_use]
    pub fn text(&self) -> String {
        let mut text = format!(
            "hotfolder service {} at {}\nconfiguration {}\n",
            self.server_version, self.address, self.status.config_path
        );
        if let Some(owner) = &self.status.owner {
            let _ = writeln!(text, "owner {owner}");
        }
        for folder in &self.status.hotfolders {
            let state = serde_json::to_value(folder.state)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default();
            let _ = write!(
                text,
                "{}: {state}, waiting {}, running {}, done 24h {}, errors 24h {}",
                folder.name, folder.waiting, folder.running, folder.done_24h, folder.errors_24h
            );
            if let Some(error) = &folder.last_error {
                let _ = write!(text, ", last error: {error}");
            }
            text.push('\n');
        }
        text
    }

    /// The short status for programs (`--json`).
    #[must_use]
    pub fn json(&self) -> serde_json::Value {
        json!({
            "address": self.address.to_string(),
            "server_version": self.server_version,
            "status": self.status,
        })
    }
}

/// Asks the service at `address`, or without one the system service and then the service of
/// the user, for its status.
///
/// # Errors
/// No service answers, or it speaks another protocol.
pub fn status(address: Option<Address>) -> Result<Found, RunError> {
    let client = connect(address, VERSION)?;
    let address = client.address().clone();
    let status = client
        .status()
        .map_err(|e| RunError::Io(format!("{address}: {e}")))?;
    Ok(Found {
        server_version: client.welcome().server_version.clone(),
        address,
        status,
    })
}

/// Connects to the service at `address`, or without one to the system service and then to the
/// service of the user; `client_version` goes into `hello`.
///
/// # Errors
/// No service answers, or the one that answers speaks another protocol or refuses.
pub fn connect(address: Option<Address>, client_version: &str) -> Result<IpcClient, RunError> {
    let addresses: Vec<Address> = match address {
        Some(address) => vec![address],
        None => std::iter::once(Address::service())
            .chain(Address::user())
            .collect(),
    };
    let mut tried = Vec::new();
    for address in addresses {
        match IpcClient::connect(&address, client_version) {
            Ok(client) => return Ok(client),
            Err(error @ (ConnectError::Protocol(_) | ConnectError::Refused(_))) => {
                return Err(RunError::Io(format!("{address}: {error}")));
            }
            Err(ConnectError::Io(e)) => tried.push(format!("{address} ({e})")),
        }
    }
    Err(RunError::Io(format!(
        "no hotfolder service answers: {}",
        tried.join(", ")
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_logs_to_the_default_state_folder_when_its_configuration_is_unreadable() {
        let root = tempfile::tempdir().expect("temp");
        let default = root.path().join("state");
        let mut options = RunOptions {
            config: root.path().join("missing.toml"),
            service: true,
            address: Address::new("h.sock"),
            cli: PathBuf::from("spork"),
            library_dirs: Vec::new(),
            no_user_library: true,
            log_to_stderr: false,
        };
        assert_eq!(log_dir(&options, &default), Some(default.clone()));
        fs::write(&options.config, "schema_version = ").expect("write");
        assert_eq!(log_dir(&options, &default), Some(default.clone()));
        // In the foreground the reason goes to stderr; no folder is made for it.
        options.log_to_stderr = true;
        assert_eq!(log_dir(&options, &default), None);
        let own = root.path().join("own");
        fs::write(
            &options.config,
            format!(
                "schema_version = 1\n[service]\nstate_dir = '{}'\n",
                own.display()
            ),
        )
        .expect("write");
        assert_eq!(log_dir(&options, &default), Some(own));
    }

    #[test]
    fn jobs_get_absolute_library_folders() {
        let options = RunOptions {
            config: PathBuf::from("h.toml"),
            service: false,
            address: Address::new("h.sock"),
            cli: PathBuf::from("spork"),
            library_dirs: absolute_dirs(&[PathBuf::from("team/lib")]),
            no_user_library: true,
            log_to_stderr: false,
        };
        let args = job_args(&options);
        assert_eq!(args[0], "--library-dir");
        let dir = PathBuf::from(&args[1]);
        assert!(dir.is_absolute(), "{}", dir.display());
        assert!(dir.ends_with("team/lib"));
        assert_eq!(args[2], "--no-user-library");
    }

    /// The template errors of a hotfolder with the built-in saddle-stitched booklet.
    fn template_errors(params: &str) -> Vec<Finding> {
        let site = tempfile::tempdir().expect("temp dir");
        let dir = |which: &str| {
            let dir = site.path().join(which);
            fs::create_dir_all(&dir).expect("folder");
            format!("'{}'", dir.display())
        };
        let text = format!(
            "schema_version = 1\n[service]\nstate_dir = '{}'\n\
             [[hotfolder]]\nname = \"a\"\ninput_dir = {}\noutput_dir = {}\nerror_dir = {}\n\
             done = {{ dir = {} }}\ntemplate = \"template.booklet-saddle\"\nparams = {params}\n",
            site.path().join("state").display(),
            dir("in"),
            dir("out"),
            dir("error"),
            dir("done"),
        );
        let config = config::parse(&text).expect("configuration");
        validator(false, Vec::new(), true)(&config)
            .into_iter()
            .filter(|f| f.code == codes::TEMPLATE)
            .collect()
    }

    #[test]
    fn a_size_choice_takes_every_spelling_the_template_takes() {
        for value in [
            r#""A6""#,
            r#""105x148mm""#,
            r#""105 x 148 mm""#,
            r#""{\"w\": \"105mm\", \"h\": \"148mm\"}""#,
        ] {
            let errors = template_errors(&format!("{{ finished = {value} }}"));
            assert!(errors.is_empty(), "{value}: {errors:?}");
        }
        assert_eq!(template_errors(r#"{ finished = "A2" }"#).len(), 1);
    }
}
