// SPDX-License-Identifier: GPL-3.0-or-later

//! The canvas panel: sheet view with rulers, dimension chains, selection, zoom, pan and the
//! mini navigator, all drawn with the egui painter.

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Key, Modifiers, PointerButton, Pos2, Rect,
    RichText, Role, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use crate::geometry::{Geometry, Xform};
use crate::icons::{self, Icon};
use crate::lang::tr;
use crate::model::{Ctx, Region, Side, SideView, Tool};
use crate::sample::{SHEET_COUNT, SHEET_H, SHEET_W};
use crate::sheet_paint::{self, Detail, SheetPaint};
use crate::state::{Cmd, Dim, State};
use crate::texts;
use crate::tokens::{self, Tokens, size};
use crate::view::{Overlay, ViewMode};
use crate::widgets;

const RULER: f32 = 20.0;
const SHEET_GAP: f32 = 60.0;
const MIN_ZOOM: f32 = 0.2;
const MAX_ZOOM: f32 = 40.0;

/// Content bounds (mm) for the shown sides.
fn bounds(side: SideView) -> Rect {
    let width = if side == SideView::SideBySide {
        2.0 * SHEET_W + SHEET_GAP
    } else {
        SHEET_W
    };
    Rect::from_min_size(Pos2::ZERO, vec2(width, SHEET_H))
}

/// The shown sides with their x offset in content coordinates.
fn shown(side: SideView) -> Vec<(Side, f32)> {
    match side {
        SideView::Front | SideView::SeeThrough => vec![(Side::Front, 0.0)],
        SideView::Back => vec![(Side::Back, 0.0)],
        SideView::SideBySide => vec![(Side::Front, 0.0), (Side::Back, SHEET_W + SHEET_GAP)],
    }
}

fn pill_text(dim: Dim, value: &str, zoom: f32) -> String {
    if zoom >= 1.6 {
        format!("{} {value}", texts::dim_name(dim))
    } else {
        value.to_owned()
    }
}

