// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Falzschema-Editor" (`docs/specs/ui/panels-domain.md` 4): find fold schemes, apply
//! them, check them on the flat sheet and make or change schemes of the job.
//!
//! Three columns: the catalog (copies in the job and the schemes of the library), the unfolded
//! sheet drawn from the fold simulation, and the fold sequence with the properties of the scheme.
//! A scheme of the library is never changed: the first change puts a copy into the job
//! (`/overrides/fold_schemes`) and points the target at it, in one step.
//!
//! Interim state (`engine-backlog.md` E2): the session has no single fold steps yet. The sheet
//! shows the final state of `spork_engine::fold::simulate`; the step controls are greyed out.

pub mod model;

use egui::{
    Align2, Color32, ComboBox, FontId, Id, Key, Modifiers, Pos2, Rect, Role, ScrollArea, Sense,
    Shape, Stroke, TextEdit, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use spork_engine::fold::{FoldLayout, Panels};
use spork_geom::{Edge, Length, Quadrant};
use spork_model::marks::{FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme};
use spork_model::{AssetId, AssetKind, Job};
use spork_session::{LibraryLayer, Slice, SliceData};

use self::model::{Change, Filter, Layer, Row, Target};
use super::frame;
use crate::design::tokens::space;
use crate::session::SliceStore;
use crate::shell::chrome::{Env, LibraryOp, Out, claim_key};

/// Width of the catalog column.
const CATALOG_W: f32 = 260.0;
/// Width of the column of the fold sequence.
const FOLDS_W: f32 = 320.0;
/// Height of a row of the catalog.
const ROW_H: f32 = 40.0;

/// What the panel keeps between frames, for each document.
#[derive(Clone, Debug, Default)]
struct Local {
    /// What the catalog is narrowed to.
    filter: Filter,
    /// The scheme chosen in the catalog; `None` shows the scheme of the target.
    shown: Option<AssetId>,
    /// The catalog row the keyboard is on.
    cursor: usize,
    /// The back of the sheet is shown.
    back: bool,
    /// The fold of the sequence that is selected.
    fold: Option<usize>,
    /// The last scheme that simulated, with its layout, and the id of the scheme it is shown for
    /// (a library scheme's state passes to its first copy): drawn in grey while that scheme fails.
    last_valid: Option<(AssetId, FoldScheme, FoldLayout)>,
    /// A fold picked on the sheet, waiting for "Hinzufügen".
    adding: Option<model_fold::Pending>,
    /// The page "In Bibliothek speichern".
    save: Option<Save>,
    /// After a save: what "Umstellen" would switch to.
    saved: Option<Saved>,
    /// What the user is typing into a text field, by field.
    edits: std::collections::BTreeMap<String, String>,
    /// The search field gets the keyboard in this frame.
    focus_search: bool,
    /// Actions of the command registry that wait for this panel.
    pending: Vec<Op>,
}

mod model_fold {
    use spork_model::marks::Fold;

    /// A fold picked on the sheet.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Pending {
        /// The fold.
        pub fold: Fold,
    }
}

/// A save into the library that may lead to "Umstellen".
#[derive(Clone, Debug, PartialEq)]
struct Saved {
    /// The job's copy that was saved.
    copy: AssetId,
    /// Its id in the library.
    saved: AssetId,
    /// The layer it was saved in: a higher layer with the same id would hide it.
    layer: LibraryLayer,
    /// The ticket of the save.
    ticket: u64,
    /// The copy as it was saved: a later change of the copy withdraws the offer.
    snapshot: FoldScheme,
}

/// The page "In Bibliothek speichern".
#[derive(Clone, Debug, PartialEq)]
struct Save {
    /// The job's copy the page was opened for: it closes when another scheme is shown.
    source: AssetId,
    /// Id the scheme gets in the library.
    id: String,
    /// Its name.
    name: String,
    /// The layer it goes into.
    layer: LibraryLayer,
}

/// An action of the command registry for the panel (`panel.fold_editor.*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Apply the shown scheme to the target.
    Apply,
    /// A new scheme in the job.
    New,
    /// Save the shown copy into the library.
    SaveToLibrary,
}

fn local_id(doc: spork_session::DocId) -> Id {
    Id::unique(("fold-editor-panel", doc.0))
}

/// The scheme the user chose in the catalog of `doc`'s editor, if any: the 3D fold preview shows
/// it (`panels-domain.md` 5.2).
#[must_use]
pub fn shown(ctx: &egui::Context, doc: spork_session::DocId) -> Option<AssetId> {
    ctx.data(|d| d.get_temp::<Local>(local_id(doc)))
        .and_then(|local| local.shown)
}

/// Runs `op` the next time the panel of `doc` is drawn.
pub fn request(ctx: &egui::Context, doc: spork_session::DocId, op: Op) {
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    local.pending.push(op);
    ctx.data_mut(|d| d.insert_temp(id, local));
}

fn job_of(store: &SliceStore) -> Option<&Job> {
    match store.get(&Slice::Job)?.data.as_ref()? {
        SliceData::Job { job } => Some(job),
        _ => None,
    }
}

/// What the columns are drawn from.
struct Cx<'a> {
    env: &'a Env<'a>,
    doc: spork_session::DocId,
    job: &'a Job,
    rows: &'a [Row],
    target: Option<&'a Target>,
    writable: bool,
    /// The change already sent in this frame: a second control that fires in the same frame
    /// (a text field committed on losing the focus to a button) adds to it, so that both go
    /// in one transaction.
    sent: std::cell::RefCell<Option<Sent>>,
}

/// A change sent in this frame: where it is in `out`, the scheme it sends, and how.
struct Sent {
    index: usize,
    changed: FoldScheme,
    job_copy: bool,
    copy: AssetId,
    renamed: bool,
    /// The changes already in it, in order: a later change of a fold follows its fold.
    changes: Vec<Change>,
}

