// SPDX-License-Identifier: GPL-3.0-or-later

//! Panels of the workspaces Start (right column), Marken, Falzen, Ausgabe and Automatisierung
//! that show static sample content, plus the history and suggestion panels.
//!
//! Nothing here reads a document: the numbers belong to the sample job "Broschüre A5".

use egui::{
    Align2, Color32, CornerRadius, FontId, Rect, RichText, Role, ScrollArea, Sense, Shape, Stroke,
    StrokeKind, Ui, WidgetInfo, pos2, vec2,
};

use crate::icons::{self, Icon};
use crate::lang::tr;
use crate::model::Ctx;
use crate::sample;
use crate::state::{Cmd, State};
use crate::tokens::{self, Tokens, radius, size};
use crate::widgets;

fn scroll(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(4.0);
            ui.set_width(ui.available_width());
            add(ui);
        });
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(widgets::strong(text, size::MD));
    ui.add_space(2.0);
}

fn note(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(widgets::secondary(ui, text)).wrap());
}

fn kv(ui: &mut Ui, key: &str, value: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(140.0, 18.0), Sense::hover());
        ui.painter().text(
            rect.left_center(),
            Align2::LEFT_CENTER,
            key,
            FontId::proportional(size::SM),
            tokens::current(ui.ctx()).text_secondary,
        );
        ui.add(egui::Label::new(RichText::new(value).size(size::SM)).wrap());
    });
}

/// A table with a header row; every cell is text.
fn table(ui: &mut Ui, salt: &str, headers: &[&str], rows: &[Vec<String>]) {
    let t = tokens::current(ui.ctx());
    egui::Grid::new(salt)
        .num_columns(headers.len())
        .spacing(vec2(14.0, 4.0))
        .striped(true)
        .show(ui, |ui| {
            for h in headers {
                ui.label(RichText::new(*h).size(size::SM).color(t.text_secondary));
            }
            ui.end_row();
            for row in rows {
                for cell in row {
                    ui.label(RichText::new(cell).size(size::SM));
                }
                ui.end_row();
            }
        });
}

fn row(cells: &[&str]) -> Vec<String> {
    cells.iter().map(|c| (*c).to_owned()).collect()
}

fn button_row(ui: &mut Ui, names: &[&str]) {
    ui.horizontal_wrapped(|ui| {
        for name in names {
            let _ = ui.add_enabled(false, egui::Button::new(*name));
        }
    });
}

fn status_line(ui: &mut Ui, ok: bool, text: &str) {
    let t = tokens::current(ui.ctx());
    ui.horizontal(|ui| {
        if ok {
            ui.label(RichText::new("✓").color(t.success));
        } else {
            ui.label(RichText::new("⚠").color(t.warning));
        }
        ui.label(RichText::new(text).size(size::SM));
    });
}

// --- Start: library, examples, news ----------------------------------------------------------

/// "Bibliothek": template gallery, marks and mark sets.
pub fn library(ui: &mut Ui, st: &mut State) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let names = [
            tr("Vorlagen", "Templates"),
            tr("Marken", "Marks"),
            tr("Markensätze", "Mark sets"),
        ];
        if let Some(i) = widgets::segmented(ui, tr("Bibliothek", "Library"), &names, st.library_tab)
        {
            st.library_tab = i;
        }
    });
    let t = tokens::current(ui.ctx());
    scroll(ui, |ui| match st.library_tab {
        0 => {
            for (i, (de, en, product)) in [
                (
                    "Broschüre, Rückstich",
                    "Booklet, saddle stitch",
                    Icon::Brochure,
                ),
                (
                    "Visitenkarten, Nutzen",
                    "Business cards, step & repeat",
                    Icon::Cards,
                ),
                (
                    "Falzflyer, Wickelfalz",
                    "Folded flyer, letter fold",
                    Icon::Flyer,
                ),
                ("Etiketten-Bogen", "Label sheet", Icon::Labels),
                ("Tickets, nummeriert", "Tickets, numbered", Icon::Tickets),
            ]
            .into_iter()
            .enumerate()
            {
                let title = tr(de, en);
                let response = widgets::card(ui, ("template", i), 280.0, false, title, |ui| {
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                        icons::paint(ui.painter(), product, rect, t.text_primary, 1.5);
                        ui.vertical(|ui| {
                            ui.label(widgets::strong(title, size::MD));
                            ui.label(widgets::secondary(
                                ui,
                                tr("Eingebaut · Vorlage", "Built in · template"),
                            ));
                        });
                    });
                });
                if response.clicked() {
                    st.cmds.push(Cmd::NewJob);
                }
                ui.add_space(6.0);
            }
        }
        1 => {
            for (de, en) in [
                ("Schnittmarken", "Crop marks"),
                ("Falzmarken", "Fold marks"),
                ("Passermarken", "Registration marks"),
                ("Farbkontrollstreifen", "Colour bar"),
                ("Bogeninfo", "Sheet info"),
            ] {
                ui.horizontal(|ui| {
                    hexagon(ui, t.info);
                    ui.label(tr(de, en));
                });
            }
        }
        _ => {
            table(
                ui,
                "library-sets",
                &[
                    tr("Markensatz", "Mark set"),
                    tr("Marken", "Marks"),
                    tr("Ebene", "Layer"),
                ],
                &[
                    row(&["Standard", "6", tr("Eingebaut", "Built in")]),
                    row(&["Digitaldruck", "4", tr("Eingebaut", "Built in")]),
                    row(&["Rollenoffset", "5", tr("Benutzer", "User")]),
                ],
            );
        }
    });
}

