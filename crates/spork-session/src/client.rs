// SPDX-License-Identifier: GPL-3.0-or-later

//! The client side of the session (spec `session-rpc` 11): [`SessionHandle`] runs a session on
//! its own thread, [`MockSession`] answers from a [`Recording`], and [`Recorder`] makes one.
//! Both implement [`SessionClient`], so panels and the component gallery work with either.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::rpc::{Event, Request, Response, RpcError};
use crate::session::Session;

/// Number of a request, unique per client.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
pub struct RequestId(pub u64);

/// What a client receives, in the order the session sent it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    /// The answer to a request.
    Response {
        /// The request.
        id: RequestId,
        /// Answer or error.
        result: Result<Response, RpcError>,
    },
    /// An event for all clients.
    Event {
        /// The event.
        event: Event,
    },
}

/// What a panel talks to.
pub trait SessionClient {
    /// Sends a request; the answer arrives as [`Message::Response`].
    fn request(&self, request: Request) -> RequestId;
    /// The next message, without waiting.
    fn try_recv(&self) -> Option<Message>;
}

enum Inbound {
    Request(RequestId, Box<Request>),
    /// A task has news.
    Wake,
    Shutdown,
}

/// A session on its own thread. The user interface never waits on it: [`Self::request`]
/// returns at once, answers and events arrive through [`Self::try_recv`], and the waker runs
/// after each message (egui: `request_repaint`).
pub struct SessionHandle {
    to_session: Sender<Inbound>,
    from_session: Receiver<Message>,
    next: Mutex<u64>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for SessionHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionHandle").finish_non_exhaustive()
    }
}

impl SessionHandle {
    /// Starts the session thread.
    ///
    /// # Panics
    /// If the operating system cannot start a thread.
    pub fn spawn(mut session: Session, waker: impl Fn() + Send + 'static) -> Self {
        let (to_session, inbound) = mpsc::channel::<Inbound>();
        let tasks = Mutex::new(to_session.clone());
        session.set_task_waker(std::sync::Arc::new(move || {
            if let Ok(sender) = tasks.lock() {
                let _ = sender.send(Inbound::Wake);
            }
        }));
        let (outbound, from_session) = mpsc::channel::<Message>();
        let thread = std::thread::Builder::new()
            .name("spork-session".into())
            .spawn(move || run(session, &inbound, &outbound, &waker))
            .expect("start the session thread");
        Self {
            to_session,
            from_session,
            next: Mutex::new(0),
            thread: Some(thread),
        }
    }

    /// The next message, waiting at most `timeout`; for tests and command-line tools.
    #[must_use]
    pub fn recv_timeout(&self, timeout: Duration) -> Option<Message> {
        self.from_session.recv_timeout(timeout).ok()
    }
}

impl SessionClient for SessionHandle {
    fn request(&self, request: Request) -> RequestId {
        let id = {
            let mut next = self
                .next
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *next += 1;
            RequestId(*next)
        };
        // A stopped session thread answers nothing; the client sees no answer, as on a broken
        // connection.
        let _ = self
            .to_session
            .send(Inbound::Request(id, Box::new(request)));
        id
    }

    fn try_recv(&self) -> Option<Message> {
        self.from_session.try_recv().ok()
    }
}

impl Drop for SessionHandle {
    fn drop(&mut self) {
        let _ = self.to_session.send(Inbound::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The session thread: answers every waiting request in order, each followed by its events,
/// then computes what changed (spec 6.1) and sends those events.
fn run(
    mut session: Session,
    inbound: &Receiver<Inbound>,
    outbound: &Sender<Message>,
    waker: &dyn Fn(),
) {
    let send = |message: Message| {
        let _ = outbound.send(message);
        waker();
    };
    session.prune_caches();
    while let Ok(first) = inbound.recv() {
        let mut next = Some(first);
        while let Some(message) = next {
            match message {
                Inbound::Shutdown => return,
                Inbound::Wake => {}
                Inbound::Request(id, request) => {
                    let result = session.handle(*request);
                    send(Message::Response { id, result });
                    for event in session.take_events() {
                        send(Message::Event { event });
                    }
                }
            }
            next = inbound.try_recv().ok();
        }
        session.poll_tasks();
        session.settle();
        for event in session.take_events() {
            send(Message::Event { event });
        }
    }
}

/// One request of a recording with what followed it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Exchange {
    /// The request.
    pub request: Request,
    /// The answer.
    pub result: Result<Response, RpcError>,
    /// Events after the answer, including those of computing the job.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<Event>,
}

/// A recorded session (`fixtures/mock-session/<name>.json`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Recording {
    /// Name of the reference job.
    pub name: String,
    /// What it shows, for the gallery.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Requests in the order they were sent.
    pub exchanges: Vec<Exchange>,
}

/// Records requests to a session, each with its answer and the events up to the computed job.
#[derive(Debug)]
pub struct Recorder {
    session: Session,
    recording: Recording,
}

impl Recorder {
    /// Records `session` under `name`.
    #[must_use]
    pub fn new(session: Session, name: &str, description: &str) -> Self {
        Self {
            session,
            recording: Recording {
                name: name.to_owned(),
                description: description.to_owned(),
                exchanges: Vec::new(),
            },
        }
    }

