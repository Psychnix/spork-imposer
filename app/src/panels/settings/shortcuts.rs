// SPDX-License-Identifier: GPL-3.0-or-later

//! The group "Keyboard shortcuts" (`shell.md` 8.4): the preset, a search, the table of all
//! commands with their shortcuts, recording a new shortcut, conflicts, resetting, export and
//! import. A change builds the new keymap, hands it to the shell with [`Out::SetKeymap`] and puts
//! `{ file }` (or the preset) into the settings.

use std::collections::HashMap;

use egui::scroll_area::ScrollBarVisibility;
use egui::{
    Button, Event, EventFilter, Key, Label, Rect, RichText, Role, ScrollArea, TextEdit, Ui,
    WidgetInfo, pos2, vec2,
};
use spork_session::Keymap as Setting;

use super::{Cx, Field, cell, table_width};
use crate::commands::keymap::{Chord, Keymap, Preset, reserved};
use crate::commands::palette::fold;
use crate::commands::registry;
use crate::design::{self, size, space};
use crate::inspector::fields::{Row, Segment, Segmented};
use crate::shell::chrome::{KEYMAP_FILE, Out, claim_all_keys};

/// The width of the column with the menu.
const MENU: f32 = 110.0;
/// The width of the column with the shortcut.
const CHORD: f32 = 170.0;
/// The width of the column with "Reset".
const RESET: f32 = 64.0;
/// The most height the table takes before it scrolls.
const HEIGHT: f32 = 420.0;

/// What the section keeps between frames.
#[derive(Clone, Debug, Default)]
pub(super) struct State {
    /// The search over the commands.
    search: String,
    /// The command whose shortcut is being recorded.
    capture: Option<String>,
    /// Whether the section was drawn in this frame; the page clears it for the next one.
    seen: bool,
    /// A recorded shortcut that another command has.
    conflict: Option<Conflict>,
    /// A recorded shortcut the system keeps, with the command it was meant for.
    refused: Option<(String, Chord)>,
    /// The path of the file for export and import.
    path: String,
    /// What the last export or import said.
    note: Option<Note>,
}

impl State {
    /// The end of a frame of the page: a recording does not outlive the table, whose keys are only
    /// its own while it shows.
    pub(super) fn frame_done(&mut self) {
        if !std::mem::take(&mut self.seen) {
            self.capture = None;
        }
    }
}

#[derive(Clone, Debug)]
struct Conflict {
    call: String,
    chord: Chord,
    other: String,
}

#[derive(Clone, Debug)]
struct Note {
    /// The Fluent message.
    key: &'static str,
    /// Its argument: the path or the error.
    arg: String,
    /// What was left aside, one line each.
    lines: Vec<String>,
}

/// What the user chose in a frame.
enum Edit {
    Preset(Preset),
    /// A recorded shortcut, replacing the shortcuts of the command.
    Set(String, Chord),
    /// The command has no shortcut any more.
    Clear(String),
    /// The recorded shortcut goes to the command and leaves the one that had it.
    Replace {
        call: String,
        chord: Chord,
        other: String,
    },
    Reset(String),
    ResetAll,
    Export,
    Import,
}

/// A row of the table.
struct Entry {
    /// The text of the call: `id` or `id?{json}`.
    call: String,
    menu: String,
    title: String,
    /// No command has this id (a keymap file from a newer version).
    unknown: bool,
}

pub(super) fn show(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if !cx.wants(Field::Keymap) {
        return;
    }
    let mut st = std::mem::take(&mut cx.sections.shortcuts);
    st.seen = true;
    let mut edit = None;
    preset(ui, cx, &mut edit);
    ui.add_space(space::S2);
    search(ui, cx, &mut st);
    ui.add_space(space::S1);
    table(ui, cx, &mut st, &mut edit);
    ui.add_space(space::S2);
    footer(ui, cx, &mut st, &mut edit);
    if let Some(edit) = edit {
        apply(cx, &mut st, edit);
    }
    if st.capture.is_some() {
        // The shell leaves every key to the field that records.
        claim_all_keys(ui.ctx());
    }
    cx.sections.shortcuts = st;
}

