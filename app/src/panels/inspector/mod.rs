// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Inspector" (`docs/specs/ui/panels-core.md` 5): the fields of the object the user
//! works on, in tabs by context, with a path line from the job down to the object, the origin
//! of each value (`✎ ƒ ⬡ ↳`) and the findings at the field.
//!
//! This part holds the contexts job, product and part (5.3.1 to 5.3.3); the others show a note
//! until they come (M9e). Every field is one row of the field components (`shell.md` 12.2); what
//! the user did turns into `set_property` with the newest revision the slice of the value is
//! known to be right at, and the refusal of the session stands under the field.

pub mod fields;
mod finished;
pub mod layouts;
mod mark;
pub use mark::PathPick;
mod mark_rows;
pub mod model;
pub mod origin;
mod rows;

use std::collections::BTreeMap;

use egui::{CollapsingHeader, Label, RichText, Role, ScrollArea, Sense, Ui, WidgetInfo};
use serde_json::{Value, json};
use spork_canvas::gesture::effective_def;
use spork_canvas::ruler::Ruler;
use spork_geom::{Length, Size};
use spork_model::job::{Job, JobMeta, PartKind};
use spork_model::marks::{MarkDefRef, MarkInstance};
use spork_model::{
    AssetKind, AssetRef, EntityPath, Issue, JobId, LayoutId, MarkId, PageId, PartId, Product,
    ProductId, PropertyPath, Severity,
};
use spork_session::{
    Command, DocId, Label as HistoryLabel, Request, SelectMode, SelectionItem, Slice, SliceData,
    ViewChange, defaults,
};

use self::fields::{Entity, Field, Kind};
use self::finished::{Pages, Scheme, pages_of, scheme_of, size_of_pages};
use self::model::{Crumb, Input, Link, Objects, PageLabel, Tab};
use self::origin::{Extra, Source};
use self::rows::{Draw, Edit, Lists, One};
use crate::inspector::fields::Menu;
use crate::panels::library::templates;

/// What the context menu of a field asked for (sharing it as a template parameter, 7.5).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Share {
    /// A new parameter.
    New,
    /// Add the field to the parameter of this name.
    Join(String),
    /// Take the field out of its parameter.
    Leave,
}
use super::frame;
use crate::canvas::gestures::{Answer, Refusals, Tracked};
use crate::canvas::header;
use crate::commands::invocation::Invocation;
use crate::design::icons::{self, Icon};
use crate::design::tokens::{size, space};
use crate::inspector::fields::{AssetItem, Ctx, Level, Message};
use crate::session::SliceStore;
use crate::shell::chrome::{Env, LibraryOp, Out, error_text};
use crate::texts::Texts;

/// The most layouts whose slice is asked for at the same time (the paper of a part comes from
/// the first layout that holds it).
const MAX_LAYOUTS: usize = 32;
/// The pages of the pool the panel reads (the range field and the page references).
const POOL: u32 = 1000;
/// The most chunks of the pool that are asked for at the same time.
const MAX_POOL_REQUESTS: usize = 4;
/// The most analyses of sources that are asked for at the same time (the size of a product comes
/// from the pages of all its sources).
const MAX_ANALYSES: usize = 8;

/// What the panel keeps between frames, for each document.
#[derive(Clone, Debug, Default)]
struct Local {
    /// The tab that shows.
    tab: Tab,
    /// The pin keeps the tab when the selection changes.
    pinned: bool,
    /// The section Layouts of the job tab opens in the next frame, whatever the user did to it.
    reveal_layouts: bool,
    /// A section that opens the next time its tab is drawn, whatever the user did to it (the
    /// Prüfungen panel: "Beheben").
    reveal_section: Option<(Tab, &'static str)>,
    /// The selection the tab was chosen for last.
    seen: Vec<SelectionItem>,
    /// What the session or the field refused, under the field.
    errors: BTreeMap<PropertyPath, String>,
    /// Where the answers of the session to the requests of the fields arrive.
    refusals: Refusals,
}

fn local_id(doc: DocId) -> egui::Id {
    egui::Id::unique(("inspector", doc.0))
}

/// Brings the job tab of the inspector of `doc` to the front with the section Layouts open
/// (`job.distribute_pages`): the tab it was on, a pin and a collapsed section do not matter.
pub fn reveal_layouts(ctx: &egui::Context, doc: DocId) {
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    local.tab = Tab::Job;
    local.reveal_layouts = true;
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// Brings a tab of the inspector of `doc` to the front, with `section` open if one is given
/// (the Prüfungen panel: "Zur Stelle" and "Beheben", `panels-core.md` 8.4 and 8.5). A selection
/// that changes afterwards may choose another tab, as always; the section waits for its tab.
pub fn reveal(ctx: &egui::Context, doc: DocId, tab: Tab, section: Option<&'static str>) {
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    local.tab = tab;
    local.reveal_section = section.map(|section| (tab, section));
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// Like [`reveal`] for a command that asks for a tab: the selection of now counts as seen, so
/// that the next draw does not choose another tab for it.
pub fn reveal_over(
    ctx: &egui::Context,
    doc: DocId,
    tab: Tab,
    section: Option<&'static str>,
    selection: &[SelectionItem],
) {
    reveal(ctx, doc, tab, section);
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    local.seen = selection.to_vec();
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// The tab and the section of the field a property path names, and the key of its label: the
/// field with the longest pointer the path is in. `None` for objects without fields in the
/// inspector (sources, marks).
#[must_use]
pub fn place_of(path: &PropertyPath) -> Option<(Tab, &'static str, String)> {
    let candidates: &[(Entity, Tab)] = match path.target {
        EntityPath::Job => &[(Entity::Job, Tab::Job)],
        EntityPath::Product { .. } => &[(Entity::Product, Tab::Product)],
        EntityPath::Part { .. } => &[(Entity::Part, Tab::Part)],
        EntityPath::Page { .. } => &[(Entity::Page, Tab::Page)],
        EntityPath::Layout { .. } => &[(Entity::Layout, Tab::Layout), (Entity::Sheet, Tab::Sheet)],
        EntityPath::Source { .. } | EntityPath::Mark { .. } => return None,
    };
    let pointer = path.pointer.as_str();
    candidates
        .iter()
        .flat_map(|&(entity, tab)| {
            fields::of(entity)
                .iter()
                .filter(move |field| {
                    pointer == field.pointer
                        || pointer
                            .strip_prefix(field.pointer)
                            .is_some_and(|rest| rest.starts_with('/'))
                })
                .map(move |field| {
                    (
                        field.pointer.len(),
                        tab,
                        field.section,
                        field.label_key(entity),
                    )
                })
        })
        .max_by_key(|(len, ..)| *len)
        .map(|(_, tab, section, key)| (tab, section, key))
}

/// A short note in the middle of the panel.
fn note(ui: &mut Ui, env: &Env<'_>, key: &str) {
    ui.add_space(space::S3);
    ui.vertical_centered(|ui| {
        ui.colored_label(env.t.text_secondary, env.texts.get(key));
    });
}

/// An object whose fields are shown, with the newest revision its slice is known to be right at
/// (a change elsewhere moves it on without the slice being fetched again, and the session takes
/// only the revision it is at).
struct Target {
    path: EntityPath,
    json: Value,
    revision: u64,
    /// Where `json` lies inside the object `path` names (`""` for the whole object): a change
    /// writes the whole of it there.
    at: String,
    /// For a mark: what a change of it is written with (2.4.2).
    mark: Option<mark::MarkInfo>,
}

impl Target {
    /// What tells the object apart from the others that share its path: the place inside the
    /// layout for a slot of a free montage, the slot for a manual change. Drafts and messages of
    /// a field belong to this and not to the layout.
    fn scope(&self) -> String {
        if !self.at.is_empty() {
            return self.at.clone();
        }
        self.json
            .pointer("/override/slot")
            .map_or_else(String::new, |slot| format!("/override/{slot}"))
    }
}

/// The command that writes one value: a property, with the whole slot of a free montage when
/// the object lies inside another one, and the manual change of a slot for those of the other
/// generators. `None` when the value does not make a change.
fn command_of(entity: Entity, write: &Write<'_>) -> Option<Command> {
    let target = write.target;
    if entity == Entity::Override {
        let EntityPath::Layout { id } = target.path else {
            return None;
        };
        let mut own = target.json.get("override")?.clone();
        let rest = write.pointer.strip_prefix("/override")?;
        if write.value.is_null() && own.pointer(rest).is_some() {
            if let Some(object) = own.as_object_mut() {
                object.remove(rest.trim_start_matches('/'));
            }
        } else {
            put(&mut own, rest, write.value.clone())?;
        }
        if own.get("rotation").is_some_and(Value::is_null)
            && let Some(object) = own.as_object_mut()
        {
            object.remove("rotation");
        }
        let value = serde_json::from_value(own).ok()?;
        return Some(Command::SetSlotOverride { layout: id, value });
    }
    if target.at.is_empty() {
        return Some(Command::SetProperty {
            path: PropertyPath {
                target: target.path.clone(),
                pointer: write.pointer.clone(),
            },
            value: write.value.clone(),
        });
    }
    // The whole object it lies in: the pointer is inside it, or the object itself.
    let mut whole = target.json.clone();
    put(&mut whole, &write.pointer, write.value.clone())?;
    Some(Command::SetProperty {
        path: PropertyPath {
            target: target.path.clone(),
            pointer: target.at.clone(),
        },
        value: whole,
    })
}

/// `value` at `pointer` inside `root`; a key that is not there yet is made.
fn put(root: &mut Value, pointer: &str, value: Value) -> Option<()> {
    if pointer.is_empty() {
        *root = value;
        return Some(());
    }
    let (parent, key) = pointer.rsplit_once('/')?;
    let parent = if parent.is_empty() {
        root
    } else {
        root.pointer_mut(parent)?
    };
    match parent {
        Value::Object(object) => {
            object.insert(key.to_owned(), value);
            Some(())
        }
        _ => None,
    }
}

fn products_of(store: &SliceStore) -> &[Product] {
    match store
        .get(&Slice::Products)
        .and_then(|entry| entry.data.as_ref())
    {
        Some(SliceData::Products { products }) => products,
        _ => &[],
    }
}

fn issues_of(store: &SliceStore) -> &[Issue] {
    match store
        .get(&Slice::Issues)
        .and_then(|entry| entry.data.as_ref())
    {
        Some(SliceData::Issues { issues, .. }) => issues,
        _ => &[],
    }
}

fn layout_ids(store: &SliceStore) -> Vec<LayoutId> {
    match store
        .get(&Slice::Layouts)
        .and_then(|entry| entry.data.as_ref())
    {
        Some(SliceData::Layouts { layouts }) => layouts.clone(),
        _ => Vec::new(),
    }
}

fn layout_of(store: &SliceStore, id: LayoutId) -> Option<&spork_model::Layout> {
    match store.get(&Slice::Layout { id })?.data.as_ref()? {
        SliceData::Layout { layout } => Some(layout),
        _ => None,
    }
}

/// The pages of the pool from the chunks that are loaded (up to the first one that is missing),
/// and the number of all pages.
struct Pool<'a> {
    pages: Vec<&'a spork_model::LogicalPage>,
    total: u32,
    /// The first chunk is there: `total` is known.
    started: bool,
}

impl Pool<'_> {
    /// Whether every page of the pool is loaded.
    fn complete(&self) -> bool {
        self.started && self.pages.len() >= self.total as usize
    }

    fn ids(&self) -> Vec<PageId> {
        self.pages.iter().map(|page| page.id).collect()
    }
}

fn pool_of(store: &SliceStore) -> Pool<'_> {
    let chunk = |start: u32| match store
        .get(&Slice::Pages { start, count: POOL })
        .and_then(|entry| entry.data.as_ref())
    {
        Some(SliceData::Pages { total, pages, .. }) => Some((*total, pages)),
        _ => None,
    };
    let Some((total, first)) = chunk(0) else {
        return Pool {
            pages: Vec::new(),
            total: 0,
            started: false,
        };
    };
    let mut pages: Vec<_> = first.iter().collect();
    for at in 1..total.div_ceil(POOL) {
        match chunk(at * POOL) {
            Some((_, more)) => pages.extend(more.iter()),
            None => break,
        }
    }
    Pool {
        pages,
        total,
        started: true,
    }
}

/// The spine of a product as the engine worked it out: the width computed from the papers
/// (leaves times thickness), and the width the cover is built with (that plus the allowance, or
/// the fixed width).
fn spine_of(store: &SliceStore, product: ProductId) -> (Option<Length>, Option<Length>) {
    let Some(SliceData::SignaturePlan { spines, .. }) = store
        .get(&Slice::SignaturePlan)
        .and_then(|entry| entry.data.as_ref())
    else {
        return (None, None);
    };
    spines
        .iter()
        .find(|spine| spine.product == product)
        .map_or((None, None), |spine| {
            (spine.computed.map(Length::pt), spine.width.map(Length::pt))
        })
}

/// Everything one frame of the panel works with.
struct Panel<'a> {
    env: &'a Env<'a>,
    doc: DocId,
    store: &'a SliceStore,
    draw: Draw<'a>,
    issues: &'a [Issue],
    products: &'a [Product],
    objects: Objects,
    local: &'a mut Local,
    out: &'a mut Vec<Out>,
}