/// Shows the canvas panel.
pub fn show(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    header(ui, st);

    let avail = ui.available_size();
    let id = ui.make_persistent_id("canvas-area");
    let (rect, _) = ui.allocate_exact_size(avail, Sense::hover());
    let response = ui.interact(
        rect,
        id,
        Sense::click_and_drag().union(Sense::focusable_noninteractive()),
    );
    st.regions_now.push((Region::Canvas, response.id));
    if !ui.is_rect_visible(rect) || rect.width() < 60.0 || rect.height() < 60.0 {
        return;
    }
    let content = Rect::from_min_max(rect.min + vec2(RULER, RULER), rect.max);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, t.canvas_bg);

    // Camera.
    let b = bounds(st.canvas.side);
    if st.canvas.fit {
        let margin = 40.0;
        let zoom = ((content.width() - margin) / b.width())
            .min((content.height() - margin) / b.height())
            .clamp(MIN_ZOOM, MAX_ZOOM);
        st.canvas.zoom = zoom;
        st.canvas.center = b.center().to_vec2();
    }
    let space = ui.input(|i| i.key_down(Key::Space));
    let panning = response.dragged_by(PointerButton::Middle)
        || (response.dragged_by(PointerButton::Primary) && (space || st.canvas.tool == Tool::Hand));
    if panning {
        let d = response.drag_delta();
        st.canvas.center -= d / st.canvas.zoom;
        st.canvas.fit = false;
    }
    if response.hovered()
        && let Some(pointer) = ui.input(|i| i.pointer.hover_pos())
        && content.contains(pointer)
    {
        let (wheel, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let factor = pinch * (wheel * 0.0015).exp();
        if (factor - 1.0).abs() > 1e-5 {
            zoom_at(st, content, pointer, factor);
        }
    }
    if panning || space || st.canvas.tool == Tool::Hand {
        ui.ctx().set_cursor_icon(if panning {
            CursorIcon::Grabbing
        } else {
            CursorIcon::Grab
        });
    } else if st.canvas.tool == Tool::Zoom {
        ui.ctx().set_cursor_icon(CursorIcon::ZoomIn);
    }

    let geo = st.geometry();
    let marks = (
        st.fields.mm((Ctx::Mark, "Länge")),
        st.fields.mm((Ctx::Mark, "Abstand zum Anschnitt")),
    );
    let view_center = content.center();
    let xform_for = |st: &State, offset: f32| Xform {
        origin: view_center + (vec2(offset, 0.0) - st.canvas.center) * st.canvas.zoom,
        scale: st.canvas.zoom,
    };

    // Pointer: hover and click.
    let pointer = ui
        .input(|i| i.pointer.hover_pos())
        .filter(|p| content.contains(*p));
    let mut hovered: Option<(Side, usize)> = None;
    st.canvas.hover_mm = None;
    let sides = shown(st.canvas.side);
    if response.hovered()
        && let Some(p) = pointer
    {
        for &(side, offset) in &sides {
            let mm = xform_for(st, offset).inv(p);
            if geo.sheet.contains(mm) {
                st.canvas.hover_mm = Some(mm);
                if let Some(pos) = geo.hit(mm) {
                    hovered = Some((side, pos));
                }
            }
        }
    }
    let mut clicked_chain = false;

    // Draw the sheets.
    let clipped = ui.painter_at(content);
    let selection = st.selection;
    let sheet_index = selection.sheet.min(SHEET_COUNT - 1);
    for &(side, offset) in &sides {
        let x = xform_for(st, offset);
        let p = SheetPaint {
            geo: &geo,
            sheet: sheet_index,
            side,
            x,
            detail: Detail::Full,
            selected: selection
                .cell
                .filter(|_| matches!(selection.ctx, Ctx::Cell | Ctx::Page))
                .map(|c| sheet_paint::position_of_cell(side, c)),
            hovered: hovered.filter(|h| h.0 == side).map(|h| h.1),
            marks,
            overlays: st.overlays,
            ghost: false,
        };
        if st.canvas.side == SideView::SeeThrough {
            let back = SheetPaint {
                side: Side::Back,
                selected: None,
                hovered: None,
                ghost: true,
                ..p
            };
            sheet_paint::paint_sheet(&clipped, &back, &t);
        }
        sheet_paint::paint_sheet(&clipped, &p, &t);
        if st.canvas.side == SideView::SideBySide {
            let label = match side {
                Side::Front => texts::SIDE_FRONT_LONG.s(),
                Side::Back => texts::SIDE_BACK_LONG.s(),
            };
            clipped.text(
                x.pt(pos2(0.0, -4.0)),
                Align2::LEFT_BOTTOM,
                label,
                FontId::proportional(size::SM),
                Color32::WHITE,
            );
        }
        if st.overlays.contains(Overlay::Dimensions) {
            clicked_chain |= dimension_chains(ui, st, &geo, x, side, &t, content);
        }
    }

    // Click selects.
    if response.clicked()
        && !clicked_chain
        && let Some(p) = response.interact_pointer_pos()
        && content.contains(p)
    {
        match st.canvas.tool {
            Tool::Zoom => {
                let factor = if ui.input(|i| i.modifiers.shift) {
                    1.0 / 1.5
                } else {
                    1.5
                };
                zoom_at(st, content, p, factor);
            }
            Tool::Select | Tool::Assign | Tool::Transform => {
                if let Some((side, pos)) = hovered {
                    st.select_cell(sheet_index, sheet_paint::cell_of_position(side, pos));
                } else {
                    st.select_sheet(sheet_index);
                }
            }
            _ => {}
        }
    }

    hover_card(ui, st, hovered, sheet_index, content);
    keyboard(ui, st, &response);
    if st.overlays.contains(Overlay::Rulers) {
        rulers(ui, st, rect, content, &t);
    }
    if st.overlays.contains(Overlay::Navigator) {
        navigator(ui, st, content, &geo, &t);
    }

    st.canvas.zoom_percent = (st.canvas.zoom / (96.0 / 25.4) * 100.0).round() as u32;
    let selection_text = match (selection.cell, selection.ctx) {
        (Some(c), Ctx::Cell | Ctx::Page) => texts::cell_description(sheet_index, c),
        _ => texts::sheet_description(sheet_index),
    };
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Canvas, true, texts::PANEL_CANVAS.s());
        info.current_text_value = Some(selection_text.clone());
        info
    });
}

