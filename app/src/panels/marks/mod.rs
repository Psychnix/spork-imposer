// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Marken" (`docs/specs/ui/panels-domain.md` 2): the marks of the active layout and the
//! mark sets of the job as a list. A mark is switched on and off, put in order, moved above or
//! below the page content and selected here; the fields of a mark are the inspector's.
//!
//! The list takes the marks from the slice of the layout, the sets and the copies of library marks
//! from the job, the findings from `issues` and the placements from the active sheet. The
//! definitions of the marks of the library come from `get_asset`, kept by the state of the app
//! until the library changes.

mod form;
pub mod model;

use std::collections::{BTreeMap, BTreeSet};

use egui::{
    Align2, DragAndDrop, FontId, Id, Key, Modifiers, Rect, Role, Sense, Stroke, Ui, WidgetInfo,
    pos2, vec2,
};
use serde_json::json;
use spork_model::layout::Layout;
use spork_model::marks::MarkDefRef;
use spork_model::{AssetId, AssetKind, Issue, Job, MarkId, Severity};
use spork_session::{DocId, Request, SelectMode, SelectionItem, Slice, SliceData, ViewChange};

use self::model::{Group, Input, MarkRow, Node, Row, SetMarkRow, SetRow, StateAssets};
use super::frame;
use crate::commands::invocation::Invocation;
use crate::design::icons::{self, Icon};
use crate::design::tokens::space;
use crate::shell::chrome::{Env, LibraryOp, Out, claim_key};
use crate::texts::Texts;

pub use self::form::{Kind as FormKind, open as open_form};

/// Height of a row.
const ROW_H: f32 = 24.0;
/// Indent of a row below a heading or a set.
const INDENT: f32 = 16.0;
/// Side of a symbol.
const ICON: f32 = 16.0;

/// What is dragged: a mark of the layout.
#[derive(Clone, Copy, Debug)]
struct MarkDrag(MarkId);

/// What the panel keeps between frames, for each document.
#[derive(Clone, Debug, Default)]
struct Local {
    /// The sets the user opened.
    opened: BTreeSet<AssetId>,
    /// The row that has the keyboard.
    current: Option<Node>,
    /// The keyboard goes to `current` as soon as its row is drawn.
    focus: bool,
    /// The mark a `Shift` click or `Shift` + arrow counts from.
    anchor: Option<MarkId>,
    /// A row asked for the focus in this frame: the rows drawn after it, which still have the
    /// focus until the next frame, must not take `current` back.
    moved: bool,
    /// The keyboard moved `current`: scroll its row into the view (rows outside it are not drawn).
    reveal: bool,
    /// Scroll offset and height of the view in the last frame.
    scroll: (f32, f32),
}

fn local_id(doc: DocId) -> Id {
    Id::unique(("marks-panel", doc.0))
}

fn row_id(doc: DocId, node: &Node) -> Id {
    Id::unique(("marks-row", doc.0, node))
}

/// A short note in the middle of the panel.
fn note(ui: &mut Ui, env: &Env<'_>, key: &str) {
    ui.add_space(space::S3);
    ui.vertical_centered(|ui| {
        ui.colored_label(env.t.text_secondary, env.texts.get(key));
    });
}

/// The panel has the keyboard in this or the last frame: `edit.select_all` and the like then
/// work on marks.
#[must_use]
pub fn focused(ctx: &egui::Context) -> bool {
    frame::marks_focused(ctx)
}

/// The slice of the layout with the marks of a layout.
fn layout_of(
    store: &crate::session::SliceStore,
    id: spork_model::LayoutId,
) -> Option<(&Layout, u64)> {
    let entry = store.get(&Slice::Layout { id })?;
    match entry.data.as_ref()? {
        SliceData::Layout { layout } => Some((layout, entry.valid_at)),
        _ => None,
    }
}

/// The job slice.
fn job_of(store: &crate::session::SliceStore) -> Option<(&Job, u64)> {
    let entry = store.get(&Slice::Job)?;
    match entry.data.as_ref()? {
        SliceData::Job { job } => Some((job, entry.valid_at)),
        _ => None,
    }
}

fn issues_of(store: &crate::session::SliceStore) -> &[Issue] {
    match store
        .get(&Slice::Issues)
        .and_then(|entry| entry.data.as_ref())
    {
        Some(SliceData::Issues { issues, .. }) => issues,
        _ => &[],
    }
}

/// The marks of the active sheet that differ from piece to piece.
fn variable_of(
    store: &crate::session::SliceStore,
    layout: spork_model::LayoutId,
    index: u32,
) -> BTreeSet<MarkId> {
    match store
        .get(&Slice::Sheet { layout, index })
        .and_then(|entry| entry.data.as_ref())
    {
        Some(SliceData::Sheet { sheet, .. }) => model::variable_marks(sheet),
        _ => BTreeSet::new(),
    }
}

