// SPDX-License-Identifier: GPL-3.0-or-later

//! The group "Library" (`docs/specs/ui/files.md` 12): the team folders with their order and
//! write protection, the user's folder and the files that could not be loaded.

use std::path::{Path, PathBuf};

use egui::{Button, EventFilter, Id, Key, Label, Modifiers, Response, RichText, Ui, UiBuilder};
use spork_session::{LibraryLayer, TeamLibrary, TeamLibraryStatus};

use super::{Cx, Field};
use crate::design::{size, space};
use crate::shell::chrome::{Out, claim_key};

/// What a row of the table asks for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    Up,
    Down,
    Remove,
}

pub(super) fn show(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if !cx.wants(Field::Library) {
        return;
    }
    // Ask again when the section appears: a folder may have become reachable or not.
    let pass = ui.ctx().cumulative_pass_nr();
    let appeared = cx.sections.library_pass.is_none_or(|last| pass > last + 1);
    cx.sections.library_pass = Some(pass);
    if appeared || cx.env.state.library_folders.is_none() {
        cx.out.push(Out::LibraryFolders { again: appeared });
    }
    teams(ui, cx);
    ui.add_space(space::S2);
    if ui
        .button(cx.env.texts.get("settings-library-add"))
        .clicked()
    {
        cx.out.push(Out::PickTeamFolder);
    }
    ui.add_space(space::S3);
    user(ui, cx);
    problems(ui, cx);
}

fn heading(ui: &mut Ui, cx: &Cx<'_, '_>, key: &str) {
    ui.label(
        RichText::new(cx.env.texts.get(key))
            .size(size::SM)
            .color(cx.env.t.text_secondary),
    );
}

/// The team folders, lowest first.
fn teams(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    heading(ui, cx, "settings-library-folders");
    if cx.settings.team_libraries.is_empty() {
        ui.label(cx.env.texts.get("settings-library-none"));
        return;
    }
    let status: Vec<TeamLibraryStatus> = cx
        .env
        .state
        .library_folders
        .as_ref()
        .map(|f| f.teams.clone())
        .unwrap_or_default();
    let count = cx.settings.team_libraries.len();
    let mut change = None;
    for (index, dir) in cx.settings.team_libraries.iter_mut().enumerate() {
        let found = status.iter().find(|s| s.path == dir.path);
        // The ids follow the folder, so the focus stays on it when it moves.
        let id = Id::unique(("settings-team-folder", &dir.path));
        ui.scope_builder(UiBuilder::new().scope_id(id), |ui| {
            if let Some(asked) = row(ui, cx.env, dir, found, index, count) {
                change = Some((index, asked));
            }
        });
    }
    let list: &mut Vec<TeamLibrary> = &mut cx.settings.team_libraries;
    match change {
        Some((i, Change::Up)) if i > 0 => list.swap(i, i - 1),
        Some((i, Change::Down)) if i + 1 < list.len() => list.swap(i, i + 1),
        Some((i, Change::Remove)) => {
            list.remove(i);
        }
        _ => {}
    }
}

fn row(
    ui: &mut Ui,
    env: &crate::shell::chrome::Env<'_>,
    dir: &mut TeamLibrary,
    status: Option<&TeamLibraryStatus>,
    index: usize,
    count: usize,
) -> Option<Change> {
    let texts = env.texts;
    let mut change = None;
    let mut widgets: Vec<Response> = Vec::new();
    ui.add(Label::new(dir.path.as_str()).truncate());
    ui.horizontal_wrapped(|ui| {
        widgets.push(ui.checkbox(&mut dir.read_only, texts.get("settings-library-read-only")));
        match status {
            None => {
                ui.label(texts.get("settings-library-reading"));
            }
            Some(s) if !s.reachable => {
                ui.colored_label(env.t.warning, texts.get("settings-library-unreachable"));
            }
            Some(s) => {
                let n = s.assets.to_string();
                ui.label(texts.fmt("settings-library-count", &[("n", &n)]));
            }
        }
        for (key, asked, enabled) in [
            ("settings-library-up", Change::Up, index > 0),
            ("settings-library-down", Change::Down, index + 1 < count),
            ("settings-library-remove", Change::Remove, true),
        ] {
            let button = ui.add_enabled(enabled, Button::new(texts.get(key)));
            if button.clicked() {
                change = Some(asked);
            }
            widgets.push(button);
        }
    });
    ui.add_space(space::S1);
    let Some(focused) = widgets.iter().find(|w| w.has_focus()).map(|w| w.id) else {
        return change;
    };
    keep_arrows(ui, focused);
    for (key, asked) in [(Key::ArrowUp, Change::Up), (Key::ArrowDown, Change::Down)] {
        claim_key(ui.ctx(), key);
        if ui.input_mut(|i| i.consume_key(Modifiers::ALT, key)) {
            change = Some(asked);
        }
    }
    change
}

/// The arrow keys stay with the row (`Alt` and an arrow move it, not the focus).
fn keep_arrows(ui: &Ui, id: Id) {
    let filter = EventFilter {
        vertical_arrows: true,
        ..EventFilter::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
}

/// The user's folder and how much it holds.
fn user(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let Some(user) = cx
        .env
        .state
        .library_folders
        .as_ref()
        .and_then(|f| f.user.as_ref())
    else {
        return;
    };
    let n = user.assets.to_string();
    let count = cx.env.texts.fmt("settings-library-count", &[("n", &n)]);
    heading(ui, cx, "settings-library-user");
    ui.add(Label::new(user.path.as_str()).truncate());
    ui.horizontal(|ui| {
        ui.label(count);
        if ui
            .button(cx.env.texts.get("settings-library-reveal-user"))
            .clicked()
        {
            cx.out.push(Out::Reveal(user.path.clone()));
        }
    });
}

/// The files that could not be loaded.
fn problems(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let Some(folders) = cx.env.state.library_folders.as_ref() else {
        return;
    };
    if folders.problems.is_empty() {
        return;
    }
    ui.add_space(space::S3);
    heading(ui, cx, "settings-library-problems");
    for (i, problem) in folders.problems.iter().enumerate() {
        let root: Option<&str> = match problem.layer {
            LibraryLayer::Team(n) => folders.teams.get(n).map(|t| t.path.as_str()),
            LibraryLayer::User => folders.user.as_ref().map(|u| u.path.as_str()),
            LibraryLayer::Builtin => None,
        };
        let file = root.map(|root| join(root, &problem.file));
        let shown = file
            .as_ref()
            .map_or_else(|| problem.file.clone(), |f| f.display().to_string());
        ui.push_id(("library-problem", i), |ui| {
            ui.add(Label::new(shown).truncate());
            ui.label(RichText::new(&problem.message).size(size::SM));
            if let Some(file) = file
                && ui
                    .button(cx.env.texts.get("settings-library-reveal"))
                    .clicked()
            {
                cx.out.push(Out::Reveal(file.display().to_string()));
            }
            ui.add_space(space::S1);
        });
    }
}

/// `file` (with `/`) below `root`; `root` itself when the file is empty.
fn join(root: &str, file: &str) -> PathBuf {
    let mut path = Path::new(root).to_path_buf();
    for part in file.split('/').filter(|p| !p.is_empty()) {
        path.push(part);
    }
    path
}
