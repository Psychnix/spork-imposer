// SPDX-License-Identifier: GPL-3.0-or-later

//! Panels of the imposition workspace: structure tree, checks, sheet bar, tasks.

use egui::{
    Align2, CornerRadius, FontId, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    WidgetInfo, pos2, vec2,
};

use crate::geometry::Xform;
use crate::lang::tr;
use crate::model::{Ctx, Side};
use crate::sample::{self, CELLS, CHECKS, SHEET_COUNT};
use crate::sheet_paint::{self, Detail, SheetPaint};
use crate::state::{Cmd, SheetFilter, State, TaskKind};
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

/// Text, object path and fix of a check message in both languages (U6).
struct CheckInfo {
    text: &'static str,
    path: &'static str,
    fix: &'static str,
}

fn check_info(i: usize) -> CheckInfo {
    match i {
        0 => CheckInfo {
            text: tr(
                "Seite 17: Anschnitt fehlt (Quelle ohne BleedBox)",
                "Page 17: bleed missing (source without BleedBox)",
            ),
            path: tr(
                "Bogen 2 › Vorderseite › Nutzen 3",
                "Sheet 2 › Front › Copy 3",
            ),
            fix: tr("Anschnitt erzeugen (Spiegeln)", "Generate bleed (mirror)"),
        },
        1 => CheckInfo {
            text: tr(
                "Bogen 2: Nutzung unter 90 %",
                "Sheet 2: utilisation below 90 %",
            ),
            path: tr("Bogen 2", "Sheet 2"),
            fix: tr("Layout-Vorschläge öffnen", "Open layout suggestions"),
        },
        _ => CheckInfo {
            text: tr(
                "Sonderfarbe ‚HKS 43 K‘ wird als Sonderfarbe ausgegeben",
                "Spot colour ‚HKS 43 K‘ is output as a spot colour",
            ),
            path: tr(
                "Auftrag › Quelle Broschuere_A5_innen.pdf",
                "Job › Source Broschuere_A5_innen.pdf",
            ),
            fix: tr("Farbausgabe prüfen", "Review colour output"),
        },
    }
}

/// "Prüfungen": severity, text, object path and the two actions "Zur Stelle" and "Beheben" (U6).
pub fn checks(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    ui.add_space(4.0);
    for (i, check) in CHECKS.iter().enumerate() {
        let info = check_info(i);
        let name = format!(
            "{}: {}, {}",
            widgets::severity_name(check.severity),
            info.text,
            info.path
        );
        let group = ui
            .scope(|ui| {
                ui.horizontal_top(|ui| {
                    let (icon, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                    widgets::paint_severity(ui, icon.shrink(2.0), check.severity);
                    ui.vertical(|ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(info.text)
                                    .size(size::SM)
                                    .color(t.text_primary),
                            )
                            .wrap(),
                        );
                        ui.label(
                            egui::RichText::new(info.path)
                                .size(size::XS)
                                .color(t.text_secondary),
                        );
                        ui.horizontal(|ui| {
                            if ui.button(tr("Zur Stelle", "Go to location")).clicked() {
                                st.cmds.push(Cmd::Jump(check.target));
                            }
                            let fix = ui.button(tr("Beheben", "Fix")).on_hover_text(info.fix);
                            if fix.clicked() {
                                st.cmds.push(Cmd::Jump(check.target));
                                st.cmds.push(Cmd::Fix(check.target));
                            }
                        });
                    });
                });
            })
            .response;
        ui.ctx().accesskit_node_builder(group.id, |n| {
            n.set_role(Role::Group);
            n.set_label(name.clone());
        });
        ui.separator();
    }
}

/// Whether a sheet has check messages (sample data: sheet 2).
#[must_use]
pub fn sheet_messages(sheet: usize) -> usize {
    usize::from(sheet == 1)
}

fn sheet_card_name(sheet: usize) -> String {
    let n = sheet_messages(sheet);
    let base = format!(
        "{} {} {} {SHEET_COUNT}",
        tr("Bogen", "Sheet"),
        sheet + 1,
        tr("von", "of")
    );
    match n {
        0 => base,
        1 => format!("{base}, {}", tr("eine Warnung", "one warning")),
        n => format!("{base}, {n} {}", tr("Warnungen", "warnings")),
    }
}

