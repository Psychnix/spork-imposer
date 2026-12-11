// SPDX-License-Identifier: GPL-3.0-or-later

//! The group "Workspaces" (`shell.md` 4.3): the list of all workspaces with moving, renaming,
//! copying, deleting (with "Undo" in a toast), hiding the standard ones, export and import. The
//! page only asks; the shell changes the workspaces and tells the result in a toast.

use egui::{Button, Key, Label, RichText, Role, TextEdit, Ui, WidgetInfo, vec2};

use super::{Cx, Field, cell};
use crate::design::icons::Icon;
use crate::design::{self, size, space};
use crate::shell::chrome::{Out, WorkspaceOp};
use crate::shell::widgets::{self, Look};
use crate::workspaces::START;
use crate::workspaces::store::Listed;

/// The width of the buttons of a row.
const ACTION: f32 = 104.0;
/// The least width of the title before the buttons go under it.
const TITLE: f32 = 180.0;

/// What the section keeps between frames.
#[derive(Clone, Debug, Default)]
pub(super) struct State {
    /// The workspace being renamed and the text so far.
    rename: Option<(String, String)>,
    /// The path of the file for export and import.
    path: String,
}

pub(super) fn show(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if !cx.wants(Field::Workspaces) {
        return;
    }
    let texts = cx.env.texts;
    let t = cx.env.t;
    let mut st = std::mem::take(&mut cx.sections.workspaces);
    ui.label(RichText::new(texts.get("settings-workspaces-hint")).color(t.text_secondary));
    ui.add_space(space::S2);
    let line = design::row_height(design::current_appearance(ui.ctx()).density);
    let last = cx.env.managed.len().saturating_sub(1);
    for (index, item) in cx.env.managed.iter().enumerate() {
        ui.push_id(&item.id, |ui| {
            one(ui, cx, &mut st, item, index, last, line);
        });
    }
    ui.add_space(space::S2);
    footer(ui, cx, &mut st);
    cx.sections.workspaces = st;
}

/// A row: the title, the arrows and the buttons. When the page is too narrow for all of it on one
/// line, the buttons go under the title.
fn one(
    ui: &mut Ui,
    cx: &mut Cx<'_, '_>,
    st: &mut State,
    item: &Listed,
    index: usize,
    last: usize,
    line: f32,
) {
    let gap = ui.spacing().item_spacing.x;
    let arrows = 2.0 * (line + gap);
    let actions = 4.0 * (ACTION + gap);
    if ui.available_width() < TITLE + arrows + actions {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(line);
                let width = (ui.available_width() - arrows).max(60.0);
                title(ui, cx, st, item, line, width);
                move_arrows(ui, cx, item, index, last, line);
            });
            ui.horizontal(|ui| {
                ui.set_min_height(line);
                action_buttons(ui, cx, st, item, line);
            });
        });
    } else {
        ui.horizontal(|ui| {
            ui.set_min_height(line);
            let width = ui.available_width() - arrows - actions;
            title(ui, cx, st, item, line, width);
            move_arrows(ui, cx, item, index, last, line);
            action_buttons(ui, cx, st, item, line);
        });
    }
}

/// The title of a row, or the field that takes the new name.
fn title(ui: &mut Ui, cx: &mut Cx<'_, '_>, st: &mut State, item: &Listed, line: f32, width: f32) {
    let texts = cx.env.texts;
    let t = cx.env.t;
    if st.rename.as_ref().is_some_and(|(id, _)| *id == item.id) {
        rename(ui, cx, st, item, width);
        return;
    }
    let title = item.title.as_str();
    let shown = if item.hidden {
        format!("{title} ({})", texts.get("settings-workspace-hidden"))
    } else if item.builtin {
        format!("{title} ({})", texts.get("settings-workspace-standard"))
    } else {
        title.to_owned()
    };
    let colour = if item.hidden {
        t.text_secondary
    } else {
        t.text_primary
    };
    cell(ui, width, line, |ui| {
        ui.add(Label::new(RichText::new(shown).color(colour)).truncate());
    });
}

/// The two arrows that move the workspace in the row.
fn move_arrows(
    ui: &mut Ui,
    cx: &mut Cx<'_, '_>,
    item: &Listed,
    index: usize,
    last: usize,
    line: f32,
) {
    let texts = cx.env.texts;
    let side = vec2(line, line);
    let name = |key: &str| texts.fmt(key, &[("name", &item.title)]);
    for (icon, key, enabled, by) in [
        (Icon::ChevronUp, "settings-workspace-up", index > 0, -1),
        (
            Icon::ChevronDown,
            "settings-workspace-down",
            index < last,
            1,
        ),
    ] {
        let response = widgets::icon_button(
            ui,
            side,
            icon,
            &name(key),
            Look {
                enabled,
                ..Look::default()
            },
        );
        if response.clicked() {
            cx.out.push(op(WorkspaceOp::Move {
                id: item.id.clone(),
                by,
            }));
        }
    }
}