impl Cx<'_> {
    fn t(&self, key: &str) -> String {
        self.env.texts.get(key)
    }

    fn scheme(&self, id: &AssetId) -> Option<(&FoldScheme, bool)> {
        model::scheme_of(self.job, self.rows, id)
    }

    /// The name of `scheme` as the catalog shows it.
    fn shown_name<'s>(&'s self, scheme: &'s FoldScheme) -> &'s str {
        self.rows
            .iter()
            .find(|row| row.id == scheme.id)
            .map_or(&scheme.name, |row| &row.name)
    }

    /// Sends a change of the scheme `scheme` (a copy in the job, or the library's). The first
    /// change of a library scheme makes a copy: the panel shows the copy from then on, so the
    /// next change goes to it and not into a second copy.
    fn change(
        &self,
        local: &mut Local,
        scheme: &FoldScheme,
        job_copy: bool,
        change: &Change,
        out: &mut Vec<Out>,
    ) {
        if !self.writable {
            return;
        }
        let mut sent = self.sent.borrow_mut();
        // A second change of this frame builds on the first one and replaces its chain.
        let earlier = sent.take().filter(|s| s.index < out.len());
        let base = earlier.as_ref().map_or(scheme, |s| &s.changed);
        // The controls of this frame were drawn against `scheme`: an index names the fold it had
        // there, wherever an earlier change of this frame put it.
        let change = earlier.as_ref().map_or(Some(change.clone()), |s| {
            s.changes
                .iter()
                .try_fold(change.clone(), |c, e| model::after(&c, e))
        });
        let Some(changed) = change.as_ref().and_then(|c| model::changed(base, c)) else {
            *sent = earlier;
            return;
        };
        let (job_copy, copy, renamed) = match &earlier {
            Some(s) => (
                s.job_copy,
                s.copy.clone(),
                s.renamed || matches!(change, Some(Change::Name(_))),
            ),
            // A copy in the job is changed in place: only a library scheme needs a new id.
            None if job_copy => (true, scheme.id.clone(), false),
            None => (
                false,
                model::copy_id(&scheme.id, model::taken(self.job, self.rows)),
                matches!(change, Some(Change::Name(_))),
            ),
        };
        // A rename as the first change names the copy itself.
        let name = if renamed {
            changed.name.clone()
        } else {
            self.env.texts.fmt(
                "panel-fold-editor-copy-name",
                &[("name", self.shown_name(scheme))],
            )
        };
        let chain = Out::Chain(model::edit(
            self.doc,
            self.target,
            &changed,
            job_copy,
            &copy,
            &name,
        ));
        let index = match &earlier {
            Some(s) => {
                out[s.index] = chain;
                s.index
            }
            None => {
                out.push(chain);
                out.len() - 1
            }
        };
        let mut changes = earlier.map(|s| s.changes).unwrap_or_default();
        changes.extend(change);
        *sent = Some(Sent {
            index,
            changed,
            job_copy,
            copy: copy.clone(),
            renamed,
            changes,
        });
        drop(sent);
        if !job_copy {
            // The last valid sheet of the library scheme stays the copy's until the copy
            // simulates.
            if let Some((for_id, _, _)) = &mut local.last_valid
                && *for_id == scheme.id
            {
                *for_id = copy.clone();
            }
            local.shown = Some(copy);
        }
    }
}

/// The panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        return;
    };
    let ctx = ui.ctx().clone();
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    frame::want(&ctx, doc, [Slice::Job]);
    out.push(Out::LoadAssets(AssetKind::FoldScheme));
    let Some(job) = env.state.store_of(doc).and_then(job_of) else {
        note(ui, env, &env.texts.get("panel-fold-editor-loading"));
        return;
    };
    let assets = env.state.assets_of(AssetKind::FoldScheme).unwrap_or(&[]);
    for info in assets {
        if env.state.fold_scheme(&info.reference.id).is_none() {
            out.push(Out::LoadFoldScheme(info.reference.id.clone()));
        }
    }
    let mut rows = model::rows(job, assets, |id| env.state.fold_scheme(id).flatten());
    // Built-in schemes are listed under their name in the interface language.
    for row in &mut rows {
        if row.layer == Layer::Builtin {
            row.name = env
                .texts
                .library_name(LibraryLayer::Builtin, row.id.as_str(), &row.name);
        }
    }
    let view = env.state.view(doc);
    let target = model::target(
        job,
        view.map_or(&[][..], |v| v.selection.as_slice()),
        view.and_then(|v| v.active_layout),
    );
    let cx = Cx {
        env,
        doc,
        job,
        rows: &rows,
        target: target.as_ref(),
        writable: frame::writable(env),
        sent: std::cell::RefCell::new(None),
    };
    // A copy just made stays chosen, but until the job holds it the panel shows the target's.
    let shown = local
        .shown
        .clone()
        .filter(|id| rows.iter().any(|r| &r.id == id))
        .or_else(|| target.as_ref().map(|t| t.scheme().clone()));
    run_pending(&cx, &mut local, shown.as_ref(), out);
    keys(ui, &cx, &mut local, shown.as_ref(), out);

    ui.horizontal_top(|ui| {
        let height = ui.available_height();
        ui.allocate_ui(vec2(CATALOG_W, height), |ui| {
            ui.vertical(|ui| catalog(ui, &cx, &mut local, out));
        });
        ui.separator();
        // What is left once the folds column and the separator before it have their room.
        let gap = ui.spacing().item_spacing.x * 3.0 + space::S3;
        let middle = (ui.available_width() - FOLDS_W - gap).max(160.0);
        ui.allocate_ui(vec2(middle, height), |ui| {
            ui.vertical(|ui| sheet_column(ui, &cx, &mut local, shown.as_ref(), out));
        });
        ui.separator();
        ui.allocate_ui(vec2(FOLDS_W, height), |ui| {
            ScrollArea::vertical()
                .id_salt(("fold-editor-folds", doc.0))
                .show(ui, |ui| {
                    ui.vertical(|ui| folds_column(ui, &cx, &mut local, shown.as_ref(), out));
                });
        });
    });
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// A short note in the middle of the panel.
fn note(ui: &mut Ui, env: &Env<'_>, text: &str) {
    ui.add_space(space::S3);
    ui.vertical_centered(|ui| {
        ui.colored_label(env.t.text_secondary, text);
    });
}

fn run_pending(cx: &Cx<'_>, local: &mut Local, shown: Option<&AssetId>, out: &mut Vec<Out>) {
    for op in std::mem::take(&mut local.pending) {
        match op {
            Op::Apply => {
                if let (Some(target), Some(id)) = (cx.target, shown)
                    && cx.writable
                {
                    out.push(Out::Request(Box::new(model::apply(cx.doc, target, id))));
                }
            }
            Op::New => new_scheme(cx, local, out),
            Op::SaveToLibrary => open_save(cx, local, shown),
        }
    }
}

fn new_scheme(cx: &Cx<'_>, local: &mut Local, out: &mut Vec<Out>) {
    if !cx.writable {
        return;
    }
    let id = model::free_id(model::NEW_ID, model::taken(cx.job, cx.rows));
    let scheme = model::new_scheme(id.clone(), &cx.t("panel-fold-editor-new-name"));
    out.push(Out::Chain(model::create(cx.doc, cx.target, &scheme)));
    local.shown = Some(id);
    local.fold = None;
}

fn open_save(cx: &Cx<'_>, local: &mut Local, shown: Option<&AssetId>) {
    let Some((scheme, true)) = shown.and_then(|id| cx.scheme(id)) else {
        return;
    };
    local.save = Some(Save {
        source: scheme.id.clone(),
        id: model::library_id(&scheme.id),
        name: scheme.name.clone(),
        layer: LibraryLayer::User,
    });
}

fn keys(ui: &Ui, cx: &Cx<'_>, local: &mut Local, shown: Option<&AssetId>, out: &mut Vec<Out>) {
    let ctx = ui.ctx();
    if !inside(ui) {
        return;
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
        local.focus_search = true;
    }
    // The focus is read first: `is_text` takes the context's lock again.
    let focused = ctx.memory(egui::Memory::focused);
    if focused.is_some_and(|f| is_text(ctx, f)) {
        return;
    }
    let shown_rows: Vec<&Row> = cx.rows.iter().filter(|r| local.filter.matches(r)).collect();
    claim_key(ctx, Key::ArrowUp);
    claim_key(ctx, Key::ArrowDown);
    if let Some((scheme, copy)) = shown.and_then(|id| cx.scheme(id))
        && let Some(i) = local.fold
    {
        let scheme = scheme.clone();
        if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowUp)) {
            cx.change(local, &scheme, copy, &Change::Move(i, true), out);
            local.fold = Some(i.saturating_sub(1));
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowDown)) {
            cx.change(local, &scheme, copy, &Change::Move(i, false), out);
            local.fold = Some((i + 1).min(scheme.folds.len().saturating_sub(1)));
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete)) {
            cx.change(local, &scheme, copy, &Change::Remove(i), out);
            local.fold = None;
            return;
        }
    }
    if shown_rows.is_empty() {
        return;
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
        local.cursor = (local.cursor + 1).min(shown_rows.len() - 1);
        local.shown = Some(shown_rows[local.cursor].id.clone());
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
        local.cursor = local.cursor.saturating_sub(1).min(shown_rows.len() - 1);
        local.shown = Some(shown_rows[local.cursor].id.clone());
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
        local.pending.push(Op::Apply);
    }
}

