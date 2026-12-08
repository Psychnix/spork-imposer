// SPDX-License-Identifier: GPL-3.0-or-later

//! Fold schemes (plan 4.5) and marks (plan 4.6).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use spork_expr::{Expression, Template};
use spork_geom::{Anchor9, Edge, Length, Point, Rotation, Size};

use crate::common::{AssetId, Grid, MarkId, PartId};

/// A fold scheme. Page positions are not stored: the engine simulates the folds (plan 5.3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FoldScheme {
    /// Id, e.g. `"fold.f16-7"`.
    pub id: AssetId,
    /// Name.
    pub name: String,
    /// Pages of one signature.
    pub pages: u32,
    /// Panels of the unfolded sheet.
    pub grid: Grid,
    /// Folds in order.
    pub folds: Vec<Fold>,
    /// Width rules for panels of unequal width (roll fold).
    #[serde(default)]
    pub panels: Vec<PanelWidthRule>,
    /// Which fold forms the spine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spine_fold_index: Option<u32>,
    /// Name in the JDF fold catalog, e.g. `"F16-7"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jdf_name: Option<String>,
}

/// One fold.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fold {
    /// Direction of the fold line.
    pub axis: FoldAxis,
    /// Where the fold is.
    pub at: FoldPosition,
    /// Fold the moving part over or under.
    pub direction: FoldDirection,
    /// Which part moves.
    pub which: FoldPart,
}

/// Direction of a fold line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FoldAxis {
    /// Vertical line.
    V,
    /// Horizontal line.
    H,
}

/// Position of a fold.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FoldPosition {
    /// Fraction of the current width or height.
    Fraction {
        /// 0 to 1.
        value: f64,
    },
    /// Distance from the left or bottom edge.
    Absolute {
        /// Distance.
        offset: Length,
    },
}

/// Fold over or under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FoldDirection {
    /// Over (towards the viewer).
    Over,
    /// Under.
    Under,
}

/// Which part of the sheet moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FoldPart {
    /// Left or bottom part.
    First,
    /// Right or top part.
    Second,
}

/// Width of one panel of an unequal fold.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PanelWidthRule {
    /// Panel index from the left, starting at 0.
    pub panel: u32,
    /// Its width.
    pub width: PanelWidth,
}

/// Width of a panel.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PanelWidth {
    /// Equal share.
    Equal,
    /// Shorter than the others by an amount (inside panels of a roll fold).
    Shorter {
        /// Amount.
        by: Length,
    },
    /// Fixed.
    Fixed {
        /// Width.
        width: Length,
    },
}

/// A mark placed in a layout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkInstance {
    /// Id.
    pub id: MarkId,
    /// The definition.
    pub def: MarkDefRef,
    /// Switched on.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Changed fields of the definition (JSON merge patch).
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub overrides: serde_json::Map<String, serde_json::Value>,
    /// The piece of a slot whose counter and record the mark shows, from 1; values above the
    /// pieces per slot count as the last (Spec VDP 4).
    #[serde(default = "first_piece", skip_serializing_if = "is_first_piece")]
    #[schemars(range(min = 1))]
    pub piece: u32,
}

fn yes() -> bool {
    true
}

fn first_piece() -> u32 {
    1
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde predicate signature"
)]
fn is_first_piece(piece: &u32) -> bool {
    *piece == 1
}

/// A mark definition from the library or inside the job.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MarkDefRef {
    /// From the library (snapshot in the job).
    Library {
        /// Asset id.
        id: AssetId,
    },
    /// Defined in the job.
    Inline {
        /// The definition.
        def: Box<MarkDef>,
    },
}

/// Definition of a mark.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkDef {
    /// Id.
    pub id: AssetId,
    /// Name.
    pub name: String,
    /// What the mark is.
    pub kind: MarkKind,
    /// Where it is anchored.
    pub anchor: MarkAnchor,
    /// How often it repeats.
    #[serde(default)]
    pub repeat: RepeatRule,
    /// When it is shown.
    #[serde(default)]
    pub visibility: Visibility,
    /// Rotation.
    #[serde(default)]
    pub rotation: Rotation,
    /// Different rotation on the back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation_back: Option<Rotation>,
    /// Shift as expressions over `sheet.index` and `signature.index`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shift: Option<MarkShift>,
    /// Below or above the page content.
    #[serde(default)]
    pub stacking: Stacking,
    /// Colour.
    #[serde(default)]
    pub color: MarkColor,
    /// Name of the optional content group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    /// Knockout margin around the mark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knockout: Option<Length>,
    /// Overprint.
    #[serde(default)]
    pub overprint: bool,
}

/// Shift of a mark per sheet or signature, e.g. `3mm * signature.index`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkShift {
    /// Horizontal shift.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<Expression>,
    /// Vertical shift.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<Expression>,
}