/// The hover card (`canvas.md` 8): appears after 500 ms of rest over a copy.
fn hover_card(
    ui: &mut Ui,
    st: &mut State,
    hovered: Option<(Side, usize)>,
    sheet: usize,
    content: Rect,
) {
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let tool_ok = matches!(
        st.canvas.tool,
        Tool::Select | Tool::Transform | Tool::Assign
    );
    let (Some((side, pos)), Some(pointer), true) = (hovered, pointer, tool_ok) else {
        st.canvas.hover_since = None;
        return;
    };
    let now = ui.input(|i| i.time);
    let moved = ui.input(|i| i.pointer.delta().length() > 0.0 || i.pointer.any_down())
        || ui.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        });
    let since = match st.canvas.hover_since {
        Some((time, at)) if !moved || at.distance(pointer) <= 4.0 => (time, at),
        _ => (now, pointer),
    };
    st.canvas.hover_since = Some(since);
    if now - since.0 < 0.5 {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
        return;
    }
    let t = tokens::current(ui.ctx());
    let page = sheet_paint::page_at(sheet, side, pos);
    let (file, src) = sheet_paint::source_of(page);
    let missing = page == crate::sample::NO_BLEED_PAGE;
    let side_name = match side {
        Side::Front => texts::SIDE_FRONT_LONG.s(),
        Side::Back => texts::SIDE_BACK_LONG.s(),
    };
    let rotation = if Geometry::rotated(pos) { 180 } else { 0 };
    let mut lines = vec![
        format!(
            "{} {page} · {} {} · {side_name}",
            tr("Seite", "Page"),
            tr("Nutzen", "Copy"),
            pos + 1
        ),
        format!("{file} {} {src} ✓", tr("S.", "p.")),
        format!("{}: 148 × 210 mm", tr("Seitenformat", "Page size")),
        format!(
            "{}: 100 % ({})",
            tr("Skalierung", "Scale"),
            tr("keine", "none")
        ),
        format!("{}: {rotation}°", tr("Drehung", "Rotation")),
        if missing {
            format!(
                "{}: {}",
                tr("Anschnitt", "Bleed"),
                tr("verfügbar 0 mm, genutzt 0 mm", "available 0 mm, used 0 mm")
            )
        } else {
            format!(
                "{}: {}",
                tr("Anschnitt", "Bleed"),
                tr("verfügbar 3 mm, genutzt 3 mm", "available 3 mm, used 3 mm")
            )
        },
    ];
    if sheet == 0 {
        lines.push(format!(
            "{}: {}",
            tr("Bundzuwachs", "Creep"),
            tr("0,4 mm", "0.4 mm")
        ));
    }
    if missing {
        lines.push(format!("⚠ {}", tr("Anschnitt fehlt", "Bleed is missing")));
    }
    let at = (pointer + vec2(14.0, 14.0)).min(content.max - vec2(250.0, 190.0));
    egui::Area::new(egui::Id::unique("hover-card"))
        .order(egui::Order::Tooltip)
        .fixed_pos(at)
        .interactable(false)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(t.surface_1)
                .stroke(Stroke::new(1.0, t.border_strong))
                .corner_radius(CornerRadius::same(tokens::radius::FIELD))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    for (i, line) in lines.iter().enumerate() {
                        if i == 0 {
                            ui.label(widgets::strong(line, size::MD));
                        } else {
                            ui.label(RichText::new(line).size(size::SM).color(t.text_secondary));
                        }
                    }
                });
        });
}

