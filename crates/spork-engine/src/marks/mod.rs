// SPDX-License-Identifier: GPL-3.0-or-later

//! Mark resolution (plan 5.13, `docs/specs/engine-marken.md`): the mark sets of the job and
//! the marks of each layout become placed marks on every sheet side.

mod draw;
mod strokes;
pub(crate) mod vars;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use spork_expr::{Chain, Context, DateTime, EvalOptions, Expression, MapContext, Value};
use spork_geom::{Anchor9, EPS, EffectiveBoxes, Point, Quadrant, Rect, Side, Size, Transform};
use spork_model::analysis::SourceMeta;
use spork_model::common::{LayoutId, PageId, PartId, SourceId};
use spork_model::compose::HeaderMarkFile;
use spork_model::imposed::{
    FoldLine, Line, MarkGeom, MarkOrigin, Path, PlacedMark, SourcePage, Stroke,
};
use spork_model::layout::{CornerSet, Layout, WorkStyle};
use spork_model::marks::{
    AnchorAt, MarkAnchor, MarkColor, MarkDef, MarkDefRef, MarkKind, MarkShift, PatchSource,
    RepeatRule, SheetFilter, SideFilter, SlotAnchor, Stacking,
};
use spork_model::{Issue, IssueCode, IssueLoc, Job, LibrarySnapshots, RenderContext, SheetKey};

use crate::data::{self, RecordVars, SheetData};
use crate::generator::SigPos;
use draw::{DrawCtx, Drawing, Fault};
use strokes::Seg;

/// Measures lines of text for marks (spec section 9).
pub trait TextMeasure: Send + Sync {
    /// Width, ascent and descent of `text` set in `font` at `size` points.
    fn line(&self, font: &str, size: f64, text: &str) -> LineMetrics;
}

/// Metrics of one line of text, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LineMetrics {
    /// Advance width.
    pub width: f64,
    /// Height above the baseline.
    pub ascent: f64,
    /// Depth below the baseline; negative.
    pub descent: f64,
}

/// Every character half an em wide, ascent 0.75 em, descent −0.25 em: for tests and for
/// callers without fonts.
#[derive(Clone, Copy, Debug, Default)]
pub struct MonoMeasure;

impl TextMeasure for MonoMeasure {
    fn line(&self, _font: &str, size: f64, text: &str) -> LineMetrics {
        let chars = u32::try_from(text.chars().count()).unwrap_or(u32::MAX);
        LineMetrics {
            width: 0.5 * size * f64::from(chars),
            ascent: 0.75 * size,
            descent: -0.25 * size,
        }
    }
}

/// The text measure a plan keeps; not part of what the plan is, so any two compare equal.
#[derive(Clone)]
pub(crate) struct Measure(pub Arc<dyn TextMeasure>);

impl fmt::Debug for Measure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Measure(..)")
    }
}

impl PartialEq for Measure {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// A slot of a sheet side as marks see it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Piece {
    /// Trim box on the sheet, before a free rotation.
    pub trim: Rect,
    /// Head direction.
    pub turn: Quadrant,
    /// Free rotation about the centre of the trim, if any.
    pub free: Option<Transform>,
    /// Sheet edge towards the spine.
    pub spine: Option<spork_geom::Edge>,
    /// Content: the clip of a placed page, before a free rotation.
    pub content: Option<Rect>,
    /// Logical page.
    pub page: Option<PageId>,
    /// Page number.
    pub folio: Option<u32>,
    /// Source page shown.
    pub source: Option<SourcePage>,
    /// Position in a signature; the index counts in the part.
    pub sig: Option<SigPos>,
    /// Running number in the layout.
    pub seq: Option<u64>,
    /// Corners with crop marks, on the sheet before a free rotation.
    pub crop: CornerSet,
}

impl Piece {
    /// Whether the slot shows a page or belongs to a signature.
    fn occupied(&self) -> bool {
        self.page.is_some() || self.sig.is_some()
    }

    /// `r`, given before the free rotation, on the sheet (its bounding box when turned).
    fn on_sheet(&self, r: Rect) -> Rect {
        self.free.map_or(r, |t| t.apply_rect(r))
    }

    /// What the trim covers on the sheet.
    fn footprint(&self) -> Rect {
        self.on_sheet(self.trim)
    }

    /// What neighbouring marks must keep clear of.
    fn obstacle(&self) -> Rect {
        self.on_sheet(self.content.unwrap_or(self.trim))
    }

    /// Content on the sheet, if the slot shows a page.
    fn content_on_sheet(&self) -> Option<Rect> {
        self.content.map(|c| self.on_sheet(c))
    }

    /// Before the free rotation, on the sheet → on the sheet.
    fn turn_free(&self, p: Point) -> Point {
        self.free.map_or(p, |t| t.apply(p))
    }

    /// Size of the page with the head up.
    fn page_size(&self) -> Size {
        let s = self.trim.size();
        if self.turn.is_sideways() {
            s.swapped()
        } else {
            s
        }
    }

    /// Page frame (head up, origin at the lower left of the trim) to the sheet before the
    /// free rotation.
    fn page_to_trim(&self) -> Transform {
        Transform::quadrant_in_place(self.turn, self.page_size())
            .then(Transform::translate(self.trim.x0, self.trim.y0))
    }

    /// Page frame to sheet: marks at a slot turn with it, freely too.
    fn page_to_sheet(&self) -> Transform {
        let t = self.page_to_trim();
        self.free.map_or(t, |f| t.then(f))
    }
}

/// The sheet marks are placed on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SheetCtx {
    pub key: SheetKey,
    pub part: Option<PartId>,
    pub index_in_part: u32,
    pub work_style: WorkStyle,
    pub paper: Rect,
    pub plate: Option<Rect>,
    pub printable: Rect,
    /// One form prints both sides.
    pub doubled: bool,
    /// The tile the sheet prints (tiling).
    pub tile: Option<crate::generator::Tile>,
}

/// One side of the sheet.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SideCtx<'a> {
    pub side: Side,
    pub pieces: &'a [Piece],
    pub folds: &'a [FoldLine],
    pub cuts: &'a [Line],
}

/// A mark with its origin.
#[derive(Clone, Debug, PartialEq)]
struct Mark {
    origin: MarkOrigin,
    def: MarkDef,
    /// The cutter registration mark this mark of a profile stands for: its visibility and
    /// shift apply as well (spec 7.14).
    gate: Option<Box<MarkDef>>,
    /// The piece of a slot it shows, from 1 (Spec VDP 4).
    piece: u32,
    /// It differs from piece to piece (Spec VDP 6).
    variable: bool,
    /// It uses the record of a piece: `data` or `record`.
    record: bool,
}

impl Mark {
    fn new(origin: MarkOrigin, def: MarkDef) -> Self {
        Self {
            origin,
            def,
            gate: None,
            piece: 1,
            variable: false,
            record: false,
        }
        .flagged()
    }

