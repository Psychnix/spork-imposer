// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Sheet strip" (`docs/specs/ui/panels-core.md` 4): all sheets of the job in output
//! order as thumbnails, front on the left and back on the right, in groups of a layout or a
//! part. A click shows the sheet; a filter leaves out the sheets without findings.
//!
//! Only the thumbnails in view are built, and the sheet of a thumbnail is asked for only while
//! it is in view; the others show their paper from the list of sheets, which holds the size and
//! the findings of every sheet.

pub mod model;

use egui::{
    Align, Align2, Button, FontId, Key, Modifiers, Rect, Role, Sense, Stroke, StrokeKind, Ui,
    WidgetInfo, vec2,
};
use spork_canvas::{Panel, Scene, ScreenSize, Viewport};
use spork_geom::{Side, Transform};
use spork_model::layout::WorkStyle;
use spork_model::{ImposedSheet, Issue, Severity, SheetKey};
use spork_session::{DocId, Request, SheetSummary, Slice, SliceData, ViewChange, ViewState};
use std::collections::BTreeSet;

use self::model::{Filter, Group, GroupKey, Grouping, Size};
use super::frame;
use crate::canvas::colours::Colours;
use crate::canvas::header;
use crate::canvas::pages::{self, Pages};
use crate::canvas::paint::{self, Ctx, SideData};
use crate::canvas::window::{Overlay, Overlays};
use crate::design::tokens::{size, space};
use crate::session::SliceStore;
use crate::shell::chrome::{Env, Out, claim_key};
use crate::texts::Texts;

/// Space between two entries of the strip.
const GAP: f32 = 8.0;
/// Space around the entries, so that the frame of the active one is not cut off.
const PAD: f32 = 4.0;
/// Width of the header of a group.
const HEADER_W: f32 = 132.0;
/// Height of the line below the thumbnails (number, copies, state).
const LABEL_H: f32 = 20.0;
/// The most sheets whose slice is asked for for the first time in one frame: the ones in view are
/// few, and this keeps a very wide window from asking for hundreds at once. The tests make it
/// small, so that the strip of a test window runs into it.
const MAX_ASKED: usize = if cfg!(test) { 4 } else { 32 };

/// The most layouts the headers of the groups ask for in one frame.
const MAX_LAYOUTS: usize = 32;

/// What the panel keeps between frames, for each document.
#[derive(Clone, Debug, Default)]
struct Local {
    filter: Filter,
    grouping: Grouping,
    size: Size,
    /// Groups that are folded to their header.
    collapsed: Vec<GroupKey>,
    /// The sheets that were picked with Ctrl or Shift (indices into the list of sheets); the
    /// sheet that is shown is not necessarily one of them.
    picked: Vec<usize>,
    /// Where a Shift click starts.
    anchor: Option<usize>,
    /// The text of the jump field.
    jump: String,
    /// The jump field takes the focus in the next frame.
    jump_focus: bool,
    /// The sheet to scroll to and to give the focus to in the next frame.
    reveal: Option<usize>,
    /// The active sheet the strip scrolled to last, so that a change made elsewhere (the canvas,
    /// the keyboard) scrolls the strip along.
    seen_active: Option<usize>,
}

fn local_id(doc: DocId) -> egui::Id {
    egui::Id::unique(("sheet-strip", doc.0))
}

fn item_id(doc: DocId, index: usize) -> egui::Id {
    egui::Id::unique(("sheet-strip-item", doc.0, index))
}

/// How the back of a sheet shows (spec 4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Back {
    /// No back: the sheet is printed on one side.
    None,
    /// The back has a form of its own.
    Own,
    /// The back is printed with the form of the front, turned over.
    SameForm,
}

fn back_of(sheet: &SheetSummary) -> Back {
    if sheet.back {
        Back::Own
    } else if matches!(
        sheet.work_style,
        WorkStyle::WorkAndTurn | WorkStyle::WorkAndTumble | WorkStyle::WorkAndTwist
    ) {
        Back::SameForm
    } else {
        Back::None
    }
}

/// One entry of the strip, with its place from the left edge of the content.
#[derive(Clone, Debug, PartialEq)]
enum Cell {
    /// The header of the group with this number.
    Header { group: usize, x: f32 },
    /// The sheet at this place of the shown sheets.
    Item { place: usize, x: f32 },
}

impl Cell {
    fn x(&self) -> f32 {
        match self {
            Self::Header { x, .. } | Self::Item { x, .. } => *x,
        }
    }

    fn width(&self, item_w: f32) -> f32 {
        match self {
            Self::Header { .. } => HEADER_W,
            Self::Item { .. } => item_w,
        }
    }
}

/// The entries in order, with the width of the whole: a header for each group (when the strip
/// has headers), and the sheets of the groups that are not folded.
fn plan(groups: &[Group], headers: bool, collapsed: &[GroupKey], item_w: f32) -> (Vec<Cell>, f32) {
    let mut cells = Vec::new();
    let mut x = 0.0_f32;
    for (number, group) in groups.iter().enumerate() {
        if headers {
            cells.push(Cell::Header { group: number, x });
            x += HEADER_W + GAP;
        }
        if headers && collapsed.contains(&group.key) {
            continue;
        }
        for place in group.members.clone() {
            cells.push(Cell::Item { place, x });
            x += item_w + GAP;
        }
    }
    (cells, (x - GAP).max(0.0))
}

