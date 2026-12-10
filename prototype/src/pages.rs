// SPDX-License-Identifier: GPL-3.0-or-later

//! Panels of the "Seiten" workspace: sources, page grid, page preview, compact page list.

use egui::{
    Align2, Color32, CornerRadius, FontId, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    WidgetInfo, pos2, vec2,
};

use crate::lang::tr;
use crate::model::{Ctx, Severity};
use crate::sample::{self, NO_BLEED_PAGE, PAGE_COUNT, ROTATED_PAGE, SOURCES};
use crate::sheet_paint::text_on;
use crate::state::State;
use crate::texts;
use crate::tokens::{self, Tokens, radius, size};
use crate::widgets;

fn page_fill(page: u8) -> Color32 {
    let [r, g, b] = sample::page_color(page);
    Color32::from_rgb(r, g, b)
}

/// "Quellen": the two source files with status.
pub fn sources(ui: &mut Ui, _st: &mut State) {
    let t = tokens::current(ui.ctx());
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(4.0);
            for source in SOURCES {
                let width = ui.available_width() - 4.0;
                widgets::card(
                    ui,
                    ("source", source.name),
                    width,
                    false,
                    source.name,
                    |ui| {
                        ui.label(widgets::strong(source.name, size::MD));
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("✓")
                                    .color(t.success)
                                    .font(tokens::semibold_font(size::MD)),
                            );
                            ui.label(
                                egui::RichText::new(texts::SOURCE_OK.s())
                                    .color(t.success)
                                    .size(size::SM),
                            );
                        });
                        ui.label(widgets::secondary(ui, texts::source_pages(source.pages)));
                        ui.label(widgets::secondary(ui, source.format));
                        ui.label(widgets::secondary(ui, source.colors));
                    },
                );
                ui.add_space(8.0);
            }
        });
}

fn badges(st: &State, page: u8) -> Vec<(Severity, &'static str)> {
    let mut out = Vec::new();
    if page == NO_BLEED_PAGE {
        out.push((Severity::Warning, texts::BADGE_NO_BLEED.s()));
    }
    if page == ROTATED_PAGE && st.fields.page32_rotated {
        out.push((Severity::Info, texts::BADGE_ROTATED.s()));
    }
    out
}

/// "Seiten": grid of large preview cards.
pub fn grid(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let label = ui.label(widgets::secondary(ui, texts::PREVIEW_SIZE.s()));
        let slider = ui
            .add(
                egui::Slider::new(&mut st.grid_size, 64.0..=180.0)
                    .show_value(false)
                    .step_by(4.0),
            )
            .labelled_by(label.id);
        slider.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::Slider, true, texts::PREVIEW_SIZE.s());
            info.value = Some(f64::from(st.grid_size));
            info
        });
    });
    ui.add_space(4.0);
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let w = st.grid_size;
            let h = (w * 1.414).round();
            let gap = 10.0;
            let cols = (((ui.available_width() - 16.0) + gap) / (w + gap))
                .floor()
                .max(1.0) as usize;
            egui::Grid::new("page-grid")
                .spacing(vec2(gap, gap))
                .min_col_width(w)
                .show(ui, |ui| {
                    let order = st.page_order.clone();
                    for (i, page) in order.into_iter().enumerate() {
                        page_card(ui, st, page, vec2(w, h), &t);
                        if (i + 1) % cols == 0 {
                            ui.end_row();
                        }
                    }
                });
        });
}

