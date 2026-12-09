// SPDX-License-Identifier: GPL-3.0-or-later

//! The session: open documents (tabs), each with its own history (plan 4.9).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use spork_geom::Side;
use spork_library::Library;
use spork_model::analysis::SourceAnalysis;
use spork_model::{IdGen, Job, RenderContext, validate};
use uuid::Uuid;

use crate::analysis::AnalysisCache;
use crate::changes::Changes;
use crate::document::{DocId, Document, OpenMode, SessionError};
use crate::engine::EngineState;
use crate::history::HistoryLimits;
use crate::lock::{LockError, LockInfo};
use crate::rpc::{DocumentInfo, Event, Request, Response, RpcError, Slice, SliceData};
use crate::view::{self, SelectScope, SelectionItem, Similar, ViewChange, ViewState};

/// Ids for interactive work: UUID v7 (time-ordered, random). Templates and the command line
/// use [`spork_model::SeededIdGen`] instead, so their output is reproducible.
#[derive(Clone, Copy, Debug, Default)]
pub struct InteractiveIdGen;

impl IdGen for InteractiveIdGen {
    fn next_uuid(&mut self) -> Uuid {
        Uuid::now_v7()
    }
}

/// Who works in this session; written into lock files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    /// User name.
    pub user: String,
    /// Computer name.
    pub host: String,
}

/// Where the render context of a newly opened document comes from (spec `session-rpc` 6.3).
pub type ContextSource = Box<dyn Fn() -> RenderContext + Send>;

/// All open documents of the program.
pub struct Session {
    library: Arc<Library>,
    identity: Identity,
    limits: HistoryLimits,
    ids: Box<dyn IdGen + Send>,
    docs: BTreeMap<DocId, Document>,
    engines: BTreeMap<DocId, EngineState>,
    analyses: AnalysisCache,
    context: ContextSource,
    next_doc: u64,
    events: Vec<Event>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("identity", &self.identity)
            .field("docs", &self.docs.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl Session {
    /// A session without documents.
    #[must_use]
    pub fn new(library: Arc<Library>, identity: Identity) -> Self {
        let (user, host) = (identity.user.clone(), identity.host.clone());
        Self {
            library,
            identity,
            limits: HistoryLimits::default(),
            ids: Box::new(InteractiveIdGen),
            docs: BTreeMap::new(),
            engines: BTreeMap::new(),
            analyses: AnalysisCache::in_memory(),
            context: Box::new(move || RenderContext {
                now: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX)),
                utc_offset_minutes: 0,
                user: user.clone(),
                host: host.clone(),
            }),
            next_doc: 1,
            events: Vec::new(),
        }
    }

    /// Uses another source for the render context of new documents, e.g. a fixed one in tests
    /// and recordings, or one with the local time zone.
    #[must_use]
    pub fn with_context(mut self, context: impl Fn() -> RenderContext + Send + 'static) -> Self {
        self.context = Box::new(context);
        self
    }

    /// Uses an analysis cache, e.g. one on disk.
    #[must_use]
    pub fn with_analysis_cache(mut self, analyses: AnalysisCache) -> Self {
        self.analyses = analyses;
        self
    }

    /// Adds the analysis of a source file; documents using it are computed again.
    pub fn add_analysis(&mut self, analysis: SourceAnalysis) {
        let sha = analysis.sha256.clone();
        // A cache on disk that cannot be written still keeps the analysis in memory.
        let _ = self.analyses.put(analysis);
        for (doc, document) in &self.docs {
            if document.job().sources.iter().any(|s| s.sha256 == sha)
                && let Some(engine) = self.engines.get_mut(doc)
            {
                engine.computed = None;
            }
        }
    }

    /// Uses another id generator, e.g. a seeded one in tests.
    #[must_use]
    pub fn with_id_gen(mut self, ids: impl IdGen + Send + 'static) -> Self {
        self.ids = Box::new(ids);
        self
    }

    /// Sets the history limits for documents opened from now on.
    #[must_use]
    pub fn with_limits(mut self, limits: HistoryLimits) -> Self {
        self.limits = limits;
        self
    }

    /// The library.
    #[must_use]
    pub fn library(&self) -> &Arc<Library> {
        &self.library
    }

    /// Replaces the library, e.g. after a change in the preset manager.
    pub fn set_library(&mut self, library: Arc<Library>) {
        self.library = library;
    }

    /// The next id for a new entity.
    pub fn next_id<T: From<Uuid>>(&mut self) -> T {
        T::from(self.ids.next_uuid())
    }