/// "Beispielaufträge".
pub fn examples(ui: &mut Ui, st: &mut State) {
    scroll(ui, |ui| {
        for (de, en) in [
            (
                "Broschüre A5, Rückstich, 32 Seiten",
                "Booklet A5, saddle stitch, 32 pages",
            ),
            ("Visitenkarten 3 × 3 auf A4", "Business cards 3 × 3 on A4"),
            (
                "Falzflyer DIN lang, Wickelfalz",
                "Folded flyer DL, letter fold",
            ),
        ] {
            ui.horizontal(|ui| {
                ui.label(tr(de, en));
                if ui.button(tr("Öffnen", "Open")).clicked() {
                    st.cmds.push(Cmd::OpenRecent(0));
                }
            });
        }
    });
}

/// "Neuigkeiten": local release notes.
pub fn news(ui: &mut Ui, _st: &mut State) {
    scroll(ui, |ui| {
        for (title, text) in [
            (
                tr("Design-Prototyp", "Design prototype"),
                tr(
                    "Alle sieben Arbeitsbereiche zeigen Beispieldaten.",
                    "All seven workspaces show sample data.",
                ),
            ),
            (
                tr("Akzentfarben", "Accent colours"),
                tr(
                    "Zehn Akzentfarben mit Ausweichfarben für Status.",
                    "Ten accent colours with status fallbacks.",
                ),
            ),
        ] {
            ui.label(widgets::strong(title, size::SM));
            note(ui, text);
            ui.add_space(4.0);
        }
    });
}

// --- History and suggestions -----------------------------------------------------------------

/// "Verlauf": the undo steps of this session.
pub fn history(ui: &mut Ui, st: &mut State) {
    let titles = st.fields.history();
    scroll(ui, |ui| {
        if titles.is_empty() {
            note(ui, tr("Noch keine Schritte.", "No steps yet."));
        }
        for (i, (title, done)) in titles.iter().enumerate().rev() {
            let t = tokens::current(ui.ctx());
            let color = if *done {
                t.text_primary
            } else {
                t.text_secondary
            };
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
            response.widget_info(|| {
                WidgetInfo::selected(Role::ListBoxOption, true, *done, title.clone())
            });
            if response.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(radius::FIELD), t.surface_2);
            }
            ui.painter().text(
                rect.left_center() + vec2(8.0, 0.0),
                Align2::LEFT_CENTER,
                format!("{}  {title}", i + 1),
                FontId::proportional(size::MD),
                color,
            );
        }
        ui.add_space(6.0);
        ui.label(widgets::secondary(
            ui,
            tr(
                "Ein Bedienschritt ist ein Verlaufsschritt.",
                "One action is one history step.",
            ),
        ));
    });
}

/// "Layout-Vorschläge": the cards of the quick start, with "Layout übernehmen" (U7).
pub fn suggestions(ui: &mut Ui, st: &mut State) {
    scroll(ui, |ui| {
        crate::start::proposal_cards(ui, st, "suggestions", 240.0);
        ui.add_space(6.0);
        if widgets::primary_button(ui, tr("Layout übernehmen", "Apply layout")).clicked() {
            st.cmds.push(Cmd::Adopt);
        }
    });
}

// --- Marks -----------------------------------------------------------------------------------

/// Sample marks of layout 1: (German, English, from library, overridden, above content).
const MARKS: [(&str, &str, bool, bool, bool); 6] = [
    ("Schnittmarken", "Crop marks", true, false, true),
    ("Falzmarken", "Fold marks", true, false, true),
    ("Passermarken", "Registration marks", true, true, true),
    ("Farbkontrollstreifen", "Colour bar", true, false, true),
    ("Bogeninfo", "Sheet info", false, false, false),
    ("Laufrichtung", "Grain direction", false, false, false),
];

