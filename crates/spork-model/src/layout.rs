// SPDX-License-Identifier: GPL-3.0-or-later

//! Layouts: sheet setup, generator, page assignment, marks (plan 4.4).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use spork_expr::PageRange;
use spork_geom::{Edge, Insets, Length, Point, Quadrant, Rect, Rotation, Side, Size, Transform};

use crate::common::{
    AssetId, Axis, Count, GangItemId, Grain, Grid, LayoutId, LengthRect, Orientation, PageId,
    PartId, ProductId, SideLay, SlotId,
};
use crate::marks::MarkInstance;

/// How pages of one or more parts come onto sheets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    /// Id.
    pub id: LayoutId,
    /// Name.
    pub name: String,
    /// Parts placed by this layout (gang layouts: parts of several products).
    #[serde(default)]
    pub parts: Vec<PartId>,
    /// Press, paper and sheet.
    #[serde(default)]
    pub sheet: SheetSetup,
    /// What produces the slots.
    pub generator: Generator,
    /// Which pages go to this layout.
    #[serde(default)]
    pub assignment: Assignment,
    /// Marks.
    #[serde(default)]
    pub marks: Vec<MarkInstance>,
    /// Gaps between blocks.
    #[serde(default)]
    pub gutters: GutterSet,
    /// Creep compensation.
    #[serde(default)]
    pub creep: CreepSettings,
    /// Where the block sits in the printable area.
    #[serde(default)]
    pub alignment: BlockAlignment,
    /// Manual changes to single slots; kept on every recomputation.
    #[serde(default)]
    pub overrides: Vec<SlotOverride>,
    /// One piece per record of the job's data source (Spec VDP 3).
    #[serde(default, skip_serializing_if = "is_default")]
    pub variable_data: bool,
    /// Guides on the sheets of the layout (plan 7.5). They help placing in the canvas, never
    /// print and do not change the result of the engine.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<Guide>,
}

impl Layout {
    /// A layout with default sheet, marks and alignment.
    #[must_use]
    pub fn new(id: LayoutId, name: impl Into<String>, generator: Generator) -> Self {
        Self {
            id,
            name: name.into(),
            parts: Vec::new(),
            sheet: SheetSetup::default(),
            generator,
            assignment: Assignment::default(),
            marks: Vec::new(),
            gutters: GutterSet::default(),
            creep: CreepSettings::default(),
            alignment: BlockAlignment::default(),
            overrides: Vec::new(),
            variable_data: false,
            guides: Vec::new(),
        }
    }
}

/// Rules that send pages to a layout (plan 5.16).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    /// All rules must match; none means all pages of the layout's parts.
    #[serde(default)]
    pub rules: Vec<AssignRule>,
}

/// One assignment rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AssignRule {
    /// Pages by range expression.
    PageRange {
        /// The range, e.g. `"1-16"`.
        range: PageRange,
    },
    /// Pages of a trimmed size.
    PageSize {
        /// Size.
        size: Size<Length>,
        /// Allowed difference per side.
        tolerance: Length,
    },
    /// The first n sheets; the rest goes to the next layout.
    SheetCount {
        /// Number of sheets.
        first_n_sheets: u32,
    },
}

/// Press, paper, sheet and how it is printed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SheetSetup {
    /// Press.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub press: Option<AssetId>,
    /// Paper.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paper: Option<AssetId>,
    /// Orientation of the sheet.
    pub orientation: Orientation,
    /// Sheet size.
    pub sheet_size: SheetSizeSpec,
    /// Printing method.
    pub work_style: WorkStyle,
    /// Plate, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plate: Option<PlateSetup>,
    /// Grain direction.
    pub grain: Grain,
    /// Gripper margin.
    pub gripper: Length,
    /// Side lay.
    pub side_lay: SideLay,
    /// Non-printable margins; `None` takes them from the press.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub non_printable: Option<Insets<Length>>,
    /// Duplex registration correction; `None` takes it from the press.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub back_registration: Option<DuplexOffset>,
}