    /// An open document.
    ///
    /// # Errors
    /// When there is no such document.
    pub fn document(&self, doc: DocId) -> Result<&Document, SessionError> {
        self.docs.get(&doc).ok_or(SessionError::NoSuchDocument(doc))
    }

    fn document_mut(&mut self, doc: DocId) -> Result<&mut Document, SessionError> {
        self.docs
            .get_mut(&doc)
            .ok_or(SessionError::NoSuchDocument(doc))
    }

    /// Events since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    fn lock_info(&self) -> LockInfo {
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
        LockInfo {
            user: self.identity.user.clone(),
            host: self.identity.host.clone(),
            pid: std::process::id(),
            since,
        }
    }

    fn add(&mut self, document: impl FnOnce(DocId) -> Document) -> DocId {
        let id = DocId(self.next_doc);
        self.next_doc += 1;
        self.docs.insert(id, document(id));
        self.engines.insert(id, EngineState::new((self.context)()));
        self.events.push(Event::DocumentOpened { doc: id });
        id
    }

    fn changed(&mut self, doc: DocId, changes: Option<Changes>) -> Result<u64, SessionError> {
        let document = self.document(doc)?;
        let revision = document.revision();
        if let Some(changes) = changes {
            self.events.push(Event::JobChanged {
                doc,
                job_id: document.job().id,
                revision,
                changes,
            });
        }
        Ok(revision)
    }

    /// Computes the engine result of every document whose job changed and sends
    /// `imposed_changed`, then `view_changed` where the active sheet had to move. The session
    /// thread calls this when no request waits (spec `session-rpc` 6.1).
    pub fn settle(&mut self) {
        let docs: Vec<DocId> = self.docs.keys().copied().collect();
        for doc in docs {
            self.ensure(doc);
        }
    }

    /// Whether a document's engine result is older than its job.
    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.docs.iter().all(|(id, d)| {
            self.engines
                .get(id)
                .is_some_and(|e| e.is_current(d.revision()))
        })
    }

    /// Computes the engine result of `doc` if it is stale.
    fn ensure(&mut self, doc: DocId) {
        let (Some(document), Some(engine)) = (self.docs.get_mut(&doc), self.engines.get_mut(&doc))
        else {
            return;
        };
        let revision = document.revision();
        let Some(layouts) = engine.compute(
            document.job(),
            revision,
            &self.library,
            &mut self.analyses,
            None,
        ) else {
            return;
        };
        let Some(computed) = engine.computed.as_ref() else {
            return;
        };
        self.events.push(Event::ImposedChanged {
            doc,
            revision,
            layouts,
            sheets: u32::try_from(computed.plan.len()).unwrap_or(u32::MAX),
        });
        let mut view = document.view().clone();
        if let Some(layout) = view.active_layout {
            let count = computed.sheet_count(layout);
            view.active_sheet = view.active_sheet.min(count.saturating_sub(1));
        }
        if view != *document.view() {
            document.set_view(view.clone());
            self.events.push(Event::ViewChanged { doc, view });
        }
    }

    fn check_revision(&self, doc: DocId, expected: Option<u64>) -> Result<(), SessionError> {
        let revision = self.document(doc)?.revision();
        match expected {
            Some(expected) if expected != revision => Err(SessionError::Stale {
                expected,
                actual: revision,
            }),
            _ => Ok(()),
        }
    }

    /// Handles a request.
    ///
    /// # Errors
    /// When the request fails; nothing changes then.
    pub fn handle(&mut self, request: Request) -> Result<Response, RpcError> {
        self.handle_inner(request).map_err(|e| RpcError {
            code: e.code().to_owned(),
            message: e.to_string(),
            holder: match e {
                SessionError::Lock(LockError::Locked(holder)) => holder,
                _ => None,
            },
        })
    }

    #[allow(clippy::too_many_lines)]
    fn handle_inner(&mut self, request: Request) -> Result<Response, SessionError> {
        Ok(match request {
            Request::ListDocuments => Response::Documents {
                documents: self
                    .docs
                    .values()
                    .map(|d| DocumentInfo {
                        doc: d.id(),
                        job_id: d.job().id,
                        name: d.job().meta.name.clone(),
                        path: d.path().map(|p| p.display().to_string()),
                        dirty: d.is_dirty(),
                        read_only: d.read_only(),
                        revision: d.revision(),
                    })
                    .collect(),
            },
            Request::New { name } => {
                let mut job = Job::new(self.ids.next_uuid().into());
                job.meta.name = name;
                let limits = self.limits;
                let doc = self.add(|id| Document::new(id, job, limits));
                let document = self.document(doc)?;
                Response::Opened {
                    doc,
                    revision: document.revision(),
                    migrated_from: None,
                    read_only: false,
                    issues: Vec::new(),
                }
            }
            Request::Open {
                path,
                read_only,
                take_over_lock,
            } => {
                let mode = match (read_only, take_over_lock) {
                    (true, _) => OpenMode::ReadOnly,
                    (false, true) => OpenMode::TakeOver,
                    (false, false) => OpenMode::Exclusive,
                };
                let id = DocId(self.next_doc);
                let opened =
                    Document::open(id, Path::new(&path), mode, &self.lock_info(), self.limits)?;
                let (migrated_from, issues) = (opened.migrated_from, opened.issues);
                let doc = self.add(|_| opened.document);
                let document = self.document(doc)?;
                Response::Opened {
                    doc,
                    revision: document.revision(),
                    migrated_from,
                    read_only: document.read_only(),
                    issues,
                }
            }
            Request::Save { doc, force } => {
                let library = self.library.clone();
                let document = self.document_mut(doc)?;
                let saved = document.save(&library, force)?;
                let path = document
                    .path()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                self.changed(doc, saved.changes)?;
                let issues = saved.issues;
                self.events.push(Event::DocumentSaved {
                    doc,
                    path: path.clone(),
                });
                Response::Saved { path, issues }
            }
            Request::SaveAs { doc, path } => {
                let library = self.library.clone();
                let lock = self.lock_info();
                let saved = self
                    .document_mut(doc)?
                    .save_as(Path::new(&path), &library, &lock)?;
                self.changed(doc, saved.changes)?;
                let issues = saved.issues;
                self.events.push(Event::DocumentSaved {
                    doc,
                    path: path.clone(),
                });
                Response::Saved { path, issues }
            }
            Request::Close { doc, discard } => {
                if self.document(doc)?.is_dirty() && !discard {
                    return Err(SessionError::Unsaved);
                }
                self.docs.remove(&doc);
                self.engines.remove(&doc);
                self.events.push(Event::DocumentClosed { doc });
                Response::Closed
            }
            Request::Dispatch {
                doc,
                command,
                if_revision,
            } => {
                self.check_revision(doc, if_revision)?;
                let changes = self.document_mut(doc)?.dispatch(command)?;
                Response::Done {
                    revision: self.changed(doc, Some(changes))?,
                }
            }
            Request::BeginTx {
                doc,
                label,
                if_revision,
            } => {
                self.check_revision(doc, if_revision)?;
                self.document_mut(doc)?.begin_tx(label)?;
                Response::Done {
                    revision: self.changed(doc, None)?,
                }
            }
            Request::CommitTx { doc } => {
                self.document_mut(doc)?.commit_tx()?;
                Response::Done {
                    revision: self.changed(doc, None)?,
                }
            }
            Request::CancelTx { doc } => {
                let changes = self.document_mut(doc)?.cancel_tx()?;
                Response::Done {
                    revision: self.changed(doc, Some(changes))?,
                }
            }
            Request::ReplaceLast {
                doc,
                commands,
                if_revision,
            } => {
                self.check_revision(doc, if_revision)?;
                let changes = self.document_mut(doc)?.replace_last(commands)?;
                Response::Done {
                    revision: self.changed(doc, Some(changes))?,
                }
            }
            Request::Undo { doc } => {
                let changes = self.document_mut(doc)?.undo()?;
                Response::Done {
                    revision: self.changed(doc, changes)?,
                }
            }
            Request::Redo { doc } => {
                let changes = self.document_mut(doc)?.redo()?;
                Response::Done {
                    revision: self.changed(doc, changes)?,
                }
            }
            Request::GotoHistory { doc, position } => {
                let changes = self.document_mut(doc)?.goto(position)?;
                Response::Done {
                    revision: self.changed(doc, changes)?,
                }
            }
            Request::GetHistory { doc } => {
                let history = self.document(doc)?.history();
                Response::History {
                    items: history.items(),
                    cursor: history.cursor(),
                    dropped: history.dropped(),
                }
            }
            Request::GetSlice { doc, slice } => {
                let revision = self.document(doc)?.revision();
                let data = if slice.is_imposed() {
                    self.ensure(doc);
                    self.imposed_slice(doc, &slice)?
                } else if slice == Slice::History {
                    let history = self.document(doc)?.history();
                    SliceData::History {
                        items: history.items(),
                        cursor: history.cursor(),
                        dropped: history.dropped(),
                    }
                } else {
                    slice_data(self.document(doc)?.job(), &slice)?
                };
                Response::Slice { revision, data }
            }
            Request::Validate { doc } => {
                let document = self.document(doc)?;
                Response::Issues {
                    revision: document.revision(),
                    issues: validate(document.job()),
                }
            }
            Request::GetView { doc } => Response::View {
                view: self.document(doc)?.view().clone(),
            },
            Request::UpdateView { doc, change } => {
                self.update_view(doc, change)?;
                Response::View {
                    view: self.document(doc)?.view().clone(),
                }
            }
            Request::SetView { doc, view } => {
                let document = self.document_mut(doc)?;
                document.set_view(view);
                let view = document.view().clone();
                self.events.push(Event::ViewChanged {
                    doc,
                    view: view.clone(),
                });
                Response::View { view }
            }
        })
    }
}

