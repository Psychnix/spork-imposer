// SPDX-License-Identifier: GPL-3.0-or-later

//! The Windows service as the service control manager runs it (spec `hotfolder` 9.2):
//! install, start, status over the pipe, stop, uninstall. Only with
//! `SPORK_WINDOWS_SERVICE_TEST=1` (the CI runner, which runs as administrator), because it
//! changes the computer.
#![cfg(windows)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

const DAEMON: &str = env!("CARGO_BIN_EXE_spork-hotfolderd");

fn daemon(args: &[&str]) -> Output {
    Command::new(DAEMON)
        .args(args)
        .output()
        .expect("spork-hotfolderd")
}

/// Removes the service and the test files, also after a failed assertion.
struct Cleanup {
    data: PathBuf,
    had_config: bool,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = daemon(&["service", "uninstall"]);
        let _ = fs::remove_dir_all(self.data.join("service-test"));
        if !self.had_config {
            let _ = fs::remove_file(self.data.join("hotfolders.toml"));
        }
    }
}

#[test]
fn the_service_installs_starts_answers_stops_and_goes() {
    if std::env::var_os("SPORK_WINDOWS_SERVICE_TEST").is_none_or(|v| v != "1") {
        eprintln!("skipped: set SPORK_WINDOWS_SERVICE_TEST=1 (changes the computer)");
        return;
    }
    let data =
        PathBuf::from(std::env::var_os("PROGRAMDATA").expect("PROGRAMDATA")).join("Spork Imposer");
    let config = data.join("hotfolders.toml");
    assert!(!config.exists(), "{} exists already", config.display());
    let _cleanup = Cleanup {
        data: data.clone(),
        had_config: false,
    };

    let install = daemon(&["service", "install"]);
    assert!(install.status.success(), "{install:?}");
    let text = String::from_utf8_lossy(&install.stdout);
    assert!(text.contains("SporkImposerHotfolder"), "{text}");
    // A second install is refused and changes nothing.
    assert_eq!(daemon(&["service", "install"]).status.code(), Some(3));

    // The folders below the data folder inherit the rights of the service.
    let root = data.join("service-test");
    let dir = |name: &str| {
        let dir = root.join(name);
        fs::create_dir_all(&dir).expect("folder");
        format!("'{}'", dir.display())
    };
    fs::write(
        &config,
        format!(
            "schema_version = 1\n[[hotfolder]]\nname = \"svc\"\ninput_dir = {}\n\
             output_dir = {}\nerror_dir = {}\ndone = {{ dir = {} }}\n\
             template = \"template.flat-nup\"\n",
            dir("in"),
            dir("out"),
            dir("error"),
            dir("done"),
        ),
    )
    .expect("configuration");

    let start = daemon(&["service", "start"]);
    assert!(start.status.success(), "{start:?}");
    let status = daemon(&["status", "--json"]);
    assert!(status.status.success(), "{status:?}");
    let found: serde_json::Value = serde_json::from_slice(&status.stdout).expect("JSON");
    assert_eq!(found["address"], r"\\.\pipe\spork-imposer-hotfolder");
    assert_eq!(found["status"]["hotfolders"][0]["name"], "svc", "{found}");

    let stop = daemon(&["service", "stop"]);
    assert!(stop.status.success(), "{stop:?}");
    assert_eq!(
        daemon(&["status", "--address", r"\\.\pipe\spork-imposer-hotfolder"])
            .status
            .code(),
        Some(3)
    );
    let log = fs::read_to_string(data.join("state").join("logs").join("service.log"))
        .expect("service log");
    assert!(log.contains("hotfolder service started"), "{log}");
    assert!(log.contains("hotfolder service stopped"), "{log}");

    let uninstall = daemon(&["service", "uninstall"]);
    assert!(uninstall.status.success(), "{uninstall:?}");
    assert_eq!(daemon(&["service", "start"]).status.code(), Some(3));
}