/// Size of the sheet.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SheetSizeSpec {
    /// Fixed size.
    Fixed {
        /// Width and height.
        size: Size<Length>,
    },
    /// Block of slots plus margins.
    FromLayout {
        /// Margins around the block.
        margins: Insets<Length>,
    },
}

impl Default for SheetSizeSpec {
    fn default() -> Self {
        Self::FromLayout {
            margins: Insets::uniform(Length::ZERO),
        }
    }
}

/// Printing method.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkStyle {
    /// One side only.
    #[default]
    Simplex,
    /// Separate forms for front and back (Schön- und Widerdruck).
    WorkAndBack,
    /// One form, turned over the side (Umschlagen).
    WorkAndTurn,
    /// One form, tumbled over the gripper edge (Umstülpen).
    WorkAndTumble,
    /// Both sides in one pass (Perfektor).
    Perfecting,
    /// One form, turned by 180° in the plane.
    WorkAndTwist,
}

impl WorkStyle {
    /// Maps a point of the front onto the same point of the paper on the back, both sides seen
    /// facing the viewer: the sheet turns over its vertical axis, or over its horizontal axis
    /// when it is tumbled or printed on a perfecting press.
    #[must_use]
    pub fn back_transform(self, paper: Rect) -> Transform {
        match self {
            Self::Perfecting | Self::WorkAndTumble => Transform::mirror_y(paper.y0 + paper.y1),
            _ => Transform::mirror_x(paper.x0 + paper.x1),
        }
    }
}

/// Plate of an offset press.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlateSetup {
    /// Plate size.
    pub size: Size<Length>,
    /// Distance from the plate's leading edge to the sheet's leading edge (Plattenbezug).
    pub sheet_offset: Length,
}

/// Affine correction of the back side in duplex digital printing (plan 5.15).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct DuplexOffset {
    /// Shift to the right.
    pub dx: Length,
    /// Shift upwards.
    pub dy: Length,
    /// Rotation clockwise in degrees.
    pub rotation: f64,
    /// Horizontal scale factor.
    pub scale_x: f64,
    /// Vertical scale factor.
    pub scale_y: f64,
    /// Horizontal shear factor.
    pub shear: f64,
}

impl Default for DuplexOffset {
    fn default() -> Self {
        Self {
            dx: Length::ZERO,
            dy: Length::ZERO,
            rotation: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            shear: 0.0,
        }
    }
}

impl DuplexOffset {
    /// The correction on an output page of `page` size in points: about the centre of the
    /// page scale, shear, rotation clockwise, then the shift (plan 5.15, spec `engine-passer`).
    #[must_use]
    pub fn transform(&self, page: Size) -> Transform {
        let (cx, cy) = (page.w / 2.0, page.h / 2.0);
        Transform::translate(-cx, -cy)
            .then(Transform::scale(self.scale_x, self.scale_y))
            .then(Transform::new(1.0, 0.0, self.shear, 1.0, 0.0, 0.0))
            .then(Transform::rotate_cw(self.rotation))
            .then(Transform::translate(
                cx + self.dx.to_pt(),
                cy + self.dy.to_pt(),
            ))
    }
}

