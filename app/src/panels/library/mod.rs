// SPDX-License-Identifier: GPL-3.0-or-later

//! The Bibliothek panel (`docs/specs/ui/panels-core.md` 7): every asset of the library in one
//! place, by kind; search, layers and favourites; the values of the chosen asset with a picture
//! drawn from them; applying it to the job as one step; duplicating, editing and deleting; the
//! template gallery and the page "Vorlage speichern" (7.4, 7.5). Import and export follow with
//! M11.

pub(crate) mod gallery;
pub mod model;
mod save_page;
pub mod templates;

use egui::{
    Align2, Area, Color32, Frame, Id, Key, Margin, Modifiers, Order, Rect, RichText, Role, Sense,
    Stroke, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use spork_canvas::payload::DragPayload;
use spork_model::library::SheetFormat;
use spork_model::{Asset, AssetId, AssetKind, AssetRef, Generator};
use spork_session::{AssetInfo, DocId, LibraryLayer, SelectionItem, Slice, SliceData};

use self::model::{Field, Filter, LayerFilter, Plan, Target};
use super::frame;
use crate::design::icons::{self, Icon};
use crate::design::tokens::{radius, size, space};
use crate::shell::chrome::{Env, LibraryOp, Out, claim_key};
use crate::shell::confirmations::Question;

/// Height of an entry of the list.
const LINE_H: f32 = 26.0;
/// Below this width the details go under the list instead of beside it (7.3).
const SIDE_BY_SIDE: f32 = 400.0;

/// What waits for the asset to arrive from the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Apply,
    Duplicate,
    Edit,
    /// Copy a team asset into the user's library and edit it there.
    CopyMine,
}

/// Why the last save of the editor could not be done as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Conflict {
    /// Someone else changed the file (`changed-on-disk`).
    Changed,
    /// The folder may not be written (`read-only`).
    ReadOnly,
}

/// A value in the editor as it is typed.
#[derive(Clone, Debug, PartialEq)]
enum Draft {
    Text(String),
    Number(String),
    Switch(bool),
    Fixed(String),
}

/// The editor of an asset of a writable layer (7.6).
#[derive(Clone, Debug)]
struct Editor {
    /// The asset as it was read.
    base: Asset,
    /// The layer it is saved into.
    layer: LibraryLayer,
    /// The team folder of `layer`, taken when the editor is first shown: team layers are
    /// numbered by their place in the settings, so the editor follows its folder when the list
    /// is reordered and stops saving when the folder is removed.
    team_path: Option<String>,
    /// The team folder of the editor is no longer in the settings.
    folder_gone: bool,
    /// The fields as they are typed.
    drafts: Vec<(String, Draft)>,
    /// Why the last save was refused.
    error: Option<String>,
    /// The save on its way: the editor stays until the session saved the asset.
    saving: Option<u64>,
    /// The bar with the ways out of a refused save.
    conflict: Option<Conflict>,
    /// The asset the save on its way creates beside the edited one, and whether the editor goes
    /// on with it.
    copy: Option<(AssetInfo, Box<Asset>, bool)>,
}

/// What the body of the panel shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    /// The assets of the tab `tab`.
    Assets,
    /// The template gallery (tab Vorlagen).
    Gallery,
    /// The page "Vorlage speichern" for a document.
    Save(DocId),
}

/// What the panel keeps between frames.
#[derive(Clone, Debug)]
struct Local {
    /// What the body shows.
    page: Page,
    /// The tab of assets that is shown.
    tab: AssetKind,
    /// What the head narrows the list to.
    filter: Filter,
    /// The chosen entry.
    chosen: Option<AssetInfo>,
    /// The entry that has the keyboard.
    current: usize,
    /// The keyboard goes to `current` as soon as it is drawn.
    focus: bool,
    /// The list scrolls so that `current` is shown (the keyboard moved to it).
    reveal: bool,
    /// Where the list was scrolled to and how high it was in the last frame.
    scroll: (f32, f32),
    /// The search field takes the keyboard in the next frame (`Ctrl+F`).
    focus_search: bool,
    /// An action that waits for the asset, with the document that was active when it started.
    pending: Option<(Action, AssetInfo, Option<DocId>)>,
    /// A note about the last action ("Hier nicht anwendbar").
    note: Option<String>,
    /// The editor, when it is open.
    editor: Option<Editor>,
    /// The entry whose deletion is asked for; the question is modal (7.6).
    confirm: Option<AssetInfo>,
    /// The question appeared in this frame: its first button takes the keyboard.
    confirm_fresh: bool,
    /// "Don't ask again" is ticked in the open question.
    confirm_dont_ask: bool,
    /// The number of the last save of the editor.
    ticket: u64,
    /// "Reload and discard my change" is asked for; the question is modal.
    confirm_reload: bool,
}

impl Default for Local {
    fn default() -> Self {
        Self {
            page: Page::Assets,
            tab: AssetKind::Press,
            filter: Filter::default(),
            chosen: None,
            current: 0,
            focus: false,
            reveal: false,
            scroll: (0.0, 0.0),
            focus_search: false,
            pending: None,
            note: None,
            editor: None,
            confirm: None,
            confirm_fresh: false,
            confirm_dont_ask: false,
            ticket: 0,
            confirm_reload: false,
        }
    }
}

fn local_id() -> Id {
    Id::unique("library-panel")
}

/// Shows the template gallery the next time the panel is drawn: for a new job, or with `apply`
/// to apply a template to the active one (`file.new_from_template`, `job.apply_template`).
pub fn show_gallery(ctx: &egui::Context, apply: bool) {
    let mut local: Local = ctx.data(|d| d.get_temp(local_id())).unwrap_or_default();
    local.page = Page::Gallery;
    ctx.data_mut(|d| d.insert_temp(local_id(), local));
    gallery::set_mode(ctx, apply);
}

/// [`show_gallery`] for a new job with the template `id` chosen, as soon as the library has it.
pub fn show_template(ctx: &egui::Context, id: &AssetId) {
    show_gallery(ctx, false);
    gallery::preselect(ctx, id);
}

/// Shows the list of one kind of assets the next time the panel is drawn (`marks.library`).
pub fn show_kind(ctx: &egui::Context, kind: AssetKind) {
    let mut local: Local = ctx.data(|d| d.get_temp(local_id())).unwrap_or_default();
    local.page = Page::Assets;
    local.tab = kind;
    ctx.data_mut(|d| d.insert_temp(local_id(), local));
}

/// Shows the page "Vorlage speichern" for `doc` the next time the panel is drawn
/// (`file.save_as_template`).
pub fn show_save_page(ctx: &egui::Context, doc: DocId) {
    let mut local: Local = ctx.data(|d| d.get_temp(local_id())).unwrap_or_default();
    local.page = Page::Save(doc);
    ctx.data_mut(|d| d.insert_temp(local_id(), local));
    save_page::open(ctx, doc);
}