/// One write: the value for the property of one object.
struct Write<'a> {
    target: &'a Target,
    pointer: String,
    value: Value,
}

/// The panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        return;
    };
    let ctx = ui.ctx().clone();
    let Some(store) = env.state.store_of(doc) else {
        note(ui, env, "panel-inspector-loading");
        return;
    };
    let view = env.state.view(doc).cloned().unwrap_or_default();
    let products = products_of(store);
    let sheets = header::sheets(store).unwrap_or(&[]);
    let layouts = layout_ids(store);

    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    take_answers(&mut local, env.texts);

    let input = Input {
        selection: &view.selection,
        active_layout: view.active_layout,
        active_sheet: view.active_sheet,
        active_side: view.active_side,
        products,
        sheets,
    };
    let objects = model::resolve(&input);
    if view.selection != local.seen {
        local.seen.clone_from(&view.selection);
        if !local.pinned
            && let Some(tab) = model::follow(&view.selection, products.len())
        {
            local.tab = tab;
        }
    }
    local.tab = model::settle(local.tab, &objects);
    let tab = local.tab;

    // What the tab needs.
    let mut wanted = vec![
        Slice::Meta,
        Slice::Products,
        Slice::Layouts,
        Slice::Imposed { layout: None },
        Slice::Issues,
        Slice::SignaturePlan,
        Slice::Pages {
            start: 0,
            count: POOL,
        },
    ];
    wanted.extend(frame::within_budget(
        store,
        layouts.iter().map(|&id| Slice::Layout { id }),
        MAX_LAYOUTS,
    ));
    let selected = objects
        .product
        .and_then(|id| products.iter().find(|p| p.id == id));
    let fold = selected.and_then(|product| match &product.kind {
        spork_model::job::ProductKind::Folded { fold } => Some(fold),
        _ => None,
    });
    // The job carries copies of the fold schemes it uses, and the closed size follows them.
    if tab == Tab::Job || fold.is_some() {
        wanted.push(Slice::Job);
    }
    let pool = pool_of(store);
    // The size the engine takes for a product comes from all its pages: the fields of the job
    // and product tabs show it.
    let pages = selected
        .filter(|_| matches!(tab, Tab::Job | Tab::Product))
        .map(|product| pages_of(product, &pool));
    // A range names pages all over the pool, and the pages of a product can be in any chunk:
    // the chunks come one after the other until what is looked for is there. Once it is, the
    // chunks that hold pages of the product stay wanted: the store forgets a slice nobody wants
    // and does not refresh it, and the size comes from those pages.
    let chunks = pool.total.div_ceil(POOL);
    // The page of a manual slot is one of the pool: its field is read-only until all of it is in.
    let upto = if matches!(tab, Tab::Part | Tab::Page | Tab::Slot)
        || pages.as_ref().is_some_and(|pages| pages.unplaced)
    {
        chunks
    } else {
        pages
            .as_ref()
            .map_or(0, |pages| (pages.last_chunk + 1).min(chunks))
    };
    wanted.extend(frame::within_budget(
        store,
        (1..upto).map(|chunk| Slice::Pages {
            start: chunk * POOL,
            count: POOL,
        }),
        MAX_POOL_REQUESTS,
    ));
    if let Some(pages) = &pages {
        wanted.extend(frame::within_budget(
            store,
            pages
                .sources()
                .into_iter()
                .map(|source| Slice::Analysis { source }),
            MAX_ANALYSES,
        ));
    }
    let (scheme, ask) = fold.map_or((Scheme::NotFolded, None), |fold| {
        scheme_of(env.state, store, fold)
    });
    if let Some(id) = ask {
        out.push(Out::LoadFoldScheme(id));
    }
    // The slots show what the engine placed in them.
    if tab == Tab::Slot {
        wanted.extend(frame::within_budget(
            store,
            objects
                .slots
                .iter()
                .map(|&(layout, index, _)| Slice::Sheet { layout, index }),
            MAX_LAYOUTS,
        ));
    }
    // A mark reads the copies of library marks in the job, the data source for its variables
    // and the active sheet for the previews (2.3.4).
    if tab == Tab::Mark {
        wanted.push(Slice::Job);
        if let Some((layout, index)) = objects.sheet {
            wanted.push(Slice::Sheet { layout, index });
        }
        if job_of(store).is_some_and(|job| job.data.is_some()) {
            wanted.push(RECORDS);
        }
    }
    frame::want(&ctx, doc, wanted);
    // The lists a field picks from are asked for when the tab shows such a field.
    let folded = objects
        .product
        .and_then(|id| products.iter().find(|p| p.id == id))
        .is_some_and(|product| {
            matches!(product.kind, spork_model::job::ProductKind::Folded { .. })
        });
    let needs = Needs {
        papers: matches!(tab, Tab::Part | Tab::Sheet),
        presses: tab == Tab::Sheet,
        folds: (folded && matches!(tab, Tab::Job | Tab::Product)) || tab == Tab::Layout,
    };
    let mut lists = lists_of(env, out, pool.ids(), pool.total, needs);
    if tab == Tab::Mark {
        mark_lists(env, store, products, doc, out, &mut lists);
    }
    let extra = extra_of(
        env,
        store,
        &objects,
        products,
        pages.as_ref(),
        scheme,
        &layouts,
    );
    let draw = Draw {
        fx: Ctx::new(env.texts),
        unit: frame::display_unit(&env.state.settings),
        read_only: env.facts.read_only,
        lists: &lists,
        extra: &extra,
        slot_frames: objects
            .slots
            .iter()
            .map(|&(layout, index, _)| {
                slot_frame(store, layout, index, env.state.settings.ruler_origin)
            })
            .collect(),
    };

    let mut panel = Panel {
        env,
        doc,
        store,
        draw,
        issues: issues_of(store),
        products,
        objects,
        local: &mut local,
        out,
    };
    panel.tabs(ui);
    panel.path(ui, &input);
    ui.separator();
    ScrollArea::vertical()
        .id_salt(("inspector-body", doc.0, tab.id()))
        .auto_shrink([false, false])
        .show(ui, |ui| panel.body(ui, tab));
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// Turns the answers of the session into the messages under the fields.
fn take_answers(local: &mut Local, texts: &Texts) {
    for answer in local.refusals.take() {
        let Answer::Refused(refusal) = answer else {
            continue;
        };
        let (request, error) = *refusal;
        let Request::Dispatch { command, .. } = request else {
            continue;
        };
        let path = match command {
            Command::SetProperty { path, .. } => path,
            Command::SetPartPages { part, .. } => PropertyPath {
                target: EntityPath::Part { id: part },
                pointer: "/pages".to_owned(),
            },
            _ => continue,
        };
        local.errors.insert(path, error_text(texts, &error));
    }
}

/// The selected slots of free montages with the sheets they lie on, and the other selected
/// slots with their manual changes.
type SlotTargets = (Vec<Target>, Vec<Option<rows::SlotFrame>>, Vec<Target>);

/// The imposed sheet of the first selected slot, once its slice is here.
fn imposed_of<'s>(
    store: &'s SliceStore,
    objects: &Objects,
) -> Option<&'s spork_model::ImposedSheet> {
    let &(layout, index, _) = objects.slots.first()?;
    sheet_of(store, layout, index)
}

/// The rulers and the montage origin of sheet `index` of `layout`, once its slice is here.
fn slot_frame(
    store: &SliceStore,
    layout: LayoutId,
    index: u32,
    origin: spork_session::RulerOrigin,
) -> Option<rows::SlotFrame> {
    let sheet = sheet_of(store, layout, index)?;
    let at = sheet
        .form_rect
        .map_or(spork_geom::Point::new(0.0, 0.0), |r| {
            spork_geom::Point::new(r.x0, r.y0)
        });
    Some(rows::SlotFrame {
        ruler: Ruler::new(sheet, origin),
        origin: at,
    })
}

