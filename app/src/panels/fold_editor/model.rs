// SPDX-License-Identifier: GPL-3.0-or-later

//! What the panel "Falzschema-Editor" works out without drawing (`docs/specs/ui/panels-domain.md`
//! 4): the target of the editor, the rows of the catalog and their filter, the requests of its
//! actions and the changes of a scheme.

use std::collections::BTreeMap;

use serde_json::Value;
use spork_engine::fold::{FoldError, FoldLayout, Panels, SpineSide, simulate_sized};
use spork_geom::Size;
use spork_model::common::Grid;
use spork_model::job::{Binding, ProductKind};
use spork_model::layout::Generator;
use spork_model::marks::{Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme};
use spork_model::{AssetId, EntityPath, Job, LayoutId, ProductId, PropertyPath};
use spork_session::{AssetInfo, Command, DocId, Label, LibraryLayer, Request, SelectionItem};

/// History text of every change of a scheme (`panels-domain.md` 1.3).
pub const LABEL: &str = "history-edit-fold-scheme";

/// Id of a scheme made with "Neu", before a suffix makes it unique.
pub const NEW_ID: &str = "job.fold.custom";

// --- target -----------------------------------------------------------------------------------

/// What "Anwenden" and the first change of a library scheme write to (4.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A folded product: product `/kind/fold`.
    Product {
        /// The product.
        id: ProductId,
        /// The scheme it names.
        scheme: AssetId,
    },
    /// A layout of folded signatures: layout `/generator/scheme`.
    Layout {
        /// The layout.
        id: LayoutId,
        /// The scheme it names.
        scheme: AssetId,
    },
}

impl Target {
    /// The scheme the target names.
    #[must_use]
    pub fn scheme(&self) -> &AssetId {
        match self {
            Self::Product { scheme, .. } | Self::Layout { scheme, .. } => scheme,
        }
    }

    /// The property that holds the scheme.
    #[must_use]
    pub fn path(&self) -> PropertyPath {
        match self {
            Self::Product { id, .. } => PropertyPath {
                target: EntityPath::Product { id: *id },
                pointer: "/kind/fold".to_owned(),
            },
            Self::Layout { id, .. } => PropertyPath {
                target: EntityPath::Layout { id: *id },
                pointer: "/generator/scheme".to_owned(),
            },
        }
    }

    /// Where the spine of the folded sheet lies when it is read.
    #[must_use]
    pub fn spine(&self, job: &Job) -> SpineSide {
        let product = match self {
            Self::Product { id, .. } => job.products.iter().find(|p| p.id == *id),
            Self::Layout { id, .. } => job
                .layouts
                .iter()
                .find(|l| l.id == *id)
                .and_then(|l| l.parts.first())
                .and_then(|part| job.part(*part))
                .map(|(product, _)| product),
        };
        product.map_or(SpineSide::Left, |p| {
            SpineSide::of(
                p.reading_direction,
                matches!(p.binding, Binding::HeadBind { .. }),
            )
        })
    }
}

/// The target of the editor: the first selected folded product, else the active layout when it
/// folds signatures. `None` leaves the editor a catalog.
#[must_use]
pub fn target(job: &Job, selection: &[SelectionItem], active: Option<LayoutId>) -> Option<Target> {
    let folded = selection.iter().find_map(|item| match item {
        SelectionItem::Product { id } => job.products.iter().find_map(|p| match &p.kind {
            ProductKind::Folded { fold } if p.id == *id => Some(Target::Product {
                id: p.id,
                scheme: fold.clone(),
            }),
            _ => None,
        }),
        _ => None,
    });
    if folded.is_some() {
        return folded;
    }
    let layout = job.layouts.iter().find(|l| Some(l.id) == active)?;
    match &layout.generator {
        Generator::Signature { scheme, .. } => Some(Target::Layout {
            id: layout.id,
            scheme: scheme.clone(),
        }),
        _ => None,
    }
}

/// How many layouts and products besides `target` name the scheme `id`: they change too when it
/// is changed in place (4.4).
#[must_use]
pub fn other_users(job: &Job, id: &AssetId, target: Option<&Target>) -> usize {
    let layouts = job.layouts.iter().filter(|l| {
        let named = match &l.generator {
            Generator::Signature {
                scheme,
                signature_plan,
                ..
            } => scheme == id || signature_plan.schemes().contains(id),
            _ => false,
        };
        named && !matches!(target, Some(Target::Layout { id: t, .. }) if *t == l.id)
    });
    let products = job.products.iter().filter(|p| {
        matches!(&p.kind, ProductKind::Folded { fold } if fold == id)
            && !matches!(target, Some(Target::Product { id: t, .. }) if *t == p.id)
    });
    layouts.count() + products.count()
}

