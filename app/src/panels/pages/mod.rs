// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Pages" (`docs/specs/ui/panels-core.md` 3): the pool and the parts as tiles or as a
//! list, with large thumbnails, selecting by range expressions, reordering by dragging or by
//! "Move to …", and the pages as the source of a drag onto the canvas.
//!
//! Only the tiles in view are built and only their pictures are asked for. The pages of the
//! pool come in chunks of 1,000 (`pages { start, count }`): without grouping the panel asks for
//! the chunks in view; a grouping, a filter, a range expression and "Move to …" need the whole
//! pool, so it asks for all of it then.

pub mod model;
pub mod range;
pub(crate) mod view;

use std::collections::HashSet;

use egui::{
    Align, Context, Id, Key, Modifiers, Pos2, Rect, Role, Sense, Stroke, StrokeKind, TextEdit, Ui,
    Vec2, WidgetInfo,
};
use spork_canvas::payload::DragPayload;
use spork_model::common::SourceId;
use spork_model::imposed::SourcePage;
use spork_model::job::PageKind;
use spork_model::{Issue, PageId, PartId};
use spork_session::{
    Command, DocId, Label, Remember, Request, SelectMode, SelectionItem, Slice, TaskSpec,
    ViewChange,
};

use self::model::{Filter, Group, Grouping, Model, Plan, Span, Target, Title};
use self::range::Reading;
use self::view::{Card, Check, Geometry, Marking};
use super::frame;
use crate::canvas::scenes;
use crate::design::tokens::{radius, space};
use crate::render::service::{PageInfo, Region, Visible};
use crate::shell::chrome::{Env, Out};

/// Pages the panel asks for beyond those in view, in each direction.
const LOOKAHEAD: usize = 400;
/// How long a hint stays in the panel, in seconds.
const HINT_SECONDS: f64 = 6.0;

/// What the panel keeps between frames, per document.
#[derive(Clone, Debug)]
struct Local {
    /// The list instead of the tiles.
    list: bool,
    /// The size of the pictures, in points.
    size: f32,
    /// The grouping the user chose; the default depends on the parts.
    grouping: Option<Grouping>,
    /// The filter.
    filter: Filter,
    /// The text of the range field.
    range: String,
    /// The page where a span with `Shift` starts.
    anchor: Option<PageId>,
    /// Its position in the display when it was set: all there is of it when the chunk of the
    /// page is not loaded any more.
    anchor_at: Option<usize>,
    /// A span with `Shift` that reaches pages that are not loaded yet: it selects them all when
    /// they have arrived.
    span: Option<PendingSpan>,
    /// A selection by numbers (a preset, the range field) that waits for pages that are not
    /// loaded yet.
    pick: Option<PendingPick>,
    /// A move with the keys to a page that is not loaded yet.
    go: Option<PendingGo>,
    /// The position of the page with the focus when it was last seen: all there is of it when its
    /// chunk is not loaded any more.
    focus_at: Option<usize>,
    /// A position the next frame scrolls to, for a page that is not loaded yet.
    reveal_at: Option<usize>,
    /// The page with the keyboard focus.
    focus: Option<PageId>,
    /// The page with `focus` takes the focus in the next frame it is drawn.
    refocus: bool,
    /// Scroll to this page; `true` puts it in the middle of the view.
    reveal: Option<(PageId, bool)>,
    /// The field "Move to …" is open with this text.
    move_to: Option<String>,
    /// The text of the field "every k-th" of the menu.
    every: String,
    /// The positions of the pool in view in the last frame.
    visible: (usize, usize),
    /// A hint and the time it was given.
    hint: Option<(&'static str, f64)>,
    /// Where a rubber band started, in the content.
    band: Option<Pos2>,
    /// The range field takes the focus in the next frame.
    range_focus: bool,
}

impl Default for Local {
    fn default() -> Self {
        Self {
            list: false,
            size: 112.0,
            grouping: None,
            filter: Filter::All,
            range: String::new(),
            anchor: None,
            anchor_at: None,
            span: None,
            pick: None,
            go: None,
            focus_at: None,
            reveal_at: None,
            focus: None,
            refocus: false,
            reveal: None,
            move_to: None,
            every: String::new(),
            visible: (0, 0),
            hint: None,
            band: None,
            range_focus: false,
        }
    }
}

/// A span waiting for the chunks of the pool that hold its pages.
#[derive(Clone, Debug)]
struct PendingSpan {
    /// The positions in the display.
    first: usize,
    last: usize,
    /// What the positions mean: they hold only while the display stays as it was.
    view: (Grouping, Filter, String),
}

/// A selection by numbers waiting for the pages that are not loaded yet.
#[derive(Clone, Debug)]
struct PendingPick {
    numbers: Vec<u32>,
    mode: SelectMode,
    view: (Grouping, Filter, String),
}

/// A move with the keys to a position whose page is not loaded yet.
#[derive(Clone, Debug)]
struct PendingGo {
    /// The position in the display.
    at: usize,
    /// With `Shift`: the span from the anchor reaches it.
    extend: bool,
    /// The page the move started on: where a span starts when there is no anchor.
    from: Option<PageId>,
    view: (Grouping, Filter, String),
}

/// Whatever waits for pages is dropped when the user selects or moves in another way.
fn settle(local: &mut Local) {
    local.span = None;
    local.pick = None;
    local.go = None;
}

fn view_key(grouping: Grouping, local: &Local) -> (Grouping, Filter, String) {
    (grouping, local.filter, local.range.clone())
}

fn local_id(doc: DocId) -> Id {
    Id::unique(("pages-panel", doc.0))
}

/// How the panel shows the pages in one workspace: the list or the tiles, and their size. Each
/// workspace keeps its own (`panels-core.md` 12.2 and 12.3).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    list: bool,
    size: f32,
}

impl Look {
    /// The look a workspace starts with: tiles of 160 points in "Seiten", the list in
    /// "Ausschießen", tiles of the usual size elsewhere.
    fn of(workspace: &str) -> Self {
        match workspace {
            "pages" => Self {
                list: false,
                size: 160.0,
            },
            "impose" => Self {
                list: true,
                size: 112.0,
            },
            _ => Self {
                list: false,
                size: 112.0,
            },
        }
    }
}

fn look_id(doc: DocId, workspace: &str) -> Id {
    Id::unique(("pages-panel-look", doc.0, workspace))
}

/// Gives the panel of `doc` in `workspace` tiles of `size` points (tests that need a number of
/// tiles in view).
#[cfg(test)]
pub(crate) fn seed_tiles(ctx: &Context, doc: DocId, workspace: &str, size: f32) {
    let look = Look { list: false, size };
    ctx.data_mut(|d| d.insert_temp(look_id(doc, workspace), look));
}

/// Whether the panel of `doc` in `workspace` shows the list, and the size of its tiles.
#[cfg(test)]
pub(crate) fn look_of(ctx: &Context, doc: DocId, workspace: &str) -> Option<(bool, f32)> {
    ctx.data(|d| d.get_temp::<Look>(look_id(doc, workspace)))
        .map(|look| (look.list, look.size))
}