/// The panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        return;
    };
    let ctx = ui.ctx().clone();
    let view = env.state.view(doc).cloned().unwrap_or_default();
    let Some(active) = view.active_layout else {
        note(ui, env, "panel-marks-no-layout");
        return;
    };
    let mut wanted = vec![
        Slice::Layout { id: active },
        Slice::Job,
        Slice::Issues,
        Slice::Sheet {
            layout: active,
            index: view.active_sheet,
        },
    ];
    wanted.dedup();
    frame::want(&ctx, doc, wanted);
    out.push(Out::LoadAssets(AssetKind::MarkSet));
    let Some(store) = env.state.store_of(doc) else {
        note(ui, env, "panel-marks-loading");
        return;
    };
    let (Some((layout, layout_revision)), Some((job, _))) =
        (layout_of(store, active), job_of(store))
    else {
        note(ui, env, "panel-marks-loading");
        return;
    };

    let assets = StateAssets {
        job,
        state: env.state,
    };
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    ask_for_assets(layout, &job.mark_sets, &local, &assets, out);

    let variable = variable_of(store, active, view.active_sheet);
    let input = Input {
        layout,
        sets: &job.mark_sets,
        assets: &assets,
        issues: issues_of(store),
        variable: &variable,
    };
    let mut rows = model::rows(&input, &|set| local.opened.contains(set));
    localize_rows(&mut rows, layout, job, env);
    let selected: BTreeSet<MarkId> = model::selected_marks(&view.selection, active)
        .into_iter()
        .collect();
    let cx = Cx {
        env,
        doc,
        layout,
        rows: &rows,
        selected: &selected,
        revision: layout_revision,
        sets: &job.mark_sets,
    };

    head(ui, &cx, out);
    form::show(ui, env, &cx.form_context(&assets), out);
    ui.separator();
    if rows.iter().all(|row| matches!(row, Row::Heading(_, 0))) {
        empty(ui, &cx, out);
        ctx.data_mut(|d| d.insert_temp(id, local));
        return;
    }
    let tree = ui.interact(ui.max_rect(), id.with("tree"), Sense::hover());
    tree.widget_info(|| WidgetInfo::labeled(Role::Tree, true, env.texts.get("panel-marks-list")));
    keys(ui, &cx, &mut local, out);
    list(ui, &cx, &mut local, out);
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// Shows the built-in marks and mark sets of the library under their names in the interface
/// language. A copy in the job keeps its name.
fn localize_rows(rows: &mut [Row], layout: &Layout, job: &Job, env: &Env<'_>) {
    let shown = |id: &AssetId, name: &mut String, set: bool| {
        let (copied, reference) = if set {
            (
                job.overrides.mark_sets.contains_key(id),
                StateAssets::set_ref(id),
            )
        } else {
            (
                job.overrides.mark_defs.contains_key(id),
                StateAssets::mark_ref(id),
            )
        };
        if !copied && let Some(Some((_, layer))) = env.state.asset(&reference) {
            *name = env.texts.library_name(*layer, id.as_str(), name);
        }
    };
    let mut set_marks: Option<&spork_model::library::MarkSet> = None;
    for row in rows {
        match row {
            Row::Set(set) => {
                set_marks = match job.overrides.mark_sets.get(&set.id) {
                    Some(copy) => Some(copy),
                    None => match env.state.asset(&StateAssets::set_ref(&set.id)) {
                        Some(Some((spork_model::Asset::MarkSet(found), _))) => Some(found),
                        _ => None,
                    },
                };
                if !set.missing {
                    shown(&set.id, &mut set.name, true);
                }
            }
            Row::SetMark(mark) => {
                if let Some(MarkDefRef::Library { id }) =
                    set_marks.and_then(|s| s.marks.get(mark.index))
                {
                    shown(id, &mut mark.name, false);
                }
            }
            Row::Mark(mark) => {
                let inst = layout.marks.iter().find(|m| m.id == mark.id);
                // A renamed instance keeps the name it was given.
                if let Some(inst) = inst
                    && let Some(id) = model::library_of(inst)
                    && !inst.overrides.contains_key("name")
                {
                    shown(id, &mut mark.name, false);
                }
            }
            Row::Heading(..) => {}
        }
    }
}

/// Asks for every asset the list names and the state does not have yet.
fn ask_for_assets(
    layout: &Layout,
    sets: &[AssetId],
    local: &Local,
    assets: &StateAssets<'_>,
    out: &mut Vec<Out>,
) {
    use self::model::{Assets, Found};
    let mut marks: Vec<AssetId> = layout
        .marks
        .iter()
        .filter_map(|inst| model::library_of(inst).cloned())
        .collect();
    for set in sets {
        match assets.set(set) {
            Found::Loading => out.push(Out::Library(LibraryOp::Load(StateAssets::set_ref(set)))),
            Found::Ready(found) if local.opened.contains(set) => {
                marks.extend(found.marks.iter().filter_map(|m| match m {
                    MarkDefRef::Library { id } => Some(id.clone()),
                    MarkDefRef::Inline { .. } => None,
                }));
            }
            _ => {}
        }
    }
    marks.sort();
    marks.dedup();
    for id in marks {
        if matches!(assets.mark(&id), Found::Loading) {
            out.push(Out::Library(LibraryOp::Load(StateAssets::mark_ref(&id))));
        }
    }
}

/// What the rows are drawn from.
struct Cx<'a> {
    env: &'a Env<'a>,
    doc: DocId,
    layout: &'a Layout,
    rows: &'a [Row],
    selected: &'a BTreeSet<MarkId>,
    /// Revision the layout slice is valid at: what a write names.
    revision: u64,
    sets: &'a [AssetId],
}

impl<'a> Cx<'a> {
    fn writable(&self) -> bool {
        frame::writable(self.env)
    }