fn page_card(ui: &mut Ui, st: &mut State, page: u8, dims: egui::Vec2, t: &Tokens) {
    let (rect, response) = ui.allocate_exact_size(dims, Sense::click());
    let bad = badges(st, page);
    let selected = st.selection.page == page && st.selection.ctx == Ctx::Page;
    let name = texts::page_card_name(page, bad.iter().map(|b| b.1));
    response
        .widget_info(|| WidgetInfo::selected(Role::ListBoxOption, true, selected, name.clone()));
    let fill = page_fill(page);
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(radius::CARD), fill);
    let ink = text_on(fill);
    painter.text(
        rect.center() - vec2(0.0, 6.0),
        Align2::CENTER_CENTER,
        page.to_string(),
        tokens::semibold_font((dims.x * 0.42).clamp(20.0, 72.0)),
        ink,
    );
    // File, source page and check status (U4); small tiles keep the number only.
    if dims.x >= 96.0 {
        let (file, src) = crate::sheet_paint::source_of(page);
        let info = |text: String| painter.layout_no_wrap(text, FontId::proportional(size::XS), ink);
        let short = file.trim_end_matches(".pdf");
        let line1 = info(format!("{short} · {} {src}", tr("S.", "p.")));
        let galley = if line1.size().x <= dims.x - 8.0 {
            line1
        } else {
            info(format!("{} {src}", tr("S.", "p.")))
        };
        painter.galley(
            pos2(
                rect.center().x - galley.size().x / 2.0,
                rect.top() + dims.y * 0.62,
            ),
            galley,
            ink,
        );
        // With a check message the badge pill along the bottom edge is the status.
        if bad.is_empty() {
            let galley = painter.layout_no_wrap(
                format!("✓ {}", tr("Prüfung ok", "Check ok")),
                FontId::proportional(size::XS),
                ink,
            );
            painter.galley(
                pos2(
                    rect.center().x - galley.size().x / 2.0,
                    rect.top() + dims.y * 0.62 + 16.0,
                ),
                galley,
                ink,
            );
        }
    }
    // Head marker.
    let c = pos2(rect.center().x, rect.top() + 10.0);
    painter.add(egui::Shape::convex_polygon(
        vec![c + vec2(-4.0, 4.0), c + vec2(4.0, 4.0), c + vec2(0.0, -3.0)],
        ink,
        Stroke::NONE,
    ));
    if response.hovered() && !selected {
        painter.rect_stroke(
            rect,
            CornerRadius::same(radius::CARD),
            Stroke::new(1.0, t.border_strong),
            StrokeKind::Inside,
        );
    }
    if selected {
        painter.rect_stroke(
            rect,
            CornerRadius::same(radius::CARD),
            Stroke::new(3.0, t.accent),
            StrokeKind::Inside,
        );
    }
    // Badges along the bottom edge.
    let mut y = rect.bottom() - 6.0;
    for (severity, text) in bad.iter().rev() {
        let color = widgets::severity_color(t, *severity);
        let galley =
            painter.layout_no_wrap((*text).to_owned(), FontId::proportional(size::XS), color);
        let pill = Rect::from_min_size(
            pos2(rect.left() + 6.0, y - 18.0),
            vec2(galley.size().x + 24.0, 18.0),
        );
        painter.rect_filled(pill, CornerRadius::same(9), t.surface_1);
        painter.rect_stroke(
            pill,
            CornerRadius::same(9),
            Stroke::new(1.0, color),
            StrokeKind::Inside,
        );
        let icon = Rect::from_center_size(pill.left_center() + vec2(10.0, 0.0), vec2(12.0, 12.0));
        match severity {
            Severity::Warning => {
                painter.text(
                    icon.center(),
                    Align2::CENTER_CENTER,
                    "⚠",
                    FontId::proportional(11.0),
                    color,
                );
            }
            Severity::Info => {
                crate::icons::paint(painter, crate::icons::Icon::Info, icon, color, 1.5);
            }
        }
        painter.galley(
            pill.left_center() + vec2(18.0, -galley.size().y / 2.0),
            galley,
            color,
        );
        y -= 22.0;
    }
    if response.clicked() {
        st.select_page(page);
    }
    response.context_menu(|ui| {
        if ui.button(tr("Verschieben nach …", "Move to …")).clicked() {
            st.select_page(page);
            st.cmds.push(crate::state::Cmd::OpenMoveDialog);
            ui.close();
        }
    });
}

