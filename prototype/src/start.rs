// SPDX-License-Identifier: GPL-3.0-or-later

//! The start workspace: recent files, drop zone and the quick start (spec section 4.1).

use egui::{
    Align2, Color32, CornerRadius, FontId, Rect, RichText, Role, ScrollArea, Sense, Stroke,
    StrokeKind, Ui, WidgetInfo, pos2, vec2,
};

use crate::icons::{self, Icon};
use crate::lang::tr;
use crate::model::Severity;
use crate::sample::{self, PAPERS, PRESSES, PRODUCTS, PROPOSALS, Product, RECENTS};
use crate::sheet_paint::text_on;
use crate::state::{Analysis, Cmd, State};
use crate::texts;
use crate::tokens::{self, Tokens, radius, size};
use crate::widgets;

/// Duration of the fake source analysis in seconds.
const ANALYSIS_SECONDS: f64 = 1.0;

/// Draws a small sheet with a grid of coloured pages.
fn mini_grid(painter: &egui::Painter, rect: Rect, cols: u8, rows: u8, tint: u8, t: &Tokens) {
    painter.rect_filled(rect, CornerRadius::ZERO, t.paper);
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, Color32::from_gray(150)),
        StrokeKind::Inside,
    );
    let inner = rect.shrink(rect.height() * 0.1);
    let cell = vec2(
        inner.width() / f32::from(cols),
        inner.height() / f32::from(rows),
    );
    for r in 0..rows {
        for c in 0..cols {
            let [rr, g, b] = sample::page_color(tint + r * cols + c + 1);
            let min = inner.min + vec2(f32::from(c) * cell.x, f32::from(r) * cell.y);
            painter.rect_filled(
                Rect::from_min_size(min, cell).shrink(1.0),
                CornerRadius::ZERO,
                Color32::from_rgb(rr, g, b),
            );
        }
    }
}

/// "Zuletzt geöffnet".
pub fn recent(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(4.0);
            for (i, r) in RECENTS.iter().enumerate() {
                let width = ui.available_width() - 4.0;
                let response = widgets::card(
                    ui,
                    ("recent", i),
                    width,
                    false,
                    &texts::recent_name(r.name, r.date),
                    |ui| {
                        let (rect, _) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
                        let sheet = Rect::from_center_size(rect.center(), vec2(120.0, 84.0));
                        let (cols, rows) = if i == 1 { (5, 4) } else { (4, 2) };
                        mini_grid(ui.painter(), sheet, cols, rows, r.tint, &t);
                        ui.add_space(4.0);
                        ui.label(widgets::strong(r.name, size::MD));
                        ui.label(widgets::secondary(ui, r.date));
                    },
                );
                if response.clicked() {
                    st.cmds.push(Cmd::OpenRecent(i));
                }
                ui.add_space(8.0);
            }
        });
}

/// "PDF hier ablegen oder Datei wählen".
pub fn drop_zone(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    let hovering = ui.input(|i| !i.raw.hovered_files.is_empty());
    if ui.input(|i| !i.raw.dropped_files.is_empty()) {
        st.notice = Some(texts::NOT_IN_PROTOTYPE.s().to_owned());
    }
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, texts::DROP_TITLE.s()));
    let inner = rect.shrink(8.0);
    let painter = ui.painter();
    let color = if hovering || response.hovered() {
        t.accent
    } else {
        t.border_strong
    };
    painter.rect_filled(
        inner,
        CornerRadius::same(radius::CARD),
        if hovering { t.surface_3 } else { t.surface_2 },
    );
    let pts = [
        inner.left_top(),
        inner.right_top(),
        inner.right_bottom(),
        inner.left_bottom(),
        inner.left_top(),
    ];
    painter.extend(egui::Shape::dashed_line(
        &pts,
        Stroke::new(2.0, color),
        8.0,
        6.0,
    ));
    icons::paint(
        painter,
        Icon::Drop,
        Rect::from_center_size(inner.center() - vec2(0.0, 22.0), vec2(36.0, 36.0)),
        color,
        2.0,
    );
    painter.text(
        inner.center() + vec2(0.0, 14.0),
        Align2::CENTER_CENTER,
        texts::DROP_TITLE.s(),
        tokens::semibold_font(size::LG),
        t.text_primary,
    );
    painter.text(
        inner.center() + vec2(0.0, 36.0),
        Align2::CENTER_CENTER,
        texts::DROP_HINT.s(),
        FontId::proportional(size::SM),
        t.text_secondary,
    );
    if response.clicked() {
        st.notice = Some(texts::NOT_IN_PROTOTYPE.s().to_owned());
    }
}

