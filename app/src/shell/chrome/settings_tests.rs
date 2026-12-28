// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the settings page in the shell (`shell.md` 11, acceptance tests 9 and 10): every
//! change is sent with `set_settings` at once, and nothing else is sent for it.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use egui::{Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spork_geom::{Length, Size};
use spork_i18n::Lang;
use spork_model::common::Grid;
use spork_model::library::SheetFormat;
use spork_model::marks::FoldScheme;
use spork_model::{Asset, AssetId, AssetKind, AssetRef};
use spork_session::{
    AssetInfo, Event, LibraryLayer, Message, MockSession, Recording, Request, RequestId, Response,
    SessionClient, Settings, TaskId, Theme, Units, ViewChange,
};

use crate::commands::keymap::{Chord, Keymap, Os, Preset};

use super::tests::{booklet_recording, doc, harness, shell_on, wide, with_lists};
use super::*;

/// The revision the test session commits a step at: newer than any revision a recording names.
pub(super) const COMMITTED_AT: u64 = 1_000_000;

/// A session that notes what it was asked, keeps the settings and answers the requests for
/// them (as the real one does: the answer and `settings_changed`), a list of assets for
/// `list_assets`, and leaves the rest to a recording.
struct Tap {
    inner: MockSession,
    log: Arc<Mutex<Vec<Request>>>,
    settings: Arc<Mutex<Settings>>,
    queue: Arc<Mutex<VecDeque<Message>>>,
    next: Mutex<u64>,
    /// While set, `set_settings` is noted but not answered.
    hold: Arc<AtomicBool>,
    held: Arc<Mutex<VecDeque<(RequestId, Settings)>>>,
    presses: Vec<AssetInfo>,
    /// While set, `begin_tx` is refused with `stale`.
    stale: Arc<AtomicBool>,
    /// While set, a `dispatch` is refused with `stale`.
    stale_dispatch: Arc<AtomicBool>,
    /// While set, `get_asset` is noted but not answered, and `save_asset` is not answered at all.
    hold_assets: Arc<AtomicBool>,
    held_assets: Arc<Mutex<Vec<(RequestId, AssetRef)>>>,
    /// While set, the slice of the job is not answered.
    hold_job: Arc<AtomicBool>,
    /// When set, the slice of the job is answered with this revision and job.
    job: Arc<Mutex<Option<(u64, spork_model::Job)>>>,
    /// When set, `calibrate_registration` is answered with this correction and residual.
    calibration: Arc<Mutex<Option<(spork_model::layout::DuplexOffset, f64)>>>,
    /// When set, a task `suggest` is started and finishes at once with this result.
    suggest: Arc<Mutex<Option<serde_json::Value>>>,
    /// The document the session lists once `new` was asked for.
    fresh: Arc<Mutex<Option<spork_session::DocumentInfo>>>,
    made: Arc<AtomicBool>,
    /// What the next `open`, `save`, `save_as` and `close` are answered with, in order; a
    /// request that finds nothing here succeeds.
    files: Arc<Mutex<VecDeque<Result<Response, spork_session::RpcError>>>>,
}

/// What a test keeps of the session after the shell took it.
pub(super) struct Probe {
    log: Arc<Mutex<Vec<Request>>>,
    settings: Arc<Mutex<Settings>>,
    hold: Arc<AtomicBool>,
    held: Arc<Mutex<VecDeque<(RequestId, Settings)>>>,
    queue: Arc<Mutex<VecDeque<Message>>>,
    stale: Arc<AtomicBool>,
    stale_dispatch: Arc<AtomicBool>,
    hold_assets: Arc<AtomicBool>,
    held_assets: Arc<Mutex<Vec<(RequestId, AssetRef)>>>,
    hold_job: Arc<AtomicBool>,
    job: Arc<Mutex<Option<(u64, spork_model::Job)>>>,
    calibration: Arc<Mutex<Option<(spork_model::layout::DuplexOffset, f64)>>>,
    suggest: Arc<Mutex<Option<serde_json::Value>>>,
    fresh: Arc<Mutex<Option<spork_session::DocumentInfo>>>,
    files: Arc<Mutex<VecDeque<Result<Response, spork_session::RpcError>>>>,
    made: Arc<AtomicBool>,
}

impl Probe {
    /// The session says `document` was saved; the list of documents has it as it is now.
    pub(super) fn document_saved(&self, document: &serde_json::Value) {
        self.list_after_new(document);
        self.made.store(true, Ordering::SeqCst);
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(Message::Event {
                event: Event::DocumentSaved {
                    doc: DocId(1),
                    path: "/jobs/booklet.spork".into(),
                },
            });
    }

    /// The next request to open, save or close a job is answered with `result`.
    pub(super) fn answer_file(&self, result: Result<Response, spork_session::RpcError>) {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(result);
    }

    /// From now on the list of documents has `document` once a new one was asked for.
    pub(super) fn list_after_new(&self, document: &serde_json::Value) {
        *self.fresh.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(serde_json::from_value(document.clone()).expect("a document"));
    }

    /// From now on `calibrate_registration` is answered with this correction and residual.
    pub(super) fn answer_calibration_with(
        &self,
        offset: spork_model::layout::DuplexOffset,
        residual: f64,
    ) {
        *self
            .calibration
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some((offset, residual));
    }

    /// From now on every task `suggest` is started and finishes at once with this result.
    pub(super) fn answer_suggest_with(&self, result: serde_json::Value) {
        *self.suggest.lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
    }

    /// The session says the settings changed.
    pub(super) fn settings_changed(&self, settings: Settings) {
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(Message::Event {
                event: Event::SettingsChanged {
                    settings: Box::new(settings),
                },
            });
    }

    /// From now on `begin_tx` is refused with `stale`, as when the job changed under a gesture.
    pub(super) fn refuse_begin_tx(&self) {
        self.stale.store(true, Ordering::SeqCst);
    }

    /// From now on a `dispatch` is refused with `stale`, as when the job changed under an input.
    pub(super) fn refuse_dispatch(&self) {
        self.stale_dispatch.store(true, Ordering::SeqCst);
    }

    /// The session says assets of the library changed.
    pub(super) fn library_changed(&self) {
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(Message::Event {
                event: Event::LibraryChanged {
                    kinds: vec![spork_model::AssetKind::Press],
                    templates: false,
                },
            });
    }

    /// The session says the view changed.
    pub(super) fn view_changed(&self, doc: DocId, view: spork_session::ViewState) {
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(Message::Event {
                event: Event::ViewChanged { doc, view },
            });
    }

    /// The session says the job changed at `revision`.
    pub(super) fn job_changed(&self, doc: DocId, revision: u64, changes: spork_session::Changes) {
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(Message::Event {
                event: Event::JobChanged {
                    doc,
                    job_id: spork_model::JobId(uuid::Uuid::from_u128(1)),
                    revision,
                    changes,
                },
            });
    }