/// The name of a layer, with the number of a team folder.
fn layer_text(env: &Env<'_>, layer: LibraryLayer) -> String {
    match layer {
        LibraryLayer::Team(n) => env
            .texts
            .fmt(model::layer_key(layer), &[("n", &(n + 1).to_string())]),
        other => env.texts.get(model::layer_key(other)),
    }
}

/// The picture of a kind in the list.
fn kind_icon(kind: AssetKind) -> Icon {
    match kind {
        AssetKind::Press => Icon::Hexagon,
        AssetKind::Paper => Icon::Text,
        AssetKind::SheetFormat => Icon::Transform,
        AssetKind::FoldScheme => Icon::Guide,
        AssetKind::MarkDef | AssetKind::MarkSet => Icon::Mark,
        AssetKind::OutputProfile => Icon::Check,
    }
}

/// A short note in the middle of the panel.
fn note(ui: &mut Ui, env: &Env<'_>, text: &str) {
    ui.add_space(space::S3);
    ui.vertical_centered(|ui| {
        ui.colored_label(env.t.text_secondary, text);
    });
}

/// The panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let ctx = ui.ctx().clone();
    let mut local: Local = ctx.data(|d| d.get_temp(local_id())).unwrap_or_default();
    // The start workspace shows the templates only (`panels-core.md` 12.1); the tabs the panel
    // keeps for the other workspaces stay as they are. A page asked for by a command (save as
    // template) still opens.
    if env.workspace == crate::workspaces::START && !matches!(local.page, Page::Save(_)) {
        gallery::show(ui, env, out);
        return;
    }
    if local.page != Page::Assets {
        head(ui, env, &mut local);
        ui.separator();
        match local.page {
            Page::Gallery => gallery::show(ui, env, out),
            Page::Save(doc) => {
                if !save_page::show(ui, env, doc, out) {
                    local.page = Page::Gallery;
                }
            }
            Page::Assets => {}
        }
        ctx.data_mut(|d| d.insert_temp(local_id(), local));
        return;
    }
    let items = env.state.assets_of(local.tab).map(<[AssetInfo]>::to_vec);
    if items.is_none() {
        out.push(Out::LoadAssets(local.tab));
    }
    // The job slices the application reads.
    if let Some(doc) = env.active {
        let mut slices = vec![Slice::Products];
        if let Some(layout) = env.state.view(doc).and_then(|v| v.active_layout) {
            slices.push(Slice::Layout { id: layout });
        }
        if local.tab == AssetKind::MarkSet {
            slices.push(Slice::Job);
        }
        frame::want(&ctx, doc, slices);
    }

    head(ui, env, &mut local);
    ui.separator();

    let items = items.unwrap_or_default();
    let favourites = env.state.settings.favorite_assets.clone();
    let shown: Vec<AssetInfo> = model::entries(&items, &favourites, &local.filter, env.texts)
        .into_iter()
        .cloned()
        .collect();
    if local
        .chosen
        .as_ref()
        .is_some_and(|c| c.reference.kind != local.tab)
    {
        local.chosen = None;
    }
    // An action that waits for its asset belongs to its tab: another tab drops it (a copy would
    // take its id from the entries of the other kind).
    if local
        .pending
        .as_ref()
        .is_some_and(|(_, item, _)| item.reference.kind != local.tab)
    {
        local.pending = None;
    }
    // An application belongs to the document it was asked for in: another active document drops
    // it, so the asset never lands in a job that was not chosen.
    if local
        .pending
        .as_ref()
        .is_some_and(|(action, _, doc)| *action == Action::Apply && *doc != env.active)
    {
        local.pending = None;
    }
    if let Some(chosen) = &local.chosen {
        out.push(Out::Library(LibraryOp::Load(chosen.reference.clone())));
    }
    if let Some((_, item, _)) = &local.pending {
        out.push(Out::Library(LibraryOp::Load(item.reference.clone())));
    }
    // The open editor watches its asset: another member of the team may change it.
    if let Some(editor) = &local.editor {
        out.push(Out::Library(LibraryOp::Load(editor.base.asset_ref())));
    }
    follow_pending(env, &mut local, out);

    let wide = ui.available_width() >= SIDE_BY_SIDE;
    let loaded = env.state.assets_of(local.tab).is_some();
    if wide {
        ui.columns(2, |cols| {
            list(
                &mut cols[0],
                env,
                loaded,
                &shown,
                &favourites,
                &mut local,
                out,
            );
            details(&mut cols[1], env, &mut local, out);
        });
    } else {
        let height = (ui.available_height() * 0.5).max(LINE_H * 4.0);
        ui.allocate_ui(vec2(ui.available_width(), height), |ui| {
            list(ui, env, loaded, &shown, &favourites, &mut local, out);
        });
        ui.separator();
        details(ui, env, &mut local, out);
    }
    if local.confirm.is_some() {
        confirm(&ctx, env, &items, &mut local, out);
    }
    if local.confirm_reload {
        confirm_reload(&ctx, env, &mut local, out);
    }
    ctx.data_mut(|d| d.insert_temp(local_id(), local));
}

/// The tabs and the row of search, layer, favourites and import.
fn head(ui: &mut Ui, env: &Env<'_>, local: &mut Local) {
    let texts = env.texts;
    ui.horizontal_wrapped(|ui| {
        for tab in model::TABS {
            let title = texts.get(model::tab_key(tab));
            let selected = match tab {
                None => local.page != Page::Assets,
                Some(kind) => local.page == Page::Assets && local.tab == kind,
            };
            let response = ui.add(egui::Button::selectable(selected, &title));
            response.widget_info(|| WidgetInfo::labeled(Role::Tab, true, &title));
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_selected(selected));
            if !response.clicked() || selected {
                continue;
            }
            let Some(kind) = tab else {
                local.page = Page::Gallery;
                continue;
            };
            local.page = Page::Assets;
            local.tab = kind;
            local.chosen = None;
            local.current = 0;
            local.note = None;
            local.editor = None;
        }
    });
    // Search, layers and favourites narrow the lists of assets.
    if local.page != Page::Assets {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        let search = ui.add(
            egui::TextEdit::singleline(&mut local.filter.query)
                .hint_text(texts.get("panel-library-search"))
                .desired_width(160.0),
        );
        if local.focus_search {
            search.request_focus();
            local.focus_search = false;
        }
        let layer_label = texts.get("panel-library-layer");
        egui::ComboBox::new("library-layer", &layer_label)
            .selected_text(texts.get(local.filter.layer.key()))
            .show_ui(ui, |ui| {
                for choice in LayerFilter::ALL {
                    ui.selectable_value(&mut local.filter.layer, choice, texts.get(choice.key()));
                }
            });
        ui.checkbox(
            &mut local.filter.favourites,
            texts.get("panel-library-favourites"),
        );
        // Import is L7 (`files.md` A5), M11.
        ui.add_enabled(false, egui::Button::new(texts.get("panel-library-import")))
            .on_disabled_hover_text(texts.get("cmd-why-not-yet"));
    });
}