/// "Show pages" of the sources panel: the Pages panel shows only the pages of this source.
pub fn show_source(ctx: &Context, doc: DocId, source: SourceId) {
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    local.filter = Filter::Source(source);
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// The Pages panel shows only the pages no layout uses (the Prüfungen panel: "Beheben" of
/// `I_PAGE_UNUSED`).
pub fn show_unused(ctx: &Context, doc: DocId) {
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    local.filter = Filter::Unused;
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// Draws the panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        no_document(ui, env);
        return;
    };
    let Some(store) = env.state.store_of(doc) else {
        no_document(ui, env);
        return;
    };
    let ctx = ui.ctx().clone();
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let look_at = look_id(doc, env.workspace);
    let look = ctx
        .data(|d| d.get_temp(look_at))
        .unwrap_or_else(|| Look::of(env.workspace));
    local.list = look.list;
    local.size = look.size;
    let keep = |ctx: &Context, local: &Local| {
        let look = Look {
            list: local.list,
            size: local.size,
        };
        ctx.data_mut(|d| d.insert_temp(look_at, look));
    };
    let mut wanted = super::sources::model::slices(store);
    wanted.push(Slice::Products);
    let Some(mut model) = Model::of(store) else {
        wanted.push(scenes::pool());
        frame::want(&ctx, doc, wanted);
        ui.colored_label(env.t.text_secondary, env.texts.get("panel-pages-loading"));
        keep(&ctx, &local);
        ctx.data_mut(|d| d.insert_temp(id, local));
        return;
    };
    let grouping = local.grouping.unwrap_or(if model.parts.is_empty() {
        Grouping::None
    } else {
        Grouping::Part
    });
    let selection: HashSet<PageId> = env
        .state
        .view(doc)
        .map(|view| {
            view.selection
                .iter()
                .filter_map(|item| match item {
                    SelectionItem::Page { id } => Some(*id),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    // A selection can reach pages that are not loaded ("select all" in a long pool): what is done
    // with it (moving, dragging) needs them all, in the order of the pool.
    let pending = !model.complete && selection.iter().any(|id| model.index_of(*id).is_none());
    // Everything but the plain pool needs all pages; the plain pool only what is in view.
    let everything = grouping != Grouping::None
        || local.filter != Filter::All
        || !local.range.trim().is_empty()
        || local.move_to.is_some()
        || pending;
    wanted.extend(model::wanted_chunks(
        model.total,
        everything,
        local.visible,
        LOOKAHEAD,
    ));
    if let Some(span) = &local.span {
        wanted.extend(model::chunk_slices(span.first, span.last, model.total));
    }
    if let Some(go) = &local.go {
        wanted.extend(model::chunk_slices(go.at, go.at, model.total));
    }
    frame::want(&ctx, doc, wanted);

    let writable = frame::writable(env);
    let reference = model.reference(grouping, local.focus);
    let reference_part = (grouping == Grouping::Part)
        .then(|| model.reference_part(local.focus).map(|part| part.id))
        .flatten();
    let reading = range::read(
        &local.range,
        u32::try_from(reference.len()).unwrap_or(u32::MAX),
    );

    resolve_pick(doc, &reference, grouping, &mut local, out);
    header(ui, env, &model, grouping, &mut local, out);
    range_row(
        ui, env, doc, grouping, &reference, &reading, &mut local, out,
    );

    let groups = model.groups(grouping, local.filter);
    let shown: Vec<&Group> = groups
        .iter()
        .filter(|group| !(group.items.is_empty() && group.size > 0))
        .collect();
    let order: Vec<PageId> = shown
        .iter()
        .flat_map(|group| group.items.iter().filter_map(|item| item.id))
        .collect();
    let slots: Vec<Option<PageId>> = shown
        .iter()
        .flat_map(|group| group.items.iter().map(|item| item.id))
        .collect();
    resolve_span(doc, &slots, grouping, &mut local, out);
    resolve_go(doc, &slots, grouping, &mut local, out);
    if let Some(at) = local.focus.and_then(|id| position_of(&slots, id)) {
        local.focus_at = Some(at);
    }
    let selected_in_order: Vec<PageId> = order
        .iter()
        .copied()
        .filter(|id| selection.contains(id))
        .collect();

    move_bar(
        ui,
        env,
        doc,
        &model,
        grouping,
        &reference,
        reference_part,
        &selected_in_order,
        pending,
        &mut local,
        out,
    );
    if let Some((key, since)) = local.hint {
        if ctx.input(|i| i.time) - since < HINT_SECONDS {
            ui.colored_label(env.t.warning, env.texts.get(key));
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        } else {
            local.hint = None;
        }
    }

    if model.total == 0 {
        ui.add_space(space::S4);
        ui.colored_label(env.t.text_secondary, env.texts.get("panel-pages-empty"));
        ui.add_space(space::S2);
        frame::command_button(ui, env, "pages.add", "cmd-pages-add", out);
        drop_without_tiles(ui, env, doc, out);
    } else if shown.is_empty() || shown.iter().all(|g| g.items.is_empty() && g.size > 0) {
        ui.add_space(space::S4);
        ui.colored_label(
            env.t.text_secondary,
            env.texts.get("panel-pages-filter-empty"),
        );
        if ui
            .button(env.texts.get("panel-pages-filter-reset"))
            .clicked()
        {
            local.filter = Filter::All;
        }
    } else {
        let shape = Shape {
            grouping,
            reference: &reference,
            reference_part,
            slots: &slots,
            selected: &selected_in_order,
            pending,
            writable,
        };
        body(
            ui, env, doc, &mut model, &shown, &shape, &selection, &mut local, out,
        );
    }
    keep(&ctx, &local);
    ctx.data_mut(|d| d.insert_temp(id, local));
}

fn no_document(ui: &mut Ui, env: &Env<'_>) {
    ui.centered_and_justified(|ui| {
        ui.colored_label(env.t.text_secondary, env.texts.get("ui-no-document"));
    });
}

/// Files dropped on an empty panel are added to the job.
fn drop_without_tiles(ui: &Ui, env: &Env<'_>, doc: DocId, out: &mut Vec<Out>) {
    if let Some((files, _)) = frame::dropped_sources(ui, ui.max_rect())
        && frame::writable(env)
    {
        out.push(Out::Task(Box::new(added(
            env,
            doc,
            files,
            frame::first_part(env, doc),
            None,
        ))));
    }
}

fn added(
    env: &Env<'_>,
    doc: DocId,
    files: Vec<String>,
    part: Option<PartId>,
    at: Option<u32>,
) -> TaskSpec {
    let _ = env;
    TaskSpec::AddSources {
        doc,
        files,
        part,
        at,
        after: None,
        passwords: std::collections::BTreeMap::default(),
        remember: Remember::Session,
    }
}

// --- header ---------------------------------------------------------------------------------

fn header(
    ui: &mut Ui,
    env: &Env<'_>,
    model: &Model<'_>,
    grouping: Grouping,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let texts = env.texts;
    ui.horizontal_wrapped(|ui| {
        if ui
            .selectable_label(!local.list, texts.get("panel-pages-grid"))
            .clicked()
        {
            local.list = false;
        }
        if ui
            .selectable_label(local.list, texts.get("panel-pages-list"))
            .clicked()
        {
            local.list = true;
        }
        if !local.list {
            ui.add(
                egui::Slider::new(&mut local.size, 64.0..=320.0)
                    .show_value(false)
                    .text(texts.get("panel-pages-size")),
            );
        }
        egui::ComboBox::new("pages-grouping", texts.get("panel-pages-group"))
            .selected_text(texts.get(grouping_key(grouping)))
            .show_ui(ui, |ui| {
                for choice in [
                    Grouping::None,
                    Grouping::Part,
                    Grouping::Source,
                    Grouping::Format,
                ] {
                    if ui
                        .selectable_label(grouping == choice, texts.get(grouping_key(choice)))
                        .clicked()
                    {
                        local.grouping = Some(choice);
                    }
                }
            });
        filter_menu(ui, env, model, local);
        // The buttons follow the controls and wrap with them; a right-aligned group would take
        // the rest of the row and run over the filter in a narrow panel.
        frame::command_button(ui, env, "pages.add", "cmd-pages-add", out);
        frame::command_button(ui, env, "pages.insert_blank", "cmd-pages-insert-blank", out);
    });
}

fn grouping_key(grouping: Grouping) -> &'static str {
    match grouping {
        Grouping::None => "panel-pages-group-none",
        Grouping::Part => "panel-pages-group-part",
        Grouping::Source => "panel-pages-group-source",
        Grouping::Format => "panel-pages-group-format",
    }
}

fn filter_menu(ui: &mut Ui, env: &Env<'_>, model: &Model<'_>, local: &mut Local) {
    let texts = env.texts;
    let label = match local.filter {
        Filter::All => texts.get("panel-pages-filter-all"),
        Filter::Unused => texts.get("panel-pages-filter-unused"),
        Filter::Findings => texts.get("panel-pages-filter-findings"),
        Filter::Source(source) => model
            .sources
            .iter()
            .find(|doc| doc.id == source)
            .map(super::sources::model::file_name)
            .unwrap_or_default(),
        Filter::Format(format) => format_text(env, format),
    };
    ui.menu_button(
        format!("{}: {label}", texts.get("panel-pages-filter")),
        |ui| {
            let choose = |ui: &mut Ui, local: &mut Local, filter: Filter, text: String| {
                if ui.selectable_label(local.filter == filter, text).clicked() {
                    local.filter = filter;
                    ui.close();
                }
            };
            choose(ui, local, Filter::All, texts.get("panel-pages-filter-all"));
            choose(
                ui,
                local,
                Filter::Unused,
                texts.get("panel-pages-filter-unused"),
            );
            choose(
                ui,
                local,
                Filter::Findings,
                texts.get("panel-pages-filter-findings"),
            );
            ui.menu_button(texts.get("panel-pages-filter-source"), |ui| {
                for doc in model.sources {
                    choose(
                        ui,
                        local,
                        Filter::Source(doc.id),
                        super::sources::model::file_name(doc),
                    );
                }
            });
            ui.menu_button(texts.get("panel-pages-filter-format"), |ui| {
                let mut seen: Vec<model::Format> = Vec::new();
                for page in model.pool.iter().flatten() {
                    if let Some(format) = model.format_of(page)
                        && !seen.contains(&format)
                    {
                        seen.push(format);
                    }
                }
                for format in seen {
                    choose(ui, local, Filter::Format(format), format_text(env, format));
                }
            });
        },
    );
}

/// "210 × 297 mm".
fn format_text(env: &Env<'_>, format: model::Format) -> String {
    let (w, h) = format.pt();
    frame::size_text(env, w, h)
}

// --- range field ----------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn range_row(
    ui: &mut Ui,
    env: &Env<'_>,
    doc: DocId,
    grouping: Grouping,
    reference: &[Option<PageId>],
    reading: &Reading,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let texts = env.texts;
    ui.horizontal(|ui| {
        let label = texts.get("panel-pages-range");
        let field = ui.add(
            TextEdit::singleline(&mut local.range)
                .hint_text(texts.get("panel-pages-range-hint"))
                .desired_width(200.0),
        );
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, &label));
        if local.range_focus {
            field.request_focus();
            local.range_focus = false;
        }
        if let Some(count) = reading.count() {
            ui.colored_label(
                env.t.text_secondary,
                texts.fmt("panel-pages-range-count", &[("count", &count.to_string())]),
            );
        }
        let (enter, shift) = ui.input(|i| (i.key_pressed(Key::Enter), i.modifiers.shift));
        if field.lost_focus() && enter {
            let mode = if shift {
                SelectMode::Add
            } else {
                SelectMode::Replace
            };
            if let Reading::Numbers(numbers) = reading {
                pick_numbers(doc, reference, numbers, mode, grouping, local, out);
            }
        }
    });
    if let Reading::Error(error) = reading {
        ui.colored_label(
            env.t.danger,
            texts.fmt(
                "panel-pages-range-error",
                &[
                    ("from", &(error.span.start + 1).to_string()),
                    ("to", &error.span.end.max(error.span.start + 1).to_string()),
                    ("message", &texts.expr_error(error)),
                ],
            ),
        );
    }
}