/// The keyboard is on a widget inside the panel.
fn inside(ui: &Ui) -> bool {
    let ctx = ui.ctx();
    let area = ui.max_rect();
    ctx.memory(egui::Memory::focused)
        .and_then(|id| ctx.read_response(id))
        .is_some_and(|r| area.contains(r.rect.center()))
}

fn is_text(ctx: &egui::Context, id: Id) -> bool {
    egui::text_edit::TextEditState::load(ctx, id).is_some()
}

// --- catalog ----------------------------------------------------------------------------------

fn catalog(ui: &mut Ui, cx: &Cx<'_>, local: &mut Local, out: &mut Vec<Out>) {
    let search = ui.add(
        TextEdit::singleline(&mut local.filter.query)
            .hint_text(cx.t("panel-fold-editor-search"))
            .desired_width(f32::INFINITY),
    );
    search.widget_info(|| {
        WidgetInfo::labeled(Role::TextInput, true, cx.t("panel-fold-editor-search"))
    });
    if std::mem::take(&mut local.focus_search) {
        search.request_focus();
    }
    let (pages, grids) = model::choices(cx.rows);
    ui.horizontal_wrapped(|ui| {
        let any = cx.t("panel-fold-editor-filter-any");
        let label = ui.label(cx.t("panel-fold-editor-filter-pages"));
        ComboBox::from_id_salt(("fold-pages", cx.doc.0))
            .selected_text(local.filter.pages.map_or(any.clone(), |p| p.to_string()))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut local.filter.pages, None, &any);
                for p in &pages {
                    ui.selectable_value(&mut local.filter.pages, Some(*p), p.to_string());
                }
            })
            .response
            .labelled_by(label.id);
        let label = ui.label(cx.t("panel-fold-editor-filter-grid"));
        ComboBox::from_id_salt(("fold-grid", cx.doc.0))
            .selected_text(
                local
                    .filter
                    .grid
                    .map_or(any.clone(), |(c, r)| format!("{c} × {r}")),
            )
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut local.filter.grid, None, &any);
                for (c, r) in &grids {
                    ui.selectable_value(
                        &mut local.filter.grid,
                        Some((*c, *r)),
                        format!("{c} × {r}"),
                    );
                }
            })
            .response
            .labelled_by(label.id);
        let label = ui.label(cx.t("panel-fold-editor-filter-layer"));
        ComboBox::from_id_salt(("fold-layer", cx.doc.0))
            .selected_text(local.filter.layer.map_or(any.clone(), |l| cx.t(l.key())))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut local.filter.layer, None, &any);
                for layer in [Layer::Builtin, Layer::Team(0), Layer::User, Layer::Job] {
                    ui.selectable_value(&mut local.filter.layer, Some(layer), cx.t(layer.key()));
                }
            })
            .response
            .labelled_by(label.id);
    });
    ui.horizontal(|ui| {
        let can_apply = cx.target.is_some() && cx.writable;
        let apply = ui.add_enabled(
            can_apply,
            egui::Button::new(cx.t("panel-fold-editor-apply")),
        );
        let apply = if cx.target.is_none() {
            apply.on_disabled_hover_text(cx.t("panel-fold-editor-no-target"))
        } else {
            apply
        };
        if apply.clicked() {
            local.pending.push(Op::Apply);
        }
        if ui
            .add_enabled(
                cx.writable,
                egui::Button::new(cx.t("panel-fold-editor-new")),
            )
            .clicked()
        {
            local.pending.push(Op::New);
        }
    });
    if let Some(target) = cx.target
        && cx.scheme(target.scheme()).is_none()
        && !cx.rows.iter().any(|r| &r.id == target.scheme())
    {
        ui.colored_label(
            cx.env.t.warning,
            format!(
                "⚠ {}",
                cx.env.texts.fmt(
                    "panel-fold-editor-target-missing",
                    &[("id", target.scheme().as_str())]
                )
            ),
        );
    }
    ui.separator();
    let shown: Vec<&Row> = cx.rows.iter().filter(|r| local.filter.matches(r)).collect();
    if shown.is_empty() {
        note(ui, cx.env, &cx.t("panel-fold-editor-no-match"));
        return;
    }
    let current = local
        .shown
        .clone()
        .or_else(|| cx.target.map(|t| t.scheme().clone()));
    ui.scope_builder(
        UiBuilder::new()
            .accessibility_role(Role::List)
            .accessibility_label(cx.t("panel-fold-editor-catalog")),
        |ui| {
            ScrollArea::vertical()
                .id_salt(("fold-catalog", cx.doc.0))
                .show_rows(ui, ROW_H, shown.len(), |ui, range| {
                    for i in range {
                        let row = shown[i];
                        let selected = current.as_ref() == Some(&row.id) && !row.hidden;
                        let response = catalog_row(ui, cx, row, selected);
                        if response.clicked() {
                            local.shown = Some(row.id.clone());
                            local.cursor = i;
                            local.fold = None;
                        }
                        if response.double_clicked() {
                            local.shown = Some(row.id.clone());
                            local.pending.push(Op::Apply);
                        }
                    }
                });
        },
    );
    let _ = out;
}

fn catalog_row(ui: &mut Ui, cx: &Cx<'_>, row: &Row, selected: bool) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    let t = cx.env.t;
    let painter = ui.painter_at(rect);
    if selected {
        painter.rect_filled(rect, 3.0, t.surface_3);
    } else if response.hovered() {
        painter.rect_filled(rect, 3.0, t.surface_2);
    }
    // The pictogram of the fold sequence (U10).
    let icon = Rect::from_min_size(rect.min + vec2(4.0, 6.0), vec2(28.0, 28.0));
    if let Some(scheme) = &row.scheme {
        pictogram(&painter, icon, scheme, t.text_secondary);
    }
    let is_target = cx.target.is_some_and(|tg| tg.scheme() == &row.id) && !row.hidden;
    let colour = if row.hidden {
        t.border_strong
    } else {
        t.text_primary
    };
    let name = if is_target {
        format!("● {}", row.name)
    } else {
        row.name.clone()
    };
    painter.text(
        pos2(rect.left() + 40.0, rect.top() + 4.0),
        Align2::LEFT_TOP,
        &name,
        FontId::proportional(13.0),
        colour,
    );
    let mut detail = Vec::new();
    if let Some(jdf) = row.jdf() {
        detail.push(jdf.to_owned());
    }
    if let Some(p) = row.pages() {
        detail.push(cx.env.texts.fmt(
            "panel-fold-editor-pages",
            &[("pages", p.to_string().as_str())],
        ));
    }
    if let Some(g) = row.grid() {
        detail.push(format!("{} × {}", g.cols, g.rows));
    }
    detail.push(cx.t(row.layer.key()));
    if row.hidden {
        detail.push(cx.t("panel-fold-editor-hidden"));
    }
    let detail = detail.join(" · ");
    painter.text(
        pos2(rect.left() + 40.0, rect.top() + 21.0),
        Align2::LEFT_TOP,
        &detail,
        FontId::proportional(11.0),
        t.text_secondary,
    );
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &name));
    response
}