    /// Sets the flags from the definitions.
    fn flagged(mut self) -> Self {
        let paths: Vec<&[String]> = self.defs().flat_map(paths).collect();
        let record = paths.iter().any(|p| data::is_record_var(p));
        let variable = matches!(self.def.kind, MarkKind::Numbering { .. })
            || paths
                .iter()
                .any(|p| data::is_record_var(p) || *p == ["counter"]);
        self.record = record;
        self.variable = variable;
        self
    }

    /// The definition and the cutter registration mark it stands for.
    fn defs(&self) -> impl Iterator<Item = &MarkDef> {
        std::iter::once(&self.def).chain(self.gate.as_deref())
    }

    /// The mark, or for a cutter registration mark the marks of its profile (spec 7.14).
    fn expand(
        self,
        library: &LibrarySnapshots,
        loc: &IssueLoc,
        issues: &mut Vec<Issue>,
    ) -> Vec<Self> {
        let MarkKind::CutterRegistration { profile } = &self.def.kind else {
            return vec![self];
        };
        let Some(set) = library.mark_sets.get(profile) else {
            issues.push(
                Issue::new(IssueCode::PresetMissing, loc.clone()).arg("id", profile.as_str()),
            );
            return Vec::new();
        };
        let mut out = Vec::new();
        for r in &set.marks {
            match lookup(r, library) {
                Ok(def) if matches!(def.kind, MarkKind::CutterRegistration { .. }) => issues.push(
                    Issue::new(IssueCode::InvalidValue, loc.clone())
                        .arg("field", "profile")
                        .arg("reason", "a profile holds another cutter registration mark")
                        .arg("id", def.id.as_str()),
                ),
                Ok(def) => out.push(
                    Self {
                        origin: self.origin.clone(),
                        def,
                        gate: Some(Box::new(self.def.clone())),
                        piece: self.piece,
                        variable: false,
                        record: false,
                    }
                    .flagged(),
                ),
                Err(id) => {
                    issues.push(Issue::new(IssueCode::PresetMissing, loc.clone()).arg("id", id));
                }
            }
        }
        out
    }
}

/// The variable paths of the texts, data, condition and shift of a mark definition.
fn paths(def: &MarkDef) -> Vec<&[String]> {
    let mut out = match &def.kind {
        MarkKind::Text { template, .. } => template.variables(),
        MarkKind::Barcode { data, .. } => data.variables(),
        MarkKind::Collating { text: Some(t), .. } => t.variables(),
        _ => Vec::new(),
    };
    if let Some(c) = &def.visibility.condition {
        out.extend(c.variables());
    }
    if let Some(s) = &def.shift {
        for e in [&s.x, &s.y].into_iter().flatten() {
            out.extend(e.variables());
        }
    }
    out
}

/// What marks need of a layout.
#[derive(Clone, Debug, Default, PartialEq)]
struct LayoutInfo {
    name: String,
    press: String,
    paper: String,
    weight: f64,
    marks: Vec<Mark>,
    sheets: u32,
    signatures: u32,
    /// Pieces per slot (Spec VDP 4).
    items: u32,
    /// Marks left out on every sheet because they name a field the records lack.
    dropped: BTreeSet<MarkOrigin>,
}

/// What marks need of a part.
#[derive(Clone, Debug, Default, PartialEq)]
struct PartInfo {
    name: String,
    colors: String,
    paper: Option<spork_model::AssetId>,
    sheets: u32,
    signatures: u32,
}

/// Everything mark resolution needs beyond the sheet itself.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MarkData {
    measure: Measure,
    job_name: String,
    job_number: String,
    customer: String,
    user: String,
    now: DateTime,
    sets: Vec<Mark>,
    layouts: BTreeMap<LayoutId, LayoutInfo>,
    parts: BTreeMap<PartId, PartInfo>,
    files: BTreeMap<SourceId, String>,
    labels: BTreeMap<PageId, String>,
    /// Spot colours of each source page that has any.
    page_spots: BTreeMap<(SourceId, u32), Vec<String>>,
    /// CMYK alternates of the spot colours, the first definition in source order.
    alternates: BTreeMap<String, [f64; 4]>,
    /// CropBox of every page of each image and PDF mark file.
    forms: BTreeMap<String, Vec<EffectiveBoxes>>,
}

impl MarkData {
    /// Job data and the marks of the job's mark sets.
    pub(crate) fn new(
        job: &Job,
        library: &LibrarySnapshots,
        context: &RenderContext,
        measure: Arc<dyn TextMeasure>,
        issues: &mut Vec<Issue>,
    ) -> Self {
        let mut sets = Vec::new();
        for set_id in &job.mark_sets {
            let Some(set) = library.mark_sets.get(set_id) else {
                issues.push(
                    Issue::new(IssueCode::PresetMissing, IssueLoc::Job).arg("id", set_id.as_str()),
                );
                continue;
            };
            for (index, r) in (0u32..).zip(&set.marks) {
                match lookup(r, library) {
                    Ok(def) => {
                        let origin = MarkOrigin::Set {
                            set: set_id.clone(),
                            index,
                        };
                        sets.extend(Mark::new(origin, def).expand(library, &IssueLoc::Job, issues));
                    }
                    Err(id) => issues
                        .push(Issue::new(IssueCode::PresetMissing, IssueLoc::Job).arg("id", id)),
                }
            }
        }
        let parts = job
            .products
            .iter()
            .flat_map(|p| p.parts.iter())
            .map(|part| {
                let info = PartInfo {
                    name: part.name.clone(),
                    colors: part
                        .colors
                        .map(|c| format!("{}/{}", c.front, c.back))
                        .unwrap_or_default(),
                    paper: part.paper.clone(),
                    ..PartInfo::default()
                };
                (part.id, info)
            })
            .collect();
        let files = job
            .sources
            .iter()
            .map(|s| (s.id, file_name(&s.path_abs).to_owned()))
            .collect();
        let labels = job
            .pages
            .iter()
            .filter_map(|p| p.label.clone().map(|l| (p.id, l)))
            .collect();
        Self {
            measure: Measure(measure),
            job_name: job.meta.name.clone(),
            job_number: job.meta.order_number.clone(),
            customer: job.meta.customer.clone(),
            user: context.user.clone(),
            now: DateTime::from_unix(context.now, context.utc_offset_minutes),
            sets,
            layouts: BTreeMap::new(),
            parts,
            files,
            labels,
            page_spots: BTreeMap::new(),
            alternates: BTreeMap::new(),
            forms: BTreeMap::new(),
        }
    }

