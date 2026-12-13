// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Structure" (`docs/specs/ui/panels-core.md` 6): the tree of the job, the part of
//! the application that can be used without the mouse and says what is where. Each row has an eye
//! and a lock (what the canvas hides and does not touch, kept by the app and not in the job) and
//! the findings that name it.
//!
//! The sheets and slots are loaded when a node is opened. A selection that changes on the canvas
//! opens the tree down to the node and scrolls to it, without moving the focus.

pub mod model;

use std::collections::BTreeSet;

use egui::{Align2, FontId, Key, Modifiers, Rect, Role, Sense, Ui, WidgetInfo, pos2, vec2};
use spork_geom::Side;
use spork_model::{EntityPath, LayoutId, PropertyPath};
use spork_session::{
    Command, DocId, Request, SelectMode, SelectionItem, Slice, SliceData, ViewChange,
};

use self::model::{Input, Label, Node, Row};
use super::frame;
use crate::canvas::flags::{Edit, Flag};
use crate::canvas::header;
use crate::canvas::paint;
use crate::design::icons::{self, Icon};
use crate::design::tokens::space;
use crate::session::{SliceState, SliceStore};
use crate::shell::chrome::{Env, Out, claim_key};
use crate::texts::Texts;

/// Height of a row.
const ROW_H: f32 = 24.0;
/// Indent per level.
const INDENT: f32 = 16.0;
/// Side of the eye and the lock.
const ICON: f32 = 14.0;
/// The most sheets whose slice is asked for at the same time.
const MAX_OPEN_SHEETS: usize = 32;

/// What the panel keeps between frames, for each document.
#[derive(Clone, Debug, Default)]
struct Local {
    /// Nodes the user opened that are closed by default.
    opened: BTreeSet<Node>,
    /// Nodes the user closed that are open by default.
    closed: BTreeSet<Node>,
    /// The row that has the keyboard.
    current: Option<Node>,
    /// The focus goes to `current` as soon as its row is drawn.
    focus: bool,
    /// The node the tree scrolls to as soon as its row is drawn.
    reveal: Option<Node>,
    /// The selection of the view the tree was opened for last.
    seen: Vec<SelectionItem>,
    /// A name being typed (`F2`).
    rename: Option<(Node, String)>,
    /// The field of the name takes the focus when it is drawn.
    rename_focus: bool,
    /// A row asked for the focus in this frame: the rows drawn after it, which still have the
    /// focus until the next frame, must not take `current` back.
    moved: bool,
}

impl Local {
    fn is_open(&self, node: &Node) -> bool {
        self.opened.contains(node) || (node.default_open() && !self.closed.contains(node))
    }

    fn set_open(&mut self, node: &Node, open: bool) {
        if open {
            self.closed.remove(node);
            if !node.default_open() {
                self.opened.insert(node.clone());
            }
        } else {
            self.opened.remove(node);
            if node.default_open() {
                self.closed.insert(node.clone());
            }
        }
    }
}

fn local_id(doc: DocId) -> egui::Id {
    egui::Id::unique(("structure", doc.0))
}

fn row_id(doc: DocId, node: &Node) -> egui::Id {
    egui::Id::unique(("structure-row", doc.0, node))
}

/// A short note in the middle of the panel.
fn note(ui: &mut Ui, env: &Env<'_>, key: &str) {
    ui.add_space(space::S3);
    ui.vertical_centered(|ui| {
        ui.colored_label(env.t.text_secondary, env.texts.get(key));
    });
}

/// The open sheets to ask for in this frame: every one the store has (asking for it again costs
/// nothing), and at most `limit` of those that need a request (not there yet, or out of date and
/// not under way), in the order of the tree. What is left over comes in a later frame, when the
/// ones before it are under way, so no open sheet stays without its slice.
fn sheets_to_ask(
    store: &SliceStore,
    open: impl IntoIterator<Item = Slice>,
    limit: usize,
) -> Vec<Slice> {
    let mut budget = limit;
    let mut asked = Vec::new();
    for slice in open {
        let needs_a_request = store
            .get(&slice)
            .is_none_or(|e| e.state == SliceState::Stale && !e.in_flight());
        if needs_a_request {
            if budget == 0 {
                continue;
            }
            budget -= 1;
        }
        asked.push(slice);
    }
    asked
}