/// Whether "Umstellen" from the copy `copy` to the scheme `saved`, saved in the library layer
/// `layer`, would reach another scheme: a different copy in the job holds the id (the job's copies
/// come before the library), or a higher layer of the library has a scheme with it.
#[must_use]
pub fn switch_shadowed(
    job: &Job,
    assets: &[AssetInfo],
    copy: &AssetId,
    saved: &AssetId,
    layer: LibraryLayer,
) -> bool {
    (saved != copy && job.overrides.fold_schemes.contains_key(saved))
        || assets
            .iter()
            .any(|a| a.reference.id == *saved && a.layer > layer)
}

/// Whether the scheme `id` is still named once "Umstellen" has pointed the target's scheme at the
/// library: by another layout or product, or by the target's own signature plan.
#[must_use]
pub fn used_after_switch(job: &Job, id: &AssetId, target: Option<&Target>) -> bool {
    let in_own_plan = match target {
        Some(Target::Layout { id: t, .. }) => job.layouts.iter().any(|l| {
            l.id == *t
                && matches!(&l.generator, Generator::Signature { signature_plan, .. }
                    if signature_plan.schemes().contains(id))
        }),
        _ => false,
    };
    in_own_plan || other_users(job, id, target) > 0
}

// --- catalog ----------------------------------------------------------------------------------

/// Where a scheme of the catalog comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    /// Shipped with the program.
    Builtin,
    /// A team folder, by position.
    Team(usize),
    /// The user's folder.
    User,
    /// A copy in the job (`/overrides/fold_schemes`).
    Job,
}

impl Layer {
    /// The layer of the library.
    #[must_use]
    pub fn of(layer: LibraryLayer) -> Self {
        match layer {
            LibraryLayer::Builtin => Self::Builtin,
            LibraryLayer::Team(i) => Self::Team(i),
            LibraryLayer::User => Self::User,
        }
    }

    /// The text key of the layer.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Builtin => "panel-fold-editor-layer-builtin",
            Self::Team(_) => "panel-fold-editor-layer-team",
            Self::User => "panel-fold-editor-layer-user",
            Self::Job => "panel-fold-editor-layer-job",
        }
    }
}

/// A row of the catalog.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Id.
    pub id: AssetId,
    /// Name.
    pub name: String,
    /// Layer.
    pub layer: Layer,
    /// A higher layer has a scheme with the same id.
    pub hidden: bool,
    /// The scheme, once it is loaded.
    pub scheme: Option<FoldScheme>,
}

impl Row {
    /// Pages of the scheme, once it is loaded.
    #[must_use]
    pub fn pages(&self) -> Option<u32> {
        self.scheme.as_ref().map(|s| s.pages)
    }

    /// Grid of the scheme, once it is loaded.
    #[must_use]
    pub fn grid(&self) -> Option<Grid> {
        self.scheme.as_ref().map(|s| s.grid)
    }

    /// JDF name of the scheme.
    #[must_use]
    pub fn jdf(&self) -> Option<&str> {
        self.scheme.as_ref().and_then(|s| s.jdf_name.as_deref())
    }
}

/// The rows of the catalog: the copies in the job first, then the schemes of the library in the
/// order the session lists them. `scheme` gives a library scheme once it is loaded.
#[must_use]
pub fn rows<'a>(
    job: &Job,
    assets: &[AssetInfo],
    scheme: impl Fn(&AssetId) -> Option<&'a FoldScheme>,
) -> Vec<Row> {
    let mut rows: Vec<Row> = job
        .overrides
        .fold_schemes
        .values()
        .map(|s| Row {
            id: s.id.clone(),
            name: s.name.clone(),
            layer: Layer::Job,
            hidden: false,
            scheme: Some(s.clone()),
        })
        .collect();
    for info in assets {
        let id = &info.reference.id;
        rows.push(Row {
            id: id.clone(),
            name: info.name.clone(),
            layer: Layer::of(info.layer),
            // A copy in the job with the same id takes the place of the library's.
            hidden: info.hidden || job.overrides.fold_schemes.contains_key(id),
            scheme: scheme(id).cloned(),
        });
    }
    rows
}

/// What the catalog is narrowed to (4.3 Nr. 1).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// Search text over name, id and JDF name.
    pub query: String,
    /// Pages.
    pub pages: Option<u32>,
    /// Columns × rows.
    pub grid: Option<(u32, u32)>,
    /// Layer; `Team` matches every team folder.
    pub layer: Option<Layer>,
}