/// A small drawing of the grid with its fold lines in fold order.
fn pictogram(painter: &egui::Painter, rect: Rect, scheme: &FoldScheme, colour: Color32) {
    let cols = scheme.grid.cols.max(1);
    let rows = scheme.grid.rows.max(1);
    let cell = (rect.width() / cols as f32).min(rect.height() / rows as f32);
    let size = vec2(cell * cols as f32, cell * rows as f32);
    let r = Rect::from_center_size(rect.center(), size);
    painter.rect_stroke(r, 1.0, Stroke::new(1.0, colour), egui::StrokeKind::Inside);
    let Ok(layout) = model::plano(scheme, spork_engine::fold::SpineSide::Left) else {
        return;
    };
    for crease in &layout.creases {
        let strong = Stroke::new(1.5, colour);
        let (a, b) = crease_points(r, layout.grid, crease.axis, crease.line, crease.along);
        painter.line_segment([a, b], strong);
    }
}

/// The end points of a piece of a fold line in `rect`, which shows the sheet seen from above
/// (row 0 at the bottom).
fn crease_points(
    rect: Rect,
    grid: spork_model::common::Grid,
    axis: FoldAxis,
    line: u32,
    along: u32,
) -> (Pos2, Pos2) {
    let cw = rect.width() / grid.cols.max(1) as f32;
    let ch = rect.height() / grid.rows.max(1) as f32;
    match axis {
        FoldAxis::V => {
            let x = rect.left() + cw * line as f32;
            let y1 = rect.bottom() - ch * along as f32;
            (pos2(x, y1), pos2(x, y1 - ch))
        }
        FoldAxis::H => {
            let y = rect.bottom() - ch * line as f32;
            let x1 = rect.left() + cw * along as f32;
            (pos2(x1, y), pos2(x1 + cw, y))
        }
    }
}

// --- the flat sheet -------------------------------------------------------------------------------

fn sheet_column(
    ui: &mut Ui,
    cx: &Cx<'_>,
    local: &mut Local,
    shown: Option<&AssetId>,
    out: &mut Vec<Out>,
) {
    let Some(id) = shown else {
        note(ui, cx.env, &cx.t("panel-fold-editor-choose"));
        return;
    };
    let Some((scheme, _)) = cx.scheme(id) else {
        note(ui, cx.env, &cx.t("panel-fold-editor-loading-scheme"));
        return;
    };
    let scheme = scheme.clone();
    // The name gets a line of its own: a long name in a narrow column would run under the
    // buttons.
    ui.add(egui::Label::new(egui::RichText::new(cx.shown_name(&scheme)).strong()).truncate());
    ui.horizontal_wrapped(|ui| {
        let front = cx.t("panel-fold-editor-front");
        let back = cx.t("panel-fold-editor-back");
        ui.selectable_value(&mut local.back, false, front);
        ui.selectable_value(&mut local.back, true, back);
        if ui.button(cx.t("panel-fold-editor-show-3d")).clicked() {
            out.push(Out::Run(crate::commands::invocation::Invocation::new(
                "panel.fold_editor.show_3d",
            )));
        }
    });
    // The single steps need E2: the controls are there, greyed out.
    ui.horizontal(|ui| {
        let why = cx.t("ui-not-available");
        for key in [
            "panel-fold-editor-step-back",
            "panel-fold-editor-play",
            "panel-fold-editor-step-forward",
        ] {
            ui.add_enabled(false, egui::Button::new(cx.t(key)))
                .on_disabled_hover_text(&why);
        }
    });
    let spine = cx
        .target
        .map_or(spork_engine::fold::SpineSide::Left, |t| t.spine(cx.job));
    // On an error the last valid state is drawn with its own scheme: the grid and the panel
    // widths of the failing scheme need not match its layout.
    // The state is kept for the scheme simulated here. The one exception: a first change passed
    // the library scheme's sheet to its copy (`Cx::change`), and until the job holds the copy the
    // library scheme is still drawn; it does not take the sheet back.
    let handed_over = local
        .last_valid
        .as_ref()
        .is_some_and(|(for_id, _, _)| *for_id != scheme.id && local.shown.as_ref() == Some(for_id));
    let (drawn, error) = match model::plano(&scheme, spine) {
        Ok(layout) => {
            if !handed_over {
                local.last_valid = Some((scheme.id.clone(), scheme.clone(), layout.clone()));
            }
            (Some((scheme.clone(), layout)), None)
        }
        Err(error) => {
            let last = local
                .last_valid
                .as_ref()
                .filter(|(for_id, _, _)| *for_id == scheme.id)
                .map(|(_, s, l)| (s.clone(), l.clone()));
            (last, Some(error))
        }
    };
    if let Some(error) = &error {
        let (key, args) = model::error_text(error);
        let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
        ui.colored_label(cx.env.t.danger, cx.env.texts.fmt(key, &args));
    }
    let Some((drawn, layout)) = drawn else {
        return;
    };
    let grey = error.is_some();
    let picked = plano(ui, cx, &drawn, &layout, local.back, grey);
    if let Some((axis, line)) = picked
        && cx.writable
        && !grey
    {
        local.adding = Some(model_fold::Pending {
            fold: model::fold_at(scheme.grid, axis, line),
        });
    }
    legend(ui, cx);
    creases_list(ui, cx, &layout);
}