    /// Sends a request, settles the session and records everything.
    ///
    /// # Errors
    /// The error of the request; it is recorded as well.
    pub fn send(&mut self, request: Request) -> Result<Response, RpcError> {
        // A recording is a file; it never holds a password.
        let recorded = request.without_secrets();
        let result = self.session.handle(request);
        // Tasks run to their end; their progress depends on timing and is not recorded.
        self.session.wait_for_tasks(Duration::from_secs(600));
        self.session.settle();
        let events = self
            .session
            .take_events()
            .into_iter()
            .filter(|e| !matches!(e, Event::TaskProgress { .. }))
            .collect();
        self.recording.exchanges.push(Exchange {
            request: recorded,
            result: result.clone(),
            events,
        });
        result
    }

    /// The session, e.g. to add analyses between requests.
    pub fn session_mut(&mut self) -> &mut Session {
        &mut self.session
    }

    /// The recording.
    #[must_use]
    pub fn finish(self) -> Recording {
        self.recording
    }
}

/// Answers requests from a recording, without engine or workers (spec `session-rpc` 11).
///
/// A request is answered by the first recorded exchange with the same request (same JSON,
/// keys sorted) at or after the last one answered, else by the first such exchange of the
/// whole recording; so a replay in recording order gets the recorded answers, and repeated
/// reads still find one. Other requests fail with `not-recorded`.
#[derive(Debug)]
pub struct MockSession {
    recording: Recording,
    keys: Vec<String>,
    cursor: Mutex<usize>,
    queue: Mutex<std::collections::VecDeque<Message>>,
    next: Mutex<u64>,
}

impl MockSession {
    /// A mock answering from `recording`.
    #[must_use]
    pub fn new(recording: Recording) -> Self {
        let keys = recording
            .exchanges
            .iter()
            .map(|e| canonical(&e.request))
            .collect();
        Self {
            recording,
            keys,
            cursor: Mutex::new(0),
            queue: Mutex::new(std::collections::VecDeque::new()),
            next: Mutex::new(0),
        }
    }

    /// Reads a recording from JSON.
    ///
    /// # Errors
    /// If the text is not a recording.
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        Ok(Self::new(serde_json::from_str(text)?))
    }

    /// The recording.
    #[must_use]
    pub fn recording(&self) -> &Recording {
        &self.recording
    }
}

impl SessionClient for MockSession {
    fn request(&self, request: Request) -> RequestId {
        let id = {
            let mut next = self
                .next
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *next += 1;
            RequestId(*next)
        };
        let key = canonical(&request);
        let mut cursor = self
            .cursor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let found = (*cursor..self.keys.len())
            .find(|i| self.keys[*i] == key)
            .or_else(|| (0..self.keys.len()).find(|i| self.keys[*i] == key));
        let mut queue = self
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match found {
            Some(i) => {
                *cursor = (*cursor).max(i + 1);
                let exchange = &self.recording.exchanges[i];
                queue.push_back(Message::Response {
                    id,
                    result: exchange.result.clone(),
                });
                for event in &exchange.events {
                    queue.push_back(Message::Event {
                        event: event.clone(),
                    });
                }
            }
            None => queue.push_back(Message::Response {
                id,
                result: Err(RpcError {
                    code: "not-recorded".into(),
                    message: format!("not in recording {}: {key}", self.recording.name),
                    holder: None,
                    missing: None,
                }),
            }),
        }
        id
    }

    fn try_recv(&self) -> Option<Message> {
        self.queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pop_front()
    }
}

/// JSON of a request with the keys of every object sorted.
fn canonical(request: &Request) -> String {
    fn sort(value: Value) -> Value {
        match value {
            Value::Object(map) => {
                let sorted: BTreeMap<String, Value> =
                    map.into_iter().map(|(k, v)| (k, sort(v))).collect();
                Value::Object(sorted.into_iter().collect())
            }
            Value::Array(items) => Value::Array(items.into_iter().map(sort).collect()),
            other => other,
        }
    }
    // The recorded requests hold no passwords, so the ones asked for do not count either.
    sort(serde_json::to_value(request.without_secrets()).unwrap_or(Value::Null)).to_string()
}
