// SPDX-License-Identifier: GPL-3.0-or-later

//! What a new layout, part or product starts from (`docs/specs/ui/panels-core.md` 5.5, L6).
//!
//! Pure functions of their arguments: no randomness, no system time, no language. The caller
//! brings the identifiers and the already translated name of the kind (`ui-layout-name-<kind>`,
//! `ui-part-name-<kind>`), the way every history entry brings only a Fluent key.

use spork_geom::{Insets, Length, Side, Size, Unit};
use spork_model::common::{Axis, Grain, Grid, Orientation, SideLay};
use spork_model::job::{
    Binding, CoverSource, CoverSpec, Flaps, PartKind, Product, ProductKind, ProductPart, SizeSpec,
};
use spork_model::layout::{
    BackPattern, BlankPlacement, BlankSlots, BleedSource, BleedSpec, BlockContent, Collect,
    CreepAmount, CreepMethod, CreepModel, DuplexMode, FillLastSheet, GangStrategy, Generator,
    NUpOrder, OrientationPolicy, Pattern, SheetSizeSpec, SignaturePlan, SlotRotation, Spacing,
    StackOrder, StripCellParams, TileSize, WorkStyle,
};
use spork_model::library::{Paper, Press};
use spork_model::{AssetId, Count, Job, Layout, LayoutId, PartId, ProductId};

/// The kinds of layout the user can add (`job.new_layout.<kind>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LayoutKind {
    /// Folded signatures of a book or brochure.
    Signature,
    /// A grid of slots with the same or successive pages.
    StepRepeat,
    /// Cut and stack, with numbering.
    CutStack,
    /// Pages in sequence, several per sheet.
    NUpSequential,
    /// Several jobs on one sheet.
    Gang,
    /// A poster in tiles.
    Tiling,
    /// Free placement of slots.
    Manual,
}

impl LayoutKind {
    /// All kinds in the order of the menu.
    pub const ALL: [Self; 7] = [
        Self::Signature,
        Self::StepRepeat,
        Self::CutStack,
        Self::NUpSequential,
        Self::Gang,
        Self::Tiling,
        Self::Manual,
    ];

    /// The kind of an existing generator.
    #[must_use]
    pub fn of(generator: &Generator) -> Self {
        match generator {
            Generator::Signature { .. } => Self::Signature,
            Generator::StepRepeat { .. } => Self::StepRepeat,
            Generator::CutStack { .. } => Self::CutStack,
            Generator::NUpSequential { .. } => Self::NUpSequential,
            Generator::Gang { .. } => Self::Gang,
            Generator::Tiling { .. } => Self::Tiling,
            Generator::Manual { .. } => Self::Manual,
        }
    }

    /// The name of the kind in the file format (`kind` of the generator).
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Signature => "signature",
            Self::StepRepeat => "step_repeat",
            Self::CutStack => "cut_stack",
            Self::NUpSequential => "n_up_sequential",
            Self::Gang => "gang",
            Self::Tiling => "tiling",
            Self::Manual => "manual",
        }
    }

    /// The Fluent message with the name a new layout of this kind starts with.
    #[must_use]
    pub fn name_key(self) -> &'static str {
        match self {
            Self::Signature => "ui-layout-name-signature",
            Self::StepRepeat => "ui-layout-name-step-repeat",
            Self::CutStack => "ui-layout-name-cut-stack",
            Self::NUpSequential => "ui-layout-name-n-up-sequential",
            Self::Gang => "ui-layout-name-gang",
            Self::Tiling => "ui-layout-name-tiling",
            Self::Manual => "ui-layout-name-manual",
        }
    }
}

/// What `layout` needs to know.
#[derive(Clone, Copy, Debug)]
pub struct LayoutDefaults<'a> {
    /// The kind of layout.
    pub kind: LayoutKind,
    /// The id of the new layout.
    pub id: LayoutId,
    /// The part the layout takes pages from, if the user chose one.
    pub part: Option<PartId>,
    /// The job the layout is added to.
    pub job: &'a Job,
    /// The default press of the settings.
    pub press: Option<&'a Press>,
    /// The default paper of the settings.
    pub paper: Option<&'a Paper>,
    /// The finished size of the first page of the part (`analysis` slice).
    pub trim: Option<Size<Length>>,
    /// The translated name of the kind (`kind.name_key()`); the layout gets it plus a number.
    pub base_name: &'a str,
}

fn mm(value: f64) -> Length {
    Length::mm(value)
}