/// What an entry asks for in this frame.
#[derive(Default)]
struct Asks {
    /// The keyboard moves to this entry.
    moved: Option<usize>,
    /// The entry is chosen.
    choose: bool,
    /// One of the actions.
    action: Option<Action>,
    /// The deletion is asked for.
    delete: bool,
    /// The star was clicked.
    favourite: bool,
}

/// The list of entries.
#[allow(clippy::too_many_arguments)]
fn list(
    ui: &mut Ui,
    env: &Env<'_>,
    loaded: bool,
    shown: &[AssetInfo],
    favourites: &[AssetRef],
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    if !loaded {
        note(ui, env, &env.texts.get("panel-library-loading"));
        return;
    }
    if shown.is_empty() {
        let query = local.filter.query.trim();
        let text = if query.is_empty() {
            env.texts.get("panel-library-empty")
        } else {
            env.texts.fmt("panel-library-no-match", &[("query", query)])
        };
        note(ui, env, &text);
        return;
    }
    local.current = local.current.min(shown.len() - 1);
    let mut asks: Option<(usize, Asks)> = None;
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("library-list", local.tab as u8))
        .auto_shrink([false, false]);
    if local.reveal {
        // The rows outside the view are not drawn: scroll the one the keyboard moved to into it.
        let step = LINE_H + ui.spacing().item_spacing.y;
        let (offset, height) = local.scroll;
        let top = local.current as f32 * step;
        if top < offset {
            area = area.vertical_scroll_offset(top);
        } else if top + LINE_H > offset + height {
            area = area.vertical_scroll_offset(top + LINE_H - height);
        }
        local.reveal = false;
    }
    let mut drawn = false;
    let output = area.show_rows(ui, LINE_H, shown.len(), |ui, rows| {
        drawn = rows.contains(&local.current);
        for at in rows {
            let item = &shown[at];
            let favourite = model::is_favourite(favourites, &item.reference);
            let entry_asks = entry(ui, env, at, item, favourite, local);
            if entry_asks.choose
                || entry_asks.moved.is_some()
                || entry_asks.action.is_some()
                || entry_asks.delete
                || entry_asks.favourite
            {
                asks = Some((at, entry_asks));
            }
        }
    });
    local.scroll = (output.state.clamped_offset().y, output.inner_rect.height());
    // The focus waits for its row, which a scroll brings into the view in this or the next frame.
    if drawn {
        local.focus = false;
    }
    let Some((at, asks)) = asks else {
        return;
    };
    let item = shown[at].clone();
    if let Some(to) = asks.moved {
        let to = to.min(shown.len() - 1);
        local.current = to;
        local.focus = true;
        local.reveal = true;
        local.chosen = Some(shown[to].clone());
        local.note = None;
    }
    if asks.choose {
        local.current = at;
        if local.chosen.as_ref() != Some(&item) {
            local.editor = None;
        }
        local.chosen = Some(item.clone());
        local.note = None;
    }
    if asks.favourite {
        let mut settings = env.state.settings.clone();
        settings.favorite_assets = model::toggle_favourite(favourites, &item.reference);
        out.push(Out::SetSettings(Box::new(settings)));
    }
    if let Some(action) = asks.action {
        local.chosen = Some(item.clone());
        start(action, item.clone(), env.active, local);
    }
    if asks.delete && item.writable {
        local.chosen = Some(item.clone());
        local.confirm = Some(item);
        local.confirm_fresh = true;
    }
}

/// One entry: picture, name, layer, "verdeckt", star.
fn entry(
    ui: &mut Ui,
    env: &Env<'_>,
    at: usize,
    item: &AssetInfo,
    favourite: bool,
    local: &mut Local,
) -> Asks {
    let t = env.t;
    let texts = env.texts;
    let mut asks = Asks::default();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), LINE_H), Sense::hover());
    // The star sits at the start of the row: at its end the scroll bar would take its clicks.
    let star_rect = Rect::from_min_size(rect.min, vec2(LINE_H, LINE_H));
    let row_rect = Rect::from_min_max(pos2(star_rect.right(), rect.top()), rect.max);
    let response = ui.interact(
        row_rect,
        Id::unique((
            "library-row",
            item.reference.id.as_str(),
            layer_order(item.layer),
        )),
        Sense::click_and_drag(),
    );
    let kind = texts.get(model::kind_key(item.reference.kind));
    let layer = layer_text(env, item.layer);
    let favourite_text = texts.get("panel-library-favourite");
    let hidden_text = texts.get("panel-library-hidden");
    let shown = model::shown_name(texts, item);
    let name = model::access_name(
        &shown,
        &kind,
        &layer,
        favourite.then_some(favourite_text.as_str()),
        item.hidden.then_some(hidden_text.as_str()),
    );
    let chosen = local.chosen.as_ref() == Some(item);
    response.widget_info(|| WidgetInfo::labeled(Role::ListItem, true, &name));
    // A list entry is selected, not toggled.
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_selected(chosen));
    if local.focus && local.current == at {
        response.request_focus();
    }
    let focused = response.has_focus();
    if chosen {
        ui.painter()
            .rect_filled(row_rect, 2.0, t.accent.gamma_multiply(0.18));
    } else if response.hovered() {
        ui.painter()
            .rect_filled(row_rect, 2.0, t.text_secondary.gamma_multiply(0.1));
    }
    if focused {
        local.current = at;
        ui.painter()
            .rect_stroke(row_rect, 2.0, (1.0, t.accent), egui::StrokeKind::Inside);
    }
    {
        let ui =
            &mut ui.new_child(UiBuilder::new().max_rect(row_rect.shrink2(vec2(space::S1, 4.0))));
        ui.horizontal(|ui| {
            let (mark, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            icons::paint(
                ui.painter(),
                mark,
                kind_icon(item.reference.kind),
                t.text_secondary,
            );
            let colour = if item.hidden {
                t.text_secondary
            } else {
                t.text_primary
            };
            // Painted, not labels: the entry's accessible name reads them already.
            let badge = format!(
                "{layer}{}",
                if item.hidden {
                    format!(" · {hidden_text}")
                } else {
                    String::new()
                }
            );
            let badge = galley(ui, RichText::new(badge).size(size::XS), f32::INFINITY);
            let room = ui.available_width() - badge.size().x - ui.spacing().item_spacing.x;
            paint(ui, galley(ui, RichText::new(&shown), room), colour);
            paint(ui, badge, t.text_secondary);
        });
    }
    // The star (PC2).
    let star_text = texts.fmt("panel-library-favourite-of", &[("name", &shown)]);
    let star = ui.put(
        star_rect,
        egui::Button::new(
            RichText::new(if favourite { "★" } else { "☆" }).color(if favourite {
                t.warning
            } else {
                t.text_secondary
            }),
        )
        .frame(false),
    );
    star.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, favourite, &star_text));
    if star.clicked() {
        asks.favourite = true;
    }

    if response.clicked() {
        asks.choose = true;
        response.request_focus();
    }
    if response.double_clicked() {
        asks.action = Some(Action::Apply);
    }
    // A hidden entry is not dragged: its reference names the entry that hides it.
    if response.drag_started() && !item.hidden {
        frame::start_drag(ui.ctx(), DragPayload::Asset(item.reference.clone()));
    }
    // Keyboard (7.7): arrows, Enter, F2, Ctrl+D, Delete, Ctrl+F.
    if focused {
        for key in [
            Key::ArrowUp,
            Key::ArrowDown,
            Key::Enter,
            Key::F2,
            Key::D,
            Key::Delete,
            Key::F,
        ] {
            claim_key(ui.ctx(), key);
        }
        ui.input_mut(|input| {
            if input.consume_key(Modifiers::NONE, Key::Enter) {
                asks.action = Some(Action::Apply);
            } else if input.consume_key(Modifiers::NONE, Key::F2) {
                if item.writable {
                    asks.action = Some(Action::Edit);
                }
            } else if input.consume_key(Modifiers::COMMAND, Key::D) {
                asks.action = Some(Action::Duplicate);
            } else if input.consume_key(Modifiers::NONE, Key::Delete) {
                asks.delete = true;
            } else if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                asks.moved = Some(at + 1);
            } else if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                asks.moved = Some(at.saturating_sub(1));
            } else if input.consume_key(Modifiers::COMMAND, Key::F) {
                local.focus_search = true;
            }
        });
    }
    asks
}

