// SPDX-License-Identifier: GPL-3.0-or-later

//! The inspector (spec section 5): context tabs, path bar, sections, fields with provenance.

use egui::{
    Align, CornerRadius, FontId, Key, Layout, Rect, Response, RichText, Role, Sense, Stroke,
    StrokeKind, Ui, WidgetInfo, accesskit, vec2,
};

use crate::geometry::Geometry;
use crate::lang::tr;
use crate::model::{Ctx, FieldId, Prov};
use crate::sample::{self, ADVANCED, CheckTarget, FIELDS, Kind};
use crate::state::{Cmd, State, spec};
use crate::texts;
use crate::tokens::{self, radius, size};
use crate::widgets;

/// One displayed row.
struct Row {
    section: &'static str,
    label: &'static str,
    ctx: Ctx,
    derived: Option<Derived>,
}

/// A row whose value is computed from the selection and cannot be typed.
struct Derived {
    value: String,
    prov: Prov,
    source: String,
    warn: Option<CheckTarget>,
    rotation_reset: bool,
}

fn derived(
    ctx: Ctx,
    section: &'static str,
    label: &'static str,
    value: impl Into<String>,
    prov: Prov,
    source: impl Into<String>,
) -> Row {
    Row {
        section,
        label,
        ctx,
        derived: Some(Derived {
            value: value.into(),
            prov,
            source: source.into(),
            warn: None,
            rotation_reset: false,
        }),
    }
}

fn warn_row(row: Row, target: CheckTarget) -> Row {
    Row {
        derived: row.derived.map(|d| Derived {
            warn: Some(target),
            prov: Prov::Warning,
            ..d
        }),
        ..row
    }
}

fn stateful(ctx: Ctx, f: &sample::FieldSpec) -> Row {
    Row {
        section: f.section,
        label: f.label,
        ctx,
        derived: None,
    }
}

fn mm(v: f32) -> String {
    format!("{v:.1} mm").replace('.', ",")
}