    fn form_context(&'a self, assets: &'a StateAssets<'a>) -> form::Context<'a> {
        form::Context {
            doc: self.doc,
            layout: self.layout,
            selected: self.selected,
            assets,
            revision: self.revision,
        }
    }
}

/// The head: the name of the layout and the three buttons.
fn head(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>) {
    let env = cx.env;
    let texts = env.texts;
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new(texts.fmt("panel-marks-layout", &[("name", &cx.layout.name)]))
                .strong(),
        );
    });
    ui.horizontal_wrapped(|ui| {
        ui.menu_button(texts.get("panel-marks-add"), |ui| add_menu(ui, cx, out));
        ui.menu_button(texts.get("panel-marks-apply-set"), |ui| {
            apply_menu(ui, cx, out);
        });
        frame::command_button(ui, env, "marks.save_set", "panel-marks-save-set", out);
    });
}

/// The kinds of marks to add, in the groups of the menu "Marken".
const ADD_GROUPS: [(&str, &[&str]); 5] = [
    (
        "menu-marks-cut-fold",
        &["crop", "bleed", "fold", "collating"],
    ),
    (
        "menu-marks-register",
        &["registration", "center", "side_lay", "gripper", "color_bar"],
    ),
    (
        "menu-marks-label",
        &["sheet_info", "text", "numbering", "barcode"],
    ),
    ("menu-marks-graphic", &["shape", "image", "pdf"]),
    ("menu-marks-cutters", &["cutter_registration"]),
];

fn add_menu(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>) {
    for (n, (group, kinds)) in ADD_GROUPS.iter().enumerate() {
        if n > 0 {
            ui.separator();
        }
        ui.label(
            egui::RichText::new(cx.env.texts.get(group))
                .small()
                .color(cx.env.t.text_secondary),
        );
        for kind in *kinds {
            let command = format!("marks.add.{kind}");
            let key = format!("cmd-marks-add-{}", kind.replace('_', "-"));
            if frame::command_menu_item(ui, cx.env, &command, &key, out) {
                ui.close();
            }
        }
    }
}

fn apply_menu(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>) {
    let texts = cx.env.texts;
    let Some(sets) = cx.env.state.assets_of(AssetKind::MarkSet) else {
        ui.colored_label(cx.env.t.text_secondary, texts.get("panel-marks-loading"));
        return;
    };
    if sets.is_empty() {
        ui.colored_label(cx.env.t.text_secondary, texts.get("panel-marks-no-sets"));
    }
    for set in sets {
        let applied = cx.sets.contains(&set.reference.id);
        let name = crate::panels::library::model::shown_name(texts, set);
        let label = if applied {
            texts.fmt("panel-marks-set-applied", &[("name", &name)])
        } else {
            name
        };
        let call = Invocation::with("marks.apply_set", json!({ "set": set.reference.id }));
        let enabled = cx.writable() && !applied;
        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
            out.push(Out::Run(call));
            ui.close();
        }
    }
}

/// "No marks yet": the note with both buttons.
fn empty(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>) {
    let texts = cx.env.texts;
    ui.add_space(space::S3);
    ui.vertical_centered(|ui| {
        ui.colored_label(cx.env.t.text_secondary, texts.get("panel-marks-empty"));
        ui.add_space(space::S2);
        ui.menu_button(texts.get("panel-marks-add"), |ui| add_menu(ui, cx, out));
        ui.menu_button(texts.get("panel-marks-apply-set"), |ui| {
            apply_menu(ui, cx, out);
        });
    });
}

// --- keys ------------------------------------------------------------------------------------

/// The marks an action on the current row is about: the selected ones when the row is one of
/// them, else the row alone.
fn targets(cx: &Cx<'_>, current: Option<&Node>) -> Vec<MarkId> {
    let Some(Node::Mark(id)) = current else {
        return Vec::new();
    };
    if cx.selected.contains(id) {
        // In the order of the list.
        model::listed_marks(cx.rows)
            .into_iter()
            .filter(|m| cx.selected.contains(m))
            .collect()
    } else {
        vec![*id]
    }
}

fn select(cx: &Cx<'_>, marks: Vec<MarkId>, mode: SelectMode) -> Out {
    Out::Request(Box::new(Request::UpdateView {
        doc: cx.doc,
        change: ViewChange::Select {
            items: marks
                .into_iter()
                .map(|id| SelectionItem::Mark {
                    layout: cx.layout.id,
                    id,
                })
                .collect(),
            mode,
        },
    }))
}

