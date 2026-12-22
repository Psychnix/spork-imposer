// SPDX-License-Identifier: GPL-3.0-or-later

//! What the actions of the panel "Variable Daten" need the state of the app for
//! (`docs/specs/ui/panels-domain.md` 3.4): the system dialog for the table, reading the data
//! again after a change of the source, and the text mark of a field.

use egui::Context;
use spork_session::{DocId, Request, TaskSpec};

use super::Shell;
use crate::commands::dispatch::DataOp;
use crate::panels::PanelId;
use crate::panels::variable_data::{self, Tab, model};

impl Shell {
    /// An action of the panel "Variable Daten".
    pub(super) fn data_op(&mut self, ctx: &Context, op: DataOp) {
        let Some(doc) = self.active else {
            return;
        };
        match op {
            DataOp::Pick => {
                variable_data::show_tab(ctx, doc, Tab::Source);
                self.show_panel(ctx, PanelId::VariableData);
                self.pick_data_file(ctx, doc);
            }
            DataOp::Show(tab) => {
                variable_data::show_tab(ctx, doc, tab);
                self.show_panel(ctx, PanelId::VariableData);
            }
            DataOp::Reload => {
                self.connection.start_task(TaskSpec::OpenData { doc });
            }
            DataOp::AddTextMark(field) => self.add_text_mark(doc, field),
        }
    }

    /// Changes the data source (`set_property`) and reads the table again once the session
    /// accepted the change: the records the panel shows are those of the new state.
    pub(super) fn set_data(&mut self, doc: DocId, request: Request) {
        self.connection
            .request(request, move |state, result| match result {
                Ok(_) => {
                    let spec = TaskSpec::OpenData { doc };
                    if !state.queued_tasks.contains(&spec) {
                        state.queued_tasks.push(spec);
                    }
                }
                Err(error) => state.report(error),
            });
    }

    /// `panel.variable_data.add_text_mark`: a text `{data.<Feld>}` in the middle of each slot of
    /// the active layout, once per slot. Without a field the first one of the table is used.
    fn add_text_mark(&mut self, doc: DocId, field: Option<String>) {
        let state = self.connection.state();
        let Some(layout) = state.view(doc).and_then(|view| view.active_layout) else {
            return;
        };
        let field = field.or_else(|| {
            let store = state.store_of(doc)?;
            model::page_in(store, 0)?.fields.first().cloned()
        });
        let Some(def) = field.as_deref().and_then(model::text_mark) else {
            return;
        };
        let requests = crate::panels::marks::model::add(doc, layout, vec![def]);
        self.send_requests(requests);
    }
}