fn rows(st: &State) -> Vec<Row> {
    let ctx = st.selection.ctx;
    let sheet = st.selection.sheet;
    let mut out = Vec::new();
    match ctx {
        Ctx::Cell => {
            let cell = st.selection.cell.unwrap_or(0);
            let geo = st.geometry();
            let r = geo.cells[cell];
            let front = sample::front_page(sheet, cell);
            let back = sample::back_page(sheet, cell);
            let sec = "Nutzen";
            out.push(derived(
                ctx,
                sec,
                "Lage",
                texts::cell_location(sheet, cell),
                Prov::Computed,
                "",
            ));
            let front_row = derived(
                ctx,
                sec,
                "Vorderseite",
                texts::page_ref(front),
                Prov::Computed,
                "",
            );
            out.push(if front == sample::NO_BLEED_PAGE {
                warn_row(front_row, CheckTarget::Page17)
            } else {
                front_row
            });
            let back_row = derived(
                ctx,
                sec,
                "Rückseite",
                texts::page_ref(back),
                Prov::Computed,
                "",
            );
            out.push(if back == sample::NO_BLEED_PAGE {
                warn_row(back_row, CheckTarget::Page17)
            } else {
                back_row
            });
            out.push(derived(
                ctx,
                "Anordnung",
                "Drehung",
                if Geometry::rotated(cell) {
                    "180°"
                } else {
                    "0°"
                },
                Prov::Inherited,
                texts::SRC_LAYOUT.s(),
            ));
            out.push(derived(
                ctx,
                "Anordnung",
                "Position x",
                mm(r.min.x),
                Prov::Computed,
                "",
            ));
            out.push(derived(
                ctx,
                "Anordnung",
                "Position y",
                mm(r.min.y),
                Prov::Computed,
                "",
            ));
            out.push(derived(
                ctx,
                "Anordnung",
                "Anschnitt",
                st.fields.get((Ctx::Job, "Anschnitt")).committed.clone(),
                Prov::Inherited,
                texts::SRC_JOB.s(),
            ));
            if front == sample::NO_BLEED_PAGE || back == sample::NO_BLEED_PAGE {
                out.push(warn_row(
                    derived(
                        ctx,
                        "Anordnung",
                        "Quelle Anschnitt",
                        texts::BLEED_MISSING.s(),
                        Prov::Computed,
                        "",
                    ),
                    CheckTarget::Page17,
                ));
            }
        }
        Ctx::Page => {
            let page = st.selection.page;
            let sec = "Seite";
            out.push(derived(
                ctx,
                sec,
                "Seitenzahl",
                page.to_string(),
                Prov::Computed,
                "",
            ));
            out.push(derived(
                ctx,
                sec,
                "Quelle",
                sample::SOURCE_CONTENT,
                Prov::Computed,
                "",
            ));
            out.push(derived(
                ctx,
                sec,
                "Format",
                "148 × 210 mm",
                Prov::Computed,
                "",
            ));
            let placed = sample::cell_of_page(sheet_of(page), page).map_or_else(
                || "nicht platziert".to_owned(),
                |c| texts::cell_location(sheet_of(page), c),
            );
            out.push(derived(
                ctx,
                sec,
                "Platziert auf",
                placed,
                Prov::Computed,
                "",
            ));
            if page == sample::NO_BLEED_PAGE {
                out.push(warn_row(
                    derived(ctx, "Beschnitt", "Anschnitt", "0 mm", Prov::Computed, ""),
                    CheckTarget::Page17,
                ));
            } else {
                out.push(derived(
                    ctx,
                    "Beschnitt",
                    "Anschnitt",
                    "3 mm",
                    Prov::Computed,
                    texts::SRC_SOURCE.s(),
                ));
            }
            if page == sample::ROTATED_PAGE && st.fields.page32_rotated {
                let mut row = derived(ctx, "Beschnitt", "Drehung", "90°", Prov::Manual, "");
                if let Some(d) = row.derived.as_mut() {
                    d.rotation_reset = true;
                }
                out.push(row);
            } else {
                out.push(derived(
                    ctx,
                    "Beschnitt",
                    "Drehung",
                    "0°",
                    Prov::Computed,
                    "",
                ));
            }
        }
        _ => {
            for f in FIELDS.iter().filter(|f| f.ctx == ctx) {
                if ctx == Ctx::Sheet && f.label == "Formen" {
                    let usage = derived(
                        ctx,
                        "Kennzahlen",
                        "Nutzung",
                        sample::UTILISATION,
                        Prov::Computed,
                        "",
                    );
                    out.push(if sheet == 1 {
                        warn_row(usage, CheckTarget::Sheet2Usage)
                    } else {
                        usage
                    });
                }
                out.push(stateful(ctx, f));
                if ctx == Ctx::Sheet && f.label == "Bundsteg" {
                    out.push(derived(
                        ctx,
                        "Anordnung",
                        "Anschnitt",
                        st.fields.get((Ctx::Job, "Anschnitt")).committed.clone(),
                        Prov::Inherited,
                        texts::SRC_JOB.s(),
                    ));
                }
            }
        }
    }
    out
}

fn sheet_of(page: u8) -> usize {
    sample::sheet_of_page(page)
}

/// Shows the inspector.
pub fn show(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    context_tabs(ui, st);
    ui.add_space(4.0);
    path_bar(ui, st);
    ui.add_space(4.0);
    ui.separator();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .id_salt("inspector-scroll")
        .show(ui, |ui| {
            ui.add_space(4.0);
            let rows = rows(st);
            let mut index = 0;
            while index < rows.len() {
                let section = rows[index].section;
                let end = rows[index..]
                    .iter()
                    .position(|r| r.section != section)
                    .map_or(rows.len(), |n| index + n);
                section_ui(ui, st, section, &rows[index..end]);
                index = end;
            }
            ui.add_space(8.0);
            legend(ui, &t);
        });
}