    /// The session says the engine is done with `revision`; `layouts` came out differently.
    pub(super) fn imposed_changed(
        &self,
        doc: DocId,
        revision: u64,
        layouts: Vec<spork_model::LayoutId>,
    ) {
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(Message::Event {
                event: Event::ImposedChanged {
                    doc,
                    revision,
                    layouts,
                    sheets: 1,
                },
            });
    }

    pub(super) fn requests(&self) -> Vec<Request> {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// What was sent with `set_settings`, in order.
    fn sent(&self) -> Vec<Settings> {
        self.requests()
            .into_iter()
            .filter_map(|r| match r {
                Request::SetSettings { settings } => Some(*settings),
                _ => None,
            })
            .collect()
    }

    pub(super) fn clear(&self) {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    fn last(&self) -> Settings {
        self.sent().pop().expect("a set_settings request")
    }

    fn stored(&self) -> Settings {
        self.settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn hold(&self, on: bool) {
        self.hold.store(on, Ordering::SeqCst);
    }

    /// While `on`, the session keeps the assets it is asked for (`get_asset`) to itself and leaves
    /// the saves of assets (`save_asset`) without an answer.
    pub(super) fn hold_assets(&self, on: bool) {
        self.hold_assets.store(on, Ordering::SeqCst);
    }

    /// While `on`, the session leaves the requests for the slice of the job without an answer.
    pub(super) fn hold_job(&self, on: bool) {
        self.hold_job.store(on, Ordering::SeqCst);
    }

    /// From now on the slice of the job is answered with `job` at `revision`, as after a change
    /// the recording does not hold.
    pub(super) fn answer_job_with(&self, revision: u64, job: spork_model::Job) {
        *self.job.lock().unwrap_or_else(PoisonError::into_inner) = Some((revision, job));
    }

    /// The session answers the `get_asset` requests it held back, from the built-in library.
    pub(super) fn answer_assets(&self) {
        let held = std::mem::take(
            &mut *self
                .held_assets
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        let library = spork_library::Library::builtin();
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        for (id, reference) in held {
            let result = library
                .get(&reference)
                .cloned()
                .map(|asset| Response::Asset {
                    asset: Box::new(asset),
                    layer: LibraryLayer::Builtin,
                })
                .ok_or_else(|| spork_session::RpcError {
                    code: "no-such-asset".into(),
                    message: reference.id.to_string(),
                    holder: None,
                    missing: None,
                });
            queue.push_back(Message::Response { id, result });
        }
    }

    /// The session answers the oldest request it was holding back: the response and the event.
    fn answer_next(&self) {
        let held = self
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front();
        let Some((id, settings)) = held else {
            return;
        };
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        queue.push_back(Message::Response {
            id,
            result: Ok(Response::Settings {
                settings: Box::new(settings.clone()),
            }),
        });
        queue.push_back(Message::Event {
            event: Event::SettingsChanged {
                settings: Box::new(settings),
            },
        });
    }
}

impl Tap {
    fn new(inner: MockSession, settings: Settings) -> (Self, Probe) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let settings = Arc::new(Mutex::new(settings));
        let hold = Arc::new(AtomicBool::new(false));
        let held = Arc::new(Mutex::new(VecDeque::new()));
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let stale = Arc::new(AtomicBool::new(false));
        let stale_dispatch = Arc::new(AtomicBool::new(false));
        let hold_assets = Arc::new(AtomicBool::new(false));
        let held_assets = Arc::new(Mutex::new(Vec::new()));
        let hold_job = Arc::new(AtomicBool::new(false));
        let job = Arc::new(Mutex::new(None));
        let calibration = Arc::new(Mutex::new(None));
        let suggest = Arc::new(Mutex::new(None));
        let fresh = Arc::new(Mutex::new(None));
        let made = Arc::new(AtomicBool::new(false));
        let files = Arc::new(Mutex::new(VecDeque::new()));
        let probe = Probe {
            files: Arc::clone(&files),
            made: Arc::clone(&made),
            calibration: Arc::clone(&calibration),
            suggest: Arc::clone(&suggest),
            fresh: Arc::clone(&fresh),
            stale: Arc::clone(&stale),
            stale_dispatch: Arc::clone(&stale_dispatch),
            hold_assets: Arc::clone(&hold_assets),
            held_assets: Arc::clone(&held_assets),
            hold_job: Arc::clone(&hold_job),
            job: Arc::clone(&job),
            log: Arc::clone(&log),
            settings: Arc::clone(&settings),
            hold: Arc::clone(&hold),
            held: Arc::clone(&held),
            queue: Arc::clone(&queue),
        };
        let presses = ["offset-a", "digital-b"]
            .into_iter()
            .map(|id| AssetInfo {
                reference: AssetRef::new(AssetKind::Press, AssetId::new(id).expect("id")),
                layer: LibraryLayer::Builtin,
                name: format!("Press {id}"),
                hidden: false,
                writable: false,
            })
            .collect();
        let tap = Self {
            inner,
            log,
            settings,
            queue,
            next: Mutex::new(1_000_000),
            hold,
            held,
            presses,
            stale,
            stale_dispatch,
            hold_assets,
            held_assets,
            hold_job,
            job,
            calibration,
            suggest,
            fresh,
            made,
            files,
        };
        (tap, probe)
    }

    /// The answer of a session whose job changed in the meantime.
    fn refuse_stale(&self) -> RequestId {
        let id = self.id();
        self.push(Message::Response {
            id,
            result: Err(spork_session::RpcError {
                code: "stale".into(),
                message: "the job changed".into(),
                holder: None,
                missing: None,
            }),
        });
        id
    }

    fn id(&self) -> RequestId {
        let mut next = self.next.lock().unwrap_or_else(PoisonError::into_inner);
        *next += 1;
        RequestId(*next)
    }

    fn push(&self, message: Message) {
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(message);
    }
}

impl SessionClient for Tap {
    fn request(&self, request: Request) -> RequestId {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request.clone());
        // A recording that holds a list or an asset of its own answers it (the library panel
        // tests); else the presses and papers below stand in for the library.
        if let Request::GetAsset { reference } = &request
            && self.hold_assets.load(Ordering::SeqCst)
        {
            let id = self.id();
            self.held_assets
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((id, reference.clone()));
            return id;
        }
        if let Request::CalibrateRegistration { .. } = &request
            && let Some((offset, residual)) = *self
                .calibration
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
        {
            let id = self.id();
            self.push(Message::Response {
                id,
                result: Ok(Response::Registration { offset, residual }),
            });
            return id;
        }
        if matches!(
            request,
            Request::GetSlice {
                slice: Slice::Job,
                ..
            }
        ) && self.hold_job.load(Ordering::SeqCst)
        {
            return self.id();
        }
        if matches!(
            request,
            Request::GetSlice {
                slice: Slice::Job,
                ..
            }
        ) && let Some((revision, job)) = self
            .job
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        {
            let id = self.id();
            self.push(Message::Response {
                id,
                result: Ok(Response::Slice {
                    revision,
                    data: SliceData::Job { job: Box::new(job) },
                }),
            });
            return id;
        }
        if matches!(request, Request::SaveAsset { .. }) && self.hold_assets.load(Ordering::SeqCst) {
            return self.id();
        }
        let recorded = self.inner.recording().exchanges.iter().any(|e| {
            e.request == request
                && !matches!(&e.result, Ok(Response::Assets { items }) if items.is_empty())
        });
        match request {
            Request::GetSettings => {
                let id = self.id();
                let settings = Box::new(self.settings.lock().unwrap().clone());
                self.push(Message::Response {
                    id,
                    result: Ok(Response::Settings { settings }),
                });
                id
            }
            Request::SetSettings { settings } => {
                let id = self.id();
                *self.settings.lock().unwrap_or_else(PoisonError::into_inner) = (*settings).clone();
                if self.hold.load(Ordering::SeqCst) {
                    self.held
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push_back((id, (*settings).clone()));
                } else {
                    self.push(Message::Response {
                        id,
                        result: Ok(Response::Settings {
                            settings: settings.clone(),
                        }),
                    });
                    self.push(Message::Event {
                        event: Event::SettingsChanged { settings },
                    });
                }
                id
            }
            // The template gallery of the start workspace (`panels-core.md` 12.1).
            Request::ListTemplates if !recorded => {
                let id = self.id();
                self.push(Message::Response {
                    id,
                    result: Ok(Response::Templates { items: Vec::new() }),
                });
                id
            }
            Request::ListAssets {
                kind: AssetKind::Press,
                ..
            } if !recorded => {
                let id = self.id();
                self.push(Message::Response {
                    id,
                    result: Ok(Response::Assets {
                        items: self.presses.clone(),
                    }),
                });
                id
            }
            // A press, a paper or an output profile of the built-in library, whole.
            Request::GetAsset { reference }
                if !recorded
                    && matches!(
                        reference.kind,
                        AssetKind::Press
                            | AssetKind::Paper
                            | AssetKind::OutputProfile
                            | AssetKind::MarkDef
                            | AssetKind::MarkSet
                    ) =>
            {
                let id = self.id();
                let result = spork_library::Library::builtin()
                    .get(&reference)
                    .cloned()
                    .map(|asset| Response::Asset {
                        asset: Box::new(asset),
                        layer: LibraryLayer::Builtin,
                    })
                    .ok_or_else(|| spork_session::RpcError {
                        code: "no-such-asset".into(),
                        message: "not in the library".into(),
                        holder: None,
                        missing: None,
                    });
                self.push(Message::Response { id, result });
                id
            }
            // A sheet format of the library: the library of the recordings has none.
            Request::GetAsset { reference } if reference.kind == AssetKind::SheetFormat => {
                let id = self.id();
                let size = Size::new(Length::mm(520.0), Length::mm(720.0));
                self.push(Message::Response {
                    id,
                    result: Ok(Response::Asset {
                        asset: Box::new(Asset::SheetFormat(SheetFormat {
                            id: reference.id,
                            name: "B2".to_owned(),
                            size,
                        })),
                        layer: LibraryLayer::Builtin,
                    }),
                });
                id
            }
            // A fold scheme of the library with three equal panels in a row, unless the
            // recording has the scheme.
            Request::GetAsset { reference }
                if reference.kind == AssetKind::FoldScheme && !recorded =>
            {
                let id = self.id();
                self.push(Message::Response {
                    id,
                    result: Ok(Response::Asset {
                        asset: Box::new(Asset::FoldScheme(FoldScheme {
                            id: reference.id,
                            name: "Three panels".to_owned(),
                            pages: 6,
                            grid: Grid { cols: 3, rows: 1 },
                            folds: Vec::new(),
                            panels: Vec::new(),
                            spine_fold_index: None,
                            jdf_name: None,
                        })),
                        layer: LibraryLayer::Builtin,
                    }),
                });
                id
            }
            Request::BeginTx { .. } if self.stale.load(Ordering::SeqCst) => self.refuse_stale(),
            Request::Dispatch { .. } if self.stale_dispatch.load(Ordering::SeqCst) => {
                self.refuse_stale()
            }
            // A task `suggest`: the planning answers at once with what the test set.
            Request::StartTask { task }
                if matches!(*task, TaskSpec::Suggest { .. })
                    && self
                        .suggest
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .is_some() =>
            {
                let result = self
                    .suggest
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                let id = self.id();
                let task_id = TaskId(id.0);
                self.push(Message::Response {
                    id,
                    result: Ok(Response::TaskStarted { task: task_id }),
                });
                self.push(Message::Event {
                    event: Event::TaskFinished {
                        task: task_id,
                        outcome: spork_session::TaskOutcome::Done {
                            files: Vec::new(),
                            issues: Vec::new(),
                            result,
                        },
                    },
                });
                id
            }
            // A new document: the list of documents has the one the test set up from then on.
            Request::New { .. } => {
                self.made.store(true, Ordering::SeqCst);
                self.inner.request(request)
            }
            Request::ListDocuments
                if self.made.load(Ordering::SeqCst)
                    && self
                        .fresh
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .is_some() =>
            {
                let id = self.id();
                let documents = self
                    .fresh
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .iter()
                    .cloned()
                    .collect();
                self.push(Message::Response {
                    id,
                    result: Ok(Response::Documents { documents }),
                });
                id
            }
            // What the file commands send: the answer a test queued, else success.
            file @ (Request::Open { .. }
            | Request::Save { .. }
            | Request::SaveAs { .. }
            | Request::Close { .. }) => {
                let id = self.id();
                let queued = self
                    .files
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .pop_front();
                let result = queued.unwrap_or_else(|| {
                    Ok(match &file {
                        Request::Open { read_only, .. } => Response::Opened {
                            doc: DocId(2),
                            revision: 1,
                            migrated_from: None,
                            read_only: *read_only,
                            issues: Vec::new(),
                            lock_holder: None,
                            pack: None,
                        },
                        Request::Save { .. } => Response::Saved {
                            path: "/jobs/booklet.spork".into(),
                            issues: Vec::new(),
                        },
                        Request::SaveAs { path, .. } => Response::Saved {
                            path: path.clone(),
                            issues: Vec::new(),
                        },
                        _ => Response::Closed,
                    })
                });
                self.push(Message::Response { id, result });
                id
            }
            // A committed or replaced step makes a revision newer than any the recordings
            // name; the products of the recording do not change, so the tests read the log.
            Request::CommitTx { .. } | Request::ReplaceLast { .. } => {
                let id = self.id();
                self.push(Message::Response {
                    id,
                    result: Ok(Response::Done {
                        revision: COMMITTED_AT,
                    }),
                });
                id
            }
            // What a gesture sends: the session would do it; the tests read the log.
            Request::BeginTx { .. }
            | Request::Dispatch { .. }
            | Request::CancelTx { .. }
            | Request::AssignPages { .. }
            | Request::SwapSlots { .. }
            | Request::UpdateView {
                change: ViewChange::Select { .. },
                ..
            } => {
                let id = self.id();
                self.push(Message::Response {
                    id,
                    result: Ok(Response::Done { revision: 1 }),
                });
                id
            }
            other => self.inner.request(other),
        }
    }

    fn try_recv(&self) -> Option<Message> {
        let own = self
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front();
        own.or_else(|| self.inner.try_recv())
    }
}

/// The shell of the booklet on a [`Tap`] with these settings, the window at the usual size.
pub(super) fn rig(lang: Lang, settings: Settings, docs: bool) -> (Harness<'static, Shell>, Probe) {
    rig_in(lang, settings, docs, None)
}

/// The same with a configuration folder, where `keymap.json` is kept.
fn rig_in(
    lang: Lang,
    settings: Settings,
    docs: bool,
    config: Option<&Path>,
) -> (Harness<'static, Shell>, Probe) {
    on(booklet_recording(), lang, settings, docs, config)
}

/// The shell of a recording, with the booklet open or not.
pub(super) fn rig_on(
    rec: Recording,
    lang: Lang,
    settings: Settings,
) -> (Harness<'static, Shell>, Probe) {
    on(rec, lang, settings, true, None)
}

/// The same as [`rig_on`] with the job opening in the workspace `id` (the one it opens in
/// otherwise has panels of its own that ask for slices).
pub(super) fn rig_in_workspace(rec: Recording, id: &str) -> (Harness<'static, Shell>, Probe) {
    rig_in_workspace_without(rec, id, &[])
}

/// The same as [`rig_in_workspace`] with the workspace stripped of `panels` before the first
/// frame, for a test that must see what a panel does without another one asking for the same.
pub(super) fn rig_in_workspace_without(
    rec: Recording,
    id: &str,
    panels: &[PanelId],
) -> (Harness<'static, Shell>, Probe) {
    let docs = [doc(1, Some("/jobs/booklet.spork"), false, false)];
    rig_in_workspace_on_docs(rec, id, panels, &docs)
}

/// The same as [`rig_in_workspace_without`] with these documents open, each in the workspace
/// `id`; the first is active (the recording has its data).
pub(super) fn rig_in_workspace_on_docs(
    rec: Recording,
    id: &str,
    panels: &[PanelId],
    docs: &[serde_json::Value],
) -> (Harness<'static, Shell>, Probe) {
    let rec = with_lists(rec, docs);
    let (tap, probe) = Tap::new(MockSession::new(rec), Settings::default());
    // The list of documents is known before the first frame, so that the shell keeps the
    // workspace it is given.
    let mut connection = Connection::new(Box::new(tap), Instant::now());
    connection.bootstrap();
    connection.pump(Instant::now());
    let mut shell = Shell::new(connection, Texts::new(Lang::En), None, Os::Linux);
    for n in 1..=docs.len() as u64 {
        shell.workspace_of.insert(DocId(n), id.to_owned());
    }
    shell.active = Some(DocId(1));
    if let Some(workspace) = shell.workspaces_mut().get_mut(id) {
        workspace.dock.retain_tabs(|panel| !panels.contains(panel));
    }
    (harness(shell, wide()), probe)
}

/// The same as [`rig_on`] with these documents open (the recording has the data of the first).
pub(super) fn rig_on_docs(
    rec: Recording,
    lang: Lang,
    settings: Settings,
    docs: &[serde_json::Value],
) -> (Harness<'static, Shell>, Probe) {
    on_docs(rec, lang, settings, docs, None)
}

pub(super) fn on(
    rec: Recording,
    lang: Lang,
    settings: Settings,
    docs: bool,
    config: Option<&Path>,
) -> (Harness<'static, Shell>, Probe) {
    let docs: Vec<_> = if docs {
        vec![doc(1, Some("/jobs/booklet.spork"), false, false)]
    } else {
        Vec::new()
    };
    on_docs(rec, lang, settings, &docs, config)
}

fn on_docs(
    rec: Recording,
    lang: Lang,
    settings: Settings,
    docs: &[serde_json::Value],
    config: Option<&Path>,
) -> (Harness<'static, Shell>, Probe) {
    on_docs_set(rec, lang, settings, docs, config, |_| {})
}

/// The same as [`rig_on`] with the session set up by `setup` before the first frame.
pub(super) fn rig_on_set(
    rec: Recording,
    lang: Lang,
    setup: impl FnOnce(&Probe),
) -> (Harness<'static, Shell>, Probe) {
    let docs = [doc(1, Some("/jobs/booklet.spork"), false, false)];
    on_docs_set(rec, lang, Settings::default(), &docs, None, setup)
}

fn on_docs_set(
    rec: Recording,
    lang: Lang,
    settings: Settings,
    docs: &[serde_json::Value],
    config: Option<&Path>,
    setup: impl FnOnce(&Probe),
) -> (Harness<'static, Shell>, Probe) {
    let rec = with_lists(rec, docs);
    let (tap, probe) = Tap::new(MockSession::new(rec), settings);
    setup(&probe);
    let shell = shell_on(Box::new(tap), lang, config);
    (harness(shell, wide()), probe)
}

/// The shell of a recording with the booklet open and a data folder, where `workspace-state` is
/// kept.
pub(super) fn rig_with_data(rec: Recording, data: &Path) -> (Harness<'static, Shell>, Probe) {
    let docs = vec![doc(1, Some("/jobs/booklet.spork"), false, false)];
    let rec = with_lists(rec, &docs);
    let (tap, probe) = Tap::new(MockSession::new(rec), Settings::default());
    let shell = shell_on(Box::new(tap), Lang::En, None).with_data_dir(Some(data.to_path_buf()));
    (harness(shell, wide()), probe)
}

/// The shell of a recording whose job was opened read-only.
pub(super) fn rig_read_only(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    let docs = vec![doc(1, Some("/jobs/booklet.spork"), false, true)];
    let rec = with_lists(rec, &docs);
    let (tap, probe) = Tap::new(MockSession::new(rec), Settings::default());
    let shell = shell_on(Box::new(tap), Lang::En, None);
    (harness(shell, wide()), probe)
}

/// Opens the page, as the menu "File > Settings" does.
fn open(h: &mut Harness<'static, Shell>) {
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::new("file.settings"));
    h.run_steps(6);
}

pub(super) fn click(h: &mut Harness<'static, Shell>, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).click();
    h.run_steps(4);
}

/// Chooses a group: in the list beside the fields, or, when the page is too narrow for that, in
/// the list that opens (`menu` is its label).
fn group(h: &mut Harness<'static, Shell>, menu: &str, name: &str) {
    if h.query_by_role_and_label(Role::ComboBox, menu).is_some() {
        click(h, Role::ComboBox, menu);
    }
    click(h, Role::Button, name);
}

#[test]
fn the_command_opens_the_page_with_all_groups() {
    let (mut h, _) = rig(Lang::En, Settings::default(), false);
    open(&mut h);
    assert!(h.state().open_panels().contains(&PanelId::Settings));
    for key in [
        "General",
        "Appearance",
        "Keyboard shortcuts",
        "Checks",
        "History and memory",
        "Workspaces",
        "Updates",
        "Backup",
    ] {
        h.get_by_role_and_label(Role::Button, key);
    }
}

#[test]
fn a_change_is_sent_at_once_with_all_settings() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    open(&mut h);
    assert!(probe.sent().is_empty(), "opening the page sends nothing");
    click(&mut h, Role::RadioButton, "pt");
    let sent = probe.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].units, Units::Pt);
    // Nothing else of the settings changed.
    assert_eq!(
        Settings {
            units: Units::Mm,
            ..sent[0].clone()
        },
        Settings::default()
    );
    // The answer came back: the state has the settings, and the page shows them.
    assert_eq!(h.state().connection.state().settings.units, Units::Pt);
    assert!(h.state().connection.state().settings_generation >= 2);
    let selected = h
        .get_by_role_and_label(Role::RadioButton, "pt")
        .accesskit_node()
        .toggled();
    assert_eq!(selected, Some(egui::accesskit::Toggled::True));
}

