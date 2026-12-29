// SPDX-License-Identifier: GPL-3.0-or-later

//! What the panels Hotfolder, Warteschlange and Protokoll share: texts of states, times and
//! inputs, and a table whose rows can be chosen with the mouse and the arrow keys
//! (`hotfolder.md` 12.6).

use egui::{Color32, Id, Key, RichText, Role, Ui, UiBuilder, WidgetInfo};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use spork_automation::Finding;
use spork_automation::journal::{Entry, JobState};
use spork_automation::runtime::FolderState;

use crate::design::icons::{self, Icon};
use crate::design::tokens::{Tokens, size, space};
use crate::texts::Texts;

/// The text key of the state of a job.
#[must_use]
pub fn job_state_key(state: JobState) -> &'static str {
    match state {
        JobState::Waiting => "ui-hotfolder-job-waiting",
        JobState::Running => "ui-hotfolder-job-running",
        JobState::Done => "ui-hotfolder-job-done",
        JobState::Error => "ui-hotfolder-job-error",
    }
}

/// The icon, colour and text key of a row of the log: a finished job whose post action failed
/// stays done but is marked with a warning (`hotfolder.md` 7.3).
#[must_use]
pub fn job_row_mark(entry: &Entry, t: &Tokens) -> (Icon, Color32, &'static str) {
    if entry.state == JobState::Done && entry.actions.iter().any(|a| !a.ok) {
        (Icon::Warning, t.warning, "ui-hotfolder-job-action-failed")
    } else {
        let (icon, colour) = job_state_mark(entry.state, t);
        (icon, colour, job_state_key(entry.state))
    }
}

/// The icon and colour of the state of a job: a state is never shown by colour alone.
#[must_use]
pub fn job_state_mark(state: JobState, t: &Tokens) -> (Icon, Color32) {
    match state {
        JobState::Waiting => (Icon::Dot, t.text_secondary),
        JobState::Running => (Icon::Swap, t.accent),
        JobState::Done => (Icon::Check, t.success),
        JobState::Error => (Icon::Error, t.danger),
    }
}

/// The text key, icon and colour of the state of a hot folder.
#[must_use]
pub fn folder_state(
    enabled: bool,
    state: FolderState,
    t: &Tokens,
) -> (&'static str, Icon, Color32) {
    if !enabled {
        return ("ui-hotfolder-state-disabled", Icon::Dot, t.text_secondary);
    }
    match state {
        FolderState::Watching => ("ui-hotfolder-state-watching", Icon::Eye, t.success),
        FolderState::Polling => ("ui-hotfolder-state-polling", Icon::Eye, t.success),
        FolderState::Paused => ("ui-hotfolder-state-paused", Icon::Lock, t.warning),
        FolderState::Error => ("ui-hotfolder-state-error", Icon::Error, t.danger),
    }
}

/// An icon followed by a text.
pub fn marked(ui: &mut Ui, icon: Icon, colour: Color32, text: &str, t: &Tokens) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S1;
        let (_, rect) = ui.allocate_space(egui::vec2(size::SM, size::SM));
        icons::paint(ui.painter(), rect, icon, colour);
        ui.label(RichText::new(text).color(t.text_primary));
    });
}

/// A time of the journals (`2026-12-29T10:00:00Z`) in the local time of the computer.
#[must_use]
pub fn local_time(at: &str) -> String {
    at.parse::<Timestamp>().map_or_else(
        |_| at.to_owned(),
        |at| {
            at.to_zoned(TimeZone::system())
                .strftime("%Y-%m-%d %H:%M:%S")
                .to_string()
        },
    )
}

/// How long ago `at` was, roughly: `12 s`, `5 min`, `3 h`, `2 d`.
#[must_use]
pub fn ago(at: &str, now: Timestamp) -> String {
    let Ok(at) = at.parse::<Timestamp>() else {
        return String::new();
    };
    let seconds = now.duration_since(at).as_secs().max(0);
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 => format!("{} min", seconds / 60),
        3600..86_400 => format!("{} h", seconds / 3600),
        _ => format!("{} d", seconds / 86_400),
    }
}

/// A duration in milliseconds: `850 ms`, `12.4 s`, `3 min 5 s`.
#[must_use]
pub fn duration(ms: u64) -> String {
    match ms {
        0..1000 => format!("{ms} ms"),
        1000..60_000 => format!("{}.{} s", ms / 1000, ms % 1000 / 100),
        _ => format!("{} min {} s", ms / 60_000, ms % 60_000 / 1000),
    }
}

/// The names of the inputs of a job: the first one and how many more.
#[must_use]
pub fn inputs(texts: &Texts, entry: &Entry) -> String {
    match entry.inputs.as_slice() {
        [] => String::new(),
        [one] => one.name.clone(),
        [first, rest @ ..] => {
            let more = rest.len().to_string();
            texts.fmt(
                "ui-hotfolder-inputs-more",
                &[("name", &first.name), ("count", &more)],
            )
        }
    }
}

