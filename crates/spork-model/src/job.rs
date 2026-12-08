// SPDX-License-Identifier: GPL-3.0-or-later

//! The job and its entities (plan 4.3).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use spork_geom::{Anchor9, Length, Point, Quadrant, Size};

use crate::common::{AssetId, JobId, LengthRect, List, PageId, PartId, ProductId, SourceId};
use crate::data::DataSource;
use crate::layout::Layout;
use crate::library::LibrarySnapshots;
use crate::output::{ExportSettings, OutputSettings};

/// Version of the job format written by this build (plan 4.1 item 6).
pub const SCHEMA_VERSION: u32 = 1;

/// An imposition job: the input of the engine and the content of a `.spork` file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Job {
    /// Version of the file format.
    pub schema_version: u32,
    /// Id of the job.
    pub id: JobId,
    /// Name, customer, order number, notes.
    #[serde(default)]
    pub meta: JobMeta,
    /// Source documents.
    #[serde(default)]
    #[schemars(with = "Vec<SourceDoc>")]
    pub sources: List<SourceDoc>,
    /// Page pool; the order lives in the parts.
    #[serde(default)]
    #[schemars(with = "Vec<LogicalPage>")]
    pub pages: List<LogicalPage>,
    /// Products; the user interface hides this level when there is exactly one.
    #[serde(default)]
    #[schemars(with = "Vec<Product>")]
    pub products: List<Product>,
    /// Imposition layouts.
    #[serde(default)]
    #[schemars(with = "Vec<Layout>")]
    pub layouts: List<Layout>,
    /// Mark sets applied to the job.
    #[serde(default)]
    pub mark_sets: Vec<AssetId>,
    /// Records for the variable-data layouts (Spec VDP 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<DataSource>,
    /// PDF output.
    #[serde(default)]
    pub output: OutputSettings,
    /// JDF, CIP3, cut data and reports.
    #[serde(default)]
    pub exports: ExportSettings,
    /// Copies of the library assets the job uses, so that it computes the same everywhere.
    #[serde(default)]
    pub overrides: LibrarySnapshots,
}

impl Job {
    /// An empty job.
    #[must_use]
    pub fn new(id: JobId) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            id,
            meta: JobMeta::default(),
            sources: List::new(),
            pages: List::new(),
            products: List::new(),
            layouts: List::new(),
            mark_sets: Vec::new(),
            data: None,
            output: OutputSettings::default(),
            exports: ExportSettings::default(),
            overrides: LibrarySnapshots::default(),
        }
    }

    /// The page with this id.
    #[must_use]
    pub fn page(&self, id: PageId) -> Option<&LogicalPage> {
        self.pages.iter().find(|p| p.id == id)
    }

    /// The source with this id.
    #[must_use]
    pub fn source(&self, id: SourceId) -> Option<&SourceDoc> {
        self.sources.iter().find(|s| s.id == id)
    }

    /// The part with this id and its product.
    #[must_use]
    pub fn part(&self, id: PartId) -> Option<(&Product, &ProductPart)> {
        self.products.iter().find_map(|p| {
            p.parts
                .iter()
                .find(|part| part.id == id)
                .map(|part| (p, part))
        })
    }
}

/// Descriptive data of a job.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct JobMeta {
    /// Job name.
    pub name: String,
    /// Customer.
    pub customer: String,
    /// Order number.
    pub order_number: String,
    /// Free notes.
    pub notes: String,
    /// Due date as `YYYY-MM-DD`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex(pattern = r"^\d{4}-\d{2}-\d{2}$"))]
    pub due_date: Option<String>,
    /// Tags for search and hotfolder rules.
    pub tags: Vec<String>,
}

/// A source document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceDoc {
    /// Id.
    pub id: SourceId,
    /// PDF or raster image.
    #[serde(default)]
    pub kind: SourceKind,
    /// Absolute path when last saved.
    pub path_abs: String,
    /// Path relative to the job file, if on the same drive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_rel: Option<String>,
    /// SHA-256 of the file, lowercase hex.
    #[schemars(regex(pattern = r"^[0-9a-f]{64}$"))]
    pub sha256: String,
    /// Size in bytes.
    pub size: u64,
    /// Modification time, seconds since 1970 (UTC).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtime: Option<i64>,
    /// Number of pages (1 for images).
    pub page_count: u32,
    /// Resolution in dpi assumed for an image that names none, fixed when the source was
    /// added so the output does not depend on later settings; `None` means 300.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_dpi: Option<u32>,
    /// Where the password comes from; the password itself is never stored (plan 4.9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<SecretRef>,
    /// Key of the cached colour analysis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_info_cache_key: Option<String>,
    /// Whether the file was found and unchanged when last checked.
    #[serde(default)]
    pub status: SourceStatus,
}

/// Kind of source file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// PDF document.
    #[default]
    Pdf,
    /// Raster image (TIFF, JPEG, PNG), placed as one page.
    Image,
}

