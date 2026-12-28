// SPDX-License-Identifier: GPL-3.0-or-later

//! Toasts (`docs/specs/ui/shell.md` 9.2): short messages at the bottom right above the status
//! bar. At most three are shown, the newest at the bottom. Information and success go after six
//! seconds (not while the pointer or the keyboard focus is on them); warnings and errors stay
//! until they are closed. The error of a failed command goes after eight seconds, not while the
//! pointer or the focus is on it or its details are open (`files.md` 14.1). A toast never takes the keyboard focus. Screen readers get it as a
//! live region: polite for information and success, assertive for warnings and errors.

use egui::{Align2, Color32, Frame, Margin, RichText, Stroke, Vec2};

use super::areas::{self, Area, Found};
use super::chrome::Out;
use super::widgets;
use crate::design::icons::{self, Icon};
use crate::design::tokens::{chrome, radius, size, space};
use crate::design::{self, Tokens};
use crate::texts::Texts;

/// Toasts shown at once.
pub const MAX_SHOWN: usize = 3;
/// Seconds an information or success toast stays.
pub const LIFETIME: f32 = 6.0;
/// Seconds the error of a failed command stays.
pub const ERROR_LIFETIME: f32 = 8.0;
/// Expanded details scroll past this height (logical points).
pub const DETAILS_MAX_HEIGHT: f32 = 160.0;
/// Width of a toast in points.
const WIDTH: f32 = 340.0;

/// The kind of a toast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Something the user should know.
    Info,
    /// Something worked.
    Success,
    /// Something is not as it should be.
    Warning,
    /// Something failed.
    Error,
}

impl Kind {
    /// Whether the toast goes by itself.
    #[must_use]
    pub const fn expires(self) -> bool {
        matches!(self, Kind::Info | Kind::Success)
    }

    fn icon(self) -> Icon {
        match self {
            Kind::Info => Icon::Info,
            Kind::Success => Icon::Check,
            Kind::Warning => Icon::Warning,
            Kind::Error => Icon::Error,
        }
    }

    fn colour(self, t: &Tokens) -> Color32 {
        match self {
            Kind::Info => t.info,
            Kind::Success => t.success,
            Kind::Warning => t.warning,
            Kind::Error => t.danger,
        }
    }

    fn live(self) -> egui::accesskit::Live {
        if self.expires() {
            egui::accesskit::Live::Polite
        } else {
            egui::accesskit::Live::Assertive
        }
    }
}

/// The button of a toast: a label and what it does.
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    /// The text on the button.
    pub label: String,
    /// What it does.
    pub then: Out,
}

/// What is behind an error: shown when the user opens "Details" (`files.md` 14.1).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Details {
    /// The stable code.
    pub code: String,
    /// The technical message, in English.
    pub message: String,
    /// The files concerned, as far as they are known.
    pub paths: Vec<String>,
}

impl Details {
    /// The lines that are shown and copied.
    #[must_use]
    pub fn lines(&self, texts: &Texts) -> Vec<String> {
        let line = |key: &str, value: &str| format!("{}: {value}", texts.get(key));
        let mut lines = vec![
            line("ui-error-code", &self.code),
            line("ui-error-message", &self.message),
        ];
        lines.extend(self.paths.iter().map(|p| line("ui-error-path", p)));
        lines
    }
}

/// One message.
#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    /// Number, for the tests and the widget ids.
    pub id: u64,
    /// Kind.
    pub kind: Kind,
    /// The text.
    pub text: String,
    /// The button, if any.
    pub action: Option<Action>,
    /// A second button after the first (a finished export: "In Ordner zeigen" and "Öffnen").
    pub second: Option<Action>,
    /// What "Details" shows, for an error that has it.
    pub details: Option<Details>,
    /// The details are open: the time does not run.
    pub expanded: bool,
    /// Seconds left; `None` for a toast that stays.
    remaining: Option<f32>,
}

/// The toasts of the window.
#[derive(Debug, Default)]
pub struct Toasts {
    items: Vec<Toast>,
    next: u64,
    /// The pointer or the keyboard focus was on this toast in the last frame.
    paused: Option<u64>,
    /// Where the messages are and the widget `F6` focuses; `None` while there are none.
    found: Option<Found>,
}

/// The longest time one frame counts for a toast. A window that was hidden or a computer that
/// slept must not use up the time of a message nobody saw.
const MAX_STEP: f32 = 1.0;

