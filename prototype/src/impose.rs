// SPDX-License-Identifier: GPL-3.0-or-later

//! Panels of the imposition workspace: structure tree, checks, sheet bar, tasks.

use egui::{
    Align2, CornerRadius, FontId, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    WidgetInfo, pos2, vec2,
};

use crate::geometry::Xform;
use crate::model::{Ctx, Severity, Side};
use crate::sample::{self, CELLS, CHECKS, SHEET_COUNT};
use crate::sheet_paint::{self, Detail, SheetPaint};
use crate::state::{Cmd, State};
use crate::texts;
use crate::tokens::{self, radius, size};
use crate::widgets;

fn tree_row(ui: &mut Ui, depth: usize, text: &str, selected: bool) -> egui::Response {
    let t = tokens::current(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    response.widget_info(|| {
        let mut info = WidgetInfo::selected(Role::TreeItem, true, selected, text);
        info.value = Some(depth as f64);
        info
    });
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, CornerRadius::same(radius::FIELD), t.surface_3);
        painter.rect_filled(
            Rect::from_min_size(rect.min, vec2(3.0, rect.height())),
            CornerRadius::ZERO,
            t.accent,
        );
    } else if response.hovered() {
        painter.rect_filled(rect, CornerRadius::same(radius::FIELD), t.surface_2);
    }
    let x = rect.left() + 10.0 + depth as f32 * 14.0;
    if depth > 0 {
        painter.line_segment(
            [pos2(x - 7.0, rect.top()), pos2(x - 7.0, rect.center().y)],
            Stroke::new(1.0, t.border),
        );
        painter.line_segment(
            [
                pos2(x - 7.0, rect.center().y),
                pos2(x - 2.0, rect.center().y),
            ],
            Stroke::new(1.0, t.border),
        );
    }
    painter.text(
        pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        if selected {
            tokens::semibold_font(size::MD)
        } else {
            FontId::proportional(size::MD)
        },
        t.text_primary,
    );
    response
}

/// "Struktur": the whole job as a tree; the canvas is reachable from here.
pub fn structure(ui: &mut Ui, st: &mut State) {
    let sel = st.selection;
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(4.0);
            if tree_row(ui, 0, &texts::tree_job(), sel.ctx == Ctx::Job).clicked() {
                st.set_ctx(Ctx::Job);
            }
            if tree_row(ui, 1, texts::TREE_PART.s(), sel.ctx == Ctx::Part).clicked() {
                st.set_ctx(Ctx::Part);
            }
            if tree_row(ui, 2, texts::LAYOUT_NAME.s(), sel.ctx == Ctx::Layout).clicked() {
                st.set_ctx(Ctx::Layout);
            }
            for sheet in 0..SHEET_COUNT {
                let on_sheet = sel.sheet == sheet;
                let sheet_selected = on_sheet && sel.ctx == Ctx::Sheet;
                if tree_row(ui, 3, &texts::tree_sheet(sheet), sheet_selected).clicked() {
                    st.select_sheet(sheet);
                }
                for cell in 0..CELLS {
                    let selected = on_sheet
                        && sel.cell == Some(cell)
                        && matches!(sel.ctx, Ctx::Cell | Ctx::Page);
                    if tree_row(ui, 4, &texts::tree_cell(sheet, cell), selected).clicked() {
                        st.select_cell(sheet, cell);
                    }
                }
            }
        });
}

/// "Prüfungen": the check messages; a click jumps to the place.
pub fn checks(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    ui.add_space(4.0);
    for check in CHECKS {
        let text = format!("{}: {}", widgets::severity_name(check.severity), check.text);
        let galley = ui.painter().layout(
            check.text.to_owned(),
            FontId::proportional(size::SM),
            t.text_primary,
            ui.available_width() - 40.0,
        );
        let height = galley.size().y.max(16.0) + 12.0;
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, text.clone()));
        let response = response.on_hover_text(texts::CHECK_TIP.s());
        if response.hovered() {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(radius::FIELD), t.surface_2);
        }
        widgets::paint_severity(
            ui,
            Rect::from_center_size(
                pos2(rect.left() + 16.0, rect.top() + 14.0),
                vec2(16.0, 16.0),
            ),
            check.severity,
        );
        ui.painter().galley(
            pos2(rect.left() + 32.0, rect.top() + 6.0),
            galley,
            t.text_primary,
        );
        if response.clicked() {
            st.cmds.push(Cmd::Jump(check.target));
        }
    }
}

