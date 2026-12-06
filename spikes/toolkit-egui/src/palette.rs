// SPDX-License-Identifier: GPL-3.0-or-later

//! Command palette: overlay with a search field and the result list of
//! `spike_core::commands::search`.

use egui::{
    Align, Align2, Context, Frame, Id, Key, Layout, Modifiers, Order, RichText, Role, ScrollArea,
    Sense, TextEdit, Vec2, WidgetInfo,
};
use spike_core::commands::{self, Action};

use crate::texts;

const WIDTH: f32 = 520.0;
const ROW_HEIGHT: f32 = 26.0;

/// State of the palette.
#[derive(Debug, Clone, Default)]
pub struct Palette {
    open: bool,
    query: String,
    selected: usize,
    just_opened: bool,
    restore_focus: Option<Id>,
    scroll_to_selected: bool,
}

impl Palette {
    /// Whether the palette is shown.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Current search text.
    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Opens the palette and remembers where the focus was.
    pub fn open(&mut self, ctx: &Context) {
        if !self.open {
            self.open = true;
            self.query.clear();
            self.selected = 0;
            self.just_opened = true;
            self.restore_focus = ctx.memory(egui::Memory::focused);
        }
    }

    /// Closes the palette and gives the focus back.
    pub fn close(&mut self, ctx: &Context) {
        if self.open {
            self.open = false;
            if let Some(id) = self.restore_focus.take() {
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
    }

    fn search_id() -> Id {
        Id::unique("palette-search")
    }

    /// Shows the palette if open. Returns the command to execute, if any.
    pub fn show(&mut self, ctx: &Context) -> Option<Action> {
        if !self.open {
            return None;
        }
        let (up, down, enter, escape) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        if escape {
            self.close(ctx);
            return None;
        }
        let previous_query = self.query.clone();
        let mut chosen: Option<Action> = None;
        let count = commands::search(&self.query).len();
        if down && count > 0 {
            self.selected = (self.selected + 1) % count;
            self.scroll_to_selected = true;
        }
        if up && count > 0 {
            self.selected = (self.selected + count - 1) % count;
            self.scroll_to_selected = true;
        }

        let area = egui::Area::new(Id::unique("palette"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 70.0))
            .show(ctx, |ui| {
                Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(WIDTH);
                    // Name the overlay for assistive technology.
                    ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
                        n.set_role(Role::Dialog);
                        n.set_label(texts::PALETTE_NAME);
                    });
                    let search = ui.add(
                        TextEdit::singleline(&mut self.query)
                            .id(Self::search_id())
                            .hint_text(texts::PALETTE_HINT)
                            .desired_width(f32::INFINITY),
                    );
                    search.widget_info(|| {
                        let mut info =
                            WidgetInfo::labeled(Role::TextInput, true, texts::PALETTE_SEARCH);
                        info.current_text_value = Some(self.query.clone());
                        info
                    });
                    ui.ctx().accesskit_node_builder(search.id, |n| {
                        n.set_label(texts::PALETTE_SEARCH);
                    });
                    if self.just_opened {
                        search.request_focus();
                        self.just_opened = false;
                    }
                    if self.query != previous_query {
                        self.selected = 0;
                    }
                    let hits = commands::search(&self.query);
                    self.selected = self.selected.min(hits.len().saturating_sub(1));
                    ui.add_space(4.0);
                    if hits.is_empty() {
                        ui.label(RichText::new(texts::PALETTE_EMPTY).weak());
                    }
                    ScrollArea::vertical()
                        .max_height(ROW_HEIGHT * 10.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (i, command) in hits.iter().enumerate() {
                                let (rect, response) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), ROW_HEIGHT),
                                    Sense::click(),
                                );
                                let is_selected = i == self.selected;
                                if response.hovered()
                                    && ui.input(|i| i.pointer.delta() != Vec2::ZERO)
                                {
                                    self.selected = i;
                                }
                                if is_selected {
                                    ui.painter().rect_filled(
                                        rect,
                                        3.0,
                                        ui.visuals().selection.bg_fill,
                                    );
                                    if self.scroll_to_selected {
                                        response.scroll_to_me(None);
                                    }
                                }
                                let text_color = if is_selected {
                                    ui.visuals().selection.stroke.color
                                } else {
                                    ui.visuals().text_color()
                                };
                                let mut inner = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(rect.shrink2(Vec2::new(8.0, 0.0)))
                                        .layout(Layout::left_to_right(Align::Center)),
                                );
                                inner.label(RichText::new(command.title).color(text_color));
                                if let Some(shortcut) = command.shortcut {
                                    inner.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(RichText::new(shortcut).weak());
                                    });
                                }
                                response.widget_info(|| {
                                    WidgetInfo::labeled(Role::Button, true, command.title)
                                });
                                if response.clicked() {
                                    chosen = Some(command.action);
                                }
                            }
                        });
                    self.scroll_to_selected = false;
                    if enter {
                        chosen = chosen.or_else(|| hits.get(self.selected).map(|c| c.action));
                    }
                });
            });

        // A press outside the overlay closes it.
        let pressed_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p))
        });
        if chosen.is_some() || pressed_outside {
            self.close(ctx);
        }
        chosen
    }
}