/// An order of the layers for ids of widgets.
fn layer_order(layer: LibraryLayer) -> usize {
    match layer {
        LibraryLayer::Builtin => 0,
        LibraryLayer::Team(n) => n + 1,
        LibraryLayer::User => usize::MAX,
    }
}

/// One line of text cut to `width`, laid out but not yet placed.
fn galley(ui: &Ui, text: RichText, width: f32) -> std::sync::Arc<egui::Galley> {
    egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        width,
        egui::TextStyle::Body,
    )
}

/// Places a laid-out line at the cursor and paints it, without a node of its own.
fn paint(ui: &mut Ui, galley: std::sync::Arc<egui::Galley>, colour: Color32) {
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, colour);
}

/// Starts an action: at once when the asset is there, else as soon as it arrives.
fn start(action: Action, item: AssetInfo, doc: Option<DocId>, local: &mut Local) {
    local.note = None;
    local.pending = Some((action, item, doc));
}

/// Runs the action that waits, once its asset is there.
fn follow_pending(env: &Env<'_>, local: &mut Local, out: &mut Vec<Out>) {
    let Some((action, item, _)) = local.pending.clone() else {
        return;
    };
    let asset = match env.state.asset(&item.reference) {
        None => return,
        Some(None) => {
            local.pending = None;
            return;
        }
        // The session gives the highest layer for an id: the asset of another entry, whose values
        // are neither applied, copied nor saved as those of this one.
        Some(Some((_, layer))) if *layer != item.layer => {
            local.pending = None;
            local.note = Some(hidden_by(env, *layer));
            return;
        }
        Some(Some((asset, _))) => asset.clone(),
    };
    match action {
        Action::Apply => {
            if apply(env, &asset, local, out) {
                local.pending = None;
            }
        }
        Action::Duplicate => {
            // The id of the copy is free among the entries of its kind: it waits for their list.
            let Some(items) = env.state.assets_of(item.reference.kind) else {
                return;
            };
            local.pending = None;
            duplicate(env, &asset, item.layer, items, local, out);
        }
        Action::Edit => {
            local.pending = None;
            if item.writable {
                local.editor = Some(editor_of(asset, item.layer));
            }
        }
        Action::CopyMine => {
            local.pending = None;
            let name = asset.name().to_owned();
            out.push(Out::Library(LibraryOp::Save {
                asset: Box::new(asset.clone()),
                layer: LibraryLayer::User,
                done: env.texts.fmt("panel-library-saved", &[("name", &name)]),
                ticket: None,
            }));
            local.chosen = Some(mine(&asset));
            local.editor = Some(editor_of(asset, LibraryLayer::User));
        }
    }
}

/// Why a hidden entry shows nothing: the entry of `layer` hides it.
fn hidden_by(env: &Env<'_>, layer: LibraryLayer) -> String {
    env.texts.fmt(
        "panel-library-hidden-by",
        &[("layer", &layer_text(env, layer))],
    )
}

/// Where the asset goes: the active layout and what is selected.
fn target(env: &Env<'_>, doc: DocId) -> Target {
    let mut target = Target::default();
    let store = env.state.store_of(doc);
    let data = |slice: &Slice| {
        store
            .and_then(|s| s.get(slice))
            .and_then(|e| e.data.as_ref().map(|d| (e.revision, d)))
    };
    let view = env.state.view(doc);
    target.layout = view.and_then(|v| v.active_layout);
    if let Some(layout) = target.layout {
        match data(&Slice::Layout { id: layout }) {
            Some((_, SliceData::Layout { layout })) => {
                target.signature = matches!(layout.generator, Generator::Signature { .. });
            }
            _ => target.unknown = true,
        }
    }
    let selection = view.map(|v| v.selection.as_slice()).unwrap_or_default();
    target.part = selection.iter().find_map(|item| match item {
        SelectionItem::Part { id } => Some(*id),
        _ => None,
    });
    let product = selection.iter().find_map(|item| match item {
        SelectionItem::Product { id } => Some(*id),
        _ => None,
    });
    if let Some(product) = product {
        match data(&Slice::Products) {
            Some((_, SliceData::Products { products })) => {
                target.folded = products
                    .iter()
                    .find(|p| p.id == product)
                    .filter(|p| matches!(p.kind, spork_model::job::ProductKind::Folded { .. }))
                    .map(|p| p.id);
            }
            _ => target.unknown = true,
        }
    }
    if let Some((revision, SliceData::Job { job })) = data(&Slice::Job) {
        target.mark_sets = Some((job.mark_sets.clone(), revision));
    }
    target
}

/// Applies the asset to the active document; whether it is done (a plan that waits for the job
/// is tried again in the next frame).
fn apply(env: &Env<'_>, asset: &Asset, local: &mut Local, out: &mut Vec<Out>) -> bool {
    let texts = env.texts;
    let Some(doc) = env.active else {
        local.note = Some(texts.get("panel-library-no-job"));
        return true;
    };
    if !frame::writable(env) {
        local.note = Some(texts.get("panel-library-read-only"));
        return true;
    }
    match model::plan(asset, &target(env, doc)) {
        Plan::Commands(commands) => {
            out.push(Out::Chain(model::chain(doc, asset.name(), commands)));
            local.note = None;
        }
        Plan::Nothing => local.note = Some(texts.get("panel-library-already")),
        Plan::NotHere => local.note = Some(texts.get("panel-library-not-here")),
        Plan::DragOnly => local.note = Some(texts.get("panel-library-drag-mark")),
        Plan::Waiting => return false,
    }
    true
}