/// "Marken-Liste".
pub fn mark_list(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(widgets::strong(tr("Layout 1", "Layout 1"), size::MD));
        ui.add_enabled(false, egui::Button::new(tr("Marke hinzufügen", "Add mark")));
        ui.add_enabled(false, egui::Button::new(tr("Markensatz", "Mark set")));
    });
    scroll(ui, |ui| {
        heading(ui, tr("Markensätze", "Mark sets"));
        ui.horizontal(|ui| {
            hexagon(ui, t.info);
            ui.label(tr("Standard · 6 Marken", "Standard · 6 marks"));
        });
        for (title, above) in [
            (tr("Über dem Seiteninhalt", "Above page content"), true),
            (tr("Unter dem Seiteninhalt", "Below page content"), false),
        ] {
            heading(ui, title);
            for (i, (de, en, library, overridden, a)) in MARKS.iter().enumerate() {
                if *a != above {
                    continue;
                }
                let name = tr(de, en);
                let selected = st.selection.ctx == Ctx::Mark && st.selected_mark == i;
                ui.horizontal(|ui| {
                    ui.checkbox(&mut st.mark_enabled[i], "").widget_info(|| {
                        let mut info = WidgetInfo::labeled(
                            Role::CheckBox,
                            true,
                            format!("{name} {}", tr("eingeschaltet", "enabled")),
                        );
                        info.selected = None;
                        info
                    });
                    let (rect, response) = ui.allocate_exact_size(
                        vec2(ui.available_width().min(240.0), 22.0),
                        Sense::click(),
                    );
                    response.widget_info(|| {
                        WidgetInfo::selected(Role::ListBoxOption, true, selected, name)
                    });
                    if selected || response.hovered() {
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius::same(radius::FIELD),
                            if selected { t.surface_3 } else { t.surface_2 },
                        );
                    }
                    ui.painter().text(
                        rect.left_center() + vec2(6.0, 0.0),
                        Align2::LEFT_CENTER,
                        name,
                        FontId::proportional(size::MD),
                        t.text_primary,
                    );
                    let mut x = rect.right() - 14.0;
                    if *library {
                        icons::paint(
                            ui.painter(),
                            Icon::Hexagon,
                            Rect::from_center_size(
                                pos2(x, rect.center().y),
                                egui::Vec2::splat(14.0),
                            ),
                            t.info,
                            1.5,
                        );
                        x -= 20.0;
                    }
                    if *overridden {
                        icons::paint(
                            ui.painter(),
                            Icon::Pencil,
                            Rect::from_center_size(pos2(x, rect.center().y), vec2(13.0, 13.0)),
                            t.accent,
                            1.5,
                        );
                    }
                    if response.clicked() {
                        st.selected_mark = i;
                        st.selection.ctx = Ctx::Mark;
                    }
                });
            }
        }
    });
}

/// "Variable Daten": data source, fields, records and check (static).
pub fn variable_data(ui: &mut Ui, _st: &mut State) {
    scroll(ui, |ui| {
        heading(ui, tr("Datenquelle", "Data source"));
        kv(ui, tr("Datei", "File"), "tickets_2026.csv");
        kv(
            ui,
            tr("Status", "Status"),
            tr(
                "geöffnet · 250 Datensätze · 3 Felder",
                "open · 250 records · 3 fields",
            ),
        );
        kv(
            ui,
            tr("Trennzeichen", "Delimiter"),
            tr("Semikolon", "Semicolon"),
        );
        kv(ui, tr("Kodierung", "Encoding"), "UTF-8");
        button_row(
            ui,
            &[
                tr("Datei wählen …", "Choose file…"),
                tr("Neu einlesen", "Reload"),
                tr("Entfernen", "Remove"),
            ],
        );
        heading(ui, tr("Felder", "Fields"));
        table(
            ui,
            "vd-fields",
            &[
                tr("Feld", "Field"),
                tr("Art", "Kind"),
                tr("Beispiel", "Example"),
            ],
            &[
                row(&["nummer", tr("Zahl", "Number"), "000417"]),
                row(&["name", tr("Text", "Text"), "A. Beispiel"]),
                row(&["platz", tr("Text", "Text"), "B 12"]),
            ],
        );
        heading(ui, tr("Prüfung", "Check"));
        status_line(
            ui,
            true,
            tr("Alle Datensätze sind lesbar.", "All records are readable."),
        );
    });
}

// --- Folding ---------------------------------------------------------------------------------