impl Filter {
    /// Whether `row` passes. A row whose scheme is not loaded yet passes a filter of pages or
    /// grid only when that filter is off.
    #[must_use]
    pub fn matches(&self, row: &Row) -> bool {
        let query = self.query.trim().to_lowercase();
        let text = query.is_empty()
            || row.name.to_lowercase().contains(&query)
            || row.id.as_str().contains(&query)
            || row.jdf().is_some_and(|j| j.to_lowercase().contains(&query));
        let pages = self.pages.is_none_or(|p| row.pages() == Some(p));
        let grid = self
            .grid
            .is_none_or(|(c, r)| row.grid().is_some_and(|g| g.cols == c && g.rows == r));
        let layer = self.layer.is_none_or(|l| match (l, row.layer) {
            (Layer::Team(_), Layer::Team(_)) => true,
            (a, b) => a == b,
        });
        text && pages && grid && layer
    }
}

/// The page counts and grids the loaded schemes of the catalog have, for the filter lists.
#[must_use]
pub fn choices(rows: &[Row]) -> (Vec<u32>, Vec<(u32, u32)>) {
    let mut pages: Vec<u32> = rows.iter().filter_map(Row::pages).collect();
    pages.sort_unstable();
    pages.dedup();
    let mut grids: Vec<(u32, u32)> = rows
        .iter()
        .filter_map(Row::grid)
        .map(|g| (g.cols, g.rows))
        .collect();
    grids.sort_unstable();
    grids.dedup();
    (pages, grids)
}

// --- simulation -------------------------------------------------------------------------------

/// The text key of a fold error (`fold-error-<code>`) with its arguments.
#[must_use]
pub fn error_text(error: &FoldError) -> (&'static str, Vec<(&'static str, String)>) {
    match error {
        FoldError::Empty => ("fold-error-empty", Vec::new()),
        FoldError::Pages { named, cells } => (
            "fold-error-pages",
            vec![
                ("named", named.to_string()),
                ("pages", (2 * cells).to_string()),
            ],
        ),
        FoldError::Position { index } => {
            ("fold-error-position", vec![("n", (index + 1).to_string())])
        }
        FoldError::NotOneStack { stacks } => (
            "fold-error-not-one-stack",
            vec![("stacks", stacks.to_string())],
        ),
        FoldError::Spine { index } => ("fold-error-spine", vec![("n", (index + 1).to_string())]),
    }
}

/// Size of a page the sheet is drawn and simulated for (A4 portrait, points).
pub const PAGE: Size = Size { w: 595.0, h: 842.0 };

/// The final state of the scheme on the flat sheet (until E2 brings the single steps).
///
/// The scheme is simulated with the panels the editor draws (pages of [`PAGE`] with the
/// scheme's panel widths), as output does with the job's page size: absolute fold positions
/// and unequal panels are read the same way.
///
/// # Errors
/// Why the scheme cannot be folded.
pub fn plano(scheme: &FoldScheme, spine: SpineSide) -> Result<FoldLayout, FoldError> {
    simulate_sized(scheme, spine, &Panels::of(scheme, PAGE))
}

// --- requests ---------------------------------------------------------------------------------

fn set(doc: DocId, path: PropertyPath, value: Value) -> Request {
    Request::Dispatch {
        doc,
        command: Command::SetProperty { path, value },
        if_revision: None,
    }
}

fn set_job(doc: DocId, pointer: String, value: Value) -> Request {
    set(
        doc,
        PropertyPath {
            target: EntityPath::Job,
            pointer,
        },
        value,
    )
}

fn transaction(doc: DocId, name: &str, commands: Vec<Request>) -> Vec<Request> {
    let mut requests = vec![Request::BeginTx {
        doc,
        label: Some(Label::new(LABEL).arg("name", name)),
        if_revision: None,
    }];
    requests.extend(commands);
    requests.push(Request::CommitTx { doc });
    requests
}

fn value_of(scheme: &FoldScheme) -> Value {
    serde_json::to_value(scheme).unwrap_or(Value::Null)
}

/// "Anwenden": the target names `id` (one command with its standard text).
#[must_use]
pub fn apply(doc: DocId, target: &Target, id: &AssetId) -> Request {
    set(doc, target.path(), Value::String(id.to_string()))
}

