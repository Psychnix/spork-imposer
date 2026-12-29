// SPDX-License-Identifier: GPL-3.0-or-later

//! IPC of the hotfolder service (spec `hotfolder` 10.1): JSON-RPC 2.0 with one message per line,
//! over a Unix socket or a Named Pipe.
//!
//! [`serve`] carries the calls of an [`AutomationClient`] (normally a
//! [`Service`](crate::control::Service)) to whoever connects; [`IpcClient`] is the other end and
//! implements [`AutomationClient`] itself, so the app talks to the service and to a runtime in
//! its own process through the same interface.
//!
//! A connection starts with `hello`. Calls on one connection run one after the other. After
//! `subscribe` the connection only carries notifications: the server no longer reads from it.
//! This keeps every connection to one direction at a time, which a synchronous Named Pipe needs
//! (a blocking read would hold up a write on the same pipe).

#[cfg(unix)]
#[path = "unix.rs"]
mod transport;
#[cfg(windows)]
#[path = "windows.rs"]
mod transport;

#[cfg(windows)]
pub use transport::{OPERATORS_GROUP, account_sid};

use std::fmt;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::control::{
    AutomationClient, ConfigText, ControlError, ErrorCode, FileTest, JobDetail, JobList, JobQuery,
    Notification, PROTOCOL, Saved, Status,
};
use crate::finding::Finding;

/// Longest message the server reads (spec 10.1).
pub const MAX_REQUEST: usize = 1 << 20;
/// Longest answer or notification the server writes and the client reads.
pub const MAX_ANSWER: usize = 16 << 20;

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const METHOD_ERROR: i64 = -32000;

/// How often a subscription looks whether the server stops.
const SUBSCRIPTION_POLL: Duration = Duration::from_millis(500);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where the service listens: the path of a Unix socket or of a Named Pipe
/// (`\\.\pipe\…`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address(PathBuf);

impl Address {
    /// An address given by the caller (`--address`).
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    /// The path of the socket or pipe.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }

    /// The address of the system service (spec 9.2).
    #[must_use]
    pub fn service() -> Self {
        Self::new(if cfg!(windows) {
            r"\\.\pipe\spork-imposer-hotfolder"
        } else if cfg!(target_os = "macos") {
            "/var/run/spork-imposer/hotfolder.sock"
        } else {
            "/run/spork-imposer/hotfolder.sock"
        })
    }

    /// The address of a service of the current user (spec 9.2, 10.1); `None` when neither
    /// the variables of the user's folders nor the user name are known.
    #[must_use]
    pub fn user() -> Option<Self> {
        let var = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        if cfg!(windows) {
            let name = std::env::var("USERNAME").ok().filter(|n| !n.is_empty())?;
            let name: String = name
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            return Some(Self::new(format!(
                r"\\.\pipe\spork-imposer-hotfolder-{name}"
            )));
        }
        let runtime = if cfg!(target_os = "macos") {
            var("TMPDIR")
        } else {
            var("XDG_RUNTIME_DIR")
        };
        if let Some(base) = runtime {
            return Some(Self::new(base.join("spork-imposer").join("hotfolder.sock")));
        }
        let data = if cfg!(target_os = "macos") {
            var("HOME").map(|h| h.join("Library").join("Application Support"))
        } else {
            var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local").join("share")))
        }?;
        Some(Self::new(
            data.join("spork-imposer")
                .join("run")
                .join("hotfolder.sock"),
        ))
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.display().fmt(f)
    }
}

/// Who may connect (spec 10.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Only the account of the process (foreground, "user" addresses).
    User,
    /// The account of the service and its group: on Unix the group of the process, on
    /// Windows the local group [`OPERATORS_GROUP`] (besides system and administrators).
    Service,
}

/// Parameters of `hello`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    /// Version of the client program.
    pub client_version: String,
    /// Protocol of the client ([`PROTOCOL`]).
    pub protocol: u32,
}

