// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::*;
use crate::control::{HotfolderInfo, JobSummary};
use crate::finding::codes;
use crate::runtime::FolderState;

/// Answers every call with fixed values and records what it was asked.
#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<String>>,
    subscribers: Mutex<Vec<Sender<Notification>>>,
}

impl Fake {
    fn record(&self, call: String) {
        lock(&self.calls).push(call);
    }

    fn calls(&self) -> Vec<String> {
        lock(&self.calls).clone()
    }

    fn notify(&self, notification: &Notification) {
        lock(&self.subscribers).retain(|s| s.send(notification.clone()).is_ok());
    }
}

fn status() -> Status {
    Status {
        owner: Some("spork-test 1".to_owned()),
        config_path: "/x/hotfolders.toml".to_owned(),
        config_hash: "abc".to_owned(),
        state_dir: None,
        hotfolders: vec![HotfolderInfo {
            name: "a".to_owned(),
            enabled: true,
            state: FolderState::Watching,
            waiting: 1,
            running: 0,
            done_24h: 2,
            errors_24h: 0,
            last_error: None,
        }],
    }
}

impl AutomationClient for Fake {
    fn status(&self) -> Result<Status, ControlError> {
        Ok(status())
    }

    fn list_jobs(&self, query: &JobQuery) -> Result<JobList, ControlError> {
        self.record(format!(
            "list_jobs {:?} {}",
            query.hotfolder.as_deref(),
            query.limit
        ));
        Ok(JobList {
            jobs: Vec::new(),
            more: true,
        })
    }

    fn get_job(&self, hotfolder: &str, job: &str) -> Result<JobDetail, ControlError> {
        if job == "missing" {
            return Err(ControlError::new(ErrorCode::NoSuchJob, job.to_owned()));
        }
        Ok(JobDetail {
            hotfolder: hotfolder.to_owned(),
            job: job.to_owned(),
            entries: Vec::new(),
            log: Some("log text".to_owned()),
        })
    }

    fn pause(&self, hotfolder: &str) -> Result<(), ControlError> {
        self.record(format!("pause {hotfolder}"));
        Ok(())
    }

    fn resume(&self, hotfolder: &str) -> Result<(), ControlError> {
        self.record(format!("resume {hotfolder}"));
        Ok(())
    }

    fn cancel(&self, hotfolder: &str, job: &str) -> Result<(), ControlError> {
        self.record(format!("cancel {hotfolder} {job}"));
        Err(ControlError::new(ErrorCode::NotAllowed, "it has ended"))
    }

    fn retry(&self, hotfolder: &str, job: &str) -> Result<String, ControlError> {
        self.record(format!("retry {hotfolder} {job}"));
        Ok("new-job".to_owned())
    }

    fn retry_actions(&self, hotfolder: &str, job: &str) -> Result<(), ControlError> {
        self.record(format!("retry_actions {hotfolder} {job}"));
        Ok(())
    }

    fn get_config(&self) -> Result<ConfigText, ControlError> {
        Ok(ConfigText {
            toml: "schema_version = 1\n".to_owned(),
            hash: "abc".to_owned(),
            base_dir: Some(PathBuf::from("/srv/hot")),
        })
    }

    fn validate_config(&self, toml: &str) -> Result<Vec<Finding>, ControlError> {
        self.record(format!("validate_config {toml}"));
        Ok(vec![Finding::new(codes::CONFIG_SYNTAX).hotfolder("a")])
    }

    fn save_config(&self, toml: &str, base_hash: &str) -> Result<Saved, ControlError> {
        self.record(format!("save_config {toml} {base_hash}"));
        if base_hash == "old" {
            return Err(ControlError::new(ErrorCode::Conflict, "the file changed"));
        }
        let mut error = ControlError::new(ErrorCode::InvalidConfig, "errors");
        error.findings = vec![Finding::new(codes::DIR_MISSING).hotfolder("a")];
        Err(error)
    }

    fn test_file(&self, hotfolder: &str, path: &Path) -> Result<FileTest, ControlError> {
        self.record(format!("test_file {hotfolder} {}", path.display()));
        Ok(FileTest {
            candidate: true,
            reasons: Vec::new(),
            params: BTreeMap::new(),
            template: "template.flat-nup".to_owned(),
            sidecar: None,
            outputs: Some(vec!["x.pdf".to_owned()]),
            output_error: None,
        })
    }

