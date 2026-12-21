// SPDX-License-Identifier: GPL-3.0-or-later

//! What the actions of the panel "Marken" need the state of the app for (`docs/specs/ui/
//! panels-domain.md` 2.4.3): the marks of the layout, the sets of the job and the assets. The
//! commands of the registry end here (`panel.marks.*`, `marks.stacking.*`, `marks.apply_set`);
//! what they send is worked out by `panels::marks::model`.

use egui::Context;
use spork_model::layout::Layout;
use spork_model::library::MarkSet;
use spork_model::marks::{MarkDefRef, MarkInstance};
use spork_model::{AssetRef, Job, LayoutId, MarkId};
use spork_session::{DocId, Request, SelectMode, SelectionItem, Slice, SliceData, ViewChange};

use super::{LibraryOp, Shell};
use crate::canvas::window::{Change, Mode, Zoom};
use crate::commands::dispatch::{Effect, MarksOp};
use crate::panels::PanelId;
use crate::panels::marks::model::{self, Assets, Found, Group, StateAssets};
use crate::session::SliceState;

/// The part of the state an action of the panel works on.
struct Basis<'a> {
    doc: DocId,
    layout: &'a Layout,
    layout_revision: u64,
    job: &'a Job,
    job_revision: u64,
    assets: StateAssets<'a>,
    /// The selected marks of the layout, in the order of the layout.
    selected: Vec<MarkId>,
    sheet: u32,
}

impl Basis<'_> {
    fn group_of(&self, id: MarkId) -> Group {
        self.layout
            .marks
            .iter()
            .find(|m| m.id == id)
            .and_then(|inst| {
                model::resolve(inst, &self.assets)
                    .ready()
                    .map(|d| Group::of(d.stacking))
            })
            .unwrap_or(Group::Above)
    }
}

impl Shell {
    /// Sends the requests of a step of the history: a transaction as a chain.
    pub(super) fn send_requests(&mut self, requests: Vec<Request>) {
        match requests.first() {
            Some(Request::BeginTx { .. }) => self.send_chain(requests),
            _ => {
                for request in requests {
                    self.connection.send(request);
                }
            }
        }
    }

    /// An action of the panel "Marken".
    pub(super) fn marks_op(&mut self, ctx: &Context, op: &MarksOp) {
        let Some(doc) = self.active else {
            return;
        };
        let state = self.connection.state();
        let Some(view) = state.view(doc) else {
            return;
        };
        let Some(active) = view.active_layout else {
            return;
        };
        let Some(store) = state.store_of(doc) else {
            return;
        };
        let layout = store.get(&Slice::Layout { id: active });
        let job = store.get(&Slice::Job);
        let (
            Some(SliceData::Layout { layout }),
            Some(SliceData::Job { job }),
            Some(layout_entry),
            Some(job_entry),
        ) = (
            layout.and_then(|e| e.data.as_ref()),
            job.and_then(|e| e.data.as_ref()),
            layout,
            job,
        )
        else {
            // No panel keeps the slices the action needs (the marks panel is closed): ask for
            // them and run the action once they are there, unless one of them failed.
            let failed = [layout, job]
                .into_iter()
                .flatten()
                .any(|e| matches!(e.state, SliceState::Error(_)));
            if !failed {
                let selection = view.selection.clone();
                self.connection.want(doc, &Slice::Layout { id: active });
                self.connection.want(doc, &Slice::Job);
                self.pending_marks = Some(PendingMarks {
                    window: self.document_window(),
                    doc,
                    layout: active,
                    selection,
                    op: op.clone(),
                });
            }
            return;
        };
        let chosen = model::selected_marks(&view.selection, active);
        let basis = Basis {
            doc,
            layout,
            layout_revision: layout_entry.valid_at,
            job,
            job_revision: job_entry.valid_at,
            assets: StateAssets { job, state },
            selected: layout
                .marks
                .iter()
                .map(|m| m.id)
                .filter(|id| chosen.contains(id))
                .collect(),
            sheet: view.active_sheet,
        };
        // Library definitions the action reads and nobody asked for yet (the canvas selected a
        // mark the panel never listed): ask for them and run the action once they are there.
        let missing = missing_assets(&basis, op);
        if !missing.is_empty() {
            let selection = view.selection.clone();
            for reference in missing {
                self.library_op(LibraryOp::Load(reference));
            }
            self.pending_marks = Some(PendingMarks {
                window: self.document_window(),
                doc,
                layout: active,
                selection,
                op: op.clone(),
            });
            return;
        }
        let mut then = Then::default();
        plan(&basis, store, op, &mut then);
        let selection = then.select.clone();
        let zoom = then.zoom;
        let search = then.search;
        let form = then.form;
        let requests = then.requests;
        let mut requests = requests;
        if let Some(select) = selection {
            // After the requests, and in their chain when they form one: the marks a transaction
            // adds do not exist before it is committed, and the session drops what it cannot find.
            requests.push(Request::UpdateView {
                doc,
                change: ViewChange::Select {
                    items: select
                        .into_iter()
                        .map(|id| SelectionItem::Mark { layout: active, id })
                        .collect(),
                    mode: SelectMode::Replace,
                },
            });
        }
        self.send_requests(requests);
        if let Some(id) = zoom {
            self.zoom_to_mark(ctx, id);
        }
        // A new action replaces a search that is still running.
        let window = self.document_window();
        self.show_mark = search.map(|mark| ShowMark {
            window,
            doc,
            layout: active,
            mark,
            cursor: 0,
            shown: None,
        });
        if let Some(kind) = form {
            crate::panels::marks::open_form(ctx, doc, kind);
            self.show_panel(ctx, PanelId::Marks);
        }
    }
}