    /// Resolves the marks of `layout`, whose sheets belong to `part`.
    pub(crate) fn add_layout(
        &mut self,
        layout: &Layout,
        part: Option<PartId>,
        library: &LibrarySnapshots,
        issues: &mut Vec<Issue>,
    ) {
        let mut marks = Vec::new();
        for inst in layout.marks.iter().filter(|m| m.enabled) {
            let loc = IssueLoc::Mark {
                layout: layout.id,
                id: inst.id,
            };
            let def = match lookup(&inst.def, library) {
                Ok(def) => def,
                Err(id) => {
                    issues.push(Issue::new(IssueCode::PresetMissing, loc).arg("id", id));
                    continue;
                }
            };
            let def = if inst.overrides.is_empty() {
                def
            } else {
                match patched(&def, &inst.overrides) {
                    Ok(p) => p,
                    Err(reason) => {
                        issues.push(
                            Issue::new(IssueCode::InvalidValue, loc.clone())
                                .arg("field", "overrides")
                                .arg("reason", reason),
                        );
                        def
                    }
                }
            };
            let origin = MarkOrigin::Instance {
                layout: layout.id,
                id: inst.id,
            };
            let mark = Mark {
                piece: inst.piece.max(1),
                ..Mark::new(origin, def)
            };
            marks.extend(mark.expand(library, &loc, issues));
        }
        let press = layout
            .sheet
            .press
            .as_ref()
            .and_then(|id| library.presses.get(id))
            .map(|p| p.name.clone())
            .unwrap_or_default();
        let paper = layout
            .sheet
            .paper
            .as_ref()
            .or_else(|| part.and_then(|p| self.parts.get(&p)?.paper.as_ref()))
            .and_then(|id| library.papers.get(id));
        let info = self.layouts.entry(layout.id).or_default();
        info.name.clone_from(&layout.name);
        info.press = press;
        info.paper = paper.map(|p| p.name.clone()).unwrap_or_default();
        info.weight = paper.map_or(0.0, |p| p.weight_gsm);
        info.marks = marks;
        info.items = match layout.generator {
            spork_model::layout::Generator::CutStack { items_per_slot, .. } => {
                items_per_slot.max(1)
            }
            _ => 1,
        };
    }

    /// Leaves out the marks of `layout` and of the job's sets that name a field `fields`
    /// lacks, with one finding each (Spec VDP 5).
    pub(crate) fn check_fields(
        &mut self,
        layout: LayoutId,
        fields: &[String],
        issues: &mut Vec<Issue>,
    ) {
        let Some(info) = self.layouts.get_mut(&layout) else {
            return;
        };
        for mark in self.sets.iter().chain(&info.marks) {
            if info.dropped.contains(&mark.origin) {
                continue;
            }
            let missing = mark
                .defs()
                .flat_map(paths)
                .filter_map(data::field)
                .find(|f| !fields.contains(f));
            let Some(name) = missing else {
                continue;
            };
            let issue = match &mark.origin {
                MarkOrigin::Instance { layout, id } => Issue::new(
                    IssueCode::InvalidValue,
                    IssueLoc::Mark {
                        layout: *layout,
                        id: *id,
                    },
                ),
                _ => Issue::new(IssueCode::InvalidValue, IssueLoc::Layout { id: layout })
                    .arg("mark", mark.def.id.as_str()),
            };
            issues.push(issue.arg("field", "data").arg("name", name));
            info.dropped.insert(mark.origin.clone());
        }
    }

    /// Counts a sheet of `layout` and `part`.
    pub(crate) fn count_sheet(&mut self, layout: LayoutId, part: Option<PartId>) {
        self.layouts.entry(layout).or_default().sheets += 1;
        if let Some(p) = part.and_then(|p| self.parts.get_mut(&p)) {
            p.sheets += 1;
        }
    }

    /// Counts the signatures of `layout` and of `part`.
    pub(crate) fn count_signatures(&mut self, layout: LayoutId, part: Option<PartId>, n: u32) {
        self.layouts.entry(layout).or_default().signatures += n;
        if let Some(p) = part.and_then(|p| self.parts.get_mut(&p)) {
            p.signatures += n;
        }
    }

    /// Index of the sheet from 0 and number of sheets: in the part, without part in the layout.
    fn sheet_position(&self, sheet: &SheetCtx) -> (u32, u32) {
        match sheet.part.and_then(|p| self.parts.get(&p)) {
            Some(p) => (sheet.index_in_part, p.sheets),
            None => (
                sheet.key.index,
                self.layouts.get(&sheet.key.layout).map_or(0, |l| l.sheets),
            ),
        }
    }
}

/// The definition `r` names.
fn lookup(r: &MarkDefRef, library: &LibrarySnapshots) -> Result<MarkDef, String> {
    match r {
        MarkDefRef::Library { id } => library
            .mark_defs
            .get(id)
            .cloned()
            .ok_or_else(|| id.as_str().to_owned()),
        MarkDefRef::Inline { def } => Ok((**def).clone()),
    }
}

/// `def` with a JSON merge patch (RFC 7386) applied.
fn patched(
    def: &MarkDef,
    patch: &serde_json::Map<String, serde_json::Value>,
) -> Result<MarkDef, String> {
    let mut value = serde_json::to_value(def).map_err(|e| e.to_string())?;
    merge_patch(&mut value, &serde_json::Value::Object(patch.clone()));
    serde_json::from_value(value).map_err(|e| e.to_string())
}

fn merge_patch(target: &mut serde_json::Value, patch: &serde_json::Value) {
    let serde_json::Value::Object(fields) = patch else {
        patch.clone_into(target);
        return;
    };
    if !target.is_object() {
        *target = serde_json::Value::Object(serde_json::Map::new());
    }
    if let serde_json::Value::Object(map) = target {
        for (key, value) in fields {
            if value.is_null() {
                map.remove(key);
            } else {
                merge_patch(
                    map.entry(key.clone()).or_insert(serde_json::Value::Null),
                    value,
                );
            }
        }
    }
}