/// Selects the pages at `numbers` (positions in `reference` from 1), in that order. When some of
/// the pages are not loaded yet, nothing is selected before they are: the selection waits for
/// them, so that it holds all of its pages or none.
fn pick_numbers(
    doc: DocId,
    reference: &[Option<PageId>],
    numbers: &[u32],
    mode: SelectMode,
    grouping: Grouping,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    settle(local);
    if all_loaded(reference, numbers) {
        select_numbers(doc, reference, numbers, mode, out);
    } else {
        local.pick = Some(PendingPick {
            numbers: numbers.to_vec(),
            mode,
            view: view_key(grouping, local),
        });
    }
}

/// Whether the page of every number is there; a number without a position has no page to wait
/// for.
fn all_loaded(reference: &[Option<PageId>], numbers: &[u32]) -> bool {
    numbers.iter().all(|&number| {
        (number as usize)
            .checked_sub(1)
            .and_then(|at| reference.get(at))
            .is_none_or(Option::is_some)
    })
}

/// Takes in a selection that waited for pages, once they are all there; drops it when the display
/// is not the one it was made for.
fn resolve_pick(
    doc: DocId,
    reference: &[Option<PageId>],
    grouping: Grouping,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let Some(pending) = local.pick.clone() else {
        return;
    };
    if pending.view != view_key(grouping, local) {
        local.pick = None;
    } else if all_loaded(reference, &pending.numbers) {
        local.pick = None;
        select_numbers(doc, reference, &pending.numbers, pending.mode, out);
    }
}

/// Selects the pages at `numbers` (positions in `reference` from 1), in that order.
fn select_numbers(
    doc: DocId,
    reference: &[Option<PageId>],
    numbers: &[u32],
    mode: SelectMode,
    out: &mut Vec<Out>,
) {
    let pages = range::pick(numbers, |n| {
        reference
            .get((n as usize).checked_sub(1)?)
            .copied()
            .flatten()
    });
    select(doc, &pages, mode, out);
}

fn select(doc: DocId, pages: &[PageId], mode: SelectMode, out: &mut Vec<Out>) {
    out.push(Out::Request(Box::new(Request::UpdateView {
        doc,
        change: ViewChange::Select {
            items: pages
                .iter()
                .map(|id| SelectionItem::Page { id: *id })
                .collect(),
            mode,
        },
    })));
}

// --- move to ---------------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn move_bar(
    ui: &mut Ui,
    env: &Env<'_>,
    doc: DocId,
    model: &Model<'_>,
    grouping: Grouping,
    reference: &[Option<PageId>],
    part: Option<PartId>,
    selected: &[PageId],
    pending: bool,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let Some(text) = local.move_to.as_mut() else {
        return;
    };
    let texts = env.texts;
    let mut apply = false;
    let mut cancel = false;
    ui.horizontal(|ui| {
        ui.label(texts.fmt(
            "panel-pages-move-to-field",
            &[("count", &reference.len().to_string())],
        ));
        let label = texts.get("panel-pages-move-to");
        let field = ui.add(TextEdit::singleline(text).desired_width(64.0));
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, &label));
        if !field.has_focus() && !field.lost_focus() && text.is_empty() {
            field.request_focus();
        }
        if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            apply = true;
        }
        if ui.button(texts.get("panel-pages-move-to-go")).clicked() {
            apply = true;
        }
        if ui.button(texts.get("panel-pages-cancel")).clicked()
            || ui.input(|i| i.key_pressed(Key::Escape))
        {
            cancel = true;
        }
    });
    if apply && selection_pending(ui.ctx(), pending, &mut local.hint) {
        // The field stays: the same entry goes through once the pages are there.
    } else if apply {
        let to = text.trim().parse::<usize>().ok();
        match to {
            Some(to) if (1..=reference.len()).contains(&to) && !selected.is_empty() => {
                let plan = model::plan_move_to(model, grouping, selected, reference, part, to);
                let store = env.state.store_of(doc);
                if send_plan(ui.ctx(), env, doc, store, plan, local, out) {
                    local.reveal = reference
                        .get(to - 1)
                        .copied()
                        .flatten()
                        .map(|id| (id, true));
                    local.focus = selected.first().copied();
                    local.refocus = true;
                }
                local.move_to = None;
            }
            _ => {}
        }
    } else if cancel {
        local.move_to = None;
    }
}

/// Sends what a reordering turns into. A hint tells why nothing was sent.
fn send_plan(
    ctx: &Context,
    env: &Env<'_>,
    doc: DocId,
    store: Option<&crate::session::SliceStore>,
    plan: Plan,
    local: &mut Local,
    out: &mut Vec<Out>,
) -> bool {
    let now = ctx.input(|i| i.time);
    match plan {
        Plan::Nothing => false,
        Plan::Locked => {
            local.hint = Some(("panel-pages-locked", now));
            false
        }
        Plan::Loading => {
            local.hint = Some(("panel-pages-loading-hint", now));
            false
        }
        Plan::Commands(commands) => {
            if !frame::writable(env) {
                return false;
            }
            out.push(commands_out(doc, commands, store.and_then(revision_of)));
            true
        }
    }
}

/// Whether to wait with what is done with the selection: a hint tells the user when it is not
/// known in full yet.
fn selection_pending(ctx: &Context, pending: bool, hint: &mut Option<(&'static str, f64)>) -> bool {
    if pending {
        *hint = Some(("panel-pages-loading-hint", ctx.input(|i| i.time)));
    }
    pending
}

/// What sends `commands`: one at once, several as a transaction that goes on after the session
/// has accepted its beginning, so that a refused begin (the job changed since the lists were
/// read) leaves the job as it is.
fn commands_out(doc: DocId, mut commands: Vec<Command>, revision: Option<u64>) -> Out {
    if commands.len() == 1 {
        return Out::Request(Box::new(Request::Dispatch {
            doc,
            command: commands.remove(0),
            if_revision: revision,
        }));
    }
    let mut chain = vec![Request::BeginTx {
        doc,
        label: Some(Label::new("history-move-pages")),
        if_revision: revision,
    }];
    chain.extend(commands.into_iter().map(|command| Request::Dispatch {
        doc,
        command,
        if_revision: None,
    }));
    chain.push(Request::CommitTx { doc });
    Out::Chain(chain)
}

/// The revision the lists of the panel are valid at: a change that went in since fails as
/// `stale` instead of overwriting the other change.
fn revision_of(store: &crate::session::SliceStore) -> Option<u64> {
    let products = store.get(&Slice::Products)?.valid_at;
    let pool = store.get(&scenes::pool())?.valid_at;
    Some(products.min(pool))
}

// --- body ------------------------------------------------------------------------------------

/// What the body needs to know about the display besides the groups.
struct Shape<'a> {
    grouping: Grouping,
    reference: &'a [Option<PageId>],
    reference_part: Option<PartId>,
    /// All positions of the display: the page, or `None` where it is not loaded.
    slots: &'a [Option<PageId>],
    /// The selected pages among them, in the order of the display.
    selected: &'a [PageId],
    /// The selection reaches pages that are not loaded yet: it is not known in full, so nothing
    /// is done with it until it is.
    pending: bool,
    writable: bool,
}

/// What the user did to the tiles in this frame.
#[derive(Clone, Copy, Debug)]
enum Act {
    Click(PageId, Modifiers),
    Double(PageId),
    Drag(PageId),
    Secondary(PageId),
}

