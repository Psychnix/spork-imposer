// SPDX-License-Identifier: GPL-3.0-or-later

//! Computed result of the engine (plan 4.8). It is never stored in a job file.
//!
//! All coordinates are in points on the sheet, origin at the lower left corner of the paper,
//! y upwards (like PDF).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use spork_geom::{Edge, Insets, Point, Quadrant, Rect, Transform};

use crate::common::{AssetId, GangItemId, LayoutId, MarkId, PageId, PartId, ProductId, SourceId};
use crate::issue::Issue;
use crate::job::BleedMode;
use crate::layout::{SlotKey, WorkStyle};
use crate::marks::{FoldDirection, MarkColor};

/// The imposed job.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImposedJob {
    /// All sheets in output order.
    pub sheets: Vec<ImposedSheet>,
    /// Findings of validation and engine.
    pub issues: Vec<Issue>,
    /// Statistics.
    pub stats: JobStats,
    /// Signatures in binding order.
    pub signature_plan: Vec<SigInfo>,
    /// Spine of each bound product that has one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spines: Vec<SpineInfo>,
    /// Guillotine cut plans, one per form (plan 5.20).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cut_plans: Vec<CutPlan>,
    /// Outcome of each gang layout (plan 5.9).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gang_plans: Vec<GangPlan>,
}

/// What a gang layout produces (plan 5.9).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GangPlan {
    /// The layout.
    pub layout: LayoutId,
    /// Every item of the layout, also those left out.
    pub items: Vec<GangOutcome>,
    /// Sheets of the LP relaxation over the patterns found, rounded up: no plan from these
    /// patterns needs fewer.
    pub lp_sheets: u64,
}

/// What a gang layout produces of one item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GangOutcome {
    /// The item.
    pub item: GangItemId,
    /// Copies needed.
    pub quantity: u64,
    /// Copies printed; more than needed is overrun, 0 when the item was left out.
    pub produced: u64,
}

/// How a guillotine cuts the sheets of one form apart (plan 5.20).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CutPlan {
    /// The sheets printed with this form.
    pub sheets: Vec<SheetKey>,
    /// Cuts in order.
    pub cuts: Vec<Cut>,
    /// Turns of the stack by 90°.
    pub turns: u32,
}

/// One cut of a cut plan.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cut {
    /// Number, starting at 1.
    pub number: u32,
    /// The cut on the sheet, across the whole stack.
    pub line: Line,
    /// Distance from the back gauge to the blade, in points: the high side of the stack
    /// (right for vertical cuts, top for horizontal ones) lies at the gauge.
    pub measure: f64,
    /// The stack is turned by 90° before this cut.
    pub turned: bool,
    /// The cut takes off waste: a trim at the edge or a gutter.
    pub waste: bool,
}

/// The spine of a bound product (plan 5.4).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpineInfo {
    /// Product.
    pub product: ProductId,
    /// Leaves of the body.
    pub leaves: u32,
    /// Spine width in points: fixed, or computed plus allowance; none when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// Leaves times leaf thickness in points; none when a paper thickness is missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computed: Option<f64>,
}

/// Address of a computed sheet.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct SheetKey {
    /// Layout that produced the sheet.
    pub layout: LayoutId,
    /// Index in the layout, starting at 0.
    pub index: u32,
}

/// A computed press sheet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImposedSheet {
    /// Address.
    pub id: SheetKey,
    /// Part the sheet belongs to; `None` for gang sheets with several parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<PartId>,
    /// Index within the part, starting at 0 (`{sheet.index}` counts from 1).
    pub index_in_part: u32,
    /// How many identical sheets are printed.
    pub copies: u64,
    /// Printing method.
    pub work_style: WorkStyle,
    /// Paper.
    pub paper_rect: Rect,
    /// Plate, for offset presses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plate_rect: Option<Rect>,
    /// Area the press can print.
    pub printable_rect: Rect,
    /// The block of slots with its cell margins as placed on the paper; for work and turn or
    /// work and tumble both halves. `None` for sheets that no form produced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form_rect: Option<Rect>,
    /// Front side.
    pub front: Surface,
    /// Back side; `None` when the back is printed with the front form (work and turn, simplex).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<Surface>,
    /// Finished pieces per sheet.
    pub yield_per_sheet: u32,
    /// Sheets to print including waste.
    pub run_length: u64,
}