/// The entries that overlap the part of the content from `from` to `to`.
fn in_view(cells: &[Cell], item_w: f32, from: f32, to: f32) -> impl Iterator<Item = &Cell> {
    cells
        .iter()
        .filter(move |cell| cell.x() + cell.width(item_w) >= from && cell.x() <= to)
}

/// What every thumbnail has in common: the size of a cell and the scale of the papers in it.
#[derive(Clone, Copy, Debug)]
struct Geo {
    /// Height of a thumbnail.
    edge: f32,
    /// Width of the cell of one side.
    cell_w: f32,
    /// Points of the paper to points of the screen: one scale for all sheets, so that a small
    /// paper looks small next to a large one.
    scale: f32,
    /// Front and back side by side in one entry.
    double: bool,
}

impl Geo {
    fn new(sheets: &[SheetSummary], shown: &[usize], size: Size) -> Self {
        let edge = size.edge();
        let (w, h) = shown.iter().fold((1.0_f64, 1.0_f64), |(w, h), &i| {
            let paper = sheets[i].paper_rect;
            (w.max(paper.width()), h.max(paper.height()))
        });
        let aspect = (w / h).clamp(0.4, 2.5) as f32;
        let cell_w = edge * aspect;
        let scale = (cell_w / w as f32).min(edge / h as f32);
        let double = shown.iter().any(|&i| back_of(&sheets[i]) != Back::None);
        Self {
            edge,
            cell_w,
            scale,
            double,
        }
    }

    /// Width of an entry: the cell of the front, and the cell of the back when there are any.
    fn item_w(&self) -> f32 {
        if self.double {
            2.0 * self.cell_w + space::S1
        } else {
            self.cell_w
        }
    }

    fn item_h(&self) -> f32 {
        self.edge + LABEL_H
    }

    /// Where the paper of a sheet lies in a cell: in the middle of it.
    fn paper_in(&self, cell: Rect, paper: spork_geom::Rect) -> Rect {
        let size = vec2(paper.width() as f32, paper.height() as f32) * self.scale;
        Rect::from_center_size(cell.center(), size)
    }

    /// The cell of the front and, when the strip has backs, the cell of the back.
    fn cells(&self, item: Rect) -> (Rect, Option<Rect>) {
        let front = Rect::from_min_size(item.min, vec2(self.cell_w, self.edge));
        let back = self.double.then(|| {
            Rect::from_min_size(
                egui::pos2(item.min.x + self.cell_w + space::S1, item.min.y),
                vec2(self.cell_w, self.edge),
            )
        });
        (front, back)
    }
}

/// The accessible name of a sheet: its number and what is wrong with it.
fn name_of(env: &Env<'_>, sheet: &SheetSummary, total: usize) -> String {
    let texts = env.texts;
    let mut name = texts.fmt(
        "panel-sheets-name",
        &[
            ("number", &model::number(sheet).to_string()),
            ("total", &total.to_string()),
        ],
    );
    if sheet.copies != 1 {
        name.push_str(", ");
        name.push_str(&texts.fmt(
            "panel-sheets-name-copies",
            &[("count", &sheet.copies.to_string())],
        ));
    }
    for (count, key) in sheet.issues.iter().zip([
        "panel-sheets-name-errors",
        "panel-sheets-name-warnings",
        "panel-sheets-name-info",
    ]) {
        if *count > 0 {
            name.push_str(", ");
            name.push_str(&texts.fmt(key, &[("count", &count.to_string())]));
        }
    }
    name
}

/// The place of the active sheet in the list of sheets.
fn active_index(sheets: &[SheetSummary], view: &ViewState) -> Option<usize> {
    let layout = view.active_layout?;
    sheets
        .iter()
        .position(|s| s.id.layout == layout && s.id.index == view.active_sheet)
}

fn show_request(doc: DocId, sheet: &SheetSummary, side: Side) -> Out {
    Out::Request(Box::new(Request::UpdateView {
        doc,
        change: ViewChange::Show {
            layout: sheet.id.layout,
            sheet: sheet.id.index,
            side,
        },
    }))
}

/// A short note in the middle of the panel.
fn note(ui: &mut Ui, env: &Env<'_>, key: &str) {
    ui.add_space(space::S3);
    ui.vertical_centered(|ui| {
        ui.colored_label(env.t.text_secondary, env.texts.get(key));
    });
}

/// What the functions that draw the strip need to know about the job.
struct Cx<'a> {
    doc: DocId,
    sheets: &'a [SheetSummary],
    /// The sheets that pass the filter, as indices into `sheets`.
    shown: &'a [usize],
    view: &'a ViewState,
    /// The sheet the view shows.
    active: Option<usize>,
}