/// The last component of a path, with either separator.
impl MarkData {
    /// Spot colours of the sources (colour bars) and page frames of the mark files (image and
    /// PDF marks).
    pub(crate) fn add_files(
        &mut self,
        sources: &BTreeMap<SourceId, SourceMeta>,
        mark_files: &BTreeMap<String, SourceMeta>,
    ) {
        for (&id, meta) in sources {
            for (index, page) in (0u32..).zip(&meta.pages) {
                if !page.spot_colors.is_empty() {
                    self.page_spots
                        .insert((id, index), page.spot_colors.clone());
                }
            }
            for alt in &meta.spot_alternates {
                self.alternates.entry(alt.name.clone()).or_insert(alt.cmyk);
            }
        }
        self.forms = mark_files
            .iter()
            .map(|(path, meta)| {
                let boxes = meta.pages.iter().map(|p| p.boxes.effective()).collect();
                (path.clone(), boxes)
            })
            .collect();
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

impl MarkData {
    /// Whether marks may be placed on the sheets of `layouts`, and the image and PDF files they
    /// may place (spec `vdp` 8). `layouts` holds each layout with sheets and its first sheet.
    pub(crate) fn header(&self, layouts: &[(LayoutId, u32)]) -> (bool, Vec<HeaderMarkFile>) {
        let mut any = false;
        let mut files: Vec<HeaderMarkFile> = Vec::new();
        for &(layout, first) in layouts {
            let Some(info) = self.layouts.get(&layout) else {
                continue;
            };
            for mark in self.sets.iter().chain(&info.marks) {
                if info.dropped.contains(&mark.origin) {
                    continue;
                }
                any = true;
                let (path, page, image) = match &mark.def.kind {
                    MarkKind::Image { path, .. } => (path, 0, true),
                    MarkKind::PdfMark { source, page, .. } => {
                        (source, page.saturating_sub(1), false)
                    }
                    _ => continue,
                };
                if let Some(known) = files.iter_mut().find(|f| &f.path == path) {
                    known.pages.insert(page);
                    continue;
                }
                let location = match &mark.origin {
                    MarkOrigin::Instance { layout, id } => IssueLoc::Mark {
                        layout: *layout,
                        id: *id,
                    },
                    MarkOrigin::Set { .. }
                    | MarkOrigin::Tiling { .. }
                    | MarkOrigin::RegistrationTest => IssueLoc::Sheet {
                        layout,
                        index: first,
                    },
                };
                files.push(HeaderMarkFile {
                    path: path.clone(),
                    pages: BTreeSet::from([page]),
                    image,
                    location,
                });
            }
        }
        (any, files)
    }
}

/// Places the marks of one sheet; one list per side, in the order of `sides`.
pub(crate) fn place(
    data: &MarkData,
    sheet: &SheetCtx,
    sides: &[SideCtx<'_>],
    records: Option<&SheetData<'_>>,
    issues: &mut Vec<Issue>,
) -> Vec<Vec<PlacedMark>> {
    let mut out: Vec<Vec<PlacedMark>> = vec![Vec::new(); sides.len()];
    let Some(layout) = data.layouts.get(&sheet.key.layout) else {
        return out;
    };
    let folios: Vec<u32> = sides
        .iter()
        .flat_map(|s| s.pieces.iter().filter_map(|p| p.folio))
        .collect();
    let first_sig = sides
        .iter()
        .flat_map(|s| s.pieces.iter().filter_map(|p| p.sig.map(|g| g.index)))
        .min();
    let side_vars: Vec<MapContext> = sides
        .iter()
        .map(|s| vars::side(data, layout, sheet, s, &folios, first_sig))
        .collect();
    let (index, count) = data.sheet_position(sheet);
    for mark in data.sets.iter().chain(&layout.marks) {
        if layout.dropped.contains(&mark.origin) {
            continue;
        }
        let sheet_ok = mark.defs().all(|d| {
            let vis = &d.visibility;
            let sheet_ok = match vis.sheets {
                SheetFilter::All => true,
                SheetFilter::First => index == 0,
                SheetFilter::Last => index + 1 == count,
            };
            sheet_ok && (vis.parts.is_empty() || sheet.part.is_some_and(|p| vis.parts.contains(&p)))
        });
        if !sheet_ok {
            continue;
        }
        let once = mark.def.repeat == RepeatRule::PerSheet;
        for (k, side) in sides.iter().enumerate() {
            let allowed = mark.defs().all(|d| match d.visibility.sides {
                SideFilter::Both => true,
                SideFilter::Front => side.side == Side::Front,
                SideFilter::Back => side.side == Side::Back,
            });
            if !allowed {
                continue;
            }
            let mut run = Run {
                data,
                mark,
                sheet,
                side,
                items: layout.items.max(1),
                records,
                vars: &side_vars[k],
                found: Vec::new(),
                out: Vec::new(),
                shown: false,
            };
            run.run();
            out[k].append(&mut run.out);
            issues.append(&mut run.found);
            if once && run.shown {
                break;
            }
        }
    }
    out
}

/// The variables of one slot: its own, its piece's record, then those of its side.
struct SlotVars<'a> {
    slot: MapContext,
    record: Option<RecordVars<'a>>,
    side: &'a MapContext,
}

impl Context for SlotVars<'_> {
    fn lookup(&self, path: &[String]) -> Option<Value> {
        self.slot
            .lookup(path)
            .or_else(|| self.record.as_ref().and_then(|r| r.lookup(path)))
            .or_else(|| self.side.lookup(path))
    }
}

/// Where a mark is put, and how its offset applies.
#[derive(Clone, Copy, Debug)]
enum Frame {
    /// Aligned inside `rect` (in a frame that `to_sheet` brings onto the sheet); the offset
    /// points inward.
    Box {
        rect: Rect,
        anchor: Anchor9,
        to_sheet: Transform,
        along: Option<(spork_geom::Edge, f64)>,
    },
    /// Diagonally outside a trim corner; `dir` points away from the trim, and so does the
    /// offset.
    Corner { at: Point, dir: (f64, f64) },
    /// Mark space with its origin at `origin` and +y along `up`; the offset's y counts along
    /// `up` times `y_sign`.
    Axis {
        origin: Point,
        up: Point,
        y_sign: f64,
    },
}

/// One position of a mark.
struct Site<'p> {
    frame: Frame,
    offset: Point,
    /// Pieces whose content the mark may cover.
    own: &'p [usize],
    /// Signature index from 0 and spine length.
    spine: Option<(u32, f64)>,
}

/// One mark on one side.
struct Run<'a> {
    data: &'a MarkData,
    mark: &'a Mark,
    sheet: &'a SheetCtx,
    side: &'a SideCtx<'a>,
    /// Pieces per slot.
    items: u32,
    /// Records of the pieces of a variable-data sheet.
    records: Option<&'a SheetData<'a>>,
    vars: &'a MapContext,
    found: Vec<Issue>,
    out: Vec<PlacedMark>,
    /// Some position passed the visibility condition.
    shown: bool,
}

impl<'a> Run<'a> {
    fn issue(&mut self, code: IssueCode, args: &[(&str, &str)]) {
        let mut issue = match &self.mark.origin {
            MarkOrigin::Instance { layout, id } => Issue::new(
                code,
                IssueLoc::Mark {
                    layout: *layout,
                    id: *id,
                },
            ),
            MarkOrigin::Set { .. } | MarkOrigin::Tiling { .. } | MarkOrigin::RegistrationTest => {
                Issue::new(
                    code,
                    IssueLoc::Sheet {
                        layout: self.sheet.key.layout,
                        index: self.sheet.key.index,
                    },
                )
                .arg("mark", self.mark.def.id.as_str())
            }
        };
        for (name, value) in args {
            issue = issue.arg(name, value);
        }
        if !self.found.contains(&issue) {
            self.found.push(issue);
        }
    }