/// A free id for a copy in the job: `base`, else `base-2`, `base-3` … `base` is cut short so
/// that it fits an id with its number (`AssetId` takes at most [`ID_MAX`] characters).
///
/// # Panics
/// When `base` is no id even when cut short (it starts with a character an id may not start
/// with, or holds one an id may not hold).
#[must_use]
pub fn free_id(base: &str, taken: impl Fn(&str) -> bool) -> AssetId {
    for n in 1_u32.. {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!("-{n}")
        };
        let room = ID_MAX.saturating_sub(suffix.len());
        let stem: String = base.chars().take(room).collect();
        let id = format!("{stem}{suffix}");
        if taken(&id) {
            continue;
        }
        match AssetId::new(id) {
            Ok(id) => return id,
            Err(e) => panic!("no id can be made from {base:?}: {e}"),
        }
    }
    unreachable!("the numbers do not run out")
}

/// The longest id `AssetId` takes.
pub const ID_MAX: usize = 128;

/// The id of the job's copy of the library scheme `id`: `job.<id>`, unique among the job's
/// copies and the schemes of the catalog.
#[must_use]
pub fn copy_id(id: &AssetId, taken: impl Fn(&str) -> bool) -> AssetId {
    free_id(&format!("job.{id}"), taken)
}

/// A change of `scheme`, which `changed` is the new state of (4.4).
///
/// - A copy in the job (`job_copy`) is written in place.
/// - A scheme of the library is never changed: its copy goes into the job under `copy`, named
///   `copy_name`, and the target, if any, names the copy, all in one step.
#[must_use]
pub fn edit(
    doc: DocId,
    target: Option<&Target>,
    changed: &FoldScheme,
    job_copy: bool,
    copy: &AssetId,
    copy_name: &str,
) -> Vec<Request> {
    if job_copy {
        let pointer = format!("/overrides/fold_schemes/{}", changed.id);
        return transaction(
            doc,
            &changed.name,
            vec![set_job(doc, pointer, value_of(changed))],
        );
    }
    let mut copied = changed.clone();
    copied.id = copy.clone();
    copied.name = copy_name.to_owned();
    let mut commands = vec![set_job(
        doc,
        format!("/overrides/fold_schemes/{copy}"),
        value_of(&copied),
    )];
    if let Some(target) = target {
        commands.push(apply(doc, target, copy));
    }
    transaction(doc, &copied.name, commands)
}

/// The scheme "Neu" makes: a sheet of two cells folded once in the middle (4.4).
#[must_use]
pub fn new_scheme(id: AssetId, name: &str) -> FoldScheme {
    FoldScheme {
        id,
        name: name.to_owned(),
        pages: 4,
        grid: Grid { cols: 2, rows: 1 },
        folds: vec![Fold {
            axis: FoldAxis::V,
            at: FoldPosition::Fraction { value: 0.5 },
            direction: FoldDirection::Over,
            which: FoldPart::Second,
        }],
        panels: Vec::new(),
        spine_fold_index: Some(0),
        jdf_name: None,
    }
}

/// "Neu": the new scheme goes into the job and the target, if any, names it.
#[must_use]
pub fn create(doc: DocId, target: Option<&Target>, scheme: &FoldScheme) -> Vec<Request> {
    let mut commands = vec![set_job(
        doc,
        format!("/overrides/fold_schemes/{}", scheme.id),
        value_of(scheme),
    )];
    if let Some(target) = target {
        commands.push(apply(doc, target, &scheme.id));
    }
    transaction(doc, &scheme.name, commands)
}

/// "Umstellen" after saving the job's copy `copy` into the library as `saved`: the target names
/// the library's scheme, and the copy leaves the job unless `still_used` (other layouts or
/// products still name it, and would lose their scheme).
#[must_use]
pub fn switch_to_library(
    doc: DocId,
    target: Option<&Target>,
    copy: &AssetId,
    saved: &AssetId,
    name: &str,
    still_used: bool,
) -> Vec<Request> {
    let mut commands = Vec::new();
    if let Some(target) = target {
        commands.push(apply(doc, target, saved));
    }
    if !still_used {
        commands.push(set_job(
            doc,
            format!("/overrides/fold_schemes/{copy}"),
            Value::Null,
        ));
    }
    transaction(doc, name, commands)
}

/// The id offered when a copy in the job is saved into the library: `user.` and the id without
/// `job.`.
#[must_use]
pub fn library_id(id: &AssetId) -> String {
    let bare = id.as_str().strip_prefix("job.").unwrap_or(id.as_str());
    format!("user.{bare}")
}

// --- changes of a scheme ------------------------------------------------------------------------