/// One side of a sheet.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Surface {
    /// Placed pages.
    pub placements: Vec<Placement>,
    /// Marks in drawing order.
    pub marks: Vec<PlacedMark>,
    /// Cut lines.
    pub cut_lines: Vec<Line>,
    /// Fold lines.
    pub fold_lines: Vec<FoldLine>,
    /// Labels for the imposition pattern view, e.g. page numbers.
    pub labels: Vec<Label>,
}

/// A page placed in a slot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    /// Slot.
    pub slot: SlotKey,
    /// Logical page; `None` for empty slots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logical_page: Option<PageId>,
    /// Source page; `None` for blanks and placeholders.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SourcePage>,
    /// Page number in the finished product, starting at 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folio: Option<u32>,
    /// Trim box on the sheet.
    pub trim_rect: Rect,
    /// Clip: trim plus bleed, cut back at the middle of the gutter where needed.
    pub clip: Path,
    /// Source page space to sheet.
    pub ctm: Transform,
    /// Generated bleed, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_bleed: Option<BleedGen>,
    /// Shift by creep, in points.
    #[serde(default)]
    pub creep_shift: Point,
    /// Whether a manual override changed the slot.
    #[serde(default)]
    pub is_override: bool,
    /// The edge of the trim box the head of the page points to: `R0` up, `R90` right, `R180`
    /// down, `R270` left. A freely turned slot gives `R0`; `ctm` holds its whole rotation.
    #[serde(default, skip_serializing_if = "is_upright")]
    pub head: Quadrant,
    /// The edge of the trim box at the spine, for pages of signatures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spine: Option<Edge>,
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde predicate signature"
)]
fn is_upright(head: &Quadrant) -> bool {
    *head == Quadrant::R0
}

/// A page of a source document.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct SourcePage {
    /// Source.
    pub source: SourceId,
    /// Page index, starting at 0.
    pub page_index: u32,
}

/// Generated bleed of a placement.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BleedGen {
    /// Method.
    pub mode: BleedMode,
    /// Width per edge in points.
    pub insets: Insets,
    /// For a freely rotated slot: the frame in which the strips lie along the trim edges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<BleedFrame>,
}

/// The frame of the bleed strips of a freely rotated slot: `trim_rect` of the placement is
/// then the bounding box of the turned trim, not the trim itself.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BleedFrame {
    /// Trim box on the sheet before the rotation.
    pub trim: Rect,
    /// The rotation on the sheet that turns `trim` into place.
    pub turn: Transform,
}

/// A path of straight and curved segments.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct Path(pub Vec<PathSeg>);

impl Path {
    /// The closed outline of a rectangle, counter-clockwise from the lower left.
    #[must_use]
    pub fn rect(r: Rect) -> Self {
        Self(vec![
            PathSeg::MoveTo {
                to: Point::new(r.x0, r.y0),
            },
            PathSeg::LineTo {
                to: Point::new(r.x1, r.y0),
            },
            PathSeg::LineTo {
                to: Point::new(r.x1, r.y1),
            },
            PathSeg::LineTo {
                to: Point::new(r.x0, r.y1),
            },
            PathSeg::Close,
        ])
    }

    /// A straight line.
    #[must_use]
    pub fn line(from: Point, to: Point) -> Self {
        Self(vec![PathSeg::MoveTo { to: from }, PathSeg::LineTo { to }])
    }

