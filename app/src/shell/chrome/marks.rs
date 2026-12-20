// SPDX-License-Identifier: GPL-3.0-or-later

//! What the actions of the panel "Marken" need the state of the app for (`docs/specs/ui/
//! panels-domain.md` 2.4.3): the marks of the layout, the sets of the job and the assets. The
//! commands of the registry end here (`panel.marks.*`, `marks.stacking.*`, `marks.apply_set`);
//! what they send is worked out by `panels::marks::model`.

use egui::Context;
use spork_model::layout::Layout;
use spork_model::library::MarkSet;
use spork_model::marks::MarkDefRef;
use spork_model::{Job, MarkId};
use spork_session::{Request, SelectMode, SelectionItem, Slice, SliceData, ViewChange};

use super::Shell;
use crate::canvas::window::{Change, Zoom};
use crate::commands::dispatch::{Effect, MarksOp};
use crate::panels::PanelId;
use crate::panels::marks::model::{self, Assets, Found, Group, StateAssets};

/// The part of the state an action of the panel works on.
struct Basis<'a> {
    doc: spork_session::DocId,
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
        let mut then = Then::default();
        plan(&basis, store, op, &mut then);
        let selection = then.select.clone();
        let zoom = then.zoom;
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
            // The mark itself: the selection above reaches the window only with the session's
            // answer, later than the next frame.
            self.effect(ctx, Effect::Canvas(Change::Zoom(Zoom::Mark(id))));
        }
        if let Some(kind) = form {
            crate::panels::marks::open_form(ctx, doc, kind);
            self.show_panel(ctx, PanelId::Marks);
        }
    }
}

/// What an action makes of the state.
#[derive(Default)]
struct Then {
    requests: Vec<Request>,
    /// The marks the selection becomes.
    select: Option<Vec<MarkId>>,
    /// The canvas zooms to this mark.
    zoom: Option<MarkId>,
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