    fn fault(&mut self, f: &Fault) {
        let args: Vec<(&str, &str)> = f.args.iter().map(|(k, v)| (*k, v.as_str())).collect();
        self.issue(f.code, &args);
    }

    fn run(&mut self) {
        let def = &self.mark.def;
        self.check_repeat();
        let side = self.side;
        match (&def.kind, def.anchor) {
            (
                MarkKind::Crop {
                    length,
                    offset,
                    width,
                },
                MarkAnchor::Slot { at, offset: shift },
            ) => self.corner_strokes(
                at,
                shift.to_pt(),
                [offset.to_pt(), length.to_pt(), width.to_pt()],
                false,
            ),
            (
                MarkKind::Bleed {
                    length,
                    offset,
                    width,
                },
                MarkAnchor::Slot { at, offset: shift },
            ) => self.corner_strokes(
                at,
                shift.to_pt(),
                [offset.to_pt(), length.to_pt(), width.to_pt()],
                true,
            ),
            (MarkKind::Crop { .. } | MarkKind::Bleed { .. }, _) => {
                self.fault(&Fault::new(
                    "anchor",
                    "crop and bleed marks need a slot anchor",
                ));
            }
            (
                MarkKind::Fold {
                    length,
                    width,
                    dash,
                },
                MarkAnchor::FoldLine { offset } | MarkAnchor::CutLine { offset },
            ) => {
                let lines: Vec<(Point, Point)> =
                    if matches!(def.anchor, MarkAnchor::FoldLine { .. }) {
                        side.folds
                            .iter()
                            .map(|f| (f.line.from, f.line.to))
                            .collect()
                    } else {
                        side.cuts.iter().map(|l| (l.from, l.to)).collect()
                    };
                let dash = dash.map(|d| vec![d.to_pt(), d.to_pt()]).unwrap_or_default();
                self.line_strokes(
                    &lines,
                    offset.to_pt(),
                    length.to_pt(),
                    Stroke {
                        width: width.to_pt(),
                        dash,
                    },
                );
            }
            (MarkKind::Fold { .. }, _) => {
                self.fault(&Fault::new(
                    "anchor",
                    "fold marks need a fold or cut line anchor",
                ));
            }
            (_, MarkAnchor::Sheet(at)) => self.boxed(self.sheet.paper, at),
            (_, MarkAnchor::Plate(at)) => {
                self.boxed(self.sheet.plate.unwrap_or(self.sheet.paper), at);
            }
            (_, MarkAnchor::PrintableArea(at)) => self.boxed(self.sheet.printable, at),
            (_, MarkAnchor::LayoutBlock(at)) => {
                if let Some(block) = side.pieces.iter().map(Piece::footprint).reduce(Rect::union) {
                    self.boxed(block, at);
                }
            }
            (_, MarkAnchor::Slot { at, offset }) => self.slots(at, offset.to_pt()),
            (_, MarkAnchor::SignatureSpine { offset }) => self.spines(offset.to_pt()),
            (_, MarkAnchor::FoldLine { offset }) => {
                let lines: Vec<_> = side
                    .folds
                    .iter()
                    .map(|f| (f.line.from, f.line.to))
                    .collect();
                self.line_ends(&lines, offset.to_pt());
            }
            (_, MarkAnchor::CutLine { offset }) => {
                let lines: Vec<_> = side.cuts.iter().map(|l| (l.from, l.to)).collect();
                self.line_ends(&lines, offset.to_pt());
            }
        }
    }

    /// Reports a repeat rule that does not fit the anchor (spec section 3).
    fn check_repeat(&mut self) {
        let def = &self.mark.def;
        let fits = matches!(
            (def.anchor, def.repeat),
            (
                MarkAnchor::Sheet(_)
                    | MarkAnchor::Plate(_)
                    | MarkAnchor::PrintableArea(_)
                    | MarkAnchor::LayoutBlock(_),
                RepeatRule::PerSheet | RepeatRule::PerSide | RepeatRule::AlongEdge { .. }
            ) | (MarkAnchor::Slot { .. }, RepeatRule::PerSlot)
                | (MarkAnchor::SignatureSpine { .. }, RepeatRule::PerSignature)
                | (MarkAnchor::FoldLine { .. }, RepeatRule::PerFoldLine)
                | (MarkAnchor::CutLine { .. }, RepeatRule::PerCutLine)
        );
        if !fits {
            self.fault(&Fault::new(
                "repeat",
                "the repeat rule does not fit the anchor",
            ));
        }
    }

    /// Whether the conditions hold in `ctx`.
    fn visible(&mut self, ctx: &dyn Context) -> bool {
        let mark = self.mark;
        for cond in mark.defs().filter_map(|d| d.visibility.condition.as_ref()) {
            match cond.eval(ctx, &EvalOptions::default()) {
                Ok(v) if v.is_truthy() => {}
                Ok(_) => return false,
                Err(e) => {
                    self.fault(&Fault::new("visibility.condition", e.to_string()));
                    return false;
                }
            }
        }
        self.shown = true;
        true
    }

    /// The shift in `ctx` (spec section 5), with that of the cutter registration mark.
    fn shift(&mut self, ctx: &dyn Context) -> Point {
        let mark = self.mark;
        mark.defs()
            .filter_map(|d| d.shift.as_ref())
            .map(|s| self.one_shift(s, ctx))
            .fold(Point::new(0.0, 0.0), |a, b| {
                Point::new(a.x + b.x, a.y + b.y)
            })
    }