/// The text of a finding or an error code of a job, with its values.
#[must_use]
pub fn finding_text(
    texts: &Texts,
    code: &str,
    args: &std::collections::BTreeMap<String, String>,
) -> String {
    let id = spork_automation::finding::message_id(code);
    if !texts.has(&id) {
        return code.to_owned();
    }
    let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    texts.fmt(&id, &args)
}

/// The text of a finding of the configuration, with the hot folder it is about.
#[must_use]
pub fn finding_line(texts: &Texts, finding: &Finding) -> String {
    let text = finding_text(texts, &finding.code, &finding.args);
    match &finding.hotfolder {
        Some(name) => format!("{name}: {text}"),
        None => text,
    }
}

/// A path shortened from the left to about `keep` characters.
#[must_use]
pub fn short_path(path: &str, keep: usize) -> String {
    let count = path.chars().count();
    if count <= keep {
        return path.to_owned();
    }
    let tail: String = path.chars().skip(count - keep.saturating_sub(1)).collect();
    format!("…{tail}")
}

/// What happened in a table this frame.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Picked {
    /// The row chosen now, with the mouse or the arrow keys.
    pub row: Option<usize>,
    /// The row the user asked to open: a double click or `Enter`.
    pub open: Option<usize>,
    /// `Entf` was pressed on the chosen row.
    pub delete: Option<usize>,
}

/// A table with a row of column headers (in the accessibility tree as such). Each row starts
/// with a cell that can be chosen and focused; `cells` draws the other cells of row `at`.
/// The arrow keys move the choice while a row has the focus.
#[allow(
    clippy::too_many_arguments,
    reason = "one table helper for three panels"
)]
pub fn table(
    ui: &mut Ui,
    id: Id,
    label: &str,
    headers: &[String],
    rows: usize,
    current: Option<usize>,
    first: &dyn Fn(usize) -> String,
    key: &dyn Fn(usize) -> String,
    cells: &mut dyn FnMut(&mut Ui, usize),
) -> Picked {
    let mut picked = Picked::default();
    let mut focused = None;
    let focus_id = id.with("focus-to");
    let focus_to: Option<usize> = ui.data_mut(|d| d.remove_temp(focus_id));
    ui.scope_builder(
        UiBuilder::new()
            .accessibility_role(Role::Table)
            .accessibility_label(label),
        |ui| {
            egui::Grid::new(id)
                .num_columns(headers.len())
                .striped(true)
                .spacing([space::S3, space::S1])
                .show(ui, |ui| {
                    for title in headers {
                        let header = ui.label(RichText::new(title).strong());
                        header.widget_info(|| WidgetInfo::labeled(Role::ColumnHeader, true, title));
                    }
                    ui.end_row();
                    for at in 0..rows {
                        let text = first(at);
                        // The row's widget is keyed by what it shows, not by its place: a
                        // notification that moves rows keeps focus on the same job.
                        // An explicit id: a child id of `push_id` still counts its place.
                        let response = ui
                            .scope_builder(UiBuilder::new().scope_id(id.with(key(at))), |ui| {
                                ui.selectable_label(current == Some(at), &text)
                            })
                            .inner;
                        if focus_to == Some(at) {
                            response.request_focus();
                        }
                        if response.clicked() {
                            picked.row = Some(at);
                        }
                        if response.double_clicked() {
                            picked.open = Some(at);
                        }
                        if response.has_focus() {
                            focused = Some(at);
                        }
                        if picked.row == Some(at) {
                            response.request_focus();
                        }
                        cells(ui, at);
                        ui.end_row();
                    }
                });
        },
    );
    if let Some(at) = focused {
        let (down, up, enter, delete) = ui.input(|i| {
            (
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::Enter),
                i.key_pressed(Key::Delete),
            )
        });
        if down && at + 1 < rows {
            picked.row = Some(at + 1);
        } else if up && at > 0 {
            picked.row = Some(at - 1);
        } else if picked.row.is_none() && current != Some(at) {
            picked.row = Some(at);
        }
        if enter {
            picked.open = Some(at);
        }
        if delete {
            picked.delete = Some(at);
        }
        if let Some(to) = picked.row.filter(|to| *to != at) {
            ui.data_mut(|d| d.insert_temp(focus_id, to));
        }
    }
    picked
}

/// A note in the middle of a panel.
pub fn note(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(space::S4);
        ui.label(RichText::new(text).color(t.text_secondary));
    });
}

/// `true` when `F5` was pressed while the pointer or the focus is in `ui`.
#[must_use]
pub fn reload_pressed(ui: &Ui) -> bool {
    if !ui.input(|i| i.key_pressed(Key::F5)) {
        return false;
    }
    // The focused widget as it was drawn in the last frame: a table row of this panel keeps
    // the focus while the pointer is elsewhere.
    let focused = ui
        .ctx()
        .memory(egui::Memory::focused)
        .and_then(|id| ui.ctx().read_response(id))
        .is_some_and(|r| r.layer_id == ui.layer_id() && ui.max_rect().intersects(r.rect));
    focused || ui.ui_contains_pointer()
}