fn context_tabs(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
        for ctx in Ctx::ALL {
            let name = texts::ctx_name(ctx);
            let active = st.selection.ctx == ctx;
            let galley = ui.painter().layout_no_wrap(
                name.to_owned(),
                if active {
                    tokens::semibold_font(size::SM)
                } else {
                    FontId::proportional(size::SM)
                },
                t.text_primary,
            );
            let (rect, response) =
                ui.allocate_exact_size(vec2(galley.size().x + 16.0, 26.0), Sense::click());
            response.widget_info(|| WidgetInfo::selected(Role::Tab, true, active, name));
            if response.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(radius::FIELD), t.surface_3);
            }
            ui.painter()
                .galley(rect.center() - galley.size() / 2.0, galley, t.text_primary);
            if active {
                ui.painter().line_segment(
                    [
                        rect.left_bottom() + vec2(4.0, -1.0),
                        rect.right_bottom() + vec2(-4.0, -1.0),
                    ],
                    Stroke::new(2.0, t.accent),
                );
            }
            if response.clicked() {
                st.set_ctx(ctx);
            }
        }
    });
}

fn path_bar(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    let sel = st.selection;
    let sheet = sel.sheet + 1;
    let mut parts: Vec<(String, Ctx)> = vec![(sample::JOB_NAME.to_owned(), Ctx::Job)];
    match sel.ctx {
        Ctx::Job => {}
        Ctx::Part => parts.push((texts::PART_NAME.s().to_owned(), Ctx::Part)),
        Ctx::Layout => parts.push((texts::LAYOUT_NAME.s().to_owned(), Ctx::Layout)),
        Ctx::Sheet | Ctx::Mark => {
            parts.push((texts::LAYOUT_NAME.s().to_owned(), Ctx::Layout));
            parts.push((texts::sheet_title(sel.sheet), Ctx::Sheet));
            if sel.ctx == Ctx::Mark {
                parts.push((texts::ctx_name(Ctx::Mark).to_owned(), Ctx::Mark));
            }
        }
        Ctx::Cell => {
            parts.push((texts::LAYOUT_NAME.s().to_owned(), Ctx::Layout));
            parts.push((format!("Bogen {sheet}"), Ctx::Sheet));
            parts.push((format!("Nutzen {}", sel.cell.unwrap_or(0) + 1), Ctx::Cell));
        }
        Ctx::Page => {
            parts.push((texts::PART_NAME.s().to_owned(), Ctx::Part));
            parts.push((format!("Seite {}", sel.page), Ctx::Page));
        }
        Ctx::Output => parts.push((texts::ctx_name(Ctx::Output).to_owned(), Ctx::Output)),
    }
    let accessible = parts
        .iter()
        .map(|(n, _)| n.as_str())
        .collect::<Vec<_>>()
        .join(" › ");
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.horizontal_wrapped(|ui| {
            for (i, (name, ctx)) in parts.iter().enumerate() {
                if i > 0 {
                    ui.label(RichText::new("›").color(t.text_secondary));
                }
                let last = i + 1 == parts.len();
                let text = RichText::new(name).size(size::SM).color(if last {
                    t.text_primary
                } else {
                    t.text_secondary
                });
                let response = ui.add(egui::Label::new(text).sense(Sense::click()));
                response.widget_info(|| {
                    WidgetInfo::labeled(
                        Role::Button,
                        true,
                        format!("{} {name}", texts::PATH_PREFIX.s()),
                    )
                });
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if response.clicked() {
                    st.set_ctx(*ctx);
                }
            }
        });
    });
    ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
        n.set_description(accessible);
    });
}

fn section_ui(ui: &mut Ui, st: &mut State, section: &'static str, rows: &[Row]) {
    let t = tokens::current(ui.ctx());
    let ctx = st.selection.ctx;
    let key = (ctx, section);
    if st.open_section == Some(key) {
        st.sections.insert(key, true);
        st.open_section = None;
    }
    let open = *st.sections.entry(key).or_insert(section != ADVANCED);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(
            Role::Button,
            true,
            format!("{} {section}", texts::SECTION_PREFIX.s()),
        );
        info.selected = Some(open);
        info
    });
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius::FIELD), t.surface_2);
    }
    ui.ctx()
        .accesskit_node_builder(response.id, |n| n.set_expanded(open));
    crate::icons::paint(
        ui.painter(),
        if open {
            crate::icons::Icon::ChevronDown
        } else {
            crate::icons::Icon::ChevronRight
        },
        Rect::from_center_size(rect.left_center() + vec2(10.0, 0.0), vec2(14.0, 14.0)),
        t.text_secondary,
        1.5,
    );
    ui.painter().text(
        rect.left_center() + vec2(24.0, 0.0),
        egui::Align2::LEFT_CENTER,
        section,
        tokens::semibold_font(size::MD),
        t.text_primary,
    );
    if response.clicked() {
        st.sections.insert(key, !open);
    }
    if open {
        for row in rows {
            field_row(ui, st, row);
        }
    }
    ui.add_space(4.0);
}