/// The keys of the list, while one of its rows has the keyboard.
fn keys(ui: &Ui, cx: &Cx<'_>, local: &mut Local, out: &mut Vec<Out>) {
    let ctx = ui.ctx();
    let in_list = cx
        .rows
        .iter()
        .any(|row| ctx.memory(|m| m.has_focus(row_id(cx.doc, &row.node()))));
    if !in_list || cx.rows.is_empty() {
        return;
    }
    frame::mark_marks_focus(ctx);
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
        Key::Delete,
        Key::D,
    ] {
        claim_key(ctx, key);
    }
    let pressed = |key: Key, modifiers: Modifiers| ctx.input_mut(|i| i.consume_key(modifiers, key));
    let row = &cx.rows[at];
    let mut go: Option<usize> = None;
    let mut extend = false;
    if pressed(Key::ArrowDown, Modifiers::ALT) {
        out.push(Out::Run(Invocation::new("panel.marks.move_down")));
    } else if pressed(Key::ArrowUp, Modifiers::ALT) {
        out.push(Out::Run(Invocation::new("panel.marks.move_up")));
    } else if pressed(Key::ArrowDown, Modifiers::SHIFT) {
        go = Some((at + 1).min(cx.rows.len() - 1));
        extend = true;
    } else if pressed(Key::ArrowUp, Modifiers::SHIFT) {
        go = Some(at.saturating_sub(1));
        extend = true;
    } else if pressed(Key::ArrowDown, Modifiers::NONE) {
        go = Some((at + 1).min(cx.rows.len() - 1));
    } else if pressed(Key::ArrowUp, Modifiers::NONE) {
        go = Some(at.saturating_sub(1));
    } else if pressed(Key::Home, Modifiers::NONE) {
        go = Some(0);
    } else if pressed(Key::End, Modifiers::NONE) {
        go = Some(cx.rows.len() - 1);
    } else if pressed(Key::ArrowRight, Modifiers::NONE) {
        if let Row::Set(set) = row {
            if set.open {
                go = (at + 1 < cx.rows.len() && matches!(cx.rows[at + 1], Row::SetMark(_)))
                    .then_some(at + 1);
            } else {
                local.opened.insert(set.id.clone());
            }
        }
    } else if pressed(Key::ArrowLeft, Modifiers::NONE) {
        match row {
            Row::Set(set) if set.open => {
                local.opened.remove(&set.id);
            }
            Row::SetMark(mark) => {
                go = model::position(cx.rows, &Node::Set(mark.set.clone()));
            }
            _ => {}
        }
    } else if pressed(Key::Enter, Modifiers::NONE) {
        // The fields of the mark are the inspector's.
        out.push(Out::Run(Invocation::with(
            "window.panel",
            json!({ "panel": "inspector" }),
        )));
    } else if pressed(Key::Space, Modifiers::NONE) {
        if let Row::Mark(mark) = row
            && cx.writable()
        {
            let marks = targets(cx, local.current.as_ref());
            out.extend(into_outs(model::enable(
                cx.doc,
                cx.layout.id,
                &marks,
                !mark.enabled,
                cx.revision,
            )));
        }
    } else if pressed(Key::D, Modifiers::COMMAND) {
        out.push(Out::Run(Invocation::new("panel.marks.duplicate")));
    } else if pressed(Key::Delete, Modifiers::NONE) {
        out.push(Out::Run(Invocation::new("panel.marks.delete")));
    }
    if let Some(to) = go {
        let node = cx.rows[to].node();
        local.current = Some(node.clone());
        local.focus = true;
        local.reveal = true;
        if let Node::Mark(id) = node {
            if extend {
                let from = local.anchor.unwrap_or(id);
                let marks = model::range(cx.rows, from, id);
                out.push(select(cx, marks, SelectMode::Replace));
            } else {
                local.anchor = Some(id);
                out.push(select(cx, vec![id], SelectMode::Replace));
            }
        }
    }
}

/// The requests of an action as what the shell takes: one request, or a chain that starts with a
/// transaction.
pub(crate) fn into_outs(requests: Vec<Request>) -> Vec<Out> {
    match requests.first() {
        Some(Request::BeginTx { .. }) => vec![Out::Chain(requests)],
        _ => requests
            .into_iter()
            .map(|request| Out::Request(Box::new(request)))
            .collect(),
    }
}

// --- the list ----------------------------------------------------------------------------------

/// The scrolling list of rows.
fn list(ui: &mut Ui, cx: &Cx<'_>, local: &mut Local, out: &mut Vec<Out>) {
    local.moved = false;
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("marks-scroll", cx.doc.0))
        .auto_shrink([false, false]);
    if local.reveal {
        // The rows outside the view are not drawn: scroll the one the keyboard moved to into it.
        if let Some(at) = local
            .current
            .as_ref()
            .and_then(|node| model::position(cx.rows, node))
        {
            let step = ROW_H + ui.spacing().item_spacing.y;
            let (offset, height) = local.scroll;
            let top = at as f32 * step;
            if top < offset {
                area = area.vertical_scroll_offset(top);
            } else if top + ROW_H > offset + height {
                area = area.vertical_scroll_offset(top + ROW_H - height);
            }
        }
        local.reveal = false;
    }
    let output = area.show_rows(ui, ROW_H, cx.rows.len(), |ui, range| {
        for at in range {
            row(ui, cx, at, local, out);
        }
    });
    local.scroll = (output.state.clamped_offset().y, output.inner_rect.height());
}

/// The name of a mark as the list shows it: a name that is a Fluent id (the default inline marks
/// are named so) is translated.
pub fn shown_name(texts: &Texts, name: &str) -> String {
    if name.starts_with("mark-kind-") && texts.has(name) {
        texts.get(name)
    } else {
        name.to_owned()
    }
}

fn kind_text(texts: &Texts, kind: Option<&str>) -> String {
    kind.map(|slug| format!("mark-kind-{slug}"))
        .filter(|key| texts.has(key))
        .map(|key| texts.get(&key))
        .unwrap_or_default()
}