#[allow(clippy::too_many_arguments)]
fn body(
    ui: &mut Ui,
    env: &Env<'_>,
    doc: DocId,
    model: &mut Model<'_>,
    shown: &[&Group],
    shape: &Shape<'_>,
    selection: &HashSet<PageId>,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let ctx = ui.ctx().clone();
    let t = env.t;
    let headers: Vec<bool> = shown.iter().map(|g| g.title != Title::Plain).collect();
    let lens: Vec<usize> = shown.iter().map(|g| g.items.len()).collect();
    let mut acts: Vec<Act> = Vec::new();
    let mut focused_any = false;
    let mut cols = 1;
    let mut keys_wanted = false;

    egui::ScrollArea::vertical()
        .id_salt(("pages-scroll", doc.0))
        .auto_shrink([false, false])
        .show_viewport(ui, |ui, viewport| {
            let width = ui.available_width();
            let geometry = Geometry::new(&lens, &headers, width, local.size, local.list);
            cols = geometry.cols;
            let (rect, background) = ui.allocate_exact_size(
                Vec2::new(width, geometry.height.max(1.0)),
                Sense::click_and_drag(),
            );
            let origin = rect.min;
            let area = ui.clip_rect();
            ctx.accesskit_node_builder(background.id, |node| node.set_role(Role::Grid));

            if let Some((page, centre)) = local.reveal.take()
                && let Some((g, k)) = find(shown, page)
            {
                let at = geometry.tile_rect(g, k).translate(origin.to_vec2());
                ui.scroll_to_rect(at, centre.then_some(Align::Center));
            }
            // A page that is not loaded yet: its place is there all the same.
            if let Some(mut at) = local.reveal_at.take() {
                for (g, len) in lens.iter().enumerate() {
                    if at < *len {
                        let rect = geometry.tile_rect(g, at).translate(origin.to_vec2());
                        ui.scroll_to_rect(rect, None);
                        break;
                    }
                    at -= len;
                }
            }

            // Which tiles are in view, and their pictures.
            let (from, to) = (
                viewport.min.y - geometry.step.y,
                viewport.max.y + geometry.step.y,
            );
            let mut cards: Vec<(usize, usize)> = Vec::new();
            for g in 0..shown.len() {
                for k in geometry.visible(g, from, to) {
                    cards.push((g, k));
                }
            }
            let ppp = f64::from(ctx.pixels_per_point());
            let edge = f64::from(if local.list {
                view::LIST_THUMB
            } else {
                geometry.tile.x - 2.0 * space::S1
            }) * ppp;
            let mut asks: Vec<Visible> = Vec::new();
            let mut ask_of: Vec<Option<usize>> = Vec::with_capacity(cards.len());
            for &(g, k) in &cards {
                let page = shown[g].items[k].id.and_then(|id| model.page(id));
                let info = page.and_then(|page| match &page.kind {
                    PageKind::Content { source, page_index } => model.pages.info(SourcePage {
                        source: *source,
                        page_index: *page_index,
                    }),
                    _ => None,
                });
                // A half of a split spread asks for its half, at the edge that makes the half
                // `edge` long.
                let (region, widen) = page
                    .and_then(|page| shown_part(model, page))
                    .map_or((Region::WHOLE, 1.0), |shown| (shown.of, shown.widen));
                ask_of.push(info.map(|info: std::sync::Arc<PageInfo>| {
                    asks.push(frame::thumb(info, edge * widen, region));
                    asks.len() - 1
                }));
            }
            let drawings = if asks.is_empty() {
                Vec::new()
            } else {
                env.thumbs
                    .drawings(&ctx, env.render, &env.state.settings, asks)
            };

            for g in 0..shown.len() {
                if headers[g] {
                    let at = geometry.header_rect(g).translate(origin.to_vec2());
                    if at.intersects(area) {
                        paint_header(ui, env, at, g, shown[g], model);
                    }
                }
            }
            let (mut low, mut high) = (usize::MAX, 0_usize);
            for (n, &(g, k)) in cards.iter().enumerate() {
                let item = shown[g].items[k];
                if let Some(index) = item.index {
                    low = low.min(index);
                    high = high.max(index);
                }
                let at = geometry.tile_rect(g, k).translate(origin.to_vec2());
                let page = item.id.and_then(|id| model.page(id));
                let drawing = ask_of[n].and_then(|a| drawings.get(a));
                let card = card_of(env, model, item.number, page, drawing);
                let Some(id) = item.id else {
                    view::paint(ui, t, at, local.list, &card, Marking::default());
                    continue;
                };
                let response = ui.interact(
                    at,
                    ui.make_persistent_id(("page-tile", doc.0, id)),
                    Sense::click_and_drag(),
                );
                let selected = selection.contains(&id);
                if local.focus == Some(id) && local.refocus {
                    response.request_focus();
                    local.refocus = false;
                }
                // A click gives the tile the keyboard focus, a mouse does not do that by itself.
                if response.clicked() || response.secondary_clicked() || response.drag_started() {
                    response.request_focus();
                    local.focus = Some(id);
                }
                if response.gained_focus() {
                    local.focus = Some(id);
                }
                let has_focus = response.has_focus();
                if has_focus {
                    focused_any = true;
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
                }
                view::paint(
                    ui,
                    t,
                    at,
                    local.list,
                    &card,
                    Marking {
                        selected,
                        focused: has_focus,
                        hovered: response.hovered(),
                    },
                );
                let name = tile_name(env, model, item.number, page);
                response
                    .widget_info(|| WidgetInfo::selected(Role::GridCell, true, selected, &name));
                let response = response.on_hover_text(&name);
                let modifiers = ui.input(|i| i.modifiers);
                if response.clicked() {
                    acts.push(Act::Click(id, modifiers));
                }
                if response.double_clicked() {
                    acts.push(Act::Double(id));
                }
                if response.drag_started_by(egui::PointerButton::Primary) {
                    acts.push(Act::Drag(id));
                }
                if response.secondary_clicked() {
                    acts.push(Act::Secondary(id));
                }
                response.context_menu(|ui| {
                    menu(ui, env, doc, model, shape, id, selection, local, out);
                });
            }
            if low != usize::MAX {
                local.visible = (low, high);
            }

            // Pages dragged over the tiles: where they would go.
            let mut dropped: Option<view::Insertion> = None;
            if shape.writable
                && frame::dragging_pages(&ctx)
                && let Some(pointer) = ctx.pointer_hover_pos().filter(|p| area.contains(*p))
                && let Some(place) = geometry.insertion((pointer - origin).to_pos2())
            {
                let line = [
                    place.line[0] + origin.to_vec2(),
                    place.line[1] + origin.to_vec2(),
                ];
                ui.painter().line_segment(line, Stroke::new(3.0, t.accent));
                if ctx.input(|i| i.pointer.any_released()) {
                    dropped = Some(place);
                }
            }

            // The rubber band and a click on the background.
            if background.drag_started_by(egui::PointerButton::Primary)
                && let Some(p) = ctx.pointer_interact_pos()
            {
                local.band = Some((p - origin).to_pos2());
            }
            if let Some(start) = local.band {
                let now = ctx
                    .pointer_interact_pos()
                    .map_or(start, |p| (p - origin).to_pos2());
                let band = Rect::from_two_pos(start, now);
                if background.dragged() {
                    ui.painter().rect_filled(
                        band.translate(origin.to_vec2()),
                        radius::FIELD,
                        t.accent.gamma_multiply(0.2),
                    );
                    ui.painter().rect_stroke(
                        band.translate(origin.to_vec2()),
                        radius::FIELD,
                        Stroke::new(1.0, t.accent),
                        StrokeKind::Inside,
                    );
                } else {
                    local.band = None;
                    if background.drag_stopped() {
                        let mut pages = Vec::new();
                        for (g, group) in shown.iter().enumerate() {
                            for k in geometry.touched(g, band) {
                                pages.extend(group.items[k].id);
                            }
                        }
                        let modifiers = ui.input(|i| i.modifiers);
                        let mode = if modifiers.command || modifiers.shift {
                            SelectMode::Add
                        } else {
                            SelectMode::Replace
                        };
                        select(doc, &pages, mode, out);
                    }
                }
            } else if background.clicked() {
                select(doc, &[], SelectMode::Replace, out);
            }
            if background.has_focus() {
                focused_any = true;
            }
            background.context_menu(|ui| {
                if let Some(first) = shape.selected.first() {
                    menu(ui, env, doc, model, shape, *first, selection, local, out);
                }
            });

            // Files dropped on the tiles.
            if let Some((files, pointer)) = frame::dropped_sources(ui, area)
                && shape.writable
            {
                let (part, at) = match geometry.insertion((pointer - origin).to_pos2()) {
                    Some(place) => match &shown[place.group].title {
                        Title::Part(part) => (
                            Some(*part),
                            shown[place.group]
                                .items
                                .get(place.index)
                                .map(|item| item.number - 1),
                        ),
                        _ => (frame::first_part(env, doc), None),
                    },
                    None => (frame::first_part(env, doc), None),
                };
                out.push(Out::Task(Box::new(added(env, doc, files, part, at))));
            }

            if let Some(place) = dropped
                && let Some(moved) = dragged_pages(&ctx)
            {
                let group = shown[place.group];
                let before = group.items.get(place.index).map(|item| item.id);
                if before.is_none() || before.is_some_and(|id| id.is_some()) {
                    let plan = model::plan_move(
                        model,
                        shape.grouping,
                        &moved,
                        Target {
                            title: &group.title,
                            before: before.flatten(),
                        },
                    );
                    send_plan(&ctx, env, doc, env.state.store_of(doc), plan, local, out);
                }
            }
            keys_wanted = background.has_focus() || focused_any;
        });

    if focused_any || keys_wanted {
        frame::mark_pages_focus(&ctx);
    }
    for act in acts {
        match act {
            Act::Click(page, modifiers) => {
                click(doc, shape, selection, page, modifiers, local, out);
            }
            Act::Double(page) => out.push(Out::Locate(doc, page)),
            Act::Drag(page) => {
                let pages = if selection.contains(&page) {
                    if selection_pending(&ctx, shape.pending, &mut local.hint) {
                        continue;
                    }
                    shape.selected.to_vec()
                } else {
                    select(doc, &[page], SelectMode::Replace, out);
                    vec![page]
                };
                settle(local);
                set_anchor(local, shape.slots, page);
                frame::start_drag(&ctx, DragPayload::Pages(pages));
            }
            Act::Secondary(page) => {
                if !selection.contains(&page) {
                    settle(local);
                    select(doc, &[page], SelectMode::Replace, out);
                    set_anchor(local, shape.slots, page);
                }
                local.focus = Some(page);
            }
        }
    }
    if focused_any {
        keys(ui, env, doc, model, shape, cols, local, out);
    }
    ghost(&ctx, env);
}

