// SPDX-License-Identifier: GPL-3.0-or-later

//! Panels of the output workspace: preview and output settings.

use egui::{
    Align2, CornerRadius, FontId, Key, Role, ScrollArea, Sense, TextEdit, Ui, WidgetInfo, pos2,
    vec2,
};

use crate::geometry::Xform;
use crate::icons::{self, Icon};
use crate::lang::tr;
use crate::model::{Ctx, Prov, Side};
use crate::sample::{self, SHEET_COUNT};
use crate::sheet_paint::{self, Detail, SheetPaint};
use crate::state::{Cmd, State};
use crate::texts;
use crate::tokens::{self, radius, size};
use crate::widgets;

/// "Ausgabevorschau".
pub fn preview(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    // Fixed note line (spec 7.1 no. 17).
    egui::Frame::new()
        .fill(t.surface_2)
        .inner_margin(egui::Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, response) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                response.widget_info(|| {
                    WidgetInfo::labeled(Role::Label, true, texts::SEVERITY_INFO.s())
                });
                icons::paint(ui.painter(), Icon::Info, rect, t.info, 1.5);
                ui.label(texts::PREVIEW_NOTE.s());
                if st.running_tasks() > 0 {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "↻ {}",
                                tr("Vorschau wird aktualisiert", "Updating preview")
                            ))
                            .size(size::SM)
                            .color(t.text_secondary),
                        );
                    });
                }
            });
        });
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let current = st.preview_sheet;
        let names: Vec<String> = (0..SHEET_COUNT).map(texts::sheet_title).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        if let Some(i) = widgets::segmented(ui, texts::PREVIEW_SHEET.s(), &refs, current) {
            st.preview_sheet = i;
        }
    });
    let (rect, response) =
        ui.allocate_exact_size(ui.available_size(), Sense::focusable_noninteractive());
    response.widget_info(|| {
        WidgetInfo::labeled(Role::Image, true, texts::PANEL_OUTPUT_PREVIEW_IMAGE.s())
    });
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, t.canvas_bg);
    let geo = st.geometry();
    let gap = 60.0;
    let total_w = 2.0 * sample::SHEET_W + gap;
    let scale = ((rect.width() - 40.0) / total_w).min((rect.height() - 50.0) / sample::SHEET_H);
    if scale <= 0.0 {
        return;
    }
    let origin = pos2(
        rect.center().x - total_w * scale / 2.0,
        rect.center().y - sample::SHEET_H * scale / 2.0 + 8.0,
    );
    for (i, side) in [Side::Front, Side::Back].into_iter().enumerate() {
        let x = Xform {
            origin: origin + vec2(i as f32 * (sample::SHEET_W + gap) * scale, 0.0),
            scale,
        };
        let p = SheetPaint {
            geo: &geo,
            sheet: st.preview_sheet,
            side,
            x,
            detail: Detail::Full,
            selected: None,
            hovered: None,
            marks: (
                st.fields.mm((Ctx::Mark, "Länge")),
                st.fields.mm((Ctx::Mark, "Abstand zum Anschnitt")),
            ),
            overlays: st.overlays,
            ghost: false,
        };
        sheet_paint::paint_sheet(&painter, &p, &t);
        painter.text(
            x.pt(pos2(0.0, -4.0)),
            Align2::LEFT_BOTTOM,
            if side == Side::Front {
                texts::SIDE_FRONT_LONG.s()
            } else {
                texts::SIDE_BACK_LONG.s()
            },
            FontId::proportional(size::SM),
            egui::Color32::WHITE,
        );
    }
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(widgets::strong(text, size::MD));
    ui.add_space(2.0);
}

fn readout_row(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        let l = ui.add_sized(
            [120.0, 22.0],
            egui::Label::new(widgets::secondary(ui, label)).truncate(),
        );
        let mut shown = value.to_owned();
        ui.add(TextEdit::singleline(&mut shown).desired_width(ui.available_width().max(60.0)))
            .labelled_by(l.id);
    });
}

/// "Ausgabe": profile, options, splitting, pattern, data exports, target folder, export.
pub fn panel(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    let scroll_height = (ui.available_height() - 52.0).max(120.0);
    ScrollArea::vertical()
        .max_height(scroll_height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(6.0);
            // Profile header.
            ui.horizontal(|ui| {
                ui.label(widgets::strong(texts::PROFILE_NAME.s(), size::LG));
                let sym =
                    widgets::provenance_symbol(ui, Prov::Preset, texts::PROFILE_SOURCE.s(), "");
                if sym.clicked() {
                    st.notice = Some(texts::PROFILE_SOURCE.s().to_owned());
                }
                ui.label(widgets::secondary(ui, texts::PROFILE_SOURCE.s()));
            });

            heading(ui, texts::SEC_PDF.s());
            readout_row(ui, texts::PDF_VERSION.s(), "PDF/X-4");
            readout_row(ui, texts::PDF_CONTENT.s(), texts::PDF_CONTENT_VALUE.s());
            ui.add_space(2.0);
            widgets::switch(ui, texts::EMBED_MARKS.s(), &mut st.embed_marks);

            heading(ui, texts::SEC_SPLIT.s());
            readout_row(ui, texts::SPLIT_MODE.s(), texts::SPLIT_VALUE.s());
            ui.horizontal(|ui| {
                let label = ui.add_sized(
                    [120.0, 22.0],
                    egui::Label::new(widgets::secondary(ui, texts::PATTERN.s())).truncate(),
                );
                ui.add(
                    TextEdit::singleline(&mut st.pattern)
                        .font(FontId::monospace(size::MD))
                        .desired_width(ui.available_width().max(60.0)),
                )
                .labelled_by(label.id);
            });
            let files = st.output_files();
            let total = SHEET_COUNT * 2;
            ui.add_space(4.0);
            ui.label(texts::files_written(files.len()));
            for name in files.iter().take(2) {
                ui.label(
                    egui::RichText::new(name)
                        .font(FontId::monospace(size::SM))
                        .color(t.text_secondary),
                );
            }
            if files.len() > 2 {
                ui.label(
                    egui::RichText::new("…")
                        .font(FontId::monospace(size::SM))
                        .color(t.text_secondary),
                );
            }
            if files.len() < total {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(format!("⚠ {}", texts::PATTERN_COLLISION.s()))
                            .color(t.warning),
                    );
                });
            }

            heading(ui, texts::SEC_DATA.s());
            for (i, name) in texts::data_exports().iter().enumerate() {
                widgets::switch(ui, name, &mut st.exports[i]);
                ui.add_space(2.0);
            }

            heading(ui, texts::SEC_TARGET.s());
            ui.horizontal(|ui| {
                let mut dir = sample::OUTPUT_DIR.to_owned();
                let width = (ui.available_width() - 96.0).max(60.0);
                let response = ui.add(
                    TextEdit::singleline(&mut dir)
                        .font(FontId::monospace(size::SM))
                        .desired_width(width),
                );
                response.widget_info(|| {
                    let mut info =
                        WidgetInfo::labeled(Role::TextInput, true, texts::TARGET_FOLDER.s());
                    info.current_text_value = Some(sample::OUTPUT_DIR.to_owned());
                    info
                });
                if ui.button(texts::CHOOSE.s()).clicked() {
                    st.notice = Some(texts::NOT_IN_PROTOTYPE.s().to_owned());
                }
            });
        });
    ui.separator();
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        if widgets::primary_button(ui, texts::EXPORT.s()).clicked() {
            st.cmds.push(Cmd::Export);
        }
    });
    let _ = (Key::Enter, radius::FIELD);
}