/// Draws the sheet; returns the line between cells that was clicked.
fn plano(
    ui: &mut Ui,
    cx: &Cx<'_>,
    scheme: &FoldScheme,
    layout: &FoldLayout,
    back: bool,
    grey: bool,
) -> Option<(FoldAxis, u32)> {
    let t = cx.env.t;
    let panels = Panels::of(scheme, model::PAGE);
    let total_w: f64 = panels.cols.iter().sum();
    let total_h: f64 = panels.rows.iter().sum();
    let avail = vec2(
        ui.available_width(),
        (ui.available_height() - 140.0).max(160.0),
    );
    let scale = (f64::from(avail.x) / total_w).min(f64::from(avail.y) / total_h) as f32 * 0.95;
    let size = vec2(total_w as f32 * scale, total_h as f32 * scale);
    let (outer, response) = ui.allocate_exact_size(avail, Sense::click());
    let rect = Rect::from_center_size(outer.center(), size);
    let painter = ui.painter_at(outer);
    // The sheet is paper in every look: it is drawn in the ink of marks, the last valid state
    // in a grey that holds on white.
    let ink = if grey {
        Color32::from_gray(160)
    } else {
        t.register
    };
    painter.rect_filled(rect, 0.0, t.paper);
    // Edges of the columns and rows; the back is the front turned over its vertical axis.
    let mut xs = vec![0.0f32];
    for w in &panels.cols {
        xs.push(xs.last().copied().unwrap_or(0.0) + *w as f32 * scale);
    }
    let mut ys = vec![0.0f32];
    for h in &panels.rows {
        ys.push(ys.last().copied().unwrap_or(0.0) + *h as f32 * scale);
    }
    let cols = layout.grid.cols;
    let rows = layout.grid.rows;
    // The x of the edge `i` of the front's columns on screen: the back view is the sheet turned
    // over its vertical axis, so the front's left edge is on the right.
    let edge_x = |i: usize| -> f32 {
        if back {
            rect.right() - xs[i]
        } else {
            rect.left() + xs[i]
        }
    };
    let cell_rect = |col: u32, row: u32| -> Rect {
        // `col` counts in the view; in the back view it lies over the front's column cols-1-col.
        let c = if back { cols - 1 - col } else { col } as usize;
        let x0 = edge_x(c);
        let x1 = edge_x(c + 1);
        let y1 = rect.bottom() - ys[row as usize];
        let y0 = rect.bottom() - ys[row as usize + 1];
        Rect::from_min_max(pos2(x0.min(x1), y0), pos2(x0.max(x1), y1))
    };
    ui.scope_builder(
        UiBuilder::new()
            .accessibility_role(Role::Table)
            .accessibility_label(cx.t("panel-fold-editor-sheet")),
        |ui| {
            for row in (0..rows).rev() {
                for col in 0..cols {
                    let cell = if back {
                        layout.back_at(col, row)
                    } else {
                        layout.front_at(col, row)
                    };
                    let r = cell_rect(col, row);
                    painter.rect_stroke(r, 0.0, Stroke::new(1.0, ink), egui::StrokeKind::Inside);
                    painter.text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        cell.folio.to_string(),
                        FontId::proportional((r.height() * 0.28).clamp(10.0, 36.0)),
                        ink,
                    );
                    head_triangle(&painter, r, cell.head, ink);
                    spine_edge(&painter, r, cell.spine, if grey { ink } else { t.accent });
                    let name = cell_name(cx, cell.folio, cell.head, cell.spine);
                    let id = Id::unique(("fold-cell", cx.doc.0, back, col, row));
                    let resp = ui.interact(r, id, Sense::hover());
                    resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, &name));
                }
            }
        },
    );
    // Fold lines of the front; seen from the back, valley and mountain change places.
    for crease in &layout.creases {
        let (a, b) = {
            let (col_line, along) = (crease.line, crease.along);
            match crease.axis {
                FoldAxis::V => {
                    let x = edge_x(col_line as usize);
                    let y1 = rect.bottom() - ys[along as usize];
                    let y0 = rect.bottom() - ys[along as usize + 1];
                    (pos2(x, y0), pos2(x, y1))
                }
                FoldAxis::H => {
                    let c = along as usize;
                    let y = rect.bottom() - ys[col_line as usize];
                    (pos2(edge_x(c), y), pos2(edge_x(c + 1), y))
                }
            }
        };
        let valley = matches!(crease.direction, FoldDirection::Over) != back;
        let colour = if grey { ink } else { t.accent };
        dashed(&painter, a, b, colour, valley);
        painter.text(
            a.lerp(b, 0.5) + vec2(4.0, -4.0),
            Align2::LEFT_BOTTOM,
            (crease.fold + 1).to_string(),
            FontId::proportional(11.0),
            colour,
        );
    }
    // A click near a line between cells picks it for a new fold.
    if !response.clicked() {
        return None;
    }
    let pos = response.interact_pointer_pos()?;
    let near = 6.0;
    for i in 1..cols as usize {
        if (pos.x - edge_x(i)).abs() < near && rect.y_range().contains(pos.y) {
            return Some((FoldAxis::V, i as u32));
        }
    }
    for (i, y) in ys.iter().enumerate().skip(1).take(rows as usize - 1) {
        if (pos.y - (rect.bottom() - y)).abs() < near && rect.x_range().contains(pos.x) {
            return Some((FoldAxis::H, i as u32));
        }
    }
    None
}

/// A dashed (valley) or dash-dotted (mountain) line.
fn dashed(painter: &egui::Painter, a: Pos2, b: Pos2, colour: Color32, valley: bool) {
    let stroke = Stroke::new(2.0, colour);
    let shapes = if valley {
        Shape::dashed_line(&[a, b], stroke, 6.0, 4.0)
    } else {
        Shape::dashed_line_with_offset(&[a, b], stroke, &[8.0, 2.0], &[3.0, 3.0], 0.0)
    };
    painter.extend(shapes);
}

/// The triangle at the head of a page: `R0` has the head at the top.
fn head_triangle(painter: &egui::Painter, r: Rect, head: Quadrant, colour: Color32) {
    let s = (r.width().min(r.height()) * 0.12).clamp(4.0, 12.0);
    let (tip, base) = match head {
        Quadrant::R0 => (r.center_top() + vec2(0.0, 4.0), vec2(s, 0.0)),
        Quadrant::R90 => (r.right_center() - vec2(4.0, 0.0), vec2(0.0, s)),
        Quadrant::R180 => (r.center_bottom() - vec2(0.0, 4.0), vec2(s, 0.0)),
        Quadrant::R270 => (r.left_center() + vec2(4.0, 0.0), vec2(0.0, s)),
    };
    let inward = (r.center() - tip).normalized() * s;
    let points = vec![tip, tip + inward + base, tip + inward - base];
    painter.add(Shape::convex_polygon(points, colour, Stroke::NONE));
}

/// The edge of a cell that lies at the spine, as a thick line.
fn spine_edge(painter: &egui::Painter, r: Rect, edge: Edge, colour: Color32) {
    let (a, b) = match edge {
        Edge::Top => (r.left_top(), r.right_top()),
        Edge::Bottom => (r.left_bottom(), r.right_bottom()),
        Edge::Left => (r.left_top(), r.left_bottom()),
        Edge::Right => (r.right_top(), r.right_bottom()),
    };
    painter.line_segment([a, b], Stroke::new(4.0, colour));
}

/// "Seite 5, Kopf oben, Bund links".
fn cell_name(cx: &Cx<'_>, folio: u32, head: Quadrant, spine: Edge) -> String {
    let head = cx.t(match head {
        Quadrant::R0 => "panel-fold-editor-side-top",
        Quadrant::R90 => "panel-fold-editor-side-right",
        Quadrant::R180 => "panel-fold-editor-side-bottom",
        Quadrant::R270 => "panel-fold-editor-side-left",
    });
    let spine = cx.t(match spine {
        Edge::Top => "panel-fold-editor-side-top",
        Edge::Right => "panel-fold-editor-side-right",
        Edge::Bottom => "panel-fold-editor-side-bottom",
        Edge::Left => "panel-fold-editor-side-left",
    });
    cx.env.texts.fmt(
        "panel-fold-editor-cell",
        &[
            ("page", folio.to_string().as_str()),
            ("head", head.as_str()),
            ("spine", spine.as_str()),
        ],
    )
}