    fn one_shift(&mut self, shift: &MarkShift, ctx: &dyn Context) -> Point {
        let mut one = |e: &Option<Expression>, field: &'static str| -> f64 {
            let Some(e) = e else { return 0.0 };
            match e.eval(ctx, &EvalOptions::default()) {
                Ok(Value::Length(l)) => l.to_pt(),
                Ok(other) => {
                    self.fault(&Fault::new(
                        field,
                        format!("{} is no length", other.type_name()),
                    ));
                    0.0
                }
                Err(err) => {
                    self.fault(&Fault::new(field, err.to_string()));
                    0.0
                }
            }
        };
        let x = one(&shift.x, "shift.x");
        let y = one(&shift.y, "shift.y");
        Point::new(x, y)
    }

    /// Box anchors (spec 2.1).
    fn boxed(&mut self, rect: Rect, at: AnchorAt) {
        let along = match self.mark.def.repeat {
            RepeatRule::AlongEdge { edge, spacing } => Some((edge, spacing.to_pt())),
            _ => None,
        };
        let site = Site {
            frame: Frame::Box {
                rect,
                anchor: at.anchor,
                to_sheet: Transform::translate(0.0, 0.0),
                along,
            },
            offset: at.offset.to_pt(),
            own: &[],
            spine: None,
        };
        let vars = self.vars;
        self.place_site(&site, vars);
    }

    /// Slot anchors (spec 2.2).
    fn slots(&mut self, at: SlotAnchor, offset: Point) {
        let pieces = self.side.pieces;
        for (i, piece) in pieces.iter().enumerate().filter(|(_, p)| p.occupied()) {
            let Some(ctx) = self.slot_vars(piece) else {
                continue;
            };
            let own = [i];
            match at {
                SlotAnchor::Point { anchor } => {
                    let site = Site {
                        frame: Frame::Box {
                            rect: Rect::from_size(piece.page_size()),
                            anchor,
                            to_sheet: piece.page_to_sheet(),
                            along: None,
                        },
                        offset,
                        own: &own,
                        spine: None,
                    };
                    self.place_site(&site, &ctx);
                }
                SlotAnchor::CornerEach => {
                    let c = piece.trim.center();
                    for corner in CORNERS {
                        // The corner as printed; the mark sits diagonally outside it, in sheet
                        // orientation.
                        let at = piece.turn_free(Point::new(
                            if corner.0 < 0.0 {
                                piece.trim.x0
                            } else {
                                piece.trim.x1
                            },
                            if corner.1 < 0.0 {
                                piece.trim.y0
                            } else {
                                piece.trim.y1
                            },
                        ));
                        let away = |d: f64| if d < 0.0 { -1.0 } else { 1.0 };
                        let dir = (away(at.x - c.x), away(at.y - c.y));
                        let site = Site {
                            frame: Frame::Corner { at, dir },
                            offset,
                            own: &own,
                            spine: None,
                        };
                        self.place_site(&site, &ctx);
                    }
                }
            }
        }
    }

    /// The variables of a slot, before those of its side: the counter of the mark's piece and,
    /// on a variable-data sheet, its record. `None` when the mark uses the record of a piece
    /// that has none (Spec VDP 5).
    fn slot_vars(&self, piece: &Piece) -> Option<SlotVars<'a>> {
        let m = u64::from(self.items);
        let counter = piece
            .seq
            .map(|seq| seq * m + u64::from(self.mark.piece.clamp(1, self.items)));
        let record = match self.records {
            Some(records) => {
                let vars = counter.and_then(|c| records.vars(c));
                if self.mark.record && vars.is_none() {
                    return None;
                }
                vars
            }
            None => None,
        };
        Some(SlotVars {
            slot: vars::slot(self.data, piece, counter),
            record,
            side: self.vars,
        })
    }

    /// Signature spines (spec 2.3).
    fn spines(&mut self, offset: Point) {
        let vars = self.vars;
        for spine in spines(self.side.pieces) {
            let ctx_vars = vars::spine(spine.index);
            let ctx = Chain(&ctx_vars, vars);
            let own = [spine.first, spine.last];
            let site = Site {
                frame: Frame::Axis {
                    origin: spine.head,
                    up: spine.up,
                    y_sign: -1.0,
                },
                offset,
                own: &own,
                spine: Some((spine.index, spine.length)),
            };
            self.place_site(&site, &ctx);
        }
    }

    /// Ends of fold or cut lines (spec 2.4).
    fn line_ends(&mut self, lines: &[(Point, Point)], offset: Point) {
        let vars = self.vars;
        for (end, up) in ends(lines) {
            let site = Site {
                frame: Frame::Axis {
                    origin: end,
                    up,
                    y_sign: 1.0,
                },
                offset,
                own: &[],
                spine: None,
            };
            self.place_site(&site, vars);
        }
    }

    /// Draws the mark at `site` and places it.
    fn place_site(&mut self, site: &Site<'_>, ctx: &dyn Context) {
        if !self.visible(ctx) {
            return;
        }
        let shift = self.shift(ctx);
        let off = Point::new(site.offset.x + shift.x, site.offset.y + shift.y);
        let def = &self.mark.def;
        let rotation = match (self.side.side, def.rotation_back) {
            (Side::Back, Some(r)) => r,
            _ => def.rotation,
        }
        .transform();
        let (anchor, reference) = match site.frame {
            Frame::Box { rect, anchor, .. } => (anchor, Some(rect)),
            _ => (Anchor9::Center, None),
        };
        let inks = match &def.kind {
            MarkKind::ColorBar {
                patches: PatchSource::FromAnalysis,
                ..
            } => self.inks(),
            _ => Vec::new(),
        };
        let cx = DrawCtx {
            measure: self.data.measure.0.as_ref(),
            vars: ctx,
            anchor,
            spine: site.spine,
            reference,
            offset: off,
            inks: &inks,
            forms: &self.data.forms,
            back: self.side.side == Side::Back,
        };
        let drawn = match draw::draw(&def.kind, &cx) {
            Ok(Some(d)) => d,
            Ok(None) => return,
            Err(f) => {
                self.fault(&f);
                return;
            }
        };
        let Some(local) = drawn
            .items
            .iter()
            .filter_map(Drawing::bounds)
            .reduce(Rect::union)
        else {
            return;
        };
        let transforms = match site.frame {
            Frame::Box { to_sheet, .. } if drawn.absolute => vec![to_sheet],
            Frame::Box {
                rect,
                anchor,
                to_sheet,
                along,
            } => {
                let rb = rotation.apply_rect(local);
                let p = anchor.place(rect, rb.size());
                let (fx, fy) = anchor.fractions();
                let sx = if fx >= 1.0 { -1.0 } else { 1.0 };
                let sy = if fy >= 1.0 { -1.0 } else { 1.0 };
                let base = rotation.then(Transform::translate(
                    p.x - rb.x0 + sx * off.x,
                    p.y - rb.y0 + sy * off.y,
                ));
                let mut all = vec![base];
                if let Some((edge, spacing)) = along {
                    all.extend(copies(base, local, rect, anchor, edge, spacing));
                }
                all.into_iter().map(|t| t.then(to_sheet)).collect()
            }
            Frame::Corner { at, dir } => {
                let rb = rotation.apply_rect(local);
                let tx = if dir.0 < 0.0 {
                    at.x - off.x - rb.x1
                } else {
                    at.x + off.x - rb.x0
                };
                let ty = if dir.1 < 0.0 {
                    at.y - off.y - rb.y1
                } else {
                    at.y + off.y - rb.y0
                };
                vec![rotation.then(Transform::translate(tx, ty))]
            }
            Frame::Axis { origin, up, y_sign } => {
                let frame = Transform::new(up.y, -up.x, up.x, up.y, origin.x, origin.y);
                vec![
                    rotation
                        .then(Transform::translate(off.x, y_sign * off.y))
                        .then(frame),
                ]
            }
        };
        for t in transforms {
            self.emit(&drawn.items, t, local, site.own);
        }
    }

    /// Checks and stores a placed drawing (spec section 8).
    fn emit(&mut self, items: &[Drawing], t: Transform, local: Rect, own: &[usize]) {
        let bounds = t.apply_rect(local);
        let pieces = self.side.pieces;
        let hit = pieces
            .iter()
            .enumerate()
            .filter(|(i, _)| !own.contains(i))
            .filter_map(|(_, p)| p.content_on_sheet())
            .any(|c| overlaps(c, bounds));
        if hit {
            self.issue(IssueCode::MarkOverlapsContent, &[]);
        }
        let printable = self.sheet.printable;
        let clip = if printable.contains_rect(bounds) {
            None
        } else {
            self.issue(IssueCode::MarkClipped, &[]);
            if !overlaps(printable, bounds) {
                return;
            }
            Some(printable)
        };
        // The mark colour, for drawings without a colour of their own.
        let mut mark_color: Option<MarkColor> = None;
        let mut color = |run: &mut Self| mark_color.get_or_insert_with(|| run.color()).clone();
        for item in items {
            let geom = match item {
                Drawing::Path { path, stroke, fill } => MarkGeom::Path {
                    path: path.transformed(t),
                    stroke: stroke.clone(),
                    fill: *fill,
                    color: color(self),
                },
                Drawing::Patch { rect, color } => MarkGeom::Path {
                    path: Path::rect(*rect).transformed(t),
                    stroke: None,
                    fill: true,
                    color: color.clone(),
                },
                Drawing::Barcode { modules, ctm, .. } => MarkGeom::Barcode {
                    modules: modules.clone(),
                    text: Vec::new(),
                    text_size: None,
                    color: color(self),
                    ctm: ctm.then(t),
                },
                Drawing::Form { source, ctm, .. } => MarkGeom::Form {
                    source: source.clone(),
                    ctm: ctm.then(t),
                    clip: None,
                },
                Drawing::Text {
                    runs,
                    font,
                    size,
                    ctm,
                    ..
                } => MarkGeom::Text {
                    runs: runs.clone(),
                    font: font.clone(),
                    size: *size,
                    color: color(self),
                    ctm: ctm.then(t),
                },
            };
            let placed = self.placed(geom, clip, Some(bounds));
            self.out.push(placed);
        }
    }

    /// The inks of the pages on this side, for colour bars from the analysis (7.12).
    fn inks(&self) -> Vec<MarkColor> {
        let spots = self
            .side
            .pieces
            .iter()
            .filter_map(|p| p.source)
            .filter_map(|s| self.data.page_spots.get(&(s.source, s.page_index)))
            .flatten()
            .map(String::as_str);
        draw::analysis_inks(spots, &self.data.alternates)
    }

    /// The colour of the mark; colour bars alone take one patch per separation.
    fn color(&mut self) -> MarkColor {
        match &self.mark.def.color {
            MarkColor::PerSeparation => {
                self.fault(&Fault::new(
                    "color",
                    "only colour bars use one patch per separation",
                ));
                MarkColor::default()
            }
            c => c.clone(),
        }
    }

    fn placed(&self, geom: MarkGeom, clip: Option<Rect>, bounds: Option<Rect>) -> PlacedMark {
        let def = &self.mark.def;
        PlacedMark {
            origin: self.mark.origin.clone(),
            layer: def.layer.clone(),
            overprint: def.overprint,
            above_content: def.stacking == Stacking::Above,
            knockout: def.knockout.map(spork_geom::Length::to_pt),
            clip,
            geom,
            variable: self.mark.variable,
            crop: matches!(def.kind, MarkKind::Crop { .. }),
            bounds,
        }
    }

    /// Crop and bleed marks (spec 7.1, 7.2, 7.4).
    fn corner_strokes(
        &mut self,
        at: SlotAnchor,
        shift_at: Point,
        [offset, length, width]: [f64; 3],
        bleed: bool,
    ) {
        let pieces = self.side.pieces;
        let occupied: Vec<usize> = (0..pieces.len())
            .filter(|&i| pieces[i].occupied())
            .collect();
        let mut segs = Vec::new();
        for &i in &occupied {
            let piece = &pieces[i];
            let Some(ctx) = self.slot_vars(piece) else {
                continue;
            };
            if !self.visible(&ctx) {
                continue;
            }
            let shift = self.shift(&ctx);
            let shift = Point::new(shift_at.x + shift.x, shift_at.y + shift.y);
            let dirs: Vec<(f64, f64)> = match at {
                SlotAnchor::CornerEach => CORNERS.to_vec(),
                SlotAnchor::Point { anchor } => {
                    let (fx, fy) = anchor.fractions();
                    if (fx - 0.5).abs() < EPS || (fy - 0.5).abs() < EPS {
                        self.fault(&Fault::new("anchor", "crop and bleed marks need a corner"));
                        return;
                    }
                    let p = piece
                        .page_to_trim()
                        .apply(anchor.point_on(Rect::from_size(piece.page_size())));
                    let c = piece.trim.center();
                    vec![(
                        if p.x < c.x { -1.0 } else { 1.0 },
                        if p.y < c.y { -1.0 } else { 1.0 },
                    )]
                }
            };
            // Crop marks only at the corners the slot keeps (manual slots choose them).
            let dirs: Vec<(f64, f64)> = if bleed {
                dirs
            } else {
                dirs.into_iter()
                    .filter(|&d| has_corner(piece.crop, d))
                    .collect()
            };
            // Strokes along the edges before a free rotation, then turned with the slot.
            let rect = if bleed {
                piece.content.unwrap_or(piece.trim)
            } else {
                piece.trim
            };
            let obstacles: Vec<Rect> = occupied
                .iter()
                .filter(|&&j| j != i)
                .map(|&j| pieces[j].obstacle())
                .collect();
            for dir in dirs {
                for s in strokes::corner(rect, dir, offset, length, shift) {
                    let s = Seg {
                        a: piece.turn_free(s.a),
                        b: piece.turn_free(s.b),
                    };
                    segs.extend(strokes::free(s, &obstacles, length / 2.0));
                }
            }
        }
        self.emit_strokes(
            segs,
            Stroke {
                width,
                dash: Vec::new(),
            },
        );
    }

    /// Fold marks at line ends (spec 7.3, 7.4).
    fn line_strokes(
        &mut self,
        lines: &[(Point, Point)],
        offset: Point,
        length: f64,
        stroke: Stroke,
    ) {
        let vars = self.vars;
        if !self.visible(vars) {
            return;
        }
        let shift = self.shift(vars);
        let off = Point::new(offset.x + shift.x, offset.y + shift.y);
        let obstacles: Vec<Rect> = self
            .side
            .pieces
            .iter()
            .filter(|p| p.occupied())
            .map(Piece::obstacle)
            .collect();
        let mut segs = Vec::new();
        for (end, up) in ends(lines) {
            let right = Point::new(up.y, -up.x);
            let a = Point::new(
                end.x + up.x * off.y + right.x * off.x,
                end.y + up.y * off.y + right.y * off.x,
            );
            let b = Point::new(a.x + up.x * length, a.y + up.y * length);
            segs.extend(strokes::free(Seg { a, b }, &obstacles, length / 2.0));
        }
        self.emit_strokes(segs, stroke);
    }

    /// Merges, clips and stores strokes as one mark.
    fn emit_strokes(&mut self, segs: Vec<Seg>, stroke: Stroke) {
        let printable = self.sheet.printable;
        let mut kept = Vec::new();
        let mut clipped = false;
        for s in strokes::merge(segs) {
            match strokes::clip(s, printable) {
                Some(c) => {
                    clipped |= !(c.a.approx_eq(s.a) && c.b.approx_eq(s.b));
                    kept.push(c);
                }
                None => clipped = true,
            }
        }
        if clipped {
            self.issue(IssueCode::MarkClipped, &[]);
        }
        if kept.is_empty() {
            return;
        }
        let color = self.color();
        let path = strokes::path(&kept);
        let half = stroke.width / 2.0;
        let bounds = path
            .bounds()
            .map(|r| Rect::new(r.x0 - half, r.y0 - half, r.x1 + half, r.y1 + half));
        let geom = MarkGeom::Path {
            path,
            stroke: Some(stroke),
            fill: false,
            color,
        };
        let placed = self.placed(geom, None, bounds);
        self.out.push(placed);
    }
}