#[test]
fn two_changes_before_the_answer_both_arrive() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    open(&mut h);
    probe.hold(true);
    click(&mut h, Role::RadioButton, "pt");
    click(&mut h, Role::Switch, "Check before export");
    let last = probe.last();
    assert_eq!(probe.sent().len(), 2);
    assert_eq!(last.units, Units::Pt, "the first change is still in it");
    assert_ne!(
        last.check_before_export,
        Settings::default().check_before_export
    );
    // The page shows what it sent although the session did not answer.
    let selected = h
        .get_by_role_and_label(Role::RadioButton, "pt")
        .accesskit_node()
        .toggled();
    assert_eq!(selected, Some(egui::accesskit::Toggled::True));
    probe.hold(false);
}

#[test]
fn the_answer_to_an_earlier_change_does_not_hide_a_later_one() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    open(&mut h);
    probe.hold(true);
    click(&mut h, Role::RadioButton, "pt");
    click(&mut h, Role::Switch, "Check before export");
    // The answer to the first change arrives; the second one is still on its way.
    probe.answer_next();
    h.run_steps(1);
    click(&mut h, Role::RadioButton, "cm");
    let last = probe.last();
    assert_eq!(probe.sent().len(), 3);
    assert_eq!(last.units, Units::Cm);
    assert_ne!(
        last.check_before_export,
        Settings::default().check_before_export,
        "the second change is still in it"
    );
    probe.hold(false);
}