/// The panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        return;
    };
    let ctx = ui.ctx().clone();
    let Some(store) = env.state.store_of(doc) else {
        note(ui, env, "panel-structure-loading");
        return;
    };
    let sheets = header::sheets(store).unwrap_or(&[]);
    let mut wanted = vec![
        Slice::Meta,
        Slice::Products,
        Slice::Imposed { layout: None },
        Slice::Issues,
    ];
    let mut layout_ids: Vec<LayoutId> = Vec::new();
    for sheet in sheets {
        if !layout_ids.contains(&sheet.id.layout) {
            layout_ids.push(sheet.id.layout);
        }
    }
    wanted.extend(layout_ids.iter().map(|&id| Slice::Layout { id }));
    frame::want(&ctx, doc, wanted);

    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    // The sheets that are open are asked for, as far as they have a layout.
    let open_sheets = local.opened.iter().filter_map(|node| match node {
        Node::Sheet { layout, index } => Some(Slice::Sheet {
            layout: *layout,
            index: *index,
        }),
        _ => None,
    });
    frame::want(
        &ctx,
        doc,
        sheets_to_ask(store, open_sheets, MAX_OPEN_SHEETS),
    );

    let products = products_of(store);
    let layouts = layout_ids
        .iter()
        .filter_map(|&id| layout_of(store, id).map(|layout| (id, layout)))
        .collect();
    let issues = issues_of(store);
    let loaded = |layout: LayoutId, index: u32| sheet_of(store, layout, index);
    let input = Input {
        job: job_name(store),
        products,
        sheets,
        layouts,
        loaded: &loaded,
        issues,
        flags: env.flags,
    };

    // A selection that changed (on the canvas, or by a command) opens the tree down to its node.
    let view = env.state.view(doc).cloned().unwrap_or_default();
    if view.selection != local.seen {
        local.seen = view.selection.clone();
        if let Some(node) = view.selection.iter().find_map(Node::of_selection) {
            for above in model::ancestors(&input, &node) {
                local.set_open(&above, true);
            }
            local.reveal = Some(node);
        }
    }
    let rows = model::rows(&input, &|node| local.is_open(node));
    if rows.is_empty() {
        let loading = header::sheets(store).is_none();
        note(
            ui,
            env,
            if loading {
                "panel-structure-loading"
            } else {
                "panel-structure-empty"
            },
        );
        ctx.data_mut(|d| d.insert_temp(id, local));
        return;
    }
    let selected = model::selected(&view.selection);
    let active = view
        .active_layout
        .map(|layout| (layout, view.active_sheet, view.active_side));
    let numbers = |layout: LayoutId, index: u32| {
        sheets
            .iter()
            .find(|s| s.id.layout == layout && s.id.index == index)
            .map_or(index + 1, |s| s.position + 1)
    };
    let cx = Cx {
        doc,
        rows: &rows,
        selected: &selected,
        active,
        numbers: &numbers,
    };
    let tree = ui.interact(ui.max_rect(), id.with("tree"), Sense::hover());
    tree.widget_info(|| {
        WidgetInfo::labeled(Role::Tree, true, env.texts.get("panel-structure-list"))
    });
    keys(ui, env, &cx, &mut local, out);
    list(ui, env, &cx, &mut local, out);
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// What the rows are drawn from.
struct Cx<'a> {
    doc: DocId,
    rows: &'a [Row],
    selected: &'a BTreeSet<Node>,
    /// The sheet and side the view shows.
    active: Option<(LayoutId, u32, Side)>,
    /// The number of a sheet in the job, from its layout and index.
    numbers: &'a dyn Fn(LayoutId, u32) -> u32,
}

fn products_of(store: &SliceStore) -> &[spork_model::Product] {
    match store
        .get(&Slice::Products)
        .and_then(|entry| entry.data.as_ref())
    {
        Some(SliceData::Products { products }) => products,
        _ => &[],
    }
}

fn layout_of(store: &SliceStore, id: LayoutId) -> Option<&spork_model::Layout> {
    match store.get(&Slice::Layout { id })?.data.as_ref()? {
        SliceData::Layout { layout } => Some(layout),
        _ => None,
    }
}

fn sheet_of(
    store: &SliceStore,
    layout: LayoutId,
    index: u32,
) -> Option<&spork_model::ImposedSheet> {
    match store.get(&Slice::Sheet { layout, index })?.data.as_ref()? {
        SliceData::Sheet { sheet, .. } => Some(sheet),
        _ => None,
    }
}