/// Produces the slots of a layout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Generator {
    /// Folded signatures.
    Signature {
        /// Fold scheme.
        scheme: AssetId,
        /// Signatures per sheet.
        #[serde(default)]
        n_up: Grid,
        /// What fills further signature positions.
        #[serde(default)]
        block_content: BlockContent,
        /// Gathering or inserting.
        #[serde(default)]
        collect: Collect,
        /// Sheets per section, gathered and folded as a stack; auto is one sheet.
        #[serde(default)]
        sheets_per_section: Count,
        /// Which schemes in which order.
        #[serde(default)]
        signature_plan: SignaturePlan,
        /// Where added blank pages go.
        #[serde(default, skip_serializing_if = "is_default")]
        blanks: BlankPlacement,
        /// Margins and bleed of the page cells.
        #[serde(default)]
        cell: StripCellParams,
    },
    /// The same slot size in rows and columns.
    StepRepeat {
        /// Rows.
        #[serde(default)]
        rows: Count,
        /// Columns.
        #[serde(default)]
        cols: Count,
        /// Trimmed size of a slot.
        slot_size: Size<Length>,
        /// Rotation of the slots.
        #[serde(default)]
        rotation: SlotRotation,
        /// Gaps or pitch.
        #[serde(default)]
        spacing: Spacing,
        /// Height per row, otherwise the slot height.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        row_heights: Option<Vec<Length>>,
        /// Width per column, otherwise the slot width.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        col_widths: Option<Vec<Length>>,
        /// Which pages go where on the front.
        #[serde(default)]
        front: Pattern,
        /// Which pages go where on the back.
        #[serde(default)]
        back: BackPattern,
        /// What happens with free slots on the last sheet.
        #[serde(default)]
        fill_last_sheet: FillLastSheet,
    },
    /// Cut and stack: the stack is cut and the piles put together in order.
    CutStack {
        /// Rows.
        rows: u32,
        /// Columns.
        cols: u32,
        /// Trimmed size of a slot.
        slot_size: Size<Length>,
        /// Order of the stacks.
        #[serde(default)]
        stack_order: StackOrder,
        /// Sheets per stack, limited by the guillotine.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_stack: Option<u32>,
        /// Where free slots go.
        #[serde(default)]
        blank_slots: BlankSlots,
        /// Print both sides.
        #[serde(default)]
        duplex: bool,
        /// Copies per item.
        #[serde(default = "one")]
        copies: u32,
        /// Pieces per slot; number and data record count per piece.
        #[serde(default = "one")]
        items_per_slot: u32,
        /// Rows or columns that run on sequentially (lane mode); 0 is off.
        #[serde(default)]
        sequential_lanes: u32,
        /// Direction of the lanes.
        #[serde(default)]
        lane_axis: Axis,
    },
    /// Pages in sequence, n per sheet.
    NUpSequential {
        /// Rows.
        rows: u32,
        /// Columns.
        cols: u32,
        /// Trimmed size of a slot.
        slot_size: Size<Length>,
        /// Order of the slots.
        #[serde(default)]
        order: NUpOrder,
        /// Copies of each page.
        #[serde(default = "one")]
        copies_per_page: u32,
        /// What happens with free slots on the last sheet.
        #[serde(default)]
        fill_last_sheet: FillLastSheet,
        /// Back sides.
        #[serde(default)]
        duplex_mode: DuplexMode,
    },
    /// Several products on one sheet (Sammelform) or nesting.
    Gang {
        /// What goes on the sheet.
        items: Vec<GangItem>,
        /// What to optimize for.
        #[serde(default)]
        strategy: GangStrategy,
        /// Only layouts that can be cut with straight guillotine cuts.
        #[serde(default)]
        guillotine_only: bool,
        /// Block arrangement: through cuts split the sheet into strips, cuts across them split
        /// each strip into rows, and cuts across those split each row into pieces. A row holds
        /// one product in one orientation; the rows of a product lie together as a block with
        /// the same columns. Implies `guillotine_only`.
        #[serde(default = "yes", skip_serializing_if = "is_true")]
        blocks: bool,
        /// Gap between the bleed of neighbouring pieces, and between the halves of a doubled
        /// form.
        #[serde(default)]
        spacing: Length,
        /// At most this many forms (patterns), each with its own run.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_forms: Option<u32>,
        /// Cost of one more form in sheets (make-ready, plates), weighed against the sheets it
        /// saves.
        #[serde(default)]
        form_cost: f64,
    },
    /// A large page split into tiles (posters).
    Tiling {
        /// Overlap of neighbouring tiles.
        overlap: Length,
        /// Edge with a glue strip.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        glue_edge: Option<Edge>,
        /// Order of the tiles.
        #[serde(default)]
        tile_order: Axis,
        /// Equal tiles, or full tiles with the rest in the last column and row.
        #[serde(default)]
        tile_size: TileSize,
        /// Print tile labels.
        #[serde(default)]
        labels: bool,
        /// Alignment marks on the overlap.
        #[serde(default = "yes")]
        align_marks: bool,
    },
    /// Free placement (Freie Montage).
    Manual {
        /// The slots.
        slots: Vec<SlotDef>,
    },
}