#[test]
fn the_group_button_puts_the_group_back_to_its_defaults() {
    let own = Settings {
        units: Units::In,
        check_before_export: !Settings::default().check_before_export,
        ui_scale: 1.5,
        ..Settings::default()
    };
    let (mut h, probe) = rig(Lang::En, own, false);
    open(&mut h);
    click(&mut h, Role::Button, "Reset to default");
    let sent = probe.last();
    assert_eq!(sent.units, Units::Mm);
    assert_eq!(
        sent.check_before_export,
        Settings::default().check_before_export
    );
    // Another group is left alone.
    assert!((sent.ui_scale - 1.5).abs() < f64::EPSILON);
    assert_eq!(probe.sent().len(), 1);
}

#[test]
fn a_search_shows_the_fields_of_all_groups_that_fit() {
    let (mut h, _) = rig(Lang::En, Settings::default(), false);
    open(&mut h);
    h.get_by_role_and_label(Role::TextInput, "Search settings")
        .focus();
    h.get_by_role_and_label(Role::TextInput, "Search settings")
        .type_text("cache");
    h.run_steps(4);
    // The tile caches are in "History and memory"; the units are not found.
    h.get_by_label("Tile cache in memory");
    h.get_by_label("Tile cache on disk");
    assert!(h.query_by_label("Unit").is_none());
    assert!(h.query_by_label("Reset to default").is_none());
}

