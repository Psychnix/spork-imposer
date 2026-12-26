// SPDX-License-Identifier: GPL-3.0-or-later

//! The link between the app and the session: sends requests, sorts answers to their callbacks
//! and applies events to the [`State`].

use std::collections::HashMap;
use std::time::Instant;

use spork_session::{
    DocId, Message, Request, RequestId, Response, RpcError, SessionClient, Slice, SliceData,
    TaskId, TaskSpec,
};

use super::state::{State, Transaction};
use super::store::{Entry, Need};

/// What happens with the answer to a request.
pub type Callback = Box<dyn FnOnce(&mut State, Result<Response, RpcError>) + Send>;

/// The app's side of the session.
pub struct Connection {
    client: Box<dyn SessionClient + Send>,
    pending: HashMap<RequestId, Callback>,
    state: State,
    now: Instant,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection")
            .field("pending", &self.pending.len())
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl Connection {
    /// A connection on `client`, with the clock at `now`.
    #[must_use]
    pub fn new(client: Box<dyn SessionClient + Send>, now: Instant) -> Self {
        Self {
            client,
            pending: HashMap::new(),
            state: State::default(),
            now,
        }
    }

    /// Asks for what the app needs at the start: settings, documents and running tasks.
    pub fn bootstrap(&mut self) {
        self.request(Request::GetSettings, |state, result| {
            if let Ok(Response::Settings { settings }) = result {
                state.settings = *settings;
                state.settings_generation += 1;
            } else if let Err(error) = result {
                state.report(error);
            }
        });
        self.state.documents_stale = true;
        self.state.tasks_stale = true;
    }

    /// What the session said.
    #[must_use]
    pub fn state(&self) -> &State {
        &self.state
    }

    /// The state, for the parts that apply user actions to it (clearing finished tasks,
    /// taking notices).
    pub fn state_mut(&mut self) -> &mut State {
        &mut self.state
    }

    /// Sends a request; `callback` gets the answer, in a later [`Self::pump`].
    pub fn request(
        &mut self,
        request: Request,
        callback: impl FnOnce(&mut State, Result<Response, RpcError>) + Send + 'static,
    ) -> RequestId {
        // Which documents have a gesture under way: from the request that begins a transaction
        // until the session has answered the one that ends it, or refused to begin it.
        let callback: Callback = match request {
            Request::BeginTx { doc, .. } => {
                self.state.open_transactions.insert(doc);
                Box::new(move |state, result| {
                    if result.as_ref().is_err_and(|e| e.code != "tx-open") {
                        state.open_transactions.remove(&doc);
                    }
                    callback(state, result);
                })
            }
            Request::CommitTx { doc } | Request::CancelTx { doc } => {
                Box::new(move |state, result| {
                    state.open_transactions.remove(&doc);
                    callback(state, result);
                })
            }
            _ => Box::new(callback),
        };
        let id = self.client.request(request);
        self.pending.insert(id, callback);
        id
    }

    /// Sends the first of `requests`, a `begin_tx`, and the others once the session has accepted
    /// it. A refusal drops them and is reported like the refusal of any other request.
    pub fn send_chain(&mut self, mut requests: Vec<Request>) {
        if requests.is_empty() {
            return;
        }
        let first = requests.remove(0);
        self.request(first, move |state, result| match result {
            Ok(_) => {
                for request in requests {
                    state.follow_with(request);
                }
            }
            Err(error) => state.report(error),
        });
    }

    /// Sends the next request of `transaction`; the rest wait for its answer.
    fn send_step(&mut self, mut transaction: Transaction) {
        if transaction.requests.is_empty() {
            (transaction.finish)(&mut self.state, Ok(None));
            return;
        }
        let first = transaction.requests.remove(0);
        self.request(first, move |state, result| match result {
            Ok(response) if transaction.requests.is_empty() => {
                let revision = match response {
                    Response::Done { revision } => Some(revision),
                    _ => None,
                };
                (transaction.finish)(state, Ok(revision));
            }
            Ok(_) => {
                transaction.open = true;
                state.transactions.push(transaction);
            }
            Err(error) => {
                if transaction.open {
                    state.follow_with(Request::CancelTx {
                        doc: transaction.doc,
                    });
                }
                (transaction.finish)(state, Err(error));
            }
        });
    }

    /// Sends a request whose only visible result is a failure: that becomes a toast.
    pub fn send(&mut self, request: Request) -> RequestId {
        self.request(request, |state, result| {
            if let Err(error) = result {
                state.report(error);
            }
        })
    }

    /// Starts a background task and records it in the task list when the session accepts it.
    pub fn start_task(&mut self, spec: TaskSpec) -> RequestId {
        self.start_task_then(spec, |_| {})
    }

    /// The same; `then` hears of the answer in a later [`Self::pump`]: the number of the task
    /// once the session has accepted it, `None` when it refused (the refusal is reported as well).
    /// For a caller that follows the task and has to know when there is nothing to follow.
    pub fn start_task_then(
        &mut self,
        spec: TaskSpec,
        then: impl FnOnce(Option<TaskId>) + Send + 'static,
    ) -> RequestId {
        let spec_for_store = spec.clone();
        self.request(
            Request::StartTask {
                task: Box::new(spec),
            },
            move |state, result| match result {
                Ok(Response::TaskStarted { task }) => {
                    state.task_started(task, &spec_for_store);
                    state.tasks.started(task, spec_for_store);
                    then(Some(task));
                }
                Ok(_) => {}
                Err(error) => {
                    state.report(error);
                    then(None);
                }
            },
        )
    }

    /// Starts a task of `doc`; `then` hears of the number of the task and of the newest revision
    /// of `doc` the app had seen when the session accepted it (the revision the task works on,
    /// `session-rpc.md` `start_task`), or `None` when the session refused (reported as well).
    pub fn start_task_seen(
        &mut self,
        doc: DocId,
        spec: TaskSpec,
        then: impl FnOnce(Option<(TaskId, u64)>) + Send + 'static,
    ) -> RequestId {
        let spec_for_store = spec.clone();
        self.request(
            Request::StartTask {
                task: Box::new(spec),
            },
            move |state, result| match result {
                Ok(Response::TaskStarted { task }) => {
                    let seen = state
                        .store_of(doc)
                        .map_or(0, super::SliceStore::highest_revision);
                    state.task_started(task, &spec_for_store);
                    state.tasks.started(task, spec_for_store);
                    then(Some((task, seen)));
                }
                Ok(_) => {}
                Err(error) => {
                    state.report(error);
                    then(None);
                }
            },
        )
    }

    /// A panel shows `slice` of `doc` in this frame. Returns what the store holds; the first
    /// call (and the first one after a change) sends the request, others do not.
    pub fn want(&mut self, doc: DocId, slice: &Slice) -> Option<&Entry> {
        let now = self.now;
        if self.state.store(doc).want(slice, now) == Need::Fetch {
            let wanted = slice.clone();
            self.request(
                Request::GetSlice {
                    doc,
                    slice: slice.clone(),
                },
                move |state, result| {
                    let outcome = match result {
                        Ok(Response::Slice { revision, data }) => Ok((revision, data)),
                        Ok(other) => Err(unexpected(&other)),
                        Err(error) => Err(error),
                    };
                    apply_slice(state, doc, &wanted, outcome);
                },
            );
        }
        self.state.store_of(doc).and_then(|s| s.get(slice))
    }

    /// Takes in everything the session sent, applies it, then sends the follow-up requests the
    /// news call for (documents, views, tasks), each at most once at a time. Returns the number
    /// of messages handled. `now` is the time of this frame.
    pub fn pump(&mut self, now: Instant) -> usize {
        self.now = now;
        let mut handled = 0;
        while let Some(message) = self.client.try_recv() {
            handled += 1;
            match message {
                Message::Response { id, result } => {
                    if let Some(callback) = self.pending.remove(&id) {
                        callback(&mut self.state, result);
                    } else if let Err(error) = result {
                        self.state.report(error);
                    }
                }
                Message::Event { event } => self.state.on_event(event),
            }
        }
        self.follow_up();
        for store in self.state.stores.values_mut() {
            store.evict(now);
        }
        handled
    }

    fn follow_up(&mut self) {
        if self.state.documents_stale && !self.state.documents_in_flight {
            self.state.documents_stale = false;
            self.state.documents_in_flight = true;
            self.request(Request::ListDocuments, |state, result| {
                state.documents_in_flight = false;
                match result {
                    Ok(Response::Documents { documents }) => state.set_documents(documents),
                    Ok(_) => {}
                    Err(error) => state.report(error),
                }
            });
        }
        if self.state.tasks_stale && !self.state.tasks_in_flight {
            self.state.tasks_stale = false;
            self.state.tasks_in_flight = true;
            self.request(Request::ListTasks, |state, result| {
                state.tasks_in_flight = false;
                match result {
                    Ok(Response::Tasks { items }) => state.tasks.listed(&items),
                    Ok(_) => {}
                    Err(error) => state.report(error),
                }
            });
        }
        for request in std::mem::take(&mut self.state.followups) {
            self.send(request);
        }
        for ask in std::mem::take(&mut self.state.asks) {
            self.request(ask.request, ask.then);
        }
        for chain in std::mem::take(&mut self.state.chains) {
            self.send_chain(chain);
        }
        for transaction in std::mem::take(&mut self.state.transactions) {
            self.send_step(transaction);
        }
        for doc in std::mem::take(&mut self.state.views_wanted) {
            self.request(
                Request::GetView { doc },
                move |state, result| match result {
                    Ok(Response::View { view }) => {
                        state.views.entry(doc).or_insert(view);
                    }
                    Ok(_) => {}
                    Err(error) => state.report(error),
                },
            );
        }
    }
}

fn unexpected(response: &Response) -> RpcError {
    RpcError {
        code: "unexpected-response".into(),
        message: format!("{response:?}"),
        holder: None,
        missing: None,
    }
}

fn apply_slice(
    state: &mut State,
    doc: DocId,
    slice: &Slice,
    outcome: Result<(u64, SliceData), RpcError>,
) {
    state.store(doc).apply(slice, outcome);
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use spork_model::job::JobMeta;
    use spork_session::{Changes, DocumentInfo, Event, TaskId};

    use super::super::store::SliceState;
    use super::*;

    /// A client that records what is sent and delivers what a test pushes.
    #[derive(Clone, Default)]
    struct Fake {
        sent: Arc<Mutex<Vec<Request>>>,
        inbox: Arc<Mutex<VecDeque<Message>>>,
    }

    impl Fake {
        fn push(&self, message: Message) {
            self.inbox.lock().unwrap().push_back(message);
        }

        fn event(&self, event: Event) {
            self.push(Message::Event { event });
        }

        /// Answers the request with this id.
        fn answer(&self, id: RequestId, result: Result<Response, RpcError>) {
            self.push(Message::Response { id, result });
        }

        fn sent(&self) -> Vec<Request> {
            self.sent.lock().unwrap().clone()
        }

        fn count(&self, pick: impl Fn(&Request) -> bool) -> usize {
            self.sent.lock().unwrap().iter().filter(|r| pick(r)).count()
        }
    }

    impl SessionClient for Fake {
        fn request(&self, request: Request) -> RequestId {
            let mut sent = self.sent.lock().unwrap();
            sent.push(request);
            RequestId(sent.len() as u64)
        }

        fn try_recv(&self) -> Option<Message> {
            self.inbox.lock().unwrap().pop_front()
        }
    }

    fn connect() -> (Connection, Fake, Instant) {
        let fake = Fake::default();
        let t0 = Instant::now();
        (Connection::new(Box::new(fake.clone()), t0), fake, t0)
    }

    fn info(doc: u64) -> DocumentInfo {
        DocumentInfo {
            doc: DocId(doc),
            job_id: spork_model::JobId(uuid::Uuid::from_u128(u128::from(doc))),
            name: format!("Job {doc}"),
            path: None,
            dirty: false,
            read_only: false,
            revision: 0,
        }
    }

    fn meta_response(revision: u64) -> Result<Response, RpcError> {
        Ok(Response::Slice {
            revision,
            data: SliceData::Meta {
                meta: JobMeta::default(),
            },
        })
    }

    fn changed(doc: u64, revision: u64) -> Event {
        Event::JobChanged {
            doc: DocId(doc),
            job_id: spork_model::JobId(uuid::Uuid::from_u128(u128::from(doc))),
            revision,
            changes: Changes {
                meta: true,
                ..Changes::default()
            },
        }
    }

    #[test]
    fn a_change_of_the_job_settings_reaches_the_store_of_the_document() {
        let (mut conn, fake, t0) = connect();
        let settings = |revision| Event::JobChanged {
            doc: DocId(1),
            job_id: spork_model::JobId(uuid::Uuid::from_u128(1)),
            revision,
            changes: Changes {
                settings: true,
                ..Changes::default()
            },
        };
        fake.event(changed(1, 1));
        fake.event(settings(2));
        fake.event(settings(3));
        conn.pump(t0);
        let store = conn.state().store_of(DocId(1)).expect("the store");
        assert_eq!(store.settings_epoch(), 2);
    }

    #[test]
    fn the_start_asks_for_settings_documents_and_tasks_once_each() {
        let (mut conn, fake, t0) = connect();
        conn.bootstrap();
        conn.pump(t0);
        conn.pump(t0);
        assert_eq!(fake.count(|r| matches!(r, Request::GetSettings)), 1);
        assert_eq!(fake.count(|r| matches!(r, Request::ListDocuments)), 1);
        assert_eq!(fake.count(|r| matches!(r, Request::ListTasks)), 1);
    }

    #[test]
    fn one_list_request_at_a_time_however_many_events_come() {
        let (mut conn, fake, t0) = connect();
        for revision in 1..=3 {
            fake.event(changed(1, revision));
        }
        conn.pump(t0);
        assert_eq!(fake.count(|r| matches!(r, Request::ListDocuments)), 1);
        // More news while the list is under way sends nothing; it is fetched after the answer.
        fake.event(changed(1, 4));
        conn.pump(t0);
        assert_eq!(fake.count(|r| matches!(r, Request::ListDocuments)), 1);
        fake.answer(
            RequestId(1),
            Ok(Response::Documents {
                documents: vec![info(1)],
            }),
        );
        conn.pump(t0);
        assert_eq!(conn.state().documents.len(), 1);
        assert_eq!(fake.count(|r| matches!(r, Request::ListDocuments)), 2);
    }

    #[test]
    fn a_slice_is_requested_once_and_again_after_a_change() {
        let (mut conn, fake, t0) = connect();
        let doc = DocId(1);
        assert!(
            conn.want(doc, &Slice::Meta)
                .is_some_and(|e| e.state == SliceState::Loading)
        );
        conn.want(doc, &Slice::Meta);
        conn.pump(t0);
        conn.want(doc, &Slice::Meta);
        assert_eq!(fake.count(|r| matches!(r, Request::GetSlice { .. })), 1);
        fake.answer(RequestId(1), meta_response(1));
        conn.pump(t0);
        let entry = conn.want(doc, &Slice::Meta).expect("entry");
        assert_eq!(
            (entry.state.clone(), entry.revision),
            (SliceState::Fresh, 1)
        );

        fake.event(changed(1, 2));
        conn.pump(t0);
        assert_eq!(
            conn.want(doc, &Slice::Meta).map(|e| e.state.clone()),
            Some(SliceState::Stale)
        );
        conn.want(doc, &Slice::Meta);
        let fetches = fake.count(|r| matches!(r, Request::GetSlice { .. }));
        assert_eq!(fetches, 2, "one more request, not one per frame");
    }

    #[test]
    fn an_answer_that_arrives_late_does_not_replace_a_newer_state() {
        let (mut conn, fake, t0) = connect();
        let doc = DocId(1);
        conn.want(doc, &Slice::Meta);
        let first = RequestId(fake.sent().len() as u64);
        fake.event(changed(1, 5));
        conn.pump(t0);
        fake.answer(first, meta_response(4));
        conn.pump(t0);
        let entry = conn.want(doc, &Slice::Meta).expect("entry");
        assert!(entry.data.is_none());
        assert_eq!(entry.revision, 0);
    }

    #[test]
    fn a_failed_request_becomes_a_notice() {
        let (mut conn, fake, t0) = connect();
        let id = conn.send(Request::Save {
            doc: DocId(1),
            force: false,
        });
        fake.answer(
            id,
            Err(RpcError {
                code: "locked".into(),
                message: "held".into(),
                holder: None,
                missing: None,
            }),
        );
        conn.pump(t0);
        let notice = conn.state_mut().notices.pop_front().expect("notice");
        assert_eq!(
            notice,
            crate::session::Notice::Error(RpcError {
                code: "locked".into(),
                message: "held".into(),
                holder: None,
                missing: None
            })
        );
    }

    #[test]
    fn opening_a_document_fetches_its_list_entry_tasks_and_view_once() {
        let (mut conn, fake, t0) = connect();
        fake.event(Event::DocumentOpened { doc: DocId(2) });
        conn.pump(t0);
        assert_eq!(conn.state().opened, vec![DocId(2)]);
        assert_eq!(fake.count(|r| matches!(r, Request::GetView { .. })), 1);
        assert_eq!(fake.count(|r| matches!(r, Request::ListTasks)), 1);
        // The list names the document: its view is not asked for a second time.
        let list = RequestId(
            fake.sent()
                .iter()
                .position(|r| matches!(r, Request::ListDocuments))
                .map(|i| i as u64 + 1)
                .expect("list sent"),
        );
        fake.answer(
            list,
            Ok(Response::Documents {
                documents: vec![info(2)],
            }),
        );
        conn.pump(t0);
        assert_eq!(fake.count(|r| matches!(r, Request::GetView { .. })), 1);
    }

    #[test]
    fn closing_a_document_forgets_its_slices_view_and_sheet_count() {
        let (mut conn, fake, t0) = connect();
        let doc = DocId(1);
        conn.want(doc, &Slice::Meta);
        fake.event(Event::ImposedChanged {
            doc,
            revision: 1,
            layouts: Vec::new(),
            sheets: 8,
        });
        fake.event(Event::ViewChanged {
            doc,
            view: spork_session::ViewState::default(),
        });
        conn.pump(t0);
        assert_eq!(conn.state().sheets.get(&doc), Some(&8));
        assert!(conn.state().view(doc).is_some());
        // The sheets of its layout suggestions go too; another document keeps its own.
        let layout = spork_model::LayoutId::from(uuid::Uuid::from_u128(9));
        for d in [doc, DocId(2)] {
            conn.state_mut()
                .suggestion_previews
                .insert((d, layout, 0), crate::session::SuggestionPreview::Failed);
        }
        fake.event(Event::DocumentClosed { doc });
        conn.pump(t0);
        assert!(conn.state().store_of(doc).is_none());
        assert!(conn.state().view(doc).is_none());
        assert!(conn.state().sheets.is_empty());
        assert_eq!(
            conn.state()
                .suggestion_previews
                .keys()
                .map(|(d, _, _)| *d)
                .collect::<Vec<_>>(),
            vec![DocId(2)]
        );
    }

    #[test]
    fn settings_and_library_events_are_counted_for_the_windows() {
        let (mut conn, fake, t0) = connect();
        fake.event(Event::LibraryChanged {
            kinds: Vec::new(),
            templates: true,
        });
        fake.event(Event::SettingsChanged {
            settings: Box::new(spork_session::Settings {
                ui_scale: 1.5,
                ..spork_session::Settings::default()
            }),
        });
        conn.pump(t0);
        assert_eq!(conn.state().library_generation, 1);
        assert_eq!(conn.state().settings_generation, 1);
        assert!((conn.state().settings.ui_scale - 1.5).abs() < f64::EPSILON);
    }

    #[test]
    fn a_change_of_the_team_folders_forgets_the_lists_of_the_library() {
        let (mut conn, fake, t0) = connect();
        let team = |read_only| {
            Box::new(spork_session::Settings {
                team_libraries: vec![spork_session::TeamLibrary {
                    path: "/team".into(),
                    read_only,
                }],
                ..spork_session::Settings::default()
            })
        };
        fake.event(Event::SettingsChanged {
            settings: team(true),
        });
        conn.pump(t0);
        let before = conn.state().library_generation;
        // Write protection alone changes which assets can be edited.
        fake.event(Event::SettingsChanged {
            settings: team(false),
        });
        conn.pump(t0);
        assert_eq!(conn.state().library_generation, before + 1);
        // Other settings leave the lists alone.
        fake.event(Event::SettingsChanged {
            settings: Box::new(spork_session::Settings {
                ui_scale: 1.25,
                ..*team(false)
            }),
        });
        conn.pump(t0);
        assert_eq!(conn.state().library_generation, before + 1);
    }

    #[test]
    fn a_started_task_is_listed_and_follows_the_events() {
        let (mut conn, fake, t0) = connect();
        let id = conn.start_task(TaskSpec::Export {
            doc: DocId(1),
            profile: None,
            dir: None,
            on_conflict: None,
        });
        fake.answer(id, Ok(Response::TaskStarted { task: TaskId(9) }));
        fake.event(Event::TaskProgress {
            task: TaskId(9),
            done: 3,
            total: 6,
            step: "task-step-compose".into(),
        });
        conn.pump(t0);
        let task = conn.state().tasks.get(TaskId(9)).expect("task");
        assert_eq!(task.kind, "export");
        assert_eq!(task.fraction(), Some(0.5));
        assert_eq!(conn.state().tasks.running(), 1);
    }

    #[test]
    fn a_caller_hears_whether_the_session_took_its_task() {
        let (mut conn, fake, t0) = connect();
        let spec = || TaskSpec::Export {
            doc: DocId(1),
            profile: None,
            dir: None,
            on_conflict: None,
        };
        let heard = Arc::new(Mutex::new(Vec::new()));
        let (taken, refused) = (heard.clone(), heard.clone());
        let first = conn.start_task_then(spec(), move |task| {
            taken.lock().unwrap().push(("first", task));
        });
        let second = conn.start_task_then(spec(), move |task| {
            refused.lock().unwrap().push(("second", task));
        });
        fake.answer(first, Ok(Response::TaskStarted { task: TaskId(4) }));
        fake.answer(
            second,
            Err(RpcError {
                code: "no-workers".into(),
                message: String::new(),
                holder: None,
                missing: None,
            }),
        );
        conn.pump(t0);
        // The refusal is told as well, so that the caller does not wait for a task that is not
        // there, and it still becomes a toast.
        assert_eq!(
            *heard.lock().unwrap(),
            [("first", Some(TaskId(4))), ("second", None)]
        );
        assert_eq!(conn.state().notices.len(), 1);
        assert_eq!(conn.state().tasks.running(), 1);
    }

    #[test]
    fn slices_that_no_panel_wants_are_dropped_after_the_keep_time() {
        let (mut conn, fake, t0) = connect();
        let doc = DocId(1);
        conn.want(doc, &Slice::Meta);
        fake.answer(RequestId(1), meta_response(1));
        conn.pump(t0 + Duration::from_secs(1));
        assert!(
            conn.state()
                .store_of(doc)
                .unwrap()
                .get(&Slice::Meta)
                .is_some()
        );
        conn.pump(t0 + Duration::from_secs(12));
        assert!(
            conn.state()
                .store_of(doc)
                .unwrap()
                .get(&Slice::Meta)
                .is_none()
        );
    }
}