fn one() -> u32 {
    1
}

/// Content of further signature positions on a sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BlockContent {
    /// Further signatures.
    #[default]
    Successive,
    /// The same signature again (Doppelnutzen).
    Repeat,
    /// Come and go (Kommen und Gehen).
    ComeAndGo,
}

/// How signatures are put together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Collect {
    /// Gathering (Zusammentragen).
    #[default]
    Gathering,
    /// Inserting (Ineinanderstecken).
    Inserting,
}

/// Which fold schemes in which order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SignaturePlan {
    /// The engine picks how often it takes each allowed scheme (plan 5.4).
    Auto {
        /// Schemes allowed besides the layout's scheme, e.g. what the folding machine folds.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        schemes: Vec<AssetId>,
        /// Where signatures smaller than the largest go.
        #[serde(default, skip_serializing_if = "is_default")]
        small: SmallSignatures,
        /// Weights of the targets.
        #[serde(default, skip_serializing_if = "is_default")]
        weights: PlanWeights,
    },
    /// Given schemes in order.
    Manual {
        /// Fold schemes.
        schemes: Vec<AssetId>,
    },
}

impl SignaturePlan {
    /// The schemes the plan names besides the layout's scheme.
    #[must_use]
    pub fn schemes(&self) -> &[AssetId] {
        match self {
            Self::Auto { schemes, .. } | Self::Manual { schemes } => schemes,
        }
    }
}

impl Default for SignaturePlan {
    fn default() -> Self {
        Self::Auto {
            schemes: Vec::new(),
            small: SmallSignatures::default(),
            weights: PlanWeights::default(),
        }
    }
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// Where the blank pages go that fill the last signature (plan 5.4).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BlankPlacement {
    /// After the last page.
    #[default]
    End,
    /// Before the last page, so that the last page stays the last (the back cover).
    BeforeLast,
    /// At these page numbers of the part, from 1; blanks left over go at the end.
    At {
        /// Page numbers.
        positions: Vec<u32>,
    },
}

/// Where signatures smaller than the largest of the plan go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SmallSignatures {
    /// At the end when gathering, in the middle when inserting.
    #[default]
    Auto,
    /// At the end; when inserting, outside.
    End,
    /// In the middle; when inserting, inside.
    Middle,
    /// At the start; when inserting, outside.
    Start,
}

/// Weights of the targets of the signature plan: the plan with the smallest weighted sum wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PlanWeights {
    /// Per added blank page.
    pub blanks: u32,
    /// Per form (plate set).
    pub forms: u32,
    /// Per signature (section).
    pub signatures: u32,
    /// Per signature smaller than the largest.
    pub small: u32,
}

impl Default for PlanWeights {
    fn default() -> Self {
        Self {
            blanks: 4,
            forms: 2,
            signatures: 1,
            small: 1,
        }
    }
}