fn legend(ui: &mut Ui, cx: &Cx<'_>) {
    ui.horizontal_wrapped(|ui| {
        let t = cx.env.t;
        for (valley, key) in [
            (true, "panel-fold-editor-legend-valley"),
            (false, "panel-fold-editor-legend-mountain"),
        ] {
            let (rect, _) = ui.allocate_exact_size(vec2(28.0, 12.0), Sense::hover());
            dashed(
                ui.painter(),
                rect.left_center(),
                rect.right_center(),
                t.accent,
                valley,
            );
            ui.label(cx.t(key));
        }
        let (rect, _) = ui.allocate_exact_size(vec2(28.0, 12.0), Sense::hover());
        ui.painter().line_segment(
            [rect.left_center(), rect.right_center()],
            Stroke::new(4.0, t.accent),
        );
        ui.label(cx.t("panel-fold-editor-legend-spine"));
        ui.label(format!("▲ {}", cx.t("panel-fold-editor-legend-head")));
    });
}

/// The fold lines as a list for the screen reader: "Falz 1, senkrecht, Talfalz".
fn creases_list(ui: &mut Ui, cx: &Cx<'_>, layout: &FoldLayout) {
    let mut folds: Vec<(u32, FoldAxis, FoldDirection)> = layout
        .creases
        .iter()
        .map(|c| (c.fold, c.axis, c.direction))
        .collect();
    folds.sort_by_key(|f| f.0);
    folds.dedup_by_key(|f| f.0);
    ui.scope_builder(
        UiBuilder::new()
            .accessibility_role(Role::List)
            .accessibility_label(cx.t("panel-fold-editor-creases")),
        |ui| {
            for (fold, axis, direction) in folds {
                let text = cx.env.texts.fmt(
                    "panel-fold-editor-crease",
                    &[
                        ("n", (fold + 1).to_string().as_str()),
                        ("axis", cx.t(axis_key(axis)).as_str()),
                        ("direction", cx.t(direction_key(direction)).as_str()),
                    ],
                );
                let (rect, resp) = ui.allocate_exact_size(vec2(1.0, 1.0), Sense::hover());
                let _ = rect;
                resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));
            }
        },
    );
}

fn add_popover(
    ui: &mut Ui,
    cx: &Cx<'_>,
    local: &mut Local,
    scheme: &FoldScheme,
    copy: bool,
    mut pending: model_fold::Pending,
    out: &mut Vec<Out>,
) {
    let mut close = false;
    egui::Frame::popup(ui.style()).show(ui, |ui| {
        ui.strong(cx.t("panel-fold-editor-add-title"));
        fold_fields(ui, cx, &mut pending.fold, ("add", 0));
        if let FoldPosition::Fraction { value } = &mut pending.fold.at {
            ui.horizontal(|ui| {
                let label = ui.label(cx.t("panel-fold-editor-position"));
                ui.add(
                    egui::DragValue::new(value)
                        .range(0.0..=1.0)
                        .speed(0.01)
                        .max_decimals(4),
                )
                .labelled_by(label.id);
            });
        }
        ui.horizontal(|ui| {
            if ui.button(cx.t("panel-fold-editor-add")).clicked() {
                cx.change(local, scheme, copy, &Change::Add(pending.fold), out);
                close = true;
            }
            if ui.button(cx.t("panel-fold-editor-cancel")).clicked() {
                close = true;
            }
        });
    });
    local.adding = (!close).then_some(pending);
}

/// The fields of one fold, editing `fold` in place. Returns whether something changed.
fn fold_fields(
    ui: &mut Ui,
    cx: &Cx<'_>,
    fold: &mut spork_model::marks::Fold,
    salt: (&str, usize),
) -> bool {
    let before = *fold;
    egui::Grid::new(("fold-fields", salt))
        .num_columns(2)
        .show(ui, |ui| {
            let label = ui.label(cx.t("panel-fold-editor-axis"));
            ComboBox::from_id_salt(("fold-axis", salt))
                .selected_text(cx.t(axis_key(fold.axis)))
                .show_ui(ui, |ui| {
                    for axis in [FoldAxis::V, FoldAxis::H] {
                        ui.selectable_value(&mut fold.axis, axis, cx.t(axis_key(axis)));
                    }
                })
                .response
                .labelled_by(label.id);
            ui.end_row();
            let label = ui.label(cx.t("panel-fold-editor-direction"));
            ComboBox::from_id_salt(("fold-direction", salt))
                .selected_text(cx.t(direction_key(fold.direction)))
                .show_ui(ui, |ui| {
                    for d in [FoldDirection::Over, FoldDirection::Under] {
                        ui.selectable_value(&mut fold.direction, d, cx.t(direction_key(d)));
                    }
                })
                .response
                .labelled_by(label.id);
            ui.end_row();
            let label = ui.label(cx.t("panel-fold-editor-part"));
            ComboBox::from_id_salt(("fold-part", salt))
                .selected_text(cx.t(part_key(fold.which)))
                .show_ui(ui, |ui| {
                    for p in [FoldPart::First, FoldPart::Second] {
                        ui.selectable_value(&mut fold.which, p, cx.t(part_key(p)));
                    }
                })
                .response
                .labelled_by(label.id);
            ui.end_row();
        });
    *fold != before
}

fn axis_key(axis: FoldAxis) -> &'static str {
    match axis {
        FoldAxis::V => "panel-fold-editor-axis-v",
        FoldAxis::H => "panel-fold-editor-axis-h",
    }
}

fn direction_key(direction: FoldDirection) -> &'static str {
    match direction {
        FoldDirection::Over => "panel-fold-editor-direction-over",
        FoldDirection::Under => "panel-fold-editor-direction-under",
    }
}

fn part_key(part: FoldPart) -> &'static str {
    match part {
        FoldPart::First => "panel-fold-editor-part-first",
        FoldPart::Second => "panel-fold-editor-part-second",
    }
}

// --- fold sequence and properties ---------------------------------------------------------------