/// Kinds of marks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MarkKind {
    /// Crop marks.
    Crop {
        /// Line length.
        length: Length,
        /// Distance from the trim corner.
        offset: Length,
        /// Line width.
        width: Length,
    },
    /// Bleed marks.
    Bleed {
        /// Line length.
        length: Length,
        /// Distance from the bleed corner.
        offset: Length,
        /// Line width.
        width: Length,
    },
    /// Fold marks.
    Fold {
        /// Line length.
        length: Length,
        /// Line width.
        width: Length,
        /// Dash length; solid without.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dash: Option<Length>,
    },
    /// Collating marks on the spine.
    Collating {
        /// Width.
        w: Length,
        /// Height.
        h: Length,
        /// Step per signature.
        step: Length,
        /// Text next to the mark.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<Template>,
    },
    /// Registration mark.
    Registration {
        /// Shape.
        #[serde(default)]
        style: RegistrationStyle,
        /// Size.
        size: Length,
    },
    /// Centre mark at the sheet edge.
    CenterMark {
        /// Size.
        size: Length,
    },
    /// Side lay mark.
    SideLay {
        /// Size.
        size: Length,
    },
    /// Gripper mark.
    Gripper {
        /// Size.
        size: Length,
    },
    /// Colour control strip.
    ColorBar {
        /// Patches.
        patches: PatchSource,
        /// Size of one patch.
        patch_size: Size<Length>,
        /// Tint steps in percent.
        #[serde(default)]
        tint_steps: Vec<f64>,
        /// Grey balance patches from C, M and Y next to black.
        #[serde(default)]
        gray_balance: bool,
    },
    /// Text.
    Text {
        /// Text template.
        template: Template,
        /// Font family.
        font: String,
        /// Font size.
        size: Length,
        /// Alignment.
        #[serde(default)]
        align: TextAlign,
        /// Frame for wrapping.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        frame: Option<Size<Length>>,
        /// Wrap lines in the frame.
        #[serde(default)]
        wrap: bool,
        /// Shrink to fit the frame.
        #[serde(default)]
        fit: TextFit,
    },
    /// Numbering.
    Numbering {
        /// First number.
        start: i64,
        /// Last number.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end: Option<i64>,
        /// Step; negative counts down.
        #[serde(default = "one")]
        step: i64,
        /// Fixed number of digits; 0 is as needed.
        #[serde(default)]
        digits: u32,
        /// Text before.
        #[serde(default)]
        prefix: String,
        /// Text after.
        #[serde(default)]
        suffix: String,
        /// Font family.
        font: String,
        /// Font size.
        size: Length,
    },
    /// Barcode or 2D code.
    Barcode {
        /// Symbology.
        symbology: Symbology,
        /// Content as template.
        data: Template,
        /// Size.
        size: Size<Length>,
        /// Quiet zone.
        #[serde(default)]
        quiet_zone: Length,
    },
    /// Line, rectangle or ellipse.
    Shape {
        /// Geometry.
        geom: ShapeGeom,
        /// Line width; no outline without.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stroke: Option<Length>,
        /// Fill with the mark colour.
        #[serde(default)]
        fill: bool,
    },
    /// Raster image.
    Image {
        /// Path to the image.
        path: String,
        /// On the back.
        #[serde(default)]
        back: BackMode,
    },
    /// A page of a PDF file.
    PdfMark {
        /// Path to the PDF.
        source: String,
        /// Page, starting at 1.
        page: u32,
        /// On the back.
        #[serde(default)]
        back: BackMode,
    },
    /// Registration marks for cutting plotters and cutting machines.
    CutterRegistration {
        /// Mark set of the cutting system from the library.
        profile: AssetId,
    },
}

fn one() -> i64 {
    1
}

/// Patches of a colour bar.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PatchSource {
    /// Process and spot colours found in the sources.
    #[default]
    FromAnalysis,
    /// Given colours.
    List {
        /// Colours.
        colors: Vec<MarkColor>,
    },
}

/// Alignment of text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    /// Left.
    #[default]
    Left,
    /// Centre.
    Center,
    /// Right.
    Right,
}

/// What happens with text that does not fit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TextFit {
    /// Nothing.
    #[default]
    None,
    /// Shrink.
    Shrink,
}

/// Barcode symbologies (rendered by libzint, ADR-0010).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Symbology {
    /// Code 128.
    Code128,
    /// EAN-13.
    Ean13,
    /// EAN-8.
    Ean8,
    /// UPC-A.
    UpcA,
    /// Code 39.
    Code39,
    /// ITF-14.
    Itf14,
    /// Data Matrix.
    DataMatrix,
    /// QR Code.
    Qr,
    /// PDF417.
    Pdf417,
    /// Aztec.
    Aztec,
    /// Any other libzint symbology by number.
    Other {
        /// libzint symbology number.
        zint: i32,
    },
}