    fn subscribe(&self) -> Receiver<Notification> {
        let (sender, receiver) = channel();
        lock(&self.subscribers).push(sender);
        receiver
    }
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A fresh address; the folder (Unix) is kept by the returned guard.
fn address(dir: &tempfile::TempDir) -> Address {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    if cfg!(windows) {
        let _ = dir;
        Address::new(format!(r"\\.\pipe\spork-test-{}-{n}", std::process::id()))
    } else {
        Address::new(dir.path().join(format!("r{n}")).join("h.sock"))
    }
}

fn start(access: Access) -> (tempfile::TempDir, Arc<Fake>, Server) {
    let dir = tempfile::tempdir().expect("temp dir");
    let fake = Arc::new(Fake::default());
    let address = address(&dir);
    let client: Arc<dyn AutomationClient> = Arc::clone(&fake) as Arc<dyn AutomationClient>;
    let server = serve(client, &address, access, "9.9.9").expect("serve");
    (dir, fake, server)
}

/// A connection that sends and reads raw lines.
struct Raw {
    reader: BufReader<Box<dyn Read + Send>>,
    writer: Box<dyn Write + Send>,
}

impl Raw {
    fn open(address: &Address) -> Self {
        let (read, write) = transport::connect(address)
            .expect("connect")
            .split()
            .expect("split");
        Self {
            reader: BufReader::new(read),
            writer: write,
        }
    }

    /// Sends a line the server may stop reading halfway (it closes the connection).
    fn send_cut(&mut self, line: &str) {
        let _ = self.writer.write_all(line.as_bytes());
        let _ = self.writer.write_all(b"\n");
        let _ = self.writer.flush();
    }

    fn send(&mut self, line: &str) {
        self.writer.write_all(line.as_bytes()).expect("write");
        self.writer.write_all(b"\n").expect("write");
        self.writer.flush().expect("flush");
    }

    /// The next message, or `None` when the server closed the connection.
    fn read(&mut self) -> Option<Value> {
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(serde_json::from_str(&line).expect("json")),
        }
    }