/// The imposed sheet `index` of `layout`, once its slice is here.
fn sheet_of(
    store: &SliceStore,
    layout: LayoutId,
    index: u32,
) -> Option<&spork_model::ImposedSheet> {
    match store
        .get(&Slice::Sheet { layout, index })
        .and_then(|entry| entry.data.as_ref())
    {
        Some(SliceData::Sheet { sheet, .. }) => Some(sheet),
        _ => None,
    }
}

/// The lists of assets the tab on show needs.
#[derive(Clone, Copy)]
struct Needs {
    papers: bool,
    presses: bool,
    folds: bool,
}

/// The lists the fields pick from. The assets are asked for when the tab needs them and they are
/// not there.
fn lists_of(
    env: &Env<'_>,
    out: &mut Vec<Out>,
    pool: Vec<PageId>,
    pool_total: u32,
    needs: Needs,
) -> Lists {
    let mut items = |kind: AssetKind, needed: bool| -> Vec<AssetItem> {
        if !needed {
            return Vec::new();
        }
        let Some(list) = env.state.assets_of(kind) else {
            out.push(Out::LoadAssets(kind));
            return Vec::new();
        };
        list.iter()
            .filter(|asset| !asset.hidden)
            .map(|asset| AssetItem {
                id: asset.reference.id.as_str().to_owned(),
                name: crate::panels::library::model::shown_name(env.texts, asset),
                favourite: false,
            })
            .collect()
    };
    Lists {
        papers: items(AssetKind::Paper, needs.papers),
        presses: items(AssetKind::Press, needs.presses),
        folds: items(AssetKind::FoldScheme, needs.folds),
        pool,
        pool_total,
        ..Lists::default()
    }
}

/// What the origin rules need, from the slices.
fn extra_of(
    env: &Env<'_>,
    store: &SliceStore,
    objects: &Objects,
    products: &[Product],
    pages: Option<&Pages<'_>>,
    scheme: Scheme<'_>,
    layouts: &[LayoutId],
) -> Extra {
    let product = objects
        .product
        .and_then(|id| products.iter().find(|p| p.id == id));
    let fold_name = product.and_then(|product| match &product.kind {
        spork_model::job::ProductKind::Folded { fold } => env
            .state
            .assets_of(AssetKind::FoldScheme)?
            .iter()
            .find(|asset| asset.reference.id == *fold)
            .map(|asset| crate::panels::library::model::shown_name(env.texts, asset)),
        _ => None,
    });
    let layout_of_part = objects.parts.first().and_then(|&part| {
        origin::layout_paper(layouts.iter().filter_map(|&id| layout_of(store, id)), part)
    });
    let (size_from_pages, size_pending) = match (product, pages) {
        (Some(product), Some(pages)) => size_of_pages(store, product, pages, scheme),
        _ => (None, false),
    };
    let (spine, spine_width) = product.map_or((None, None), |p| spine_of(store, p.id));
    let binding = objects
        .layout
        .and_then(|id| layout_of(store, id))
        .and_then(|layout| origin::binding_of_layout(layout, products));
    Extra {
        spine,
        spine_width,
        size_from_pages,
        size_pending,
        fold_name,
        layout_of_part,
        binding,
    }
}

/// Tells the help that the area from `top` to the cursor is `help_id` (`F1`).
fn note_help(ui: &Ui, top: egui::Pos2, help_id: &str) {
    let rect = egui::Rect::from_min_max(top, egui::pos2(ui.max_rect().right(), ui.cursor().min.y));
    crate::help::note(ui, rect, help_id);
}

impl<'a> Panel<'a> {
    fn texts(&self) -> &Texts {
        self.env.texts
    }

    // -----------------------------------------------------------------------------------------
    // Tabs and path line
    // -----------------------------------------------------------------------------------------

    /// The tabs and the pin.
    fn tabs(&mut self, ui: &mut Ui) {
        let t = self.env.t;
        ui.horizontal_wrapped(|ui| {
            for tab in Tab::ALL {
                // With one product its fields stand in the job tab: the tab does not exist.
                if tab == Tab::Product && self.objects.products < 2 {
                    continue;
                }
                let enabled = self.objects.enabled(tab);
                let name = self
                    .texts()
                    .get(&format!("panel-inspector-tab-{}", tab.id()));
                let selected = self.local.tab == tab;
                let text = if selected {
                    RichText::new(&name).color(t.text_primary).strong()
                } else {
                    RichText::new(&name).color(t.text_secondary)
                };
                let response = ui.add_enabled(
                    enabled,
                    egui::Button::new(text).selected(selected).frame(selected),
                );
                response.widget_info(|| WidgetInfo::selected(Role::Tab, enabled, selected, &name));
                let response = if enabled {
                    response
                } else {
                    let none = self
                        .texts()
                        .get(&format!("panel-inspector-none-{}", tab.id()));
                    response.on_disabled_hover_text(none)
                };
                if response.clicked() {
                    self.local.tab = tab;
                }
            }
            let pinned = self.local.pinned;
            let pin = self.texts().get(if pinned {
                "panel-inspector-unpin"
            } else {
                "panel-inspector-pin"
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (rect, response) = ui.allocate_exact_size(
                    egui::vec2(crate::design::chrome::TARGET, crate::design::chrome::TARGET),
                    Sense::click(),
                );
                response.widget_info(|| WidgetInfo::selected(Role::Switch, true, pinned, &pin));
                if pinned || response.hovered() {
                    ui.painter()
                        .rect_filled(rect, crate::design::radius::FIELD, t.surface_2);
                }
                let colour = if pinned { t.accent } else { t.text_secondary };
                icons::paint(ui.painter(), rect.shrink(5.0), Icon::Lock, colour);
                if response.on_hover_text(&pin).clicked() {
                    self.local.pinned = !pinned;
                }
            });
        });
    }