/// Saves a copy into the user layer and opens it in the editor (7.6).
fn duplicate(
    env: &Env<'_>,
    asset: &Asset,
    layer: LibraryLayer,
    items: &[AssetInfo],
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let texts = env.texts;
    let reference = asset.asset_ref();
    let id = model::copy_id(&reference.id, items);
    let shown = texts.library_name(layer, reference.id.as_str(), asset.name());
    let name = texts.fmt("panel-library-copy-name", &[("name", &shown)]);
    let Some(copy) = model::renamed(asset, &id, &name) else {
        return;
    };
    out.push(Out::Library(LibraryOp::Save {
        asset: Box::new(copy.clone()),
        layer: LibraryLayer::User,
        done: texts.fmt("panel-library-saved", &[("name", &name)]),
        ticket: None,
    }));
    local.chosen = Some(AssetInfo {
        reference: copy.asset_ref(),
        layer: LibraryLayer::User,
        name,
        hidden: false,
        writable: true,
    });
    local.editor = Some(editor_of(copy, LibraryLayer::User));
}

/// The entry of the user's library that holds `asset`.
fn mine(asset: &Asset) -> AssetInfo {
    AssetInfo {
        reference: asset.asset_ref(),
        layer: LibraryLayer::User,
        name: asset.name().to_owned(),
        hidden: false,
        writable: true,
    }
}

fn editor_of(asset: Asset, layer: LibraryLayer) -> Editor {
    let drafts = model::fields(&asset)
        .into_iter()
        .map(|(key, field)| {
            let draft = match field {
                Field::Text(text) => Draft::Text(text),
                Field::Number(n) => Draft::Number(n.to_string()),
                Field::Switch(b) => Draft::Switch(b),
                Field::Fixed(text) => Draft::Fixed(text),
            };
            (key, draft)
        })
        .collect();
    Editor {
        base: asset,
        layer,
        team_path: None,
        folder_gone: false,
        drafts,
        error: None,
        saving: None,
        conflict: None,
        copy: None,
    }
}

/// The details of the chosen entry, or the editor.
fn details(ui: &mut Ui, env: &Env<'_>, local: &mut Local, out: &mut Vec<Out>) {
    if local.editor.is_some() {
        editor(ui, env, local, out);
        return;
    }
    let texts = env.texts;
    let Some(chosen) = local.chosen.clone() else {
        note(ui, env, &texts.get("panel-library-choose"));
        return;
    };
    egui::ScrollArea::vertical()
        .id_salt("library-details")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.label(RichText::new(model::shown_name(texts, &chosen)).strong());
            ui.colored_label(env.t.text_secondary, layer_text(env, chosen.layer));
            if let Some(text) = &local.note {
                ui.colored_label(env.t.warning, text);
            }
            ui.horizontal_wrapped(|ui| {
                // A hidden entry: the session reads only the entry that hides it.
                let readable = !chosen.hidden;
                let can_apply = readable && env.active.is_some() && frame::writable(env);
                if ui
                    .add_enabled(
                        can_apply,
                        egui::Button::new(texts.get("panel-library-apply")),
                    )
                    .clicked()
                {
                    start(Action::Apply, chosen.clone(), env.active, local);
                }
                if ui
                    .add_enabled(
                        readable,
                        egui::Button::new(texts.get("panel-library-duplicate")),
                    )
                    .clicked()
                {
                    start(Action::Duplicate, chosen.clone(), env.active, local);
                }
                if ui
                    .add_enabled(
                        readable && chosen.writable,
                        egui::Button::new(texts.get("panel-library-edit")),
                    )
                    .clicked()
                {
                    start(Action::Edit, chosen.clone(), env.active, local);
                }
                if ui
                    .add_enabled(
                        chosen.writable,
                        egui::Button::new(texts.get("panel-library-delete")),
                    )
                    .clicked()
                {
                    local.confirm = Some(chosen.clone());
                    local.confirm_fresh = true;
                }
                if readable
                    && !chosen.writable
                    && matches!(chosen.layer, LibraryLayer::Team(_))
                    && ui.button(texts.get("panel-library-copy-mine")).clicked()
                {
                    start(Action::CopyMine, chosen.clone(), env.active, local);
                }
                ui.add_enabled(false, egui::Button::new(texts.get("panel-library-export")))
                    .on_disabled_hover_text(texts.get("cmd-why-not-yet"));
            });
            ui.add_space(space::S2);
            match env.state.asset(&chosen.reference) {
                None => {
                    ui.colored_label(env.t.text_secondary, texts.get("panel-library-loading"));
                }
                Some(None) => {}
                Some(Some((_, layer))) if *layer != chosen.layer => {
                    if local.note.is_none() {
                        ui.colored_label(env.t.text_secondary, hidden_by(env, *layer));
                    }
                }
                Some(Some((asset, layer))) => {
                    picture(ui, env, asset);
                    values(ui, env, asset, *layer);
                }
            }
        });
}

/// A picture drawn from the data (7.3): the sheet of a press with its gripper, a sheet format to
/// scale, the grain of a paper; the other kinds show their values only.
fn picture(ui: &mut Ui, env: &Env<'_>, asset: &Asset) {
    let t = env.t;
    let (w, h, band, grain) = match asset {
        Asset::Press(press) => (
            press.max_sheet.w.to_pt(),
            press.max_sheet.h.to_pt(),
            Some(press.gripper.to_pt()),
            None,
        ),
        Asset::SheetFormat(SheetFormat { size, .. }) => {
            (size.w.to_pt(), size.h.to_pt(), None, None)
        }
        Asset::Paper(paper) => match paper.size {
            Some(size) => (size.w.to_pt(), size.h.to_pt(), None, Some(paper.grain)),
            None => (210.0, 297.0, None, Some(paper.grain)),
        },
        _ => return,
    };
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let room = vec2(ui.available_width().min(220.0), 140.0);
    let scale = (f64::from(room.x) / w).min(f64::from(room.y) / h) as f32;
    let (rect, _) = ui.allocate_exact_size(room, Sense::hover());
    let sheet = Rect::from_center_size(rect.center(), vec2(w as f32 * scale, h as f32 * scale));
    let painter = ui.painter();
    painter.rect_filled(sheet, 0.0, t.surface_2);
    painter.rect_stroke(sheet, 0.0, (1.0, t.border_strong), egui::StrokeKind::Inside);
    if let Some(band) = band.filter(|b| *b > 0.0) {
        let height = (band as f32 * scale).max(1.0);
        let strip = Rect::from_min_max(pos2(sheet.left(), sheet.bottom() - height), sheet.max);
        painter.rect_filled(strip, 0.0, t.warning.gamma_multiply(0.4));
    }
    if let Some(grain) = grain {
        let c = sheet.center();
        let half = sheet.size() * 0.3;
        let (a, b) = match (grain, sheet.width() >= sheet.height()) {
            (spork_model::common::Grain::Long, true)
            | (spork_model::common::Grain::Short, false) => {
                (c - vec2(half.x, 0.0), c + vec2(half.x, 0.0))
            }
            _ => (c - vec2(0.0, half.y), c + vec2(0.0, half.y)),
        };
        painter.arrow(a, b - a, Stroke::new(1.5, t.text_secondary));
    }
}