impl Session {
    /// A slice from the engine result; the result must be current.
    fn imposed_slice(&mut self, doc: DocId, slice: &Slice) -> Result<SliceData, SessionError> {
        let computed = self
            .engines
            .get_mut(&doc)
            .and_then(|e| e.computed.as_mut())
            .ok_or(SessionError::NoSuchDocument(doc))?;
        Ok(match slice {
            Slice::Issues => SliceData::Issues {
                issues: computed.all_issues().to_vec(),
            },
            Slice::Imposed { layout } => SliceData::Imposed {
                sheets: computed.summaries(*layout),
            },
            Slice::Sheet { layout, index } => {
                let missing = SessionError::NoSuchSheet {
                    layout: *layout,
                    index: *index,
                };
                let i = computed.position(*layout, *index).ok_or(missing)?;
                let placed = computed.sheet(i).ok_or(SessionError::NoSuchSheet {
                    layout: *layout,
                    index: *index,
                })?;
                let key = placed.0.id;
                let issues = computed
                    .all_issues()
                    .iter()
                    .filter(|issue| crate::engine::names_sheet(issue, key))
                    .cloned()
                    .collect();
                SliceData::Sheet {
                    sheet: Box::new(placed.0.clone()),
                    issues,
                }
            }
            Slice::Stats => SliceData::Stats {
                stats: computed.plan.stats(),
            },
            Slice::SignaturePlan => SliceData::SignaturePlan {
                signatures: computed.plan.signature_plan().to_vec(),
                spines: computed.plan.spines(),
            },
            Slice::CutPlans => SliceData::CutPlans {
                plans: computed.plan.cut_plans(),
            },
            Slice::GangPlans => SliceData::GangPlans {
                plans: computed.plan.gang_plans().to_vec(),
            },
            _ => unreachable!("not an engine slice"),
        })
    }