fn zoom_at(st: &mut State, content: Rect, pointer: Pos2, factor: f32) {
    let old = st.canvas.zoom;
    let new = (old * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    let anchor = st.canvas.center + (pointer - content.center()) / old;
    st.canvas.zoom = new;
    st.canvas.center = anchor - (pointer - content.center()) / new;
    st.canvas.fit = false;
}

fn header(ui: &mut Ui, st: &mut State) {
    let t = tokens::current(ui.ctx());
    egui::Frame::new()
        .fill(t.surface_1)
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                sheet_navigation(ui, st);
                ui.add_space(8.0);
                let current = match st.canvas.side {
                    SideView::Front => 0,
                    SideView::Back => 1,
                    SideView::SideBySide => 2,
                    SideView::SeeThrough => 3,
                };
                if let Some(i) = widgets::segmented(
                    ui,
                    texts::SIDE_GROUP.s(),
                    &[
                        texts::SIDE_FRONT.s(),
                        texts::SIDE_BACK.s(),
                        tr("nebeneinander", "Side by side"),
                        tr("durchscheinend", "See-through"),
                    ],
                    current,
                ) {
                    st.cmds.push(Cmd::Side(
                        [
                            SideView::Front,
                            SideView::Back,
                            SideView::SideBySide,
                            SideView::SeeThrough,
                        ][i],
                    ));
                }
                ui.add_space(8.0);
                egui::ComboBox::from_id_salt("view-mode")
                    .selected_text(st.view_mode.name())
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        for mode in ViewMode::ALL {
                            ui.selectable_value(&mut st.view_mode, mode, mode.name());
                        }
                    })
                    .response
                    .widget_info(|| {
                        WidgetInfo::labeled(Role::ComboBox, true, tr("Ansichtsmodus", "View mode"))
                    });
                ui.add_space(8.0);
                zoom_field(ui, st);
                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!(
                        "{}: {}",
                        tr("Einblendungen", "Overlays"),
                        st.overlays.label()
                    ))
                    .size(size::SM)
                    .color(t.text_secondary),
                );
            });
        });
}

/// Previous, number field "Bogen n von N" and next (U5).
fn sheet_navigation(ui: &mut Ui, st: &mut State) {
    if ui
        .add(egui::Button::new(RichText::new("◂").monospace()).min_size(vec2(24.0, 22.0)))
        .on_hover_text(texts::SHEET_PREVIOUS.s())
        .widget_info_name(texts::SHEET_PREVIOUS.s())
        .clicked()
    {
        st.cmds.push(Cmd::StepSheet(-1));
    }
    ui.label(widgets::strong(tr("Bogen", "Sheet"), size::MD));
    let id = ui.make_persistent_id("sheet-number");
    let focused = ui.memory(|m| m.has_focus(id));
    let mut text = if focused {
        st.sheet_jump.clone()
    } else {
        (st.selection.sheet + 1).to_string()
    };
    let response = ui.add(
        TextEdit::singleline(&mut text)
            .id(id)
            .desired_width(26.0)
            .align(Align2::CENTER_CENTER),
    );
    response.widget_info(|| {
        let mut info =
            WidgetInfo::labeled(Role::TextInput, true, tr("Bogennummer", "Sheet number"));
        info.current_text_value = Some(text.clone());
        info
    });
    if response.gained_focus() {
        st.sheet_jump = (st.selection.sheet + 1).to_string();
    } else if response.changed() {
        st.sheet_jump = text;
    }
    if response.lost_focus() {
        if ui.input(|i| i.key_pressed(Key::Enter))
            && let Ok(n) = st.sheet_jump.trim().parse::<usize>()
        {
            st.cmds.push(Cmd::SelectSheet(n.clamp(1, SHEET_COUNT) - 1));
        }
        st.sheet_jump.clear();
    }
    ui.label(RichText::new(format!("{} {SHEET_COUNT}", tr("von", "of"))).size(size::MD));
    if ui
        .add(egui::Button::new(RichText::new("▸").monospace()).min_size(vec2(24.0, 22.0)))
        .on_hover_text(texts::SHEET_NEXT.s())
        .widget_info_name(texts::SHEET_NEXT.s())
        .clicked()
    {
        st.cmds.push(Cmd::StepSheet(1));
    }
}