/// How a press turns the sheet (`duplex_turn`): the stored word and the key of its text.
const DUPLEX_TURNS: [(&str, &str); 2] = [
    ("long_edge", "panel-library-duplex-long"),
    ("short_edge", "panel-library-duplex-short"),
];

/// Whether the field is the turn of a press, which has a name and a choice of its own; the
/// other fields are shown under their keys.
fn is_duplex_turn(asset: &Asset, key: &str) -> bool {
    matches!(asset, Asset::Press(_)) && key == "duplex_turn"
}

/// The text of a stored turn; the word itself for one the program does not know.
fn duplex_turn_text(env: &Env<'_>, stored: &str) -> String {
    DUPLEX_TURNS
        .iter()
        .find(|(word, _)| *word == stored)
        .map_or_else(|| stored.to_owned(), |(_, key)| env.texts.get(key))
}

/// The values of the asset as they are stored, one line each.
fn values(ui: &mut Ui, env: &Env<'_>, asset: &Asset, layer: LibraryLayer) {
    egui::Grid::new("library-values")
        .num_columns(2)
        .spacing(vec2(space::S2, 2.0))
        .show(ui, |ui| {
            for (key, field) in model::fields(asset) {
                let turn = is_duplex_turn(asset, &key);
                let is_name = key == "name";
                let name = if turn {
                    env.texts.get("panel-library-field-duplex-turn")
                } else {
                    key
                };
                ui.colored_label(env.t.text_secondary, RichText::new(name).size(size::SM));
                let text = match field {
                    Field::Text(word) if turn => duplex_turn_text(env, &word),
                    Field::Text(text) if is_name => {
                        env.texts
                            .library_name(layer, asset.asset_ref().id.as_str(), &text)
                    }
                    Field::Text(text) | Field::Fixed(text) => text,
                    Field::Number(n) => n.to_string(),
                    Field::Switch(b) => if b { "✓" } else { "–" }.to_owned(),
                };
                ui.label(RichText::new(text).size(size::SM));
                ui.end_row();
            }
        });
}

/// The editor of an asset of a writable layer (7.6): its fields, "Speichern" saves it.
fn editor(ui: &mut Ui, env: &Env<'_>, local: &mut Local, out: &mut Vec<Out>) {
    let texts = env.texts;
    let Some(editor) = local.editor.as_mut() else {
        return;
    };
    follow_team_folder(editor, &env.state.settings.team_libraries);
    // A save on its way: the editor goes once the session saved the asset, and keeps what was
    // typed when it did not.
    if let Some(ticket) = editor.saving {
        match env.state.save_outcome(ticket) {
            Some(true) => {
                match editor.copy.take() {
                    Some((info, asset, again)) => {
                        let layer = info.layer;
                        local.chosen = Some(info);
                        local.editor = again.then(|| editor_of(*asset, layer));
                    }
                    None => local.editor = None,
                }
                return;
            }
            Some(false) => {
                editor.saving = None;
                editor.copy = None;
                editor.conflict = match env.state.library_save_errors.get(&ticket) {
                    Some(code) if code == "changed-on-disk" => Some(Conflict::Changed),
                    Some(code) if code == "read-only" => Some(Conflict::ReadOnly),
                    _ => editor.conflict,
                };
                editor.error = Some(texts.get("panel-library-not-saved"));
            }
            None => {}
        }
    } else if let Some(Some((asset, layer))) = env.state.asset(&editor.base.asset_ref())
        && *layer == editor.layer
        && *asset != editor.base
    {
        editor.conflict = Some(Conflict::Changed);
    }
    let saving = editor.saving.is_some();
    // Saving needs the asset as the library has it now: while the list is asked for again (after
    // a reload) or a conflict is shown, only the ways out of the bar write, so a stale editor
    // never overwrites what someone else saved.
    let current = env.state.asset(&editor.base.asset_ref()).is_some();
    let can_save = !saving && current && editor.conflict.is_none() && !editor.folder_gone;
    let mut way_out = None;
    let mut save = false;
    let mut close = false;
    egui::ScrollArea::vertical()
        .id_salt("library-editor")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let shown = texts.library_name(
                editor.layer,
                editor.base.asset_ref().id.as_str(),
                editor.base.name(),
            );
            ui.label(
                RichText::new(texts.fmt("panel-library-editor-title", &[("name", &shown)]))
                    .strong(),
            );
            if let Some(conflict) = editor.conflict {
                way_out = conflict_bar(ui, env, conflict, !saving, editor.folder_gone);
            }
            // The fields hold still while the save is on its way: what goes into the save is what
            // the editor shows, and nothing typed meanwhile is lost when it closes.
            ui.add_enabled_ui(!saving, |ui| {
                egui::Grid::new("library-editor-fields")
                    .num_columns(2)
                    .show(ui, |ui| {
                        for (key, draft) in &mut editor.drafts {
                            let turn = is_duplex_turn(&editor.base, key);
                            let name = if turn {
                                texts.get("panel-library-field-duplex-turn")
                            } else {
                                key.clone()
                            };
                            let label = ui.label(RichText::new(name).size(size::SM));
                            match draft {
                                Draft::Text(word) if turn => {
                                    egui::ComboBox::from_id_salt("library-duplex-turn")
                                        .selected_text(duplex_turn_text(env, word))
                                        .show_ui(ui, |ui| {
                                            for (stored, key) in DUPLEX_TURNS {
                                                if ui
                                                    .selectable_label(
                                                        word == stored,
                                                        texts.get(key),
                                                    )
                                                    .clicked()
                                                {
                                                    stored.clone_into(word);
                                                }
                                            }
                                        })
                                        .response
                                        .labelled_by(label.id);
                                }
                                Draft::Text(text) | Draft::Number(text) => {
                                    ui.add(egui::TextEdit::singleline(text).desired_width(160.0))
                                        .labelled_by(label.id);
                                }
                                Draft::Switch(value) => {
                                    ui.checkbox(value, "").labelled_by(label.id);
                                }
                                Draft::Fixed(text) => {
                                    ui.label(RichText::new(text.as_str()).size(size::XS))
                                        .labelled_by(label.id);
                                }
                            }
                            ui.end_row();
                        }
                    });
            });
            if editor.folder_gone {
                ui.colored_label(env.t.danger, texts.get("panel-library-folder-gone"));
            }
            if let Some(error) = &editor.error {
                ui.colored_label(env.t.danger, error);
            }
            ui.horizontal(|ui| {
                save = ui
                    .add_enabled(can_save, egui::Button::new(texts.get("panel-library-save")))
                    .clicked();
                close = ui.button(texts.get("panel-library-cancel")).clicked();
            });
        });
    if close {
        local.editor = None;
        return;
    }
    match way_out.filter(|way| offered(*way, editor.folder_gone)) {
        Some(WayOut::Reload) => {
            local.confirm_reload = true;
            local.confirm_fresh = true;
            return;
        }
        Some(WayOut::Copy) => {
            save_beside(env, editor, &mut local.ticket, out);
            return;
        }
        Some(WayOut::Mine) => {
            save_mine(env, editor, &mut local.ticket, out);
            return;
        }
        None => {}
    }
    if !save || !can_save {
        return;
    }
    match drafts_to_fields(&editor.drafts).and_then(|f| model::edited(&editor.base, &f)) {
        Ok(asset) => {
            let name = asset.name().to_owned();
            local.ticket += 1;
            out.push(Out::Library(LibraryOp::Save {
                asset: Box::new(asset),
                layer: editor.layer,
                done: texts.fmt("panel-library-saved", &[("name", &name)]),
                ticket: Some(local.ticket),
            }));
            editor.saving = Some(local.ticket);
            editor.error = None;
        }
        Err(reason) => {
            editor.error = Some(texts.fmt("panel-library-editor-invalid", &[("reason", &reason)]));
        }
    }
}