    /// Applies one change of the view state and sends `view_changed` if it changed.
    fn update_view(&mut self, doc: DocId, change: ViewChange) -> Result<(), SessionError> {
        if matches!(
            change,
            ViewChange::SelectAll {
                scope: SelectScope::SlotsOfSheet
            } | ViewChange::InvertSelection {
                scope: SelectScope::SlotsOfSheet
            } | ViewChange::SelectSimilar { .. }
                | ViewChange::Show { .. }
                | ViewChange::StepSheet { .. }
                | ViewChange::FirstSheet
                | ViewChange::LastSheet
        ) {
            self.ensure(doc);
        }
        let document = self
            .docs
            .get(&doc)
            .ok_or(SessionError::NoSuchDocument(doc))?;
        let job = document.job().clone();
        let mut view = document.view().clone();
        let computed = self.engines.get_mut(&doc).and_then(|e| e.computed.as_mut());
        match change {
            ViewChange::Select { items, mode } => view::select(&mut view, &job, &items, mode),
            ViewChange::SelectAll { scope } => {
                let items = scope_items(&view, &job, computed, scope);
                view::select(&mut view, &job, &items, view::SelectMode::Replace);
            }
            ViewChange::InvertSelection { scope } => {
                let items: Vec<SelectionItem> = scope_items(&view, &job, computed, scope)
                    .into_iter()
                    .filter(|i| !view.selection.contains(i))
                    .collect();
                view::select(&mut view, &job, &items, view::SelectMode::Replace);
            }
            ViewChange::SelectSimilar { to } => {
                let items = similar(&view, computed, to);
                view::select(&mut view, &job, &items, view::SelectMode::Replace);
            }
            ViewChange::Show {
                layout,
                sheet,
                side,
            } => {
                if !job.layouts.iter().any(|l| l.id == layout) {
                    return Err(
                        crate::command::CommandError::NotFound(format!("layout {layout}")).into(),
                    );
                }
                let count = computed.map_or(0, |c| c.sheet_count(layout));
                view.active_layout = Some(layout);
                view.active_sheet = sheet.min(count.saturating_sub(1));
                view.active_side = side;
            }
            ViewChange::StepSheet { delta } => {
                if let Some(c) = computed {
                    step(&mut view, c, |at, len| {
                        let to = i64::try_from(at).unwrap_or(0) + i64::from(delta);
                        usize::try_from(to.clamp(0, i64::try_from(len).unwrap_or(0) - 1))
                            .unwrap_or(0)
                    });
                }
            }
            ViewChange::FirstSheet => {
                if let Some(c) = computed {
                    step(&mut view, c, |_, _| 0);
                }
            }
            ViewChange::LastSheet => {
                if let Some(c) = computed {
                    step(&mut view, c, |_, len| len.saturating_sub(1));
                }
            }
            ViewChange::FlipSide => {
                view.active_side = match view.active_side {
                    Side::Front => Side::Back,
                    Side::Back => Side::Front,
                };
            }
            ViewChange::Tool { tool } => view.tool = tool,
        }
        let document = self.document_mut(doc)?;
        if view != *document.view() {
            document.set_view(view.clone());
            self.events.push(Event::ViewChanged { doc, view });
        }
        Ok(())
    }
}