/// Margins and bleed of the cells of a signature (semantics of JDF `StripCellParams`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct StripCellParams {
    /// Head trim.
    pub trim_head: Length,
    /// Foot trim.
    pub trim_foot: Length,
    /// Face trim.
    pub trim_face: Length,
    /// Spine gap (Bundsteg).
    pub spine: Length,
    /// Milling margin (Fräsrand).
    pub milling: Length,
    /// Lip (Vorfalz).
    pub lip: Length,
    /// Side with the lip.
    pub lip_side: Side,
    /// Bleed of the pages.
    pub bleed: BleedSpec,
    /// Horizontal cut gutter, between rows of signatures.
    pub cut_gutter_h: Length,
    /// Vertical cut gutter, between columns of signatures.
    pub cut_gutter_v: Length,
    /// How pages face each other across the cut.
    pub orientation_policy: OrientationPolicy,
}

/// How pages face each other across a cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrientationPolicy {
    /// Heads meet.
    HeadToHead,
    /// Head meets foot.
    HeadToFoot,
    /// The engine decides.
    #[default]
    Auto,
}

/// Bleed of a page in a slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BleedSpec {
    /// Where the bleed comes from.
    pub source: BleedSource,
    /// Upper limit, e.g. for an oversized BleedBox. Effective bleed is the minimum of
    /// available, wanted and maximum (plan 5.2). Negative values lie inside the trimmed size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<Insets<Length>>,
}

/// Where bleed comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BleedSource {
    /// The BleedBox of the page.
    #[default]
    FromPage,
    /// Fixed per edge.
    Fixed {
        /// Bleed per edge.
        insets: Insets<Length>,
    },
}

/// Creep compensation (plan 5.4, 5.11).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct CreepSettings {
    /// How pages are moved.
    pub method: CreepMethod,
    /// How much.
    pub amount: CreepAmount,
}

/// How creep is compensated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CreepMethod {
    /// No compensation.
    #[default]
    Off,
    /// Shift pages towards the spine.
    Shift {
        /// The leaf without shift.
        zero_leaf: LeafIndex,
    },
    /// Scale pages.
    Scale,
}

/// A leaf, counted from the outside or from the inside.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LeafIndex {
    /// Where counting starts.
    pub from: LeafFrom,
    /// Index, starting at 0.
    pub index: u32,
}

/// Where leaf counting starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LeafFrom {
    /// The outermost leaf.
    #[default]
    Outside,
    /// The innermost leaf.
    Inside,
}

/// Amount of creep.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CreepAmount {
    /// From the paper thickness.
    FromPaper {
        /// Calibration factor (default 1).
        factor: f64,
        /// Growth model.
        model: CreepModel,
    },
    /// One value per leaf.
    Table {
        /// Shift per leaf from the outside.
        per_leaf: Vec<Length>,
    },
}

impl Default for CreepAmount {
    fn default() -> Self {
        Self::FromPaper {
            factor: 1.0,
            model: CreepModel::Linear,
        }
    }
}

/// How creep grows towards the middle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CreepModel {
    /// Linear with the leaf count.
    #[default]
    Linear,
    /// Half circle of the fold (π/2 × thickness per leaf).
    HalfPi,
}

/// Gaps between blocks on the sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct GutterSet {
    /// Gap between columns.
    pub between_columns: Length,
    /// Gap between rows.
    pub between_rows: Length,
}

/// A guide line on the sheets of a layout, the same on front and back.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Guide {
    /// Direction of the line.
    pub orientation: GuideOrientation,
    /// Distance from the left (vertical guides) or bottom (horizontal guides) edge of the
    /// paper.
    pub position: Length,
    /// The line can neither be moved nor deleted in the canvas, nor is it hit.
    #[serde(default, skip_serializing_if = "is_default")]
    pub locked: bool,
}

/// Direction of a guide line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GuideOrientation {
    /// A vertical line at a fixed x.
    Vertical,
    /// A horizontal line at a fixed y.
    Horizontal,
}

/// Where the block of slots sits in the printable area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BlockAlignment {
    /// Centred.
    #[default]
    Center,
    /// At the gripper edge.
    Gripper,
    /// At the side lay.
    SideLay,
    /// At an offset from the lower-left corner of the printable area.
    Offset {
        /// Offset.
        offset: Point<Length>,
    },
}

