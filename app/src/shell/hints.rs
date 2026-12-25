// SPDX-License-Identifier: GPL-3.0-or-later

//! The hint bars at the top of a document (`files.md` 3.1, 4, 6 and 14): the state of the
//! document that needs the user's attention, each with its actions. None of them is modal.

use egui::{Role, Ui};
use spork_model::common::SourceId;
use spork_session::{DocId, LockInfo};

use super::chrome::{Env, Out};
use crate::design::tokens::space;

/// What a bar is about. A closed bar stays closed until the same key would no longer be made.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum BarKey {
    /// The file was converted from an older format.
    Migrated,
    /// The document is read-only.
    ReadOnly,
    /// The file was changed by another program since it was read.
    ChangedOnDisk,
    /// Files of these sources are missing.
    Missing(Vec<SourceId>),
    /// The file of a source was changed; the size and time of that change.
    Changed(SourceId, Option<u64>, Option<i64>),
    /// The package the document came from brought presets.
    Pack,
}

/// How a changed number of pages is taken over (`files.md` 6.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageChoice {
    /// The new pages are added behind those of the source.
    Append,
    /// The pages that are gone become blank.
    Blank,
    /// The pages that are gone are removed.
    Remove,
    /// Nothing is changed.
    Keep,
}

/// What a bar, the sources panel or a list of files asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HintOp {
    /// Ask for the new file of a source with the system dialog.
    Relink(SourceId),
    /// Ask for a folder and look for the missing files in it.
    Search,
    /// Read the changed file of a source again.
    Reload(SourceId),
    /// Close a bar.
    Close(BarKey),
    /// Save under another name.
    SaveAs,
    /// Overwrite the file that changed (asks first).
    Overwrite,
    /// Leave the file that changed as it is.
    LeaveOnDisk,
    /// Take the presets of the package into the user library.
    ImportPresets,
    /// Take over a changed number of pages.
    Pages(SourceId, PageChoice),
}

/// A button of a bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    /// Fluent id of its text.
    pub label: &'static str,
    /// What it does.
    pub op: HintOp,
}

/// One bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bar {
    /// What it is about.
    pub key: BarKey,
    /// The text.
    pub text: String,
    /// The buttons.
    pub actions: Vec<Action>,
}

/// Who works on a job that was opened read-only because it is in use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    /// User name.
    pub user: String,
    /// Computer name.
    pub host: String,
}

impl From<&LockInfo> for Holder {
    fn from(info: &LockInfo) -> Self {
        Self {
            user: info.user.clone(),
            host: info.host.clone(),
        }
    }
}

/// A source whose new file has another number of pages; the sources panel asks what to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageDecision {
    /// Document.
    pub doc: DocId,
    /// Source.
    pub source: SourceId,
    /// Name of its new file.
    pub name: String,
    /// Pages before.
    pub old: u32,
    /// Pages now.
    pub new: u32,
}

/// Draws the bars of the document `doc`.
pub fn show(ui: &mut Ui, env: &Env<'_>, doc: DocId, bars: &[Bar], out: &mut Vec<Out>) {
    let region = env.texts.get("ui-hint-region");
    ui.scope(|ui| {
        ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
            node.set_role(Role::Region);
            node.set_label(region);
        });
        for bar in bars {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(space::S2);
                ui.label(&bar.text);
                for action in &bar.actions {
                    if ui.button(env.texts.get(action.label)).clicked() {
                        out.push(Out::Hint(doc, action.op.clone()));
                    }
                }
                let close = env.texts.get("ui-hint-close");
                let button = ui.button("✕").on_hover_text(&close);
                button.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, &close));
                if button.clicked() {
                    out.push(Out::Hint(doc, HintOp::Close(bar.key.clone())));
                }
            });
        }
    });
}