/// The pages of the drag that is going on.
fn dragged_pages(ctx: &Context) -> Option<Vec<PageId>> {
    match &*egui::DragAndDrop::payload::<DragPayload>(ctx)? {
        DragPayload::Pages(pages) => Some(pages.clone()),
        _ => None,
    }
}

/// A small label with the number of pages at the pointer while pages are dragged.
fn ghost(ctx: &Context, env: &Env<'_>) {
    let Some(pages) = dragged_pages(ctx) else {
        return;
    };
    let Some(pointer) = ctx.pointer_hover_pos() else {
        return;
    };
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        Id::unique("pages-drag-ghost"),
    ));
    let text = env
        .texts
        .fmt("panel-pages-drag", &[("count", &pages.len().to_string())]);
    let galley = painter.layout_no_wrap(
        text,
        egui::FontId::proportional(crate::design::tokens::size::MD),
        env.t.on_accent,
    );
    let at = Rect::from_min_size(
        pointer + Vec2::new(14.0, 14.0),
        galley.size() + Vec2::splat(space::S2),
    );
    painter.rect_filled(at, radius::FIELD, env.t.accent_fill);
    painter.galley(at.min + Vec2::splat(space::S1), galley, env.t.on_accent);
}

/// The tile of `page` among the groups shown.
fn find(shown: &[&Group], page: PageId) -> Option<(usize, usize)> {
    shown.iter().enumerate().find_map(|(g, group)| {
        group
            .items
            .iter()
            .position(|item| item.id == Some(page))
            .map(|k| (g, k))
    })
}

fn paint_header(ui: &Ui, env: &Env<'_>, at: Rect, g: usize, group: &Group, model: &Model<'_>) {
    let texts = env.texts;
    let name = match &group.title {
        Title::Plain => return,
        Title::Part(id) => model
            .parts
            .iter()
            .find(|part| part.id == *id)
            .map(|part| part.name.clone())
            .unwrap_or_default(),
        Title::NoPart => texts.get("panel-pages-group-no-part"),
        Title::Source(id) => model
            .sources
            .iter()
            .find(|doc| doc.id == *id)
            .map(super::sources::model::file_name)
            .unwrap_or_default(),
        Title::NoFile => texts.get("panel-pages-group-no-file"),
        Title::Format(format) => format_text(env, *format),
        Title::NoFormat => texts.get("panel-pages-group-no-format"),
    };
    let key = if group.size == 1 {
        "panel-pages-group-title-one"
    } else {
        "panel-pages-group-title-other"
    };
    let text = texts.fmt(key, &[("name", &name), ("count", &group.size.to_string())]);
    let node = ui.interact(
        at,
        ui.make_persistent_id(("pages-header", g)),
        Sense::hover(),
    );
    node.widget_info(|| WidgetInfo::labeled(Role::Heading, true, &text));
    ui.painter().text(
        at.left_center() + Vec2::new(space::S1, 0.0),
        egui::Align2::LEFT_CENTER,
        &text,
        egui::FontId::proportional(crate::design::tokens::size::MD),
        env.t.text_primary,
    );
}

// --- tiles -------------------------------------------------------------------------------------

/// The part of the image of a source page that a page of the job shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShownPart {
    /// In points.
    pub(crate) size: (f64, f64),
    /// In fractions of the whole image.
    pub(crate) of: Region,
    /// How many times longer the longest edge of the whole image is than the one of the part.
    pub(crate) widen: f64,
}

/// What of its source image a page shows (`None` for a page without content or while there is no
/// analysis): all of it, or one half for the half of a split spread.
pub(crate) fn shown_part(model: &Model<'_>, page: &spork_model::LogicalPage) -> Option<ShownPart> {
    let PageKind::Content { source, page_index } = &page.kind else {
        return None;
    };
    let sp = SourcePage {
        source: *source,
        page_index: *page_index,
    };
    let part = model.pages.part(sp, &page.adjust)?;
    let image = model.pages.image(sp)?;
    let whole = image.rect.width().max(image.rect.height());
    let edge = part.size.0.max(part.size.1);
    Some(ShownPart {
        size: part.size,
        of: part.of,
        widen: if edge > 0.0 { whole / edge } else { 1.0 },
    })
}

/// `trim`, a region of the whole image, as a region of `part` of it; `None` when it covers all of
/// the part, or none of it.
fn trim_within(trim: Region, part: Region) -> Option<Region> {
    let (w, h) = (part.x1 - part.x0, part.y1 - part.y0);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let region = Region {
        x0: ((trim.x0 - part.x0) / w).clamp(0.0, 1.0),
        y0: ((trim.y0 - part.y0) / h).clamp(0.0, 1.0),
        x1: ((trim.x1 - part.x0) / w).clamp(0.0, 1.0),
        y1: ((trim.y1 - part.y0) / h).clamp(0.0, 1.0),
    };
    let empty = region.x1 <= region.x0 || region.y1 <= region.y0;
    let all = region.x0 <= 1e-6
        && region.y0 <= 1e-6
        && region.x1 >= 1.0 - 1e-6
        && region.y1 >= 1.0 - 1e-6;
    (!empty && !all).then_some(region)
}

fn card_of<'a>(
    env: &Env<'_>,
    model: &Model<'_>,
    number: u32,
    page: Option<&spork_model::LogicalPage>,
    drawing: Option<&'a crate::render::service::Drawing>,
) -> Card<'a> {
    let texts = env.texts;
    let unit = frame::display_unit(&env.state.settings);
    let style = frame::decimal_style(texts);
    let Some(page) = page else {
        return Card {
            number,
            line: String::new(),
            format: String::new(),
            badges: Vec::new(),
            check: Check::Ok,
            size: (595.0, 842.0),
            rotate: spork_geom::Quadrant::R0,
            mirror: false,
            part: Region::WHOLE,
            trim: None,
            drawing: None,
            blank: false,
            placeholder: false,
        };
    };
    let mut size = (595.0_f32, 842.0_f32);
    let mut part = Region::WHOLE;
    let mut trim = None;
    let line = match &page.kind {
        PageKind::Content { source, page_index } => {
            let sp = SourcePage {
                source: *source,
                page_index: *page_index,
            };
            if let Some(image) = model.pages.image(sp) {
                size = (image.rect.width() as f32, image.rect.height() as f32);
            }
            if let Some(shown) = shown_part(model, page) {
                size = (shown.size.0 as f32, shown.size.1 as f32);
                part = shown.of;
            }
            if let Some(meta) = model.pages.page_meta(sp) {
                let boxes = meta.boxes.effective();
                let (crop, cut) = (boxes.crop, boxes.trim);
                let (w, h) = (crop.width(), crop.height());
                if w > 0.0 && h > 0.0 && (cut.width() < w - 0.01 || cut.height() < h - 0.01) {
                    trim = Some(Region {
                        x0: (cut.x0 - crop.x0) / w,
                        y0: (crop.y1 - cut.y1) / h,
                        x1: (cut.x1 - crop.x0) / w,
                        y1: (crop.y1 - cut.y0) / h,
                    });
                }
                // A half shows the part of the trim that lies in it.
                if part != Region::WHOLE {
                    trim = trim.and_then(|trim| trim_within(trim, part));
                }
            }
            texts.fmt(
                "panel-pages-tile-source",
                &[
                    (
                        "file",
                        &model.pages.file_name(*source).unwrap_or_else(|| "?".into()),
                    ),
                    ("page", &(page_index + 1).to_string()),
                ],
            )
        }
        PageKind::Blank => texts.get("panel-pages-tile-blank"),
        PageKind::Placeholder { size: wanted } => {
            size = (wanted.w.to_pt() as f32, wanted.h.to_pt() as f32);
            texts.fmt(
                "panel-pages-tile-placeholder",
                &[(
                    "size",
                    &format!(
                        "{} × {}",
                        frame::length_text(wanted.w.to_pt(), unit, style),
                        frame::length_text(wanted.h.to_pt(), unit, style)
                    ),
                )],
            )
        }
    };
    let findings = model.findings(page.id);
    Card {
        number,
        line,
        format: model
            .format_of(page)
            .map(|format| format_text(env, format))
            .unwrap_or_default(),
        badges: badge_texts(env, model, page),
        check: findings.highest().map_or(Check::Ok, |(severity, count)| {
            Check::Findings(severity, count)
        }),
        size,
        rotate: page.adjust.rotate,
        mirror: page.adjust.mirror,
        part,
        trim,
        drawing,
        blank: matches!(page.kind, PageKind::Blank),
        placeholder: matches!(page.kind, PageKind::Placeholder { .. }),
    }
}