/// What a screen reader says of a mark: "Name, Art, eingeschaltet, 2 Meldungen, variabel".
fn name_of_mark(texts: &Texts, mark: &MarkRow) -> String {
    let state = texts.get(if mark.enabled {
        "panel-marks-state-on"
    } else {
        "panel-marks-state-off"
    });
    let mut name = if let Some(id) = &mark.missing {
        texts.fmt("panel-marks-missing", &[("id", id)])
    } else {
        texts.fmt(
            "panel-marks-name-mark",
            &[
                ("name", &shown_name(texts, &mark.name)),
                ("kind", &kind_text(texts, mark.kind)),
                ("state", &state),
            ],
        )
    };
    if mark.findings.0 > 0 {
        name.push_str(", ");
        name.push_str(&texts.fmt(
            "panel-marks-name-findings",
            &[("count", &mark.findings.0.to_string())],
        ));
    }
    if mark.variable {
        name.push_str(", ");
        name.push_str(&texts.get("panel-marks-variable"));
    }
    name
}

fn text_of_heading(texts: &Texts, group: Group, count: usize) -> String {
    let key = match group {
        Group::Above => "panel-marks-group-above",
        Group::Below => "panel-marks-group-below",
    };
    texts.fmt(key, &[("count", &count.to_string())])
}

fn name_of(texts: &Texts, row: &Row) -> String {
    match row {
        Row::Set(set) => texts.fmt(
            "panel-marks-name-set",
            &[
                ("name", &set.name),
                ("count", &set.marks.unwrap_or(0).to_string()),
            ],
        ),
        Row::SetMark(mark) => texts.fmt(
            "panel-marks-name-set-mark",
            &[
                ("name", &shown_name(texts, &mark.name)),
                ("kind", &kind_text(texts, mark.kind)),
            ],
        ),
        Row::Heading(group, count) => text_of_heading(texts, *group, *count),
        Row::Mark(mark) => name_of_mark(texts, mark),
    }
}

/// One row.
fn row(ui: &mut Ui, cx: &Cx<'_>, at: usize, local: &mut Local, out: &mut Vec<Out>) {
    let row = &cx.rows[at];
    let node = row.node();
    let env = cx.env;
    let t = env.t;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
    let id = row_id(cx.doc, &node);
    let draggable = matches!(row, Row::Mark(_)) && cx.writable();
    let sense = if draggable {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let response = ui.interact(rect, id, sense);
    let selected = matches!(row, Row::Mark(mark) if cx.selected.contains(&mark.id));
    let name = name_of(env.texts, row);
    response.widget_info(|| {
        let role = if matches!(row, Row::Heading(..)) {
            Role::Group
        } else {
            Role::TreeItem
        };
        WidgetInfo::labeled(role, true, &name)
    });
    ui.ctx().accesskit_node_builder(id, |builder| {
        builder.set_selected(selected);
        if let Some(open) = row.open() {
            builder.set_expanded(open);
        }
    });
    if local.focus && local.current.as_ref() == Some(&node) {
        response.request_focus();
        local.focus = false;
        local.moved = true;
    }
    if response.has_focus() {
        if !local.moved && !local.focus {
            local.current = Some(node.clone());
        }
        frame::mark_marks_focus(ui.ctx());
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
            Stroke::new(1.5, t.accent),
            egui::StrokeKind::Inside,
        );
    }
    match row {
        Row::Heading(group, count) => {
            painter.text(
                pos2(rect.min.x + 6.0, rect.center().y),
                Align2::LEFT_CENTER,
                text_of_heading(env.texts, *group, *count),
                FontId::proportional(12.0),
                t.text_secondary,
            );
        }
        Row::Set(set) => set_row(ui, cx, rect, set),
        Row::SetMark(mark) => set_mark_row(ui, cx, rect, mark),
        Row::Mark(mark) => mark_row(ui, cx, rect, mark, out),
    }
    drag_and_drop(ui, cx, row, &response, rect, out);
    if response.clicked() {
        clicked(ui, cx, row, local, rect, out);
    }
    if response.double_clicked()
        && let Row::Mark(mark) = row
    {
        out.push(select(cx, vec![mark.id], SelectMode::Replace));
        out.push(Out::Run(Invocation::new("panel.marks.show_in_canvas")));
    }
    response.context_menu(|ui| menu(ui, cx, row, out));
}

/// A click on a row: select the mark (`Ctrl` toggles, `Shift` takes the range), open and close a
/// set.
fn clicked(ui: &Ui, cx: &Cx<'_>, row: &Row, local: &mut Local, rect: Rect, out: &mut Vec<Out>) {
    local.current = Some(row.node());
    let modifiers = ui.input(|i| i.modifiers);
    match row {
        Row::Mark(mark) => {
            if modifiers.command {
                local.anchor = Some(mark.id);
                out.push(select(cx, vec![mark.id], SelectMode::Toggle));
            } else if modifiers.shift {
                let from = local.anchor.unwrap_or(mark.id);
                out.push(select(
                    cx,
                    model::range(cx.rows, from, mark.id),
                    SelectMode::Replace,
                ));
            } else {
                local.anchor = Some(mark.id);
                out.push(select(cx, vec![mark.id], SelectMode::Replace));
            }
        }
        Row::Set(set) => {
            let _ = rect;
            if set.open {
                local.opened.remove(&set.id);
            } else {
                local.opened.insert(set.id.clone());
            }
        }
        Row::Heading(..) | Row::SetMark(_) => {}
    }
}