/// Draws the panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        note(ui, env, "ui-no-document");
        return;
    };
    let Some(store) = env.state.store_of(doc) else {
        note(ui, env, "ui-no-document");
        return;
    };
    let ctx = ui.ctx().clone();
    frame::want(
        &ctx,
        doc,
        [Slice::Imposed { layout: None }, Slice::Products],
    );
    let Some(sheets) = header::sheets(store) else {
        note(ui, env, "panel-sheets-stale");
        return;
    };
    if sheets.is_empty() {
        note(ui, env, "panel-sheets-empty");
        ui.vertical_centered(|ui| {
            frame::command_button(ui, env, "job.suggest", "cmd-job-suggest", out);
        });
        return;
    }
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let view = env.state.view(doc).cloned().unwrap_or_default();
    let active = active_index(sheets, &view);

    {
        let shown = model::shown(sheets, local.filter);
        let cx = Cx {
            doc,
            sheets,
            shown: &shown,
            view: &view,
            active,
        };
        header_row(ui, env, &cx, &mut local, out);
    }
    let shown = model::shown(sheets, local.filter);
    let cx = Cx {
        doc,
        sheets,
        shown: &shown,
        view: &view,
        active,
    };
    if shown.is_empty() {
        note(ui, env, "panel-sheets-empty-filter");
        ctx.data_mut(|d| d.insert_temp(id, local));
        return;
    }

    let geo = Geo::new(sheets, &shown, local.size);
    let groups = model::groups(sheets, &shown, local.grouping);
    let headers = local.grouping != Grouping::None;
    if headers {
        // The names in the headers come from the layouts: no other panel has to have them.
        let mut layouts: Vec<spork_model::LayoutId> = Vec::new();
        for layout in groups.iter().filter_map(|g| g.layout) {
            if !layouts.contains(&layout) {
                layouts.push(layout);
            }
        }
        let wanted = layouts.into_iter().map(|id| Slice::Layout { id });
        frame::want(&ctx, doc, frame::within_budget(store, wanted, MAX_LAYOUTS));
    }
    // The sheet to bring into view: asked for (a jump, a key) or changed elsewhere. Its group is
    // opened first, because the cell of a sheet in a folded group is not drawn and the request
    // would wait for it for ever.
    let focus_target = local.reveal.filter(|index| shown.contains(index));
    if let Some(place) = focus_target.and_then(|index| shown.iter().position(|&i| i == index))
        && let Some(group) = groups.iter().find(|g| g.members.contains(&place))
    {
        local.collapsed.retain(|key| *key != group.key);
    }
    let (cells, width) = plan(&groups, headers, &local.collapsed, geo.item_w());
    let names = Names {
        store,
        texts: env.texts,
    };
    let mut revealed = false;
    let target = focus_target.or_else(|| {
        if local.seen_active == active {
            None
        } else {
            active
        }
    });
    local.seen_active = active;

    let mut focused: Option<usize> = None;
    let mut toggled: Option<GroupKey> = None;
    let height = geo.item_h();
    egui::ScrollArea::horizontal()
        .id_salt(("sheet-strip-scroll", doc.0))
        .auto_shrink([false, false])
        .show_viewport(ui, |ui, viewport| {
            let (content, list) = ui.allocate_exact_size(
                vec2(
                    (width + 2.0 * PAD).max(ui.available_width()),
                    height + 2.0 * PAD,
                ),
                Sense::hover(),
            );
            list.widget_info(|| {
                WidgetInfo::labeled(Role::ListBox, true, env.texts.get("panel-sheets-list"))
            });
            let rect_at = |x: f32, w: f32| {
                Rect::from_min_size(
                    egui::pos2(content.min.x + PAD + x, content.min.y + PAD),
                    vec2(w, height),
                )
            };
            if let Some(index) = target
                && let Some(place) = shown.iter().position(|&i| i == index)
                && let Some(cell) = cells
                    .iter()
                    .find(|c| matches!(c, Cell::Item { place: p, .. } if *p == place))
            {
                ui.scroll_to_rect(rect_at(cell.x(), geo.item_w()), Some(Align::Center));
            }
            let mut visible: Vec<Visible> = Vec::new();
            for cell in in_view(&cells, geo.item_w(), viewport.min.x, viewport.max.x) {
                match cell {
                    Cell::Header { group, x } => {
                        let group = &groups[*group];
                        let folded = local.collapsed.contains(&group.key);
                        if header_cell(ui, env, rect_at(*x, HEADER_W), group, &names, folded) {
                            toggled = Some(group.key);
                        }
                    }
                    Cell::Item { place, x } => {
                        let index = shown[*place];
                        let args = ItemArgs {
                            rect: rect_at(*x, geo.item_w()),
                            index,
                            geo,
                            picked: local.picked.contains(&index),
                        };
                        let response = item_cell(ui, env, &cx, &args, &mut local, out);
                        if response.has_focus() {
                            focused = Some(index);
                        }
                        if focus_target == Some(index) {
                            ctx.memory_mut(|m| m.request_focus(item_id(doc, index)));
                            revealed = true;
                        }
                        visible.push(Visible {
                            index,
                            rect: args.rect,
                        });
                    }
                }
            }
            thumbnails(ui, env, &cx, &visible, geo);
        });
    // The sheet to give the focus to may be out of view until the strip has scrolled: the
    // request waits for the frame in which it is drawn.
    local.reveal = focus_target.filter(|_| !revealed);
    if local.reveal.is_some() {
        ctx.request_repaint();
    }
    if let Some(key) = toggled {
        match local.collapsed.iter().position(|k| *k == key) {
            Some(at) => {
                local.collapsed.remove(at);
            }
            None => local.collapsed.push(key),
        }
    }
    keys(&ctx, &cx, &mut local, focused, out);
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// The thumbnail of a sheet that is in view.
struct Visible {
    index: usize,
    rect: Rect,
}

