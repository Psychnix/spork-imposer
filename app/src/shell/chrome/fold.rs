// SPDX-License-Identifier: GPL-3.0-or-later

//! The actions of the panel "Falzschema-Editor" that the shell runs
//! (`docs/specs/ui/panels-domain.md` 4.6).

use egui::Context;

use super::Shell;
use crate::commands::dispatch::FoldOp;
use crate::panels::{PanelId, fold_editor};

impl Shell {
    /// An action of the panel "Falzschema-Editor": the panel is shown and runs it on its shown
    /// scheme the next time it is drawn.
    pub(super) fn fold_op(&mut self, ctx: &Context, op: FoldOp) {
        match op {
            FoldOp::Show => self.show_panel(ctx, PanelId::FoldEditor),
            FoldOp::Panel(op) => {
                if let Some(doc) = self.active {
                    fold_editor::request(ctx, doc, op);
                }
                self.show_panel(ctx, PanelId::FoldEditor);
            }
            FoldOp::Show3d => self.show_panel(ctx, PanelId::Fold3d),
        }
    }
}