#[test]
fn a_search_without_a_hit_says_so() {
    let (mut h, _) = rig(Lang::En, Settings::default(), false);
    open(&mut h);
    h.get_by_role_and_label(Role::TextInput, "Search settings")
        .focus();
    h.get_by_role_and_label(Role::TextInput, "Search settings")
        .type_text("zzzz");
    h.run_steps(4);
    h.get_by_label("No setting found.");
}

#[test]
fn language_theme_scale_and_unit_take_effect_with_nothing_but_set_settings() {
    // Acceptance test 9: a job is open; the changes only send `set_settings`.
    let (mut h, probe) = rig(Lang::De, Settings::default(), true);
    open(&mut h);
    h.run_steps(12);
    let view_before = h.state().connection.state().views.clone();
    assert!(!view_before.is_empty(), "the view of the job is known");
    probe.clear();

    // The unit.
    click(&mut h, Role::RadioButton, "pt");
    // The theme and the scale are in another group (the page is German, so are the labels).
    group(&mut h, "Gruppen", "Darstellung");
    click(&mut h, Role::RadioButton, "Hell");
    click(&mut h, Role::ComboBox, "Skalierung");
    click(&mut h, Role::Button, "150 %");
    // The language: German texts go on until the setting is there.
    assert_eq!(h.state().texts().lang(), Lang::De);
    group(&mut h, "Gruppen", "Allgemein");
    click(&mut h, Role::ComboBox, "Sprache");
    click(&mut h, Role::Button, "English");
    h.run_steps(6);

    let requests = probe.requests();
    assert!(!requests.is_empty());
    assert!(
        requests
            .iter()
            .all(|r| matches!(r, Request::SetSettings { .. })),
        "only set_settings was sent: {requests:?}"
    );
    let end = probe.stored();
    assert_eq!(end.units, Units::Pt);
    assert_eq!(end.theme, Theme::Light);
    assert!((end.ui_scale - 1.5).abs() < 1e-9);
    assert_eq!(end.language, Some(spork_session::Language::En));
    // The texts of the shell follow in the next frame.
    assert_eq!(h.state().texts().lang(), Lang::En);
    assert!(h.query_all_by_label("Settings").next().is_some());
    // The job stays as it was: still open, the same view (selection, sheet, tool).
    assert_eq!(h.state().connection.state().documents.len(), 1);
    assert_eq!(h.state().connection.state().views, view_before);
}

#[test]
fn a_language_on_the_command_line_stays_whatever_the_settings_say() {
    let (tap, probe) = Tap::new(
        MockSession::new(with_lists(booklet_recording(), &[])),
        Settings::default(),
    );
    let shell = shell_on(Box::new(tap), Lang::De, None).with_forced_language(true);
    let mut h = harness(shell, wide());
    open(&mut h);
    click(&mut h, Role::ComboBox, "Sprache");
    click(&mut h, Role::Button, "English");
    assert_eq!(probe.stored().language, Some(spork_session::Language::En));
    assert_eq!(h.state().texts().lang(), Lang::De);
}

#[test]
fn the_default_press_is_asked_for_once_and_picked_from_the_list() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    open(&mut h);
    let asked = |p: &Probe| {
        p.requests()
            .iter()
            .filter(|r| {
                matches!(
                    r,
                    Request::ListAssets {
                        kind: AssetKind::Press,
                        ..
                    }
                )
            })
            .count()
    };
    assert_eq!(asked(&probe), 1);
    h.run_steps(6);
    assert_eq!(asked(&probe), 1, "once, not every frame");
    click(&mut h, Role::ComboBox, "Default press");
    click(&mut h, Role::Button, "Press digital-b");
    let sent = probe.last();
    assert_eq!(
        sent.default_press.as_ref().map(AssetId::as_str),
        Some("digital-b")
    );
}