/// What an entry of the strip is drawn from.
struct ItemArgs {
    rect: Rect,
    index: usize,
    geo: Geo,
    /// The sheet is in the picked set.
    picked: bool,
}

/// The names of layouts and parts, for the headers of the groups.
struct Names<'a> {
    store: &'a SliceStore,
    texts: &'a Texts,
}

impl Names<'_> {
    fn layout(&self, id: spork_model::LayoutId) -> Option<String> {
        match self.store.get(&Slice::Layout { id })?.data.as_ref()? {
            SliceData::Layout { layout } => Some(layout.name.clone()),
            _ => None,
        }
    }

    fn part(&self, id: spork_model::PartId) -> Option<String> {
        match self.store.get(&Slice::Products)?.data.as_ref()? {
            SliceData::Products { products } => products
                .iter()
                .flat_map(|p| p.parts.iter())
                .find(|p| p.id == id)
                .map(|p| p.name.clone()),
            _ => None,
        }
    }

    /// "Layout · Part · 12 sheets".
    fn title(&self, group: &Group) -> String {
        let mut name: Vec<String> = Vec::new();
        if let Some(layout) = group.layout.and_then(|id| self.layout(id)) {
            name.push(layout);
        }
        if let Some(part) = group.part.and_then(|id| self.part(id)) {
            name.push(part);
        }
        let name = if name.is_empty() {
            self.texts.get("panel-sheets-group-unnamed")
        } else {
            name.join(" · ")
        };
        self.texts.fmt(
            "panel-sheets-group-header",
            &[("name", &name), ("count", &group.members.len().to_string())],
        )
    }
}

/// The id of the jump field.
fn jump_id(doc: DocId) -> egui::Id {
    egui::Id::unique(("sheet-strip-jump", doc.0))
}

/// The row above the strip: filter, position with the jump field, grouping and size.
fn header_row(ui: &mut Ui, env: &Env<'_>, cx: &Cx<'_>, local: &mut Local, out: &mut Vec<Out>) {
    let texts = env.texts;
    ui.horizontal_wrapped(|ui| {
        for (filter, key) in [
            (Filter::All, "panel-sheets-filter-all"),
            (Filter::Findings, "panel-sheets-filter-findings"),
        ] {
            let button = Button::selectable(local.filter == filter, texts.get(key));
            if ui.add(button).clicked() {
                local.filter = filter;
            }
        }
        ui.separator();
        // Where we are: "‹ [12] of 500 ›".
        if step_button(ui, env, "‹", "panel-sheets-previous").clicked() {
            step(cx, local, -1, out);
        }
        let id = jump_id(cx.doc);
        let editing = ui.ctx().memory(|m| m.has_focus(id));
        if !editing {
            local.jump = cx
                .active
                .map(|i| model::number(&cx.sheets[i]).to_string())
                .unwrap_or_default();
        }
        let focus_now = std::mem::take(&mut local.jump_focus);
        if focus_now {
            local.jump.clear();
        }
        let field = ui.add(
            egui::TextEdit::singleline(&mut local.jump)
                .id(id)
                .desired_width(44.0),
        );
        let label = texts.get("panel-sheets-jump");
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, &label));
        if focus_now {
            field.request_focus();
        }
        if field.lost_focus()
            && ui.input(|i| i.key_pressed(Key::Enter))
            && let Ok(number) = local.jump.trim().parse::<u32>()
        {
            jump(cx, local, number, out);
        }
        ui.label(texts.fmt(
            "panel-sheets-of-total",
            &[("total", &cx.sheets.len().to_string())],
        ));
        if step_button(ui, env, "›", "panel-sheets-next").clicked() {
            step(cx, local, 1, out);
        }
        ui.separator();
        for (grouping, key) in [
            (Grouping::Layout, "panel-sheets-group-layout"),
            (Grouping::Part, "panel-sheets-group-part"),
            (Grouping::None, "panel-sheets-group-none"),
        ] {
            let button = Button::selectable(local.grouping == grouping, texts.get(key));
            if ui.add(button).clicked() {
                local.grouping = grouping;
            }
        }
        ui.separator();
        for (size, key) in [
            (Size::Small, "panel-sheets-size-small"),
            (Size::Medium, "panel-sheets-size-medium"),
            (Size::Large, "panel-sheets-size-large"),
        ] {
            let button = Button::selectable(local.size == size, texts.get(key));
            if ui.add(button).clicked() {
                local.size = size;
            }
        }
    });
}