/// Zoom field in percent.
fn zoom_field(ui: &mut Ui, st: &mut State) {
    let id = ui.make_persistent_id("zoom-field");
    let focused = ui.memory(|m| m.has_focus(id));
    let mut text = if focused {
        st.zoom_text.clone()
    } else {
        format!("{} %", st.canvas.zoom_percent)
    };
    let response = ui.add(
        TextEdit::singleline(&mut text)
            .id(id)
            .desired_width(52.0)
            .align(Align2::CENTER_CENTER),
    );
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::TextInput, true, tr("Zoom", "Zoom"));
        info.current_text_value = Some(text.clone());
        info
    });
    if response.gained_focus() {
        st.zoom_text = st.canvas.zoom_percent.to_string();
    } else if response.changed() {
        st.zoom_text = text;
    }
    if response.lost_focus() {
        let digits: String = st.zoom_text.chars().filter(char::is_ascii_digit).collect();
        if ui.input(|i| i.key_pressed(Key::Enter))
            && let Ok(percent) = digits.parse::<f32>()
        {
            st.zoom_step_to(percent.max(1.0) / 100.0 * crate::state::ZOOM_100);
        }
        st.zoom_text.clear();
    }
}

/// Small extension: sets the accessible name of a button response.
trait NamedResponse {
    fn widget_info_name(self, name: &str) -> Self;
}

impl NamedResponse for egui::Response {
    fn widget_info_name(self, name: &str) -> Self {
        let enabled = self.enabled();
        self.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
        self
    }
}

fn keyboard(ui: &mut Ui, st: &mut State, response: &egui::Response) {
    if !response.has_focus() {
        return;
    }
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            response.id,
            egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..egui::EventFilter::default()
            },
        );
    });
    let step = ui.input_mut(|i| {
        let mut dx = 0_i32;
        let mut dy = 0_i32;
        if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
            dx -= 1;
        }
        if i.consume_key(Modifiers::NONE, Key::ArrowRight) {
            dx += 1;
        }
        if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
            dy -= 1;
        }
        if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
            dy += 1;
        }
        (dx, dy)
    });
    if step != (0, 0) {
        let side = match st.canvas.side {
            SideView::Back => Side::Back,
            _ => Side::Front,
        };
        let current = st
            .selection
            .cell
            .map_or(0, |c| sheet_paint::position_of_cell(side, c));
        let (row, col) = (current / 4, current % 4);
        let row = (row as i32 + step.1).clamp(0, 1) as usize;
        let col = (col as i32 + step.0).clamp(0, 3) as usize;
        let cell = sheet_paint::cell_of_position(side, row * 4 + col);
        st.select_cell(st.selection.sheet, cell);
    }
}

fn nice_step(zoom: f32) -> f32 {
    for s in [1.0_f32, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0] {
        if s * zoom >= 64.0 {
            return s;
        }
    }
    500.0
}