fn step_bar(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    let done = st.quick.analysis == Analysis::Done;
    ui.horizontal(|ui| {
        for (i, name) in texts::quick_steps().iter().enumerate() {
            let active = st.quick.step == i;
            let enabled = i == 0 || done;
            let label = format!("{} {name}", i + 1);
            let galley = ui.painter().layout_no_wrap(
                label.clone(),
                if active {
                    tokens::semibold_font(size::MD)
                } else {
                    FontId::proportional(size::MD)
                },
                if active {
                    t.on_accent
                } else if enabled {
                    t.text_primary
                } else {
                    t.text_secondary
                },
            );
            let (rect, response) = ui.allocate_exact_size(
                vec2(galley.size().x + 24.0, 28.0),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            response.widget_info(|| {
                WidgetInfo::selected(Role::Tab, enabled, active, texts::step_name(i, name))
            });
            let fill = if active {
                t.accent_fill
            } else if response.hovered() && enabled {
                t.surface_3
            } else {
                t.surface_2
            };
            ui.painter().rect_filled(rect, CornerRadius::same(14), fill);
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(14),
                Stroke::new(1.0, if active { t.accent } else { t.border_strong }),
                StrokeKind::Inside,
            );
            ui.painter().galley(
                rect.center() - galley.size() / 2.0,
                galley,
                if active {
                    t.on_accent
                } else if enabled {
                    t.text_primary
                } else {
                    t.text_secondary
                },
            );
            if response.clicked() {
                st.quick.step = i;
            }
            if i + 1 < texts::quick_steps().len() {
                icons::paint(
                    ui.painter(),
                    Icon::ChevronRight,
                    Rect::from_center_size(
                        ui.cursor().left_center() + vec2(2.0, 0.0),
                        vec2(12.0, 12.0),
                    ),
                    t.text_secondary,
                    1.5,
                );
                ui.add_space(8.0);
            }
        }
    });
}

/// "Schnellstart": three steps, nothing modal.
pub fn quick_start(ui: &mut Ui, st: &mut State) {
    if let Analysis::Running(started) = st.quick.analysis {
        if st.now - started >= ANALYSIS_SECONDS {
            st.quick.analysis = Analysis::Done;
        } else {
            ui.ctx().request_repaint();
        }
    }
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(6.0);
            ui.label(widgets::strong(texts::QUICK_TITLE.s(), size::XL));
            ui.add_space(6.0);
            step_bar(ui, st);
            ui.add_space(12.0);
            match st.quick.step {
                0 => step_source(ui, st),
                1 => step_product(ui, st),
                _ => step_layouts(ui, st),
            }
        });
}

fn step_source(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    ui.label(widgets::strong(texts::STEP1_TITLE.s(), size::LG));
    ui.add_space(4.0);
    match st.quick.analysis {
        Analysis::Idle => {
            ui.label(widgets::secondary(ui, texts::STEP1_HINT.s()));
            ui.add_space(6.0);
            if widgets::primary_button(ui, texts::USE_SAMPLE.s()).clicked() {
                st.quick.analysis = Analysis::Running(st.now);
            }
        }
        Analysis::Running(started) => {
            let progress = (((st.now - started) / ANALYSIS_SECONDS).clamp(0.0, 1.0)) as f32;
            ui.label(texts::ANALYSING.s());
            let bar = ui.add(
                egui::ProgressBar::new(progress)
                    .desired_width(320.0)
                    .animate(false),
            );
            bar.widget_info(|| {
                let mut info =
                    WidgetInfo::labeled(Role::ProgressIndicator, true, texts::ANALYSING.s());
                info.value = Some(f64::from(progress) * 100.0);
                info
            });
        }
        Analysis::Done => {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("✓")
                        .color(t.success)
                        .font(tokens::semibold_font(size::LG)),
                );
                ui.label(texts::SAMPLE_SUMMARY.s());
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if widgets::primary_button(ui, texts::NEXT.s()).clicked() {
                    st.quick.step = 1;
                }
                if ui.button(texts::CHOOSE_OTHER.s()).clicked() {
                    st.quick.analysis = Analysis::Idle;
                }
            });
        }
    }
}

