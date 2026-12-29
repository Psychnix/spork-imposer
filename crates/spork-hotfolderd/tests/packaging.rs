// SPDX-License-Identifier: GPL-3.0-or-later

//! The systemd units and the launchd plist (spec `hotfolder` 9.2) agree with the places and
//! addresses the program uses: socket, state folder, configuration, arguments.

use std::fs;
use std::path::{Path, PathBuf};

fn packaging(file: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packaging")
        .join(file);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The value of `key=` in a unit file; every key appears once.
fn unit_value<'a>(unit: &'a str, key: &str) -> &'a str {
    let mut values = unit
        .lines()
        .filter_map(|line| line.strip_prefix(key)?.strip_prefix('='));
    let value = values.next().unwrap_or_else(|| panic!("no {key}="));
    assert!(values.next().is_none(), "{key}= twice");
    value
}

#[test]
fn the_system_unit_runs_the_service_with_its_places() {
    let unit = packaging("linux/spork-hotfolderd.service");
    assert!(unit_value(&unit, "ExecStart").ends_with("spork-hotfolderd run --service"));
    assert_eq!(unit_value(&unit, "User"), "spork-imposer");
    assert_eq!(unit_value(&unit, "Group"), "spork-imposer");
    // The socket folder may hold only the service and its group (spec 10.1).
    assert_eq!(unit_value(&unit, "RuntimeDirectoryMode"), "0770");
    assert_eq!(unit_value(&unit, "KillMode"), "mixed");
    assert_eq!(unit_value(&unit, "ProtectSystem"), "strict");
    let runtime = unit_value(&unit, "RuntimeDirectory");
    let state = unit_value(&unit, "StateDirectory");
    let config = unit_value(&unit, "ConfigurationDirectory");
    assert_eq!(
        unit_value(&unit, "ReadWritePaths"),
        format!("/etc/{config}")
    );
    if cfg!(target_os = "linux") {
        use spork_automation::ipc::Address;
        assert_eq!(
            Address::service().path(),
            Path::new(&format!("/run/{runtime}/hotfolder.sock"))
        );
        assert_eq!(
            spork_hotfolderd::default_state_dir(true),
            Some(PathBuf::from(format!("/var/lib/{state}")))
        );
        assert_eq!(
            spork_hotfolderd::default_config(true),
            Some(PathBuf::from(format!("/etc/{config}/hotfolders.toml")))
        );
    }
    let sysusers = packaging("linux/spork-imposer.sysusers");
    assert!(
        sysusers
            .lines()
            .any(|line| line.starts_with("u spork-imposer ")
                && line.ends_with(&format!("/var/lib/{state}")))
    );
}

#[test]
fn the_user_unit_runs_with_the_places_of_the_user() {
    let unit = packaging("linux/spork-hotfolderd.user.service");
    assert!(unit_value(&unit, "ExecStart").ends_with("spork-hotfolderd run"));
    assert!(!unit.contains("User="));
    assert_eq!(unit_value(&unit, "WantedBy"), "default.target");
}

#[test]
fn the_launch_agent_runs_with_the_places_of_the_user() {
    let plist = packaging("macos/spork-imposer.hotfolderd.plist");
    let arguments: Vec<&str> = plist
        .split("<key>ProgramArguments</key>")
        .nth(1)
        .and_then(|rest| rest.split("</array>").next())
        .expect("ProgramArguments")
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("<string>")?
                .strip_suffix("</string>")
        })
        .collect();
    assert_eq!(arguments.len(), 2, "{arguments:?}");
    assert!(arguments[0].ends_with("/spork-hotfolderd"));
    assert_eq!(arguments[1], "run");
    assert!(plist.contains("<key>Label</key>\n    <string>spork-imposer.hotfolderd</string>"));
    // Every opened element is closed: a cheap check that the file is well formed.
    for tag in ["dict", "array", "plist"] {
        assert_eq!(
            plist.matches(&format!("<{tag}>")).count() + plist.matches(&format!("<{tag} ")).count(),
            plist.matches(&format!("</{tag}>")).count(),
            "{tag}"
        );
    }
}