fn rulers(ui: &Ui, st: &State, rect: Rect, content: Rect, t: &Tokens) {
    let painter = ui.painter_at(rect);
    let top = Rect::from_min_max(
        pos2(rect.left() + RULER, rect.top()),
        pos2(rect.right(), rect.top() + RULER),
    );
    let left = Rect::from_min_max(
        pos2(rect.left(), rect.top() + RULER),
        pos2(rect.left() + RULER, rect.bottom()),
    );
    painter.rect_filled(top, CornerRadius::ZERO, t.surface_1);
    painter.rect_filled(left, CornerRadius::ZERO, t.surface_1);
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::splat(RULER)),
        CornerRadius::ZERO,
        t.surface_0,
    );
    painter.line_segment(
        [top.left_bottom(), top.right_bottom()],
        Stroke::new(1.0, t.border),
    );
    painter.line_segment(
        [left.right_top(), left.right_bottom()],
        Stroke::new(1.0, t.border),
    );
    let zoom = st.canvas.zoom;
    let origin = content.center() - st.canvas.center * zoom;
    let major = nice_step(zoom);
    let minor = major / 5.0;
    let font = FontId::proportional(size::XS - 1.0);
    let tick = Stroke::new(1.0, t.text_secondary);
    // Horizontal ruler.
    let (x_min, x_max) = (
        (content.left() - origin.x) / zoom,
        (content.right() - origin.x) / zoom,
    );
    let mut v = (x_min / minor).floor() * minor;
    while v <= x_max {
        let sx = origin.x + v * zoom;
        if sx >= content.left() {
            let is_major = (v / major).round() * major - v < 1e-3
                && ((v / major).round() * major - v).abs() < 1e-3;
            let len = if is_major { 8.0 } else { 4.0 };
            painter.line_segment([pos2(sx, top.bottom()), pos2(sx, top.bottom() - len)], tick);
            if is_major {
                painter.text(
                    pos2(sx + 2.0, top.top() + 2.0),
                    Align2::LEFT_TOP,
                    format!("{v:.0}"),
                    font.clone(),
                    t.text_secondary,
                );
            }
        }
        v += minor;
    }
    let (y_min, y_max) = (
        (content.top() - origin.y) / zoom,
        (content.bottom() - origin.y) / zoom,
    );
    let mut v = (y_min / minor).floor() * minor;
    while v <= y_max {
        let sy = origin.y + v * zoom;
        if sy >= content.top() {
            let is_major = ((v / major).round() * major - v).abs() < 1e-3;
            let len = if is_major { 8.0 } else { 4.0 };
            painter.line_segment([pos2(left.right(), sy), pos2(left.right() - len, sy)], tick);
            if is_major {
                // Vertical labels: stacked digits would be unreadable, so draw rotated text.
                let galley =
                    painter.layout_no_wrap(format!("{v:.0}"), font.clone(), t.text_secondary);
                let shape = egui::epaint::TextShape::new(
                    pos2(left.left() + 2.0, sy + 2.0 + galley.size().x),
                    galley,
                    t.text_secondary,
                )
                .with_angle(-std::f32::consts::FRAC_PI_2);
                painter.add(shape);
            }
        }
        v += minor;
    }
    // Pointer markers.
    if let Some(mm) = st.canvas.hover_mm {
        let sx = origin.x + mm.x * zoom;
        let sy = origin.y + mm.y * zoom;
        let c = t.accent;
        painter.line_segment(
            [pos2(sx, top.top()), pos2(sx, top.bottom())],
            Stroke::new(1.0, c),
        );
        painter.line_segment(
            [pos2(left.left(), sy), pos2(left.right(), sy)],
            Stroke::new(1.0, c),
        );
    }
}

fn navigator(ui: &mut Ui, st: &mut State, content: Rect, geo: &Geometry, t: &Tokens) {
    let b = bounds(st.canvas.side);
    let (width, height) = (180.0, 120.0);
    let nav = Rect::from_min_size(
        pos2(
            content.right() - width - 12.0,
            content.bottom() - height - 12.0,
        ),
        vec2(width, height),
    );
    if content.width() < 400.0 || content.height() < 260.0 {
        return;
    }
    let id = ui.make_persistent_id("navigator");
    let response = ui
        .interact(nav, id, Sense::click_and_drag())
        .on_hover_text(texts::NAVIGATOR_TIP.s());
    response.widget_info(|| WidgetInfo::labeled(Role::Group, true, texts::NAVIGATOR.s()));
    let painter = ui.painter();
    painter.rect_filled(
        nav,
        CornerRadius::same(tokens::radius::FIELD),
        // Half transparent (canvas.md 10.1): the sheet below stays visible.
        t.surface_1.gamma_multiply(0.6),
    );
    painter.rect_stroke(
        nav,
        CornerRadius::same(tokens::radius::FIELD),
        Stroke::new(1.0, t.border_strong),
        StrokeKind::Inside,
    );
    let inner = nav.shrink(4.0);
    let scale = (inner.width() / b.width()).min(inner.height() / b.height());
    let origin = inner.center() - b.center().to_vec2() * scale;
    let to_nav = |p: Pos2| origin + p.to_vec2() * scale;
    for (_, offset) in shown(st.canvas.side) {
        let x = Xform {
            origin: to_nav(pos2(offset, 0.0)),
            scale,
        };
        let sheet = x.rect(geo.sheet);
        painter.rect_filled(sheet, CornerRadius::ZERO, t.paper.gamma_multiply(0.5));
        for c in &geo.cells {
            let r = x.rect(*c);
            painter.rect_filled(
                r,
                CornerRadius::ZERO,
                Color32::from_gray(205).gamma_multiply(0.45),
            );
            painter.rect_stroke(
                r,
                CornerRadius::ZERO,
                Stroke::new(1.0, Color32::from_gray(140).gamma_multiply(0.8)),
                StrokeKind::Inside,
            );
        }
    }
    let view = Rect::from_center_size(
        pos2(st.canvas.center.x, st.canvas.center.y),
        content.size() / st.canvas.zoom,
    );
    let view_nav = Rect::from_min_max(to_nav(view.min), to_nav(view.max)).intersect(nav);
    painter.rect_stroke(
        view_nav,
        CornerRadius::ZERO,
        Stroke::new(1.5, t.accent),
        StrokeKind::Inside,
    );
    if (response.clicked() || response.dragged())
        && let Some(p) = response.interact_pointer_pos()
    {
        let mm = (p - origin) / scale;
        st.canvas.center = mm;
        st.canvas.fit = false;
    }
}