// The section "Keyboard shortcuts" (`shell.md` 8.4; acceptance test 8).

fn chord(text: &str) -> Chord {
    Chord::parse(text).expect("a chord")
}

fn ctrl_shift() -> Modifiers {
    Modifiers {
        ctrl: true,
        command: true,
        shift: true,
        ..Modifiers::NONE
    }
}

fn ctrl() -> Modifiers {
    Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    }
}

/// The page on the group of the shortcuts, narrowed to the commands that fit `search`.
fn shortcuts(h: &mut Harness<'static, Shell>, search: &str) {
    open(h);
    group(h, "Groups", "Keyboard shortcuts");
    h.get_by_role_and_label(Role::TextInput, "Search commands")
        .focus();
    h.get_by_role_and_label(Role::TextInput, "Search commands")
        .type_text(search);
    h.run_steps(4);
}

#[test]
fn a_recorded_shortcut_is_written_to_keymap_json_and_named_in_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, probe) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    probe.clear();
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    // The cell asks for the key combination.
    h.get_by_role_and_label(Role::Button, "Focus mode: Press a key combination …");
    h.key_press_modifiers(ctrl_shift(), egui::Key::J);
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Focus mode: Ctrl+Shift+J");

    let want = chord("Mod+Shift+J");
    assert_eq!(h.state().keymap().chords("view.focus_mode"), [want]);
    // The file is in the folder, in the format of the spec, and has what differs from the preset.
    let text = std::fs::read_to_string(dir.path().join("keymap.json")).expect("the file");
    let (from_file, _) = Keymap::from_file(&text, Os::Linux).expect("a keymap file");
    assert_eq!(&from_file, h.state().keymap());
    assert!(text.contains("\"view.focus_mode\""));
    // The settings name the file; nothing else was sent for it.
    assert_eq!(
        probe.last().keymap,
        spork_session::Keymap::File("keymap.json".into())
    );
    assert!(
        probe
            .requests()
            .iter()
            .all(|r| matches!(r, Request::SetSettings { .. }))
    );
    // And the new shortcut works: it turns the focus mode on.
    assert!(!h.state().focus_mode());
    h.key_press_modifiers(ctrl_shift(), egui::Key::J);
    h.run_steps(4);
    assert!(h.state().focus_mode());
}

#[test]
fn enter_and_space_can_be_recorded_as_a_shortcut() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _probe) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    let mut cell = "Focus mode: Shift+Space".to_owned();
    for (key, text) in [
        (egui::Key::Space, "Ctrl+Space"),
        (egui::Key::Enter, "Ctrl+Enter"),
    ] {
        // The keyboard starts the recording: the focused cell takes Enter as a click.
        h.get_by_role_and_label(Role::Button, &cell).focus();
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        h.get_by_role_and_label(Role::Button, "Focus mode: Press a key combination …");
        // Both keys also activate the focused cell; while recording they are the shortcut.
        h.key_press_modifiers(ctrl(), key);
        h.run_steps(4);
        cell = format!("Focus mode: {text}");
        h.get_by_role_and_label(Role::Button, &cell);
        assert_eq!(
            h.state().keymap().chords("view.focus_mode"),
            [chord(&text.replace("Ctrl", "Mod"))]
        );
    }
}

#[test]
fn a_recording_ends_when_another_group_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _probe) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    let before = h.state().keymap().chords("view.focus_mode").to_vec();
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    h.get_by_role_and_label(Role::Button, "Focus mode: Press a key combination …");
    group(&mut h, "Groups", "General");
    group(&mut h, "Groups", "Keyboard shortcuts");
    // The cell is not recording any more: the keys that follow are not its shortcut.
    h.get_by_role_and_label(Role::Button, "Focus mode: Shift+Space");
    h.key_press_modifiers(ctrl(), egui::Key::K);
    h.run_steps(4);
    assert_eq!(
        h.state().keymap().chords("view.focus_mode"),
        before.as_slice()
    );
}

#[test]
fn clicking_another_field_ends_the_recording() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _probe) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    let before = h.state().keymap().chords("view.focus_mode").to_vec();
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    h.get_by_role_and_label(Role::Button, "Focus mode: Press a key combination …");
    h.get_by_role_and_label(Role::TextInput, "Search commands")
        .focus();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Focus mode: Shift+Space");
    h.key_press(egui::Key::X);
    h.run_steps(4);
    assert_eq!(
        h.state().keymap().chords("view.focus_mode"),
        before.as_slice()
    );
}

#[test]
fn while_a_shortcut_is_recorded_no_command_runs() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, probe) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    probe.clear();
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    let toasts = h.state().toasts().items().len();
    // `Ctrl+S` is the shortcut of "Save"; recording it must not save.
    h.key_press_modifiers(ctrl(), egui::Key::S);
    h.run_steps(4);
    assert!(
        probe.requests().is_empty(),
        "nothing was sent: {:?}",
        probe.requests()
    );
    assert_eq!(
        h.state().toasts().items().len(),
        toasts,
        "and nothing was said"
    );
    // It is taken by "Save": the row says so, with the two buttons.
    h.get_by_label("Already used by “Save”.");
    h.get_by_role_and_label(Role::Button, "Replace");
    h.get_by_role_and_label(Role::Button, "Cancel");
    // Nothing changed yet.
    assert_eq!(
        h.state().keymap().chords("view.focus_mode"),
        [chord("Shift+Space")]
    );
}

#[test]
fn a_conflict_is_replaced_or_cancelled_in_the_row() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, probe) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    h.key_press_modifiers(ctrl(), egui::Key::S);
    h.run_steps(4);
    click(&mut h, Role::Button, "Cancel");
    assert!(h.query_by_label("Already used by “Save”.").is_none());
    assert!(probe.sent().is_empty());
    assert_eq!(
        h.state().keymap().chords("file.save"),
        [chord("Mod+S")],
        "cancelled: nothing changed"
    );

    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    h.key_press_modifiers(ctrl(), egui::Key::S);
    h.run_steps(4);
    click(&mut h, Role::Button, "Replace");
    assert_eq!(
        h.state().keymap().chords("view.focus_mode"),
        [chord("Mod+S")]
    );
    assert!(h.state().keymap().chords("file.save").is_empty());
    assert_eq!(probe.sent().len(), 1);
    // No chord is left on two commands.
    assert!(h.state().keymap().conflicts().is_empty());
}

#[test]
fn escape_stops_recording_and_backspace_removes_the_shortcut() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, probe) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Focus mode: Shift+Space");
    assert!(probe.sent().is_empty());

    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    h.key_press(egui::Key::Backspace);
    h.run_steps(4);
    assert!(h.state().keymap().chords("view.focus_mode").is_empty());
    h.get_by_role_and_label(Role::Button, "Focus mode: –");
    assert_eq!(probe.sent().len(), 1);
}