/// A small button with a glyph; its name for the accessibility tree is the text of `name`.
fn step_button(ui: &mut Ui, env: &Env<'_>, glyph: &str, name: &str) -> egui::Response {
    let label = env.texts.get(name);
    let response = ui.add(Button::new(glyph).min_size(vec2(22.0, 0.0)));
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    response.on_hover_text(label)
}

/// The request of a change of the view: what the commands `sheet.next` and the like send. The
/// strip sends it itself, because those commands wait while a field has the focus, and an entry
/// of the strip that has the focus counts as a field for them.
fn view_request(doc: DocId, change: ViewChange) -> Out {
    Out::Request(Box::new(Request::UpdateView { doc, change }))
}

/// Goes `delta` sheets on from the active one: in output order when everything is shown, among
/// the shown sheets when the filter leaves some out.
fn step(cx: &Cx<'_>, local: &mut Local, delta: i32, out: &mut Vec<Out>) {
    let Some(to) = model::neighbour(cx.shown, cx.active, delta) else {
        return;
    };
    if local.filter == Filter::All {
        out.push(view_request(cx.doc, ViewChange::StepSheet { delta }));
    } else {
        out.push(show_request(cx.doc, &cx.sheets[to], cx.view.active_side));
    }
    local.reveal = Some(to);
}

/// Goes to the first or the last of the shown sheets.
fn end(cx: &Cx<'_>, local: &mut Local, last: bool, out: &mut Vec<Out>) {
    let to = if last {
        cx.shown.last()
    } else {
        cx.shown.first()
    };
    let Some(&to) = to else { return };
    if local.filter == Filter::All {
        let change = if last {
            ViewChange::LastSheet
        } else {
            ViewChange::FirstSheet
        };
        out.push(view_request(cx.doc, change));
    } else {
        out.push(show_request(cx.doc, &cx.sheets[to], cx.view.active_side));
    }
    local.reveal = Some(to);
}

/// Shows the sheet with this number. A sheet the filter leaves out switches the filter to "All"
/// so that the sheet can be seen and gets the focus.
fn jump(cx: &Cx<'_>, local: &mut Local, number: u32, out: &mut Vec<Out>) {
    let Some(index) = model::by_number(cx.sheets, number) else {
        return;
    };
    if !cx.shown.contains(&index) {
        local.filter = Filter::All;
    }
    out.push(show_request(cx.doc, &cx.sheets[index], cx.view.active_side));
    local.reveal = Some(index);
}

/// The header of a group: its title; a click folds or unfolds the group.
fn header_cell(
    ui: &mut Ui,
    env: &Env<'_>,
    rect: Rect,
    group: &Group,
    names: &Names<'_>,
    folded: bool,
) -> bool {
    let (layout, part) = group.key;
    let id = egui::Id::unique(("sheet-strip-group", layout.map(|l| l.0), part.map(|p| p.0)));
    let response = ui.interact(rect, id, Sense::click());
    let title = names.title(group);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &title));
    let t = env.t;
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        rect,
        4.0,
        if response.hovered() {
            t.surface_3
        } else {
            t.surface_2
        },
    );
    // The triangle: pointing right when the group is folded, down when it is open.
    let at = rect.min + vec2(space::S2, space::S2 + 6.0);
    let points = if folded {
        vec![
            at + vec2(0.0, -4.0),
            at + vec2(6.0, 0.0),
            at + vec2(0.0, 4.0),
        ]
    } else {
        vec![
            at + vec2(-1.0, -3.0),
            at + vec2(7.0, -3.0),
            at + vec2(3.0, 3.0),
        ]
    };
    painter.add(egui::Shape::convex_polygon(
        points,
        t.text_secondary,
        Stroke::NONE,
    ));
    let text_rect = Rect::from_min_max(
        rect.min + vec2(space::S2 + 14.0, space::S1),
        rect.max - vec2(space::S1, space::S1),
    );
    let galley = painter.layout(
        title,
        FontId::proportional(size::SM),
        t.text_primary,
        text_rect.width(),
    );
    painter
        .with_clip_rect(text_rect)
        .galley(text_rect.min, galley, t.text_primary);
    response.clicked()
}