fn issues_of(store: &SliceStore) -> &[spork_model::Issue] {
    match store
        .get(&Slice::Issues)
        .and_then(|entry| entry.data.as_ref())
    {
        Some(SliceData::Issues { issues }) => issues,
        _ => &[],
    }
}

fn job_name(store: &SliceStore) -> String {
    match store
        .get(&Slice::Meta)
        .and_then(|entry| entry.data.as_ref())
    {
        Some(SliceData::Meta { meta }) => meta.name.clone(),
        _ => String::new(),
    }
}

/// The words of a row.
fn text_of(texts: &Texts, label: &Label) -> String {
    match label {
        Label::Job(name) => texts.fmt("panel-structure-job", &[("name", name)]),
        Label::Product(name) => texts.fmt("panel-structure-product", &[("name", name)]),
        Label::Part { name, pages } => texts.fmt(
            "panel-structure-part",
            &[("name", name), ("pages", &pages.to_string())],
        ),
        Label::Shared => texts.get("panel-structure-shared"),
        Label::Layout(name) => texts.fmt("panel-structure-layout", &[("name", name)]),
        Label::Sheet { number, style } => texts.fmt(
            "panel-structure-sheet",
            &[
                ("number", &number.to_string()),
                ("style", &texts.get(style_id(*style))),
            ],
        ),
        Label::Side(side) => texts.get(side_id(*side)),
        Label::Slot { number, page } => match page {
            Some(page) => texts.fmt(
                "panel-structure-slot",
                &[("number", &number.to_string()), ("page", &page.to_string())],
            ),
            None => texts.fmt(
                "panel-structure-slot-empty",
                &[("number", &number.to_string())],
            ),
        },
        Label::Marks => texts.get("panel-structure-marks"),
        Label::Mark { name, kind, number } => match (name, kind) {
            (Some(name), Some(kind)) => texts.fmt(
                "panel-structure-mark",
                &[("name", name), ("kind", &texts.get(kind))],
            ),
            _ => texts.fmt(
                "panel-structure-mark-library",
                &[("number", &number.to_string())],
            ),
        },
    }
}

fn side_id(side: Side) -> &'static str {
    match side {
        Side::Front => "panel-structure-side-front",
        Side::Back => "panel-structure-side-back",
    }
}

fn style_id(style: spork_model::layout::WorkStyle) -> &'static str {
    use spork_model::layout::WorkStyle;
    match style {
        WorkStyle::Simplex => "panel-structure-style-simplex",
        WorkStyle::WorkAndBack => "panel-structure-style-work-and-back",
        WorkStyle::WorkAndTurn => "panel-structure-style-work-and-turn",
        WorkStyle::WorkAndTumble => "panel-structure-style-work-and-tumble",
        WorkStyle::Perfecting => "panel-structure-style-perfecting",
        WorkStyle::WorkAndTwist => "panel-structure-style-work-and-twist",
    }
}