    /// Bounding box of all points, control points included; `None` when empty.
    #[must_use]
    pub fn bounds(&self) -> Option<Rect> {
        let mut points = self.0.iter().flat_map(|seg| match *seg {
            PathSeg::MoveTo { to } | PathSeg::LineTo { to } => vec![to],
            PathSeg::CurveTo { c1, c2, to } => vec![c1, c2, to],
            PathSeg::Close => vec![],
        });
        let first = points.next()?;
        Some(
            points.fold(Rect::new(first.x, first.y, first.x, first.y), |r, p| {
                r.union(Rect::new(p.x, p.y, p.x, p.y))
            }),
        )
    }

    /// The path mapped by a transform.
    #[must_use]
    pub fn transformed(&self, t: Transform) -> Self {
        Self(
            self.0
                .iter()
                .map(|seg| match *seg {
                    PathSeg::MoveTo { to } => PathSeg::MoveTo { to: t.apply(to) },
                    PathSeg::LineTo { to } => PathSeg::LineTo { to: t.apply(to) },
                    PathSeg::CurveTo { c1, c2, to } => PathSeg::CurveTo {
                        c1: t.apply(c1),
                        c2: t.apply(c2),
                        to: t.apply(to),
                    },
                    PathSeg::Close => PathSeg::Close,
                })
                .collect(),
        )
    }
}

/// Segment of a path.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum PathSeg {
    /// Starts a subpath.
    MoveTo {
        /// Point.
        to: Point,
    },
    /// Straight line.
    LineTo {
        /// End point.
        to: Point,
    },
    /// Cubic Bézier curve.
    CurveTo {
        /// First control point.
        c1: Point,
        /// Second control point.
        c2: Point,
        /// End point.
        to: Point,
    },
    /// Closes the subpath.
    Close,
}

/// A straight line.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Line {
    /// Start.
    pub from: Point,
    /// End.
    pub to: Point,
}

/// A fold line on a sheet.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FoldLine {
    /// Position.
    pub line: Line,
    /// Mountain or valley, seen from this side.
    pub direction: FoldDirection,
    /// Order of the fold, starting at 1.
    pub order: u32,
}

/// A label in the imposition pattern view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Label {
    /// Text.
    pub text: String,
    /// Centre.
    pub at: Point,
    /// Reading direction; head of the page points this way.
    pub rotation: Quadrant,
    /// What the label shows.
    pub kind: LabelKind,
}

/// What a label shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LabelKind {
    /// Page number in the finished product.
    Folio,
    /// Slot number.
    Slot,
    /// Signature number.
    Signature,
}

/// A mark placed on a surface.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlacedMark {
    /// Where the mark comes from.
    pub origin: MarkOrigin,
    /// Name of the optional content group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    /// Whether the mark overprints.
    #[serde(default)]
    pub overprint: bool,
    /// Whether it is drawn above the page content.
    #[serde(default)]
    pub above_content: bool,
    /// Knockout margin around the mark in points: the bounding box grown by it is cleared
    /// to paper white on all separations first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knockout: Option<f64>,
    /// Clip on the sheet: the printable area when the mark reaches beyond it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<Rect>,
    /// Drawing.
    pub geom: MarkGeom,
    /// Differs from piece to piece: numbering, and marks whose text, data, condition or shift
    /// uses `data`, `record` or `counter` (Spec VDP 6).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub variable: bool,
    /// A crop mark: it shows the trim of a piece.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub crop: bool,
    /// Bounding box on the sheet of the whole mark at this position (all its drawings), before
    /// the clip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<Rect>,
}

/// Where a placed mark comes from.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MarkOrigin {
    /// A mark instance of the layout.
    Instance {
        /// Layout.
        layout: LayoutId,
        /// Mark.
        id: MarkId,
    },
    /// A mark of a mark set of the job.
    Set {
        /// Mark set.
        set: AssetId,
        /// Position in the set, starting at 0.
        index: u32,
    },
    /// Alignment marks and labels of a tiling layout.
    Tiling {
        /// Layout.
        layout: LayoutId,
    },
    /// Scales, measuring lines and labels of the registration test sheet (plan 5.15).
    RegistrationTest,
}