/// State of a source file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SourceStatus {
    /// Found, hash matches.
    #[default]
    Ok,
    /// Not found.
    Missing,
    /// Found, but changed since it was added.
    Changed,
}

/// Where a password is kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SecretRef {
    /// In the key store of the operating system.
    Keyring {
        /// Service name.
        service: String,
        /// Account name.
        account: String,
    },
    /// Entered for this session only.
    Session,
    /// In an environment variable of the hotfolder service (only its name is stored).
    EnvVar {
        /// Variable name.
        name: String,
    },
}

/// A page of the job: from a source, blank, or a placeholder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LogicalPage {
    /// Id.
    pub id: PageId,
    /// Content.
    pub kind: PageKind,
    /// Label such as `"U1"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Adjustments for this page.
    #[serde(default)]
    pub adjust: PageAdjust,
}

/// What a logical page shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PageKind {
    /// A page of a source document.
    Content {
        /// The source.
        source: SourceId,
        /// Page index in the source, starting at 0.
        page_index: u32,
    },
    /// A blank page (Vakat).
    Blank,
    /// A placeholder of a given size, to be replaced later.
    Placeholder {
        /// Size of the placeholder.
        size: Size<Length>,
    },
}

/// Adjustments of a page (B09).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PageAdjust {
    /// Quarter turn clockwise.
    pub rotate: Quadrant,
    /// Scaling into the slot.
    pub scale: ScaleMode,
    /// Shift.
    pub offset: Point<Length>,
    /// Alignment in the slot.
    pub anchor: Anchor9,
    /// Which box is the trimmed size.
    pub trim_source: BoxChoice,
    /// Where the bleed comes from.
    pub bleed_source: BleedChoice,
    /// Copies of this page in the pattern; overrides `copies_per_page` (step and repeat,
    /// sequential n-up).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copies: Option<u32>,
    /// Mirror left to right (transparent film, back-printed media).
    pub mirror: bool,
    /// Keep the slot but leave the page out of the output.
    pub skip_output: bool,
    /// Half of a spread delivered as a reader view (plan 5.22): the trimmed page is this half
    /// of the source page's trim, without bleed at the split.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spread_half: Option<SpreadHalf>,
}

/// Half of a reader spread.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpreadHalf {
    /// The left half.
    Left,
    /// The right half.
    Right,
}

/// How a page is scaled into its slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ScaleMode {
    /// Original size.
    #[default]
    None,
    /// Fit inside, keep proportions.
    Fit,
    /// Fill completely, keep proportions, crop the rest.
    Fill,
    /// Fill completely, distort.
    Stretch,
    /// Scale by percent.
    Percent {
        /// Horizontal percent.
        x: f64,
        /// Vertical percent.
        y: f64,
    },
}

/// Which box of the source page is the trimmed page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BoxChoice {
    /// TrimBox (with its PDF fallbacks).
    #[default]
    Trim,
    /// CropBox.
    Crop,
    /// MediaBox.
    Media,
    /// ArtBox.
    Art,
    /// A rectangle in the coordinates of the effective media box.
    Custom {
        /// The rectangle.
        rect: LengthRect,
    },
}

/// Where the bleed of a page comes from (B11, plan 5.12).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BleedChoice {
    /// From the BleedBox of the page.
    #[default]
    FromBleedBox,
    /// Generated.
    Generate {
        /// How.
        mode: BleedMode,
        /// Width of the generated bleed.
        width: Length,
    },
    /// No bleed.
    None,
}

/// Method for generated bleed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BleedMode {
    /// Mirror the page at its edges.
    #[default]
    Mirror,
    /// Stretch an edge strip.
    Stretch,
    /// Enlarge the page slightly.
    Scale,
}

/// A product, e.g. a brochure with cover and body, or a flyer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Product {
    /// Id.
    pub id: ProductId,
    /// Name.
    pub name: String,
    /// Bound, flat or folded.
    pub kind: ProductKind,
    /// Trimmed size of the product.
    #[serde(default)]
    pub finished_size: SizeSpec,
    /// Binding.
    #[serde(default)]
    pub binding: Binding,
    /// Reading direction.
    #[serde(default)]
    pub reading_direction: ReadingDirection,
    /// Run length.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantity: Option<u64>,
    /// Spine width.
    #[serde(default)]
    pub spine: SpineWidth,
    /// Parts in order.
    #[serde(default)]
    #[schemars(with = "Vec<ProductPart>")]
    pub parts: List<ProductPart>,
}

impl Product {
    /// A product with default settings and no parts.
    #[must_use]
    pub fn new(id: ProductId, name: impl Into<String>, kind: ProductKind) -> Self {
        Self {
            id,
            name: name.into(),
            kind,
            finished_size: SizeSpec::default(),
            binding: Binding::default(),
            reading_direction: ReadingDirection::default(),
            quantity: None,
            spine: SpineWidth::default(),
            parts: List::new(),
        }
    }
}