/// What a screen reader says of a row: "Nutzen 5, Seite 17, Vorderseite von Bogen 3, gesperrt,
/// eine Warnung".
fn name_of(env: &Env<'_>, cx: &Cx<'_>, row: &Row) -> String {
    let texts = env.texts;
    let mut name = match (&row.node, &row.label) {
        (
            Node::Slot {
                layout,
                sheet,
                slot,
            },
            Label::Slot { number, page },
        ) => {
            let place = texts.fmt(
                "panel-structure-name-place",
                &[
                    ("side", &texts.get(side_id(slot.side))),
                    ("sheet", &(cx.numbers)(*layout, *sheet).to_string()),
                ],
            );
            match page {
                Some(page) => texts.fmt(
                    "panel-structure-name-slot",
                    &[
                        ("number", &number.to_string()),
                        ("page", &page.to_string()),
                        ("place", &place),
                    ],
                ),
                None => texts.fmt(
                    "panel-structure-name-slot-empty",
                    &[("number", &number.to_string()), ("place", &place)],
                ),
            }
        }
        (Node::Side { layout, sheet, .. }, Label::Side(side)) => texts.fmt(
            "panel-structure-name-side",
            &[
                ("side", &texts.get(side_id(*side))),
                ("sheet", &(cx.numbers)(*layout, *sheet).to_string()),
            ],
        ),
        (_, label) => text_of(texts, label),
    };
    if row.locked {
        name.push_str(", ");
        name.push_str(&texts.get("panel-structure-state-locked"));
    }
    if row.hidden {
        name.push_str(", ");
        name.push_str(&texts.get("panel-structure-state-hidden"));
    }
    for (count, key) in row.issues.iter().zip([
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

/// The request a choice of the node makes: selecting what can be selected, showing sheets and
/// sides.
fn choose(doc: DocId, node: &Node, extend: bool) -> Option<Out> {
    let change = match node {
        Node::Sheet { layout, index } => ViewChange::Show {
            layout: *layout,
            sheet: *index,
            side: Side::Front,
        },
        Node::Side {
            layout,
            sheet,
            side,
        } => ViewChange::Show {
            layout: *layout,
            sheet: *sheet,
            side: *side,
        },
        other => ViewChange::Select {
            items: vec![other.selection()?],
            mode: if extend {
                SelectMode::Toggle
            } else {
                SelectMode::Replace
            },
        },
    };
    Some(Out::Request(Box::new(Request::UpdateView { doc, change })))
}

/// The request that renames a product, a part or a layout.
fn rename_request(doc: DocId, node: &Node, name: &str) -> Option<Out> {
    let target = match node {
        Node::Product(id) => EntityPath::Product { id: *id },
        Node::Part(id) => EntityPath::Part { id: *id },
        Node::Layout(id) => EntityPath::Layout { id: *id },
        _ => return None,
    };
    Some(Out::Request(Box::new(Request::Dispatch {
        doc,
        command: Command::SetProperty {
            path: PropertyPath {
                target,
                pointer: "/name".to_owned(),
            },
            value: serde_json::Value::String(name.to_owned()),
        },
        if_revision: None,
    })))
}

/// The plain name a row can be renamed to start from.
fn plain_name(row: &Row) -> Option<String> {
    match &row.label {
        Label::Product(name) | Label::Layout(name) => Some(name.clone()),
        Label::Part { name, .. } => Some(name.clone()),
        _ => None,
    }
}

fn flag_out(cx: &Cx<'_>, row: &Row, flag: Flag) -> Option<Out> {
    let item = row.node.item()?;
    let on = match flag {
        Flag::Hidden => !row.hidden_own,
        Flag::Locked => !row.locked_own,
    };
    Some(Out::Flag(Edit {
        doc: cx.doc,
        flag,
        item,
        on,
    }))
}

/// The keys of the tree, while one of its rows has the focus.
fn keys(ui: &Ui, env: &Env<'_>, cx: &Cx<'_>, local: &mut Local, out: &mut Vec<Out>) {
    let ctx = ui.ctx();
    if local.rename.is_some() {
        return;
    }
    let in_tree = cx
        .rows
        .iter()
        .any(|row| ctx.memory(|m| m.has_focus(row_id(cx.doc, &row.node))));
    if !in_tree {
        return;
    }
    let at = local
        .current
        .as_ref()
        .and_then(|node| model::position(cx.rows, node))
        .unwrap_or(0);
    for key in [
        Key::ArrowUp,
        Key::ArrowDown,
        Key::ArrowLeft,
        Key::ArrowRight,
        Key::Home,
        Key::End,
        Key::Enter,
        Key::Space,
        Key::F2,
        Key::H,
        Key::L,
    ] {
        claim_key(ctx, key);
    }
    let pressed = |key: Key, modifiers: Modifiers| ctx.input_mut(|i| i.consume_key(modifiers, key));
    let row = &cx.rows[at];
    let mut go: Option<usize> = None;
    if pressed(Key::ArrowDown, Modifiers::NONE) {
        go = Some((at + 1).min(cx.rows.len() - 1));
    } else if pressed(Key::ArrowUp, Modifiers::NONE) {
        go = Some(at.saturating_sub(1));
    } else if pressed(Key::Home, Modifiers::NONE) {
        go = Some(0);
    } else if pressed(Key::End, Modifiers::NONE) {
        go = Some(cx.rows.len() - 1);
    } else if pressed(Key::ArrowRight, Modifiers::NONE) {
        match row.open {
            Some(false) => local.set_open(&row.node, true),
            Some(true) => go = model::first_child(cx.rows, at),
            None => {}
        }
    } else if pressed(Key::ArrowLeft, Modifiers::NONE) {
        if row.open == Some(true) {
            local.set_open(&row.node, false);
        } else {
            go = model::parent(cx.rows, at);
        }
    } else if pressed(Key::Enter, Modifiers::NONE) {
        out.extend(choose(cx.doc, &row.node, false));
    } else if pressed(Key::Space, Modifiers::NONE) {
        if let Some(open) = row.open {
            local.set_open(&row.node, !open);
        }
    } else if pressed(Key::H, Modifiers::COMMAND) {
        out.extend(flag_out(cx, row, Flag::Hidden));
    } else if pressed(Key::L, Modifiers::COMMAND) {
        out.extend(flag_out(cx, row, Flag::Locked));
    } else if pressed(Key::F2, Modifiers::NONE) {
        if let Some(name) = plain_name(row)
            && frame::writable(env)
        {
            local.rename = Some((row.node.clone(), name));
            local.rename_focus = true;
        }
    } else {
        // A letter goes to the next row that starts with it.
        let letters: Vec<char> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Text(text) if !i.modifiers.command => text.chars().next(),
                    _ => None,
                })
                .filter(|c| c.is_alphanumeric())
                .collect()
        });
        if let Some(letter) = letters.first() {
            go = model::jump(cx.rows, at, *letter, &|row| text_of(env.texts, &row.label));
        }
    }
    if let Some(to) = go {
        local.current = Some(cx.rows[to].node.clone());
        local.focus = true;
        local.reveal = Some(cx.rows[to].node.clone());
    }
}