/// The search of "Show in canvas" for the first sheet of a layout that places a mark, when the
/// active sheet does not (a mark limited to the first or last sheet, or to parts). It looks at
/// one sheet at a time, in the order of the layout, and stops at the first that places the mark.
#[derive(Clone, Debug)]
pub(super) struct ShowMark {
    /// The document window the search was asked in (`None`: the main window).
    window: Option<crate::shell::windows::Key>,
    doc: DocId,
    layout: LayoutId,
    mark: MarkId,
    /// The position in the sheets of the layout that is looked at next.
    cursor: usize,
    /// The sheet that was asked to be shown: the zoom waits until the view is there.
    shown: Option<u32>,
}

impl Shell {
    /// Zooms to the mark in the sheet view: the other modes treat the zoom to a mark like "fit".
    /// The mode comes first; the zoom is taken by the mode that draws next.
    fn zoom_to_mark(&mut self, ctx: &Context, id: MarkId) {
        self.effect(ctx, Effect::Canvas(Change::Mode(Mode::Sheet)));
        // Hidden marks would leave the view on an empty spot.
        self.effect(
            ctx,
            Effect::Canvas(Change::Reveal(crate::canvas::Overlay::Marks)),
        );
        // The mark itself: the selection reaches the window only with the session's answer,
        // later than the next frame.
        self.effect(ctx, Effect::Canvas(Change::Zoom(Zoom::Mark(id))));
    }

    /// The document window being drawn: a further window of a document, or `None` for the main
    /// window and the panel windows that belong to it (they show its document).
    fn document_window(&self) -> Option<crate::shell::windows::Key> {
        match &self.scope {
            Some(key @ crate::shell::windows::Key::Second { .. }) => Some(key.clone()),
            _ => None,
        }
    }

    /// Runs an action that waited for its slices, once per frame; it waits again while they are
    /// still on their way. It goes when the user went to another document or layout or changed
    /// the selection meanwhile: it would act on other marks than those it was asked for.
    pub(super) fn retry_marks_op(&mut self, ctx: &Context) {
        let Some(pending) = self.pending_marks.take() else {
            return;
        };
        if pending.window != self.document_window() {
            // Another window is drawn: the action waits for its own.
            self.pending_marks = Some(pending);
            return;
        }
        let same = self.active == Some(pending.doc)
            && self
                .connection
                .state()
                .view(pending.doc)
                .is_some_and(|view| {
                    view.active_layout == Some(pending.layout)
                        && view.selection == pending.selection
                });
        if same {
            self.marks_op(ctx, &pending.op);
        }
    }