fn legend(ui: &mut Ui, t: &tokens::Tokens) {
    ui.separator();
    ui.label(widgets::strong(texts::LEGEND_TITLE.s(), size::SM));
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
        for (prov, name) in texts::legend() {
            let (rect, response) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            response.widget_info(|| {
                WidgetInfo::labeled(
                    Role::Label,
                    true,
                    format!("{} {name}", texts::LEGEND_PREFIX.s()),
                )
            });
            widgets::paint_prov_glyph(ui.painter(), rect.center(), prov, t);
            ui.label(RichText::new(name).size(size::XS).color(t.text_secondary));
            ui.add_space(8.0);
        }
    });
}

/// What a row looks like right now.
struct Shown {
    value: String,
    prov: Prov,
    source: String,
    calc: String,
    warn: Option<CheckTarget>,
    rotation_reset: bool,
    kind: Kind,
    stateful: bool,
}

fn shown(st: &State, row: &Row) -> Shown {
    let id = (row.ctx, row.label);
    if let Some(d) = &row.derived {
        return Shown {
            value: d.value.clone(),
            prov: d.prov,
            source: d.source.clone(),
            calc: if d.rotation_reset {
                "0°".to_owned()
            } else {
                String::new()
            },
            warn: d.warn,
            rotation_reset: d.rotation_reset,
            kind: Kind::Readout,
            stateful: false,
        };
    }
    let spec = spec(id).expect("row is in the sample table");
    let s = st.fields.get(id);
    Shown {
        value: s.buffer.clone(),
        prov: s.prov,
        source: spec.source.to_owned(),
        calc: spec.calc.to_owned(),
        warn: None,
        rotation_reset: false,
        kind: spec.kind,
        stateful: true,
    }
}