fn step_product(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    ui.label(widgets::strong(texts::STEP2_TITLE.s(), size::LG));
    ui.add_space(6.0);
    let card_w = 148.0;
    let per_row = (((ui.available_width() + 8.0) / (card_w + 8.0)).floor() as usize).max(1);
    for chunk in PRODUCTS.chunks(per_row) {
        ui.horizontal_top(|ui| {
            for (product, name) in chunk {
                let selected = st.quick.product == *product;
                let response =
                    widgets::card(ui, ("product", *name), card_w, selected, name, |ui| {
                        let (rect, _) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
                        icons::paint(
                            ui.painter(),
                            product_icon(*product),
                            Rect::from_center_size(rect.center(), vec2(40.0, 40.0)),
                            if selected { t.accent } else { t.text_primary },
                            2.0,
                        );
                        ui.add_space(4.0);
                        ui.add(egui::Label::new(RichText::new(*name).size(size::SM)).wrap());
                    });
                if response.clicked() {
                    st.quick.product = *product;
                }
                ui.add_space(8.0 - ui.spacing().item_spacing.x);
            }
        });
        ui.add_space(8.0);
    }
    if st.quick.product == Product::Brochure {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            icons::paint(ui.painter(), Icon::Info, rect, t.info, 1.5);
            ui.label(
                RichText::new(texts::PRODUCT_SUGGESTED.s())
                    .size(size::SM)
                    .color(t.info),
            );
        });
    }
    ui.add_space(8.0);
    ui.label(widgets::strong(texts::DETAILS.s(), size::MD));
    ui.add_space(4.0);
    egui::Grid::new("quick-details")
        .num_columns(2)
        .spacing(vec2(12.0, 6.0))
        .show(ui, |ui| {
            text_field(ui, texts::FORMAT.s(), &mut st.quick.format);
            text_field(ui, texts::PAGE_COUNT.s(), &mut st.quick.pages);
            text_field(ui, texts::BINDING.s(), &mut st.quick.binding);
            favourite_combo(ui, texts::PRESS.s(), &PRESSES, &mut st.quick.press);
            favourite_combo(ui, texts::PAPER.s(), &PAPERS, &mut st.quick.paper);
        });
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        if ui.button(texts::BACK.s()).clicked() {
            st.quick.step = 0;
        }
        if widgets::primary_button(ui, texts::NEXT.s()).clicked() {
            st.quick.step = 2;
        }
    });
}

fn text_field(ui: &mut Ui, label: &str, value: &mut String) {
    let l = ui.label(widgets::secondary(ui, label));
    ui.add(egui::TextEdit::singleline(value).desired_width(240.0))
        .labelled_by(l.id);
    ui.end_row();
}

fn favourite_combo(ui: &mut Ui, label: &str, items: &[&str], index: &mut usize) {
    let l = ui.label(widgets::secondary(ui, label));
    let current = items[*index].to_owned();
    let combo = egui::ComboBox::from_id_salt(("quick-combo", label))
        .selected_text(current.clone())
        .width(228.0)
        .show_ui(ui, |ui| {
            ui.label(widgets::secondary(ui, texts::FAVOURITES.s()));
            for (i, item) in items.iter().enumerate() {
                if i == sample::FAVOURITES {
                    ui.separator();
                    ui.label(widgets::secondary(ui, texts::ALL_ITEMS.s()));
                }
                ui.selectable_value(index, i, *item);
            }
        });
    combo.response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::ComboBox, true, label);
        info.current_text_value = Some(current.clone());
        info
    });
    let _ = l;
    ui.end_row();
}

fn product_icon(product: Product) -> Icon {
    match product {
        Product::Brochure => Icon::Brochure,
        Product::Book => Icon::Book,
        Product::Flyer => Icon::Flyer,
        Product::Cards => Icon::Cards,
        Product::Labels => Icon::Labels,
        Product::Tickets => Icon::Tickets,
        Product::Poster => Icon::Poster,
        Product::Calendar => Icon::Calendar,
        Product::Combined => Icon::Combined,
        Product::Free => Icon::FreeMontage,
        Product::Template => Icon::Template,
    }
}