fn folds_column(
    ui: &mut Ui,
    cx: &Cx<'_>,
    local: &mut Local,
    shown: Option<&AssetId>,
    out: &mut Vec<Out>,
) {
    let Some((scheme, copy)) = shown.and_then(|id| cx.scheme(id)) else {
        return;
    };
    let scheme = scheme.clone();
    let mut saving = None;
    if let Some(save) = local.save.clone() {
        if save.source == scheme.id {
            saving = save_page(ui, cx, local, save);
            ui.separator();
        } else {
            local.save = None;
        }
    }
    switch_banner(ui, cx, local, out);
    let others = model::other_users(cx.job, &scheme.id, cx.target);
    if copy && others > 0 {
        ui.colored_label(
            cx.env.t.warning,
            cx.env.texts.fmt(
                "panel-fold-editor-also-changes",
                &[("count", others.to_string().as_str())],
            ),
        );
    }
    ui.add_enabled_ui(cx.writable, |ui| {
        ui.strong(cx.t("panel-fold-editor-sequence"));
        ui.scope_builder(
            UiBuilder::new()
                .accessibility_role(Role::List)
                .accessibility_label(cx.t("panel-fold-editor-sequence")),
            |ui| {
                for i in 0..scheme.folds.len() {
                    fold_row(ui, cx, local, &scheme, copy, i, out);
                }
            },
        );
        // Adding works also while the scheme does not simulate (a fold is missing): the sheet
        // then offers no lines to click.
        if let Some(pending) = local.adding.clone() {
            add_popover(ui, cx, local, &scheme, copy, pending, out);
        } else if ui.button(cx.t("panel-fold-editor-add-fold")).clicked() {
            local.adding = Some(model_fold::Pending {
                fold: model::new_fold(scheme.grid),
            });
        }
        ui.separator();
        ui.strong(cx.t("panel-fold-editor-properties"));
        properties(ui, cx, local, &scheme, copy, out);
    });
    // A field below the save page commits its edit when the click on "Speichern" takes its
    // focus: the library gets the scheme with that edit.
    if let Some((id, name, layer)) = saving {
        let edited = cx
            .sent
            .borrow()
            .as_ref()
            .filter(|s| s.copy == scheme.id)
            .map(|s| s.changed.clone());
        let saved = edited.unwrap_or_else(|| scheme.clone());
        save_asset(ui, cx, local, &saved, id, name, layer, out);
    }
    if copy {
        ui.add_space(space::S2);
        if ui
            .add_enabled(
                cx.writable,
                egui::Button::new(cx.t("panel-fold-editor-save-to-library")),
            )
            .clicked()
        {
            local.pending.push(Op::SaveToLibrary);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fold_row(
    ui: &mut Ui,
    cx: &Cx<'_>,
    local: &mut Local,
    scheme: &FoldScheme,
    copy: bool,
    i: usize,
    out: &mut Vec<Out>,
) {
    let fold = scheme.folds[i];
    let selected = local.fold == Some(i);
    let name = cx.env.texts.fmt(
        "panel-fold-editor-fold",
        &[("n", (i + 1).to_string().as_str())],
    );
    ui.scope_builder(
        UiBuilder::new()
            .accessibility_role(Role::Group)
            .accessibility_label(name),
        |ui| fold_row_body(ui, cx, local, scheme, copy, i, fold, selected, out),
    );
}

#[allow(clippy::too_many_arguments)]
fn fold_row_body(
    ui: &mut Ui,
    cx: &Cx<'_>,
    local: &mut Local,
    scheme: &FoldScheme,
    copy: bool,
    i: usize,
    fold: spork_model::marks::Fold,
    selected: bool,
    out: &mut Vec<Out>,
) {
    egui::Frame::NONE
        .fill(if selected {
            cx.env.t.surface_3
        } else {
            Color32::TRANSPARENT
        })
        .inner_margin(4.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let label = cx.env.texts.fmt(
                    "panel-fold-editor-fold",
                    &[("n", (i + 1).to_string().as_str())],
                );
                if ui.selectable_label(selected, &label).clicked() {
                    local.fold = Some(i);
                }
                let spine = scheme.spine_fold_index == u32::try_from(i).ok();
                if ui
                    .radio(spine, cx.t("panel-fold-editor-spine"))
                    .on_hover_text(cx.t("panel-fold-editor-spine-hint"))
                    .clicked()
                {
                    cx.change(local, scheme, copy, &Change::Spine(i), out);
                }
                if ui
                    .small_button("↑")
                    .on_hover_text(cx.t("panel-fold-editor-up"))
                    .clicked()
                {
                    cx.change(local, scheme, copy, &Change::Move(i, true), out);
                }
                if ui
                    .small_button("↓")
                    .on_hover_text(cx.t("panel-fold-editor-down"))
                    .clicked()
                {
                    cx.change(local, scheme, copy, &Change::Move(i, false), out);
                }
                if ui
                    .small_button("✕")
                    .on_hover_text(cx.t("panel-fold-editor-remove"))
                    .clicked()
                {
                    cx.change(local, scheme, copy, &Change::Remove(i), out);
                    local.fold = None;
                }
            });
            let mut edited = fold;
            if fold_fields(ui, cx, &mut edited, ("row", i)) {
                let change = if edited.axis != fold.axis {
                    Change::Axis(i, edited.axis)
                } else if edited.direction != fold.direction {
                    Change::Direction(i, edited.direction)
                } else {
                    Change::Part(i, edited.which)
                };
                cx.change(local, scheme, copy, &change, out);
            }
            ui.horizontal(|ui| {
                let label = ui.label(cx.t("panel-fold-editor-position"));
                let (current, absolute) = match fold.at {
                    FoldPosition::Fraction { value } => (format_fraction(value), false),
                    FoldPosition::Absolute { offset } => (offset.to_string(), true),
                };
                let hint = if absolute { "10mm" } else { "0.5" };
                if let Some(text) =
                    text_field(ui, local, &format!("at-{i}"), &current, hint, &label)
                    && let Some(at) = parse_position(&text, absolute)
                {
                    cx.change(local, scheme, copy, &Change::At(i, at), out);
                }
                let mut abs = absolute;
                if ui
                    .checkbox(&mut abs, cx.t("panel-fold-editor-absolute"))
                    .changed()
                {
                    let at = if abs {
                        FoldPosition::Absolute {
                            offset: Length::mm(0.0),
                        }
                    } else {
                        FoldPosition::Fraction { value: 0.5 }
                    };
                    cx.change(local, scheme, copy, &Change::At(i, at), out);
                }
            });
        });
}