    /// Takes the next step of the search of "Show in canvas", once per frame.
    pub(super) fn advance_show_mark(&mut self, ctx: &Context) {
        let Some(mut search) = self.show_mark.take() else {
            return;
        };
        if search.window != self.document_window() {
            // Another window is drawn: the search waits for its own.
            self.show_mark = Some(search);
            return;
        }
        let state = self.connection.state();
        let Some(view) = state.view(search.doc) else {
            return;
        };
        if self.active != Some(search.doc) || view.active_layout != Some(search.layout) {
            // The user went elsewhere.
            return;
        }
        if let Some(sheet) = search.shown {
            if view.active_sheet == sheet {
                self.zoom_to_mark(ctx, search.mark);
            } else {
                self.show_mark = Some(search);
            }
            return;
        }
        let Some(store) = state.store_of(search.doc) else {
            return;
        };
        // The sheets of the layout, from the list of the job.
        let Some(summaries) = crate::canvas::header::sheets(store) else {
            self.connection
                .want(search.doc, &Slice::Imposed { layout: None });
            self.show_mark = Some(search);
            return;
        };
        let mut indexes: Vec<u32> = summaries
            .iter()
            .filter(|s| s.id.layout == search.layout)
            .map(|s| s.id.index)
            .collect();
        indexes.sort_unstable();
        while let Some(&index) = indexes.get(search.cursor) {
            let slice = Slice::Sheet {
                layout: search.layout,
                index,
            };
            let entry = self.connection.want(search.doc, &slice);
            let found = match entry.and_then(|e| e.data.as_ref()) {
                Some(SliceData::Sheet { sheet, .. }) => {
                    Some(model::first_placement(sheet, search.mark))
                }
                _ if entry.is_some_and(|e| matches!(e.state, SliceState::Error(_))) => Some(None),
                // Not there yet: the next frame looks again.
                _ => None,
            };
            match found {
                None => {
                    self.show_mark = Some(search);
                    return;
                }
                Some(None) => search.cursor += 1,
                Some(Some((side, _bounds))) => {
                    self.connection.send(Request::UpdateView {
                        doc: search.doc,
                        change: ViewChange::Show {
                            layout: search.layout,
                            sheet: index,
                            side,
                        },
                    });
                    search.shown = Some(index);
                    self.show_mark = Some(search);
                    return;
                }
            }
        }
        // No sheet places the mark: nothing to show.
    }
}

/// An action of the marks panel that waits for the slices it needs, with what it was asked on.
#[derive(Clone, Debug)]
pub(super) struct PendingMarks {
    /// The document window the action was asked in (`None`: the main window).
    window: Option<crate::shell::windows::Key>,
    doc: DocId,
    layout: LayoutId,
    selection: Vec<SelectionItem>,
    op: MarksOp,
}

/// The library assets an action reads that the state does not have yet: the groups of the
/// layout's marks for moving, the selected mark for detaching, the sets that are unpacked. A
/// definition that failed or is gone counts as there (missing), so the wait ends.
fn missing_assets(basis: &Basis<'_>, op: &MarksOp) -> Vec<AssetRef> {
    let marks: Vec<&MarkInstance> = match op {
        MarksOp::MoveUp | MarksOp::MoveDown => basis.layout.marks.iter().collect(),
        MarksOp::Detach => basis
            .selected
            .first()
            .and_then(|id| basis.layout.marks.iter().find(|m| m.id == *id))
            .into_iter()
            .collect(),
        _ => Vec::new(),
    };
    let mut missing: Vec<AssetRef> = marks
        .into_iter()
        .filter_map(model::library_of)
        .filter(|id| matches!(basis.assets.mark(id), Found::Loading))
        .map(StateAssets::mark_ref)
        .collect();
    if let MarksOp::UnpackSet(id) = op {
        let mut sets = vec![id.clone()];
        sets.extend(model::unpacked_with(&basis.job.mark_sets, id));
        missing.extend(
            sets.iter()
                .filter(|set| matches!(basis.assets.set(set), Found::Loading))
                .map(StateAssets::set_ref),
        );
    }
    missing.sort();
    missing.dedup();
    missing
}