/// Manual change to one slot, applied after the generator.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SlotOverride {
    /// Which slot.
    pub slot: SlotKey,
    /// Additional shift.
    #[serde(default)]
    pub offset: Point<Length>,
    /// Replacement rotation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<Rotation>,
    /// Leave the slot empty.
    #[serde(default)]
    pub hidden: bool,
}

/// Stable address of a generated slot: sheet side and position in the generator's template.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct SlotKey {
    /// Sheet side.
    pub side: Side,
    /// Position in the template, starting at 0.
    pub index: u32,
}

/// Rotation of step-and-repeat slots.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SlotRotation {
    /// All slots the same.
    Fixed {
        /// Rotation.
        rotation: Quadrant,
    },
    /// The engine picks the rotation that fits most slots.
    AutoBest,
    /// One rotation per row, repeated.
    PerRow {
        /// Rotations.
        rotations: Vec<Quadrant>,
    },
}

impl Default for SlotRotation {
    fn default() -> Self {
        Self::Fixed {
            rotation: Quadrant::R0,
        }
    }
}

/// Spacing of step-and-repeat slots.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Spacing {
    /// Gaps between slots.
    Gutters {
        /// Horizontal gap.
        h: Length,
        /// Vertical gap.
        v: Length,
    },
    /// Margin and pitch (label sheets).
    Pitch {
        /// Horizontal pitch.
        x: Length,
        /// Vertical pitch.
        y: Length,
        /// Position of the first slot.
        origin: Point<Length>,
    },
}

impl Default for Spacing {
    fn default() -> Self {
        Self::Gutters {
            h: Length::ZERO,
            v: Length::ZERO,
        }
    }
}

/// Which pages go where on the front.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Pattern {
    /// The same page in every slot.
    #[default]
    SamePage,
    /// One page per row.
    PerRow,
    /// One page per column.
    PerCol,
    /// Pages in sequence, each `copies_per_page` times.
    Sequence {
        /// Copies of each page.
        copies_per_page: u32,
    },
    /// Explicit matrix of page positions (1-based in the assigned pages; `null` is empty).
    Matrix {
        /// Rows from the top, each with one entry per column.
        cells: Vec<Vec<Option<u32>>>,
    },
}

/// Which pages go on the back.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BackPattern {
    /// The page after each front page.
    #[default]
    DuplexPairs,
    /// The same page on every back slot.
    SamePage {
        /// The page.
        page: PageId,
    },
    /// Nothing on the back.
    None,
    /// Explicit matrix, as on the front.
    Matrix {
        /// Rows from the top.
        cells: Vec<Vec<Option<u32>>>,
    },
}

/// Free slots on the last sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FillLastSheet {
    /// Leave empty.
    #[default]
    Blank,
    /// Continue from the start.
    Cycle,
}

/// Order of stacks in cut and stack.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StackOrder {
    /// Row by row.
    #[default]
    RowMajor,
    /// Column by column.
    ColMajor,
    /// Direction changes from row to row.
    Snake,
}

/// Where free slots go in cut and stack.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BlankSlots {
    /// At the end.
    #[default]
    AtEnd,
    /// Spread evenly.
    Spread,
}

/// Slot order of sequential n-up.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum NUpOrder {
    /// Row by row (Z).
    #[default]
    ZRow,
    /// Column by column (N).
    NCol,
    /// Given order of slot indices.
    Custom {
        /// Slot indices.
        order: Vec<u32>,
    },
}

/// Back sides of sequential n-up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DuplexMode {
    /// Front only.
    #[default]
    Off,
    /// The next page on the back.
    DuplexPairs,
}