fn badge_texts(env: &Env<'_>, model: &Model<'_>, page: &spork_model::LogicalPage) -> Vec<String> {
    model
        .badges(page)
        .into_iter()
        .map(|badge| match badge {
            model::Badge::Copies(count) => {
                env.texts.fmt(badge.key(), &[("count", &count.to_string())])
            }
            _ => env.texts.get(badge.key()),
        })
        .collect()
}

/// The name of a tile for the accessibility tree and the tooltip (spec 3.8): "Seite 17 im
/// Auftrag, Quellseite 12 aus Inhalt.pdf, Warnung: Anschnitt fehlt", with the badges.
fn tile_name(
    env: &Env<'_>,
    model: &Model<'_>,
    number: u32,
    page: Option<&spork_model::LogicalPage>,
) -> String {
    let texts = env.texts;
    let number_text = number.to_string();
    let Some(page) = page else {
        return texts.fmt("panel-pages-tile-name-loading", &[("number", &number_text)]);
    };
    let mut name = match &page.kind {
        PageKind::Content { source, page_index } => texts.fmt(
            "panel-pages-tile-name-content",
            &[
                ("number", &number_text),
                ("page", &(page_index + 1).to_string()),
                (
                    "file",
                    &model.pages.file_name(*source).unwrap_or_else(|| "?".into()),
                ),
            ],
        ),
        PageKind::Blank => texts.fmt("panel-pages-tile-name-blank", &[("number", &number_text)]),
        PageKind::Placeholder { .. } => texts.fmt(
            "panel-pages-tile-name-placeholder",
            &[("number", &number_text)],
        ),
    };
    if let Some(issue) = model.top_issue(page.id) {
        name.push_str(&finding_text(env, issue));
    }
    for badge in badge_texts(env, model, page) {
        name.push_str(", ");
        name.push_str(&badge);
    }
    name
}

fn finding_text(env: &Env<'_>, issue: &Issue) -> String {
    let key = match issue.severity {
        spork_model::Severity::Error => "panel-pages-tile-finding-error",
        spork_model::Severity::Warning => "panel-pages-tile-finding-warning",
        spork_model::Severity::Info => "panel-pages-tile-finding-info",
    };
    env.texts.fmt(key, &[("text", &env.texts.issue(issue))])
}

// --- selecting, menu, keys -----------------------------------------------------------------------

fn click(
    doc: DocId,
    shape: &Shape<'_>,
    selection: &HashSet<PageId>,
    page: PageId,
    modifiers: Modifiers,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let _ = selection;
    local.focus = Some(page);
    if modifiers.command {
        settle(local);
        select(doc, &[page], SelectMode::Toggle, out);
        set_anchor(local, shape.slots, page);
    } else if modifiers.shift {
        let from = local
            .anchor
            .or(shape.selected.first().copied())
            .unwrap_or(page);
        extend(doc, shape.slots, shape.grouping, from, page, local, out);
        if local.anchor.is_none() {
            set_anchor(local, shape.slots, from);
        }
    } else {
        settle(local);
        select(doc, &[page], SelectMode::Replace, out);
        set_anchor(local, shape.slots, page);
    }
}

/// The page where a span with `Shift` starts.
fn set_anchor(local: &mut Local, slots: &[Option<PageId>], page: PageId) {
    local.anchor = Some(page);
    local.anchor_at = position_of(slots, page);
}

fn position_of(slots: &[Option<PageId>], page: PageId) -> Option<usize> {
    slots.iter().position(|slot| *slot == Some(page))
}

/// Selects the pages from `from` to `to` in the display. A span holds every page between the
/// two, loaded or not: when some are not loaded, the span waits for them and selects all of
/// them or none.
fn extend(
    doc: DocId,
    slots: &[Option<PageId>],
    grouping: Grouping,
    from: PageId,
    to: PageId,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    settle(local);
    let from_at =
        position_of(slots, from).or(local.anchor_at.filter(|_| local.anchor == Some(from)));
    let (Some(from_at), Some(to_at)) = (from_at, position_of(slots, to)) else {
        select(doc, &[to], SelectMode::Replace, out);
        return;
    };
    match model::span_between(slots, from_at, to_at) {
        Span::Pages(pages) => {
            select(doc, &pages, SelectMode::Replace, out);
        }
        Span::Loading { first, last } => {
            local.span = Some(PendingSpan {
                first,
                last,
                view: view_key(grouping, local),
            });
        }
    }
}

/// Takes in a span that waited for pages, once they are all there; drops it when the display
/// is not the one it was made for.
fn resolve_span(
    doc: DocId,
    slots: &[Option<PageId>],
    grouping: Grouping,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let Some(pending) = local.span.clone() else {
        return;
    };
    if pending.view != view_key(grouping, local) {
        local.span = None;
        return;
    }
    if let Span::Pages(pages) = model::span_between(slots, pending.first, pending.last) {
        local.span = None;
        select(doc, &pages, SelectMode::Replace, out);
    }
}