/// The right edge the symbols and the number of findings are put against.
fn mark_row(ui: &mut Ui, cx: &Cx<'_>, rect: Rect, mark: &MarkRow, out: &mut Vec<Out>) {
    let env = cx.env;
    let t = env.t;
    let texts = env.texts;
    let x = rect.min.x + 6.0 + INDENT;
    // The check box.
    let check = Rect::from_center_size(pos2(x + 8.0, rect.center().y), vec2(ICON, ICON));
    let box_id = row_id(cx.doc, &Node::Mark(mark.id)).with("enabled");
    let sense = if cx.writable() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(check, box_id, sense);
    let label = texts.fmt(
        "panel-marks-enabled",
        &[("name", &shown_name(texts, &mark.name))],
    );
    response
        .widget_info(|| WidgetInfo::selected(Role::CheckBox, cx.writable(), mark.enabled, &label));
    let painter = ui.painter();
    painter.rect_stroke(
        check.shrink(1.0),
        2.0,
        Stroke::new(1.0, t.border_strong),
        egui::StrokeKind::Inside,
    );
    if mark.enabled {
        icons::paint(painter, check.shrink(2.0), Icon::Check, t.text_primary);
    }
    if response.clicked() {
        out.extend(into_outs(model::enable(
            cx.doc,
            cx.layout.id,
            &[mark.id],
            !mark.enabled,
            cx.revision,
        )));
    }
    let dim = if mark.enabled { 1.0 } else { 0.55 };
    // The right part, from the edge inwards: findings, variable, changed, library.
    let mut right = rect.max.x - 6.0;
    if mark.findings.0 > 0 {
        let colour = match mark.findings.1 {
            Some(Severity::Error) => t.danger,
            Some(Severity::Warning) => t.warning,
            _ => t.info,
        };
        let text = mark.findings.0.to_string();
        let galley = ui
            .painter()
            .layout_no_wrap(text, FontId::proportional(12.0), colour);
        let at = pos2(
            right - galley.size().x,
            rect.center().y - galley.size().y / 2.0,
        );
        let width = galley.size().x;
        ui.painter().galley(at, galley, colour);
        right -= width + 2.0;
        let icon = Rect::from_center_size(pos2(right - 7.0, rect.center().y), vec2(14.0, 14.0));
        let icon_kind = if mark.findings.1 == Some(Severity::Error) {
            Icon::Error
        } else {
            Icon::Warning
        };
        icons::paint(ui.painter(), icon, icon_kind, colour);
        right -= 18.0;
    }
    if mark.variable {
        let text = texts.get("panel-marks-variable");
        let galley =
            ui.painter()
                .layout_no_wrap(text, FontId::proportional(11.0), t.text_secondary);
        let width = galley.size().x;
        let pill = Rect::from_min_max(
            pos2(right - width - 8.0, rect.center().y - 8.0),
            pos2(right, rect.center().y + 8.0),
        );
        ui.painter().rect_stroke(
            pill,
            8.0,
            Stroke::new(1.0, t.border_strong),
            egui::StrokeKind::Inside,
        );
        ui.painter().galley(
            pos2(pill.min.x + 4.0, rect.center().y - galley.size().y / 2.0),
            galley,
            t.text_secondary,
        );
        right = pill.min.x - 6.0;
    }
    if mark.edited {
        let icon = Rect::from_center_size(pos2(right - 7.0, rect.center().y), vec2(14.0, 14.0));
        icons::paint(ui.painter(), icon, Icon::Pencil, t.text_secondary);
        right -= 18.0;
    }
    if mark.library.is_some() {
        let icon = Rect::from_center_size(pos2(right - 7.0, rect.center().y), vec2(14.0, 14.0));
        icons::paint(ui.painter(), icon, Icon::Hexagon, t.text_secondary);
        right -= 18.0;
    }
    // The symbol of the kind and the name.
    let symbol = Rect::from_center_size(pos2(x + 8.0 + 22.0, rect.center().y), vec2(ICON, ICON));
    let label_x = symbol.max.x + 6.0;
    let clip = Rect::from_min_max(
        pos2(label_x, rect.min.y),
        pos2(right.max(label_x), rect.max.y),
    );
    if let Some(missing) = &mark.missing {
        icons::paint(ui.painter(), symbol, Icon::Warning, t.warning);
        ui.painter().with_clip_rect(clip).text(
            pos2(label_x, rect.center().y),
            Align2::LEFT_CENTER,
            texts.fmt("panel-marks-missing", &[("id", missing)]),
            FontId::proportional(13.0),
            t.warning,
        );
        return;
    }
    if let Some(kind) = mark.kind {
        paint_kind(
            ui.painter(),
            symbol,
            kind,
            t.text_primary.gamma_multiply(dim),
        );
    }
    ui.painter().with_clip_rect(clip).text(
        pos2(label_x, rect.center().y),
        Align2::LEFT_CENTER,
        shown_name(texts, &mark.name),
        FontId::proportional(13.0),
        t.text_primary.gamma_multiply(dim),
    );
}