/// The scrolling list of rows.
fn list(ui: &mut Ui, env: &Env<'_>, cx: &Cx<'_>, local: &mut Local, out: &mut Vec<Out>) {
    local.moved = false;
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("structure-scroll", cx.doc.0))
        .auto_shrink([false, false]);
    if let Some(node) = &local.reveal
        && let Some(at) = model::position(cx.rows, node)
    {
        let height = ui.available_height();
        let top = (at as f32 * ROW_H - (height - ROW_H) / 2.0).max(0.0);
        area = area.vertical_scroll_offset(top);
        local.reveal = None;
    }
    area.show_rows(ui, ROW_H, cx.rows.len(), |ui, range| {
        for at in range {
            row(ui, env, cx, at, local, out);
        }
    });
}

/// One row: the chevron, the words, the findings, the eye and the lock.
fn row(ui: &mut Ui, env: &Env<'_>, cx: &Cx<'_>, at: usize, local: &mut Local, out: &mut Vec<Out>) {
    let row = &cx.rows[at];
    let t = env.t;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
    let id = row_id(cx.doc, &row.node);
    let response = ui.interact(rect, id, Sense::click());
    let selected = cx.selected.contains(&row.node)
        || match (&row.node, cx.active) {
            (Node::Sheet { layout, index }, Some((l, i, _))) => layout == &l && *index == i,
            (
                Node::Side {
                    layout,
                    sheet,
                    side,
                },
                Some((l, i, s)),
            ) => layout == &l && *sheet == i && *side == s,
            _ => false,
        };
    let name = name_of(env, cx, row);
    response.widget_info(|| WidgetInfo::labeled(Role::TreeItem, true, &name));
    // A tree item is selected and expanded, not toggled.
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_selected(selected);
        if let Some(open) = row.open {
            node.set_expanded(open);
        }
    });
    if local.focus && local.current.as_ref() == Some(&row.node) {
        response.request_focus();
        local.focus = false;
        local.moved = true;
    }
    if response.has_focus() {
        if !local.moved && !local.focus {
            local.current = Some(row.node.clone());
        }
        // The arrows move between rows, not between widgets.
        ui.ctx().memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..egui::EventFilter::default()
                },
            );
        });
    }
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 2.0, t.accent.gamma_multiply(0.22));
    } else if response.hovered() {
        painter.rect_filled(rect, 2.0, t.text_secondary.gamma_multiply(0.1));
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            2.0,
            egui::Stroke::new(1.5, t.accent),
            egui::StrokeKind::Inside,
        );
    }
    let dim = if row.hidden { 0.5 } else { 1.0 };
    let x = rect.min.x + 6.0 + row.depth as f32 * INDENT;
    if let Some(open) = row.open {
        let chevron = Rect::from_center_size(pos2(x + 6.0, rect.center().y), vec2(12.0, 12.0));
        let icon = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronUp
        };
        // The up chevron turned to the right is drawn by the plain glyph.
        if open {
            icons::paint(painter, chevron, icon, t.text_secondary);
        } else {
            painter.text(
                chevron.center(),
                Align2::CENTER_CENTER,
                "\u{25B8}",
                FontId::proportional(12.0),
                t.text_secondary,
            );
        }
    }
    // The right part: the lock, the eye, the findings.
    let lock = Rect::from_center_size(
        pos2(rect.max.x - 6.0 - ICON / 2.0, rect.center().y),
        vec2(ICON, ICON),
    );
    let eye = lock.translate(vec2(-(ICON + 6.0), 0.0));
    let mut right = eye.min.x - 6.0;
    if row.node.item().is_some() {
        flag_button(ui, env, cx, row, eye, Flag::Hidden, out);
        flag_button(ui, env, cx, row, lock, Flag::Locked, out);
    } else {
        right = rect.max.x - 6.0;
    }
    let painter = ui.painter();
    paint::counters(
        painter,
        t,
        pos2(right, rect.center().y - 7.0),
        false,
        row.issues.map(|n| n as usize),
    );
    let label_x = x + 18.0;
    let editing = local
        .rename
        .as_ref()
        .is_some_and(|(node, _)| node == &row.node);
    if editing {
        rename_field(ui, rect, label_x, local, cx.doc, out);
    } else {
        painter.with_clip_rect(rect).text(
            pos2(label_x, rect.center().y),
            Align2::LEFT_CENTER,
            text_of(env.texts, &row.label),
            FontId::proportional(13.0),
            t.text_primary.gamma_multiply(dim),
        );
    }
    if response.clicked() {
        local.current = Some(row.node.clone());
        let extend = ui.input(|i| i.modifiers.command);
        out.extend(choose(cx.doc, &row.node, extend));
        if row.open.is_some()
            && ui
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| p.x < label_x)
        {
            local.set_open(&row.node, row.open != Some(true));
        }
    }
    if response.double_clicked()
        && let Some(open) = row.open
    {
        local.set_open(&row.node, !open);
    }
    response.context_menu(|ui| menu(ui, env, cx, row, local, out));
}