#[allow(clippy::too_many_arguments)]
fn menu(
    ui: &mut Ui,
    env: &Env<'_>,
    doc: DocId,
    model: &Model<'_>,
    shape: &Shape<'_>,
    page: PageId,
    selection: &HashSet<PageId>,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let _ = (model, selection);
    let texts = env.texts;
    if ui.button(texts.get("panel-pages-menu-show")).clicked() {
        out.push(Out::Locate(doc, page));
        ui.close();
    }
    ui.menu_button(texts.get("panel-pages-menu-select"), |ui| {
        let mut pick = |ui: &mut Ui, key: &str, text: String, local: &mut Local| {
            if ui.button(texts.get(key)).clicked() {
                local.range.clone_from(&text);
                if let Reading::Numbers(numbers) = range::read(
                    &text,
                    u32::try_from(shape.reference.len()).unwrap_or(u32::MAX),
                ) {
                    pick_numbers(
                        doc,
                        shape.reference,
                        &numbers,
                        SelectMode::Replace,
                        shape.grouping,
                        local,
                        out,
                    );
                }
                ui.close();
            }
        };
        pick(
            ui,
            "panel-pages-select-even",
            range::preset::EVEN.to_owned(),
            local,
        );
        pick(
            ui,
            "panel-pages-select-odd",
            range::preset::ODD.to_owned(),
            local,
        );
        pick(
            ui,
            "panel-pages-select-first-half",
            range::preset::FIRST_HALF.to_owned(),
            local,
        );
        pick(
            ui,
            "panel-pages-select-second-half",
            range::preset::SECOND_HALF.to_owned(),
            local,
        );
        pick(
            ui,
            "panel-pages-select-ends",
            range::preset::ENDS.to_owned(),
            local,
        );
        ui.horizontal(|ui| {
            ui.label(texts.get("panel-pages-select-every"));
            let field = ui.add(TextEdit::singleline(&mut local.every).desired_width(36.0));
            let step = local.every.trim().parse::<u32>().ok().filter(|k| *k > 0);
            let go = ui
                .add_enabled(
                    step.is_some(),
                    egui::Button::new(texts.get("panel-pages-select-go")),
                )
                .clicked()
                || (field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
            if go && let Some(step) = step {
                let text = range::preset::every(step);
                local.range.clone_from(&text);
                if let Reading::Numbers(numbers) = range::read(
                    &text,
                    u32::try_from(shape.reference.len()).unwrap_or(u32::MAX),
                ) {
                    pick_numbers(
                        doc,
                        shape.reference,
                        &numbers,
                        SelectMode::Replace,
                        shape.grouping,
                        local,
                        out,
                    );
                }
                ui.close();
            }
        });
    });
    ui.separator();
    if ui
        .add_enabled(
            shape.writable && !shape.selected.is_empty(),
            egui::Button::new(texts.get("panel-pages-menu-move-to")),
        )
        .clicked()
    {
        local.move_to = Some(String::new());
        ui.close();
    }
    for (command, key) in [
        ("pages.insert_blank", "cmd-pages-insert-blank"),
        ("pages.duplicate", "cmd-pages-duplicate"),
        ("pages.delete", "cmd-pages-delete"),
        ("pages.rotate.cw", "cmd-pages-rotate-cw"),
        ("pages.rotate.ccw", "cmd-pages-rotate-ccw"),
    ] {
        if frame::command_menu_item(ui, env, command, key, out) {
            ui.close();
        }
    }
}

/// Moves the focus to the position `to` of the display. When the page there is not loaded, the
/// panel scrolls to the position and goes on when the page has arrived; with `Shift` the span
/// from the anchor reaches it then.
fn go_to(
    doc: DocId,
    shape: &Shape<'_>,
    to: usize,
    from: Option<PageId>,
    extend_span: bool,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    match shape.slots.get(to).copied().flatten() {
        Some(page) => {
            local.go = None;
            arrive(
                doc,
                shape.slots,
                shape.grouping,
                page,
                from,
                extend_span,
                local,
                out,
            );
        }
        None => {
            settle(local);
            local.go = Some(PendingGo {
                at: to,
                extend: extend_span,
                from,
                view: view_key(shape.grouping, local),
            });
            local.reveal_at = Some(to);
        }
    }
}

/// The focus is on `page`, and with `Shift` the span from the anchor (or from `from`) reaches it.
#[allow(clippy::too_many_arguments)]
fn arrive(
    doc: DocId,
    slots: &[Option<PageId>],
    grouping: Grouping,
    page: PageId,
    from: Option<PageId>,
    extend_span: bool,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    local.focus = Some(page);
    local.focus_at = position_of(slots, page);
    local.refocus = true;
    local.reveal = Some((page, false));
    match local.anchor.or(from) {
        Some(start) if extend_span => {
            extend(doc, slots, grouping, start, page, local, out);
            if local.anchor.is_none() {
                set_anchor(local, slots, start);
            }
        }
        _ => settle(local),
    }
}

/// Goes on with a move to a page that was not loaded, once it is; drops it when the display is
/// not the one it was made for.
fn resolve_go(
    doc: DocId,
    slots: &[Option<PageId>],
    grouping: Grouping,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let Some(go) = local.go.clone() else {
        return;
    };
    if go.view != view_key(grouping, local) || go.at >= slots.len() {
        local.go = None;
        return;
    }
    if let Some(page) = slots[go.at] {
        local.go = None;
        arrive(doc, slots, grouping, page, go.from, go.extend, local, out);
    }
}

/// The keys of the tiles (spec 3.7): arrows move the focus, `Shift` extends the selection,
/// `Space` toggles, `Alt`+arrows move the selection, `Ctrl+F` goes to the range field. `Ctrl+A`
/// and `Del` are the commands of the shell, which it applies to pages while this panel has the
/// focus.
#[allow(clippy::too_many_arguments)]
fn keys(
    ui: &Ui,
    env: &Env<'_>,
    doc: DocId,
    model: &Model<'_>,
    shape: &Shape<'_>,
    cols: usize,
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let slots = shape.slots;
    if slots.is_empty() {
        return;
    }
    let last = slots.len() - 1;
    let current = local
        .focus
        .and_then(|id| position_of(slots, id))
        .or(local.focus_at)
        .map_or(0, |at| at.min(last));
    let here = slots[current];
    // Alt + arrow up or down: the selection moves by one position. This comes
    // first: a key with `Alt` held also matches the plain arrow of the walk below.
    let step = ui.input_mut(|i| {
        if i.consume_key(Modifiers::ALT, Key::ArrowUp) {
            Some(-1_isize)
        } else if i.consume_key(Modifiers::ALT, Key::ArrowDown) {
            Some(1)
        } else {
            None
        }
    });
    let page = (cols * 4).max(1);
    let shift = Modifiers::SHIFT;
    let mut target: Option<(usize, bool)> = None;
    ui.input_mut(|input| {
        for (modifiers, extend) in [(Modifiers::NONE, false), (shift, true)] {
            let steps: [(Key, isize); 6] = [
                (Key::ArrowLeft, -1),
                (Key::ArrowRight, 1),
                (Key::ArrowUp, -(cols as isize)),
                (Key::ArrowDown, cols as isize),
                (Key::PageUp, -(page as isize)),
                (Key::PageDown, page as isize),
            ];
            for (key, delta) in steps {
                if target.is_none() && input.consume_key(modifiers, key) {
                    let to = (current as isize + delta).clamp(0, last as isize) as usize;
                    target = Some((to, extend));
                }
            }
            if target.is_none() && input.consume_key(modifiers, Key::Home) {
                target = Some((0, extend));
            }
            if target.is_none() && input.consume_key(modifiers, Key::End) {
                target = Some((last, extend));
            }
        }
    });
    if let Some((to, extend_span)) = target {
        go_to(doc, shape, to, here, extend_span, local, out);
    }
    let (space, enter, find) = ui.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::Space),
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::COMMAND, Key::F),
        )
    });
    if space && let Some(page) = here {
        settle(local);
        select(doc, &[page], SelectMode::Toggle, out);
        set_anchor(local, shape.slots, page);
    }
    if enter && let Some(page) = here {
        out.push(Out::Locate(doc, page));
    }
    if find {
        local.range_focus = true;
    }
    if let Some(step) = step
        && shape.writable
        && !selection_pending(ui.ctx(), shape.pending, &mut local.hint)
        && let Some(first) = shape.selected.first().copied()
        && let Some(position) = shape.reference.iter().position(|id| *id == Some(first))
    {
        // The moved pages stand in a row: the first of them goes one place on, the others follow.
        let to = (position as isize + 1 + step).clamp(1, shape.reference.len() as isize) as usize;
        let plan = model::plan_move_to(
            model,
            shape.grouping,
            shape.selected,
            shape.reference,
            shape.reference_part,
            to,
        );
        if send_plan(
            ui.ctx(),
            env,
            doc,
            env.state.store_of(doc),
            plan,
            local,
            out,
        ) {
            local.focus = Some(first);
            local.refocus = true;
            local.reveal = Some((first, false));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trim_of_a_spread_shows_in_each_half_as_far_as_it_reaches_into_it() {
        let whole = |x0, x1| Region {
            x0,
            y0: 0.05,
            x1,
            y1: 0.95,
        };
        let left = Region {
            x0: 0.0,
            y0: 0.0,
            x1: 0.5,
            y1: 1.0,
        };
        let right = Region {
            x0: 0.5,
            y0: 0.0,
            x1: 1.0,
            y1: 1.0,
        };
        let trim = whole(0.1, 0.9);
        let near = |a: Region, b: Region| {
            [(a.x0, b.x0), (a.y0, b.y0), (a.x1, b.x1), (a.y1, b.y1)]
                .iter()
                .all(|(x, y)| (x - y).abs() < 1e-9)
        };
        let in_left = trim_within(trim, left).expect("the trim reaches into the left half");
        assert!(near(in_left, whole(0.2, 1.0)), "{in_left:?}");
        let in_right = trim_within(trim, right).expect("and into the right half");
        assert!(near(in_right, whole(0.0, 0.8)), "{in_right:?}");
        // A trim that covers the half, or lies in the other one, draws nothing.
        assert_eq!(
            trim_within(
                Region {
                    x0: 0.0,
                    y0: 0.0,
                    x1: 0.6,
                    y1: 1.0
                },
                left
            ),
            None
        );
        assert_eq!(trim_within(whole(0.6, 0.9), left), None);
    }

    fn id(n: u128) -> PageId {
        PageId(uuid::Uuid::from_u128(n))
    }

    /// The selections the panel asked for, in order.
    fn selections(out: &[Out]) -> Vec<(Vec<SelectionItem>, SelectMode)> {
        out.iter()
            .filter_map(|effect| match effect {
                Out::Request(request) => match &**request {
                    Request::UpdateView {
                        change: ViewChange::Select { items, mode },
                        ..
                    } => Some((items.clone(), *mode)),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    fn shape(slots: &[Option<PageId>]) -> Shape<'_> {
        Shape {
            grouping: Grouping::None,
            reference: slots,
            reference_part: None,
            slots,
            selected: &[],
            pending: false,
            writable: true,
        }
    }

    fn chosen(items: &[SelectionItem]) -> Vec<PageId> {
        items
            .iter()
            .filter_map(|item| match item {
                SelectionItem::Page { id } => Some(*id),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_span_over_pages_that_are_not_loaded_waits_and_then_takes_all_of_them() {
        let doc = DocId(1);
        let (p1, p2, p3, p4) = (id(1), id(2), id(3), id(4));
        let mut local = Local::default();
        let mut out = Vec::new();

        // Only the ends are loaded: p2 and p3 are in a chunk that has not arrived.
        let slots = [Some(p1), None, None, Some(p4)];
        let shape = shape(&slots);
        set_anchor(&mut local, &slots, p1);
        click(
            doc,
            &shape,
            &HashSet::new(),
            p4,
            Modifiers::SHIFT,
            &mut local,
            &mut out,
        );
        assert!(
            selections(&out).is_empty(),
            "no selection of only the two ends"
        );
        let pending = local.span.clone().expect("the span waits");
        assert_eq!((pending.first, pending.last), (0, 3));

        // The pages arrive.
        let slots = [Some(p1), Some(p2), Some(p3), Some(p4)];
        resolve_span(doc, &slots, Grouping::None, &mut local, &mut out);
        let taken = selections(&out);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].1, SelectMode::Replace);
        assert_eq!(chosen(&taken[0].0), vec![p1, p2, p3, p4]);
        assert!(local.span.is_none());
    }

    #[test]
    fn a_span_that_waits_is_dropped_when_the_display_changes() {
        let doc = DocId(1);
        let (p1, p4) = (id(1), id(4));
        let mut local = Local::default();
        let mut out = Vec::new();
        let slots = [Some(p1), None, None, Some(p4)];
        let shape = shape(&slots);
        set_anchor(&mut local, &slots, p1);
        click(
            doc,
            &shape,
            &HashSet::new(),
            p4,
            Modifiers::SHIFT,
            &mut local,
            &mut out,
        );
        assert!(local.span.is_some());

        local.filter = Filter::Unused;
        let all = [Some(p1), Some(id(2)), Some(id(3)), Some(p4)];
        resolve_span(doc, &all, Grouping::None, &mut local, &mut out);
        assert!(local.span.is_none());
        assert!(selections(&out).is_empty());
    }

    #[test]
    fn a_span_from_a_page_that_left_the_loaded_chunks_starts_where_it_was() {
        let doc = DocId(1);
        let (p1, p2, p3, p4) = (id(1), id(2), id(3), id(4));
        let mut local = Local::default();
        let mut out = Vec::new();

        // The anchor was the first page; its chunk is gone, the pages from 2 on are loaded.
        let full = [Some(p1), Some(p2), Some(p3), Some(p4)];
        set_anchor(&mut local, &full, p1);
        assert_eq!(local.anchor_at, Some(0));

        let slots = [None, Some(p2), Some(p3), Some(p4)];
        click(
            doc,
            &shape(&slots),
            &HashSet::new(),
            p3,
            Modifiers::SHIFT,
            &mut local,
            &mut out,
        );
        assert!(selections(&out).is_empty(), "p1 is not loaded: wait");
        assert_eq!(local.span.as_ref().map(|s| (s.first, s.last)), Some((0, 2)));

        resolve_span(doc, &full, Grouping::None, &mut local, &mut out);
        let taken = selections(&out);
        assert_eq!(chosen(&taken[0].0), vec![p1, p2, p3]);
    }

    #[test]
    fn a_selection_by_numbers_waits_for_pages_that_are_not_loaded_and_then_takes_all_of_them() {
        let doc = DocId(1);
        let (p1, p4) = (id(1), id(4));
        let mut local = Local::default();
        let mut out = Vec::new();

        // "First and last" of four pages while the last one is not loaded yet.
        let reference = [Some(p1), None, None, None];
        pick_numbers(
            doc,
            &reference,
            &[1, 4],
            SelectMode::Replace,
            Grouping::None,
            &mut local,
            &mut out,
        );
        assert!(
            selections(&out).is_empty(),
            "not the first page alone while the last one is missing"
        );
        assert!(local.pick.is_some());
        resolve_pick(doc, &reference, Grouping::None, &mut local, &mut out);
        assert!(selections(&out).is_empty(), "still waiting");

        // The last page arrives.
        let reference = [Some(p1), None, None, Some(p4)];
        resolve_pick(doc, &reference, Grouping::None, &mut local, &mut out);
        let taken = selections(&out);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].1, SelectMode::Replace);
        assert_eq!(chosen(&taken[0].0), vec![p1, p4]);
        assert!(local.pick.is_none());
    }

    #[test]
    fn a_selection_by_numbers_keeps_its_mode_while_it_waits() {
        let doc = DocId(1);
        let (p1, p3) = (id(1), id(3));
        let mut local = Local::default();
        let mut out = Vec::new();
        pick_numbers(
            doc,
            &[Some(p1), None, None],
            &[1, 3],
            SelectMode::Add,
            Grouping::None,
            &mut local,
            &mut out,
        );
        resolve_pick(
            doc,
            &[Some(p1), None, Some(p3)],
            Grouping::None,
            &mut local,
            &mut out,
        );
        let taken = selections(&out);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].1, SelectMode::Add);
    }

    #[test]
    fn a_selection_by_numbers_that_waits_is_dropped_when_the_display_changes() {
        let doc = DocId(1);
        let mut local = Local::default();
        let mut out = Vec::new();
        local.range = "1,3".to_owned();
        pick_numbers(
            doc,
            &[Some(id(1)), None, None],
            &[1, 3],
            SelectMode::Replace,
            Grouping::None,
            &mut local,
            &mut out,
        );
        assert!(local.pick.is_some());

        local.range = "1".to_owned();
        resolve_pick(
            doc,
            &[Some(id(1)), Some(id(2)), Some(id(3))],
            Grouping::None,
            &mut local,
            &mut out,
        );
        assert!(local.pick.is_none());
        assert!(selections(&out).is_empty());
    }

    #[test]
    fn a_number_without_a_position_does_not_hold_a_selection_back() {
        let doc = DocId(1);
        let p1 = id(1);
        let mut local = Local::default();
        let mut out = Vec::new();
        pick_numbers(
            doc,
            &[Some(p1), Some(id(2))],
            &[1, 9],
            SelectMode::Replace,
            Grouping::None,
            &mut local,
            &mut out,
        );
        let taken = selections(&out);
        assert_eq!(taken.len(), 1);
        assert_eq!(chosen(&taken[0].0), vec![p1]);
        assert!(local.pick.is_none());
    }

    #[test]
    fn a_key_move_goes_to_the_end_of_the_display_and_waits_for_the_page_there() {
        let doc = DocId(1);
        let (p1, p6) = (id(1), id(6));
        let mut local = Local::default();
        let mut out = Vec::new();

        // Six pages, only the first is loaded: End goes to position 5, not to the last page there is.
        let slots = [Some(p1), None, None, None, None, None];
        go_to(
            doc,
            &shape(&slots),
            5,
            Some(p1),
            false,
            &mut local,
            &mut out,
        );
        assert_eq!(
            local.focus, None,
            "the focus does not jump to a page near it"
        );
        let go = local.go.clone().expect("the move waits");
        assert_eq!(go.at, 5);
        assert_eq!(local.reveal_at, Some(5), "the panel scrolls to the place");

        // Still not there.
        resolve_go(doc, &slots, Grouping::None, &mut local, &mut out);
        assert!(local.go.is_some());
        assert_eq!(local.focus, None);

        // The page arrives: the focus goes there.
        let slots = [Some(p1), None, None, None, None, Some(p6)];
        resolve_go(doc, &slots, Grouping::None, &mut local, &mut out);
        assert_eq!(local.focus, Some(p6));
        assert_eq!(local.focus_at, Some(5));
        assert!(local.refocus);
        assert!(local.go.is_none());
        assert!(selections(&out).is_empty(), "a plain move selects nothing");
    }

    #[test]
    fn a_key_move_by_one_row_does_not_jump_over_pages_that_are_not_loaded() {
        let doc = DocId(1);
        let (p1, p4) = (id(1), id(4));
        let mut local = Local::default();
        let mut out = Vec::new();
        // The pages between were evicted: one step on is position 1, not the next page that is loaded.
        let slots = [Some(p1), None, None, Some(p4)];
        go_to(
            doc,
            &shape(&slots),
            1,
            Some(p1),
            false,
            &mut local,
            &mut out,
        );
        assert_eq!(local.focus, None);
        assert_eq!(local.go.as_ref().map(|go| go.at), Some(1));
    }

    #[test]
    fn a_key_move_with_shift_to_a_page_that_arrives_later_takes_the_span_from_the_anchor() {
        let doc = DocId(1);
        let (p1, p2, p3) = (id(1), id(2), id(3));
        let mut local = Local::default();
        let mut out = Vec::new();
        let loaded = [Some(p1), Some(p2), None];
        set_anchor(&mut local, &loaded, p1);
        go_to(
            doc,
            &shape(&loaded),
            2,
            Some(p1),
            true,
            &mut local,
            &mut out,
        );
        assert!(selections(&out).is_empty());

        let slots = [Some(p1), Some(p2), Some(p3)];
        resolve_go(doc, &slots, Grouping::None, &mut local, &mut out);
        let taken = selections(&out);
        assert_eq!(taken.len(), 1);
        assert_eq!(chosen(&taken[0].0), vec![p1, p2, p3]);
        assert_eq!(local.focus, Some(p3));
    }

    #[test]
    fn a_key_move_that_waits_is_dropped_when_the_display_changes() {
        let doc = DocId(1);
        let p1 = id(1);
        let mut local = Local::default();
        let mut out = Vec::new();
        let slots = [Some(p1), None, None];
        go_to(
            doc,
            &shape(&slots),
            2,
            Some(p1),
            false,
            &mut local,
            &mut out,
        );
        assert!(local.go.is_some());

        local.filter = Filter::Unused;
        resolve_go(
            doc,
            &[Some(p1), Some(id(2)), Some(id(3))],
            Grouping::None,
            &mut local,
            &mut out,
        );
        assert!(local.go.is_none());
        assert_eq!(local.focus, None);
    }

    fn mv(n: u128, to: u32) -> Command {
        Command::MovePages {
            pages: vec![id(n)],
            to,
        }
    }

    #[test]
    fn one_command_is_sent_at_once_with_the_revision_of_the_lists() {
        let doc = DocId(1);
        let Out::Request(request) = commands_out(doc, vec![mv(1, 0)], Some(7)) else {
            panic!("a single command is a plain request");
        };
        assert!(matches!(
            *request,
            Request::Dispatch {
                if_revision: Some(7),
                ..
            }
        ));
    }

    #[test]
    fn several_commands_are_a_chain_that_begins_with_the_revision_check_and_ends_with_the_commit() {
        let doc = DocId(1);
        let Out::Chain(chain) = commands_out(doc, vec![mv(1, 0), mv(2, 1)], Some(7)) else {
            panic!("several commands are one chain");
        };
        assert_eq!(chain.len(), 4);
        assert!(matches!(
            chain[0],
            Request::BeginTx {
                if_revision: Some(7),
                ..
            }
        ));
        assert!(matches!(
            chain[1],
            Request::Dispatch {
                if_revision: None,
                ..
            }
        ));
        assert!(matches!(
            chain[2],
            Request::Dispatch {
                if_revision: None,
                ..
            }
        ));
        assert!(matches!(chain[3], Request::CommitTx { .. }));
    }
}