/// Geometry of a placed mark.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MarkGeom {
    /// Vector drawing.
    Path {
        /// Outline.
        path: Path,
        /// Stroke, if stroked.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stroke: Option<Stroke>,
        /// Whether filled (non-zero winding).
        #[serde(default)]
        fill: bool,
        /// Colour.
        color: MarkColor,
    },
    /// Text.
    Text {
        /// Lines of text, top to bottom.
        runs: Vec<TextRun>,
        /// Font id of the bundled fonts.
        font: String,
        /// Size in points.
        size: f64,
        /// Colour.
        color: MarkColor,
        /// Text space to sheet.
        ctm: Transform,
    },
    /// Barcode as filled modules.
    Barcode {
        /// Filled modules.
        modules: Path,
        /// Human-readable text, if shown.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        text: Vec<TextRun>,
        /// Size of the text in barcode units; 8 if not given.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text_size: Option<f64>,
        /// Colour.
        color: MarkColor,
        /// Barcode space to sheet.
        ctm: Transform,
    },
    /// Image or PDF page placed as form.
    Form {
        /// What is placed.
        source: FormSource,
        /// Form space to sheet.
        ctm: Transform,
        /// Clip on the sheet, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clip: Option<Path>,
    },
}

/// Stroke of a path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    /// Line width in points.
    pub width: f64,
    /// Dash pattern in points; empty for solid lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dash: Vec<f64>,
}

/// One line of text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextRun {
    /// Text.
    pub text: String,
    /// Start of the baseline in text space.
    pub origin: Point,
}

/// Content of a form mark.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FormSource {
    /// Image file.
    Image {
        /// Path.
        path: String,
    },
    /// Page of a PDF file.
    Pdf {
        /// Path.
        path: String,
        /// Page index, starting at 0.
        page: u32,
    },
}

/// Statistics of an imposed job.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JobStats {
    /// Different sheets.
    pub sheets: u32,
    /// Plates (offset) or forms.
    pub plates: u32,
    /// Printed sides.
    pub sides: u32,
    /// Share of the paper covered by trimmed pages, 0 to 1.
    pub utilization: f64,
    /// Paper not covered by trimmed pages, in square points over all sheets.
    pub waste_area: f64,
    /// Guillotine cuts.
    pub cuts: u32,
    /// Blank pages added.
    pub blank_pages: u32,
    /// Signatures.
    pub signatures: u32,
}

/// A signature in binding order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SigInfo {
    /// Part.
    pub part: PartId,
    /// Index in the part, starting at 0.
    pub index: u32,
    /// Sheet the signature is printed on.
    pub sheet: SheetKey,
    /// Fold scheme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fold_scheme: Option<AssetId>,
    /// Logical pages in reading order; `None` for added blanks.
    pub pages: Vec<Option<PageId>>,
    /// Creep shift of the outermost and innermost leaf, in points.
    #[serde(default)]
    pub creep_range: [f64; 2],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_bounds_and_transform() {
        let p = Path::rect(Rect::new(10.0, 20.0, 30.0, 50.0));
        assert_eq!(p.bounds(), Some(Rect::new(10.0, 20.0, 30.0, 50.0)));
        let moved = p.transformed(Transform::translate(5.0, -5.0));
        assert_eq!(moved.bounds(), Some(Rect::new(15.0, 15.0, 35.0, 45.0)));
        assert_eq!(Path::default().bounds(), None);
    }

    #[test]
    fn path_serializes_as_segment_list() {
        let p = Path::line(Point::new(0.0, 0.0), Point::new(1.0, 2.0));
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(
            json,
            r#"[{"op":"move_to","to":{"x":0.0,"y":0.0}},{"op":"line_to","to":{"x":1.0,"y":2.0}}]"#
        );
        assert_eq!(serde_json::from_str::<Path>(&json).unwrap(), p);
    }
}