/// An entry of the strip: the interaction and what is drawn around the thumbnails (frame, number,
/// copies, findings). The thumbnails themselves come in [`thumbnails`].
fn item_cell(
    ui: &mut Ui,
    env: &Env<'_>,
    cx: &Cx<'_>,
    args: &ItemArgs,
    local: &mut Local,
    out: &mut Vec<Out>,
) -> egui::Response {
    let sheet = &cx.sheets[args.index];
    let id = item_id(cx.doc, args.index);
    let response = ui.interact(args.rect, id, Sense::click());
    let active = cx.active == Some(args.index);
    let name = name_of(env, sheet, cx.sheets.len());
    response.widget_info(|| WidgetInfo::selected(Role::ListBoxOption, true, active, &name));
    if response.has_focus() {
        // The arrows move between sheets, not between widgets.
        ui.ctx().memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..egui::EventFilter::default()
                },
            );
        });
    }
    let t = env.t;
    let (front, back) = args.geo.cells(args.rect);
    let painter = ui.painter_at(args.rect.expand(6.0));
    if args.picked {
        painter.rect_filled(args.rect.expand(2.0), 4.0, t.surface_3);
    }
    if active {
        painter.rect_stroke(
            args.rect.expand(2.0),
            4.0,
            Stroke::new(2.0, t.accent),
            StrokeKind::Outside,
        );
        // The side that is shown is underlined.
        let cell = match (cx.view.active_side, back) {
            (Side::Back, Some(back)) => back,
            _ => front,
        };
        painter.line_segment(
            [
                egui::pos2(cell.min.x, cell.max.y + 2.0),
                egui::pos2(cell.max.x, cell.max.y + 2.0),
            ],
            Stroke::new(2.0, t.accent),
        );
    } else if response.hovered() || response.has_focus() {
        painter.rect_stroke(
            args.rect.expand(2.0),
            4.0,
            Stroke::new(1.0, t.border_strong),
            StrokeKind::Outside,
        );
    }
    // The line below: the number, the copies and the badge of variable data.
    let line = Rect::from_min_max(
        egui::pos2(args.rect.min.x, args.rect.min.y + args.geo.edge + 4.0),
        args.rect.max,
    );
    let font = FontId::proportional(size::XS);
    let mut right = line.max.x;
    if sheet.copies != 1 {
        let text = env.texts.fmt(
            "panel-sheets-copies",
            &[("count", &sheet.copies.to_string())],
        );
        let drawn = painter.text(
            egui::pos2(right, line.min.y),
            Align2::RIGHT_TOP,
            text,
            font.clone(),
            t.text_secondary,
        );
        right = drawn.min.x - space::S1;
    }
    if sheet.variable {
        let drawn = painter.text(
            egui::pos2(right, line.min.y),
            Align2::RIGHT_TOP,
            env.texts.get("panel-sheets-variable"),
            font.clone(),
            t.info,
        );
        right = drawn.min.x - space::S1;
    }
    let number = env.texts.fmt(
        "panel-sheets-number",
        &[("number", &model::number(sheet).to_string())],
    );
    painter
        .with_clip_rect(Rect::from_min_max(line.min, egui::pos2(right, line.max.y)))
        .text(
            line.min,
            Align2::LEFT_TOP,
            number,
            font,
            if active {
                t.text_primary
            } else {
                t.text_secondary
            },
        );

    // The findings: the colour of the worst, the total.
    if let Some(worst) = model::worst(sheet.issues) {
        let mut counts = [0_usize; 3];
        let slot = match worst {
            Severity::Error => 0,
            Severity::Warning => 1,
            Severity::Info => 2,
        };
        counts[slot] = model::findings(sheet) as usize;
        paint::counters(
            &painter,
            t,
            egui::pos2(front.max.x - 2.0, front.min.y + 2.0),
            false,
            counts,
        );
    }

    if response.clicked() {
        let at = response.interact_pointer_pos();
        let side = match (back, at) {
            (Some(back), Some(at)) if at.x >= back.min.x - space::S1 => Side::Back,
            _ => Side::Front,
        };
        let modifiers = ui.input(|i| i.modifiers);
        pick(cx, local, args.index, side, modifiers, out);
    }
    response.context_menu(|ui| {
        ui.add_enabled(
            false,
            Button::new(env.texts.get("panel-sheets-menu-export")),
        )
        .on_disabled_hover_text(env.texts.get("panel-sheets-export-later"));
    });
    response
}

/// A click on a sheet: Ctrl adds or takes it from the picked ones, Shift picks the span from
/// the last one picked; a plain click shows the sheet on the side that was clicked.
fn pick(
    cx: &Cx<'_>,
    local: &mut Local,
    index: usize,
    side: Side,
    modifiers: Modifiers,
    out: &mut Vec<Out>,
) {
    if modifiers.shift
        && let Some(anchor) = local.anchor
    {
        local.picked = model::span(cx.shown, anchor, index);
    } else if modifiers.command {
        match local.picked.iter().position(|&i| i == index) {
            Some(at) => {
                local.picked.remove(at);
            }
            None => local.picked.push(index),
        }
        local.anchor = Some(index);
    } else {
        local.picked.clear();
        local.anchor = Some(index);
        out.push(show_request(cx.doc, &cx.sheets[index], side));
    }
}

/// One thumbnail: a side of a sheet, drawn into the place of its paper.
struct Thumb<'a> {
    paper: Rect,
    sheet: &'a ImposedSheet,
    issues: &'a [Issue],
    side: Side,
    scene: Scene,
    viewport: Viewport,
    wanted: pages::Wanted,
}