/// Keeps the layer of the editor on its team folder: takes the folder when first called and
/// later renumbers the layer by that folder's place in `teams`.
fn follow_team_folder(editor: &mut Editor, teams: &[spork_session::TeamLibrary]) {
    let LibraryLayer::Team(n) = editor.layer else {
        return;
    };
    let path = editor
        .team_path
        .get_or_insert_with(|| teams.get(n).map(|t| t.path.clone()).unwrap_or_default());
    match teams.iter().position(|t| t.path == *path) {
        Some(i) => {
            editor.layer = LibraryLayer::Team(i);
            editor.folder_gone = false;
        }
        None => editor.folder_gone = true,
    }
}

/// The typed values as fields; a number that is not one is refused.
fn drafts_to_fields(drafts: &[(String, Draft)]) -> Result<Vec<(String, Field)>, String> {
    drafts
        .iter()
        .map(|(key, draft)| {
            let field = match draft {
                Draft::Text(text) => Field::Text(text.clone()),
                Draft::Number(text) => Field::Number(
                    text.trim()
                        .replace(',', ".")
                        .parse::<f64>()
                        .map_err(|_| format!("{key}: {text}"))?,
                ),
                Draft::Switch(b) => Field::Switch(*b),
                Draft::Fixed(text) => Field::Fixed(text.clone()),
            };
            Ok((key.clone(), field))
        })
        .collect()
}

/// Whether a way out writes somewhere that still exists: a copy beside the asset goes into the
/// editor's team folder, so it needs that folder to be in the settings.
fn offered(way: WayOut, folder_gone: bool) -> bool {
    !(folder_gone && way == WayOut::Copy)
}

/// A way out of a refused save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WayOut {
    Reload,
    Copy,
    Mine,
}

/// The notice bar with the ways out of a refused save.
/// `folder_gone`: the team folder of the editor was removed from the settings, so a copy beside
/// the asset has no folder to go to and is not offered.
fn conflict_bar(
    ui: &mut Ui,
    env: &Env<'_>,
    conflict: Conflict,
    enabled: bool,
    folder_gone: bool,
) -> Option<WayOut> {
    let texts = env.texts;
    let t = env.t;
    let mut chosen = None;
    Frame::new()
        .stroke(Stroke::new(1.0, t.warning))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S2 as i8))
        .show(ui, |ui| {
            let text = match conflict {
                Conflict::Changed => "panel-library-conflict",
                Conflict::ReadOnly => "panel-library-team-read-only",
            };
            ui.colored_label(t.warning, texts.get(text));
            ui.add_enabled_ui(enabled, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let mut button = |key: &str, way: WayOut| {
                        if ui
                            .add_enabled(
                                offered(way, folder_gone),
                                egui::Button::new(texts.get(key)),
                            )
                            .clicked()
                        {
                            chosen = Some(way);
                        }
                    };
                    match conflict {
                        Conflict::Changed => {
                            button("panel-library-conflict-reload", WayOut::Reload);
                            button("panel-library-conflict-copy", WayOut::Copy);
                        }
                        Conflict::ReadOnly => button("panel-library-copy-mine", WayOut::Mine),
                    }
                });
            });
        });
    ui.add_space(space::S2);
    chosen
}

/// The asset as typed, or nothing when a value does not fit (the editor says why).
fn typed(env: &Env<'_>, editor: &mut Editor) -> Option<Asset> {
    match drafts_to_fields(&editor.drafts).and_then(|f| model::edited(&editor.base, &f)) {
        Ok(asset) => Some(asset),
        Err(reason) => {
            editor.error = Some(
                env.texts
                    .fmt("panel-library-editor-invalid", &[("reason", &reason)]),
            );
            None
        }
    }
}

/// Saves `asset` into `layer` for the editor, which waits for the answer.
fn send_save(
    env: &Env<'_>,
    editor: &mut Editor,
    ticket: &mut u64,
    asset: Asset,
    layer: LibraryLayer,
    out: &mut Vec<Out>,
) {
    let name = asset.name().to_owned();
    *ticket += 1;
    out.push(Out::Library(LibraryOp::Save {
        asset: Box::new(asset),
        layer,
        done: env.texts.fmt("panel-library-saved", &[("name", &name)]),
        ticket: Some(*ticket),
    }));
    editor.saving = Some(*ticket);
    editor.error = None;
}

/// "Save as a copy": the typed values under a new id, with "(copy)" after the name.
fn save_beside(env: &Env<'_>, editor: &mut Editor, ticket: &mut u64, out: &mut Vec<Out>) {
    let Some(asset) = typed(env, editor) else {
        return;
    };
    let reference = asset.asset_ref();
    let Some(items) = env.state.assets_of(reference.kind) else {
        return;
    };
    let id = model::copy_id(&reference.id, items);
    let name = env
        .texts
        .fmt("panel-library-copy-name", &[("name", asset.name())]);
    let Some(copy) = model::renamed(&asset, &id, &name) else {
        return;
    };
    let info = AssetInfo {
        reference: copy.asset_ref(),
        layer: editor.layer,
        name,
        hidden: false,
        writable: true,
    };
    editor.copy = Some((info, Box::new(copy.clone()), false));
    send_save(env, editor, ticket, copy, editor.layer, out);
}

/// "Copy to my library and edit there": the typed values under the same id in the user layer.
fn save_mine(env: &Env<'_>, editor: &mut Editor, ticket: &mut u64, out: &mut Vec<Out>) {
    let Some(asset) = typed(env, editor) else {
        return;
    };
    editor.copy = Some((mine(&asset), Box::new(asset.clone()), true));
    send_save(env, editor, ticket, asset, LibraryLayer::User, out);
}