/// A change of the fold sequence or the properties of a scheme.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// Axis of fold `i`.
    Axis(usize, FoldAxis),
    /// Position of fold `i`.
    At(usize, FoldPosition),
    /// Direction of fold `i`.
    Direction(usize, FoldDirection),
    /// Moving part of fold `i`.
    Part(usize, FoldPart),
    /// Fold `i` forms the spine.
    Spine(usize),
    /// Fold `i` goes.
    Remove(usize),
    /// Fold `i` moves one place up (`true`) or down.
    Move(usize, bool),
    /// A fold is added at the end.
    Add(Fold),
    /// Name.
    Name(String),
    /// Pages.
    Pages(u32),
    /// Columns.
    Cols(u32),
    /// Rows.
    Rows(u32),
    /// JDF name; empty removes it.
    Jdf(String),
}

/// `change`, drawn against the folds as they were, applied after `earlier` changed their order:
/// the index follows its fold. `None` when the fold is gone.
#[must_use]
pub fn after(change: &Change, earlier: &Change) -> Option<Change> {
    let index = |i: usize| -> Option<usize> {
        match *earlier {
            Change::Remove(r) if i == r => None,
            Change::Remove(r) if i > r => Some(i - 1),
            Change::Move(m, up) => {
                let j = if up { m.checked_sub(1)? } else { m + 1 };
                Some(if i == m {
                    j
                } else if i == j {
                    m
                } else {
                    i
                })
            }
            _ => Some(i),
        }
    };
    Some(match change {
        Change::Axis(i, v) => Change::Axis(index(*i)?, *v),
        Change::At(i, v) => Change::At(index(*i)?, *v),
        Change::Direction(i, v) => Change::Direction(index(*i)?, *v),
        Change::Part(i, v) => Change::Part(index(*i)?, *v),
        Change::Spine(i) => Change::Spine(index(*i)?),
        Change::Remove(i) => Change::Remove(index(*i)?),
        Change::Move(i, up) => Change::Move(index(*i)?, *up),
        other => other.clone(),
    })
}

/// `scheme` with `change`; `None` when nothing changes.
#[must_use]
pub fn changed(scheme: &FoldScheme, change: &Change) -> Option<FoldScheme> {
    let mut s = scheme.clone();
    match change {
        Change::Axis(i, axis) => s.folds.get_mut(*i)?.axis = *axis,
        Change::At(i, at) => s.folds.get_mut(*i)?.at = *at,
        Change::Direction(i, direction) => s.folds.get_mut(*i)?.direction = *direction,
        Change::Part(i, part) => s.folds.get_mut(*i)?.which = *part,
        Change::Spine(i) => {
            if *i >= s.folds.len() {
                return None;
            }
            s.spine_fold_index = u32::try_from(*i).ok();
        }
        Change::Remove(i) => {
            if *i >= s.folds.len() {
                return None;
            }
            s.folds.remove(*i);
            // The spine fold keeps its fold; it is gone with it.
            s.spine_fold_index = match s.spine_fold_index.map(|k| k as usize) {
                Some(k) if k == *i => None,
                Some(k) if k > *i => u32::try_from(k - 1).ok(),
                other => other.and_then(|k| u32::try_from(k).ok()),
            };
        }
        Change::Move(i, up) => {
            let j = if *up { i.checked_sub(1)? } else { i + 1 };
            if j >= s.folds.len() || *i >= s.folds.len() {
                return None;
            }
            s.folds.swap(*i, j);
            s.spine_fold_index = s.spine_fold_index.map(|k| match k as usize {
                k if k == *i => u32::try_from(j).unwrap_or(0),
                k if k == j => u32::try_from(*i).unwrap_or(0),
                k => u32::try_from(k).unwrap_or(0),
            });
        }
        Change::Add(fold) => s.folds.push(*fold),
        Change::Name(name) => s.name.clone_from(name),
        Change::Pages(pages) => s.pages = *pages,
        Change::Cols(cols) => s.grid.cols = (*cols).max(1),
        Change::Rows(rows) => s.grid.rows = (*rows).max(1),
        Change::Jdf(jdf) => {
            let jdf = jdf.trim();
            s.jdf_name = (!jdf.is_empty()).then(|| jdf.to_owned());
        }
    }
    (s != *scheme).then_some(s)
}

/// A fold on the line between cells that a click on the plano chose: `line` is the column (for
/// `V`) or row (for `H`) the line lies before. The position is the share of the sheet before it.
#[must_use]
pub fn fold_at(grid: Grid, axis: FoldAxis, line: u32) -> Fold {
    let cells = match axis {
        FoldAxis::V => grid.cols,
        FoldAxis::H => grid.rows,
    }
    .max(1);
    Fold {
        axis,
        at: FoldPosition::Fraction {
            value: f64::from(line) / f64::from(cells),
        },
        direction: FoldDirection::Over,
        which: FoldPart::Second,
    }
}

