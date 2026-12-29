// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork-hotfolderd run` and `status` as processes (spec `hotfolder` 2): the status comes
//! through the address, a configuration with an unknown template is refused with exit code 1
//! (before the address is taken),
//! and no service at the address gives exit code 3.

use std::fs;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

const DAEMON: &str = env!("CARGO_BIN_EXE_spork-hotfolderd");

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn address(root: &Path, name: &str) -> String {
    if cfg!(windows) {
        let unique = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        format!(r"\\.\pipe\spork-imposer-test-{unique}-{name}")
    } else {
        root.join("run")
            .join(format!("{name}.sock"))
            .display()
            .to_string()
    }
}

fn config(root: &Path, template: &str) -> String {
    let dir = |which: &str| {
        let dir = root.join(which);
        fs::create_dir_all(&dir).expect("folder");
        format!("'{}'", dir.display())
    };
    format!(
        "schema_version = 1\n[service]\nstate_dir = '{}'\n\
         [[hotfolder]]\nname = \"a\"\ninput_dir = {}\noutput_dir = {}\nerror_dir = {}\n\
         done = {{ dir = {} }}\ntemplate = \"{template}\"\n",
        root.join("state").display(),
        dir("in"),
        dir("out"),
        dir("error"),
        dir("done"),
    )
}

fn status(address: &str) -> Output {
    Command::new(DAEMON)
        .args(["status", "--json", "--address", address])
        .output()
        .expect("status")
}

#[test]
fn the_status_comes_through_the_address() {
    let site = tempfile::tempdir().expect("temp dir");
    let root = site.path();
    let path = root.join("hotfolders.toml");
    fs::write(&path, config(root, "template.flat-nup")).expect("configuration");
    let address = address(root, "h");
    let mut service = Running(
        Command::new(DAEMON)
            .arg("run")
            .arg("--config")
            .arg(&path)
            .args(["--no-user-library", "--address", &address])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start"),
    );
    let until = Instant::now() + Duration::from_secs(30);
    let out = loop {
        if let Some(status) = service.0.try_wait().expect("child") {
            panic!("the service ended early: {status}");
        }
        let out = status(&address);
        if out.status.success() {
            break out;
        }
        assert_eq!(out.status.code(), Some(3), "{out:?}");
        assert!(Instant::now() < until, "the service does not answer");
        thread::sleep(Duration::from_millis(50));
    };
    let value: Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(value["address"], address);
    assert_eq!(value["server_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(value["status"]["hotfolders"][0]["name"], "a");

    let text = Command::new(DAEMON)
        .args(["status", "--address", &address])
        .output()
        .expect("status");
    assert!(text.status.success());
    let text = String::from_utf8(text.stdout).expect("utf-8");
    assert!(text.contains("a: "), "{text}");

    // A second service at the same address with its own state leaves that state alone.
    let other = root.join("other");
    fs::create_dir_all(&other).expect("folder");
    let other_config = other.join("hotfolders.toml");
    fs::write(&other_config, config(&other, "template.flat-nup")).expect("configuration");
    let second = Command::new(DAEMON)
        .arg("run")
        .arg("--config")
        .arg(&other_config)
        .args(["--no-user-library", "--address", &address])
        .output()
        .expect("second run");
    assert_eq!(second.status.code(), Some(3), "{second:?}");
    assert!(
        !other.join("state").join("owner.lock").exists(),
        "the runtime of the second service did not start"
    );

    #[cfg(unix)]
    {
        let killed = Command::new("kill")
            .arg("-TERM")
            .arg(service.0.id().to_string())
            .status()
            .expect("kill");
        assert!(killed.success());
        let until = Instant::now() + Duration::from_secs(30);
        let ended = loop {
            if let Some(status) = service.0.try_wait().expect("child") {
                break status;
            }
            assert!(Instant::now() < until, "the service does not end");
            thread::sleep(Duration::from_millis(50));
        };
        assert_eq!(ended.code(), Some(0));
        assert_eq!(status(&address).status.code(), Some(3));
    }
}

#[test]
fn an_unknown_template_is_refused() {
    let site = tempfile::tempdir().expect("temp dir");
    let root = site.path();
    let path = root.join("hotfolders.toml");
    fs::write(&path, config(root, "template.does-not-exist")).expect("configuration");
    let out = Command::new(DAEMON)
        .arg("run")
        .arg("--config")
        .arg(&path)
        // An address that cannot be taken anywhere: the configuration is checked first.
        .arg("--no-user-library")
        .arg("--address")
        .arg(path.join("x.sock"))
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("E_HF_TEMPLATE"), "{stderr}");
}

#[test]
fn no_service_gives_exit_code_3() {
    let site = tempfile::tempdir().expect("temp dir");
    let out = status(&address(site.path(), "none"));
    assert_eq!(out.status.code(), Some(3));
}

/// On Windows `service install` changes the computer; `tests/windows_service.rs` covers it.
#[cfg(not(windows))]
#[test]
fn the_service_commands_point_to_the_units_outside_windows() {
    let out = Command::new(DAEMON)
        .args(["service", "install"])
        .output()
        .expect("service");
    assert_eq!(out.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("hotfolder-service.md"),
        "{out:?}"
    );
}