/// The eye or the lock of a row.
fn flag_button(
    ui: &mut Ui,
    env: &Env<'_>,
    cx: &Cx<'_>,
    row: &Row,
    rect: Rect,
    flag: Flag,
    out: &mut Vec<Out>,
) {
    let (icon, on, own, key) = match flag {
        Flag::Hidden => (
            Icon::Eye,
            row.hidden,
            row.hidden_own,
            "panel-structure-hide",
        ),
        Flag::Locked => (
            Icon::Lock,
            row.locked,
            row.locked_own,
            "panel-structure-lock",
        ),
    };
    // The buttons are not stops of the Tab key: the keys of the row do their work.
    let sense = Sense::CLICK;
    let id = row_id(cx.doc, &row.node).with(match flag {
        Flag::Hidden => "eye",
        Flag::Locked => "lock",
    });
    let response = ui
        .interact(rect, id, sense)
        .on_hover_text(env.texts.get(key));
    let t = env.t;
    // An eye is on (strong) while the item is shown; a lock is strong while it is locked. What
    // holds only because the layout or the side holds it is drawn fainter.
    let strong = match flag {
        Flag::Hidden => !on,
        Flag::Locked => on,
    };
    let colour = if strong {
        if own || flag == Flag::Hidden {
            t.text_primary
        } else {
            t.text_secondary
        }
    } else {
        t.text_secondary.gamma_multiply(0.45)
    };
    icons::paint(ui.painter(), rect, icon, colour);
    if flag == Flag::Hidden && on {
        // A hidden item has the eye struck through.
        ui.painter().line_segment(
            [rect.left_bottom(), rect.right_top()],
            egui::Stroke::new(1.5, colour),
        );
    }
    if response.clicked() {
        out.extend(flag_out(cx, row, flag));
    }
}