    /// The path line: every link goes to its tab.
    fn path(&mut self, ui: &mut Ui, input: &Input<'_>) {
        let tab = self.local.tab;
        let layout_name = |id: LayoutId| layout_of(self.store, id).map(|l| l.name.clone());
        let crumbs = model::path(input, &self.objects, tab, &layout_name);
        let count = self.objects.count(tab);
        let t = self.env.t;
        let mut go = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::S1;
            for (at, crumb) in crumbs.iter().enumerate() {
                if at > 0 {
                    ui.label(RichText::new("›").color(t.text_secondary));
                }
                let mut text = self.crumb_text(crumb);
                if at + 1 == crumbs.len() && count > 1 {
                    text = format!(
                        "{text} {}",
                        self.texts()
                            .fmt("panel-inspector-objects", &[("count", &count.to_string())])
                    );
                }
                let last = at + 1 == crumbs.len();
                let rich = RichText::new(&text).size(size::SM).color(if last {
                    t.text_primary
                } else {
                    t.text_secondary
                });
                match crumb.tab {
                    Some(target) if self.objects.enabled(target) => {
                        let response = ui.add(Label::new(rich).sense(Sense::click()));
                        response.widget_info(|| WidgetInfo::labeled(Role::Link, true, &text));
                        if response.clicked() {
                            go = Some(target);
                        }
                    }
                    _ => {
                        ui.add(Label::new(rich));
                    }
                }
            }
        });
        if let Some(tab) = go {
            self.local.tab = tab;
        }
    }

    fn crumb_text(&self, crumb: &Crumb) -> String {
        let texts = self.texts();
        match &crumb.what {
            Link::Job => {
                match self
                    .store
                    .get(&Slice::Meta)
                    .and_then(|entry| entry.data.as_ref())
                {
                    Some(SliceData::Meta { meta }) if !meta.name.is_empty() => meta.name.clone(),
                    _ => texts.get("panel-inspector-tab-job"),
                }
            }
            Link::Product(name) | Link::Part(name) | Link::Layout(name) => name.clone(),
            Link::Sheet(n) => texts.fmt("panel-inspector-crumb-sheet", &[("n", &n.to_string())]),
            Link::Side(side) => texts.get(match side {
                spork_geom::Side::Front => "panel-inspector-crumb-front",
                spork_geom::Side::Back => "panel-inspector-crumb-back",
            }),
            Link::Slot(n) => texts.fmt("panel-inspector-crumb-slot", &[("n", &n.to_string())]),
            Link::Page(PageLabel::InPart(n)) => {
                texts.fmt("panel-inspector-crumb-page", &[("n", &n.to_string())])
            }
            Link::Page(PageLabel::InPool(n)) => {
                texts.fmt("panel-inspector-crumb-page", &[("n", &format!("({n})"))])
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Bodies
    // -----------------------------------------------------------------------------------------

    fn body(&mut self, ui: &mut Ui, tab: Tab) {
        match tab {
            Tab::Job => self.job(ui),
            Tab::Product => self.product(ui),
            Tab::Part => self.part(ui),
            Tab::Page => self.page(ui),
            Tab::Layout => self.layout(ui),
            Tab::Sheet => self.sheet(ui),
            Tab::Slot => self.slot(ui),
            Tab::Mark => self.mark(ui),
            _ => note(ui, self.env, "panel-inspector-later"),
        }
    }

    fn job_target(&self) -> Option<Target> {
        let entry = self.store.get(&Slice::Meta)?;
        let Some(SliceData::Meta { meta }) = &entry.data else {
            return None;
        };
        let mut json = json!({ "meta": meta });
        // The data source comes with the whole job; without it the field shows none.
        if let Some(SliceData::Job { job }) = self
            .store
            .get(&Slice::Job)
            .and_then(|entry| entry.data.as_ref())
        {
            json["data"] = serde_json::to_value(&job.data).unwrap_or(Value::Null);
        }
        Some(Target {
            path: EntityPath::Job,
            json,
            revision: entry.valid_at,
            at: String::new(),
            mark: None,
        })
    }

    fn product_target(&self, id: ProductId) -> Option<Target> {
        let entry = self.store.get(&Slice::Products)?;
        let product = self.products.iter().find(|p| p.id == id)?;
        Some(Target {
            path: EntityPath::Product { id },
            json: serde_json::to_value(product).ok()?,
            revision: entry.valid_at,
            at: String::new(),
            mark: None,
        })
    }

    fn part_targets(&self) -> Vec<Target> {
        let Some(entry) = self.store.get(&Slice::Products) else {
            return Vec::new();
        };
        self.objects
            .parts
            .iter()
            .filter_map(|&id| {
                let part = self
                    .products
                    .iter()
                    .find_map(|p| p.parts.iter().find(|part| part.id == id))?;
                Some(Target {
                    path: EntityPath::Part { id },
                    json: serde_json::to_value(part).ok()?,
                    revision: entry.valid_at,
                    at: String::new(),
                    mark: None,
                })
            })
            .collect()
    }

    /// The selected pages, from the chunks of the pool that are loaded.
    fn page_targets(&self) -> Vec<Target> {
        let mut found = Vec::new();
        let mut start = 0;
        while let Some(entry) = self.store.get(&Slice::Pages { start, count: POOL }) {
            let Some(SliceData::Pages { total, pages, .. }) = &entry.data else {
                break;
            };
            for page in pages {
                if self.objects.pages.contains(&page.id)
                    && let Ok(json) = serde_json::to_value(page)
                {
                    found.push(Target {
                        path: EntityPath::Page { id: page.id },
                        json,
                        revision: entry.valid_at,
                        at: String::new(),
                        mark: None,
                    });
                }
            }
            start += POOL;
            if start >= *total {
                break;
            }
        }
        found
    }

    /// The layout the active sheet belongs to, with its sheet settings.
    fn layout_target(&self, id: LayoutId) -> Option<Target> {
        let entry = self.store.get(&Slice::Layout { id })?;
        let layout = layout_of(self.store, id)?;
        Some(Target {
            path: EntityPath::Layout { id },
            json: serde_json::to_value(layout).ok()?,
            revision: entry.valid_at,
            at: String::new(),
            mark: None,
        })
    }

    /// The layout the panel shows: the active one.
    fn layout(&mut self, ui: &mut Ui) {
        let Some(target) = self
            .objects
            .layout
            .and_then(|layout| self.layout_target(layout))
        else {
            note(ui, self.env, "panel-inspector-loading");
            return;
        };
        self.findings_block(ui, &[(Entity::Layout, vec![&target])]);
        self.sections(
            ui,
            Tab::Layout,
            Entity::Layout,
            &[&target],
            &[
                "general",
                "signature",
                "cell",
                "grid",
                "cutstack",
                "nup",
                "gang",
                "manual",
                "gutters",
                "alignment",
                "creep",
            ],
        );
    }

    fn sheet(&mut self, ui: &mut Ui) {
        let Some(target) = self
            .objects
            .sheet
            .and_then(|(layout, _)| self.layout_target(layout))
        else {
            note(ui, self.env, "panel-inspector-loading");
            return;
        };
        self.findings_block(ui, &[(Entity::Sheet, vec![&target])]);
        self.sections(
            ui,
            Tab::Sheet,
            Entity::Sheet,
            &[&target],
            &["press", "paper", "sheet"],
        );
    }

    /// The selected slots: those of a free montage with their slot definition, the others with
    /// the manual change they have (none yet: the neutral one).
    fn slot_targets(&self) -> Option<SlotTargets> {
        let mut manual = Vec::new();
        let mut other = Vec::new();
        let mut frames = Vec::new();
        for (&(layout, _, key), frame) in self.objects.slots.iter().zip(&self.draw.slot_frames) {
            let base = self.layout_target(layout)?;
            let is_manual =
                base.json.pointer("/generator/kind").and_then(Value::as_str) == Some("manual");
            if is_manual {
                let at = format!("/generator/slots/{}", key.index);
                if let Some(slot) = base.json.pointer(&at) {
                    frames.push(*frame);
                    manual.push(Target {
                        path: base.path.clone(),
                        json: slot.clone(),
                        revision: base.revision,
                        at,
                        mark: None,
                    });
                }
            } else {
                let key_json = serde_json::to_value(key).ok()?;
                let mut own = base
                    .json
                    .get("overrides")
                    .and_then(Value::as_array)
                    .and_then(|list| list.iter().find(|o| o.get("slot") == Some(&key_json)))
                    .cloned()
                    .unwrap_or_else(|| {
                        json!({ "slot": key_json, "offset": { "x": "0mm", "y": "0mm" }, "hidden": false })
                    });
                if own.get("rotation").is_none() {
                    own["rotation"] = Value::Null;
                }
                other.push(Target {
                    path: base.path.clone(),
                    json: json!({ "override": own }),
                    revision: base.revision,
                    at: String::new(),
                    mark: None,
                });
            }
        }
        Some((manual, frames, other))
    }

    fn slot(&mut self, ui: &mut Ui) {
        let Some((manual, frames, other)) = self.slot_targets() else {
            note(ui, self.env, "panel-inspector-loading");
            return;
        };
        self.slot_info(ui);
        if !manual.is_empty() {
            let refs: Vec<&Target> = manual.iter().collect();
            // The position fields go by the targets, which leave out slots of other generators.
            let all = std::mem::replace(&mut self.draw.slot_frames, frames);
            self.sections(ui, Tab::Slot, Entity::Slot, &refs, &["manual"]);
            self.draw.slot_frames = all;
        }
        if !other.is_empty() {
            let refs: Vec<&Target> = other.iter().collect();
            self.sections(ui, Tab::Slot, Entity::Override, &refs, &["override"]);
            self.clear_override(ui, &other);
        }
        let texts = self.env.texts;
        let t = self.env.t;
        ui.add_space(space::S2);
        ui.label(
            RichText::new(texts.get("panel-inspector-slot-page-note")).color(t.text_secondary),
        );
        // The selection holds the slot, not the page in it: the link selects the page the engine
        // placed there, and the selection takes the panel to the Page tab.
        if let Some(page) = self
            .placement()
            .and_then(|placement| placement.logical_page)
            && ui
                .link(texts.get("panel-inspector-slot-open-page"))
                .clicked()
        {
            self.out.push(Out::Request(Box::new(Request::UpdateView {
                doc: self.doc,
                change: ViewChange::Select {
                    items: vec![SelectionItem::Page { id: page }],
                    mode: SelectMode::Replace,
                },
            })));
        }
    }

    /// What the engine placed in the first selected slot.
    fn placement(&self) -> Option<&'a spork_model::imposed::Placement> {
        let &(.., key) = self.objects.slots.first()?;
        let imposed = imposed_of(self.store, &self.objects)?;
        imposed
            .front
            .placements
            .iter()
            .chain(imposed.back.iter().flat_map(|back| back.placements.iter()))
            .find(|placement| placement.slot == key)
    }

    /// "Content" and "Position" of the first selected slot, from the placement the engine made.
    fn slot_info(&mut self, ui: &mut Ui) {
        let Some(placement) = self.placement() else {
            return;
        };
        let texts = self.env.texts;
        let unit = frame::display_unit(&self.env.state.settings);
        let style = frame::decimal_style(texts);
        let at = |pt: f64| frame::length_text(pt, unit, style);
        let content = match (placement.folio, placement.source) {
            (Some(folio), Some(source)) => texts.fmt(
                "panel-inspector-slot-content",
                &[
                    ("folio", &folio.to_string()),
                    ("page", &(source.page_index + 1).to_string()),
                ],
            ),
            (Some(folio), None) => texts.fmt(
                "panel-inspector-slot-content-blank",
                &[("folio", &folio.to_string())],
            ),
            _ => texts.get("panel-inspector-slot-empty"),
        };
        let rect = placement.trim_rect;
        let Some(Some(frame)) = self.draw.slot_frames.first() else {
            return;
        };
        let ruler = frame.ruler;
        let corner = ruler.position(rect);
        let position = texts.fmt(
            "panel-inspector-slot-position",
            &[
                ("x", &at(corner.x)),
                ("y", &at(corner.y)),
                ("w", &at(rect.x1 - rect.x0)),
                ("h", &at(rect.y1 - rect.y0)),
            ],
        );
        let t = self.env.t;
        for (key, text) in [
            ("panel-inspector-slot-content-title", content),
            ("panel-inspector-slot-position-title", position),
        ] {
            ui.horizontal(|ui| {
                ui.label(RichText::new(texts.get(key)).color(t.text_secondary));
                ui.label(text);
            });
        }
    }

    /// The button that takes the manual change of the selected slots away.
    fn clear_override(&mut self, ui: &mut Ui, targets: &[Target]) {
        let present: Vec<(LayoutId, spork_model::layout::SlotKey, u64)> = targets
            .iter()
            .filter_map(|target| {
                let EntityPath::Layout { id } = target.path else {
                    return None;
                };
                let key: spork_model::layout::SlotKey =
                    serde_json::from_value(target.json.pointer("/override/slot")?.clone()).ok()?;
                let listed = self
                    .store
                    .get(&Slice::Layout { id })
                    .and_then(|_| layout_of(self.store, id))
                    .is_some_and(|layout| layout.overrides.iter().any(|o| o.slot == key));
                listed.then_some((id, key, target.revision))
            })
            .collect();
        if present.is_empty() || self.draw.read_only {
            return;
        }
        if ui
            .button(self.env.texts.get("panel-inspector-slot-clear-override"))
            .clicked()
        {
            let requests: Vec<Request> = present
                .iter()
                .enumerate()
                .map(|(at, &(layout, slot, revision))| Request::Dispatch {
                    doc: self.doc,
                    command: Command::ClearSlotOverride { layout, slot },
                    if_revision: (present.len() == 1 || at == 0).then_some(revision),
                })
                .collect();
            if let [only] = requests.as_slice() {
                self.out.push(Out::Tracked(Box::new(Tracked {
                    request: only.clone(),
                    refusals: self.local.refusals.clone(),
                })));
            } else {
                let mut chain = vec![Request::BeginTx {
                    doc: self.doc,
                    label: Some(HistoryLabel::new("history-clear-slot-override")),
                    if_revision: Some(present[0].2),
                }];
                chain.extend(requests);
                chain.push(Request::CommitTx { doc: self.doc });
                self.out.push(Out::Chain(chain));
            }
        }
    }

    fn page(&mut self, ui: &mut Ui) {
        let targets = self.page_targets();
        // A change reaches the selected pages that are loaded: it waits for the others, so that
        // it cannot apply to part of the selection.
        let waiting = targets.len() < self.objects.pages.len() && !pool_of(self.store).complete();
        if targets.is_empty() || waiting {
            note(ui, self.env, "panel-inspector-loading");
            return;
        }
        let refs: Vec<&Target> = targets.iter().collect();
        self.findings_block(ui, &[(Entity::Page, refs.clone())]);
        self.sections(
            ui,
            Tab::Page,
            Entity::Page,
            &refs,
            &["source", "boxes", "position", "bleed", "output"],
        );
    }

    fn job(&mut self, ui: &mut Ui) {
        let Some(job) = self.job_target() else {
            note(ui, self.env, "panel-inspector-loading");
            return;
        };
        let product = (self.products.len() == 1)
            .then(|| self.products[0].id)
            .and_then(|id| self.product_target(id));
        let mut objects: Vec<(Entity, Vec<&Target>)> = vec![(Entity::Job, vec![&job])];
        if let Some(product) = &product {
            objects.push((Entity::Product, vec![product]));
        }
        self.findings_block(ui, &objects);
        self.sections(ui, Tab::Job, Entity::Job, &[&job], &["meta"]);
        if let Some(product) = &product {
            self.sections(
                ui,
                Tab::Job,
                Entity::Product,
                &[product],
                &["product", "binding"],
            );
        }
        self.parts_list(ui);
        self.layouts_section(ui);
        self.sections(ui, Tab::Job, Entity::Job, &[&job], &["data"]);
    }

    fn product(&mut self, ui: &mut Ui) {
        let Some(product) = self.objects.product.and_then(|id| self.product_target(id)) else {
            return;
        };
        self.findings_block(ui, &[(Entity::Product, vec![&product])]);
        self.sections(
            ui,
            Tab::Product,
            Entity::Product,
            &[&product],
            &["product", "binding"],
        );
    }

    fn part(&mut self, ui: &mut Ui) {
        let targets = self.part_targets();
        if targets.is_empty() {
            return;
        }
        let refs: Vec<&Target> = targets.iter().collect();
        self.findings_block(ui, &[(Entity::Part, refs.clone())]);
        self.sections(ui, Tab::Part, Entity::Part, &refs, &["part", "cover"]);
    }

    // -----------------------------------------------------------------------------------------
    // Findings
    // -----------------------------------------------------------------------------------------

    /// The block at the top of the tab with the findings that belong to no field.
    fn findings_block(&mut self, ui: &mut Ui, objects: &[(Entity, Vec<&Target>)]) {
        let mut rest: Vec<&Issue> = Vec::new();
        for (entity, targets) in objects {
            let pointers = self.shown_pointers(*entity, targets);
            let pointers: Vec<&str> = pointers.iter().map(String::as_str).collect();
            let paths: Vec<&EntityPath> = targets.iter().map(|target| &target.path).collect();
            rest.extend(model::findings_of_all(self.issues, &paths, &pointers).rest);
        }
        if rest.is_empty() {
            return;
        }
        let title = self.texts().get("panel-inspector-findings");
        CollapsingHeader::new(RichText::new(title).strong())
            .id_salt(("inspector-findings", self.doc.0, self.local.tab.id()))
            .default_open(true)
            .show(ui, |ui| {
                for issue in rest {
                    self.finding_line(ui, issue);
                }
            });
    }

    fn finding_line(&self, ui: &mut Ui, issue: &Issue) {
        let message = self.message_of(issue);
        let t = self.env.t;
        let (icon, colour) = match message.level {
            Level::Error => (Icon::Error, t.danger),
            Level::Warning => (Icon::Warning, t.warning),
            Level::Info => (Icon::Info, t.info),
        };
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), Sense::hover());
            icons::paint(ui.painter(), rect, icon, colour);
            let response = ui.label(RichText::new(&message.text).size(size::SM).color(colour));
            response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &message.text));
        });
    }

    fn message_of(&self, issue: &Issue) -> Message {
        Message {
            level: match issue.severity {
                Severity::Error => Level::Error,
                Severity::Warning => Level::Warning,
                Severity::Info => Level::Info,
            },
            text: self.texts().issue(issue),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Sections and fields
    // -----------------------------------------------------------------------------------------

    /// The fields of `entity` that show for every one of `targets`: a field that one of them
    /// cannot take would fail its write after the others took it.
    fn shown<'f>(&self, entity: Entity, targets: &[&Target]) -> Vec<&'f Field> {
        fields::of(entity)
            .iter()
            .filter(|field| {
                targets
                    .iter()
                    .all(|target| fields::is_shown(field, &target.json))
            })
            .collect()
    }

    fn shown_pointers(&self, entity: Entity, targets: &[&Target]) -> Vec<String> {
        self.shown(entity, targets)
            .iter()
            .map(|field| field.pointer.to_owned())
            .collect()
    }

    /// The sections `wanted` of an object, then its "Erweitert" fields.
    fn sections(
        &mut self,
        ui: &mut Ui,
        tab: Tab,
        entity: Entity,
        targets: &[&Target],
        wanted: &[&'static str],
    ) {
        let shown = self.shown(entity, targets);
        let pointers: Vec<&str> = shown.iter().map(|field| field.pointer).collect();
        let issues = self.issues;
        let paths: Vec<&EntityPath> = targets.iter().map(|target| &target.path).collect();
        let found = model::findings_of_all(issues, &paths, &pointers);
        for &section in wanted {
            let plain: Vec<&Field> = shown
                .iter()
                .copied()
                .filter(|field| field.section == section && !field.advanced)
                .collect();
            let advanced: Vec<&Field> = shown
                .iter()
                .copied()
                .filter(|field| field.section == section && field.advanced)
                .collect();
            if plain.is_empty() && advanced.is_empty() {
                continue;
            }
            let title = self.texts().get(&format!(
                "panel-inspector-section-{}-{section}",
                entity.word()
            ));
            let reveal = self.local.reveal_section == Some((tab, section));
            if reveal {
                self.local.reveal_section = None;
            }
            let top = ui.cursor().min;
            CollapsingHeader::new(RichText::new(title).strong())
                .id_salt((
                    "inspector-section",
                    self.doc.0,
                    tab.id(),
                    entity.word(),
                    section,
                ))
                // "Erweitert" of a mark is a section of its own that starts closed (2.3.2).
                .default_open(section != "advanced")
                .open(reveal.then_some(true))
                .show(ui, |ui| {
                    for issue in found
                        .sections
                        .iter()
                        .filter(|(pointer, _)| {
                            plain
                                .iter()
                                .any(|f| f.pointer.starts_with(&format!("{pointer}/")))
                        })
                        .flat_map(|(_, list)| list.iter())
                    {
                        self.finding_line(ui, issue);
                    }
                    for field in &plain {
                        self.field(ui, tab, entity, field, targets, &found);
                    }
                    if entity == Entity::Page && section == "bleed" {
                        frame::command_button(
                            ui,
                            self.env,
                            "pages.bleed.mirror",
                            "panel-inspector-bleed-mirror",
                            self.out,
                        );
                    }
                    if !advanced.is_empty() {
                        let title = self.texts().get("panel-inspector-advanced");
                        CollapsingHeader::new(title)
                            .id_salt((
                                "inspector-advanced",
                                self.doc.0,
                                tab.id(),
                                entity.word(),
                                section,
                            ))
                            .default_open(false)
                            .show(ui, |ui| {
                                for field in &advanced {
                                    self.field(ui, tab, entity, field, targets, &found);
                                }
                            });
                    }
                });
            // After the fields: a focused field wins over its section.
            note_help(ui, top, &format!("section.{}.{section}", entity.word()));
        }
    }

    /// One field: the row, and what the user did in it.
    fn field(
        &mut self,
        ui: &mut Ui,
        tab: Tab,
        entity: Entity,
        field: &Field,
        targets: &[&Target],
        found: &model::Findings<'_>,
    ) {
        let values: Vec<Value> = targets
            .iter()
            .map(|t| {
                t.json
                    .pointer(field.pointer)
                    .cloned()
                    .unwrap_or(Value::Null)
            })
            .collect();
        let mixed = values.windows(2).any(|pair| pair[0] != pair[1]);
        let first = targets[0];
        let source = if targets.len() != 1 {
            Source::None
        } else if entity == Entity::Mark {
            // A field the patch of a library mark changes shows `✎` (2.4.2).
            if first
                .mark
                .as_ref()
                .is_some_and(|info| info.overrides(field.pointer))
            {
                Source::Overridden
            } else {
                Source::None
            }
        } else {
            origin::source(entity, field.pointer, &first.json, self.draw.extra)
        };
        let scope = first.scope();
        let key = PropertyPath {
            target: first.path.clone(),
            pointer: format!("{scope}{}", field.pointer),
        };
        let message = self.local.errors.get(&key).map(Message::error).or_else(|| {
            found
                .fields
                .get(field.pointer)
                .and_then(|list| {
                    list.iter()
                        .max_by_key(|issue| severity_rank(issue.severity))
                })
                .map(|issue| self.message_of(issue))
        });
        let salt = format!("{}-{:?}-{scope}{}", self.doc.0, first.path, field.pointer);
        // A field of one object can be shared as a template parameter (7.5).
        let texts = self.env.texts;
        let parameters = self.env.parameters;
        let shareable = (targets.len() == 1
            && !mixed
            && entity != Entity::Override
            && entity != Entity::Mark
            && templates::kept_in_template(&key))
        .then(|| fields::parameter_kind(&field.kind))
        .flatten();
        let shared = templates::parameter_of(parameters, &key);
        let badge_hint =
            shared.map(|p| texts.fmt("panel-inspector-parameter", &[("name", &p.name)]));
        let badge = shared.map(|p| (p.name.as_str(), badge_hint.as_deref().unwrap_or_default()));
        let share = std::cell::Cell::new(None::<Share>);
        let draw_menu = |ui: &mut Ui| {
            let Some((kind, choices)) = &shareable else {
                return;
            };
            if shared.is_some() {
                if ui.button(texts.get("panel-inspector-unshare")).clicked() {
                    share.set(Some(Share::Leave));
                    ui.close();
                }
                return;
            }
            if ui.button(texts.get("panel-inspector-share")).clicked() {
                share.set(Some(Share::New));
                ui.close();
            }
            for parameter in templates::joinable(parameters, *kind, choices, &key) {
                let text = texts.fmt("panel-inspector-share-to", &[("name", &parameter.name)]);
                if ui.button(text).clicked() {
                    share.set(Some(Share::Join(parameter.name.clone())));
                    ui.close();
                }
            }
        };
        // A margin the layout takes from the binding shows the value of the binding.
        let inherited = match &source {
            Source::FromBinding { value } => serde_json::to_value(value).ok(),
            _ => None,
        };
        let objects: Vec<&Value> = targets.iter().map(|target| &target.json).collect();
        let one = One {
            entity,
            field,
            value: inherited.as_ref().unwrap_or(&values[0]),
            object: &first.json,
            objects: &objects,
            mixed,
            source: &source,
            message: message.as_ref(),
            salt: &salt,
            menu: shareable.is_some().then_some(Menu(&draw_menu)),
            badge,
        };
        let edit = if matches!(field.kind, Kind::Summary) {
            self.data_summary(ui, &first.json);
            None
        } else {
            let top = ui.cursor().min;
            let edit = rows::show(ui, &self.draw, &one);
            note_help(
                ui,
                top,
                &format!("field.{}.{}", entity.word(), field.pointer),
            );
            edit
        };
        let mut edit = edit;
        // A fixed finished size has its two values under the choice.
        if edit.is_none()
            && entity == Entity::Product
            && field.pointer == "/finished_size"
            && let Some(size) = fixed_size(&values[0])
        {
            edit = rows::finished_size(ui, &self.draw, &format!("{salt}-size"), size);
        }
        // The choices of a page have their own values under them.
        if edit.is_none() && matches!(entity, Entity::Page | Entity::Sheet) {
            edit = rows::extras(ui, &self.draw, &one);
        }
        let _ = tab;
        if let (Some(ask), Some((kind, choices))) = (share.take(), shareable) {
            let mut next = parameters.to_vec();
            match ask {
                Share::New => {
                    let label = texts.get(&field.label_key(entity));
                    let parameter = templates::share(
                        &next,
                        templates::Shared {
                            path: key.clone(),
                            label,
                            kind,
                            value: values[0].clone(),
                            choices,
                        },
                    );
                    next.push(parameter);
                }
                Share::Join(name) => {
                    templates::join(&mut next, &name, &key);
                }
                Share::Leave => templates::unshare(&mut next, &key),
            }
            self.out.push(Out::Parameters(self.doc, next));
        }
        if let Some(edit) = edit {
            self.apply(entity, field, targets, &key, edit);
        }
    }

    /// The summary of the data source: the file and how it is read; "Open" shows the panel.
    fn data_summary(&mut self, ui: &mut Ui, json: &Value) {
        let texts = self.env.texts;
        let t = self.env.t;
        let file = json
            .get("data")
            .and_then(|data| data.get("path_abs"))
            .and_then(Value::as_str)
            .map(|path| {
                std::path::Path::new(path)
                    .file_name()
                    .map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned())
            });
        ui.horizontal(|ui| {
            let text = file.unwrap_or_else(|| texts.get("panel-inspector-data-none"));
            ui.label(RichText::new(text).color(t.text_secondary));
            let open = texts.get("panel-inspector-data-open");
            if ui.button(open).clicked() {
                self.out.push(Out::Run(Invocation::with(
                    "window.panel",
                    json!({ "panel": "variable_data" }),
                )));
            }
        });
    }

    // -----------------------------------------------------------------------------------------
    // Writing
    // -----------------------------------------------------------------------------------------

    fn apply(
        &mut self,
        entity: Entity,
        field: &Field,
        targets: &[&Target],
        key: &PropertyPath,
        edit: Edit,
    ) {
        if self.draw.read_only {
            return;
        }
        match edit {
            Edit::Invalid(text) => {
                self.local.errors.insert(key.clone(), text);
            }
            Edit::Set(value) => {
                // Each part gets what is its own: a cover that switches to a spread names the
                // first page of that part, and the first input into a cover that a part has
                // not got writes the whole cover of that part.
                let mut writes = Vec::with_capacity(targets.len());
                for &target in targets {
                    let Some(own) = self.complete(field, target, key, value.clone()) else {
                        return;
                    };
                    let (pointer, own) = Self::cover_written(target, field.pointer, own);
                    writes.push(Write {
                        target,
                        pointer,
                        value: own,
                    });
                }
                self.local.errors.remove(key);
                self.set(entity, field, &writes, &value);
            }
            Edit::Merge { part, base, at } => {
                // Each object gets its own value with the touched keys changed.
                let pointer = at.unwrap_or(field.pointer);
                let writes: Vec<Write<'_>> = targets
                    .iter()
                    .map(|&target| {
                        let mut own = target
                            .json
                            .pointer(pointer)
                            .filter(|own| own.is_object())
                            .cloned()
                            .unwrap_or_else(|| base.clone());
                        if let (Some(own), Some(part)) = (own.as_object_mut(), part.as_object()) {
                            own.extend(part.clone());
                        }
                        Write {
                            target,
                            pointer: pointer.to_owned(),
                            value: own,
                        }
                    })
                    .collect();
                self.local.errors.remove(key);
                self.set(entity, field, &writes, &part);
            }
            Edit::Each(values) => {
                let Some(first) = values.first().cloned() else {
                    return;
                };
                let writes: Vec<Write<'_>> = targets
                    .iter()
                    .zip(values)
                    .map(|(&target, value)| Write {
                        target,
                        pointer: field.pointer.to_owned(),
                        value,
                    })
                    .collect();
                self.local.errors.remove(key);
                self.set(entity, field, &writes, &first);
            }
            Edit::Reset(reset) => {
                self.local.errors.remove(key);
                let writes: Vec<Write<'_>> = targets
                    .iter()
                    .map(|&target| Write {
                        target,
                        pointer: reset.pointer.to_owned(),
                        value: reset.value(),
                    })
                    .collect();
                self.set(entity, field, &writes, &reset.value());
            }
            Edit::Pages(pages) => {
                self.local.errors.remove(key);
                self.pages(targets, &pages);
            }
            Edit::Unpatch => {
                self.local.errors.remove(key);
                self.unpatch(targets, field.pointer);
            }
            Edit::PickFile { pdf } => {
                let marks: Vec<(mark::MarkInfo, u64)> = targets
                    .iter()
                    .filter_map(|t| Some((t.mark.clone()?, t.revision)))
                    .collect();
                if !marks.is_empty() {
                    self.out.push(Out::PickMarkPath(Box::new(PathPick {
                        doc: self.doc,
                        pdf,
                        pointer: field.pointer.to_owned(),
                        marks,
                    })));
                }
            }
        }
    }

    /// The value as it is written to one part: a cover that switches to a spread names the first
    /// page of that part. A part without pages gets the message under the field instead.
    fn complete(
        &mut self,
        field: &Field,
        target: &Target,
        key: &PropertyPath,
        mut value: Value,
    ) -> Option<Value> {
        if matches!(target.path, EntityPath::Part { .. })
            && field.pointer == "/cover/source"
            && value.get("kind").and_then(Value::as_str) == Some("spread")
        {
            let Some(first) = target
                .json
                .get("pages")
                .and_then(|pages| pages.get(0))
                .cloned()
            else {
                let text = self.texts().get("panel-inspector-cover-needs-pages");
                self.local.errors.insert(key.clone(), text);
                return None;
            };
            value["outside"] = first;
        }
        if let EntityPath::Layout { id } = target.path {
            // Another kind of generator starts from the defaults of that kind.
            if field.pointer == "/generator" {
                return layouts::switched_generator(self.store, id, &value);
            }
            Self::complete_layout(field.pointer, &target.json, &mut value);
        }
        Some(value)
    }

    /// What a choice of a layout needs from the layout around it: a hand-made signature plan
    /// starts from the scheme of the layout, and a step of the grid from the slot and the gutters
    /// it replaces.
    fn complete_layout(pointer: &str, layout: &Value, value: &mut Value) {
        let kind = value.get("kind").and_then(Value::as_str);
        match (pointer, kind) {
            ("/generator/signature_plan", Some("manual")) => {
                if let Some(scheme) = layout.pointer("/generator/scheme") {
                    value["schemes"] = json!([scheme]);
                }
            }
            ("/generator/spacing", Some("pitch")) => {
                let length = |pointer: &str| {
                    serde_json::from_value::<Length>(layout.pointer(pointer)?.clone()).ok()
                };
                let (Some(w), Some(h)) = (
                    length("/generator/slot_size/w"),
                    length("/generator/slot_size/h"),
                ) else {
                    return;
                };
                // The grid advances by the pitch, so it starts from the footprint of the slot:
                // turned after a turn by a quarter, and the larger side both ways when the
                // orientation changes (the engine picks it, or the rotations of the rows differ).
                let quarter = |degrees: &Value| {
                    degrees
                        .as_i64()
                        .is_some_and(|d| matches!(d.rem_euclid(360), 90 | 270))
                };
                let (upright, turned) = match layout.pointer("/generator/rotation") {
                    Some(rotation) if rotation["kind"] == "auto_best" => (true, true),
                    Some(rotation) if rotation["kind"] == "per_row" => {
                        let rotations = rotation["rotations"]
                            .as_array()
                            .map_or(&[][..], Vec::as_slice);
                        (
                            rotations.is_empty() || rotations.iter().any(|r| !quarter(r)),
                            rotations.iter().any(quarter),
                        )
                    }
                    Some(rotation) => {
                        let turned = quarter(&rotation["rotation"]);
                        (!turned, turned)
                    }
                    None => (true, false),
                };
                let (w, h) = match (upright, turned) {
                    (true, true) => {
                        let side = if w.to_pt() >= h.to_pt() { w } else { h };
                        (side, side)
                    }
                    (false, true) => (h, w),
                    _ => (w, h),
                };
                // Row heights and column widths replace the size of the cells they list, so the
                // pitch has to clear the largest of them as well.
                let largest = |pointer: &str, default: Length| {
                    layout
                        .pointer(pointer)
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(|item| serde_json::from_value::<Length>(item.clone()).ok())
                        .fold(default, |most, item| {
                            if item.to_pt() > most.to_pt() {
                                item
                            } else {
                                most
                            }
                        })
                };
                let w = largest("/generator/col_widths", w);
                let h = largest("/generator/row_heights", h);
                let gutter = |pointer: &str| length(pointer).unwrap_or_default();
                let x = Length::pt(w.to_pt() + gutter("/generator/spacing/h").to_pt());
                let y = Length::pt(h.to_pt() + gutter("/generator/spacing/v").to_pt());
                if let (Ok(x), Ok(y)) = (serde_json::to_value(x), serde_json::to_value(y)) {
                    value["x"] = x;
                    value["y"] = y;
                }
            }
            _ => {}
        }
    }

    /// The first input into a cover that has none writes the whole cover.
    fn cover_written(target: &Target, pointer: &str, value: Value) -> (String, Value) {
        let has_cover = target.json.get("cover").is_some_and(|c| !c.is_null());
        if pointer.starts_with("/cover/") && !has_cover {
            let mut cover = json!({ "source": { "kind": "single_pages" } });
            if let Some(slot) = cover.pointer_mut(&pointer["/cover".len()..]) {
                *slot = value;
            } else if let Some(rest) = pointer.strip_prefix("/cover/") {
                cover[rest] = value;
            }
            ("/cover".to_owned(), cover)
        } else {
            (pointer.to_owned(), value)
        }
    }

    /// Writes one value to each of the objects: one request for one object, a transaction of
    /// them for several. `shown` is the value of the field, for the label in the history.
    fn set(&mut self, entity: Entity, field: &Field, writes: &[Write<'_>], shown: &Value) {
        if entity == Entity::Mark {
            self.set_mark(writes);
            return;
        }
        let requests: Vec<Request> = writes
            .iter()
            .enumerate()
            .filter_map(|(at, write)| {
                Some(Request::Dispatch {
                    doc: self.doc,
                    command: command_of(entity, write)?,
                    // Inside a transaction the revision moves with every command.
                    if_revision: (writes.len() == 1 || at == 0).then_some(write.target.revision),
                })
            })
            .collect();
        if requests.is_empty() {
            return;
        }
        if let [only] = requests.as_slice() {
            self.out.push(Out::Tracked(Box::new(Tracked {
                request: only.clone(),
                refusals: self.local.refusals.clone(),
            })));
            return;
        }
        if requests.len() < writes.len() {
            return;
        }
        let name = self.texts().get(&field.label_key(entity));
        let label = HistoryLabel::new("history-set-property")
            .arg("field", &name)
            .arg("value", value_text(shown));
        let mut chain = vec![Request::BeginTx {
            doc: self.doc,
            label: Some(label),
            if_revision: Some(writes[0].target.revision),
        }];
        chain.extend(requests.into_iter().map(|mut request| {
            if let Request::Dispatch { if_revision, .. } = &mut request {
                *if_revision = None;
            }
            request
        }));
        chain.push(Request::CommitTx { doc: self.doc });
        self.out.push(Out::Chain(chain));
    }

    // -----------------------------------------------------------------------------------------
    // Marks
    // -----------------------------------------------------------------------------------------

    /// The selected marks: each with its effective definition. A mark of the library that is not
    /// loaded yet is asked for; one the library does not have is listed apart.
    fn mark_targets(&mut self) -> MarkTargets {
        let mut found = MarkTargets::default();
        let job = job_of(self.store);
        for &(layout, id) in &self.objects.marks {
            let Some(entry) = self.store.get(&Slice::Layout { id: layout }) else {
                found.loading = true;
                continue;
            };
            let Some(spork_model::Layout {
                marks,
                variable_data,
                generator,
                ..
            }) = layout_of(self.store, layout)
            else {
                found.loading = true;
                continue;
            };
            let Some(inst) = marks.iter().find(|m| m.id == id) else {
                continue;
            };
            let base = match &inst.def {
                MarkDefRef::Inline { def } => Some((**def).clone()),
                MarkDefRef::Library { id: asset } => {
                    // The job may hold its own copy of the definition: until the job is read,
                    // the library's cannot stand in for it.
                    let Some(job) = job else {
                        found.loading = true;
                        continue;
                    };
                    if let Some(copy) = job.overrides.mark_defs.get(asset) {
                        Some(copy.clone())
                    } else {
                        let reference = AssetRef::new(AssetKind::MarkDef, asset.clone());
                        match self.env.state.asset(&reference) {
                            None => {
                                self.out.push(Out::Library(LibraryOp::Load(reference)));
                                found.loading = true;
                                continue;
                            }
                            Some(Some((spork_model::Asset::MarkDef(def), _))) => {
                                Some((**def).clone())
                            }
                            Some(_) => None,
                        }
                    }
                }
            };
            let pieces = *variable_data
                || matches!(generator, spork_model::layout::Generator::CutStack { items_per_slot, .. } if *items_per_slot > 1);
            let Some(base) = base else {
                found
                    .missing
                    .push((layout, inst.clone(), entry.valid_at, pieces));
                continue;
            };
            let def = effective_def(&base, &inst.overrides);
            let def_json = serde_json::to_value(&def).unwrap_or(Value::Null);
            let origin = match &inst.def {
                MarkDefRef::Library { id } => self
                    .texts()
                    .fmt("inspector-mark-library", &[("id", id.as_str())]),
                MarkDefRef::Inline { .. } => self.texts().get("inspector-mark-inline"),
            };
            let mut json = mark::view(inst, &def_json, &origin);
            json["instance"]["pieces"] = json!(pieces);
            found.ready.push(Target {
                path: EntityPath::Mark { layout, id },
                json,
                revision: entry.valid_at,
                at: String::new(),
                mark: Some(mark::MarkInfo::of(
                    layout,
                    inst,
                    def_json,
                    serde_json::to_value(&base).unwrap_or(Value::Null),
                )),
            });
        }
        found
    }

    fn mark(&mut self, ui: &mut Ui) {
        let found = self.mark_targets();
        if !found.missing.is_empty() {
            self.missing_marks(ui, &found.missing);
        }
        // A change goes to every selected mark: while the definition of one is still loading,
        // the fields wait for it.
        if found.loading || found.ready.is_empty() {
            if found.loading || found.missing.is_empty() {
                note(ui, self.env, "panel-inspector-loading");
            }
            return;
        }
        let refs: Vec<&Target> = found.ready.iter().collect();
        self.findings_block(ui, &[(Entity::Mark, refs.clone())]);
        self.sections(
            ui,
            Tab::Mark,
            Entity::Mark,
            &refs,
            &[
                "head",
                "place",
                "content",
                "color",
                "visibility",
                "advanced",
            ],
        );
        if refs.len() == 1 {
            self.mark_preview(ui, refs[0]);
        }
    }

    /// A mark whose definition the library does not have: only the fields of the instance and
    /// "Marke entfernen" (2.5).
    fn missing_marks(&mut self, ui: &mut Ui, missing: &[(LayoutId, MarkInstance, u64, bool)]) {
        let texts = self.env.texts;
        for (layout, inst, revision, pieces) in missing {
            let id = match &inst.def {
                MarkDefRef::Library { id } => id.as_str().to_owned(),
                MarkDefRef::Inline { .. } => String::new(),
            };
            ui.colored_label(
                self.env.t.warning,
                texts.fmt("panel-marks-missing", &[("id", &id)]),
            );
            let json = json!({
                "instance": {
                    "enabled": inst.enabled,
                    "piece": inst.piece,
                    "def": texts.fmt("inspector-mark-library", &[("id", &id)]),
                    "pieces": pieces,
                }
            });
            let target = Target {
                path: EntityPath::Mark {
                    layout: *layout,
                    id: inst.id,
                },
                json,
                revision: *revision,
                at: String::new(),
                mark: Some(mark::MarkInfo::of(*layout, inst, Value::Null, Value::Null)),
            };
            let found = model::Findings::default();
            for field in fields::of(Entity::Mark)
                .iter()
                .filter(|f| f.pointer.starts_with(mark::INSTANCE))
                .filter(|f| fields::is_shown(f, &target.json))
            {
                self.field(ui, Tab::Mark, Entity::Mark, field, &[&target], &found);
            }
            if !self.draw.read_only && ui.button(texts.get("inspector-mark-remove")).clicked() {
                self.out
                    .push(Out::Chain(crate::panels::marks::model::delete(
                        self.doc,
                        *layout,
                        &[inst.id],
                        *revision,
                    )));
            }
            ui.separator();
        }
    }

    /// Under the content of a text, a barcode or a numbering: what the first placement on the
    /// active sheet shows (from the sheet; the app does not evaluate), and the first three
    /// numbers of a numbering (2.3.3, 2.3.4).
    fn mark_preview(&mut self, ui: &mut Ui, target: &Target) {
        let texts = self.env.texts;
        let kind = target.json.pointer("/kind/kind").and_then(Value::as_str);
        let EntityPath::Mark { layout, id } = target.path else {
            return;
        };
        let text = match kind {
            Some("numbering") => Some(numbers_preview(&target.json["kind"])),
            Some("text" | "barcode") => self.objects.sheet.and_then(|(sheet_layout, index)| {
                let entry = self.store.get(&Slice::Sheet {
                    layout: sheet_layout,
                    index,
                })?;
                let SliceData::Sheet { sheet, .. } = entry.data.as_ref()? else {
                    return None;
                };
                first_text(sheet, layout, id)
            }),
            _ => None,
        };
        let Some(text) = text else {
            return;
        };
        ui.add_space(space::S2);
        ui.label(
            RichText::new(texts.fmt("inspector-mark-preview", &[("text", &text)]))
                .color(self.env.t.text_secondary),
        );
    }

    /// Writes the change of each mark: its own pointers, or the whole patch of a mark of the
    /// library; several commands go as one step `history-edit-mark` (2.4.2). A change of the
    /// instance alone (on, piece) is a plain step.
    fn set_mark(&mut self, writes: &[Write<'_>]) {
        let mut commands = Vec::new();
        let mut instance_only = true;
        for write in writes {
            let Some(info) = &write.target.mark else {
                continue;
            };
            instance_only &= write.pointer.starts_with(mark::INSTANCE);
            for (pointer, value) in mark::writes(info, &write.pointer, write.value.clone()) {
                commands.push(mark::set(info, pointer, value));
            }
        }
        let Some(first) = writes.first() else {
            return;
        };
        let name = first
            .target
            .json
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        self.send_mark(commands, first.target.revision, instance_only, &name);
    }

    /// `✎`: the field goes out of the patch of each mark.
    fn unpatch(&mut self, targets: &[&Target], pointer: &str) {
        let mut commands = Vec::new();
        for target in targets {
            let Some(info) = &target.mark else {
                continue;
            };
            if info.library.is_none() {
                continue;
            }
            let patch = mark::reset(info, pointer);
            commands.push(mark::set(
                info,
                "/overrides".to_owned(),
                Value::Object(patch),
            ));
        }
        let Some(first) = targets.first() else {
            return;
        };
        let name = first
            .json
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        self.send_mark(commands, first.revision, false, &name);
    }

    fn send_mark(&mut self, commands: Vec<Command>, revision: u64, plain: bool, name: &str) {
        if commands.is_empty() {
            return;
        }
        if plain && commands.len() == 1 {
            let command = commands.into_iter().next().expect("one command");
            self.out.push(Out::Tracked(Box::new(Tracked {
                request: Request::Dispatch {
                    doc: self.doc,
                    command,
                    if_revision: Some(revision),
                },
                refusals: self.local.refusals.clone(),
            })));
            return;
        }
        let label = HistoryLabel::new("history-edit-mark").arg("name", name);
        self.out
            .push(Out::Chain(mark::chain(self.doc, label, commands, revision)));
    }

    fn pages(&mut self, targets: &[&Target], pages: &[PageId]) {
        let commands: Vec<Request> = targets
            .iter()
            .filter_map(|target| {
                let EntityPath::Part { id } = target.path else {
                    return None;
                };
                Some(Request::Dispatch {
                    doc: self.doc,
                    command: Command::SetPartPages {
                        part: id,
                        pages: pages.to_vec(),
                    },
                    if_revision: (targets.len() == 1).then_some(target.revision),
                })
            })
            .collect();
        if let [only] = commands.as_slice() {
            self.out.push(Out::Tracked(Box::new(Tracked {
                request: only.clone(),
                refusals: self.local.refusals.clone(),
            })));
        } else if !commands.is_empty() {
            let mut chain = vec![Request::BeginTx {
                doc: self.doc,
                label: Some(HistoryLabel::new("history-set-part-pages")),
                if_revision: Some(targets[0].revision),
            }];
            chain.extend(commands);
            chain.push(Request::CommitTx { doc: self.doc });
            self.out.push(Out::Chain(chain));
        }
    }

    // -----------------------------------------------------------------------------------------
    // The parts of the job
    // -----------------------------------------------------------------------------------------

    /// The list of the parts with "+" and "Remove".
    fn parts_list(&mut self, ui: &mut Ui) {
        let texts = self.env.texts;
        let t = self.env.t;
        let title = texts.get("panel-inspector-section-job-parts");
        let read_only = self.draw.read_only;
        CollapsingHeader::new(RichText::new(title).strong())
            .id_salt(("inspector-section", self.doc.0, "job", "parts"))
            .default_open(true)
            .show(ui, |ui| {
                let selected: Vec<PartId> = self.objects.parts.clone();
                for product in self.products {
                    for part in &product.parts {
                        let kind = texts.get(&format!(
                            "field-part-kind-{}",
                            serde_json::to_value(part.kind)
                                .ok()
                                .and_then(|v| v.as_str().map(str::to_owned))
                                .unwrap_or_default()
                        ));
                        let text = texts.fmt(
                            "panel-inspector-part-row",
                            &[
                                ("name", &part.name),
                                ("kind", &kind),
                                ("pages", &part.pages.len().to_string()),
                            ],
                        );
                        ui.horizontal(|ui| {
                            let on = selected.contains(&part.id);
                            let response = ui.selectable_label(on, &text);
                            if response.clicked() {
                                self.out.push(Out::Request(Box::new(Request::UpdateView {
                                    doc: self.doc,
                                    change: ViewChange::Select {
                                        items: vec![SelectionItem::Part { id: part.id }],
                                        mode: SelectMode::Replace,
                                    },
                                })));
                            }
                            let remove =
                                texts.fmt("panel-inspector-part-remove", &[("name", &part.name)]);
                            let button = ui.add_enabled(
                                !read_only,
                                egui::Button::new(RichText::new("✕").color(t.text_secondary)),
                            );
                            button.widget_info(|| {
                                WidgetInfo::labeled(Role::Button, !read_only, &remove)
                            });
                            if button.on_hover_text(&remove).clicked() {
                                self.out.push(Out::Request(Box::new(Request::Dispatch {
                                    doc: self.doc,
                                    command: Command::RemovePart { id: part.id },
                                    if_revision: None,
                                })));
                            }
                        });
                    }
                }
                let add = texts.get("panel-inspector-part-add");
                // The part goes to the product of the selection, or to the only one; a job
                // without a product gets one for it. With several products and none picked
                // there is no way to tell.
                let can_add = !read_only
                    && (self.objects.product.is_some()
                        || (self.products.is_empty() && meta_of(self.store).is_some()));
                let menu = ui.add_enabled_ui(can_add, |ui| {
                    ui.menu_button(add, |ui| {
                        for kind in [
                            PartKind::Cover,
                            PartKind::Body,
                            PartKind::Insert,
                            PartKind::Jacket,
                            PartKind::Flat,
                        ] {
                            let name = texts.get(defaults::part_name_key(kind));
                            if ui.button(name).clicked() {
                                self.add_part(kind);
                                ui.close();
                            }
                        }
                    })
                });
                if !read_only && !can_add {
                    menu.inner
                        .response
                        .on_disabled_hover_text(texts.get("panel-inspector-part-add-pick"));
                }
            });
    }

    /// Adds a part of `kind` (`commands.md` `job.add_part.*`) to the product of the selection,
    /// else to the only one; a job without a product gets one first, in the same step.
    fn add_part(&mut self, kind: PartKind) {
        let name = self.env.texts.get(defaults::part_name_key(kind));
        let part = defaults::part(kind, PartId::from(uuid::Uuid::now_v7()), &name);
        let doc = self.doc;
        let dispatch = |command| Request::Dispatch {
            doc,
            command,
            if_revision: None,
        };
        if let Some(product) = self.objects.product {
            let command = Command::AddPart { product, part };
            self.out.push(Out::Request(Box::new(dispatch(command))));
            return;
        }
        let Some(meta) = meta_of(self.store) else {
            return;
        };
        // The new product is named after the job: only its name is read.
        let mut job = Job::new(JobId(uuid::Uuid::now_v7()));
        job.meta = meta.clone();
        let product = defaults::product(kind, ProductId::from(uuid::Uuid::now_v7()), &job);
        let label = HistoryLabel::new("history-add-part").arg("name", &part.name);
        let part = Command::AddPart {
            product: product.id,
            part,
        };
        self.out.push(Out::Chain(vec![
            Request::BeginTx {
                doc,
                label: Some(label),
                if_revision: None,
            },
            // The product has to be in the job before the part is.
            dispatch(Command::AddProduct { product }),
            dispatch(part),
            Request::CommitTx { doc },
        ]));
    }
}

/// The descriptive data of the job.
/// The marks of the Mark tab: those that can be shown, those whose library mark is gone, and
/// whether one is still on its way.
#[derive(Default)]
struct MarkTargets {
    ready: Vec<Target>,
    missing: Vec<(LayoutId, MarkInstance, u64, bool)>,
    loading: bool,
}

/// The widest number the preview of a numbering pads to.
const PREVIEW_DIGITS: u64 = 32;

/// The first three numbers of a numbering, as the engine writes them (`engine-marken.md` 7.8):
/// start, then by step, up to the end; with the digits, the prefix and the suffix.
fn numbers_preview(kind: &Value) -> String {
    let start = kind.get("start").and_then(Value::as_i64).unwrap_or(1);
    let step = kind.get("step").and_then(Value::as_i64).unwrap_or(1);
    let end = kind.get("end").and_then(Value::as_i64);
    // The width only pads with zeros: beyond the widest number it shows nothing more.
    let digits = kind
        .get("digits")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(PREVIEW_DIGITS) as usize;
    let prefix = kind
        .get("prefix")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let suffix = kind
        .get("suffix")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut out = Vec::new();
    let mut n = start;
    for _ in 0..3 {
        let past = end.is_some_and(|end| if step < 0 { n < end } else { n > end });
        if past {
            break;
        }
        let number = if n < 0 {
            format!("-{:0digits$}", n.unsigned_abs())
        } else {
            format!("{n:0digits$}")
        };
        out.push(format!("{prefix}{number}{suffix}"));
        n = n.saturating_add(step);
    }
    out.join(", ")
}

/// The text of the first placement of the mark on the sheet: the lines of a text, the readable
/// line of a barcode.
fn first_text(
    sheet: &spork_model::imposed::ImposedSheet,
    layout: LayoutId,
    id: MarkId,
) -> Option<String> {
    use spork_model::imposed::{MarkGeom, MarkOrigin};
    let placed = std::iter::once(&sheet.front)
        .chain(sheet.back.as_ref())
        .flat_map(|side| side.marks.iter())
        .find(|m| m.origin == MarkOrigin::Instance { layout, id })?;
    let runs = match &placed.geom {
        MarkGeom::Text { runs, .. } => runs,
        MarkGeom::Barcode { text, .. } => text,
        _ => return None,
    };
    let lines: Vec<&str> = runs.iter().map(|run| run.text.as_str()).collect();
    (!lines.is_empty()).then(|| lines.join(" / "))
}

/// The records the inspector reads the field names of the data source from (the same slice the
/// panel of the data asks for).
const RECORDS: Slice = Slice::Records {
    start: 0,
    count: 20,
};

fn job_of(store: &SliceStore) -> Option<&Job> {
    match store.get(&Slice::Job)?.data.as_ref()? {
        SliceData::Job { job } => Some(job),
        _ => None,
    }
}

/// What the fields of a mark pick from: the variables with the fields of the data source, the
/// parts, the profiles of the cutting systems and the folder of the job file.
fn mark_lists(
    env: &Env<'_>,
    store: &SliceStore,
    products: &[Product],
    doc: DocId,
    out: &mut Vec<Out>,
    lists: &mut Lists,
) {
    let fields: Vec<String> = match store.get(&RECORDS).and_then(|entry| entry.data.as_ref()) {
        Some(SliceData::Records { fields, .. }) => fields.clone(),
        _ => Vec::new(),
    };
    lists.variables = mark::variables(&fields);
    lists.parts = products
        .iter()
        .flat_map(|product| &product.parts)
        .map(|part| (part.id.0.to_string(), part.name.clone()))
        .collect();
    match env.state.assets_of(AssetKind::MarkSet) {
        Some(list) => {
            lists.profiles = list
                .iter()
                .filter(|asset| asset.reference.id.as_str().starts_with("markset.cutter."))
                .map(|asset| AssetItem {
                    id: asset.reference.id.as_str().to_owned(),
                    name: crate::panels::library::model::shown_name(env.texts, asset),
                    favourite: false,
                })
                .collect();
        }
        None => out.push(Out::LoadAssets(AssetKind::MarkSet)),
    }
    lists.job_dir = env
        .state
        .document(doc)
        .and_then(|info| info.path.as_deref())
        .and_then(|path| std::path::Path::new(path).parent())
        .map(|dir| dir.display().to_string());
}

fn meta_of(store: &SliceStore) -> Option<&JobMeta> {
    match store.get(&Slice::Meta)?.data.as_ref()? {
        SliceData::Meta { meta } => Some(meta),
        _ => None,
    }
}

/// The size of a product that has a fixed one.
fn fixed_size(value: &Value) -> Option<Size<Length>> {
    if value.get("kind")?.as_str()? != "fixed" {
        return None;
    }
    serde_json::from_value(value.get("size")?.clone()).ok()
}

fn severity_rank(severity: Severity) -> u8 {
    match severity {
        Severity::Info => 0,
        Severity::Warning => 1,
        Severity::Error => 2,
    }
}

/// A short text of a value for the history text of a change of several objects.
fn value_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod spec_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_huge_digit_count_keeps_the_numbering_preview_short() {
        let kind =
            json!({ "kind": "numbering", "start": 1, "step": 1, "digits": 1_000_000_000u64 });
        let preview = numbers_preview(&kind);
        assert!(preview.len() < 200, "{} characters", preview.len());
        assert!(preview.contains(&format!("{:032}", 1)));
        let short = json!({ "kind": "numbering", "start": 7, "step": 1, "digits": 4 });
        assert!(numbers_preview(&short).contains("0007"));
    }
}