/// Draws the work-style pictogram family and the fold pictograms: a sheet with the asymmetric
/// corner (U10) and, where it applies, the turning axis.
pub fn paint_sheet_pictogram(
    painter: &egui::Painter,
    rect: Rect,
    axis: Option<(bool, bool)>,
    t: &Tokens,
) {
    let sheet = Rect::from_center_size(
        rect.center(),
        vec2(rect.width() * 0.62, rect.height() * 0.86),
    );
    painter.rect_stroke(
        sheet,
        CornerRadius::same(1),
        Stroke::new(1.5, t.text_primary),
        StrokeKind::Inside,
    );
    // The reference corner: top left, filled triangle (asymmetric on purpose).
    let s = sheet.width().min(sheet.height()) * 0.32;
    painter.add(Shape::convex_polygon(
        vec![
            sheet.left_top(),
            sheet.left_top() + vec2(s, 0.0),
            sheet.left_top() + vec2(0.0, s),
        ],
        t.text_primary,
        Stroke::NONE,
    ));
    // The turning axis: dash-dot line, vertical or horizontal; the arrow shows turn or tumble.
    if let Some((vertical, tumble)) = axis {
        let stroke = Stroke::new(1.5, t.accent);
        let (a, b) = if vertical {
            (
                pos2(sheet.center().x, sheet.top() - 3.0),
                pos2(sheet.center().x, sheet.bottom() + 3.0),
            )
        } else {
            (
                pos2(sheet.left() - 3.0, sheet.center().y),
                pos2(sheet.right() + 3.0, sheet.center().y),
            )
        };
        painter.extend(Shape::dashed_line(&[a, b], stroke, 3.0, 2.0));
        let c = sheet.center();
        let r = sheet.width().min(sheet.height()) * 0.2;
        let ends = if vertical != tumble {
            [c + vec2(-r, 0.0), c + vec2(r, 0.0)]
        } else {
            [c + vec2(0.0, -r), c + vec2(0.0, r)]
        };
        painter.line_segment(ends, stroke);
        painter.add(Shape::convex_polygon(
            vec![
                ends[1],
                ends[1] + (ends[0] - ends[1]).normalized() * 4.0 + vec2(0.0, 3.0),
                ends[1] + (ends[0] - ends[1]).normalized() * 4.0 - vec2(0.0, 3.0),
            ],
            t.accent,
            Stroke::NONE,
        ));
    }
}

/// "Falzschema-Katalog".
pub fn fold_catalog(ui: &mut Ui, _st: &mut State) {
    let t = tokens::current(ui.ctx());
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(widgets::secondary(ui, tr("Suche", "Search")));
        let mut query = String::new();
        let response = ui.add_enabled(
            false,
            egui::TextEdit::singleline(&mut query).desired_width(140.0),
        );
        response.widget_info(|| {
            WidgetInfo::labeled(
                Role::TextInput,
                false,
                tr("Falzschema suchen", "Search fold scheme"),
            )
        });
    });
    scroll(ui, |ui| {
        for (i, (de, en, pages, grid, current)) in [
            (
                "Kreuzbruch 16 Seiten",
                "Right-angle fold, 16 pages",
                "16",
                "4 × 2",
                true,
            ),
            (
                "Kreuzbruch 8 Seiten",
                "Right-angle fold, 8 pages",
                "8",
                "2 × 2",
                false,
            ),
            (
                "Parallelfalz 8 Seiten",
                "Parallel fold, 8 pages",
                "8",
                "4 × 1",
                false,
            ),
            (
                "Wickelfalz 6 Seiten",
                "Letter fold, 6 pages",
                "6",
                "3 × 1",
                false,
            ),
            (
                "Zickzackfalz 8 Seiten",
                "Z-fold, 8 pages",
                "8",
                "4 × 1",
                false,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let title = tr(de, en);
            let response = widgets::card(
                ui,
                ("fold-scheme", i),
                ui.available_width() - 6.0,
                current,
                title,
                |ui| {
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                        paint_sheet_pictogram(ui.painter(), rect, None, &t);
                        ui.vertical(|ui| {
                            ui.label(widgets::strong(title, size::SM));
                            ui.label(widgets::secondary(
                                ui,
                                format!(
                                    "{pages} {} · {grid} · {}",
                                    tr("Seiten", "pages"),
                                    tr("Eingebaut", "Built in")
                                ),
                            ));
                        });
                    });
                },
            );
            let _ = response;
            ui.add_space(4.0);
        }
    });
}