/// The field a name is typed into.
fn rename_field(
    ui: &mut Ui,
    rect: Rect,
    x: f32,
    local: &mut Local,
    doc: DocId,
    out: &mut Vec<Out>,
) {
    let Some((node, text)) = local.rename.as_mut() else {
        return;
    };
    let field = Rect::from_min_max(
        pos2(x, rect.min.y + 1.0),
        pos2(rect.max.x - 4.0, rect.max.y - 1.0),
    );
    let response = ui.put(
        field,
        egui::TextEdit::singleline(text).desired_width(field.width()),
    );
    if local.rename_focus {
        response.request_focus();
        local.rename_focus = false;
    }
    let escape = ui.input(|i| i.key_pressed(Key::Escape));
    let enter = ui.input(|i| i.key_pressed(Key::Enter));
    if escape {
        local.rename = None;
    } else if enter || response.lost_focus() {
        let name = text.trim().to_owned();
        let node = node.clone();
        local.rename = None;
        if enter && !name.is_empty() {
            out.extend(rename_request(doc, &node, &name));
        }
        local.current = Some(node);
        local.focus = true;
    }
}

/// The context menu of a row.
fn menu(ui: &mut Ui, env: &Env<'_>, cx: &Cx<'_>, row: &Row, local: &mut Local, out: &mut Vec<Out>) {
    let texts = env.texts;
    let can_choose = choose(cx.doc, &row.node, false);
    let key = match &row.node {
        Node::Sheet { .. } | Node::Side { .. } => "panel-structure-menu-show",
        _ => "panel-structure-menu-select",
    };
    if ui
        .add_enabled(can_choose.is_some(), egui::Button::new(texts.get(key)))
        .clicked()
    {
        out.extend(can_choose);
        ui.close();
    }
    if let Some(item) = row.node.item() {
        let _ = item;
        let hide = if row.hidden_own {
            "panel-structure-menu-show-item"
        } else {
            "panel-structure-menu-hide"
        };
        if ui.button(texts.get(hide)).clicked() {
            out.extend(flag_out(cx, row, Flag::Hidden));
            ui.close();
        }
        let lock = if row.locked_own {
            "panel-structure-menu-unlock"
        } else {
            "panel-structure-menu-lock"
        };
        if ui.button(texts.get(lock)).clicked() {
            out.extend(flag_out(cx, row, Flag::Locked));
            ui.close();
        }
    }
    if let Some(name) = plain_name(row) {
        let enabled = frame::writable(env);
        if ui
            .add_enabled(
                enabled,
                egui::Button::new(texts.get("panel-structure-menu-rename")),
            )
            .clicked()
        {
            local.rename = Some((row.node.clone(), name));
            local.rename_focus = true;
            ui.close();
        }
    }
    if let Node::Layout(_) = row.node {
        ui.separator();
        frame::command_menu_item(
            ui,
            env,
            "job.duplicate_layout",
            "cmd-job-duplicate-layout",
            out,
        );
        frame::command_menu_item(ui, env, "job.delete_layout", "cmd-job-delete-layout", out);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn sheet(layout: LayoutId, index: u32) -> Slice {
        Slice::Sheet { layout, index }
    }

    #[test]
    fn open_sheets_beyond_the_limit_are_asked_for_when_the_first_ones_are_under_way() {
        let layout = LayoutId::from(uuid::Uuid::from_u128(1));
        let open: Vec<Slice> = (0..40).map(|i| sheet(layout, i)).collect();
        let mut store = SliceStore::new();
        // The first frame asks for the first four of them only.
        let first = sheets_to_ask(&store, open.clone(), 4);
        assert_eq!(first, open[..4].to_vec());
        for slice in &first {
            store.want(slice, Instant::now());
        }
        // The next frame skips the four under way and takes the next four, and so on: no sheet
        // stays without a request, however many are open.
        let mut seen = first;
        for _ in 0..9 {
            let next = sheets_to_ask(&store, open.clone(), 4);
            for slice in &next {
                if !seen.contains(slice) {
                    store.want(slice, Instant::now());
                    seen.push(slice.clone());
                }
            }
        }
        assert_eq!(seen.len(), 40);
    }

    #[test]
    fn a_loaded_sheet_beyond_the_limit_is_still_wanted_and_does_not_use_up_the_budget() {
        let layout = LayoutId::from(uuid::Uuid::from_u128(1));
        let open: Vec<Slice> = (0..6).map(|i| sheet(layout, i)).collect();
        let mut store = SliceStore::new();
        // The first three are loaded; the limit is one request.
        for slice in &open[..3] {
            store.want(slice, Instant::now());
            store.apply(slice, Ok((1, SliceData::Issues { issues: Vec::new() })));
        }
        let asked = sheets_to_ask(&store, open.clone(), 1);
        assert_eq!(asked, open[..4].to_vec());
    }
}