/// The fold "Falz hinzufügen" starts with: across the middle line of the columns, else of the
/// rows; across the middle of the sheet when the grid has a single cell.
#[must_use]
pub fn new_fold(grid: Grid) -> Fold {
    if grid.cols >= 2 {
        fold_at(grid, FoldAxis::V, grid.cols / 2)
    } else if grid.rows >= 2 {
        fold_at(grid, FoldAxis::H, grid.rows / 2)
    } else {
        Fold {
            at: FoldPosition::Fraction { value: 0.5 },
            ..fold_at(grid, FoldAxis::V, 1)
        }
    }
}

/// The schemes of the job and the catalog, for unique ids.
pub fn taken<'a>(job: &'a Job, rows: &'a [Row]) -> impl Fn(&str) -> bool + 'a {
    move |id: &str| {
        job.overrides.fold_schemes.keys().any(|k| k.as_str() == id)
            || rows.iter().any(|r| r.id.as_str() == id)
    }
}

/// The scheme with id `id`: the job's copy, else the library's.
#[must_use]
pub fn scheme_of<'a>(
    job: &'a Job,
    rows: &'a [Row],
    id: &AssetId,
) -> Option<(&'a FoldScheme, bool)> {
    if let Some(s) = job.overrides.fold_schemes.get(id) {
        return Some((s, true));
    }
    rows.iter()
        .filter(|r| r.id == *id && !r.hidden)
        .find_map(|r| r.scheme.as_ref())
        .map(|s| (s, false))
}