/// The time that passed since the previous frame, for the lifetime of toasts. `stable_dt` is
/// not used: after a pause it is only the predicted frame time, and the repaint every 250 ms
/// that keeps the toasts counting is not an immediate one, so each wake would count for about
/// 16 ms.
#[must_use]
pub fn elapsed(ctx: &egui::Context) -> f32 {
    ctx.input(|i| i.unstable_dt).clamp(0.0, MAX_STEP)
}

impl Toasts {
    /// Adds a toast. When more than [`MAX_SHOWN`] are there, the oldest one that goes by itself
    /// is dropped, else the oldest.
    pub fn push(&mut self, kind: Kind, text: impl Into<String>, action: Option<Action>) -> u64 {
        self.push_for(kind, text, action, LIFETIME)
    }

    /// Gives the toast `id` a second button after its first one.
    pub fn add_second(&mut self, id: u64, action: Action) {
        if let Some(toast) = self.items.iter_mut().find(|t| t.id == id) {
            toast.second = Some(action);
        }
    }

    /// Adds a toast that stays `seconds` when its kind goes by itself (the "Undo" of a deleted
    /// workspace stays ten).
    pub fn push_for(
        &mut self,
        kind: Kind,
        text: impl Into<String>,
        action: Option<Action>,
        seconds: f32,
    ) -> u64 {
        let remaining = kind.expires().then_some(seconds);
        self.add(kind, text.into(), action, remaining)
    }

    /// Adds the error of a failed command or task with its details. With `goes` it leaves after
    /// [`ERROR_LIFETIME`] seconds, else it stays until it is closed.
    pub fn push_error(&mut self, text: impl Into<String>, details: Details, goes: bool) -> u64 {
        let remaining = goes.then_some(ERROR_LIFETIME);
        let id = self.add(Kind::Error, text.into(), None, remaining);
        if let Some(toast) = self.items.last_mut() {
            toast.details = Some(details);
        }
        id
    }

    fn add(
        &mut self,
        kind: Kind,
        text: String,
        action: Option<Action>,
        remaining: Option<f32>,
    ) -> u64 {
        self.next += 1;
        let id = self.next;
        // The same message again does not pile up: the older one goes.
        self.items
            .retain(|t| !(t.kind == kind && t.text == text && t.action == action));
        self.items.push(Toast {
            id,
            kind,
            text,
            action,
            second: None,
            details: None,
            expanded: false,
            remaining,
        });
        while self.items.len() > MAX_SHOWN {
            let at = self
                .items
                .iter()
                .position(|t| t.kind.expires())
                .unwrap_or(0);
            self.items.remove(at);
        }
        id
    }

    /// The toasts, oldest first (the newest is drawn at the bottom).
    #[must_use]
    pub fn items(&self) -> &[Toast] {
        &self.items
    }

    /// Whether there is nothing to show.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Closes a toast.
    pub fn dismiss(&mut self, id: u64) {
        self.items.retain(|t| t.id != id);
    }

    /// Opens or closes the details of the toast `id`.
    pub fn set_expanded(&mut self, id: u64, expanded: bool) {
        if let Some(toast) = self.items.iter_mut().find(|t| t.id == id) {
            toast.expanded = expanded;
        }
    }

    /// Lets `dt` seconds pass; the toast that has the pointer or the focus, or whose details are
    /// open, keeps its time.
    pub fn tick(&mut self, dt: f32) {
        let paused = self.paused;
        for toast in &mut self.items {
            if Some(toast.id) != paused
                && !toast.expanded
                && let Some(left) = &mut toast.remaining
            {
                *left -= dt;
            }
        }
        self.items
            .retain(|t| t.remaining.is_none_or(|left| left > 0.0));
    }

    /// The place of the messages in the last frame, for the `F6` cycle.
    #[must_use]
    pub fn found(&self) -> Option<Found> {
        self.found
    }

    /// Marks which toast has the pointer or the focus; [`Self::tick`] reads it.
    pub fn pause(&mut self, id: Option<u64>) {
        self.paused = id;
    }