fn sheet_of(store: &SliceStore, key: SheetKey) -> Option<(&ImposedSheet, &[Issue])> {
    let entry = store.get(&Slice::Sheet {
        layout: key.layout,
        index: key.index,
    })?;
    match entry.data.as_ref()? {
        SliceData::Sheet { sheet, issues } => Some((sheet, issues)),
        _ => None,
    }
}

/// The thumbnails of the sheets in view: the paper of every one, and the pages on it for those
/// whose sheet has arrived. The sheet is asked for only while it is in view.
fn thumbnails(ui: &Ui, env: &Env<'_>, cx: &Cx<'_>, visible: &[Visible], geo: Geo) {
    let Some(store) = env.state.store_of(cx.doc) else {
        return;
    };
    let t = env.t;
    let painter = ui.painter();
    let ctx = ui.ctx();
    let mut asked: Vec<Slice> = Vec::new();
    let mut thumbs: Vec<Thumb<'_>> = Vec::new();
    for shown in visible {
        let summary = &cx.sheets[shown.index];
        let (front, back) = geo.cells(shown.rect);
        let loaded = sheet_of(store, summary.id);
        asked.push(Slice::Sheet {
            layout: summary.id.layout,
            index: summary.id.index,
        });
        let kind = back_of(summary);
        for (cell, side) in [(Some(front), Side::Front), (back, Side::Back)] {
            let Some(cell) = cell else { continue };
            if side == Side::Back && kind == Back::None {
                continue;
            }
            let paper = geo.paper_in(cell, summary.paper_rect);
            if side == Side::Back && kind == Back::SameForm {
                // The form of the front is printed again: only said, not drawn twice.
                painter.rect_filled(paper, 0.0, t.surface_2);
                painter.rect_stroke(paper, 0.0, Stroke::new(1.0, t.border), StrokeKind::Inside);
                painter.with_clip_rect(paper).text(
                    paper.center(),
                    Align2::CENTER_CENTER,
                    env.texts.get("panel-sheets-same-form"),
                    FontId::proportional(size::XS),
                    t.text_secondary,
                );
                continue;
            }
            let scene = loaded.and_then(|(sheet, _)| Scene::build(sheet, side, &[]));
            match (loaded, scene) {
                (Some((sheet, issues)), Some(scene)) => {
                    let mut viewport = Viewport::new(ScreenSize::new(
                        f64::from(paper.width()),
                        f64::from(paper.height()),
                    ));
                    viewport.fit(summary.paper_rect, 0.0);
                    thumbs.push(Thumb {
                        paper,
                        sheet,
                        issues,
                        side,
                        scene,
                        viewport,
                        wanted: pages::Wanted::default(),
                    });
                }
                _ => {
                    // Not there yet: the paper, from the list.
                    painter.rect_filled(paper, 0.0, t.paper);
                    painter.rect_stroke(
                        paper,
                        0.0,
                        Stroke::new(1.0, t.border_strong),
                        StrokeKind::Outside,
                    );
                }
            }
        }
    }
    let surfaces: Vec<_> = thumbs
        .iter()
        .map(|thumb| match thumb.side {
            Side::Front => &thumb.sheet.front,
            Side::Back => thumb.sheet.back.as_ref().unwrap_or(&thumb.sheet.front),
        })
        .collect();
    let needed = pages::slices_of(surfaces.iter().copied());
    // Of the sheets in view only the ones that need a request count against the limit, so that a
    // window that shows more than the limit loads them all over a few frames.
    let mut asked = frame::within_budget(store, asked, MAX_ASKED);
    asked.extend(needed.iter().cloned());
    frame::want(ctx, cx.doc, asked);

    let mut pages = Pages::of(store, &needed);
    let ppp = ctx.pixels_per_point();
    let panels: Vec<Panel> = thumbs
        .iter()
        .map(|thumb| Panel {
            side: thumb.side,
            transform: Transform::IDENTITY,
            faded: false,
        })
        .collect();
    for ((thumb, surface), panel) in thumbs.iter_mut().zip(&surfaces).zip(&panels) {
        thumb.wanted = pages::wanted(&mut pages, &[(*panel, *surface)], &thumb.viewport, ppp);
    }
    let all: Vec<_> = thumbs
        .iter()
        .flat_map(|thumb| thumb.wanted.frame.visible.iter().cloned())
        .collect();
    let drawings = env
        .thumbs
        .drawings(ctx, env.render, &env.state.settings, all);

    let colours = Colours::default();
    let mut overlays = Overlays::NONE;
    overlays.set(Overlay::Thumbnails, true);
    let names = |id| pages.file_name(id);
    let mut from = 0;
    for ((thumb, surface), panel) in thumbs.iter().zip(&surfaces).zip(&panels) {
        let to = from + thumb.wanted.frame.visible.len();
        let own = drawings.get(from..to).unwrap_or_default();
        from = to;
        let sides = [(*panel, *surface)];
        let shown = pages::shown(&pages, &sides, &thumb.wanted, own);
        let paper_painter = ui.painter_at(thumb.paper);
        paint::side(
            &Ctx {
                painter: &paper_painter,
                viewport: thumb.viewport,
                origin: thumb.paper.min,
                tokens: t,
                colours: &colours,
                overlays,
                unit: spork_canvas::ruler::unit_of(env.state.settings.units),
                decimal: spork_geom::DecimalStyle::Point,
                texts: env.texts,
                scheme: None,
            },
            &SideData {
                sheet: thumb.sheet,
                layout: None,
                surface,
                scene: &thumb.scene,
                panel: *panel,
                issues: thumb.issues,
                names: &names,
                shown: &shown[0],
                selection: &[],
                hidden: &BTreeSet::new(),
            },
        );
    }
}