/// The preset and what is own.
fn preset(ui: &mut Ui, cx: &Cx<'_, '_>, edit: &mut Option<Edit>) {
    let texts = cx.env.texts;
    let t = cx.env.t;
    let labels = [
        texts.get("settings-keymap-standard"),
        texts.get("settings-keymap-no-single-keys"),
    ];
    let segments = labels.each_ref().map(|label| Segment { label, icon: None });
    let selected = match cx.settings.keymap {
        Setting::Standard => Some(0),
        Setting::NoSingleKeys => Some(1),
        Setting::File(_) => None,
    };
    let label = texts.get("settings-keymap-preset");
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    if let Some(i) =
        Segmented::new("settings-keymap-preset", &segments, selected).show(ui, &cx.ctx, &spec)
    {
        *edit = Some(Edit::Preset([Preset::Standard, Preset::NoSingleKeys][i]));
    }
    let hint = if let Setting::File(name) = &cx.settings.keymap {
        texts.fmt("settings-keymap-own", &[("file", name)])
    } else {
        texts.get("settings-keymap-preset-hint")
    };
    ui.label(RichText::new(hint).size(size::SM).color(t.text_secondary));
}

fn search(ui: &mut Ui, cx: &Cx<'_, '_>, st: &mut State) {
    let texts = cx.env.texts;
    ui.horizontal(|ui| {
        let label = ui.label(RichText::new(texts.get("settings-shortcut-search")).size(size::SM));
        let response = ui.add(
            TextEdit::singleline(&mut st.search)
                .desired_width(240.0)
                .hint_text(texts.get("settings-search-hint")),
        );
        response.labelled_by(label.id);
    });
}

/// The rows of the table: the commands of the registry that a menu or a shortcut shows, then
/// the calls with arguments and the ids that no command has.
fn entries(cx: &Cx<'_, '_>) -> Vec<Entry> {
    let texts = cx.env.texts;
    let keymap = cx.env.keymap;
    let mut out = Vec::new();
    for spec in registry::all() {
        if spec.alias_of.is_some() || (spec.hidden && keymap.chords(spec.id).is_empty()) {
            continue;
        }
        out.push(Entry {
            call: spec.id.to_owned(),
            menu: texts.get(spec.group.title_key()),
            title: texts.get(&spec.title_key()),
            unknown: false,
        });
    }
    for (call, _) in keymap.calls() {
        if out.iter().any(|e| e.call == call) {
            continue;
        }
        let (id, args) = call
            .split_once('?')
            .map_or((call, ""), |(id, args)| (id, args));
        match registry::get(id) {
            Some(spec) => out.push(Entry {
                call: call.to_owned(),
                menu: texts.get(spec.group.title_key()),
                title: if args.is_empty() {
                    texts.get(&spec.title_key())
                } else {
                    format!("{} ({args})", texts.get(&spec.title_key()))
                },
                unknown: false,
            }),
            None => out.push(Entry {
                call: call.to_owned(),
                menu: texts.get("settings-shortcut-unknown"),
                title: call.to_owned(),
                unknown: true,
            }),
        }
    }
    out
}