fn set_row(ui: &mut Ui, cx: &Cx<'_>, rect: Rect, set: &SetRow) {
    let t = cx.env.t;
    let texts = cx.env.texts;
    let x = rect.min.x + 6.0;
    let chevron = Rect::from_center_size(pos2(x + 6.0, rect.center().y), vec2(12.0, 12.0));
    if set.open {
        icons::paint(ui.painter(), chevron, Icon::ChevronDown, t.text_secondary);
    } else {
        ui.painter().text(
            chevron.center(),
            Align2::CENTER_CENTER,
            "\u{25B8}",
            FontId::proportional(12.0),
            t.text_secondary,
        );
    }
    let icon = Rect::from_center_size(pos2(x + 24.0, rect.center().y), vec2(14.0, 14.0));
    icons::paint(ui.painter(), icon, Icon::Hexagon, t.text_secondary);
    let text = if set.missing {
        texts.fmt("panel-marks-set-missing", &[("id", set.id.as_str())])
    } else {
        match set.marks {
            Some(count) => texts.fmt(
                "panel-marks-set",
                &[("name", &set.name), ("count", &count.to_string())],
            ),
            None => set.name.clone(),
        }
    };
    let colour = if set.missing {
        t.warning
    } else {
        t.text_primary
    };
    ui.painter().with_clip_rect(rect).text(
        pos2(x + 38.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(13.0),
        colour,
    );
}

fn set_mark_row(ui: &mut Ui, cx: &Cx<'_>, rect: Rect, mark: &SetMarkRow) {
    let t = cx.env.t;
    let x = rect.min.x + 6.0 + INDENT + 6.0;
    let symbol = Rect::from_center_size(pos2(x + 8.0, rect.center().y), vec2(ICON, ICON));
    if let Some(kind) = mark.kind {
        paint_kind(ui.painter(), symbol, kind, t.text_secondary);
    }
    let mut label = shown_name(cx.env.texts, &mark.name);
    if mark.library {
        label.insert_str(0, "");
    }
    ui.painter().with_clip_rect(rect).text(
        pos2(symbol.max.x + 6.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        t.text_secondary,
    );
}

/// The symbol of a kind of mark in 16 px: a few lines, no font.
fn paint_kind(painter: &egui::Painter, rect: Rect, kind: &str, colour: egui::Color32) {
    let stroke = Stroke::new(1.2, colour);
    let at = |x: f32, y: f32| {
        pos2(
            rect.min.x + x * rect.width(),
            rect.min.y + y * rect.height(),
        )
    };
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([at(a.0, a.1), at(b.0, b.1)], stroke);
    };
    let outline = |a: (f32, f32), b: (f32, f32)| {
        painter.rect_stroke(
            Rect::from_two_pos(at(a.0, a.1), at(b.0, b.1)),
            1.0,
            stroke,
            egui::StrokeKind::Inside,
        );
    };
    match kind {
        "crop" | "bleed" => {
            line((0.15, 0.35), (0.15, 0.85));
            line((0.15, 0.35), (0.15, 0.35));
            line((0.35, 0.15), (0.85, 0.15));
            line((0.15, 0.85), (0.35, 0.85));
            line((0.85, 0.15), (0.85, 0.35));
        }
        "fold" => {
            for y in [0.1, 0.4, 0.7] {
                line((0.5, y), (0.5, y + 0.2));
            }
        }
        "collating" => {
            outline((0.3, 0.1), (0.5, 0.45));
            outline((0.5, 0.45), (0.7, 0.8));
        }
        "registration" => {
            painter.circle_stroke(at(0.5, 0.5), rect.width() * 0.3, stroke);
            line((0.5, 0.05), (0.5, 0.95));
            line((0.05, 0.5), (0.95, 0.5));
        }
        "center" => {
            line((0.5, 0.15), (0.5, 0.85));
            line((0.15, 0.5), (0.85, 0.5));
        }
        "side_lay" => {
            line((0.2, 0.1), (0.2, 0.9));
            line((0.2, 0.5), (0.8, 0.5));
        }
        "gripper" => {
            line((0.1, 0.8), (0.9, 0.8));
            outline((0.3, 0.45), (0.7, 0.8));
        }
        "color_bar" => {
            for n in 0..4 {
                let x = 0.1 + n as f32 * 0.2;
                outline((x, 0.35), (x + 0.2, 0.65));
            }
        }
        "text" | "sheet_info" => {
            line((0.2, 0.2), (0.8, 0.2));
            line((0.5, 0.2), (0.5, 0.85));
        }
        "numbering" => {
            line((0.15, 0.4), (0.85, 0.4));
            line((0.15, 0.65), (0.85, 0.65));
            line((0.35, 0.2), (0.3, 0.85));
            line((0.65, 0.2), (0.6, 0.85));
        }
        "barcode" => {
            for (x, w) in [(0.1, 1.0), (0.25, 2.0), (0.45, 1.0), (0.6, 2.0), (0.8, 1.0)] {
                painter.line_segment([at(x, 0.15), at(x, 0.85)], Stroke::new(w, colour));
            }
        }
        "shape" => outline((0.15, 0.25), (0.85, 0.75)),
        "image" => {
            outline((0.1, 0.15), (0.9, 0.85));
            line((0.1, 0.75), (0.4, 0.45));
            line((0.4, 0.45), (0.6, 0.65));
            line((0.6, 0.65), (0.75, 0.5));
        }
        "pdf" => {
            outline((0.2, 0.1), (0.8, 0.9));
            line((0.35, 0.4), (0.65, 0.4));
            line((0.35, 0.6), (0.65, 0.6));
        }
        _ => {
            painter.circle_stroke(at(0.5, 0.5), rect.width() * 0.3, stroke);
            line((0.5, 0.1), (0.5, 0.9));
        }
    }
}

// --- drag and drop ---------------------------------------------------------------------------

/// Starts a drag of a mark and takes a drop on a row: the mark goes before the upper half of the
/// row and after the lower half, in the group of the row; on a heading it goes to the end of the
/// group.
fn drag_and_drop(
    ui: &Ui,
    cx: &Cx<'_>,
    row: &Row,
    response: &egui::Response,
    rect: Rect,
    out: &mut Vec<Out>,
) {
    let ctx = ui.ctx();
    if let Row::Mark(mark) = row
        && response.drag_started()
    {
        DragAndDrop::set_payload(ctx, MarkDrag(mark.id));
    }
    if !DragAndDrop::has_payload_of_type::<MarkDrag>(ctx) {
        return;
    }
    let Some(pointer) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    if !rect.contains(pointer) {
        return;
    }
    let after = pointer.y > rect.center().y;
    let Some(dragged) = DragAndDrop::payload::<MarkDrag>(ctx).map(|p| p.0) else {
        return;
    };
    let line_y = if after { rect.max.y } else { rect.min.y };
    ui.painter().line_segment(
        [pos2(rect.min.x, line_y), pos2(rect.max.x, line_y)],
        Stroke::new(2.0, cx.env.t.accent),
    );
    if response.dnd_release_payload::<MarkDrag>().is_none() {
        return;
    }
    let group_of = group_lookup(cx.rows);
    let requests = match row {
        Row::Mark(target) => model::dropped(
            cx.doc,
            cx.layout,
            &group_of,
            dragged,
            target.id,
            after,
            cx.revision,
        ),
        Row::Heading(group, _) => {
            model::dropped_on_heading(cx.doc, cx.layout, &group_of, dragged, *group, cx.revision)
        }
        _ => Vec::new(),
    };
    if cx.writable() {
        out.extend(into_outs(requests));
    }
}

/// The group of each mark of the list.
pub(crate) fn group_lookup(rows: &[Row]) -> impl Fn(MarkId) -> Group + '_ {
    let groups: BTreeMap<MarkId, Group> = rows
        .iter()
        .filter_map(|row| match row {
            Row::Mark(m) => Some((m.id, m.group)),
            _ => None,
        })
        .collect();
    move |id| groups.get(&id).copied().unwrap_or(Group::Above)
}