/// "Falzschema-Editor": sheet plan, fold sequence and properties.
pub fn fold_editor(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(widgets::strong(
            tr("Kreuzbruch 16 Seiten", "Right-angle fold, 16 pages"),
            size::MD,
        ));
        if let Some(i) = widgets::segmented(
            ui,
            tr("Seite", "Side"),
            &[tr("Vorder", "Front"), tr("Rück", "Back")],
            st.fold_side,
        ) {
            st.fold_side = i;
        }
        ui.label(widgets::secondary(ui, tr("Schritt 3 von 4", "Step 3 of 4")));
    });
    let avail = ui.available_size();
    let (rect, response) =
        ui.allocate_exact_size(vec2(avail.x, (avail.y - 4.0).max(60.0)), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, tr("Planobogen", "Sheet plan")));
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, t.canvas_bg);
    // The plan sheet: 4 × 2 cells with folio, head triangle and numbered fold lines.
    // The lowest 24 px of the plan area hold the caption.
    let plan = Rect::from_min_max(rect.min, rect.max - vec2(0.0, 24.0));
    let sheet = {
        let w = (plan.width() - 24.0)
            .min((plan.height() - 24.0) * 1.4)
            .max(40.0);
        Rect::from_center_size(plan.center(), vec2(w, w / 1.4))
    };
    painter.rect_filled(sheet, CornerRadius::ZERO, t.paper);
    let cell = vec2(sheet.width() / 4.0, sheet.height() / 2.0);
    let folios: [[u8; 4]; 2] = if st.fold_side == 0 {
        [[5, 12, 9, 8], [4, 13, 16, 1]]
    } else {
        [[7, 10, 11, 6], [2, 15, 14, 3]]
    };
    for (r, rowv) in folios.iter().enumerate() {
        for (c, folio) in rowv.iter().enumerate() {
            let min = sheet.min + vec2(c as f32 * cell.x, r as f32 * cell.y);
            let cell_rect = Rect::from_min_size(min, cell);
            let [rr, g, b] = sample::page_color(*folio);
            painter.rect_filled(
                cell_rect.shrink(1.0),
                CornerRadius::ZERO,
                Color32::from_rgb(rr, g, b),
            );
            let ink = crate::sheet_paint::text_on(Color32::from_rgb(rr, g, b));
            painter.text(
                cell_rect.center(),
                Align2::CENTER_CENTER,
                folio.to_string(),
                tokens::semibold_font((cell.y * 0.4).clamp(8.0, 40.0)),
                ink,
            );
            let head = if r == 0 {
                [
                    cell_rect.center_bottom() + vec2(-5.0, -4.0),
                    cell_rect.center_bottom() + vec2(5.0, -4.0),
                    cell_rect.center_bottom() + vec2(0.0, -11.0),
                ]
            } else {
                [
                    cell_rect.center_top() + vec2(-5.0, 4.0),
                    cell_rect.center_top() + vec2(5.0, 4.0),
                    cell_rect.center_top() + vec2(0.0, 11.0),
                ]
            };
            painter.add(Shape::convex_polygon(head.to_vec(), ink, Stroke::NONE));
        }
    }
    let fold = Stroke::new(1.5, Color32::from_rgb(0xd5, 0x5e, 0x00));
    for (n, x) in [
        (2, sheet.center().x),
        (3, sheet.left() + cell.x),
        (3, sheet.right() - cell.x),
    ] {
        painter.extend(Shape::dashed_line(
            &[pos2(x, sheet.top()), pos2(x, sheet.bottom())],
            fold,
            6.0,
            4.0,
        ));
        painter.text(
            pos2(x + 3.0, sheet.top() + 10.0),
            Align2::LEFT_CENTER,
            n.to_string(),
            FontId::proportional(size::SM),
            Color32::from_rgb(0xd5, 0x5e, 0x00),
        );
    }
    painter.extend(Shape::dashed_line(
        &[
            pos2(sheet.left(), sheet.center().y),
            pos2(sheet.right(), sheet.center().y),
        ],
        fold,
        6.0,
        4.0,
    ));
    painter.text(
        sheet.left_center() + vec2(3.0, -10.0),
        Align2::LEFT_CENTER,
        "1",
        FontId::proportional(size::SM),
        Color32::from_rgb(0xd5, 0x5e, 0x00),
    );
    painter.text(
        rect.left_bottom() + vec2(8.0, -8.0),
        Align2::LEFT_BOTTOM,
        tr(
            "Strichlinie: Falz mit Nummer der Falzfolge",
            "Dashed line: fold with its number in the sequence",
        ),
        FontId::proportional(size::SM),
        Color32::WHITE,
    );
}