/// The shortcuts of a command as text.
fn chords_text(cx: &Cx<'_, '_>, call: &str) -> String {
    let texts = cx.env.texts;
    let list = cx.env.keymap.chords(call);
    if list.is_empty() {
        texts.get("settings-shortcut-none")
    } else {
        list.iter()
            .map(|c| c.display(cx.env.os, texts))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn table(ui: &mut Ui, cx: &mut Cx<'_, '_>, st: &mut State, edit: &mut Option<Edit>) {
    let texts = cx.env.texts;
    let t = cx.env.t;
    let query = fold(st.search.trim());
    let all = entries(cx);
    let shown: Vec<&Entry> = all
        .iter()
        .filter(|e| {
            query.is_empty()
                || fold(&e.title).contains(&query)
                || fold(&e.menu).contains(&query)
                || fold(&e.call).contains(&query)
                || fold(&chords_text(cx, &e.call)).contains(&query)
        })
        .collect();
    if shown.is_empty() {
        ui.label(RichText::new(texts.get("settings-shortcut-no-hit")).color(t.text_secondary));
        return;
    }
    let titles: HashMap<&str, &str> = all
        .iter()
        .map(|e| (e.call.as_str(), e.title.as_str()))
        .collect();
    // The commands that share a shortcut with another one, as a file or an import can make them.
    let mut shared: HashMap<String, Vec<String>> = HashMap::new();
    for conflict in cx.env.keymap.conflicts() {
        for call in &conflict.calls {
            let others = conflict.calls.iter().filter(|c| *c != call).cloned();
            shared.entry(call.clone()).or_default().extend(others);
        }
    }
    let gap = ui.spacing().item_spacing.x;
    let middle = (table_width(ui) - MENU - CHORD - RESET - 3.0 * gap).max(60.0);
    let head = |text: String| RichText::new(text).size(size::SM).color(t.text_secondary);
    ui.horizontal(|ui| {
        cell(ui, MENU, 0.0, |ui| {
            ui.label(head(texts.get("settings-shortcut-menu")));
        });
        cell(ui, middle, 0.0, |ui| {
            ui.label(head(texts.get("settings-shortcut-command")));
        });
        cell(ui, CHORD, 0.0, |ui| {
            ui.label(head(texts.get("settings-shortcut-keys")));
        });
    });
    let line = design::row_height(design::current_appearance(ui.ctx()).density);
    ScrollArea::vertical()
        .id_salt("settings-shortcut-rows")
        .max_height(HEIGHT)
        .auto_shrink([false, true])
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysVisible)
        .show(ui, |ui| {
            for entry in shown {
                let others = shared
                    .get(&entry.call)
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                ui.push_id(&entry.call, |ui| {
                    one(ui, cx, st, edit, entry, line, others, &titles);
                });
            }
        });
}

/// A row, and under it the message that belongs to it.
#[allow(clippy::too_many_arguments)]
fn one(
    ui: &mut Ui,
    cx: &Cx<'_, '_>,
    st: &mut State,
    edit: &mut Option<Edit>,
    entry: &Entry,
    line: f32,
    shared: &[String],
    titles: &HashMap<&str, &str>,
) {
    let texts = cx.env.texts;
    let t = cx.env.t;
    let os = cx.env.os;
    let call = entry.call.as_str();
    let conflict = st.conflict.clone().filter(|c| c.call == call);
    let refused = st
        .refused
        .as_ref()
        .filter(|(c, _)| c == call)
        .map(|(_, chord)| *chord);
    let extra = conflict.is_some() || refused.is_some() || !shared.is_empty();
    let capturing = st.capture.as_deref() == Some(call);
    // A row that is off screen takes its room and draws nothing.
    let room = Rect::from_min_size(
        pos2(ui.min_rect().left(), ui.cursor().top()),
        vec2(ui.available_width(), line),
    );
    if !extra && !capturing && !ui.is_rect_visible(room) {
        ui.allocate_space(room.size());
        return;
    }
    let chords = chords_text(cx, call);
    let own = cx.env.keymap.chords(call) != Keymap::preset(cx.env.keymap.base(), os).chords(call);
    let gap = ui.spacing().item_spacing.x;
    let middle = (ui.available_width() - MENU - CHORD - RESET - 3.0 * gap).max(60.0);
    ui.horizontal(|ui| {
        cell(ui, MENU, line, |ui| {
            ui.add(Label::new(RichText::new(&entry.menu).color(t.text_secondary)).truncate());
        });
        cell(ui, middle, line, |ui| {
            ui.add(Label::new(RichText::new(&entry.title)).truncate());
        });
        let shown = if capturing {
            texts.get("settings-shortcut-press")
        } else {
            chords.clone()
        };
        cell(ui, CHORD, line, |ui| {
            let button = Button::selectable(capturing, shown.clone()).min_size(vec2(CHORD, line));
            let response = ui.add_sized([CHORD, line], button);
            let name = texts.fmt(
                "settings-shortcut-cell",
                &[("command", &entry.title), ("keys", &shown)],
            );
            response.widget_info(|| WidgetInfo::selected(Role::Button, true, capturing, &name));
            // While recording, the keys are the shortcut: Enter and Space also activate a focused
            // button, and that must not start the recording again instead of being recorded.
            if capturing {
                record(ui, cx, st, edit, call, &response);
            } else if response.clicked() {
                st.capture = Some(call.to_owned());
                st.conflict = None;
                st.refused = None;
                // The cell owns the keyboard while it records: whatever is used next takes it away.
                response.request_focus();
            }
        });
        cell(ui, RESET, line, |ui| {
            if own || entry.unknown {
                let reset = ui.add_sized(
                    [RESET, line],
                    Button::new(RichText::new(texts.get("settings-shortcut-reset")).size(size::SM)),
                );
                let name = texts.fmt("settings-shortcut-reset-of", &[("command", &entry.title)]);
                reset.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
                if reset.clicked() {
                    *edit = Some(Edit::Reset(call.to_owned()));
                }
            }
        });
    });
    if let Some(conflict) = conflict {
        let other = titles
            .get(conflict.other.as_str())
            .copied()
            .unwrap_or(&conflict.other);
        message(
            ui,
            cx,
            &texts.fmt("settings-shortcut-conflict", &[("command", other)]),
            true,
        );
        ui.horizontal(|ui| {
            ui.add_space(MENU);
            if ui.button(texts.get("settings-shortcut-replace")).clicked() {
                *edit = Some(Edit::Replace {
                    call: conflict.call.clone(),
                    chord: conflict.chord,
                    other: conflict.other.clone(),
                });
            }
            if ui.button(texts.get("settings-shortcut-cancel")).clicked() {
                st.conflict = None;
            }
        });
    }
    if let Some(chord) = refused {
        let keys = chord.display(os, texts);
        message(
            ui,
            cx,
            &texts.fmt("settings-shortcut-reserved", &[("keys", &keys)]),
            true,
        );
    }
    if !shared.is_empty() && st.conflict.is_none() {
        let names: Vec<&str> = shared
            .iter()
            .map(|c| titles.get(c.as_str()).copied().unwrap_or(c.as_str()))
            .collect();
        message(
            ui,
            cx,
            &texts.fmt(
                "settings-shortcut-shared",
                &[("commands", &names.join(", "))],
            ),
            false,
        );
    }
}

/// A line under a row, indented to the title.
fn message(ui: &mut Ui, cx: &Cx<'_, '_>, text: &str, warn: bool) {
    let t = cx.env.t;
    ui.horizontal(|ui| {
        ui.add_space(MENU);
        let colour = if warn { t.warning } else { t.text_secondary };
        ui.label(RichText::new(text).size(size::SM).color(colour));
    });
}

/// Reads the key press that records the shortcut.
fn record(
    ui: &mut Ui,
    cx: &Cx<'_, '_>,
    st: &mut State,
    edit: &mut Option<Edit>,
    call: &str,
    response: &egui::Response,
) {
    let os = cx.env.os;
    if !response.has_focus() {
        // Somewhere else was used, or the cell was not drawn for a frame.
        st.capture = None;
        ui.ctx().request_repaint();
        return;
    }
    // Tab, the arrows and Esc are shortcuts too: the field keeps them.
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            response.id,
            EventFilter {
                tab: true,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
            },
        );
    });
    let press = ui.input(|i| {
        i.events.iter().find_map(|e| match e {
            Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } => Some((*key, *modifiers)),
            _ => None,
        })
    });
    let Some((key, modifiers)) = press else {
        return;
    };
    ui.input_mut(|i| {
        i.events
            .retain(|e| !matches!(e, Event::Key { .. } | Event::Text(_)));
    });
    if key == Key::Escape && modifiers.is_none() {
        st.capture = None;
    } else if key == Key::Backspace && modifiers.is_none() {
        st.capture = None;
        *edit = Some(Edit::Clear(call.to_owned()));
    } else if let Some(chord) = Chord::from_press(os, &modifiers, key) {
        st.capture = None;
        if reserved(os).contains(&chord.norm(os)) {
            st.refused = Some((call.to_owned(), chord));
        } else if let Some(other) = cx.env.keymap.conflict(chord, call) {
            st.conflict = Some(Conflict {
                call: call.to_owned(),
                chord,
                other: other.to_owned(),
            });
        } else {
            *edit = Some(Edit::Set(call.to_owned(), chord));
        }
    }
    if st.capture.is_none() {
        // The shell keeps the keys of a field that has the keyboard: the new shortcut would not
        // work while the cell holds on to it.
        response.surrender_focus();
    }
}