/// The modal question before "reload and discard my change".
fn confirm_reload(ctx: &egui::Context, env: &Env<'_>, local: &mut Local, out: &mut Vec<Out>) {
    let Some(editor) = &local.editor else {
        local.confirm_reload = false;
        return;
    };
    let texts = env.texts;
    let title = texts.get("panel-library-reload-title");
    let shown = texts.library_name(
        editor.layer,
        editor.base.asset_ref().id.as_str(),
        editor.base.name(),
    );
    let text = texts.fmt("panel-library-reload-text", &[("name", &shown)]);
    let answer = ask_once(
        ctx,
        env,
        (&title, &text, &texts.get("panel-library-reload-yes")),
        (Question::LibraryReload, "reload"),
        local,
        out,
    );
    match answer {
        Some(true) => {
            local.confirm_reload = false;
            local.editor = None;
            out.push(Out::Library(LibraryOp::Reload));
        }
        Some(false) => local.confirm_reload = false,
        None => {}
    }
}

/// The question unless the user asked to keep the answer "yes" (`word` in
/// `confirmations.json`); a ticked "Don't ask again" keeps it. `Some` once answered.
fn ask_once(
    ctx: &egui::Context,
    env: &Env<'_>,
    (title, text, yes_label): (&str, &str, &str),
    (kind, word): (Question, &'static str),
    local: &mut Local,
    out: &mut Vec<Out>,
) -> Option<bool> {
    if env.confirmations.get(kind) == Some(word) {
        return Some(true);
    }
    if local.confirm_fresh {
        local.confirm_dont_ask = false;
    }
    let answer = question(
        ctx,
        env,
        (title, text, yes_label),
        &mut local.confirm_fresh,
        &mut local.confirm_dont_ask,
        out,
    );
    if answer == Some(true) && local.confirm_dont_ask {
        out.push(Out::KeepAnswer(kind, word));
    }
    answer
}

/// A modal question with "yes" and "cancel"; the safe answer has the focus, so Enter does not
/// throw anything away. `Some` once answered.
fn question(
    ctx: &egui::Context,
    env: &Env<'_>,
    (title, text, yes_label): (&str, &str, &str),
    fresh: &mut bool,
    dont_ask: &mut bool,
    out: &mut Vec<Out>,
) -> Option<bool> {
    // Modal for the whole window: the shell runs no command while it is open.
    out.push(Out::Question);
    let t = env.t;
    let texts = env.texts;
    // A veil that takes the clicks, so nothing behind the question is operated.
    Area::new(Id::unique("library-confirm-veil"))
        .order(Order::Middle)
        .fixed_pos(egui::Pos2::ZERO)
        .show(ctx, |ui| {
            let rect = ctx.content_rect();
            ui.allocate_rect(rect, Sense::click_and_drag());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_black_alpha(110));
        });
    let mut yes = false;
    let mut no = false;
    let first = *fresh;
    Area::new(Id::unique("library-confirm"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            Frame::new()
                .fill(t.surface_2)
                .stroke(Stroke::new(1.0, t.border_strong))
                .corner_radius(radius::CARD)
                .inner_margin(Margin::same(space::S4 as i8))
                .show(ui, |ui| {
                    ui.set_width(340.0);
                    ui.label(RichText::new(title).strong().size(15.0));
                    ui.label(text);
                    ui.add_space(space::S2);
                    ui.checkbox(dont_ask, texts.get("ui-confirm-dont-ask"));
                    ui.horizontal(|ui| {
                        yes = ui.button(yes_label).clicked();
                        let cancel = ui.button(texts.get("panel-library-cancel"));
                        if first {
                            cancel.request_focus();
                        }
                        no = cancel.clicked();
                    });
                });
        });
    *fresh = false;
    if !yes && ctx.input(|i| i.key_pressed(Key::Escape)) {
        no = true;
    }
    if yes {
        Some(true)
    } else if no {
        Some(false)
    } else {
        None
    }
}

/// The modal question before a deletion (7.6).
fn confirm(
    ctx: &egui::Context,
    env: &Env<'_>,
    items: &[AssetInfo],
    local: &mut Local,
    out: &mut Vec<Out>,
) {
    let Some(item) = local.confirm.clone() else {
        return;
    };
    let texts = env.texts;
    let name = model::shown_name(texts, &item);
    let title = texts.fmt("panel-library-delete-title", &[("name", &name)]);
    let answer = ask_once(
        ctx,
        env,
        (
            &title,
            &texts.get("panel-library-delete-text"),
            &texts.get("panel-library-delete"),
        ),
        (Question::LibraryDelete, "delete"),
        local,
        out,
    );
    let Some(yes) = answer else {
        return;
    };
    local.confirm = None;
    if !yes {
        return;
    }
    let done = match model::revealed(items, &item) {
        Some(other) => texts.fmt(
            "panel-library-deleted-revealed",
            &[
                ("name", &name),
                ("other", &model::shown_name(texts, other)),
                ("layer", &layer_text(env, other.layer)),
            ],
        ),
        None => texts.fmt("panel-library-deleted", &[("name", &name)]),
    };
    out.push(Out::Library(LibraryOp::Delete {
        reference: item.reference.clone(),
        layer: item.layer,
        done,
    }));
    if local.chosen.as_ref() == Some(&item) {
        local.chosen = None;
    }
    local.editor = None;
}

#[cfg(test)]
mod team_folder_tests {
    use super::*;

    fn team(path: &str) -> spork_session::TeamLibrary {
        spork_session::TeamLibrary {
            path: path.into(),
            read_only: false,
        }
    }

    #[test]
    fn an_editor_follows_its_team_folder_when_the_list_is_reordered_or_shortened() {
        let paper: Asset = serde_json::from_value(serde_json::json!({"paper": {
            "id": "paper.team", "name": "Team paper", "weight_gsm": 90.0,
            "thickness": {"kind": "volume", "factor": 1.0}
        }}))
        .expect("a paper");
        let mut editor = editor_of(paper, LibraryLayer::Team(0));
        follow_team_folder(&mut editor, &[team("/a"), team("/b")]);
        assert_eq!(editor.layer, LibraryLayer::Team(0));
        follow_team_folder(&mut editor, &[team("/b"), team("/a")]);
        assert_eq!(editor.layer, LibraryLayer::Team(1));
        assert!(!editor.folder_gone);
        follow_team_folder(&mut editor, &[team("/b")]);
        assert!(editor.folder_gone);
        // Without its folder, the copy beside the asset is not offered; the other ways stay.
        assert!(!offered(WayOut::Copy, editor.folder_gone));
        assert!(offered(WayOut::Reload, editor.folder_gone));
        assert!(offered(WayOut::Mine, editor.folder_gone));
        assert!(offered(WayOut::Copy, false));
    }
}