fn format_fraction(value: f64) -> String {
    let text = format!("{value:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// A position typed into the field: a share from 0 to 1, or a length with its unit.
fn parse_position(text: &str, absolute: bool) -> Option<FoldPosition> {
    let text = text.trim();
    if absolute {
        let offset: Length = text.parse().ok()?;
        return Some(FoldPosition::Absolute { offset });
    }
    let value: f64 = text.replace(',', ".").parse().ok()?;
    (0.0..=1.0)
        .contains(&value)
        .then_some(FoldPosition::Fraction { value })
}

fn properties(
    ui: &mut Ui,
    cx: &Cx<'_>,
    local: &mut Local,
    scheme: &FoldScheme,
    copy: bool,
    out: &mut Vec<Out>,
) {
    egui::Grid::new(("fold-properties", cx.doc.0))
        .num_columns(2)
        .show(ui, |ui| {
            let label = ui.label(cx.t("panel-fold-editor-name"));
            if let Some(text) = text_field(ui, local, "name", &scheme.name, "", &label)
                && !text.trim().is_empty()
            {
                cx.change(
                    local,
                    scheme,
                    copy,
                    &Change::Name(text.trim().to_owned()),
                    out,
                );
            }
            ui.end_row();
            let number =
                |ui: &mut Ui, local: &mut Local, key: &str, value: u32, out: &mut Vec<Out>| {
                    let label = ui.label(cx.t(&format!("panel-fold-editor-field-{key}")));
                    if let Some(text) = text_field(ui, local, key, &value.to_string(), "", &label)
                        && let Ok(n) = text.trim().parse::<u32>()
                        && n >= 1
                    {
                        let change = match key {
                            "pages" => Change::Pages(n),
                            "cols" => Change::Cols(n),
                            _ => Change::Rows(n),
                        };
                        cx.change(local, scheme, copy, &change, out);
                    }
                    ui.end_row();
                };
            number(ui, local, "pages", scheme.pages, out);
            number(ui, local, "cols", scheme.grid.cols, out);
            number(ui, local, "rows", scheme.grid.rows, out);
            let label = ui.label(cx.t("panel-fold-editor-jdf"));
            let current = scheme.jdf_name.clone().unwrap_or_default();
            if let Some(text) = text_field(ui, local, "jdf", &current, "F16-7", &label) {
                cx.change(local, scheme, copy, &Change::Jdf(text), out);
            }
            ui.end_row();
            ui.label(cx.t("panel-fold-editor-panels"));
            let panels = if scheme.panels.is_empty() {
                cx.t("panel-fold-editor-panels-equal")
            } else {
                scheme
                    .panels
                    .iter()
                    .map(|p| {
                        let w = match p.width {
                            spork_model::marks::PanelWidth::Equal => {
                                cx.t("panel-fold-editor-panels-equal")
                            }
                            spork_model::marks::PanelWidth::Shorter { by } => cx.env.texts.fmt(
                                "panel-fold-editor-panels-shorter",
                                &[("by", by.to_string().as_str())],
                            ),
                            spork_model::marks::PanelWidth::Fixed { width } => cx.env.texts.fmt(
                                "panel-fold-editor-panels-fixed",
                                &[("width", width.to_string().as_str())],
                            ),
                        };
                        format!("{}: {w}", p.panel + 1)
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            ui.label(panels);
            ui.end_row();
        });
}

/// A text field that sends its text when it loses the keyboard. A draft of a field that lost
/// the keyboard while it was not drawn is dropped.
fn text_field(
    ui: &mut Ui,
    local: &mut Local,
    key: &str,
    current: &str,
    hint: &str,
    label: &egui::Response,
) -> Option<String> {
    let mut text = local
        .edits
        .get(key)
        .cloned()
        .unwrap_or_else(|| current.to_owned());
    let response = ui
        .add(
            TextEdit::singleline(&mut text)
                .hint_text(hint)
                .desired_width(120.0),
        )
        .labelled_by(label.id);
    if response.changed() {
        local.edits.insert(key.to_owned(), text.clone());
    }
    if !response.lost_focus() {
        if !response.has_focus() && local.edits.remove(key).is_some() {
            ui.ctx().request_repaint();
        }
        return None;
    }
    local.edits.remove(key);
    let cancelled = ui.input(|i| i.key_pressed(Key::Escape));
    (!cancelled && text != current).then_some(text)
}

// --- saving into the library ----------------------------------------------------------------------

fn save_page(
    ui: &mut Ui,
    cx: &Cx<'_>,
    local: &mut Local,
    mut save: Save,
) -> Option<(AssetId, String, LibraryLayer)> {
    ui.strong(cx.t("panel-fold-editor-save-title"));
    let mut saving = None;
    let mut close = false;
    egui::Grid::new(("fold-save", cx.doc.0))
        .num_columns(2)
        .show(ui, |ui| {
            let label = ui.label(cx.t("panel-fold-editor-save-id"));
            ui.add(TextEdit::singleline(&mut save.id).desired_width(180.0))
                .labelled_by(label.id);
            ui.end_row();
            let label = ui.label(cx.t("panel-fold-editor-name"));
            ui.add(TextEdit::singleline(&mut save.name).desired_width(180.0))
                .labelled_by(label.id);
            ui.end_row();
            ui.label(cx.t("panel-fold-editor-save-layer"));
            ComboBox::from_id_salt(("fold-save-layer", cx.doc.0))
                .selected_text(cx.t(Layer::of(save.layer).key()))
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut save.layer,
                        LibraryLayer::User,
                        cx.t(Layer::User.key()),
                    );
                    ui.selectable_value(
                        &mut save.layer,
                        LibraryLayer::Team(0),
                        cx.t(Layer::Team(0).key()),
                    );
                });
            ui.end_row();
        });
    let id = AssetId::new(save.id.trim());
    if id.is_err() {
        ui.colored_label(cx.env.t.danger, cx.t("panel-fold-editor-save-bad-id"));
    }
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                id.is_ok(),
                egui::Button::new(cx.t("panel-fold-editor-save")),
            )
            .clicked()
            && let Ok(id) = id
        {
            saving = Some((id, save.name.trim().to_owned(), save.layer));
            close = true;
        }
        if ui.button(cx.t("panel-fold-editor-cancel")).clicked() {
            close = true;
        }
    });
    local.save = (!close).then_some(save);
    saving
}

/// Sends the save of `scheme` to the library as `id` and remembers it for the switch.
#[allow(clippy::too_many_arguments)]
fn save_asset(
    ui: &Ui,
    cx: &Cx<'_>,
    local: &mut Local,
    scheme: &FoldScheme,
    id: AssetId,
    name: String,
    layer: LibraryLayer,
    out: &mut Vec<Out>,
) {
    let mut asset = scheme.clone();
    asset.id = id.clone();
    asset.name = name;
    let ticket = ticket(ui.ctx());
    out.push(Out::Library(LibraryOp::Save {
        asset: Box::new(spork_model::Asset::FoldScheme(asset)),
        layer,
        done: cx.t("panel-fold-editor-saved"),
        ticket: Some(ticket),
    }));
    local.saved = Some(Saved {
        copy: scheme.id.clone(),
        saved: id,
        layer,
        ticket,
        snapshot: scheme.clone(),
    });
}

/// A number for a save, unique in the program run.
fn ticket(ctx: &egui::Context) -> u64 {
    let id = Id::unique("fold-editor-ticket");
    ctx.data_mut(|d| {
        let n = d.get_temp_mut_or_default::<u64>(id);
        *n += 1;
        // Apart from the tickets of other editors.
        (1 << 40) + *n
    })
}

/// After a save went through: "Ziel auf das Bibliotheksschema umstellen?" with "Umstellen".
fn switch_banner(ui: &mut Ui, cx: &Cx<'_>, local: &mut Local, out: &mut Vec<Out>) {
    let Some(Saved {
        copy,
        saved,
        layer,
        ticket,
        snapshot,
    }) = local.saved.clone()
    else {
        return;
    };
    // The copy changed after the save: switching would drop those changes. Another copy in the
    // job under the saved id would stand in for the library's scheme.
    if cx.scheme(&copy).is_some_and(|(s, _)| *s != snapshot)
        || model::switch_shadowed(
            cx.job,
            cx.env.state.assets_of(AssetKind::FoldScheme).unwrap_or(&[]),
            &copy,
            &saved,
            layer,
        )
    {
        local.saved = None;
        return;
    }
    match cx.env.state.save_outcome(ticket) {
        Some(true) => {}
        Some(false) => {
            local.saved = None;
            return;
        }
        None => return,
    }
    let mut close = false;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.label(cx.t("panel-fold-editor-switch-question"));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    cx.writable,
                    egui::Button::new(cx.t("panel-fold-editor-switch")),
                )
                .clicked()
            {
                let name = cx
                    .scheme(&copy)
                    .map_or_else(|| saved.to_string(), |(s, _)| s.name.clone());
                let still_used = model::used_after_switch(cx.job, &copy, cx.target);
                out.push(Out::Chain(model::switch_to_library(
                    cx.doc, cx.target, &copy, &saved, &name, still_used,
                )));
                local.shown = Some(saved.clone());
                close = true;
            }
            if ui.button(cx.t("panel-fold-editor-keep")).clicked() {
                close = true;
            }
        });
    });
    if close {
        local.saved = None;
    }
}