/// Moves the active sheet to the position `to(current, sheets)` in output order.
fn step(
    view: &mut ViewState,
    computed: &mut crate::engine::Computed,
    to: impl Fn(usize, usize) -> usize,
) {
    let len = computed.plan.len();
    if len == 0 {
        return;
    }
    let at = view
        .active_layout
        .and_then(|l| computed.position(l, view.active_sheet))
        .unwrap_or(0);
    if let Some(head) = computed.plan.head(to(at, len)) {
        view.active_layout = Some(head.outline.id.layout);
        view.active_sheet = head.outline.id.index;
    }
}

/// The active sheet, placed.
fn active_sheet(
    view: &ViewState,
    computed: &mut crate::engine::Computed,
) -> Option<crate::engine::Placed> {
    let i = computed.position(view.active_layout?, view.active_sheet)?;
    computed.sheet(i)
}

/// The placements of the side shown of the active sheet.
fn shown_placements(
    view: &ViewState,
    sheet: &spork_model::ImposedSheet,
) -> Vec<spork_model::Placement> {
    match view.active_side {
        Side::Front => sheet.front.placements.clone(),
        Side::Back => sheet
            .back
            .as_ref()
            .map(|b| b.placements.clone())
            .unwrap_or_default(),
    }
}

fn slot_item(sheet: &spork_model::ImposedSheet, p: &spork_model::Placement) -> SelectionItem {
    SelectionItem::Slot {
        layout: sheet.id.layout,
        sheet: sheet.id.index,
        slot: p.slot,
    }
}

/// Everything of a scope, in its natural order.
fn scope_items(
    view: &ViewState,
    job: &Job,
    computed: Option<&mut crate::engine::Computed>,
    scope: SelectScope,
) -> Vec<SelectionItem> {
    match scope {
        SelectScope::Pages => job
            .pages
            .iter()
            .map(|p| SelectionItem::Page { id: p.id })
            .collect(),
        SelectScope::MarksOfLayout => view
            .active_layout
            .and_then(|id| job.layouts.iter().find(|l| l.id == id))
            .map(|l| {
                l.marks
                    .iter()
                    .map(|m| SelectionItem::Mark {
                        layout: l.id,
                        id: m.id,
                    })
                    .collect()
            })
            .unwrap_or_default(),
        SelectScope::SlotsOfSheet => {
            let Some(sheet) = computed.and_then(|c| active_sheet(view, c)) else {
                return Vec::new();
            };
            shown_placements(view, &sheet.0)
                .iter()
                .map(|p| slot_item(&sheet.0, p))
                .collect()
        }
    }
}