#[test]
fn a_shortcut_the_system_keeps_cannot_be_assigned() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, probe) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    let alt = Modifiers {
        alt: true,
        ..Modifiers::NONE
    };
    h.key_press_modifiers(alt, egui::Key::Tab);
    h.run_steps(4);
    h.get_by_label("Alt+Tab belongs to the operating system and cannot be assigned.");
    assert!(probe.sent().is_empty());
    assert_eq!(
        h.state().keymap().chords("view.focus_mode"),
        [chord("Shift+Space")]
    );
}

#[test]
fn resetting_one_command_and_all_goes_back_to_the_preset() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, probe) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    h.key_press_modifiers(ctrl_shift(), egui::Key::J);
    h.run_steps(4);
    assert_eq!(
        probe.last().keymap,
        spork_session::Keymap::File("keymap.json".into())
    );
    // "Reset" of the command: the keymap is the preset again, so the settings name the preset.
    click(&mut h, Role::Button, "Reset shortcut: Focus mode");
    assert_eq!(
        h.state().keymap().chords("view.focus_mode"),
        [chord("Shift+Space")]
    );
    assert_eq!(probe.last().keymap, spork_session::Keymap::Standard);
    // Another change, then "Reset all".
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    h.key_press_modifiers(ctrl_shift(), egui::Key::J);
    h.run_steps(4);
    click(&mut h, Role::Button, "Reset all");
    assert_eq!(
        h.state().keymap(),
        &Keymap::preset(Preset::Standard, Os::Linux)
    );
    assert_eq!(probe.last().keymap, spork_session::Keymap::Standard);
}

#[test]
fn the_preset_without_single_keys_replaces_the_keymap() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    shortcuts(&mut h, "focus mode");
    click(&mut h, Role::RadioButton, "No single keys");
    assert_eq!(probe.last().keymap, spork_session::Keymap::NoSingleKeys);
    assert_eq!(h.state().keymap().base(), Preset::NoSingleKeys);
    // "Shift+Space" has become "Mod+Shift+Space"; no character key is alone.
    assert_eq!(
        h.state().keymap().chords("view.focus_mode"),
        [chord("Mod+Shift+Space")]
    );
}

#[test]
fn a_keymap_exported_is_the_same_after_the_import_into_a_fresh_configuration() {
    let source = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    let place = tempfile::tempdir().unwrap();
    let file = place.path().join("mine.json");
    let (mut h, _) = rig_in(Lang::En, Settings::default(), true, Some(source.path()));
    shortcuts(&mut h, "focus mode");
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    h.key_press_modifiers(ctrl_shift(), egui::Key::J);
    h.run_steps(4);
    let own = h.state().keymap().clone();
    h.get_by_role_and_label(Role::TextInput, "File").focus();
    h.get_by_role_and_label(Role::TextInput, "File")
        .type_text(file.to_str().expect("a path"));
    h.run_steps(3);
    click(&mut h, Role::Button, "Export keymap");
    h.get_by_label(&format!("Keymap written to {}.", file.display()));
    assert!(file.exists());

    // A fresh configuration: nothing of the other one is there.
    let (mut fresh, probe) = rig_in(Lang::En, Settings::default(), true, Some(target.path()));
    shortcuts(&mut fresh, "focus mode");
    assert_ne!(fresh.state().keymap(), &own);
    fresh.get_by_role_and_label(Role::TextInput, "File").focus();
    fresh
        .get_by_role_and_label(Role::TextInput, "File")
        .type_text(file.to_str().expect("a path"));
    fresh.run_steps(3);
    click(&mut fresh, Role::Button, "Import keymap");
    assert_eq!(fresh.state().keymap(), &own);
    assert_eq!(
        probe.last().keymap,
        spork_session::Keymap::File("keymap.json".into())
    );
    // The file of the fresh configuration has the same bindings.
    let text = std::fs::read_to_string(target.path().join("keymap.json")).expect("the file");
    assert_eq!(Keymap::from_file(&text, Os::Linux).unwrap().0, own);
}

#[test]
fn an_import_names_what_it_left_aside_and_keeps_unknown_commands() {
    let dir = tempfile::tempdir().unwrap();
    let place = tempfile::tempdir().unwrap();
    let file = place.path().join("odd.json");
    std::fs::write(
        &file,
        r#"{ "spork_keymap": 1, "base": "standard",
             "bindings": { "view.focus_mode": ["Mod+Nonsense"], "future.thing": ["Mod+F12"],
                           "file.export": ["Alt+Tab"] } }"#,
    )
    .unwrap();
    let (mut h, _) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    h.get_by_role_and_label(Role::TextInput, "File").focus();
    h.get_by_role_and_label(Role::TextInput, "File")
        .type_text(file.to_str().expect("a path"));
    h.run_steps(3);
    click(&mut h, Role::Button, "Import keymap");
    // What was left aside is named; the unknown command stays in the keymap.
    h.get_by_label("× view.focus_mode: Mod+Nonsense");
    h.get_by_label("× file.export: Alt+Tab");
    h.get_by_label("? future.thing");
    assert_eq!(
        h.state().keymap().chords("future.thing"),
        [chord("Mod+F12")]
    );
}

#[test]
fn a_file_that_is_no_keymap_changes_nothing_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let place = tempfile::tempdir().unwrap();
    let file = place.path().join("no.json");
    std::fs::write(&file, "{ \"hello\": 1 }").unwrap();
    let (mut h, probe) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    h.get_by_role_and_label(Role::TextInput, "File").focus();
    h.get_by_role_and_label(Role::TextInput, "File")
        .type_text(file.to_str().expect("a path"));
    h.run_steps(3);
    click(&mut h, Role::Button, "Import keymap");
    assert!(
        h.query_all_by_label_contains("The keymap could not be read")
            .next()
            .is_some()
    );
    assert!(probe.sent().is_empty());
}

#[test]
fn a_shortcut_two_commands_share_is_named_in_both_rows() {
    let dir = tempfile::tempdir().unwrap();
    let place = tempfile::tempdir().unwrap();
    let file = place.path().join("twice.json");
    std::fs::write(
        &file,
        r#"{ "spork_keymap": 1, "base": "standard", "bindings": { "view.focus_mode": ["Mod+S"] } }"#,
    )
    .unwrap();
    let (mut h, _) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    h.get_by_role_and_label(Role::TextInput, "File").focus();
    h.get_by_role_and_label(Role::TextInput, "File")
        .type_text(file.to_str().expect("a path"));
    h.run_steps(3);
    click(&mut h, Role::Button, "Import keymap");
    h.get_by_label("This shortcut is also used by: Save.");
}

// The group "Workspaces" (`shell.md` 4.3).

fn entry_titles(h: &Harness<'static, Shell>) -> Vec<String> {
    let texts = h.state().texts();
    h.state()
        .workspaces()
        .entries(texts)
        .into_iter()
        .map(|e| e.title)
        .collect()
}

fn manage(h: &mut Harness<'static, Shell>) {
    open(h);
    group(h, "Groups", "Workspaces");
}