/// "3D-Falzvorschau": a static drawing of a half-folded sheet with a step slider.
pub fn fold_3d(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        if let Some(i) = widgets::segmented(
            ui,
            tr("Modus", "Mode"),
            &[tr("Falten", "Folding"), tr("Leseexemplar", "Reader copy")],
            st.fold_mode,
        ) {
            st.fold_mode = i;
        }
    });
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let label = ui.label(widgets::secondary(ui, tr("Falzschritt", "Fold step")));
        let slider = ui
            .add(
                egui::Slider::new(&mut st.fold_step, 0.0..=4.0)
                    .step_by(1.0)
                    .show_value(true),
            )
            .labelled_by(label.id);
        slider.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::Slider, true, tr("Falzschritt", "Fold step"));
            info.value = Some(f64::from(st.fold_step));
            info
        });
    });
    let avail = ui.available_size();
    let (rect, response) =
        ui.allocate_exact_size(vec2(avail.x, (avail.y - 24.0).max(60.0)), Sense::hover());
    response.widget_info(|| {
        WidgetInfo::labeled(Role::Image, true, tr("3D-Falzvorschau", "3D fold preview"))
    });
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, t.canvas_bg);
    // Folding progress: the right half rotates over the centre line by `fold_step / 4`.
    let k = (st.fold_step / 4.0).clamp(0.0, 1.0);
    let h = (rect.height() * 0.5).min(rect.width() * 0.45);
    let w = h * 0.7;
    let base = rect.center() + vec2(0.0, h * 0.2);
    let left = [
        base + vec2(-w, 0.0),
        base,
        base + vec2(0.0, -h),
        base + vec2(-w, -h * 0.92),
    ];
    painter.add(Shape::convex_polygon(
        left.to_vec(),
        t.paper,
        Stroke::new(1.0, Color32::from_gray(120)),
    ));
    let fold_w = w * (1.0 - 2.0 * k);
    let lift = h * 0.08 * (1.0 - (2.0 * k - 1.0).abs());
    let right = [
        base,
        base + vec2(fold_w, -lift),
        base + vec2(fold_w, -h * 0.92 - lift),
        base + vec2(0.0, -h),
    ];
    painter.add(Shape::convex_polygon(
        right.to_vec(),
        if k > 0.5 {
            Color32::from_gray(228)
        } else {
            Color32::from_gray(245)
        },
        Stroke::new(1.0, Color32::from_gray(120)),
    ));
    painter.text(
        rect.left_bottom() + vec2(8.0, -6.0),
        Align2::LEFT_BOTTOM,
        tr(
            "Beispielansicht, keine Berechnung",
            "Sample view, no calculation",
        ),
        FontId::proportional(size::SM),
        Color32::WHITE,
    );
}

/// "Signaturplan".
pub fn signature_plan(ui: &mut Ui, _st: &mut State) {
    scroll(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(widgets::secondary(ui, tr("Plan", "Plan")));
            ui.label(tr("Automatisch", "Automatic"));
        });
        kv(
            ui,
            tr("Vakatseiten", "Blank pages"),
            tr("am Ende", "at the end"),
        );
        kv(
            ui,
            tr("Sammeln", "Collect"),
            tr("Ineinanderstecken", "Inserting"),
        );
        ui.add_space(6.0);
        table(
            ui,
            "sigplan",
            &[
                tr("Nr.", "No."),
                tr("Bogen", "Sheet"),
                tr("Falzschema", "Fold scheme"),
                tr("Seiten", "Pages"),
                tr("Vakat", "Blank"),
                tr("Bundzuwachs außen/innen", "Creep outer/inner"),
            ],
            &[
                row(&[
                    "1",
                    tr("Bogen 1", "Sheet 1"),
                    tr("Kreuzbruch 16", "Right-angle 16"),
                    "1–8, 25–32",
                    "0",
                    "0,0 / 0,2 mm",
                ]),
                row(&[
                    "2",
                    tr("Bogen 2", "Sheet 2"),
                    tr("Kreuzbruch 16", "Right-angle 16"),
                    "9–24",
                    "0",
                    "0,3 / 0,5 mm",
                ]),
            ],
        );
    });
}

/// "Bundzuwachs".
pub fn creep(ui: &mut Ui, _st: &mut State) {
    scroll(ui, |ui| {
        kv(
            ui,
            tr("Methode", "Method"),
            tr("Verschieben, Nullpunkt außen", "Shift, zero leaf outside"),
        );
        kv(
            ui,
            tr("Betrag", "Amount"),
            tr(
                "aus Papier, Faktor 1,0, linear",
                "from paper, factor 1.0, linear",
            ),
        );
        kv(
            ui,
            tr("Blattdicke", "Leaf thickness"),
            tr(
                "0,1 mm aus Papier „Bilderdruck gestrichen 135 g/m²“",
                "0.1 mm from paper “Coated 135 gsm”",
            ),
        );
        ui.add_space(6.0);
        table(
            ui,
            "creep",
            &[
                tr("Tiefe", "Depth"),
                tr("Blatt", "Leaf"),
                tr("Betrag", "Amount"),
                tr("Verschiebung", "Shift"),
            ],
            &[
                row(&["0", "1/2 · 31/32", "0,0 mm", "0,0 mm"]),
                row(&["1", "3/4 · 29/30", "0,1 mm", "0,1 mm"]),
                row(&["2", "5/6 · 27/28", "0,2 mm", "0,2 mm"]),
                row(&["3", "7/8 · 25/26", "0,3 mm", "0,3 mm"]),
            ],
        );
    });
}