/// "Reset all", export and import.
fn footer(ui: &mut Ui, cx: &Cx<'_, '_>, st: &mut State, edit: &mut Option<Edit>) {
    let texts = cx.env.texts;
    let t = cx.env.t;
    if ui
        .button(texts.get("settings-shortcut-reset-all"))
        .on_hover_text(texts.get("settings-shortcut-reset-all-hint"))
        .clicked()
    {
        *edit = Some(Edit::ResetAll);
    }
    ui.add_space(space::S2);
    ui.horizontal(|ui| {
        let label = ui.label(RichText::new(texts.get("settings-shortcut-file")).size(size::SM));
        let response = ui.add(
            TextEdit::singleline(&mut st.path)
                .desired_width(280.0)
                .hint_text(texts.get("settings-shortcut-file-hint")),
        );
        response.labelled_by(label.id);
        let has_path = !st.path.trim().is_empty();
        let export = ui.add_enabled(has_path, Button::new(texts.get("settings-shortcut-export")));
        if export.clicked() {
            *edit = Some(Edit::Export);
        }
        let import = ui.add_enabled(has_path, Button::new(texts.get("settings-shortcut-import")));
        if import.clicked() {
            *edit = Some(Edit::Import);
        }
    });
    if let Some(note) = &st.note {
        let text = texts.fmt(note.key, &[("path", &note.arg), ("error", &note.arg)]);
        ui.label(RichText::new(text).size(size::SM).color(t.text_secondary));
        for line in &note.lines {
            ui.label(RichText::new(line).size(size::SM).color(t.text_secondary));
        }
    }
}