/// What an action makes of the state.
#[derive(Default)]
struct Then {
    requests: Vec<Request>,
    /// The marks the selection becomes.
    select: Option<Vec<MarkId>>,
    /// The canvas zooms to this mark.
    zoom: Option<MarkId>,
    /// The active sheet does not place this mark: the first sheet that does is searched.
    search: Option<MarkId>,
    /// The page of the panel that opens.
    form: Option<crate::panels::marks::FormKind>,
}

fn plan(basis: &Basis<'_>, store: &crate::session::SliceStore, op: &MarksOp, then: &mut Then) {
    let doc = basis.doc;
    let group_of = |id: MarkId| basis.group_of(id);
    let first = basis.selected.first().copied();
    match op {
        MarksOp::MoveUp | MarksOp::MoveDown => {
            let up = matches!(op, MarksOp::MoveUp);
            if let Some(order) = model::moved(basis.layout, &group_of, &basis.selected, up) {
                then.requests = model::reorder(doc, basis.layout, &order, basis.layout_revision);
            }
        }
        MarksOp::Stacking(group) => {
            then.requests = model::restack(
                doc,
                basis.layout,
                &basis.selected,
                *group,
                basis.layout_revision,
            );
        }
        MarksOp::Detach => {
            let inst = first.and_then(|id| basis.layout.marks.iter().find(|m| m.id == id));
            if let Some(inst) = inst
                && matches!(inst.def, MarkDefRef::Library { .. })
                && let Some(effective) = model::resolve(inst, &basis.assets).ready()
            {
                then.requests =
                    model::detach(doc, basis.layout.id, inst, effective, basis.layout_revision);
            }
        }
        MarksOp::SaveToLibrary => {
            then.form = first.map(crate::panels::marks::FormKind::Mark);
        }
        MarksOp::SaveSet => then.form = Some(crate::panels::marks::FormKind::Set),
        MarksOp::ShowInCanvas => {
            let Some(id) = first else {
                return;
            };
            then.select = Some(vec![id]);
            let sheet = match store
                .get(&Slice::Sheet {
                    layout: basis.layout.id,
                    index: basis.sheet,
                })
                .and_then(|e| e.data.as_ref())
            {
                Some(SliceData::Sheet { sheet, .. }) => Some(sheet),
                _ => None,
            };
            if let Some((side, _bounds)) = sheet.and_then(|s| model::first_placement(s, id)) {
                then.requests.push(Request::UpdateView {
                    doc,
                    change: ViewChange::Show {
                        layout: basis.layout.id,
                        sheet: basis.sheet,
                        side,
                    },
                });
                then.zoom = Some(id);
            } else {
                then.search = Some(id);
            }
        }
        MarksOp::Duplicate => {
            let (requests, made) =
                model::duplicate(doc, basis.layout, &basis.selected, basis.layout_revision);
            then.requests = requests;
            if !made.is_empty() {
                then.select = Some(made);
            }
        }
        MarksOp::Delete => {
            then.requests =
                model::delete(doc, basis.layout.id, &basis.selected, basis.layout_revision);
        }
        MarksOp::ApplySet(id) => {
            then.requests = model::apply_set(doc, &basis.job.mark_sets, id, basis.job_revision);
        }
        MarksOp::UnpackSet(id) => {
            if let Some(set) = basis.assets.set(id).ready() {
                // The sets after it go with it (the order of the output stays). A set that is
                // still loading holds the action back; one the library lacks draws nothing and
                // stays in the job.
                let mut later = Vec::new();
                for next in model::unpacked_with(&basis.job.mark_sets, id) {
                    match basis.assets.set(&next) {
                        Found::Ready(found) => later.push(found),
                        Found::Missing => {}
                        Found::Loading => return,
                    }
                }
                let later: Vec<&MarkSet> = later.iter().collect();
                let layouts: Vec<&Layout> = basis.job.layouts.iter().collect();
                then.requests = model::unpack_set(
                    doc,
                    &layouts,
                    set,
                    &later,
                    &basis.job.mark_sets,
                    basis.job_revision,
                );
            }
        }
        MarksOp::RemoveSet(id) => {
            let name = basis
                .assets
                .set(id)
                .ready()
                .map_or_else(|| id.as_str().to_owned(), |set| set.name.clone());
            then.requests =
                model::remove_set(doc, &basis.job.mark_sets, id, &name, basis.job_revision);
        }
    }
}