    fn hello(&mut self) {
        self.send(r#"{"jsonrpc":"2.0","id":0,"method":"hello","params":{"client_version":"t","protocol":1}}"#);
        assert!(self.read().expect("welcome").get("result").is_some());
    }
}

#[test]
fn every_call_goes_through_the_connection() {
    let (_dir, fake, server) = start(Access::User);
    let client = IpcClient::connect(server.address(), "1.2.3").expect("connect");
    assert_eq!(client.welcome().server_version, "9.9.9");
    assert_eq!(client.welcome().protocol, PROTOCOL);
    assert_eq!(client.welcome().owner.as_deref(), Some("spork-test 1"));

    assert_eq!(client.status().expect("status"), status());
    let query = JobQuery {
        hotfolder: Some("a".to_owned()),
        limit: 7,
        ..JobQuery::default()
    };
    assert!(client.list_jobs(&query).expect("list").more);
    let detail = client.get_job("a", "j1").expect("job");
    assert_eq!(detail.log.as_deref(), Some("log text"));
    assert_eq!(
        client.get_job("a", "missing").expect_err("no job").code,
        ErrorCode::NoSuchJob
    );
    client.pause("a").expect("pause");
    client.resume("a").expect("resume");
    let refused = client.cancel("a", "j1").expect_err("cancel");
    assert_eq!(refused.code, ErrorCode::NotAllowed);
    assert_eq!(refused.message, "it has ended");
    assert_eq!(client.retry("a", "j1").expect("retry"), "new-job");
    client.retry_actions("a", "j1").expect("retry actions");
    let config = client.get_config().expect("config");
    assert_eq!(config.hash, "abc");
    assert_eq!(config.base_dir, Some(PathBuf::from("/srv/hot")));
    let findings = client.validate_config("x = 1").expect("validate");
    assert_eq!(findings[0].code, codes::CONFIG_SYNTAX);
    assert_eq!(
        client.save_config("x", "old").expect_err("conflict").code,
        ErrorCode::Conflict
    );
    let invalid = client.save_config("x", "abc").expect_err("invalid");
    assert_eq!(invalid.code, ErrorCode::InvalidConfig);
    assert_eq!(invalid.findings[0].code, codes::DIR_MISSING);
    let test = client
        .test_file("a", Path::new("in/x.pdf"))
        .expect("test file");
    assert_eq!(test.outputs, Some(vec!["x.pdf".to_owned()]));

    assert_eq!(
        fake.calls(),
        [
            "list_jobs Some(\"a\") 7",
            "pause a",
            "resume a",
            "cancel a j1",
            "retry a j1",
            "retry_actions a j1",
            "validate_config x = 1",
            "save_config x old",
            "save_config x abc",
            &format!("test_file a {}", Path::new("in/x.pdf").display()),
        ]
    );
}

#[test]
fn a_subscription_delivers_notifications() {
    let (_dir, fake, server) = start(Access::User);
    let client = IpcClient::connect(server.address(), "1").expect("connect");
    let notifications = client.subscribe();
    // The subscription registers on the server's thread: wait for it.
    for _ in 0..200 {
        if !lock(&fake.subscribers).is_empty() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let sent = Notification::StatusChanged { status: status() };
    fake.notify(&sent);
    let got = notifications
        .recv_timeout(Duration::from_secs(10))
        .expect("notification");
    assert_eq!(got, sent);
    // Calls still work on the other connection.
    client.pause("a").expect("pause");
}

#[test]
fn the_first_call_must_be_hello() {
    let (_dir, fake, server) = start(Access::User);
    let mut raw = Raw::open(server.address());
    raw.send(r#"{"jsonrpc":"2.0","id":1,"method":"pause","params":{"hotfolder":"a"}}"#);
    let answer = raw.read().expect("answer");
    assert_eq!(answer["error"]["code"], json!(-32602));
    assert_eq!(answer["error"]["data"]["code"], json!("invalid-params"));
    assert!(raw.read().is_none(), "the connection ends");
    assert!(fake.calls().is_empty());
}

#[test]
fn another_protocol_gets_the_welcome_and_the_end() {
    let (_dir, _fake, server) = start(Access::User);
    let mut raw = Raw::open(server.address());
    raw.send(
        r#"{"jsonrpc":"2.0","id":1,"method":"hello","params":{"client_version":"t","protocol":2}}"#,
    );
    let answer = raw.read().expect("answer");
    assert_eq!(answer["result"]["protocol"], json!(PROTOCOL));
    assert!(raw.read().is_none(), "the connection ends");
}

#[test]
fn unreadable_and_unknown_requests_get_their_codes() {
    let (_dir, _fake, server) = start(Access::User);
    let mut raw = Raw::open(server.address());
    raw.hello();
    raw.send(r#"{"jsonrpc":"2.0","id":2,"method":"frobnicate"}"#);
    assert_eq!(raw.read().expect("answer")["error"]["code"], json!(-32601));
    raw.send(r#"{"jsonrpc":"2.0","id":3,"method":"pause","params":{"folder":"a"}}"#);
    assert_eq!(raw.read().expect("answer")["error"]["code"], json!(-32602));
    raw.send(r#"{"id":4,"method":"status"}"#);
    assert_eq!(raw.read().expect("answer")["error"]["code"], json!(-32600));
    raw.send(r#"{"jsonrpc":"2.0","id":5,"method":"status"}"#);
    assert_eq!(raw.read().expect("answer")["id"], json!(5));
    raw.send("not json");
    assert_eq!(raw.read().expect("answer")["error"]["code"], json!(-32700));
    assert!(raw.read().is_none(), "the connection ends");
}

#[test]
fn a_message_over_the_limit_ends_the_connection() {
    let (_dir, fake, server) = start(Access::User);
    let mut raw = Raw::open(server.address());
    raw.hello();
    let toml = "x".repeat(MAX_REQUEST);
    let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "validate_config",
                          "params": { "toml": toml } });
    raw.send_cut(&request.to_string());
    assert_eq!(raw.read().expect("answer")["error"]["code"], json!(-32700));
    assert!(raw.read().is_none(), "the connection ends");
    assert!(fake.calls().is_empty());
}

#[test]
fn a_second_server_at_the_same_address_does_not_start() {
    let (_dir, _fake, server) = start(Access::User);
    let other: Arc<dyn AutomationClient> = Arc::new(Fake::default());
    let error = serve(other, server.address(), Access::User, "1").expect_err("taken");
    assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
}

#[test]
fn after_the_stop_calls_are_unavailable() {
    let (_dir, _fake, server) = start(Access::User);
    let address = server.address().clone();
    let client = IpcClient::connect(&address, "1").expect("connect");
    server.stop();
    #[cfg(unix)]
    assert!(!address.path().exists(), "the socket file is removed");
    // The open connection answers once more (the server stops) or is gone.
    let first = client.status().expect_err("stopped");
    assert_eq!(first.code, ErrorCode::Unavailable);
    let second = client.status().expect_err("stopped");
    assert_eq!(second.code, ErrorCode::Unavailable);
    assert!(matches!(
        IpcClient::connect(&address, "1"),
        Err(ConnectError::Io(_))
    ));
}

#[cfg(unix)]
mod unix {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    use super::*;

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).expect("metadata").permissions().mode() & 0o7777
    }

    fn private_folder(path: &Path) {
        fs::create_dir_all(path).expect("folder");
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("mode");
    }

    /// A folder that others may use (`/tmp`, a share) is refused and keeps its mode; a second
    /// start at a running service's address leaves the folder alone too.
    #[test]
    fn a_shared_folder_is_refused_and_left_as_it_is() {
        let dir = tempfile::tempdir().expect("temp dir");
        let shared = dir.path().join("shared");
        fs::create_dir(&shared).expect("folder");
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o1777)).expect("mode");
        let client: Arc<dyn AutomationClient> = Arc::new(Fake::default());
        let address = Address::new(shared.join("h.sock"));
        let error = serve(Arc::clone(&client), &address, Access::User, "1").expect_err("shared");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(mode(&shared), 0o1777);
        assert!(!address.path().exists());

        let group = dir.path().join("group");
        fs::create_dir(&group).expect("folder");
        fs::set_permissions(&group, fs::Permissions::from_mode(0o770)).expect("mode");
        let address = Address::new(group.join("h.sock"));
        assert!(serve(Arc::clone(&client), &address, Access::User, "1").is_err());
        assert_eq!(mode(&group), 0o770, "a user socket needs 0700");
        let server = serve(Arc::clone(&client), &address, Access::Service, "1").expect("service");
        assert_eq!(mode(&group), 0o770);

        let busy = serve(client, server.address(), Access::User, "1").expect_err("busy");
        assert_eq!(mode(&group), 0o770, "the refused start keeps the folder");
        drop(busy);
    }

    #[test]
    fn the_socket_and_its_folder_are_private() {
        let (_dir, _fake, server) = start(Access::User);
        let path = server.address().path();
        assert_eq!(mode(path.parent().expect("folder")), 0o700);
        assert_eq!(mode(path), 0o600);
    }

    #[test]
    fn the_service_shares_with_its_group() {
        let (_dir, _fake, server) = start(Access::Service);
        let path = server.address().path();
        assert_eq!(mode(path.parent().expect("folder")), 0o770);
        assert_eq!(mode(path), 0o660);
    }

    #[test]
    fn a_stale_socket_is_replaced_and_other_files_are_not() {
        let dir = tempfile::tempdir().expect("temp dir");
        let stale = address(&dir);
        private_folder(stale.path().parent().expect("folder"));
        drop(UnixListener::bind(stale.path()).expect("bind"));
        let client: Arc<dyn AutomationClient> = Arc::new(Fake::default());
        let server = serve(Arc::clone(&client), &stale, Access::User, "1").expect("replaced");
        IpcClient::connect(server.address(), "1").expect("connect");

        let other = address(&dir);
        private_folder(other.path().parent().expect("folder"));
        fs::write(other.path(), "data").expect("file");
        let error = serve(client, &other, Access::User, "1").expect_err("a file");
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(other.path()).expect("kept"), "data");
    }