/// Title and reason of a proposal in both languages.
fn proposal_text(i: usize) -> (&'static str, &'static str) {
    match i {
        0 => (
            tr(
                "2 Bögen zu 16 Seiten, Schön- und Widerdruck (50 × 70)",
                "2 sheets of 16 pages, sheetwise (50 × 70)",
            ),
            tr(
                "Passt auf die gewählte Presse; zwei ineinandergesteckte 16-Seiten-Bögen.",
                "Fits the chosen press; two nested 16-page sheets.",
            ),
        ),
        1 => (
            tr(
                "4 Bögen zu 8 Seiten, Umschlagen (50 × 70)",
                "4 sheets of 8 pages, work and turn (50 × 70)",
            ),
            tr(
                "Gleich viele Formen, aber vier Falzbogen statt zwei: mehr Aufwand beim Falzen und Heften.",
                "Same number of forms, but four folded sheets instead of two: more effort folding and stitching.",
            ),
        ),
        _ => (
            tr(
                "1 Bogen zu 16 Seiten und 2 Bögen zu 8 Seiten (50 × 70)",
                "1 sheet of 16 pages and 2 sheets of 8 pages (50 × 70)",
            ),
            tr(
                "Ein 16-Seiten-Bogen im Schön- und Widerdruck, zwei 8-Seiten-Bögen im Umschlagen: drei Falzbogen.",
                "One 16-page sheet sheetwise, two 8-page sheets work and turn: three folded sheets.",
            ),
        ),
    }
}

/// Cost index; 100 is the cheapest of the shown proposals (U7).
fn cost_index(i: usize) -> u32 {
    [100, 108, 104][i]
}

/// One proposal card (U7): mini sheet, the three metrics in a fixed order, reason, action.
fn proposal_card(ui: &mut Ui, st: &mut State, i: usize, width: f32, salt: &str) {
    let t = tokens::current(ui.ctx());
    let p = &PROPOSALS[i];
    let (title, reason) = proposal_text(i);
    let usage = format!("{} {}", texts::KPI_USAGE.s(), p.utilisation);
    let forms = format!(
        "{} {}",
        tr("Formen", "Forms"),
        p.forms.trim_end_matches(" Formen")
    );
    let cost = format!("{} {}", tr("Kostenindex", "Cost index"), cost_index(i));
    let selected = st.quick.proposal == i;
    let name = format!("{title}, {usage}, {forms}, {cost}, {reason}");
    let mut apply = false;
    let response = widgets::card(ui, (salt, i), width, selected, &name, |ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 70.0), Sense::hover());
        let sheet = Rect::from_center_size(rect.center(), vec2(112.0, 70.0));
        mini_grid(ui.painter(), sheet, p.grid.0, p.grid.1, 3 * i as u8, &t);
        if p.sheets > 1 {
            ui.painter().text(
                sheet.right_bottom() + vec2(8.0, 0.0),
                Align2::LEFT_BOTTOM,
                format!("×{}", p.sheets),
                FontId::proportional(size::SM),
                t.text_secondary,
            );
        }
        ui.add_space(6.0);
        ui.add(egui::Label::new(widgets::strong(title, size::MD)).wrap());
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            for text in [&usage, &forms, &cost] {
                ui.label(RichText::new(text).size(size::SM).color(t.text_secondary));
            }
        });
        ui.add_space(2.0);
        if p.warns {
            ui.horizontal_top(|ui| {
                ui.label(RichText::new("⚠").color(t.warning));
                ui.add(
                    egui::Label::new(RichText::new(reason).size(size::SM).color(t.warning)).wrap(),
                );
            });
        } else {
            ui.add(egui::Label::new(RichText::new(reason).size(size::SM)).wrap());
        }
        ui.add_space(4.0);
        if ui.button(tr("Layout übernehmen", "Apply layout")).clicked() {
            apply = true;
        }
    });
    if response.clicked() {
        st.quick.proposal = i;
    }
    if apply {
        st.quick.proposal = i;
        st.cmds.push(Cmd::Adopt);
    }
}

fn step_layouts(ui: &mut Ui, st: &mut State) {
    ui.label(widgets::strong(texts::STEP3_TITLE.s(), size::LG));
    ui.add_space(6.0);
    let width = ((ui.available_width() - 16.0) / 3.0).clamp(200.0, 320.0);
    ui.horizontal_top(|ui| {
        for i in 0..PROPOSALS.len() {
            proposal_card(ui, st, i, width, "proposal");
            ui.add_space(8.0 - ui.spacing().item_spacing.x);
        }
    });
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        if ui.button(texts::BACK.s()).clicked() {
            st.quick.step = 1;
        }
        if widgets::primary_button(ui, texts::ADOPT.s()).clicked() {
            st.cmds.push(Cmd::Adopt);
        }
    });
    let _ = (Severity::Info, text_on(Color32::WHITE), pos2(0.0, 0.0));
}

/// The proposal cards (U7).
pub fn proposal_cards(ui: &mut Ui, st: &mut State, salt: &str, width: f32) {
    for i in 0..PROPOSALS.len() {
        proposal_card(ui, st, i, width, salt);
        ui.add_space(8.0);
    }
}