/// The keys of the strip, while one of its sheets has the focus: PageUp, PageDown and the
/// horizontal arrows step, Home and End go to the ends, Enter shows the sheet, Ctrl+G opens the
/// jump field.
fn keys(
    ctx: &egui::Context,
    cx: &Cx<'_>,
    local: &mut Local,
    focused: Option<usize>,
    out: &mut Vec<Out>,
) {
    let jump_focused = ctx.memory(|m| m.has_focus(jump_id(cx.doc)));
    if focused.is_none() && !jump_focused {
        return;
    }
    claim_key(ctx, Key::G);
    if focused.is_none() {
        return;
    }
    for key in [
        Key::PageUp,
        Key::PageDown,
        Key::Home,
        Key::End,
        Key::ArrowLeft,
        Key::ArrowRight,
        Key::Enter,
    ] {
        claim_key(ctx, key);
    }
    let pressed = |key: Key, modifiers: Modifiers| ctx.input_mut(|i| i.consume_key(modifiers, key));
    if pressed(Key::G, Modifiers::COMMAND) {
        local.jump_focus = true;
        return;
    }
    let none = Modifiers::NONE;
    if pressed(Key::PageUp, none) || pressed(Key::ArrowLeft, none) {
        step(cx, local, -1, out);
    } else if pressed(Key::PageDown, none) || pressed(Key::ArrowRight, none) {
        step(cx, local, 1, out);
    } else if pressed(Key::Home, none) {
        end(cx, local, false, out);
    } else if pressed(Key::End, none) {
        end(cx, local, true, out);
    } else if pressed(Key::Enter, none)
        && let Some(index) = focused
    {
        out.push(show_request(cx.doc, &cx.sheets[index], cx.view.active_side));
    }
}

#[cfg(test)]
mod tests {
    use spork_model::common::LayoutId;

    use super::*;

    fn group(start: usize, end: usize, layout: u128) -> Group {
        Group {
            key: (Some(LayoutId(uuid::Uuid::from_u128(layout))), None),
            layout: Some(LayoutId(uuid::Uuid::from_u128(layout))),
            part: None,
            members: start..end,
        }
    }

    #[test]
    fn a_group_has_a_header_before_its_sheets_and_a_folded_one_has_nothing_else() {
        let groups = [group(0, 3, 1), group(3, 5, 2)];
        let (cells, width) = plan(&groups, true, &[], 100.0);
        assert_eq!(
            cells,
            vec![
                Cell::Header { group: 0, x: 0.0 },
                Cell::Item {
                    place: 0,
                    x: HEADER_W + GAP
                },
                Cell::Item {
                    place: 1,
                    x: HEADER_W + GAP + 108.0
                },
                Cell::Item {
                    place: 2,
                    x: HEADER_W + GAP + 216.0
                },
                Cell::Header {
                    group: 1,
                    x: HEADER_W + GAP + 324.0
                },
                Cell::Item {
                    place: 3,
                    x: 2.0 * HEADER_W + 2.0 * GAP + 324.0
                },
                Cell::Item {
                    place: 4,
                    x: 2.0 * HEADER_W + 2.0 * GAP + 432.0
                },
            ]
        );
        assert!((width - (2.0 * HEADER_W + 2.0 * GAP + 432.0 + 100.0)).abs() < 1e-3);
        let (folded, _) = plan(&groups, true, &[groups[0].key], 100.0);
        assert_eq!(folded.len(), 4, "{folded:?}");
        assert!(matches!(folded[0], Cell::Header { group: 0, .. }));
        assert!(matches!(folded[1], Cell::Header { group: 1, .. }));
        // Without headers nothing can be folded.
        let (flat, _) = plan(&groups, false, &[groups[0].key], 100.0);
        assert_eq!(flat.len(), 5);
    }

    #[test]
    fn only_the_entries_that_touch_the_visible_part_are_in_view() {
        let groups = [group(0, 500, 1)];
        let (cells, _) = plan(&groups, false, &[], 100.0);
        // A strip 1000 points wide at an offset of 5000: about ten entries of 108 points.
        let visible: Vec<_> = in_view(&cells, 100.0, 5000.0, 6000.0).collect();
        assert!((9..=11).contains(&visible.len()), "{}", visible.len());
        assert!(
            visible
                .iter()
                .all(|cell| cell.x() + 100.0 >= 5000.0 && cell.x() <= 6000.0)
        );
    }
}
