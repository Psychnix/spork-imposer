// SPDX-License-Identifier: GPL-3.0-or-later

//! The fixed list of imposition templates of the viewer ("Vorlage wählen").
//!
//! The library has no imposition templates yet, so each template is a small function that
//! turns the slot size (the trim size of the first page) into a generator, a work style, a
//! binding and a sheet size. `job.rs` puts the result into a job.

use spork_geom::{Insets, Length, Size};
use spork_model::common::{Axis, Count, Grid};
use spork_model::job::Binding;
use spork_model::layout::{
    BackPattern, BlankSlots, BlockContent, Collect, DuplexMode, FillLastSheet, NUpOrder, Pattern,
    SheetSizeSpec, SignaturePlan, SlotRotation, Spacing, StackOrder, StripCellParams, WorkStyle,
};
use spork_model::marks::{Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme};
use spork_model::{AssetId, Generator};

/// An imposition template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    /// N-up sequential 2 × 2, work and back, duplex pairs.
    NUp,
    /// Saddle stitch with quarto signatures, inserting.
    Saddle,
    /// Perfect binding with octavo signatures, gathering, 3 mm milling.
    Perfect,
    /// Cut and stack 2 × 2, duplex.
    CutStack,
    /// Step and repeat of page 1, as many as fit.
    Repeat,
}

impl Preset {
    /// All templates in the order of the list.
    pub const ALL: [Preset; 5] = [
        Preset::NUp,
        Preset::Saddle,
        Preset::Perfect,
        Preset::CutStack,
        Preset::Repeat,
    ];

    /// Id of the name in the text table.
    #[must_use]
    pub fn text_id(self) -> &'static str {
        match self {
            Preset::NUp => "app-preset-nup",
            Preset::Saddle => "app-preset-saddle",
            Preset::Perfect => "app-preset-perfect",
            Preset::CutStack => "app-preset-cutstack",
            Preset::Repeat => "app-preset-repeat",
        }
    }
}

/// What a template asks of the job.
#[derive(Clone, Debug)]
pub struct PresetPlan {
    /// Generator of the layout.
    pub generator: Generator,
    /// Work style of the sheet.
    pub style: WorkStyle,
    /// Binding of the product.
    pub binding: Binding,
    /// Only page 1 goes into the product part.
    pub first_page_only: bool,
    /// Fold schemes the generator refers to.
    pub schemes: Vec<FoldScheme>,
    /// Size of the press sheet.
    pub sheet: SheetSizeSpec,
}

impl Preset {
    /// The plan of this template for pages that are `slot` large.
    #[must_use]
    pub fn plan(self, slot: Size<Length>) -> PresetPlan {
        let mut plan = PresetPlan {
            generator: Generator::NUpSequential {
                rows: 2,
                cols: 2,
                slot_size: slot,
                order: NUpOrder::ZRow,
                copies_per_page: 1,
                fill_last_sheet: FillLastSheet::Blank,
                duplex_mode: DuplexMode::DuplexPairs,
            },
            style: WorkStyle::WorkAndBack,
            binding: Binding::None,
            first_page_only: false,
            schemes: Vec::new(),
            sheet: SheetSizeSpec::FromLayout {
                margins: Insets::uniform(Length::mm(10.0)),
            },
        };
        match self {
            Preset::NUp => {}
            Preset::Saddle => {
                plan.generator = signatures(&f8(), Collect::Inserting);
                plan.binding = Binding::SaddleStitch {
                    lip: Length::mm(0.0),
                };
                plan.schemes = vec![f8()];
            }
            Preset::Perfect => {
                plan.generator = signatures(&f16(), Collect::Gathering);
                plan.binding = Binding::PerfectBound {
                    milling: Length::mm(3.0),
                };
                plan.schemes = vec![f16()];
            }
            Preset::CutStack => {
                plan.generator = Generator::CutStack {
                    rows: 2,
                    cols: 2,
                    slot_size: slot,
                    stack_order: StackOrder::RowMajor,
                    max_stack: None,
                    blank_slots: BlankSlots::AtEnd,
                    duplex: true,
                    copies: 1,
                    items_per_slot: 1,
                    sequential_lanes: 0,
                    lane_axis: Axis::Rows,
                };
            }
            Preset::Repeat => {
                plan.generator = Generator::StepRepeat {
                    rows: Count::Auto,
                    cols: Count::Auto,
                    slot_size: slot,
                    rotation: SlotRotation::default(),
                    spacing: Spacing::default(),
                    row_heights: None,
                    col_widths: None,
                    front: Pattern::SamePage,
                    back: BackPattern::None,
                    fill_last_sheet: FillLastSheet::Blank,
                };
                plan.style = WorkStyle::Simplex;
                plan.first_page_only = true;
                // A sheet sized from the layout would hold one copy only: the grid
                // needs a fixed sheet to fill.
                plan.sheet = SheetSizeSpec::Fixed {
                    size: Size::new(Length::mm(320.0), Length::mm(450.0)),
                };
            }
        }
        plan
    }
}

/// A signature layout: head, foot and face are trimmed off, so only the spine is closed.
fn signatures(scheme: &FoldScheme, collect: Collect) -> Generator {
    Generator::Signature {
        scheme: scheme.id.clone(),
        n_up: Grid::default(),
        block_content: BlockContent::Successive,
        collect,
        sheets_per_section: Count::Auto,
        signature_plan: SignaturePlan::default(),
        blanks: Default::default(),
        cell: StripCellParams {
            trim_head: Length::mm(3.0),
            trim_foot: Length::mm(4.0),
            trim_face: Length::mm(5.0),
            ..StripCellParams::default()
        },
    }
}

fn half(axis: FoldAxis, which: FoldPart) -> Fold {
    Fold {
        axis,
        at: FoldPosition::Fraction { value: 0.5 },
        direction: FoldDirection::Under,
        which,
    }
}

fn scheme(id: &str, cols: u32, rows: u32, folds: Vec<Fold>) -> FoldScheme {
    FoldScheme {
        id: AssetId::new(id).expect("constant id"),
        name: id.into(),
        pages: 2 * cols * rows,
        grid: Grid { cols, rows },
        folds,
        panels: vec![],
        spine_fold_index: None,
        jdf_name: None,
    }
}

/// Quarto: a fold across the heads, then the spine.
fn f8() -> FoldScheme {
    use FoldAxis::{H, V};
    use FoldPart::{First, Second};
    scheme("fold.f8", 2, 2, vec![half(H, Second), half(V, First)])
}

/// Octavo: three folds at right angles.
fn f16() -> FoldScheme {
    use FoldAxis::{H, V};
    use FoldPart::{First, Second};
    scheme(
        "fold.f16",
        4,
        2,
        vec![half(V, First), half(H, Second), half(V, First)],
    )
}

/// Folio: one fold. The signature plan may fall back to it for the last pages.
fn f4() -> FoldScheme {
    scheme("fold.f4", 2, 1, vec![half(FoldAxis::V, FoldPart::First)])
}

/// The three fold schemes every job carries, so the engine can pick smaller signatures for
/// the last pages.
#[must_use]
pub fn fold_schemes() -> Vec<FoldScheme> {
    vec![f4(), f8(), f16()]
}