/// Kind of product.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProductKind {
    /// Bound product (brochure, book).
    Bound,
    /// Flat product (flyer, card).
    Flat,
    /// Folded product (folded flyer).
    Folded {
        /// Fold scheme.
        fold: AssetId,
    },
}

/// The trimmed size of a product.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SizeSpec {
    /// From the trim boxes of the pages.
    #[default]
    FromPages,
    /// Fixed size.
    Fixed {
        /// Width and height.
        size: Size<Length>,
    },
}

/// Binding of a product.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Binding {
    /// Unbound (flat sheets).
    #[default]
    None,
    /// Saddle stitching.
    SaddleStitch {
        /// Lip (Vorfalz).
        lip: Length,
    },
    /// Perfect binding.
    PerfectBound {
        /// Milling margin (Fräsrand).
        milling: Length,
    },
    /// Section sewn.
    SectionSewn,
    /// Spiral binding.
    Spiral {
        /// Margin for the holes.
        hole_margin: Length,
    },
    /// Wire-O binding.
    WireO {
        /// Margin for the holes.
        hole_margin: Length,
    },
    /// Lay-flat binding.
    LayFlat,
    /// Binding at the head (calendars, pads): the spine is at the top.
    HeadBind {
        /// How the back side runs.
        back: HeadBindBack,
        /// Margin for the holes, e.g. Wire-O.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hole_margin: Option<Length>,
    },
}

/// Back side of a head-bound product.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HeadBindBack {
    /// Turned over the top: the back of leaf i is the next page, rotated 180°.
    #[default]
    Rotated180,
    /// Reversed: the back of leaf i is page N+1−i, without rotation.
    Reversed,
}

/// Reading direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReadingDirection {
    /// Left to right.
    #[default]
    Ltr,
    /// Right to left.
    Rtl,
}

/// Spine width of a bound product.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SpineWidth {
    /// Leaves × paper thickness + allowance.
    Auto {
        /// Added to the computed width.
        allowance: Length,
    },
    /// Fixed width.
    Fixed {
        /// The width.
        width: Length,
    },
}

impl Default for SpineWidth {
    fn default() -> Self {
        Self::Auto {
            allowance: Length::ZERO,
        }
    }
}

/// A part of a product (cover, body, insert …).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProductPart {
    /// Id.
    pub id: PartId,
    /// Name.
    pub name: String,
    /// Role of the part.
    pub kind: PartKind,
    /// Pages in reading order; stable on insert, delete and undo.
    #[serde(default)]
    #[schemars(with = "Vec<PageId>")]
    pub pages: List<PageId>,
    /// Paper.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper: Option<AssetId>,
    /// Colours per side, for plates and costs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colors: Option<ColorIntent>,
    /// Cover specifics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<CoverSpec>,
}

impl ProductPart {
    /// A part without pages.
    #[must_use]
    pub fn new(id: PartId, name: impl Into<String>, kind: PartKind) -> Self {
        Self {
            id,
            name: name.into(),
            kind,
            pages: List::new(),
            paper: None,
            colors: None,
            cover: None,
        }
    }
}

/// Role of a product part.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PartKind {
    /// Cover.
    Cover,
    /// Body.
    #[default]
    Body,
    /// Insert.
    Insert,
    /// Dust jacket.
    Jacket,
    /// Flat part.
    Flat,
    /// Anything else.
    Custom,
}

/// Number of colours on front and back, e.g. 4/4, 4/0, 4/1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ColorIntent {
    /// Colours on the front.
    pub front: u8,
    /// Colours on the back.
    pub back: u8,
}

/// How the cover is delivered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoverSpec {
    /// Single pages U1–U4 or one spread.
    pub source: CoverSource,
    /// Flaps (front, back).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flaps: Option<Flaps>,
}

/// Source of a cover.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CoverSource {
    /// The part's pages are U1, U2, U3, U4.
    SinglePages,
    /// A spread: U4 + spine + U1 outside, optionally the inside.
    Spread {
        /// Outside spread.
        outside: PageId,
        /// Inside spread.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inside: Option<PageId>,
    },
}

/// Flap widths of a cover.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Flaps {
    /// Flap at the front cover.
    pub front: Length,
    /// Flap at the back cover.
    pub back: Length,
}

/// Values the engine takes from outside: time, user, host (plan 4.1 item 2).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenderContext {
    /// Seconds since 1970 (UTC); from `--now` or `SOURCE_DATE_EPOCH` in headless runs.
    pub now: i64,
    /// Offset of the local time zone in minutes.
    #[serde(default)]
    pub utc_offset_minutes: i32,
    /// User name.
    #[serde(default)]
    pub user: String,
    /// Host name.
    #[serde(default)]
    pub host: String,
}
