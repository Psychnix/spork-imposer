// SPDX-License-Identifier: GPL-3.0-or-later

//! The tour (`docs/specs/ui/files.md` 7.2): five bubbles that point at places of the window.
//! They are not modal, the program stays usable; `Esc` ends the tour. The text of the step is a
//! live region, so a screen reader reads it.
//!
//! The places say where they are while they are drawn ([`spot`]).

use egui::{Area, Context, Frame, Id, Key, Order, Pos2, Rect, RichText, Stroke, Ui, pos2, vec2};

use crate::design::tokens::{Tokens, size, space};
use crate::texts::Texts;

/// The number of steps.
pub const STEPS: usize = 5;
/// Width of a bubble.
const WIDTH: f32 = 300.0;

/// A place a step points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Spot {
    /// The row of the workspaces.
    Workspaces,
    /// The panel of the sources.
    Sources,
    /// The canvas or the drop area.
    Canvas,
    /// The inspector.
    Inspector,
    /// The button of the findings in the title row.
    Issues,
    /// The button "Export".
    Export,
}

/// The places each step tries, the first one that is on the screen wins.
const PLACES: [&[Spot]; STEPS] = [
    &[Spot::Workspaces],
    &[Spot::Sources, Spot::Canvas],
    &[Spot::Inspector, Spot::Canvas],
    &[Spot::Issues],
    &[Spot::Export],
];

fn spot_id(ctx: &Context, spot: Spot) -> Id {
    Id::unique(("tour-spot", ctx.viewport_id(), spot))
}

/// A place was drawn in `rect` in this frame.
pub fn spot(ui: &Ui, spot: Spot, rect: Rect) {
    let id = spot_id(ui.ctx(), spot);
    let frame = ui.ctx().cumulative_frame_nr();
    ui.ctx().data_mut(|d| d.insert_temp(id, (frame, rect)));
}

/// Where `spot` was drawn in this frame.
fn seen(ctx: &Context, spot: Spot) -> Option<Rect> {
    let id = spot_id(ctx, spot);
    let (frame, rect) = ctx.data(|d| d.get_temp::<(u64, Rect)>(id))?;
    (frame == ctx.cumulative_frame_nr()).then_some(rect)
}

/// The running tour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tour {
    /// The step, from 0.
    pub step: usize,
    /// The step the focus was put on.
    focused: Option<usize>,
}

impl Tour {
    /// Draws the bubble of the step over the window. `false` once the tour is over.
    pub fn show(&mut self, ctx: &Context, texts: &Texts, t: &Tokens, hold_escape: bool) -> bool {
        let spot = PLACES[self.step].iter().find_map(|&spot| seen(ctx, spot));
        let screen = ctx.content_rect();
        // Below the place, or above it in the lower half of the window.
        let at: Pos2 = spot.map_or_else(
            || pos2(screen.center().x - WIDTH / 2.0, screen.center().y),
            |rect| {
                let x = (rect.center().x - WIDTH / 2.0)
                    .clamp(screen.min.x + 8.0, screen.max.x - WIDTH - 24.0);
                let y = if rect.height() > screen.height() / 2.0 {
                    rect.min.y + 48.0
                } else if rect.center().y > screen.center().y {
                    rect.min.y - 150.0
                } else {
                    rect.max.y + 8.0
                };
                pos2(x, y.clamp(screen.min.y + 8.0, screen.max.y - 160.0))
            },
        );
        if let Some(rect) = spot {
            let painter = ctx.layer_painter(egui::LayerId::new(
                Order::Foreground,
                Id::unique("tour-mark"),
            ));
            painter.rect_stroke(
                rect,
                4.0,
                Stroke::new(2.0, t.accent),
                egui::StrokeKind::Inside,
            );
        }
        if !hold_escape {
            crate::shell::chrome::claim_key(ctx, Key::Escape);
        }
        let last = self.step + 1 == STEPS;
        let fresh = self.focused != Some(self.step);
        self.focused = Some(self.step);
        let number = (self.step + 1).to_string();
        let count = texts.fmt(
            "ui-tour-step",
            &[("number", &number), ("count", &STEPS.to_string())],
        );
        let text = texts.get(&format!("ui-tour-{}", self.step + 1));
        let mut go: Option<isize> = None;
        let mut end =
            !hold_escape && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        Area::new(Id::unique("tour"))
            .order(Order::Foreground)
            .fixed_pos(at)
            .show(ctx, |ui| {
                Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(WIDTH);
                    ui.label(RichText::new(&count).size(size::SM).color(t.text_secondary));
                    let label = ui.label(RichText::new(&text).size(size::MD));
                    let spoken = format!("{count}: {text}");
                    ui.ctx().accesskit_node_builder(label.id, |node| {
                        node.set_live(egui::accesskit::Live::Polite);
                        node.set_value(spoken);
                    });
                    ui.add_space(space::S3);
                    ui.horizontal(|ui| {
                        if !last {
                            let next = ui.button(texts.get("ui-tour-next"));
                            if fresh {
                                next.request_focus();
                            }
                            if next.clicked() {
                                go = Some(1);
                            }
                        }
                        if self.step > 0 && ui.button(texts.get("ui-tour-back")).clicked() {
                            go = Some(-1);
                        }
                        let stop = ui.button(texts.get("ui-tour-end"));
                        if fresh && last {
                            stop.request_focus();
                        }
                        end |= stop.clicked();
                    });
                    ui.allocate_space(vec2(WIDTH, 0.0));
                });
            });
        if let Some(by) = go {
            self.step = self.step.saturating_add_signed(by).min(STEPS - 1);
            ctx.request_repaint();
        }
        !end
    }
}