/// A new layout of `d.kind` with the defaults of the spec.
#[must_use]
pub fn layout(d: &LayoutDefaults<'_>) -> Layout {
    let same_kind = d
        .job
        .layouts
        .iter()
        .filter(|l| LayoutKind::of(&l.generator) == d.kind)
        .count();
    let name = format!("{} {}", d.base_name, same_kind + 1);
    let mut layout = Layout::new(d.id, name, generator(d));
    layout.parts = d.part.into_iter().collect();
    layout.sheet.press = d.press.map(|p| p.id.clone());
    layout.sheet.paper = d.paper.map(|p| p.id.clone());
    layout.sheet.orientation = Orientation::Portrait;
    layout.sheet.side_lay = SideLay::Left;
    layout.sheet.sheet_size = sheet_size(d);
    layout.sheet.work_style = work_style(d);
    layout.sheet.plate = d.press.and_then(|p| p.plate);
    layout.sheet.gripper = d.press.map_or_else(|| mm(0.0), |p| p.gripper);
    layout.sheet.grain = d.paper.map_or(Grain::Long, |p| p.grain);
    layout.gutters.between_columns = mm(0.0);
    layout.gutters.between_rows = mm(0.0);
    layout.creep.method = CreepMethod::Off;
    layout.creep.amount = CreepAmount::FromPaper {
        factor: 1.0,
        model: CreepModel::Linear,
    };
    layout
}

fn sheet_size(d: &LayoutDefaults<'_>) -> SheetSizeSpec {
    match (d.press, d.kind) {
        (Some(press), _) => SheetSizeSpec::Fixed {
            size: press.max_sheet,
        },
        (None, LayoutKind::Manual) => SheetSizeSpec::Fixed {
            size: Size::new(mm(320.0), mm(450.0)),
        },
        (None, _) => SheetSizeSpec::FromLayout {
            margins: Insets::uniform(mm(0.0)),
        },
    }
}

fn work_style(d: &LayoutDefaults<'_>) -> WorkStyle {
    match d.kind {
        LayoutKind::Signature | LayoutKind::StepRepeat => {
            if d.press.is_some_and(|p| p.perfector) {
                WorkStyle::Perfecting
            } else {
                WorkStyle::WorkAndBack
            }
        }
        _ => WorkStyle::Simplex,
    }
}

/// The product the layout belongs to: the one with the part, else the first.
fn product_of<'a>(d: &LayoutDefaults<'a>) -> Option<&'a Product> {
    let with_part = d.part.and_then(|part| {
        d.job
            .products
            .iter()
            .find(|p| p.parts.iter().any(|pp| pp.id == part))
    });
    with_part.or_else(|| d.job.products.iter().next())
}

/// Size of a slot: the finished size of the product when it is fixed, else the trim of the
/// first page, else 85 x 55 mm.
fn slot_size(d: &LayoutDefaults<'_>) -> Size<Length> {
    if let Some(Product {
        finished_size: SizeSpec::Fixed { size },
        ..
    }) = product_of(d)
    {
        return *size;
    }
    d.trim.unwrap_or_else(|| Size::new(mm(85.0), mm(55.0)))
}

/// How many slots of `slot` fit along `sheet`, with 10 mm of margin and 6 mm between slots.
fn fit(sheet: Length, slot: Length) -> u32 {
    let sheet = sheet.convert(Unit::Mm).value();
    let slot = slot.convert(Unit::Mm).value();
    let count = ((sheet - 10.0) / (slot + 6.0)).floor();
    if count.is_finite() && count >= 1.0 {
        // Bounded: a sheet is a few metres at most.
        count.min(10_000.0) as u32
    } else {
        1
    }
}

/// Rows and columns for a fixed grid: as many as fit on a fixed sheet, else 2 x 2.
fn grid(d: &LayoutDefaults<'_>, slot: Size<Length>) -> (u32, u32) {
    match sheet_size(d) {
        SheetSizeSpec::Fixed { size } => (fit(size.h, slot.h), fit(size.w, slot.w)),
        SheetSizeSpec::FromLayout { .. } => (2, 2),
    }
}

fn scheme(d: &LayoutDefaults<'_>) -> AssetId {
    let pages = d
        .part
        .and_then(|part| {
            d.job
                .products
                .iter()
                .flat_map(|p| p.parts.iter())
                .find(|pp| pp.id == part)
        })
        .map_or(0, |pp| pp.pages.len());
    let id = if pages >= 16 {
        "fold.cross-16"
    } else if pages >= 8 {
        "fold.cross-8"
    } else {
        "fold.single-4"
    };
    // The three ids are valid by construction; `AssetId::new` is the only way to make one.
    AssetId::new(id).unwrap_or_else(|e| unreachable!("{id}: {e}"))
}