/// Trim corners from the lower left, counter-clockwise, as directions away from the trim.
const CORNERS: [(f64, f64); 4] = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];

/// Whether `set` holds the corner in direction `d` from the centre (y up).
fn has_corner(set: CornerSet, d: (f64, f64)) -> bool {
    match (d.0 < 0.0, d.1 < 0.0) {
        (true, false) => set.top_left,
        (false, false) => set.top_right,
        (true, true) => set.bottom_left,
        (false, true) => set.bottom_right,
    }
}

/// Whether two rectangles share an area.
fn overlaps(a: Rect, b: Rect) -> bool {
    a.intersect(b)
        .is_some_and(|r| r.width() > EPS && r.height() > EPS)
}

/// Both ends of each line with the direction pointing away from the line.
fn ends(lines: &[(Point, Point)]) -> Vec<(Point, Point)> {
    let mut out = Vec::with_capacity(lines.len() * 2);
    for &(a, b) in lines {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let len = libm::hypot(dx, dy);
        if len <= EPS {
            continue;
        }
        let d = Point::new(dx / len, dy / len);
        out.push((a, Point::new(-d.x, -d.y)));
        out.push((b, d));
    }
    out
}

/// Copies of a box-anchored mark at `spacing` along `edge` while they stay in `rect`.
fn copies(
    base: Transform,
    local: Rect,
    rect: Rect,
    anchor: Anchor9,
    edge: spork_geom::Edge,
    spacing: f64,
) -> Vec<Transform> {
    if spacing <= EPS {
        return Vec::new();
    }
    let (fx, fy) = anchor.fractions();
    let (axis, f) = match edge {
        spork_geom::Edge::Top | spork_geom::Edge::Bottom => (Point::new(1.0, 0.0), fx),
        spork_geom::Edge::Left | spork_geom::Edge::Right => (Point::new(0.0, 1.0), fy),
    };
    let dirs: &[f64] = if f <= 0.0 {
        &[1.0]
    } else if f >= 1.0 {
        &[-1.0]
    } else {
        &[1.0, -1.0]
    };
    let mut out = Vec::new();
    for &sign in dirs {
        for k in 1..=100_000u32 {
            let d = sign * f64::from(k) * spacing;
            let t = base.then(Transform::translate(axis.x * d, axis.y * d));
            if !rect.contains_rect(t.apply_rect(local)) {
                break;
            }
            out.push(t);
        }
    }
    out
}