fn disabled(h: &Harness<'static, Shell>, label: &str) -> bool {
    h.get_by_role_and_label(Role::Button, label)
        .accesskit_node()
        .is_disabled()
}

#[test]
fn the_list_has_every_workspace_and_the_arrows_change_the_row() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _) = rig_in(Lang::En, Settings::default(), false, Some(dir.path()));
    manage(&mut h);
    for title in [
        "Start",
        "Pages",
        "Impose",
        "Marks",
        "Folding",
        "Output",
        "Automation",
    ] {
        h.get_by_role_and_label(Role::Button, &format!("Move down: {title}"));
    }
    assert!(disabled(&h, "Move up: Start"), "the first one cannot go up");
    assert!(
        disabled(&h, "Move down: Automation"),
        "the last one cannot go down"
    );
    click(&mut h, Role::Button, "Move down: Pages");
    assert_eq!(&entry_titles(&h)[..3], ["Start", "Impose", "Pages"]);
    click(&mut h, Role::Button, "Move up: Pages");
    assert_eq!(&entry_titles(&h)[..3], ["Start", "Pages", "Impose"]);
    // It is kept for the next start.
    assert!(dir.path().join("workspaces/order.json").exists());
}

#[test]
fn a_standard_workspace_can_be_hidden_and_shown_but_not_the_start_one() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _) = rig_in(Lang::En, Settings::default(), false, Some(dir.path()));
    manage(&mut h);
    assert!(disabled(&h, "Hide: Start"));
    assert!(
        disabled(&h, "Rename: Marks"),
        "a standard workspace keeps its name"
    );
    click(&mut h, Role::Button, "Hide: Marks");
    assert!(!entry_titles(&h).contains(&"Marks".to_owned()));
    // The list still has it, marked.
    h.get_by_label("Marks (hidden)");
    click(&mut h, Role::Button, "Show: Marks");
    assert!(entry_titles(&h).contains(&"Marks".to_owned()));
}

#[test]
fn a_workspace_of_the_user_is_renamed_copied_and_deleted_with_undo() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _) = rig_in(Lang::En, Settings::default(), false, Some(dir.path()));
    let id = h
        .state_mut()
        .workspaces_mut()
        .save_as("impose", "Mine")
        .unwrap();
    manage(&mut h);
    assert!(!disabled(&h, "Delete: Mine"));

    // Rename: Enter keeps the name.
    click(&mut h, Role::Button, "Rename: Mine");
    h.run_steps(2);
    h.key_press_modifiers(ctrl(), egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, "New name for Mine")
        .type_text("Yours");
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert_eq!(entry_titles(&h).last().map(String::as_str), Some("Yours"));

    // Copy: right behind it, with a number.
    click(&mut h, Role::Button, "Duplicate: Yours");
    assert_eq!(&entry_titles(&h)[7..], ["Yours", "Yours 2"]);

    // Delete: it goes at once, the toast offers "Undo".
    click(&mut h, Role::Button, "Delete: Yours");
    assert_eq!(&entry_titles(&h)[7..], ["Yours 2"]);
    assert!(!h.state().workspaces().contains(&id));
    h.get_by_label("Workspace “Yours” deleted.");
    // "Undo" brings it back in its place.
    click(&mut h, Role::Button, "Undo deletion");
    assert_eq!(&entry_titles(&h)[7..], ["Yours", "Yours 2"]);
    assert!(h.state().workspaces().contains(&id));
}

#[test]
fn the_commands_open_the_page_at_their_group() {
    let (mut h, _) = rig(Lang::En, Settings::default(), false);
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::new("edit.shortcuts"));
    h.run_steps(6);
    h.get_by_role_and_label(Role::TextInput, "Search commands");
    h.state_mut()
        .run(&ctx, &Invocation::new("window.workspace.manage"));
    h.run_steps(6);
    h.get_by_role_and_label(Role::Button, "Move down: Start");
    h.state_mut().run(&ctx, &Invocation::new("file.settings"));
    h.run_steps(6);
    h.get_by_role_and_label(Role::ComboBox, "Language");
}

#[test]
fn escape_leaves_the_name_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _) = rig_in(Lang::En, Settings::default(), false, Some(dir.path()));
    h.state_mut()
        .workspaces_mut()
        .save_as("impose", "Mine")
        .unwrap();
    manage(&mut h);
    click(&mut h, Role::Button, "Rename: Mine");
    h.run_steps(2);
    h.key_press_modifiers(ctrl(), egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, "New name for Mine")
        .type_text("Other");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert_eq!(entry_titles(&h).last().map(String::as_str), Some("Mine"));
    h.get_by_role_and_label(Role::Button, "Rename: Mine");
}

#[test]
fn an_exported_workspace_is_imported_with_the_suffix_and_the_same_layout() {
    let dir = tempfile::tempdir().unwrap();
    let place = tempfile::tempdir().unwrap();
    let file = place.path().join("mine.json");
    let (mut h, _) = rig_in(Lang::En, Settings::default(), false, Some(dir.path()));
    let id = h
        .state_mut()
        .workspaces_mut()
        .save_as("impose", "Mine")
        .unwrap();
    h.state_mut()
        .workspaces_mut()
        .get_mut(&id)
        .unwrap()
        .dock
        .retain_tabs(|p| *p != PanelId::Tasks);
    manage(&mut h);
    h.get_by_role_and_label(Role::TextInput, "File").focus();
    h.get_by_role_and_label(Role::TextInput, "File")
        .type_text(file.to_str().unwrap());
    h.run_steps(3);
    click(&mut h, Role::Button, "Export: Mine");
    assert!(file.exists());
    h.get_by_label(&format!("Workspace written to {}.", file.display()));

    click(&mut h, Role::Button, "Import workspace");
    assert_eq!(
        entry_titles(&h).last().map(String::as_str),
        Some("Mine (imported)")
    );
    h.get_by_label("Workspace “Mine (imported)” imported.");
    let list = h.state().workspaces().listed(h.state().texts());
    let copy = list.last().unwrap();
    assert_ne!(copy.id, id);
    assert_eq!(
        h.state().workspaces().get(&copy.id).unwrap().open_panels(),
        h.state().workspaces().get(&id).unwrap().open_panels()
    );
}

#[test]
fn a_file_that_is_no_workspace_says_so_in_a_toast() {
    let dir = tempfile::tempdir().unwrap();
    let place = tempfile::tempdir().unwrap();
    let file = place.path().join("no.json");
    std::fs::write(&file, "{ not a workspace").unwrap();
    let (mut h, _) = rig_in(Lang::En, Settings::default(), false, Some(dir.path()));
    manage(&mut h);
    h.get_by_role_and_label(Role::TextInput, "File").focus();
    h.get_by_role_and_label(Role::TextInput, "File")
        .type_text(file.to_str().unwrap());
    h.run_steps(3);
    click(&mut h, Role::Button, "Import workspace");
    assert!(
        h.query_all_by_label_contains("The workspace could not be read")
            .next()
            .is_some()
    );
    assert_eq!(entry_titles(&h).len(), 7);
}