/// "Bogenleiste": both sheets as thumbnails (front and back).
pub fn sheet_bar(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    let geo = st.geometry();
    let thumb_h_max = (ui.available_height() - 66.0).clamp(46.0, 100.0);
    let thumb_w = thumb_h_max * sample::SHEET_W / sample::SHEET_H;
    let thumb_h = thumb_w * sample::SHEET_H / sample::SHEET_W;
    ScrollArea::horizontal()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.add_space(8.0);
                for sheet in 0..SHEET_COUNT {
                    let selected = st.selection.sheet == sheet;
                    let warns = sheet == 1;
                    let label = texts::sheet_bar_name(sheet, warns);
                    let outer = vec2(thumb_w * 2.0 + 36.0, thumb_h + 52.0);
                    let (rect, response) = ui.allocate_exact_size(outer, Sense::click());
                    response.widget_info(|| {
                        WidgetInfo::selected(Role::ListBoxOption, true, selected, label.clone())
                    });
                    let painter = ui.painter();
                    painter.rect_filled(
                        rect,
                        CornerRadius::same(radius::CARD),
                        if selected || response.hovered() {
                            t.surface_3
                        } else {
                            t.surface_2
                        },
                    );
                    painter.rect_stroke(
                        rect,
                        CornerRadius::same(radius::CARD),
                        Stroke::new(
                            if selected { 2.0 } else { 1.0 },
                            if selected { t.accent } else { t.border_strong },
                        ),
                        StrokeKind::Inside,
                    );
                    painter.text(
                        rect.left_top() + vec2(10.0, 8.0),
                        Align2::LEFT_TOP,
                        texts::sheet_title(sheet),
                        tokens::semibold_font(size::MD),
                        t.text_primary,
                    );
                    if warns {
                        let c = rect.right_top() + vec2(-14.0, 17.0);
                        painter.text(
                            c,
                            Align2::CENTER_CENTER,
                            "⚠",
                            FontId::proportional(size::LG),
                            t.warning,
                        );
                    }
                    for (i, side) in [Side::Front, Side::Back].into_iter().enumerate() {
                        let origin =
                            rect.left_top() + vec2(10.0 + i as f32 * (thumb_w + 16.0), 30.0);
                        let x = Xform {
                            origin,
                            scale: thumb_w / sample::SHEET_W,
                        };
                        let p = SheetPaint {
                            geo: &geo,
                            sheet,
                            side,
                            x,
                            detail: Detail::Mini,
                            selected: None,
                            hovered: None,
                            marks: (5.0, 0.0),
                        };
                        sheet_paint::paint_sheet(&painter.with_clip_rect(rect), &p, &t);
                        painter.text(
                            origin + vec2(0.0, thumb_h + 3.0),
                            Align2::LEFT_TOP,
                            if side == Side::Front {
                                texts::SIDE_FRONT.s()
                            } else {
                                texts::SIDE_BACK.s()
                            },
                            FontId::proportional(size::XS),
                            t.text_secondary,
                        );
                    }
                    if response.clicked() {
                        st.select_sheet(sheet);
                        st.canvas.fit = true;
                    }
                    ui.add_space(8.0);
                }
            });
        });
}

/// "Aufgaben": background tasks with progress.
pub fn tasks(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    let now = st.now;
    ui.add_space(4.0);
    if st.tasks.is_empty() && st.done_tasks == 0 {
        ui.label(widgets::secondary(ui, texts::NO_TASKS.s()));
        return;
    }
    for task in &st.tasks {
        ui.horizontal(|ui| {
            let progress = task.progress(now);
            ui.label(&task.title());
            let bar = ui.add(
                egui::ProgressBar::new(progress)
                    .desired_width(240.0)
                    .show_percentage()
                    .animate(false),
            );
            bar.widget_info(|| {
                let mut info =
                    WidgetInfo::labeled(Role::ProgressIndicator, true, task.title());
                info.value = Some(f64::from(progress) * 100.0);
                info
            });
        });
    }
    if st.done_tasks > 0 {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("✓").color(t.success));
            ui.label(widgets::secondary(ui, texts::tasks_done(st.done_tasks)));
        });
    }
    let _ = Severity::Info;
}