/// Ids in a map, for tests and lookups.
#[must_use]
pub fn by_id(rows: &[Row]) -> BTreeMap<&AssetId, &Row> {
    rows.iter().map(|r| (&r.id, r)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use spork_model::AssetKind;
    use spork_model::AssetRef;

    fn id(s: &str) -> AssetId {
        AssetId::new(s).unwrap()
    }

    fn info(s: &str, layer: LibraryLayer) -> AssetInfo {
        AssetInfo {
            reference: AssetRef::new(AssetKind::FoldScheme, id(s)),
            layer,
            name: s.to_owned(),
            hidden: false,
            writable: false,
        }
    }

    fn scheme(s: &str, pages: u32, cols: u32, rows: u32) -> FoldScheme {
        let mut scheme = new_scheme(id(s), s);
        scheme.pages = pages;
        scheme.grid = Grid { cols, rows };
        scheme
    }

    fn job() -> Job {
        Job::new(spork_model::JobId(uuid::Uuid::nil()))
    }

    #[test]
    fn the_filter_of_pages_shows_only_schemes_with_those_pages() {
        let library = [scheme("fold.a", 16, 4, 2), scheme("fold.b", 8, 2, 2)];
        let assets = [
            info("fold.a", LibraryLayer::Builtin),
            info("fold.b", LibraryLayer::Builtin),
        ];
        let rows = rows(&job(), &assets, |i| library.iter().find(|s| s.id == *i));
        let filter = Filter {
            pages: Some(16),
            ..Filter::default()
        };
        let shown: Vec<_> = rows.iter().filter(|r| filter.matches(r)).collect();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].id, id("fold.a"));
        let filter = Filter {
            query: "B".into(),
            ..Filter::default()
        };
        assert_eq!(rows.iter().filter(|r| filter.matches(r)).count(), 1);
    }

    #[test]
    fn copies_in_the_job_come_first_and_hide_the_library_scheme_of_their_id() {
        let mut job = job();
        let copy = scheme("fold.a", 16, 4, 2);
        job.overrides.fold_schemes.insert(copy.id.clone(), copy);
        let rows = rows(&job, &[info("fold.a", LibraryLayer::Builtin)], |_| None);
        assert_eq!(rows[0].layer, Layer::Job);
        assert!(rows[1].hidden);
        assert!(scheme_of(&job, &rows, &id("fold.a")).unwrap().1);
    }

    #[test]
    fn the_copy_of_a_library_scheme_gets_a_free_job_id() {
        let taken = |s: &str| s == "job.fold.a" || s == "job.fold.a-2";
        assert_eq!(copy_id(&id("fold.a"), taken), id("job.fold.a-3"));
        assert_eq!(copy_id(&id("fold.b"), taken), id("job.fold.b"));
        assert_eq!(library_id(&id("job.fold.a")), "user.fold.a");
    }

    #[test]
    fn the_first_change_copies_and_points_the_target_at_the_copy() {
        let doc = DocId(1);
        let layout = LayoutId(uuid::Uuid::nil());
        let target = Target::Layout {
            id: layout,
            scheme: id("fold.a"),
        };
        let s = scheme("fold.a", 4, 2, 1);
        let changed = changed(&s, &Change::Direction(0, FoldDirection::Under)).unwrap();
        let requests = edit(
            doc,
            Some(&target),
            &changed,
            false,
            &id("job.fold.a"),
            "a (Auftrag)",
        );
        assert!(matches!(requests[0], Request::BeginTx { .. }));
        let pointers: Vec<_> = requests
            .iter()
            .filter_map(|r| match r {
                Request::Dispatch {
                    command: Command::SetProperty { path, .. },
                    ..
                } => Some(path.pointer.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            pointers,
            ["/overrides/fold_schemes/job.fold.a", "/generator/scheme"]
        );
        // A copy is written in place.
        let requests = edit(doc, Some(&target), &changed, true, &id("x"), "x");
        assert_eq!(requests.len(), 3);
    }

    #[test]
    fn switching_to_the_library_keeps_a_copy_others_still_name() {
        let doc = DocId(1);
        let target = Target::Layout {
            id: LayoutId(uuid::Uuid::nil()),
            scheme: id("job.fold.a"),
        };
        let pointers = |still_used| -> Vec<String> {
            switch_to_library(
                doc,
                Some(&target),
                &id("job.fold.a"),
                &id("user.fold.a"),
                "a",
                still_used,
            )
            .into_iter()
            .filter_map(|r| match r {
                Request::Dispatch {
                    command: Command::SetProperty { path, .. },
                    ..
                } => Some(path.pointer),
                _ => None,
            })
            .collect()
        };
        assert_eq!(
            pointers(false),
            ["/generator/scheme", "/overrides/fold_schemes/job.fold.a"]
        );
        assert_eq!(pointers(true), ["/generator/scheme"]);
    }

    #[test]
    fn removing_and_moving_folds_keeps_the_spine_on_its_fold() {
        let mut s = scheme("fold.a", 8, 2, 2);
        s.folds.push(fold_at(s.grid, FoldAxis::H, 1));
        s.spine_fold_index = Some(1);
        let moved = changed(&s, &Change::Move(1, true)).unwrap();
        assert_eq!(moved.spine_fold_index, Some(0));
        let removed = changed(&s, &Change::Remove(0)).unwrap();
        assert_eq!(removed.spine_fold_index, Some(0));
        let removed = changed(&s, &Change::Remove(1)).unwrap();
        assert_eq!(removed.spine_fold_index, None);
        assert!(changed(&s, &Change::Move(0, true)).is_none());
    }

    #[test]
    fn a_folded_product_in_the_selection_is_the_target_before_the_layout() {
        let mut job = job();
        let product = spork_model::job::Product::new(
            ProductId(uuid::Uuid::nil()),
            "Flyer",
            ProductKind::Folded {
                fold: id("fold.roll-6"),
            },
        );
        job.products.push_back(product);
        let selection = [SelectionItem::Product {
            id: ProductId(uuid::Uuid::nil()),
        }];
        assert_eq!(
            target(&job, &selection, None),
            Some(Target::Product {
                id: ProductId(uuid::Uuid::nil()),
                scheme: id("fold.roll-6"),
            })
        );
        assert_eq!(target(&job, &[], None), None);
    }

    #[test]
    fn the_flat_sheet_reads_an_absolute_fold_on_the_drawn_pages() {
        let mut s = scheme("fold.abs", 4, 2, 1);
        s.folds = vec![Fold {
            axis: FoldAxis::V,
            at: FoldPosition::Absolute {
                offset: spork_geom::Length::pt(PAGE.w),
            },
            direction: FoldDirection::Over,
            which: FoldPart::Second,
        }];
        s.spine_fold_index = Some(0);
        let layout = plano(&s, SpineSide::Left).expect("a fold on the middle of two pages");
        assert_eq!(layout.creases.len(), 1);
        assert_eq!(layout.creases[0].line, 1);
    }

    #[test]
    fn a_copy_the_target_plan_still_names_is_used_after_the_switch() {
        let layout_id = LayoutId(uuid::Uuid::nil());
        let target = Target::Layout {
            id: layout_id,
            scheme: id("job.fold.a"),
        };
        let with_plan = |plan: Value| {
            let generator: Generator = serde_json::from_value(serde_json::json!({
                "kind": "signature",
                "scheme": "job.fold.a",
                "signature_plan": plan,
            }))
            .expect("a generator");
            let mut job = job();
            job.layouts
                .push_back(spork_model::layout::Layout::new(layout_id, "L", generator));
            job
        };
        let named = with_plan(serde_json::json!({"kind": "manual", "schemes": ["job.fold.a"]}));
        assert_eq!(other_users(&named, &id("job.fold.a"), Some(&target)), 0);
        assert!(used_after_switch(&named, &id("job.fold.a"), Some(&target)));
        let not_named = with_plan(serde_json::json!({"kind": "manual", "schemes": []}));
        assert!(!used_after_switch(
            &not_named,
            &id("job.fold.a"),
            Some(&target)
        ));
    }

    #[test]
    fn the_first_selected_folded_product_is_the_target_behind_a_flat_one() {
        use spork_model::job::Product;
        let flat = ProductId::from(uuid::Uuid::from_u128(1));
        let folded = ProductId::from(uuid::Uuid::from_u128(2));
        let mut job = job();
        job.products
            .push_back(Product::new(flat, "Flyer", ProductKind::Flat));
        job.products.push_back(Product::new(
            folded,
            "Falzflyer",
            ProductKind::Folded {
                fold: id("fold.gate-8"),
            },
        ));
        let selection = [
            SelectionItem::Product { id: flat },
            SelectionItem::Product { id: folded },
        ];
        assert_eq!(
            target(&job, &selection, None),
            Some(Target::Product {
                id: folded,
                scheme: id("fold.gate-8"),
            })
        );
    }

    #[test]
    fn a_copy_of_a_long_id_is_cut_to_fit() {
        let long = "a".repeat(ID_MAX);
        let original = id(&long);
        let copy = copy_id(&original, |_| false);
        assert_eq!(copy.as_str().len(), ID_MAX);
        assert!(copy.as_str().starts_with("job.a"));
        let taken = copy.as_str().to_owned();
        let second = copy_id(&original, |s| s == taken);
        assert_eq!(second.as_str().len(), ID_MAX);
        assert!(second.as_str().ends_with("-2"), "{second}");
    }

    #[test]
    fn a_saved_id_another_copy_in_the_job_holds_is_shadowed() {
        let mut job = job();
        let copy = id("job.fold.cross-16");
        let other = new_scheme(id("haus.kreuz"), "Haus");
        job.overrides
            .fold_schemes
            .insert(other.id.clone(), other.clone());
        let user = LibraryLayer::User;
        assert!(switch_shadowed(&job, &[], &copy, &other.id, user));
        assert!(!switch_shadowed(&job, &[], &copy, &id("haus.neu"), user));
        // Saved under the copy's own id: the switch removes the copy, the library's scheme stays.
        job.overrides.fold_schemes.insert(copy.clone(), other);
        assert!(!switch_shadowed(&job, &[], &copy, &copy, user));
    }

    #[test]
    fn a_saved_id_a_higher_layer_holds_is_shadowed() {
        let job = job();
        let copy = id("job.fold.cross-16");
        let saved = id("haus.kreuz");
        let info = |layer| AssetInfo {
            reference: AssetRef {
                kind: AssetKind::FoldScheme,
                id: saved.clone(),
            },
            layer,
            name: "Haus".to_owned(),
            hidden: false,
            writable: true,
        };
        let team = LibraryLayer::Team(0);
        assert!(switch_shadowed(
            &job,
            &[info(LibraryLayer::User)],
            &copy,
            &saved,
            team
        ));
        assert!(switch_shadowed(
            &job,
            &[info(LibraryLayer::Team(1))],
            &copy,
            &saved,
            team
        ));
        assert!(!switch_shadowed(&job, &[info(team)], &copy, &saved, team));
        assert!(!switch_shadowed(
            &job,
            &[info(LibraryLayer::Builtin)],
            &copy,
            &saved,
            team
        ));
    }

    #[test]
    fn a_change_of_a_fold_follows_it_past_a_remove_or_a_move() {
        let at = FoldPosition::Fraction { value: 0.25 };
        assert_eq!(after(&Change::At(0, at), &Change::Remove(0)), None);
        assert_eq!(
            after(&Change::At(2, at), &Change::Remove(0)),
            Some(Change::At(1, at))
        );
        assert_eq!(
            after(&Change::At(0, at), &Change::Remove(1)),
            Some(Change::At(0, at))
        );
        assert_eq!(
            after(&Change::At(1, at), &Change::Move(1, true)),
            Some(Change::At(0, at))
        );
        assert_eq!(
            after(&Change::At(0, at), &Change::Move(1, true)),
            Some(Change::At(1, at))
        );
        assert_eq!(
            after(&Change::Name("x".into()), &Change::Remove(0)),
            Some(Change::Name("x".into()))
        );
    }
}