/// A signature spine on a side.
struct Spine {
    first: usize,
    last: usize,
    /// Head end of the spine line.
    head: Point,
    /// Direction to the head.
    up: Point,
    length: f64,
    index: u32,
}

/// The spines on a side: first and last page of a signature side by side (spec 2.3).
fn spines(pieces: &[Piece]) -> Vec<Spine> {
    use spork_geom::Edge;
    let mut out = Vec::new();
    for (i, f) in pieces.iter().enumerate() {
        let (Some(sig), Some(edge)) = (f.sig, f.spine) else {
            continue;
        };
        if sig.folio != 1 {
            continue;
        }
        let up: Point = match f.turn {
            Quadrant::R0 => Point::new(0.0, 1.0),
            Quadrant::R90 => Point::new(1.0, 0.0),
            Quadrant::R180 => Point::new(0.0, -1.0),
            Quadrant::R270 => Point::new(-1.0, 0.0),
        };
        let vertical = matches!(edge, Edge::Left | Edge::Right);
        if vertical != (up.x.abs() < EPS) {
            continue;
        }
        let mut best: Option<(f64, usize, Point, Point)> = None;
        for (j, l) in pieces.iter().enumerate() {
            let Some(ls) = l.sig else { continue };
            if j == i || ls.index != sig.index || ls.folio != ls.pages {
                continue;
            }
            let (a, b) = (f.trim, l.trim);
            // Gap between the spine edge of the first page and the facing edge of the last,
            // and the spine line over their common length.
            let (gap, from, to) = match edge {
                Edge::Right => {
                    let x = f64::midpoint(a.x1, b.x0);
                    (
                        b.x0 - a.x1,
                        Point::new(x, a.y0.max(b.y0)),
                        Point::new(x, a.y1.min(b.y1)),
                    )
                }
                Edge::Left => {
                    let x = f64::midpoint(a.x0, b.x1);
                    (
                        a.x0 - b.x1,
                        Point::new(x, a.y0.max(b.y0)),
                        Point::new(x, a.y1.min(b.y1)),
                    )
                }
                Edge::Top => {
                    let y = f64::midpoint(a.y1, b.y0);
                    (
                        b.y0 - a.y1,
                        Point::new(a.x0.max(b.x0), y),
                        Point::new(a.x1.min(b.x1), y),
                    )
                }
                Edge::Bottom => {
                    let y = f64::midpoint(a.y0, b.y1);
                    (
                        a.y0 - b.y1,
                        Point::new(a.x0.max(b.x0), y),
                        Point::new(a.x1.min(b.x1), y),
                    )
                }
            };
            let length = (to.x - from.x) + (to.y - from.y);
            if gap < -EPS || length <= EPS {
                continue;
            }
            if best.is_none_or(|(g, ..)| gap < g - EPS) {
                best = Some((gap, j, from, to));
            }
        }
        let Some((_, last, from, to)) = best else {
            continue;
        };
        // The end further along `up` is the head.
        let head = if (to.x - from.x) * up.x + (to.y - from.y) * up.y > 0.0 {
            to
        } else {
            from
        };
        out.push(Spine {
            first: i,
            last,
            head,
            up,
            length: (to.x - from.x) + (to.y - from.y),
            index: sig.index,
        });
    }
    out
}