/// "Bogenleiste": filter, number field, previous/next and the sheets as thumbnails (U5).
pub fn sheet_bar(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    let geo = st.geometry();
    let vertical = ui.available_width() < 260.0 && ui.available_height() > ui.available_width();
    ui.horizontal_wrapped(|ui| {
        ui.add_space(8.0);
        let current = usize::from(st.sheet_filter == SheetFilter::WithIssues);
        if let Some(i) = widgets::segmented(
            ui,
            tr("Bogenfilter", "Sheet filter"),
            &[
                tr("Alle", "All"),
                tr("Mit Prüfmeldungen", "With check messages"),
            ],
            current,
        ) {
            st.sheet_filter = if i == 0 {
                SheetFilter::All
            } else {
                SheetFilter::WithIssues
            };
        }
        if ui
            .small_button("◂")
            .on_hover_text(texts::SHEET_PREVIOUS.s())
            .clicked()
        {
            st.cmds.push(Cmd::StepSheet(-1));
        }
        ui.label(format!(
            "{} {} {} {SHEET_COUNT}",
            tr("Bogen", "Sheet"),
            st.selection.sheet + 1,
            tr("von", "of")
        ));
        if ui
            .small_button("▸")
            .on_hover_text(texts::SHEET_NEXT.s())
            .clicked()
        {
            st.cmds.push(Cmd::StepSheet(1));
        }
    });
    let visible: Vec<usize> = (0..SHEET_COUNT)
        .filter(|s| st.sheet_filter == SheetFilter::All || sheet_messages(*s) > 0)
        .collect();
    let avail_h = ui.available_height();
    let thumb_w = if vertical {
        ((ui.available_width() - 48.0) / 2.0).clamp(40.0, 120.0)
    } else {
        ((avail_h - 66.0).clamp(46.0, 100.0)) * sample::SHEET_W / sample::SHEET_H
    };
    let thumb_h = thumb_w * sample::SHEET_H / sample::SHEET_W;
    let body = |ui: &mut Ui, st: &mut State| {
        for &sheet in &visible {
            let selected = st.selection.sheet == sheet;
            let warns = sheet_messages(sheet);
            let label = sheet_card_name(sheet);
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
            if warns > 0 {
                painter.text(
                    rect.right_top() + vec2(-14.0, 17.0),
                    Align2::RIGHT_CENTER,
                    format!("⚠ {warns}"),
                    FontId::proportional(size::MD),
                    t.warning,
                );
            }
            for (i, side) in [Side::Front, Side::Back].into_iter().enumerate() {
                let origin = rect.left_top() + vec2(10.0 + i as f32 * (thumb_w + 16.0), 30.0);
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
                    overlays: crate::view::Overlays::NONE,
                    ghost: false,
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
            if vertical {
                ui.add_space(6.0);
            }
        }
    };
    if vertical {
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| body(ui, st));
    } else {
        ScrollArea::horizontal()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.add_space(8.0);
                    body(ui, st);
                });
            });
    }
}

/// "Aufgaben": the task centre with running and finished tasks (`shell.md` 9.1).
pub fn tasks(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    let now = st.now;
    ui.add_space(4.0);
    if st.tasks.is_empty() {
        ui.label(widgets::secondary(ui, texts::NO_TASKS.s()));
        return;
    }
    let mut cancel = None;
    for (i, task) in st.tasks.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            let name = if task.kind == TaskKind::Export && !task.done {
                task.result.clone()
            } else {
                format!("{} · {}", task.title(), task.doc)
            };
            if task.done {
                ui.label(egui::RichText::new("✓").color(t.success));
                ui.label(widgets::strong(
                    format!("{} · {}", task.title(), task.doc),
                    size::MD,
                ));
                ui.label(widgets::secondary(
                    ui,
                    format!("{} — {}", tr("Fertig", "Done"), task.result),
                ));
                if ui.button(tr("Öffnen", "Open")).clicked() {
                    st.notice = Some(
                        tr(
                            "Öffnen ist im Prototyp ohne Funktion.",
                            "Open does nothing in the prototype.",
                        )
                        .to_owned(),
                    );
                }
                if ui
                    .button(tr("In Ordner zeigen", "Show in folder"))
                    .clicked()
                {
                    st.notice = Some(
                        tr(
                            "In Ordner zeigen ist im Prototyp ohne Funktion.",
                            "Show in folder does nothing in the prototype.",
                        )
                        .to_owned(),
                    );
                }
            } else {
                let progress = task.progress(now);
                ui.label(widgets::strong(
                    format!("{} · {}", task.title(), task.doc),
                    size::MD,
                ));
                ui.label(widgets::secondary(ui, task_step(task, progress)));
                let bar = ui.add(
                    egui::ProgressBar::new(progress)
                        .desired_width(200.0)
                        .show_percentage()
                        .animate(false),
                );
                bar.widget_info(|| {
                    let mut info = WidgetInfo::labeled(Role::ProgressIndicator, true, name.clone());
                    info.value = Some(f64::from(progress) * 100.0);
                    info
                });
                if ui.button(tr("Abbrechen", "Cancel")).clicked() {
                    cancel = Some(i);
                }
            }
        });
    }
    if let Some(i) = cancel {
        st.tasks.remove(i);
    }
    ui.add_space(4.0);
    if st.tasks.iter().any(|t| t.done)
        && ui
            .button(tr("Erledigte entfernen", "Remove finished"))
            .clicked()
    {
        st.tasks.retain(|t| !t.done);
        st.done_tasks = 0;
    }
}

fn task_step(task: &crate::state::Task, progress: f32) -> &'static str {
    match task.kind {
        TaskKind::Analysis => tr("Seiten lesen", "Reading pages"),
        TaskKind::Export => {
            if progress < 0.5 {
                tr("Datei 1 von 4", "File 1 of 4")
            } else {
                tr("Datei 3 von 4", "File 3 of 4")
            }
        }
    }
}