    /// Draws the toasts. Returns what the button that was pressed in this frame does.
    pub fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> Option<Out> {
        self.found = None;
        if self.items.is_empty() {
            return None;
        }
        let t = design::current(ctx);
        let mut chosen = None;
        let mut closed = None;
        let mut paused = None;
        let mut found = None;
        let mut toggled = None;
        egui::Area::new(egui::Id::unique("toasts"))
            .order(egui::Order::Foreground)
            .anchor(
                Align2::RIGHT_BOTTOM,
                Vec2::new(-space::S4, -(chrome::STATUS + space::S2)),
            )
            .interactable(true)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = space::S2;
                for toast in &self.items {
                    let colour = toast.kind.colour(&t);
                    let frame = Frame::new()
                        .fill(t.surface_2)
                        .stroke(Stroke::new(1.0, t.border_strong))
                        .corner_radius(radius::CARD)
                        .inner_margin(Margin::symmetric(space::S3 as i8, space::S2 as i8));
                    let shown = frame.show(ui, |ui| {
                        ui.set_width(WIDTH - 2.0 * space::S3);
                        ui.horizontal(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::splat(size::XL), egui::Sense::hover());
                            icons::paint(ui.painter(), rect, toast.kind.icon(), colour);
                            let label = ui.add(
                                egui::Label::new(RichText::new(&toast.text).color(t.text_primary))
                                    .wrap(),
                            );
                            let live = toast.kind.live();
                            ui.ctx().accesskit_node_builder(label.id, |node| {
                                node.set_live(live);
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                                let name = texts.get("ui-toast-close");
                                let close = widgets::icon_button(
                                    ui,
                                    Vec2::splat(size::XL + space::S2),
                                    Icon::Close,
                                    &name,
                                    widgets::Look::default(),
                                );
                                if close.clicked() {
                                    closed = Some(toast.id);
                                }
                                if close.has_focus() {
                                    paused = Some(toast.id);
                                }
                            });
                        });
                        if let Some(details) = &toast.details {
                            ui.horizontal(|ui| {
                                ui.add_space(size::XL + space::S2);
                                let toggle = ui.selectable_label(
                                    toast.expanded,
                                    texts.get("ui-toast-details"),
                                );
                                if toggle.clicked() {
                                    toggled = Some((toast.id, !toast.expanded));
                                }
                                if toggle.has_focus() {
                                    paused = Some(toast.id);
                                }
                            });
                            if toast.expanded {
                                let lines = details.lines(texts);
                                // A long list of missing paths must not push the
                                // heading and the close button off the screen.
                                egui::ScrollArea::vertical()
                                    .id_salt(("toast-details", toast.id))
                                    .max_height(DETAILS_MAX_HEIGHT)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        for line in &lines {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(line)
                                                        .monospace()
                                                        .color(t.text_secondary),
                                                )
                                                .wrap(),
                                            );
                                        }
                                    });
                                let copy = ui.button(texts.get("ui-toast-copy"));
                                if copy.clicked() {
                                    ui.ctx().copy_text(lines.join("\n"));
                                }
                                if copy.has_focus() {
                                    paused = Some(toast.id);
                                }
                            }
                        }
                        if toast.action.is_some() {
                            ui.horizontal(|ui| {
                                ui.add_space(size::XL + space::S2);
                                for action in toast.action.iter().chain(&toast.second) {
                                    let button = ui.button(&action.label);
                                    if button.clicked() {
                                        chosen = Some(action.then.clone());
                                        closed = Some(toast.id);
                                    }
                                    if button.has_focus() {
                                        paused = Some(toast.id);
                                    }
                                }
                            });
                        }
                    });
                    if shown.response.contains_pointer() {
                        paused = Some(toast.id);
                    }
                }
                // `F6` ends its round here. The landmark takes the focus only when `F6` asks:
                // a toast does not take it by itself.
                let rect = ui.min_rect();
                let id = areas::landmark_id(Area::Toasts);
                let landmark = ui.interact(rect, id, egui::Sense::focusable_noninteractive());
                let label = texts.get(Area::Toasts.label_key());
                landmark
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Region, true, &label));
                if landmark.has_focus() {
                    areas::ring(ui, rect, &t);
                }
                found = Some(Found {
                    area: Area::Toasts,
                    rect,
                    focus: id,
                });
            });
        self.found = found;
        if let Some((id, expanded)) = toggled {
            self.set_expanded(id, expanded);
            ctx.request_repaint();
        }
        if let Some(id) = closed {
            self.dismiss(id);
        }
        self.paused = paused;
        if self.items.iter().any(|t| t.remaining.is_some()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        chosen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn information_and_success_go_after_six_seconds() {
        let mut toasts = Toasts::default();
        toasts.push(Kind::Info, "a", None);
        toasts.push(Kind::Success, "b", None);
        toasts.tick(5.9);
        assert_eq!(toasts.items().len(), 2);
        toasts.tick(0.2);
        assert!(toasts.is_empty());
    }

    #[test]
    fn a_toast_can_ask_for_more_time() {
        let mut toasts = Toasts::default();
        toasts.push_for(Kind::Info, "undo", None, 10.0);
        toasts.push(Kind::Info, "plain", None);
        toasts.tick(9.9);
        let texts: Vec<_> = toasts.items().iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["undo"]);
        toasts.tick(0.2);
        assert!(toasts.is_empty());
    }

    #[test]
    fn warnings_and_errors_stay_until_they_are_closed() {
        let mut toasts = Toasts::default();
        let warning = toasts.push(Kind::Warning, "w", None);
        let error = toasts.push(Kind::Error, "e", None);
        toasts.tick(600.0);
        assert_eq!(toasts.items().len(), 2);
        toasts.dismiss(warning);
        toasts.dismiss(error);
        assert!(toasts.is_empty());
    }

    #[test]
    fn a_toast_with_the_pointer_on_it_keeps_its_time() {
        let mut toasts = Toasts::default();
        let held = toasts.push(Kind::Info, "held", None);
        toasts.push(Kind::Info, "free", None);
        toasts.pause(Some(held));
        toasts.tick(10.0);
        let texts: Vec<_> = toasts.items().iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["held"]);
        toasts.pause(None);
        toasts.tick(10.0);
        assert!(toasts.is_empty());
    }

    #[test]
    fn the_error_of_a_command_goes_after_eight_seconds_unless_its_details_are_open() {
        let mut toasts = Toasts::default();
        let held = toasts.push_error("held", Details::default(), true);
        toasts.push_error("free", Details::default(), true);
        toasts.push_error("task", Details::default(), false);
        toasts.set_expanded(held, true);
        toasts.tick(7.9);
        assert_eq!(toasts.items().len(), 3);
        toasts.tick(0.2);
        let texts: Vec<_> = toasts.items().iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["held", "task"]);
        toasts.tick(600.0);
        assert_eq!(toasts.items().len(), 2);
        toasts.set_expanded(held, false);
        toasts.tick(8.1);
        let texts: Vec<_> = toasts.items().iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["task"]);
    }

    #[test]
    fn at_most_three_are_kept_and_errors_outlast_information() {
        let mut toasts = Toasts::default();
        toasts.push(Kind::Error, "e1", None);
        toasts.push(Kind::Info, "i1", None);
        toasts.push(Kind::Info, "i2", None);
        toasts.push(Kind::Info, "i3", None);
        let texts: Vec<_> = toasts.items().iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["e1", "i2", "i3"]);
        toasts.push(Kind::Error, "e2", None);
        toasts.push(Kind::Error, "e3", None);
        toasts.push(Kind::Error, "e4", None);
        let texts: Vec<_> = toasts.items().iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["e2", "e3", "e4"]);
    }

    #[test]
    fn the_same_message_twice_shows_once_and_restarts() {
        let mut toasts = Toasts::default();
        toasts.push(Kind::Info, "same", None);
        toasts.tick(5.0);
        toasts.push(Kind::Info, "same", None);
        assert_eq!(toasts.items().len(), 1);
        toasts.tick(5.0);
        assert_eq!(toasts.items().len(), 1);
    }

    #[test]
    fn a_frame_after_a_pause_counts_the_time_that_really_passed() {
        let ctx = egui::Context::default();
        let frame = |time: f64| {
            let input = egui::RawInput {
                time: Some(time),
                ..egui::RawInput::default()
            };
            ctx.run_ui(input, |_| {}).textures_delta.clear();
        };
        // A few frames let egui settle: it asks for an immediate repaint after the first ones.
        for step in 0..5 {
            frame(10.0 + f64::from(step) * 0.01);
        }
        // Woken by the timer 250 ms later: egui would hand out only the predicted frame time.
        frame(10.29);
        assert!(ctx.input(|i| i.stable_dt) < 0.05);
        assert!((elapsed(&ctx) - 0.25).abs() < 1e-3);
        // A long sleep counts for at most one second.
        frame(500.0);
        assert!((elapsed(&ctx) - MAX_STEP).abs() < 1e-6);
    }
}
