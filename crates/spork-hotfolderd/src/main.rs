// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork-hotfolderd`: the hotfolder service (spec `hotfolder` 2, 9.2).

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use spork_automation::ipc::Address;
use spork_hotfolderd::{RunError, RunOptions, default_config, run, sibling_cli, status};

#[derive(Debug, Parser)]
#[command(
    name = "spork-hotfolderd",
    version,
    about = "Spork Imposer hotfolder service"
)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run the hotfolders in the foreground (also under a service manager).
    Run {
        /// The hotfolders.toml; default: the one of the service or of the user.
        #[arg(long, value_name = "FILE")]
        config: Option<PathBuf>,
        /// Use the places and the address of the system service.
        #[arg(long)]
        service: bool,
        /// Listen at this socket or pipe instead.
        #[arg(long, value_name = "ADDRESS")]
        address: Option<PathBuf>,
        /// Another team folder of the library (also for the jobs).
        #[arg(long = "library-dir", value_name = "DIR")]
        library_dir: Vec<PathBuf>,
        /// Leave the user folder of the library out (also for the jobs).
        #[arg(long)]
        no_user_library: bool,
    },
    /// Print the short status of the running service.
    Status {
        /// Ask the service at this socket or pipe.
        #[arg(long, value_name = "ADDRESS")]
        address: Option<PathBuf>,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Show the status of the service in the notification area (ends only the display).
    Tray {
        /// Ask the service at this socket or pipe.
        #[arg(long, value_name = "ADDRESS")]
        address: Option<PathBuf>,
    },
    /// Install, remove, start or stop the Windows service.
    Service {
        #[command(subcommand)]
        action: ServiceAction,
    },
}

#[derive(Debug, Subcommand)]
enum ServiceAction {
    /// Install the service (as administrator).
    Install,
    /// Stop and remove the service.
    Uninstall,
    /// Start the service.
    Start,
    /// Stop the service.
    Stop,
    /// Run as the service (started by the service control manager).
    #[command(hide = true)]
    Host,
}

#[cfg(windows)]
fn service(action: &ServiceAction) -> Result<(), RunError> {
    use spork_hotfolderd::winsvc;
    let text = match action {
        ServiceAction::Install => winsvc::install()?,
        ServiceAction::Uninstall => winsvc::uninstall()?,
        ServiceAction::Start => winsvc::start()?,
        ServiceAction::Stop => winsvc::stop()?,
        ServiceAction::Host => return winsvc::host(),
    };
    print!("{text}");
    Ok(())
}

#[cfg(not(windows))]
fn service(action: &ServiceAction) -> Result<(), RunError> {
    let _ = action;
    Err(RunError::Usage(
        "`service` manages the Windows service; under Linux and macOS the service runs from \
         the systemd unit or the launchd plist (docs/user/hotfolder-service.md)"
            .into(),
    ))
}

fn run_command(command: Command) -> Result<(), RunError> {
    match command {
        Command::Run {
            config,
            service,
            address,
            library_dir,
            no_user_library,
        } => {
            let config = config
                .or_else(|| default_config(service))
                .ok_or_else(|| RunError::Usage("no configuration file; use --config".into()))?;
            let address = match address {
                Some(path) => Address::new(path),
                None if service => Address::service(),
                None => Address::user().ok_or_else(|| {
                    RunError::Usage("the address of the user is unknown; use --address".into())
                })?,
            };
            run(&RunOptions {
                config,
                service,
                address,
                cli: sibling_cli(),
                library_dirs: library_dir,
                no_user_library,
                log_to_stderr: !service,
            })
        }
        Command::Status { address, json } => {
            let found = status(address.map(Address::new))?;
            if json {
                println!("{}", found.json());
            } else {
                print!("{}", found.text());
            }
            Ok(())
        }
        Command::Tray { address } => spork_hotfolderd::tray::run(address.map(Address::new)),
        Command::Service { action } => service(&action),
    }
}

fn main() -> ExitCode {
    match run_command(Args::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("spork-hotfolderd: {}", error.message());
            ExitCode::from(error.exit_code())
        }
    }
}