/// Answer to `hello`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    /// Version of the service program.
    pub server_version: String,
    /// Protocol of the service.
    pub protocol: u32,
    /// The owner of the configuration (spec 9.1), if known.
    #[serde(default)]
    pub owner: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FolderRef {
    hotfolder: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JobRef {
    hotfolder: String,
    job: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TomlText {
    toml: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveParams {
    toml: String,
    base_hash: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TestParams {
    hotfolder: String,
    path: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoParams {}

/// A JSON-RPC error object.
#[derive(Clone, Debug, PartialEq)]
struct RpcError {
    code: i64,
    message: String,
    data: Option<Value>,
}

impl RpcError {
    fn plain(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    fn invalid_params(message: impl Into<String>) -> Self {
        Self {
            code: INVALID_PARAMS,
            message: message.into(),
            data: Some(json!({ "code": ErrorCode::InvalidParams.as_str() })),
        }
    }

    fn to_value(&self) -> Value {
        let mut error = json!({ "code": self.code, "message": self.message });
        if let Some(data) = &self.data {
            error["data"] = data.clone();
        }
        error
    }
}

impl From<ControlError> for RpcError {
    fn from(error: ControlError) -> Self {
        let mut data = json!({ "code": error.code.as_str() });
        if !error.findings.is_empty() {
            data["findings"] = serde_json::to_value(&error.findings).unwrap_or(Value::Null);
        }
        Self {
            code: if error.code == ErrorCode::InvalidParams {
                INVALID_PARAMS
            } else {
                METHOD_ERROR
            },
            message: error.message,
            data: Some(data),
        }
    }
}

fn params<T: DeserializeOwned>(params: Value) -> Result<T, RpcError> {
    let params = if params.is_null() { json!({}) } else { params };
    serde_json::from_value(params).map_err(|e| RpcError::invalid_params(e.to_string()))
}

fn answer<T: Serialize>(result: Result<T, ControlError>) -> Result<Value, RpcError> {
    let value = result.map_err(RpcError::from)?;
    serde_json::to_value(value).map_err(|e| RpcError::plain(METHOD_ERROR, e.to_string()))
}

/// Runs one call of spec 10.1 other than `hello` and `subscribe`.
fn dispatch(client: &dyn AutomationClient, method: &str, raw: Value) -> Result<Value, RpcError> {
    match method {
        "status" => {
            params::<NoParams>(raw)?;
            answer(client.status())
        }
        "list_jobs" => {
            let query: JobQuery = params(raw)?;
            answer(client.list_jobs(&query))
        }
        "get_job" => {
            let p: JobRef = params(raw)?;
            answer(client.get_job(&p.hotfolder, &p.job))
        }
        "pause" => {
            let p: FolderRef = params(raw)?;
            answer(client.pause(&p.hotfolder).map(|()| json!({})))
        }
        "resume" => {
            let p: FolderRef = params(raw)?;
            answer(client.resume(&p.hotfolder).map(|()| json!({})))
        }
        "cancel" => {
            let p: JobRef = params(raw)?;
            answer(client.cancel(&p.hotfolder, &p.job).map(|()| json!({})))
        }
        "retry" => {
            let p: JobRef = params(raw)?;
            answer(
                client
                    .retry(&p.hotfolder, &p.job)
                    .map(|job| json!({ "job": job })),
            )
        }
        "retry_actions" => {
            let p: JobRef = params(raw)?;
            answer(
                client
                    .retry_actions(&p.hotfolder, &p.job)
                    .map(|()| json!({})),
            )
        }
        "get_config" => {
            params::<NoParams>(raw)?;
            answer(client.get_config())
        }
        "validate_config" => {
            let p: TomlText = params(raw)?;
            answer(
                client
                    .validate_config(&p.toml)
                    .map(|findings| json!({ "findings": findings })),
            )
        }
        "save_config" => {
            let p: SaveParams = params(raw)?;
            answer(client.save_config(&p.toml, &p.base_hash))
        }
        "test_file" => {
            let p: TestParams = params(raw)?;
            answer(client.test_file(&p.hotfolder, &p.path))
        }
        _ => Err(RpcError::plain(
            METHOD_NOT_FOUND,
            format!("unknown method `{method}`"),
        )),
    }
}

/// Why a message could not be read.
#[derive(Debug)]
enum ReadError {
    /// Longer than allowed or not UTF-8: answered with `-32700`.
    Unreadable(String),
    /// The connection failed.
    Io(io::Error),
}

/// Reads one message; `None` at the end of the connection.
fn read_message(reader: &mut impl BufRead, max: usize) -> Result<Option<String>, ReadError> {
    let mut buffer = Vec::new();
    let limit = u64::try_from(max).unwrap_or(u64::MAX).saturating_add(1);
    let read = reader
        .by_ref()
        .take(limit)
        .read_until(b'\n', &mut buffer)
        .map_err(ReadError::Io)?;
    if read == 0 {
        return Ok(None);
    }
    if buffer.last() == Some(&b'\n') {
        buffer.pop();
        if buffer.last() == Some(&b'\r') {
            buffer.pop();
        }
    } else if buffer.len() > max {
        return Err(ReadError::Unreadable(format!(
            "message longer than {max} bytes"
        )));
    }
    String::from_utf8(buffer)
        .map(Some)
        .map_err(|_| ReadError::Unreadable("message is not UTF-8".to_owned()))
}

fn write_message(writer: &mut dyn Write, message: &Value) -> io::Result<()> {
    let mut text = message.to_string();
    if text.len() > MAX_ANSWER {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        let error = RpcError::from(ControlError::new(
            ErrorCode::Io,
            format!("the answer is longer than {MAX_ANSWER} bytes"),
        ));
        text = json!({ "jsonrpc": "2.0", "id": id, "error": error.to_value() }).to_string();
    }
    text.push('\n');
    writer.write_all(text.as_bytes())?;
    writer.flush()
}

fn reply(id: &Value, result: Result<Value, RpcError>) -> Value {
    match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error.to_value() }),
    }
}

fn notification_message(notification: &Notification) -> Value {
    let mut value = serde_json::to_value(notification).unwrap_or(Value::Null);
    if let Value::Object(map) = &mut value {
        map.insert("jsonrpc".to_owned(), json!("2.0"));
    }
    value
}

/// What one connection shares with the server.
struct Context {
    client: Arc<dyn AutomationClient>,
    version: String,
    stop: Arc<AtomicBool>,
}

/// Serves one connection until it ends.
fn connection(stream: transport::Stream, context: &Context) {
    let (read, mut write) = match stream.split() {
        Ok(halves) => halves,
        Err(e) => {
            tracing::warn!("ipc: connection: {e}");
            return;
        }
    };
    let mut reader = BufReader::new(read);
    let mut greeted = false;
    loop {
        let line = match read_message(&mut reader, MAX_REQUEST) {
            Ok(Some(line)) => line,
            Ok(None) | Err(ReadError::Io(_)) => return,
            Err(ReadError::Unreadable(why)) => {
                let error = RpcError::plain(PARSE_ERROR, why);
                let _ = write_message(&mut write, &reply(&Value::Null, Err(error)));
                return;
            }
        };
        let request: Value = match serde_json::from_str(&line) {
            Ok(request) => request,
            Err(e) => {
                let error = RpcError::plain(PARSE_ERROR, e.to_string());
                let _ = write_message(&mut write, &reply(&Value::Null, Err(error)));
                return;
            }
        };
        let id = request.get("id").cloned();
        let method = request
            .get("method")
            .and_then(Value::as_str)
            .filter(|_| request.get("jsonrpc").and_then(Value::as_str) == Some("2.0"));
        let Some(method) = method else {
            let error = RpcError::plain(INVALID_REQUEST, "not a JSON-RPC 2.0 request");
            let id = id.unwrap_or(Value::Null);
            if write_message(&mut write, &reply(&id, Err(error))).is_err() || !greeted {
                return;
            }
            continue;
        };
        let raw = request.get("params").cloned().unwrap_or(Value::Null);
        // A request without id is a notification: JSON-RPC answers none.
        let respond = |write: &mut dyn Write, result| match &id {
            Some(id) => write_message(write, &reply(id, result)),
            None => Ok(()),
        };
        if method == "hello" {
            let hello: Hello = match params(raw) {
                Ok(hello) => hello,
                Err(error) => {
                    let _ = respond(&mut write, Err(error));
                    return;
                }
            };
            let welcome = Welcome {
                server_version: context.version.clone(),
                protocol: PROTOCOL,
                owner: context.client.status().ok().and_then(|s| s.owner),
            };
            let value = serde_json::to_value(&welcome).unwrap_or(Value::Null);
            if respond(&mut write, Ok(value)).is_err() || hello.protocol != PROTOCOL {
                return;
            }
            greeted = true;
            continue;
        }
        if !greeted {
            let error = RpcError::invalid_params("the first call must be `hello`");
            let _ = respond(&mut write, Err(error));
            return;
        }
        if method == "subscribe" {
            if let Err(error) = params::<NoParams>(raw) {
                let _ = respond(&mut write, Err(error));
                continue;
            }
            let receiver = context.client.subscribe();
            if respond(&mut write, Ok(json!({}))).is_ok() {
                forward(&receiver, &mut write, &context.stop);
            }
            return;
        }
        if context.stop.load(Ordering::SeqCst) {
            let error = ControlError::new(ErrorCode::Unavailable, "the service stops");
            let _ = respond(&mut write, Err(error.into()));
            return;
        }
        let result = dispatch(context.client.as_ref(), method, raw);
        if respond(&mut write, result).is_err() {
            return;
        }
    }
}

/// Writes notifications until the connection fails or the server stops.
fn forward(receiver: &Receiver<Notification>, write: &mut dyn Write, stop: &AtomicBool) {
    while !stop.load(Ordering::SeqCst) {
        match receiver.recv_timeout(SUBSCRIPTION_POLL) {
            Ok(notification) => {
                if write_message(write, &notification_message(&notification)).is_err() {
                    return;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// A running IPC server; [`Server::stop`] or dropping it ends it.
pub struct Server {
    address: Address,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl fmt::Debug for Server {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Server")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

/// An address taken before the service starts: nobody else can listen there, and calls wait
/// until [`Reserved::serve`]. Dropping it gives the address back.
pub struct Reserved {
    address: Address,
    listener: Option<transport::Listener>,
}

impl fmt::Debug for Reserved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reserved")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

/// Takes `address` with the access of `access`, before anything else of the service starts.
///
/// # Errors
/// The address is taken by a service that answers there (`AddrInUse`), something other than
/// a socket lies at its place, its folder is shared or belongs to another account, or the
/// system refuses.
pub fn reserve(address: &Address, access: Access) -> io::Result<Reserved> {
    Ok(Reserved {
        address: address.clone(),
        listener: Some(transport::bind(address, access)?),
    })
}

impl Reserved {
    /// Where the address is.
    #[must_use]
    pub fn address(&self) -> &Address {
        &self.address
    }

    /// Answers the calls of spec 10.1 with `client` from now on.
    ///
    /// # Errors
    /// The system has no thread for the server.
    pub fn serve(
        mut self,
        client: Arc<dyn AutomationClient>,
        server_version: &str,
    ) -> io::Result<Server> {
        let mut listener = self
            .listener
            .take()
            .ok_or_else(|| io::Error::other("the address is no longer reserved"))?;
        let stop = Arc::new(AtomicBool::new(false));
        let context = Arc::new(Context {
            client,
            version: server_version.to_owned(),
            stop: Arc::clone(&stop),
        });
        let spawned = thread::Builder::new()
            .name("spork-ipc".to_owned())
            .spawn(move || {
                loop {
                    let accepted = listener.accept();
                    if context.stop.load(Ordering::SeqCst) {
                        break;
                    }
                    match accepted {
                        Ok(stream) => {
                            tracing::info!("ipc: connection opened");
                            let context = Arc::clone(&context);
                            let spawned = thread::Builder::new()
                                .name("spork-ipc-connection".to_owned())
                                .spawn(move || {
                                    connection(stream, &context);
                                    tracing::info!("ipc: connection closed");
                                });
                            if let Err(e) = spawned {
                                tracing::warn!("ipc: no thread for a connection: {e}");
                            }
                        }
                        Err(e) => {
                            tracing::warn!("ipc: accept: {e}");
                            thread::sleep(Duration::from_millis(50));
                        }
                    }
                }
            });
        let thread = match spawned {
            Ok(thread) => thread,
            Err(e) => {
                transport::remove(&self.address);
                return Err(e);
            }
        };
        Ok(Server {
            address: self.address.clone(),
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Reserved {
    fn drop(&mut self) {
        if self.listener.take().is_some() {
            transport::remove(&self.address);
        }
    }
}

/// Listens at `address` and answers the calls of spec 10.1 with `client`: [`reserve`] and
/// [`Reserved::serve`] in one step.
///
/// # Errors
/// As [`reserve`] and [`Reserved::serve`].
pub fn serve(
    client: Arc<dyn AutomationClient>,
    address: &Address,
    access: Access,
    server_version: &str,
) -> io::Result<Server> {
    reserve(address, access)?.serve(client, server_version)
}

impl Server {
    /// Where the server listens.
    #[must_use]
    pub fn address(&self) -> &Address {
        &self.address
    }

    /// Stops accepting connections and removes the socket file. Open connections end with
    /// their next call (`unavailable`) or with the process.
    pub fn stop(mut self) {
        self.halt();
    }

    fn halt(&mut self) {
        let Some(thread) = self.thread.take() else {
            return;
        };
        self.stop.store(true, Ordering::SeqCst);
        // Wakes the accepting thread.
        let _ = transport::connect(&self.address);
        let _ = thread.join();
        transport::remove(&self.address);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.halt();
    }
}

/// Why [`IpcClient::connect`] failed.
#[derive(Debug)]
pub enum ConnectError {
    /// Nothing answers at the address, or the connection broke.
    Io(io::Error),
    /// The service speaks another protocol ("the service has another version").
    Protocol(Welcome),
    /// The service refused `hello`.
    Refused(ControlError),
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "the service does not answer: {e}"),
            Self::Protocol(welcome) => write!(
                f,
                "the service has another version ({}, protocol {}; this program speaks {PROTOCOL})",
                welcome.server_version, welcome.protocol
            ),
            Self::Refused(e) => write!(f, "the service refused the connection: {e}"),
        }
    }
}

impl std::error::Error for ConnectError {}

struct Connection {
    reader: BufReader<Box<dyn Read + Send>>,
    writer: Box<dyn Write + Send>,
    next_id: u64,
}

impl Connection {
    fn open(address: &Address) -> io::Result<Self> {
        let (read, write) = transport::connect(address)?.split()?;
        Ok(Self {
            reader: BufReader::new(read),
            writer: write,
            next_id: 1,
        })
    }

    /// Sends a request and reads its answer: the `result` or the `error` object.
    fn call(&mut self, method: &str, params: &Value) -> io::Result<Result<Value, Value>> {
        let id = self.next_id;
        self.next_id += 1;
        let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        write_message(&mut self.writer, &request)?;
        loop {
            let line = match read_message(&mut self.reader, MAX_ANSWER) {
                Ok(Some(line)) => line,
                Ok(None) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "the service closed the connection",
                    ));
                }
                Err(ReadError::Io(e)) => return Err(e),
                Err(ReadError::Unreadable(why)) => {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, why));
                }
            };
            let mut message: Value = serde_json::from_str(&line)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            if message.get("id").and_then(Value::as_u64) != Some(id) {
                // A notification or a stray answer: not ours.
                continue;
            }
            if let Some(error) = message.get_mut("error") {
                return Ok(Err(error.take()));
            }
            return Ok(Ok(message
                .get_mut("result")
                .map(Value::take)
                .unwrap_or(Value::Null)));
        }
    }

    fn hello(&mut self, client_version: &str) -> Result<Welcome, ConnectError> {
        let hello = Hello {
            client_version: client_version.to_owned(),
            protocol: PROTOCOL,
        };
        let params = serde_json::to_value(&hello).unwrap_or(Value::Null);
        match self.call("hello", &params).map_err(ConnectError::Io)? {
            Ok(value) => {
                let welcome: Welcome = serde_json::from_value(value)
                    .map_err(|e| ConnectError::Io(io::Error::new(io::ErrorKind::InvalidData, e)))?;
                if welcome.protocol == PROTOCOL {
                    Ok(welcome)
                } else {
                    Err(ConnectError::Protocol(welcome))
                }
            }
            Err(error) => Err(ConnectError::Refused(control_error(&error))),
        }
    }
}

/// The [`ControlError`] of a JSON-RPC error object.
fn control_error(error: &Value) -> ControlError {
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let data = error.get("data");
    let code = data
        .and_then(|d| d.get("code"))
        .and_then(|c| serde_json::from_value::<ErrorCode>(c.clone()).ok())
        .unwrap_or_else(|| match error.get("code").and_then(Value::as_i64) {
            Some(INVALID_PARAMS | METHOD_NOT_FOUND | INVALID_REQUEST) => ErrorCode::InvalidParams,
            _ => ErrorCode::Io,
        });
    let findings = data
        .and_then(|d| d.get("findings"))
        .and_then(|f| serde_json::from_value::<Vec<Finding>>(f.clone()).ok())
        .unwrap_or_default();
    ControlError {
        code,
        message,
        findings,
    }
}

fn unavailable(error: &io::Error) -> ControlError {
    ControlError::new(
        ErrorCode::Unavailable,
        format!("the service does not answer: {error}"),
    )
}

/// The client end of the IPC: the calls of spec 10.1 through the socket or pipe.
///
/// Calls share one connection, one after the other. A broken connection fails its call with
/// `unavailable`; the next call connects again. [`AutomationClient::subscribe`] opens a
/// connection of its own.
pub struct IpcClient {
    address: Address,
    client_version: String,
    welcome: Welcome,
    connection: Mutex<Option<Connection>>,
    subscriptions: AtomicU64,
}

impl fmt::Debug for IpcClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IpcClient")
            .field("address", &self.address)
            .field("welcome", &self.welcome)
            .finish_non_exhaustive()
    }
}

impl IpcClient {
    /// Connects to the service at `address` and checks its protocol with `hello`.
    ///
    /// # Errors
    /// Nothing answers, the service speaks another protocol, or it refuses.
    pub fn connect(address: &Address, client_version: &str) -> Result<Self, ConnectError> {
        let mut connection = Connection::open(address).map_err(ConnectError::Io)?;
        let welcome = connection.hello(client_version)?;
        Ok(Self {
            address: address.clone(),
            client_version: client_version.to_owned(),
            welcome,
            connection: Mutex::new(Some(connection)),
            subscriptions: AtomicU64::new(0),
        })
    }

    /// The answer to `hello` of the first connection.
    #[must_use]
    pub fn welcome(&self) -> &Welcome {
        &self.welcome
    }

    /// Where the service listens.
    #[must_use]
    pub fn address(&self) -> &Address {
        &self.address
    }

    fn call<T: DeserializeOwned>(&self, method: &str, params: &Value) -> Result<T, ControlError> {
        let mut slot = lock(&self.connection);
        if slot.is_none() {
            let mut connection = Connection::open(&self.address).map_err(|e| unavailable(&e))?;
            connection
                .hello(&self.client_version)
                .map_err(|e| ControlError::new(ErrorCode::Unavailable, e.to_string()))?;
            *slot = Some(connection);
        }
        let Some(connection) = slot.as_mut() else {
            return Err(ControlError::new(ErrorCode::Unavailable, "no connection"));
        };
        match connection.call(method, params) {
            Ok(Ok(value)) => serde_json::from_value(value)
                .map_err(|e| ControlError::new(ErrorCode::Io, format!("{method}: {e}"))),
            Ok(Err(error)) => Err(control_error(&error)),
            Err(e) => {
                *slot = None;
                Err(unavailable(&e))
            }
        }
    }
}

#[derive(Deserialize)]
struct Empty {}

#[derive(Deserialize)]
struct NewJob {
    job: String,
}

#[derive(Deserialize)]
struct Findings {
    findings: Vec<Finding>,
}

impl AutomationClient for IpcClient {
    fn status(&self) -> Result<Status, ControlError> {
        self.call("status", &json!({}))
    }

    fn list_jobs(&self, query: &JobQuery) -> Result<JobList, ControlError> {
        let params = serde_json::to_value(query)
            .map_err(|e| ControlError::new(ErrorCode::InvalidParams, e.to_string()))?;
        self.call("list_jobs", &params)
    }

    fn get_job(&self, hotfolder: &str, job: &str) -> Result<JobDetail, ControlError> {
        self.call("get_job", &json!({ "hotfolder": hotfolder, "job": job }))
    }

    fn pause(&self, hotfolder: &str) -> Result<(), ControlError> {
        self.call::<Empty>("pause", &json!({ "hotfolder": hotfolder }))
            .map(|_| ())
    }

    fn resume(&self, hotfolder: &str) -> Result<(), ControlError> {
        self.call::<Empty>("resume", &json!({ "hotfolder": hotfolder }))
            .map(|_| ())
    }

    fn cancel(&self, hotfolder: &str, job: &str) -> Result<(), ControlError> {
        self.call::<Empty>("cancel", &json!({ "hotfolder": hotfolder, "job": job }))
            .map(|_| ())
    }

    fn retry(&self, hotfolder: &str, job: &str) -> Result<String, ControlError> {
        self.call::<NewJob>("retry", &json!({ "hotfolder": hotfolder, "job": job }))
            .map(|new| new.job)
    }

    fn retry_actions(&self, hotfolder: &str, job: &str) -> Result<(), ControlError> {
        self.call::<Empty>(
            "retry_actions",
            &json!({ "hotfolder": hotfolder, "job": job }),
        )
        .map(|_| ())
    }

    fn get_config(&self) -> Result<ConfigText, ControlError> {
        self.call("get_config", &json!({}))
    }

    fn validate_config(&self, toml: &str) -> Result<Vec<Finding>, ControlError> {
        self.call::<Findings>("validate_config", &json!({ "toml": toml }))
            .map(|f| f.findings)
    }

    fn save_config(&self, toml: &str, base_hash: &str) -> Result<Saved, ControlError> {
        self.call(
            "save_config",
            &json!({ "toml": toml, "base_hash": base_hash }),
        )
    }

    fn test_file(&self, hotfolder: &str, path: &Path) -> Result<FileTest, ControlError> {
        self.call(
            "test_file",
            &json!({ "hotfolder": hotfolder, "path": path }),
        )
    }

    /// Opens a connection for notifications. When it cannot be opened or breaks, the
    /// receiver ends (its sender is dropped).
    fn subscribe(&self) -> Receiver<Notification> {
        let (sender, receiver) = channel();
        let subscribed = Connection::open(&self.address)
            .map_err(ConnectError::Io)
            .and_then(|mut connection| {
                connection.hello(&self.client_version)?;
                match connection.call("subscribe", &json!({})) {
                    Ok(Ok(_)) => Ok(connection),
                    Ok(Err(error)) => Err(ConnectError::Refused(control_error(&error))),
                    Err(e) => Err(ConnectError::Io(e)),
                }
            });
        let mut connection = match subscribed {
            Ok(connection) => connection,
            Err(e) => {
                tracing::warn!("ipc: subscribe: {e}");
                return receiver;
            }
        };
        let n = self.subscriptions.fetch_add(1, Ordering::Relaxed);
        let spawned = thread::Builder::new()
            .name(format!("spork-ipc-subscription-{n}"))
            .spawn(move || {
                while let Ok(Some(line)) = read_message(&mut connection.reader, MAX_ANSWER) {
                    let Ok(Value::Object(mut map)) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    map.remove("jsonrpc");
                    let Ok(notification) = serde_json::from_value(Value::Object(map)) else {
                        continue;
                    };
                    if sender.send(notification).is_err() {
                        return;
                    }
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("ipc: subscribe: {e}");
        }
        receiver
    }
}

#[cfg(test)]
mod tests;