/// "Seitenvorschau": the selected page large, with trim and bleed.
pub fn preview(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    let page = st.selection.page;
    ui.horizontal_top(|ui| {
        ui.add_space(8.0);
        let h = (ui.available_height() - 12.0).clamp(80.0, 260.0);
        let w = h / 1.414;
        let (rect, response) = ui.allocate_exact_size(vec2(w + 12.0, h + 12.0), Sense::hover());
        response
            .widget_info(|| WidgetInfo::labeled(Role::Image, true, texts::page_preview_name(page)));
        let trim = rect.shrink(6.0);
        let fill = page_fill(page);
        let painter = ui.painter();
        let missing = page == NO_BLEED_PAGE;
        if !missing {
            painter.rect_filled(rect, CornerRadius::ZERO, fill.gamma_multiply(0.55));
        }
        let pts = [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
            rect.left_top(),
        ];
        painter.extend(egui::Shape::dashed_line(
            &pts,
            Stroke::new(1.5, if missing { t.warning } else { t.text_secondary }),
            4.0,
            3.0,
        ));
        painter.rect_filled(trim, CornerRadius::ZERO, fill);
        painter.text(
            trim.center(),
            Align2::CENTER_CENTER,
            page.to_string(),
            tokens::semibold_font(h * 0.3),
            text_on(fill),
        );
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.label(widgets::strong(texts::page_title(page), size::LG));
            ui.label(widgets::secondary(ui, texts::PAGE_FORMAT_LINE.s()));
            ui.label(widgets::secondary(
                ui,
                match sample::cell_of_page(sample::sheet_of_page(page), page) {
                    Some(c) => texts::cell_location(sample::sheet_of_page(page), c),
                    None => texts::NOT_PLACED.s().to_owned(),
                },
            ));
            for (severity, text) in badges(st, page) {
                widgets::badge(ui, severity, text);
            }
        });
    });
}

/// Compact page list with thumbnails (left dock of the imposition workspace).
pub fn list(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for page in 1..=PAGE_COUNT {
                let selected = st.selection.page == page && matches!(st.selection.ctx, Ctx::Page);
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                let bad = badges(st, page);
                let name = texts::page_card_name(page, bad.iter().map(|b| b.1));
                response.widget_info(|| {
                    WidgetInfo::selected(Role::ListBoxOption, true, selected, name.clone())
                });
                let painter = ui.painter();
                if selected {
                    painter.rect_filled(rect, CornerRadius::same(radius::FIELD), t.surface_3);
                } else if response.hovered() {
                    painter.rect_filled(rect, CornerRadius::same(radius::FIELD), t.surface_2);
                }
                let thumb = Rect::from_min_size(rect.min + vec2(8.0, 3.0), vec2(18.0, 24.0));
                let fill = page_fill(page);
                painter.rect_filled(thumb, CornerRadius::ZERO, fill);
                painter.text(
                    thumb.center(),
                    Align2::CENTER_CENTER,
                    page.to_string(),
                    FontId::proportional(9.0),
                    text_on(fill),
                );
                painter.text(
                    rect.left_center() + vec2(36.0, 0.0),
                    Align2::LEFT_CENTER,
                    texts::page_title(page),
                    FontId::proportional(size::MD),
                    t.text_primary,
                );
                if !bad.is_empty() {
                    painter.text(
                        rect.right_center() - vec2(10.0, 0.0),
                        Align2::RIGHT_CENTER,
                        "⚠",
                        FontId::proportional(size::MD),
                        t.warning,
                    );
                }
                if response.clicked() {
                    st.select_page(page);
                }
            }
        });
}

/// The dialog "Move to …" (U4).
pub fn move_dialog(ctx: &egui::Context, st: &mut State) {
    let Some(mut dialog) = st.move_dialog.take() else {
        return;
    };
    let mut keep = true;
    let mut apply = false;
    egui::Window::new(tr("Verschieben nach …", "Move to …"))
        .id(egui::Id::unique("move-dialog"))
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.label(format!("{} {}", tr("Seite", "Page"), dialog.page));
            ui.horizontal(|ui| {
                ui.label(tr("Zielposition (1 bis 32)", "Target position (1 to 32)"));
                let r = ui.add(egui::TextEdit::singleline(&mut dialog.target).desired_width(48.0));
                r.widget_info(|| {
                    let mut info = WidgetInfo::labeled(
                        Role::TextInput,
                        true,
                        tr("Zielposition", "Target position"),
                    );
                    info.current_text_value = Some(dialog.target.clone());
                    info
                });
                if !r.has_focus() && !dialog.focused {
                    r.request_focus();
                    dialog.focused = true;
                }
            });
            ui.horizontal(|ui| {
                if ui.button(tr("Verschieben", "Move")).clicked() {
                    apply = true;
                }
                if ui.button(tr("Abbrechen", "Cancel")).clicked() {
                    keep = false;
                }
            });
        });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        keep = false;
    }
    if apply && let Ok(n) = dialog.target.trim().parse::<usize>() {
        let n = n.clamp(1, st.page_order.len());
        st.page_order.retain(|p| *p != dialog.page);
        st.page_order.insert(n - 1, dialog.page);
        keep = false;
    }
    if keep {
        st.move_dialog = Some(dialog);
    }
}