/// Items similar to the selection (spec `session-rpc` 7.3), ordered by sheet, side and slot.
fn similar(
    view: &ViewState,
    computed: Option<&mut crate::engine::Computed>,
    to: Similar,
) -> Vec<SelectionItem> {
    const TOLERANCE: f64 = 0.5;
    let Some(computed) = computed else {
        return Vec::new();
    };
    let Some(layout) = view.active_layout else {
        return Vec::new();
    };
    let selected: Vec<(u32, spork_model::layout::SlotKey)> = view
        .selection
        .iter()
        .filter_map(|item| match *item {
            SelectionItem::Slot {
                layout: l,
                sheet,
                slot,
            } if l == layout => Some((sheet, slot)),
            _ => None,
        })
        .collect();
    let mut out: Vec<SelectionItem> = Vec::new();
    match to {
        Similar::SamePage | Similar::Overrides => {
            let mut pages = Vec::new();
            for (sheet, slot) in &selected {
                if let Some(i) = computed.position(layout, *sheet)
                    && let Some(placed) = computed.sheet(i)
                {
                    let all = placed
                        .0
                        .front
                        .placements
                        .iter()
                        .chain(placed.0.back.iter().flat_map(|b| b.placements.iter()));
                    pages.extend(
                        all.filter(|p| p.slot == *slot)
                            .filter_map(|p| p.logical_page),
                    );
                }
            }
            for index in 0..computed.sheet_count(layout) {
                let Some(i) = computed.position(layout, index) else {
                    continue;
                };
                let Some(placed) = computed.sheet(i) else {
                    continue;
                };
                let sheet = &placed.0;
                let all = sheet
                    .front
                    .placements
                    .iter()
                    .chain(sheet.back.iter().flat_map(|b| b.placements.iter()));
                for p in all {
                    let hit = match to {
                        Similar::SamePage => p.logical_page.is_some_and(|id| pages.contains(&id)),
                        _ => p.is_override,
                    };
                    if hit {
                        out.push(SelectionItem::Slot {
                            layout,
                            sheet: index,
                            slot: p.slot,
                        });
                    }
                }
            }
        }
        Similar::SameRow | Similar::SameColumn | Similar::WithIssues => {
            let Some(placed) = active_sheet(view, computed) else {
                return Vec::new();
            };
            let sheet = &placed.0;
            let shown = shown_placements(view, sheet);
            let centres: Vec<f64> = shown
                .iter()
                .filter(|p| selected.contains(&(sheet.id.index, p.slot)))
                .map(|p| {
                    let c = p.trim_rect.center();
                    if to == Similar::SameRow { c.y } else { c.x }
                })
                .collect();
            let issues = computed.all_issues();
            for p in &shown {
                let c = p.trim_rect.center();
                let v = if to == Similar::SameRow { c.y } else { c.x };
                let hit = match to {
                    Similar::WithIssues => issues.iter().any(|i| {
                        matches!(i.location, spork_model::IssueLoc::Slot { layout: l, sheet: s, slot }
                            if l == sheet.id.layout && s == sheet.id.index && slot == p.slot)
                    }),
                    _ => centres.iter().any(|x| (x - v).abs() <= TOLERANCE),
                };
                if hit {
                    out.push(slot_item(sheet, p));
                }
            }
        }
    }
    out.sort_by_key(|item| match item {
        SelectionItem::Slot { sheet, slot, .. } => (*sheet, slot.side == Side::Back, slot.index),
        _ => (0, false, 0),
    });
    out.dedup();
    out
}

fn slice_data(job: &Job, slice: &Slice) -> Result<SliceData, SessionError> {
    Ok(match slice {
        Slice::Job => SliceData::Job {
            job: Box::new(job.clone()),
        },
        Slice::Meta => SliceData::Meta {
            meta: job.meta.clone(),
        },
        Slice::Sources => SliceData::Sources {
            sources: job.sources.iter().cloned().collect(),
        },
        Slice::Pages { start, count } => SliceData::Pages {
            total: u32::try_from(job.pages.len()).unwrap_or(u32::MAX),
            start: *start,
            pages: job
                .pages
                .iter()
                .skip(*start as usize)
                .take(*count as usize)
                .cloned()
                .collect(),
        },
        Slice::Products => SliceData::Products {
            products: job.products.iter().cloned().collect(),
        },
        Slice::Layout { id } => SliceData::Layout {
            layout: Box::new(
                job.layouts
                    .iter()
                    .find(|l| l.id == *id)
                    .cloned()
                    .ok_or_else(|| {
                        crate::command::CommandError::NotFound(format!("layout {id}"))
                    })?,
            ),
        },
        _ => unreachable!("engine slices and the history are answered by the session"),
    })
}