fn generator(d: &LayoutDefaults<'_>) -> Generator {
    let slot = slot_size(d);
    match d.kind {
        LayoutKind::Signature => {
            let saddle = matches!(
                product_of(d).map(|p| p.binding),
                Some(Binding::SaddleStitch { .. })
            );
            // A folded product takes single panels: its own fold arranges them into the open
            // flyer, which is the block that is repeated (plan 5.21).
            let fold = product_of(d).and_then(|p| match &p.kind {
                ProductKind::Folded { fold } => Some(fold.clone()),
                _ => None,
            });
            Generator::Signature {
                block_content: if fold.is_some() {
                    BlockContent::Repeat
                } else {
                    BlockContent::Successive
                },
                scheme: fold.unwrap_or_else(|| scheme(d)),
                n_up: Grid { cols: 1, rows: 1 },
                collect: if saddle {
                    Collect::Inserting
                } else {
                    Collect::Gathering
                },
                sheets_per_section: Count::Auto,
                signature_plan: SignaturePlan::default(),
                blanks: BlankPlacement::End,
                cell: StripCellParams {
                    trim_head: mm(0.0),
                    trim_foot: mm(0.0),
                    trim_face: mm(0.0),
                    spine: mm(0.0),
                    milling: mm(0.0),
                    lip: mm(0.0),
                    lip_side: Side::Front,
                    bleed: BleedSpec {
                        source: BleedSource::Fixed {
                            insets: Insets::uniform(mm(3.0)),
                        },
                        max: None,
                    },
                    cut_gutter_h: mm(0.0),
                    cut_gutter_v: mm(0.0),
                    orientation_policy: OrientationPolicy::Auto,
                },
            }
        }
        LayoutKind::StepRepeat => Generator::StepRepeat {
            rows: Count::Auto,
            cols: Count::Auto,
            slot_size: slot,
            rotation: SlotRotation::AutoBest,
            spacing: Spacing::Gutters {
                h: mm(6.0),
                v: mm(6.0),
            },
            row_heights: None,
            col_widths: None,
            front: Pattern::SamePage,
            back: BackPattern::DuplexPairs,
            fill_last_sheet: FillLastSheet::Blank,
        },
        LayoutKind::CutStack => {
            let (rows, cols) = grid(d, slot);
            Generator::CutStack {
                rows,
                cols,
                slot_size: slot,
                stack_order: StackOrder::RowMajor,
                max_stack: None,
                blank_slots: BlankSlots::AtEnd,
                duplex: false,
                copies: 1,
                items_per_slot: 1,
                sequential_lanes: 0,
                lane_axis: Axis::Rows,
            }
        }
        LayoutKind::NUpSequential => {
            let (rows, cols) = grid(d, slot);
            Generator::NUpSequential {
                rows,
                cols,
                slot_size: slot,
                order: NUpOrder::ZRow,
                copies_per_page: 1,
                fill_last_sheet: FillLastSheet::Blank,
                duplex_mode: DuplexMode::Off,
            }
        }
        LayoutKind::Gang => Generator::Gang {
            items: Vec::new(),
            strategy: GangStrategy::MinSheets,
            guillotine_only: true,
            blocks: true,
            spacing: mm(0.0),
            max_forms: None,
            form_cost: 0.0,
        },
        LayoutKind::Tiling => Generator::Tiling {
            overlap: mm(10.0),
            glue_edge: None,
            tile_order: Axis::Rows,
            tile_size: TileSize::Equal,
            labels: true,
            align_marks: true,
        },
        LayoutKind::Manual => Generator::Manual { slots: Vec::new() },
    }
}

/// The Fluent message with the name a new part of this kind starts with.
#[must_use]
pub fn part_name_key(kind: PartKind) -> &'static str {
    match kind {
        PartKind::Cover => "ui-part-name-cover",
        PartKind::Body => "ui-part-name-body",
        PartKind::Insert => "ui-part-name-insert",
        PartKind::Jacket => "ui-part-name-jacket",
        PartKind::Flat => "ui-part-name-flat",
        PartKind::Custom => "ui-part-name-custom",
    }
}

/// A new part without pages; `name` is the translated `part_name_key(kind)`.
#[must_use]
pub fn part(kind: PartKind, id: PartId, name: &str) -> ProductPart {
    let mut part = ProductPart::new(id, name, kind);
    part.cover = match kind {
        PartKind::Cover => Some(CoverSpec {
            source: CoverSource::SinglePages,
            flaps: None,
        }),
        PartKind::Jacket => Some(CoverSpec {
            source: CoverSource::SinglePages,
            flaps: Some(Flaps {
                front: mm(80.0),
                back: mm(80.0),
            }),
        }),
        PartKind::Body | PartKind::Insert | PartKind::Flat | PartKind::Custom => None,
    };
    part
}

/// A new product for a part of `kind` when the job has none: named after the job, flat for a
/// flat part, otherwise bound with saddle stitching and no lip.
#[must_use]
pub fn product(kind: PartKind, id: ProductId, job: &Job) -> Product {
    let (product_kind, binding) = if kind == PartKind::Flat {
        (ProductKind::Flat, Binding::None)
    } else {
        (ProductKind::Bound, Binding::SaddleStitch { lip: mm(0.0) })
    };
    let mut product = Product::new(id, job.meta.name.clone(), product_kind);
    product.binding = binding;
    product
}