fn field_row(ui: &mut Ui, st: &mut State, row: &Row) {
    let t = tokens::current(ui.ctx());
    let id: FieldId = (row.ctx, row.label);
    let info = shown(st, row);
    let tip = texts::prov_tooltip(info.prov, &info.source, &info.calc, info.warn);
    let mut input_response: Option<Response> = None;
    let mut label_id = None;
    let display = texts::field_label(row.label);
    // A narrow dock puts the label above the input (U3).
    let narrow = ui.available_width() < 280.0;
    let mut stacked_label = None;
    if narrow {
        let l = ui.add(egui::Label::new(widgets::secondary(ui, &display)).truncate());
        stacked_label = Some(l.id);
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let label_widget = if let Some(id) = stacked_label {
            id
        } else {
            ui.allocate_ui_with_layout(
                vec2(104.0, 24.0),
                Layout::left_to_right(Align::Center),
                |ui| ui.add(egui::Label::new(widgets::secondary(ui, &display)).truncate()),
            )
            .inner
            .id
        };
        label_id = Some(label_widget);
        let symbol = widgets::provenance_symbol(ui, info.prov, &tip, &display);
        if symbol.clicked() {
            match info.prov {
                Prov::Manual if info.rotation_reset => st.fields.reset_page_rotation(),
                Prov::Manual => st.fields.reset(id),
                Prov::Preset | Prov::Inherited => {
                    st.shown_source = if st.shown_source == Some(id) {
                        None
                    } else {
                        Some(id)
                    };
                }
                Prov::Warning => {
                    if let Some(target) = info.warn {
                        st.cmds.push(Cmd::Jump(target));
                    }
                }
                Prov::None | Prov::Computed => {}
            }
        }
        let width = ui.available_width().max(60.0);
        let response = match info.kind {
            Kind::Length if info.stateful => length_input(ui, st, id, width, label_widget),
            Kind::Choice(options) if info.stateful => {
                choice_input(ui, st, id, options, width, &display)
            }
            _ => readout(ui, &info.value, width, label_widget, &t),
        };
        // Field states (U3): invalid, draft, overridden; read out with the provenance.
        let state = if info.stateful {
            field_state(st, id, &response)
        } else {
            FieldState::Readable
        };
        paint_state(ui, &response, state, &t);
        if info.prov == Prov::Manual {
            ui.ctx().accesskit_node_builder(response.id, |n| {
                n.set_description(tr("manuell überschrieben", "manually overridden"));
            });
        }
        input_response = Some(response);
    });
    let _ = label_id;
    if row.label == "Druckart" && info.stateful {
        work_style_help(ui, st.fields.get(id).committed.as_str(), &t);
    }
    if let Some(response) = &input_response
        && st.focus_field == Some(id)
    {
        response.request_focus();
        response.scroll_to_me(None);
        st.focus_field = None;
    }
    if info.stateful
        && let Some(error) = st.fields.get(id).error.clone()
    {
        ui.horizontal(|ui| {
            ui.add_space(128.0);
            let line = ui.colored_label(t.danger, format!("⚠ {error}"));
            if let Some(r) = &input_response {
                let line_id = line.id;
                ui.ctx().accesskit_node_builder(r.id, |n| {
                    n.set_invalid(accesskit::Invalid::True);
                    n.set_error_message(line_id.accesskit_id());
                });
            }
        });
    }
    if st.shown_source == Some(id) && !info.source.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(128.0);
            ui.label(
                RichText::new(texts::source_note(info.prov, &info.source))
                    .size(size::XS)
                    .color(t.info),
            );
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FieldState {
    Readable,
    Editable,
    Draft,
    Invalid,
    Overridden,
}

fn field_state(st: &State, id: FieldId, response: &Response) -> FieldState {
    let s = st.fields.get(id);
    if s.error.is_some() {
        FieldState::Invalid
    } else if response.has_focus() && s.buffer != s.committed {
        FieldState::Draft
    } else if s.prov == Prov::Manual {
        FieldState::Overridden
    } else if spec(id).is_some_and(|f| matches!(f.kind, Kind::Readout)) {
        FieldState::Readable
    } else {
        FieldState::Editable
    }
}

/// Outline by state: invalid red, draft dashed, overridden in the accent colour.
fn paint_state(ui: &Ui, response: &Response, state: FieldState, t: &tokens::Tokens) {
    let rect = response.rect;
    let painter = ui.painter();
    match state {
        FieldState::Invalid => {
            painter.rect_stroke(
                rect,
                CornerRadius::same(radius::FIELD),
                Stroke::new(2.0, t.danger),
                StrokeKind::Inside,
            );
        }
        FieldState::Draft => {
            let pts = [
                rect.left_top(),
                rect.right_top(),
                rect.right_bottom(),
                rect.left_bottom(),
                rect.left_top(),
            ];
            painter.extend(egui::Shape::dashed_line(
                &pts,
                Stroke::new(1.5, t.text_secondary),
                4.0,
                3.0,
            ));
        }
        FieldState::Overridden => {
            painter.line_segment(
                [
                    rect.left_top() + vec2(0.0, 2.0),
                    rect.left_bottom() - vec2(0.0, 2.0),
                ],
                Stroke::new(3.0, t.accent),
            );
        }
        FieldState::Readable | FieldState::Editable => {}
    }
}

/// Axis of a work style for the pictogram: none, vertical (turn) or horizontal (tumble).
fn work_style_axis(index: usize) -> Option<(bool, bool)> {
    match index {
        1 => Some((true, false)),
        2 => Some((false, false)),
        _ => None,
    }
}