// --- the menu of a row -----------------------------------------------------------------------

/// A menu entry for a command with arguments, greyed like [`frame::command_menu_item`].
fn command_item(
    ui: &mut Ui,
    cx: &Cx<'_>,
    call: Invocation,
    label_key: &str,
    hint: Option<String>,
    out: &mut Vec<Out>,
) {
    let status = match crate::commands::registry::get(&call.id) {
        Some(spec) => crate::commands::dispatch::status(spec, cx.env.facts),
        None => Err("cmd-why-not-yet"),
    };
    let mut response = ui.add_enabled(
        status.is_ok(),
        egui::Button::new(cx.env.texts.get(label_key)),
    );
    if let Err(why) = status {
        response = response.on_disabled_hover_text(cx.env.texts.get(why));
    } else if let Some(hint) = hint {
        response = response.on_hover_text(hint);
    }
    if response.clicked() {
        out.push(Out::Run(call));
        ui.close();
    }
}

fn menu(ui: &mut Ui, cx: &Cx<'_>, row: &Row, out: &mut Vec<Out>) {
    match row {
        Row::Mark(mark) => {
            if !cx.selected.contains(&mark.id) {
                out.push(select(cx, vec![mark.id], SelectMode::Replace));
            }
            let item = |ui: &mut Ui, id: &str, key: &str, out: &mut Vec<Out>| {
                command_item(ui, cx, Invocation::new(id), key, None, out);
            };
            item(
                ui,
                "panel.marks.show_in_canvas",
                "cmd-panel-marks-show-in-canvas",
                out,
            );
            ui.separator();
            item(ui, "panel.marks.move_up", "cmd-panel-marks-move-up", out);
            item(
                ui,
                "panel.marks.move_down",
                "cmd-panel-marks-move-down",
                out,
            );
            item(ui, "marks.stacking.above", "cmd-marks-stacking-above", out);
            item(ui, "marks.stacking.below", "cmd-marks-stacking-below", out);
            ui.separator();
            item(
                ui,
                "panel.marks.duplicate",
                "cmd-panel-marks-duplicate",
                out,
            );
            item(ui, "panel.marks.delete", "cmd-panel-marks-delete", out);
            ui.separator();
            if mark.library.is_some() {
                item(ui, "panel.marks.detach", "cmd-panel-marks-detach", out);
            }
            item(
                ui,
                "panel.marks.save_to_library",
                "cmd-panel-marks-save-to-library",
                out,
            );
        }
        Row::Set(set) => {
            let args = || json!({ "set": set.id });
            // The sets after this one are unpacked with it: the order of the output stays.
            let names = model::later_set_names(cx.rows, &set.id);
            let hint = (!names.is_empty()).then(|| {
                cx.env
                    .texts
                    .fmt("panel-marks-unpack-with", &[("sets", &names.join(", "))])
            });
            command_item(
                ui,
                cx,
                Invocation::with("panel.marks.unpack_set", args()),
                "cmd-panel-marks-unpack-set",
                hint,
                out,
            );
            command_item(
                ui,
                cx,
                Invocation::with("panel.marks.remove_set", args()),
                "cmd-panel-marks-remove-set",
                None,
                out,
            );
        }
        Row::SetMark(_) | Row::Heading(..) => {
            ui.label(
                egui::RichText::new(cx.env.texts.get("panel-marks-read-only"))
                    .color(cx.env.t.text_secondary),
            );
        }
    }
}