// --- Output ----------------------------------------------------------------------------------

/// "Schnittplan".
pub fn cut_plan(ui: &mut Ui, _st: &mut State) {
    scroll(ui, |ui| {
        ui.label(widgets::strong(
            tr("Form 2 · Bogen 1–2", "Form 2 · sheets 1–2"),
            size::MD,
        ));
        ui.add_space(4.0);
        table(
            ui,
            "cutplan",
            &[
                tr("Nr.", "No."),
                tr("Richtung", "Direction"),
                tr("Maß ab Sattel", "Measure from saddle"),
                tr("Wenden", "Turn"),
                tr("Abfall", "Waste"),
            ],
            &[
                row(&[
                    "1",
                    tr("senkrecht", "vertical"),
                    "148,00 mm",
                    tr("–", "–"),
                    "—",
                ]),
                row(&[
                    "2",
                    tr("senkrecht", "vertical"),
                    "296,00 mm",
                    tr("–", "–"),
                    "—",
                ]),
                row(&[
                    "3",
                    tr("waagerecht", "horizontal"),
                    "216,00 mm",
                    "↻ 90°",
                    "3,0 mm",
                ]),
                row(&[
                    "4",
                    tr("waagerecht", "horizontal"),
                    "432,00 mm",
                    "—",
                    "3,0 mm",
                ]),
            ],
        );
        ui.add_space(4.0);
        note(ui, tr("4 Schnitte · 1 Wendung", "4 cuts · 1 turn"));
        button_row(ui, &["CSV", "DXF", "SVG", "PDF"]);
    });
}

/// "Statistik & Kosten".
pub fn stats(ui: &mut Ui, _st: &mut State) {
    scroll(ui, |ui| {
        heading(ui, tr("Kennzahlen", "Key figures"));
        table(
            ui,
            "stats",
            &[tr("Größe", "Figure"), tr("Wert", "Value")],
            &[
                row(&[tr("Bögen", "Sheets"), "2"]),
                row(&[tr("Platten/Formen", "Plates/forms"), "4"]),
                row(&[tr("Bedruckte Seiten", "Printed sides"), "4"]),
                row(&[
                    tr("Bogenausnutzung", "Sheet utilisation"),
                    tr("87,3 %", "87.3%"),
                ]),
                row(&[tr("Abfallfläche", "Waste area"), tr("0,12 m²", "0.12 m²")]),
                row(&[tr("Schnitte", "Cuts"), "4"]),
                row(&[tr("Vakatseiten", "Blank pages"), "0"]),
                row(&[tr("Falzbögen", "Signatures"), "2"]),
            ],
        );
        heading(ui, tr("Kosten", "Cost"));
        note(
            ui,
            tr(
                "Kosten nicht berechenbar: Preise in Presse und Papier pflegen.",
                "Cost unavailable: maintain prices in press and paper.",
            ),
        );
    });
}

// --- Automation ------------------------------------------------------------------------------

/// "Hotfolder".
pub fn hotfolders(ui: &mut Ui, _st: &mut State) {
    let t = tokens::current(ui.ctx());
    scroll(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("●").color(t.success));
            ui.label(tr(
                "Dienst läuft · Besitzer: Systemdienst",
                "Service running · owner: system service",
            ));
        });
        button_row(
            ui,
            &[
                tr("Dienst stoppen", "Stop service"),
                tr("Neuer Hotfolder", "New hotfolder"),
            ],
        );
        ui.add_space(6.0);
        for (i, (name, folder, pending, errors, ok)) in [
            ("Broschüren", "~/Eingang/Broschueren", 1, 0, true),
            ("Visitenkarten", "~/Eingang/Karten", 0, 2, false),
        ]
        .into_iter()
        .enumerate()
        {
            widgets::card(
                ui,
                ("hotfolder", i),
                ui.available_width() - 6.0,
                i == 0,
                name,
                |ui| {
                    ui.horizontal(|ui| {
                        if ok {
                            ui.label(RichText::new("✓").color(t.success));
                            ui.label(widgets::secondary(ui, tr("bereit", "ready")));
                        } else {
                            ui.label(RichText::new("⚠").color(t.warning));
                            ui.label(
                                RichText::new(tr("Fehler", "errors"))
                                    .size(size::SM)
                                    .color(t.warning),
                            );
                        }
                    });
                    ui.label(widgets::strong(name, size::MD));
                    ui.label(widgets::secondary(ui, folder));
                    ui.label(widgets::secondary(
                        ui,
                        format!(
                            "{pending} {} · {errors} {}",
                            tr("wartend", "waiting"),
                            tr("Fehler in 24 h", "errors in 24 h")
                        ),
                    ));
                },
            );
            ui.add_space(6.0);
        }
    });
}