/// Short help for the chosen work style with its pictogram (U10): the same asymmetric sheet
/// corner on all work styles, plus the turning axis where one applies.
fn work_style_help(ui: &mut Ui, current: &str, t: &tokens::Tokens) {
    let index = sample::PRINT_TYPES
        .iter()
        .position(|p| *p == current)
        .unwrap_or(0);
    let (text, name) = match index {
        1 => (
            tr(
                "Umschlagen: Wendeachse senkrecht, Greifer bleibt, Anlage wechselt die Seite.",
                "Work and turn: vertical turning axis, gripper edge stays, side lay changes sides.",
            ),
            tr("Umschlagen", "Work and turn"),
        ),
        2 => (
            tr(
                "Umstülpen: Wendeachse waagerecht, Anlage bleibt, Greifer wechselt.",
                "Work and tumble: horizontal turning axis, side lay stays, gripper edge changes.",
            ),
            tr("Umstülpen", "Work and tumble"),
        ),
        _ => (
            tr(
                "Schön- und Widerdruck: eigene Platten, keine Wendeachse.",
                "Sheetwise: separate plates, no turning axis.",
            ),
            tr("Schön- und Widerdruck", "Sheetwise"),
        ),
    };
    ui.horizontal(|ui| {
        ui.add_space(128.0);
        let (rect, response) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, name));
        crate::domain::paint_sheet_pictogram(ui.painter(), rect, work_style_axis(index), t);
        ui.add(egui::Label::new(RichText::new(text).size(size::XS).color(t.text_secondary)).wrap());
    });
}

fn length_input(ui: &mut Ui, st: &mut State, id: FieldId, width: f32, label: egui::Id) -> Response {
    let edit_id = ui.make_persistent_id(("field", id));
    let had_focus = ui.memory(|m| m.has_focus(edit_id) || m.had_focus_last_frame(edit_id));
    let escape = had_focus && ui.input(|i| i.key_pressed(Key::Escape));
    if escape {
        st.fields.revert(id);
    }
    let font = if had_focus {
        FontId::monospace(size::MD)
    } else {
        FontId::proportional(size::MD)
    };
    let buffer = &mut st.fields.get_mut(id).buffer;
    let response = ui
        .add(
            egui::TextEdit::singleline(buffer)
                .id(edit_id)
                .font(font)
                .desired_width(width),
        )
        .labelled_by(label);
    if response.lost_focus() && !escape {
        let entered = ui.input(|i| i.key_pressed(Key::Enter));
        st.fields.commit(id);
        if st.fields.get(id).error.is_some() && entered {
            response.request_focus();
        }
    }
    response
}

fn choice_input(
    ui: &mut Ui,
    st: &mut State,
    id: FieldId,
    options: &'static [&'static str],
    width: f32,
    name: &str,
) -> Response {
    let current = st.fields.get(id).committed.clone();
    let mut chosen: Option<&str> = None;
    let combo = egui::ComboBox::from_id_salt(("combo", id))
        .selected_text(current.clone())
        .width(width - 14.0)
        .show_ui(ui, |ui| {
            for (i, option) in options.iter().enumerate() {
                ui.horizontal(|ui| {
                    if name == texts::field_label("Druckart") {
                        let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                        let t = tokens::current(ui.ctx());
                        crate::domain::paint_sheet_pictogram(
                            ui.painter(),
                            rect,
                            work_style_axis(i),
                            &t,
                        );
                    }
                    if ui.selectable_label(*option == current, *option).clicked() {
                        chosen = Some(option);
                    }
                });
            }
        });
    combo.response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::ComboBox, true, name);
        info.current_text_value = Some(current.clone());
        info
    });
    if let Some(option) = chosen {
        st.fields.get_mut(id).buffer = option.to_owned();
        st.fields.commit(id);
    }
    combo.response
}

fn readout(ui: &mut Ui, value: &str, width: f32, label: egui::Id, t: &tokens::Tokens) -> Response {
    let mut shown = value.to_owned();
    ui.add(
        egui::TextEdit::singleline(&mut shown)
            .desired_width(width)
            .text_color(t.text_primary),
    )
    .labelled_by(label)
}