/// Geometry of a shape mark.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ShapeGeom {
    /// Line from the anchor to `to` (relative).
    Line {
        /// End point relative to the anchor.
        to: Point<Length>,
    },
    /// Rectangle.
    Rect {
        /// Size.
        size: Size<Length>,
    },
    /// Strip along the whole sheet edge.
    Strip {
        /// Edge.
        edge: Edge,
        /// Thickness.
        thickness: Length,
    },
    /// Ellipse.
    Ellipse {
        /// Size.
        size: Size<Length>,
    },
}

/// Shape of a registration mark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RegistrationStyle {
    /// Cross in a circle.
    #[default]
    CrossCircle,
    /// Plain cross.
    Cross,
    /// Circle.
    Circle,
    /// Star of segments, for checking slur and doubling.
    Star,
}

/// How an image or PDF mark appears on the back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BackMode {
    /// The same.
    #[default]
    Same,
    /// Mirrored.
    Mirrored,
}

/// Where a mark is anchored.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MarkAnchor {
    /// The sheet.
    Sheet(AnchorAt),
    /// The plate.
    Plate(AnchorAt),
    /// The printable area.
    PrintableArea(AnchorAt),
    /// The block of slots.
    LayoutBlock(AnchorAt),
    /// Each slot.
    Slot {
        /// Point or every corner.
        at: SlotAnchor,
        /// Offset.
        #[serde(default)]
        offset: Point<Length>,
    },
    /// The spine of each signature.
    SignatureSpine {
        /// Offset.
        #[serde(default)]
        offset: Point<Length>,
    },
    /// Each fold line.
    FoldLine {
        /// Offset.
        #[serde(default)]
        offset: Point<Length>,
    },
    /// Each cut line.
    CutLine {
        /// Offset.
        #[serde(default)]
        offset: Point<Length>,
    },
}

impl Default for MarkAnchor {
    fn default() -> Self {
        Self::Sheet(AnchorAt::default())
    }
}

/// An anchor point and an offset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnchorAt {
    /// Anchor point.
    pub anchor: Anchor9,
    /// Offset.
    #[serde(default)]
    pub offset: Point<Length>,
}

/// Anchor of slot marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SlotAnchor {
    /// One point.
    Point {
        /// Anchor point.
        anchor: Anchor9,
    },
    /// Every corner.
    CornerEach,
}

/// Colour of a mark.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MarkColor {
    /// On all separations (`Separation /All`).
    Registration {
        /// Tint, 0 to 1.
        #[serde(default = "full_tint", skip_serializing_if = "is_full_tint")]
        tint: f64,
    },
    /// Process colour, each 0 to 1.
    Process {
        /// Cyan.
        c: f64,
        /// Magenta.
        m: f64,
        /// Yellow.
        y: f64,
        /// Black.
        k: f64,
    },
    /// Spot colour.
    Spot {
        /// Name.
        name: String,
        /// CMYK alternate of the full tint, each 0 to 1.
        alt_cmyk: [f64; 4],
        /// Tint, 0 to 1.
        #[serde(default = "full_tint", skip_serializing_if = "is_full_tint")]
        tint: f64,
    },
    /// One patch per separation (colour bars).
    PerSeparation,
    /// White (knockout).
    White,
}

impl Default for MarkColor {
    fn default() -> Self {
        Self::Registration { tint: 1.0 }
    }
}

fn full_tint() -> f64 {
    1.0
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_full_tint(tint: &f64) -> bool {
    (*tint - 1.0).abs() < f64::EPSILON
}

/// How often a mark is placed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RepeatRule {
    /// Once per sheet.
    #[default]
    PerSheet,
    /// Once per sheet side.
    PerSide,
    /// Once per slot.
    PerSlot,
    /// Once per signature.
    PerSignature,
    /// Once per cut line.
    PerCutLine,
    /// Once per fold line.
    PerFoldLine,
    /// Along an edge at a spacing.
    AlongEdge {
        /// Edge.
        edge: Edge,
        /// Spacing.
        spacing: Length,
    },
}

/// When a mark is shown.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Visibility {
    /// Sides.
    pub sides: SideFilter,
    /// Sheets.
    pub sheets: SheetFilter,
    /// Only for these parts; empty is all.
    pub parts: Vec<PartId>,
    /// Additional condition, e.g. `work_style == 'work_and_turn'`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<Expression>,
}

/// Sheet sides a mark appears on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SideFilter {
    /// Both sides.
    #[default]
    Both,
    /// Front only.
    Front,
    /// Back only.
    Back,
}

/// Sheets a mark appears on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SheetFilter {
    /// All sheets.
    #[default]
    All,
    /// The first sheet of the part.
    First,
    /// The last sheet of the part.
    Last,
}

/// Below or above the page content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Stacking {
    /// Below.
    Below,
    /// Above.
    #[default]
    Above,
}