struct Chain {
    dim: Dim,
    a: Pos2,
    b: Pos2,
    vertical: bool,
}

fn chains(geo: &Geometry) -> [Chain; 3] {
    let y = geo.block.max.y + 10.0;
    let hx = geo.block.min.x - 16.0;
    [
        Chain {
            dim: Dim::Spine,
            a: pos2(geo.cells[0].max.x, y),
            b: pos2(geo.cells[1].min.x, y),
            vertical: false,
        },
        Chain {
            dim: Dim::Side,
            a: pos2(geo.cells[1].max.x, y),
            b: pos2(geo.cells[2].min.x, y),
            vertical: false,
        },
        Chain {
            dim: Dim::Head,
            a: pos2(hx, geo.cells[0].max.y),
            b: pos2(hx, geo.cells[4].min.y),
            vertical: true,
        },
    ]
}

/// A dimension line segment with a white halo under the black line (U2).
fn halo_segment(painter: &egui::Painter, pts: [Pos2; 2], stroke: Stroke) {
    painter.line_segment(pts, Stroke::new(stroke.width + 2.0, Color32::WHITE));
    painter.line_segment(pts, stroke);
}

/// Draws and handles the dimension chains of one sheet side. Returns whether one was clicked.
fn dimension_chains(
    ui: &mut Ui,
    st: &mut State,
    geo: &Geometry,
    x: Xform,
    side: Side,
    t: &Tokens,
    content: Rect,
) -> bool {
    let painter = ui.painter_at(content);
    let color = Color32::BLACK;
    let line = Stroke::new(1.0, color);
    let mut clicked = false;
    for chain in chains(geo) {
        let (a, b) = (x.pt(chain.a), x.pt(chain.b));
        let field = chain.dim.field();
        let value = st.fields.get(field).committed.clone();
        // Extension lines and the dimension line with end ticks.
        if chain.vertical {
            let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
            halo_segment(&painter, [a, b], line);
            for y in [y0, y1] {
                halo_segment(&painter, [pos2(a.x - 4.0, y), pos2(a.x + 4.0, y)], line);
                halo_segment(
                    &painter,
                    [
                        pos2(a.x + 4.0, y),
                        pos2(x.pt(pos2(geo.block.min.x - 9.0, 0.0)).x, y),
                    ],
                    Stroke::new(1.0, color.gamma_multiply(0.5)),
                );
            }
        } else {
            let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
            halo_segment(&painter, [a, b], line);
            for xx in [x0, x1] {
                halo_segment(&painter, [pos2(xx, a.y - 4.0), pos2(xx, a.y + 4.0)], line);
                halo_segment(
                    &painter,
                    [
                        pos2(xx, a.y - 4.0),
                        pos2(xx, x.pt(pos2(0.0, geo.block.max.y + 9.0)).y),
                    ],
                    Stroke::new(1.0, color.gamma_multiply(0.5)),
                );
            }
            if (x1 - x0) < 1.0 {
                painter.circle_filled(a, 2.5, color);
            }
        }
        // Label pill.
        let id = ui.make_persistent_id(("dim", chain.dim as u8, side as u8));
        let first_side = if st.canvas.side == SideView::Back {
            Side::Back
        } else {
            Side::Front
        };
        let editing = side == first_side
            && st
                .canvas
                .dim_edit
                .as_ref()
                .is_some_and(|(d, _)| *d == chain.dim);
        let label = pill_text(chain.dim, &value, st.canvas.zoom);
        let galley = painter.layout_no_wrap(
            label.clone(),
            FontId::proportional(size::SM),
            t.text_primary,
        );
        let pill_w = galley.size().x + 14.0 + 16.0;
        let center = (a + b.to_vec2()) / 2.0;
        let pill = if chain.vertical {
            Rect::from_min_size(pos2(a.x - pill_w - 6.0, center.y - 9.0), vec2(pill_w, 18.0))
        } else {
            Rect::from_min_size(pos2(center.x - pill_w / 2.0, a.y + 5.0), vec2(pill_w, 18.0))
        };
        if !content.intersects(pill) {
            continue;
        }
        let response = ui.interact(pill, id, Sense::click());
        let hover_text = texts::dim_tooltip(chain.dim, &value);
        let response = response.on_hover_text(hover_text);
        response.widget_info(|| {
            WidgetInfo::labeled(Role::Button, true, texts::dim_accessible(chain.dim, &value))
        });
        if response.double_clicked()
            || (response.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !editing)
        {
            st.canvas.dim_edit = Some((chain.dim, value.clone()));
            clicked = true;
        } else if response.clicked() {
            st.selection.ctx = Ctx::Sheet;
            clicked = true;
        }
        if editing {
            let mut buffer = st
                .canvas
                .dim_edit
                .as_ref()
                .map(|(_, s)| s.clone())
                .unwrap_or_default();
            let edit_rect = Rect::from_center_size(pill.center(), vec2(104.0, 24.0));
            let edit_id = ui.make_persistent_id(("dim-edit", chain.dim as u8));
            let resp = ui.put(
                edit_rect,
                TextEdit::singleline(&mut buffer)
                    .id(edit_id)
                    .font(FontId::monospace(size::MD))
                    .desired_width(100.0),
            );
            resp.widget_info(|| {
                let mut info =
                    WidgetInfo::labeled(Role::TextInput, true, texts::dim_edit_name(chain.dim));
                info.current_text_value = Some(buffer.clone());
                info
            });
            if !resp.has_focus() && !resp.lost_focus() {
                resp.request_focus();
            }
            let escape = ui.input(|i| i.key_pressed(Key::Escape));
            if escape {
                st.canvas.dim_edit = None;
            } else if resp.lost_focus() {
                st.fields.get_mut(field).buffer = buffer;
                st.fields.commit(field);
                if st.fields.get(field).error.is_some() {
                    st.notice = st.fields.get(field).error.clone();
                    st.fields.revert(field);
                }
                st.canvas.dim_edit = None;
            } else {
                st.canvas.dim_edit = Some((chain.dim, buffer));
            }
            continue;
        }
        let hovered = response.hovered() || response.has_focus();
        painter.rect_filled(pill, CornerRadius::same(9), t.surface_1);
        painter.rect_stroke(
            pill,
            CornerRadius::same(9),
            Stroke::new(if hovered { 2.0 } else { 1.0 }, t.text_primary),
            StrokeKind::Inside,
        );
        painter.galley(
            pill.left_center() + vec2(8.0, -galley.size().y / 2.0),
            galley,
            t.text_primary,
        );
        if hovered {
            icons::paint(
                &painter,
                Icon::Pencil,
                Rect::from_center_size(pill.right_center() - vec2(11.0, 0.0), Vec2::splat(13.0)),
                t.text_primary,
                1.5,
            );
        }
    }
    clicked
}

/// Status text for the pointer position.
#[must_use]
pub fn pointer_text(st: &State) -> String {
    st.canvas.hover_mm.map_or_else(
        || texts::POINTER_NONE.s().to_owned(),
        |p| texts::pointer(p.x, p.y),
    )
}