/// Carries out what was chosen: builds the keymap and hands it over.
fn apply(cx: &mut Cx<'_, '_>, st: &mut State, edit: Edit) {
    let os = cx.env.os;
    st.conflict = None;
    st.refused = None;
    let mut keymap = cx.env.keymap.clone();
    match edit {
        Edit::Preset(preset) => keymap = Keymap::preset(preset, os),
        Edit::Set(call, chord) => {
            let _ = keymap.set(&call, vec![chord]);
        }
        Edit::Clear(call) => {
            let _ = keymap.set(&call, Vec::new());
        }
        Edit::Replace { call, chord, other } => {
            let kept: Vec<Chord> = keymap
                .chords(&other)
                .iter()
                .copied()
                .filter(|c| !c.overlaps(chord, os))
                .collect();
            let _ = keymap.set(&other, kept);
            let _ = keymap.set(&call, vec![chord]);
        }
        Edit::Reset(call) => keymap.reset(&call),
        Edit::ResetAll => keymap.reset_all(),
        Edit::Export => {
            st.note = Some(export(&keymap, st.path.trim()));
            return;
        }
        Edit::Import => {
            let (note, imported) = import(st.path.trim(), os);
            st.note = Some(note);
            match imported {
                Some(imported) => keymap = imported,
                None => return,
            }
        }
    }
    install(cx, keymap);
}

/// Writes the keymap file to `path`.
fn export(keymap: &Keymap, path: &str) -> Note {
    match std::fs::write(path, keymap.to_file()) {
        Ok(()) => Note {
            key: "settings-shortcut-exported",
            arg: path.to_owned(),
            lines: Vec::new(),
        },
        Err(error) => Note {
            key: "settings-shortcut-export-failed",
            arg: error.to_string(),
            lines: Vec::new(),
        },
    }
}

/// Reads the keymap file at `path`: the keymap, and what was left aside.
fn import(path: &str, os: crate::commands::keymap::Os) -> (Note, Option<Keymap>) {
    let read = std::fs::read_to_string(path)
        .map_err(|e| e.to_string())
        .and_then(|text| Keymap::from_file(&text, os));
    match read {
        Ok((keymap, report)) => {
            let mut lines: Vec<String> = report.skipped.iter().map(|s| format!("× {s}")).collect();
            lines.extend(report.unknown.iter().map(|u| format!("? {u}")));
            let note = Note {
                key: "settings-shortcut-imported",
                arg: path.to_owned(),
                lines,
            };
            (note, Some(keymap))
        }
        Err(error) => (
            Note {
                key: "settings-shortcut-import-failed",
                arg: error,
                lines: Vec::new(),
            },
            None,
        ),
    }
}

/// Uses `keymap`: a keymap like its preset is the preset in the settings, any other one is the
/// file `keymap.json`.
fn install(cx: &mut Cx<'_, '_>, keymap: Keymap) {
    let base = keymap.base();
    let plain = keymap == Keymap::preset(base, cx.env.os);
    cx.settings.keymap = match (plain, base) {
        (true, Preset::Standard) => Setting::Standard,
        (true, Preset::NoSingleKeys) => Setting::NoSingleKeys,
        (false, _) => Setting::File(KEYMAP_FILE.to_owned()),
    };
    cx.out.push(Out::SetKeymap {
        keymap: Box::new(keymap),
        file: !plain,
    });
}