/// An item of a gang layout.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GangItem {
    /// Id.
    pub id: GangItemId,
    /// The product.
    pub product: ProductId,
    /// Copies needed.
    pub quantity: u64,
    /// May be rotated by 90°.
    #[serde(default = "yes")]
    pub allow_rotation: bool,
    /// Higher comes first when space is short.
    #[serde(default)]
    pub priority: u32,
}

fn yes() -> bool {
    true
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_true(value: &bool) -> bool {
    *value
}

/// How tiles share a poster along each axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TileSize {
    /// All cells of an axis alike.
    #[default]
    Equal,
    /// Full cells from the left and the top; the last column and row take the rest.
    SmallerEdges,
}

/// Goal of gang planning.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GangStrategy {
    /// Fewest sheets.
    #[default]
    MinSheets,
    /// Least waste.
    MinWaste,
}

/// A slot of a manual layout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SlotDef {
    /// Id.
    pub id: SlotId,
    /// Trimmed rectangle on the sheet.
    pub trim_rect: LengthRect,
    /// Rotation of the content.
    #[serde(default)]
    pub rotation: Rotation,
    /// Bleed.
    #[serde(default)]
    pub bleed: BleedSpec,
    /// What goes in.
    #[serde(default)]
    pub content: SlotContent,
    /// Corners with crop marks.
    #[serde(default)]
    pub crop_marks: CornerSet,
    /// Label in the preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Content of a manual slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SlotContent {
    /// Empty.
    #[default]
    Empty,
    /// A given page.
    Page {
        /// The page.
        page: PageId,
    },
    /// The n-th page assigned to the layout (starting at 0), per sheet.
    Assigned {
        /// Position.
        index: u32,
    },
}

/// Corners of a rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct CornerSet {
    /// Top left.
    pub top_left: bool,
    /// Top right.
    pub top_right: bool,
    /// Bottom left.
    pub bottom_left: bool,
    /// Bottom right.
    pub bottom_right: bool,
}

impl Default for CornerSet {
    fn default() -> Self {
        Self {
            top_left: true,
            top_right: true,
            bottom_left: true,
            bottom_right: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use spork_geom::Point;

    use super::*;

    /// Where `offset` moves the point `rel` off the centre of a 200 × 100 page.
    fn moved(offset: DuplexOffset, rel: (f64, f64)) -> Point {
        offset
            .transform(Size::new(200.0, 100.0))
            .apply(Point::new(100.0 + rel.0, 50.0 + rel.1))
    }

    #[test]
    fn duplex_correction_scales_shears_turns_and_shifts_about_the_centre() {
        let none = DuplexOffset::default();
        assert!(moved(none, (-100.0, -50.0)).approx_eq(Point::new(0.0, 0.0)));
        let shift = DuplexOffset {
            dx: Length::pt(2.0),
            dy: Length::pt(-1.0),
            ..none
        };
        assert!(moved(shift, (0.0, 0.0)).approx_eq(Point::new(102.0, 49.0)));
        let wide = DuplexOffset {
            scale_x: 2.0,
            ..none
        };
        assert!(moved(wide, (-100.0, -50.0)).approx_eq(Point::new(-100.0, 0.0)));
        // Scale before shear: (0, 10) → (0, 20) → (10, 20).
        let sheared = DuplexOffset {
            scale_y: 2.0,
            shear: 0.5,
            ..none
        };
        assert!(moved(sheared, (0.0, 10.0)).approx_eq(Point::new(110.0, 70.0)));
        // Shear before the clockwise turn: (0, 10) → (5, 10) → (10, −5).
        let turned = DuplexOffset {
            rotation: 90.0,
            shear: 0.5,
            ..none
        };
        assert!(moved(turned, (0.0, 10.0)).approx_eq(Point::new(110.0, 45.0)));
        // The shift comes last, unturned.
        let both = DuplexOffset {
            rotation: 90.0,
            ..shift
        };
        assert!(moved(both, (10.0, 0.0)).approx_eq(Point::new(102.0, 39.0)));
    }
}