/// Rename, duplicate, delete (hide for a standard workspace) and export.
fn action_buttons(ui: &mut Ui, cx: &mut Cx<'_, '_>, st: &mut State, item: &Listed, line: f32) {
    let texts = cx.env.texts;
    let name = |key: &str| texts.fmt(key, &[("name", &item.title)]);
    let button = |ui: &mut Ui, label: &str, name: &str, enabled: bool| {
        let mut clicked = false;
        cell(ui, ACTION, line, |ui| {
            let response = ui.add_enabled(
                enabled,
                Button::new(RichText::new(label).size(size::SM)).min_size(vec2(ACTION, line)),
            );
            response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
            clicked = response.clicked();
        });
        clicked
    };
    if button(
        ui,
        &texts.get("settings-workspace-rename"),
        &name("settings-workspace-rename-of"),
        !item.builtin,
    ) {
        st.rename = Some((item.id.clone(), item.title.clone()));
    }
    if button(
        ui,
        &texts.get("settings-workspace-duplicate"),
        &name("settings-workspace-duplicate-of"),
        true,
    ) {
        cx.out.push(op(WorkspaceOp::Duplicate(item.id.clone())));
    }
    if item.builtin {
        let key = if item.hidden {
            ("settings-workspace-show", "settings-workspace-show-of")
        } else {
            ("settings-workspace-hide", "settings-workspace-hide-of")
        };
        if button(ui, &texts.get(key.0), &name(key.1), item.id != START) {
            cx.out.push(op(WorkspaceOp::Hide {
                id: item.id.clone(),
                hidden: !item.hidden,
            }));
        }
    } else if button(
        ui,
        &texts.get("settings-workspace-delete"),
        &name("settings-workspace-delete-of"),
        true,
    ) {
        cx.out.push(op(WorkspaceOp::Delete(item.id.clone())));
    }
    let has_path = !st.path.trim().is_empty();
    if button(
        ui,
        &texts.get("settings-workspace-export"),
        &name("settings-workspace-export-of"),
        has_path,
    ) {
        cx.out.push(op(WorkspaceOp::Export {
            id: item.id.clone(),
            path: st.path.trim().to_owned(),
        }));
    }
}

/// The field that takes the new name: Enter keeps it, Esc and leaving the field do not.
fn rename(ui: &mut Ui, cx: &mut Cx<'_, '_>, st: &mut State, item: &Listed, width: f32) {
    let texts = cx.env.texts;
    let Some((_, text)) = st.rename.as_mut() else {
        return;
    };
    let label = texts.fmt("settings-workspace-name-of", &[("name", &item.title)]);
    let response = ui.add(TextEdit::singleline(text).desired_width(width));
    response.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, &label));
    if !response.has_focus() && !response.lost_focus() {
        response.request_focus();
    }
    // A one-line field gives up the focus on Enter and on Esc; that is when the key is read.
    let enter = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    if enter {
        let name = text.trim().to_owned();
        st.rename = None;
        if !name.is_empty() && name != item.title {
            cx.out.push(op(WorkspaceOp::Rename {
                id: item.id.clone(),
                name,
            }));
        }
    } else if response.lost_focus() {
        st.rename = None;
    }
}

/// The file for export and the button for import.
fn footer(ui: &mut Ui, cx: &mut Cx<'_, '_>, st: &mut State) {
    let texts = cx.env.texts;
    ui.horizontal(|ui| {
        let label = ui.label(RichText::new(texts.get("settings-workspace-file")).size(size::SM));
        let response = ui.add(
            TextEdit::singleline(&mut st.path)
                .desired_width(280.0)
                .hint_text(texts.get("settings-workspace-file-hint")),
        );
        response.labelled_by(label.id);
        let import = ui.add_enabled(
            !st.path.trim().is_empty(),
            Button::new(texts.get("settings-workspace-import")),
        );
        if import.clicked() {
            cx.out
                .push(op(WorkspaceOp::Import(st.path.trim().to_owned())));
        }
    });
}

fn op(op: WorkspaceOp) -> Out {
    Out::Workspace(op)
}