/// "Regel-Editor".
pub fn rule_editor(ui: &mut Ui, _st: &mut State) {
    scroll(ui, |ui| {
        ui.label(widgets::strong("Broschüren", size::MD));
        for (title, rows) in [
            (
                tr("Allgemein", "General"),
                vec![
                    (tr("Name", "Name"), "Broschüren"),
                    (tr("Aktiv", "Active"), tr("ja", "yes")),
                ],
            ),
            (
                tr("Eingang", "Input"),
                vec![
                    (tr("Ordner", "Folder"), "~/Eingang/Broschueren"),
                    (tr("Filter", "Filter"), "*.pdf"),
                    (
                        tr("Stabilität", "Stability"),
                        tr("2 s unverändert", "2 s unchanged"),
                    ),
                ],
            ),
            (
                tr("Vorlage", "Template"),
                vec![
                    (
                        tr("Vorlage", "Template"),
                        tr("Broschüre, Rückstich", "Booklet, saddle stitch"),
                    ),
                    (tr("Ausgabeprofil", "Output profile"), "PDF/X-4"),
                ],
            ),
            (
                tr("Ausgabe", "Output"),
                vec![
                    (tr("Ordner", "Folder"), "~/Ausgabe"),
                    (tr("Muster", "Pattern"), "{auftrag}_{bogen:02}_{seite}.pdf"),
                ],
            ),
        ] {
            heading(ui, title);
            for (k, v) in rows {
                kv(ui, k, v);
            }
        }
        heading(ui, tr("Prüfung", "Validation"));
        status_line(ui, true, tr("Die Regel ist gültig.", "The rule is valid."));
        button_row(
            ui,
            &[
                tr("Datei testen …", "Test file…"),
                tr("Speichern", "Save"),
                tr("Verwerfen", "Discard"),
            ],
        );
    });
}

/// "Warteschlange".
pub fn queue(ui: &mut Ui, _st: &mut State) {
    scroll(ui, |ui| {
        table(
            ui,
            "queue",
            &[
                tr("Hotfolder", "Hotfolder"),
                tr("Eingang", "Input"),
                tr("Zustand", "State"),
                tr("Versuch", "Attempt"),
                tr("Seit", "Since"),
            ],
            &[
                row(&[
                    "Broschüren",
                    "Broschuere_A5_innen.pdf",
                    tr("● läuft", "● running"),
                    "1",
                    "00:12",
                ]),
                row(&[
                    "Broschüren",
                    "Katalog_Teil2.pdf",
                    tr("◌ wartend", "◌ waiting"),
                    "–",
                    "00:03",
                ]),
            ],
        );
    });
}

/// "Protokoll".
pub fn log(ui: &mut Ui, _st: &mut State) {
    scroll(ui, |ui| {
        table(
            ui,
            "log",
            &[
                tr("Zeit", "Time"),
                tr("Hotfolder", "Hotfolder"),
                tr("Eingang", "Input"),
                tr("Zustand", "State"),
                tr("Dauer", "Duration"),
                tr("Meldungen", "Messages"),
            ],
            &[
                row(&[
                    "09:41",
                    "Broschüren",
                    "Heft_17.pdf",
                    tr("✓ fertig", "✓ done"),
                    "00:09",
                    "⚠ 1",
                ]),
                row(&[
                    "09:12",
                    "Visitenkarten",
                    "Karten_Mai.pdf",
                    tr("⚠ Fehler", "⚠ error"),
                    "00:02",
                    "⚠ 2",
                ]),
                row(&[
                    "08:55",
                    "Broschüren",
                    "Heft_16.pdf",
                    tr("✓ fertig", "✓ done"),
                    "00:08",
                    "–",
                ]),
            ],
        );
    });
}

/// "CLI-Befehlsgenerator".
pub fn cli_generator(ui: &mut Ui, _st: &mut State) {
    scroll(ui, |ui| {
        ui.label(
            RichText::new(
                "spork impose --template template.booklet-saddle --set finished=148x210mm \"Heft.pdf\" -o \"Ausgabe\"",
            )
            .monospace()
            .size(size::SM),
        );
        button_row(ui, &[tr("Kopieren", "Copy"), "--json", "--now"]);
    });
}

/// The "from a template" hexagon as a vector drawing (the glyph is not in the bundled fonts).
fn hexagon(ui: &mut Ui, colour: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(14.0), Sense::hover());
    icons::paint(ui.painter(), Icon::Hexagon, rect, colour, 1.5);
}
