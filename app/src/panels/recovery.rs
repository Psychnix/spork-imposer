// SPDX-License-Identifier: GPL-3.0-or-later

//! The card "Wiederherstellung" at the top of the start workspace (`files.md` 3.4). It is not
//! modal and is there only while there is something to restore.

use egui::accesskit::Role;
use egui::{CornerRadius, Frame, Id, Key, Margin, RichText, ScrollArea, Sense, Stroke, Ui};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use spork_i18n::Lang;

use super::frame;
use crate::design::tokens::{radius, space};
use crate::shell::areas::{Area, Found, ring};
use crate::shell::chrome::{Env, Out};
use crate::shell::recovery::{Card, Entry, Op};

/// The height the list of entries takes at most.
const LIST_HEIGHT: f32 = 260.0;

/// The widget of an entry that takes the keyboard focus.
fn entry_id(entry: &str) -> Id {
    Id::unique(("recovery-entry", entry))
}

/// Unix seconds as date and time of the computer.
pub(crate) fn time(written: i64, lang: Lang) -> String {
    let format = match lang {
        Lang::De => "%d.%m.%Y %H:%M",
        Lang::En => "%Y-%m-%d %H:%M",
    };
    Timestamp::from_second(written)
        .map(|at| at.to_zoned(TimeZone::system()).strftime(format).to_string())
        .unwrap_or_default()
}

/// The role and name a screen reader hears for what `ui` holds.
fn describe(ui: &Ui, role: Role, label: Option<String>) {
    ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
        node.set_role(role);
        if let Some(label) = label {
            node.set_label(label);
        }
    });
}

/// Draws the card, if there is one with entries.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(card) = env.recovery.filter(|card| !card.entries.is_empty()) else {
        return;
    };
    let framed = Frame::new()
        .fill(env.t.surface_2)
        .stroke(Stroke::new(1.0, env.t.border_strong))
        .corner_radius(CornerRadius::same(radius::CARD))
        .inner_margin(Margin::same(space::S4 as i8))
        .show(ui, |ui| {
            ui.scope(|ui| {
                ui.set_width(ui.available_width());
                describe(ui, Role::Region, Some(env.texts.get("ui-recovery-title")));
                content(ui, env, card, out);
            });
        });
    let rect = framed.response.rect;
    let focus = entry_id(&card.entries[0].item.entry);
    if ui.memory(|m| {
        m.focused()
            .is_some_and(|id| card.entries.iter().any(|e| entry_id(&e.item.entry) == id))
    }) {
        ring(ui, rect, env.t);
    }
    out.push(Out::Area(Found {
        area: Area::Recovery,
        rect,
        focus,
    }));
    ui.add_space(space::S3);
}

fn content(ui: &mut Ui, env: &Env<'_>, card: &Card, out: &mut Vec<Out>) {
    let texts = env.texts;
    ui.label(
        RichText::new(texts.get("ui-recovery-title"))
            .strong()
            .color(env.t.text_primary),
    );
    if card.unexpected_end {
        ui.horizontal_wrapped(|ui| {
            ui.label(texts.get("ui-recovery-unexpected"));
            frame::command_button(ui, env, "help.diagnostics", "ui-recovery-diagnostics", out);
        });
    }
    ui.add_space(space::S2);
    ScrollArea::vertical()
        .id_salt("recovery-entries")
        .max_height(LIST_HEIGHT)
        .show(ui, |ui| {
            ui.scope(|ui| {
                describe(ui, Role::List, None);
                for entry in &card.entries {
                    row(ui, env, entry, out);
                }
            });
        });
    arrows(ui, card);
    if card.entries.len() > 1 {
        ui.add_space(space::S2);
        ui.horizontal(|ui| {
            let all = || card.entries.iter().map(|e| e.item.entry.clone()).collect();
            if ui.button(texts.get("ui-recovery-restore-all")).clicked() {
                out.push(Out::Recovery(Op::Restore(all())));
            }
            if ui.button(texts.get("ui-recovery-discard-all")).clicked() {
                out.push(Out::Recovery(Op::Discard(all())));
            }
        });
    }
}

fn row(ui: &mut Ui, env: &Env<'_>, entry: &Entry, out: &mut Vec<Out>) {
    let texts = env.texts;
    let meta = &entry.item.meta;
    let name = if meta.name.is_empty() {
        texts.get("ui-untitled")
    } else {
        meta.name.clone()
    };
    let path = meta
        .path
        .clone()
        .unwrap_or_else(|| texts.get("ui-recovery-never-saved"));
    let written = texts.fmt(
        "ui-recovery-written",
        &[("time", &time(meta.written, texts.lang()))],
    );
    let compared = entry.file_is_newer.map(|newer| {
        texts.get(if newer {
            "ui-recovery-file-newer"
        } else {
            "ui-recovery-entry-newer"
        })
    });
    ui.scope(|ui| {
        let described: Vec<&str> = [Some(&name), Some(&path), Some(&written), compared.as_ref()]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
        describe(ui, Role::ListItem, Some(described.join(", ")));
        let text = ui.vertical(|ui| {
            ui.label(RichText::new(&name).color(env.t.text_primary));
            ui.colored_label(env.t.text_secondary, &path);
            ui.colored_label(env.t.text_secondary, &written);
            if let Some(compared) = &compared {
                ui.colored_label(env.t.text_secondary, compared);
            }
        });
        // The arrow keys move between the entries, so each one takes the focus.
        let focus = ui.interact(
            text.response.rect,
            entry_id(&entry.item.entry),
            Sense::focusable_noninteractive(),
        );
        if focus.has_focus() {
            ring(ui, focus.rect.expand(space::S1), env.t);
        }
        if let Some(error) = &entry.error {
            ui.colored_label(env.t.danger, error);
        }
        ui.horizontal(|ui| {
            let restore = egui::Button::new(texts.get("ui-recovery-restore"));
            if ui.add_enabled(!entry.busy, restore).clicked() {
                out.push(Out::Recovery(Op::Restore(vec![entry.item.entry.clone()])));
            }
            let discard = egui::Button::new(texts.get("ui-recovery-discard"));
            if ui.add_enabled(!entry.busy, discard).clicked() {
                out.push(Out::Recovery(Op::Discard(vec![entry.item.entry.clone()])));
            }
        });
    });
    ui.add_space(space::S2);
}

/// Up and down move the focus from one entry to the next.
fn arrows(ui: &Ui, card: &Card) {
    let ids: Vec<Id> = card
        .entries
        .iter()
        .map(|e| entry_id(&e.item.entry))
        .collect();
    let Some(at) = ui
        .memory(egui::Memory::focused)
        .and_then(|focused| ids.iter().position(|id| *id == focused))
    else {
        return;
    };
    ui.memory_mut(|m| {
        let filter = egui::EventFilter {
            vertical_arrows: true,
            ..egui::EventFilter::default()
        };
        m.set_focus_lock_filter(ids[at], filter);
    });
    let step = ui.input_mut(|i| {
        let down = i.consume_key(egui::Modifiers::NONE, Key::ArrowDown);
        let up = i.consume_key(egui::Modifiers::NONE, Key::ArrowUp);
        match (down, up) {
            (true, false) => Some((at + 1).min(ids.len() - 1)),
            (false, true) => Some(at.saturating_sub(1)),
            _ => None,
        }
    });
    if let Some(to) = step {
        ui.memory_mut(|m| m.request_focus(ids[to]));
    }
}