    /// Spec 14 test 16: another account cannot connect. Needs `sudo -n -u nobody` and
    /// `python3`; skipped where they are missing.
    #[cfg(target_os = "linux")]
    #[test]
    fn another_account_is_refused() {
        use std::process::Command;

        let usable = Command::new("sudo")
            .args(["-n", "-u", "nobody", "python3", "-c", "pass"])
            .output()
            .is_ok_and(|o| o.status.success());
        if !usable {
            eprintln!("skipped: `sudo -n -u nobody python3` is not available");
            return;
        }
        let (dir, _fake, server) = start(Access::User);
        // Only the modes of the socket's own folder may keep the other account out.
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).expect("chmod");
        let script = "import socket, sys\n\
                      s = socket.socket(socket.AF_UNIX)\n\
                      try:\n    s.connect(sys.argv[1])\nexcept PermissionError:\n    sys.exit(3)\n";
        let outcome = Command::new("sudo")
            .args(["-n", "-u", "nobody", "python3", "-c", script])
            .arg(server.address().path())
            .output()
            .expect("run");
        assert_eq!(
            outcome.status.code(),
            Some(3),
            "the other account must not connect: {}",
            String::from_utf8_lossy(&outcome.stderr)
        );
    }
}

/// A job summary with its inputs crosses the connection: `mtime_ns` is an `i128` inside the
/// flattened journal line.
#[test]
fn a_job_summary_with_inputs_survives_json() {
    let summary = JobSummary {
        hotfolder: "a".to_owned(),
        entry: serde_json::from_value(json!({
            "seq": 3, "at": "2026-01-01T00:00:00Z", "job": "j", "state": "done",
            "attempt": 0, "now": 0, "template": "t",
            "inputs": [{"name": "a.pdf", "size": 1, "mtime_ns": 1_767_225_600_123_456_789_i64,
                        "sha256": "00"}],
        }))
        .expect("entry"),
    };
    let value = serde_json::to_value(&summary).expect("to json");
    let back: JobSummary = serde_json::from_value(value).expect("from json");
    assert_eq!(back, summary);
    assert_eq!(back.entry.inputs[0].mtime_ns, 1_767_225_600_123_456_789);
}
