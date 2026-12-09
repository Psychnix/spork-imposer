// SPDX-License-Identifier: GPL-3.0-or-later

//! Golden tests for the engine (plan 9.1 snapshot tests, plan 9.2 invariant 7).
//!
//! Every test imposes one reference job and stores the complete `ImposedJob` as pretty JSON in
//! `tests/golden/<name>.json`. The files are the reviewable record of engine output: a change to
//! the engine shows up as a diff of these files. Because CI runs the tests on Linux, macOS and
//! Windows against the same committed files, a pass on all three also shows that the output is
//! the same on every system, bit for bit.
//!
//! Policy, selected with the environment variable `SPORK_SNAPSHOTS` (the same variable as for
//! the render snapshots):
//!
//! - `update`: the golden file is written and the test passes.
//! - The file is missing: with `require` or `lenient` (CI) the test fails with a hint to create
//!   it with `SPORK_SNAPSHOTS=update`. Without the variable the file is written, a warning is
//!   printed and the test passes.
//! - The file differs: the test always fails, also with `lenient`, because the engine output
//!   must be identical on every system. The first differing line is reported. Review the change,
//!   then rerun with `SPORK_SNAPSHOTS=update` and commit the new files.
//!
//! The jobs use fixed ids, no randomness, no system time and ordered maps only.

mod common;

use std::path::PathBuf;

use common::*;
use spork_geom::{Length, Point, Quadrant, Rect, Side, Size};
use spork_library::Library;
use spork_model::common::{Axis, Count, Grain, Grid, LengthRect};
use spork_model::job::{
    Binding, HeadBindBack, ProductKind, ReadingDirection, SizeSpec, SpreadHalf,
};
use spork_model::layout::{
    BackPattern, BlankSlots, BlockAlignment, BlockContent, Collect, CreepAmount, CreepMethod,
    CreepSettings, DuplexMode, FillLastSheet, GangItem, GangStrategy, Generator, LeafIndex,
    NUpOrder, OrientationPolicy, Pattern, PlanWeights, SheetSizeSpec, SignaturePlan, SlotContent,
    SlotDef, SlotKey, SlotOverride, SlotRotation, SmallSignatures, Spacing, StackOrder,
    StripCellParams, TileSize, WorkStyle,
};
use spork_model::library::{Coating, Paper, PaperThickness};
use spork_model::marks::{Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme};
use spork_model::{Asset, AssetId, AssetKind, AssetRef, GangItemId, ImposedJob, SlotId};

// ---------------------------------------------------------------------------------------------
// Comparison

fn golden_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join(format!("{name}.json"))
}

fn write_golden(path: &PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("create golden directory");
    std::fs::write(path, text).expect("write golden file");
}

/// Compares the imposed job with its golden file according to the policy in the module docs.
fn check(name: &str, imposed: &ImposedJob) {
    assert_cut_plans(imposed);
    let mut actual = serde_json::to_string_pretty(imposed).expect("serialize");
    actual.push('\n');
    let path = golden_path(name);
    let policy = std::env::var("SPORK_SNAPSHOTS").unwrap_or_default();
    if policy == "update" {
        write_golden(&path, &actual);
        return;
    }
    let expected = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            assert!(
                policy != "require" && policy != "lenient",
                "golden file missing; create it with SPORK_SNAPSHOTS=update: {}",
                path.display()
            );
            write_golden(&path, &actual);
            eprintln!(
                "WARNING: golden file {} was missing and has been written",
                path.display()
            );
            return;
        }
        Err(e) => panic!("cannot read {}: {e}", path.display()),
    };
    if expected == actual {
        return;
    }
    let (mut want, mut got) = (expected.lines(), actual.lines());
    let mut line = 0;
    loop {
        line += 1;
        let (w, g) = (want.next(), got.next());
        if w != g {
            panic!(
                "golden file {} differs at line {line}:\n  expected: {}\n  actual:   {}\n\
                 Engine output must be identical on every system. After reviewing the change, \
                 rerun with SPORK_SNAPSHOTS=update.",
                path.display(),
                w.unwrap_or("<end of file>"),
                g.unwrap_or("<end of file>"),
            );
        }
        if w.is_none() {
            // Same lines but different bytes: line endings or the trailing newline.
            panic!(
                "golden file {} differs in line endings or the final newline",
                path.display()
            );
        }
    }
}

/// One test per job; the test and the file are named after the identifier (`_` becomes `-`).
macro_rules! golden {
    ($name:ident, $job:expr) => {
        #[test]
        fn $name() {
            let imposed: ImposedJob = $job;
            check(&stringify!($name).replace('_', "-"), &imposed);
        }
    };
}

// ---------------------------------------------------------------------------------------------
// Builders

fn mm(v: f64) -> Length {
    Length::mm(v)
}

const A5: (f64, f64) = (148.0, 210.0);
const CARD: (f64, f64) = (85.0, 55.0);
const SHEET: (f64, f64) = (320.0, 450.0);

fn nup(
    rows: u32,
    cols: u32,
    (w, h): (f64, f64),
    duplex_mode: DuplexMode,
    order: NUpOrder,
    copies_per_page: u32,
    fill_last_sheet: FillLastSheet,
) -> Generator {
    Generator::NUpSequential {
        rows,
        cols,
        slot_size: Size::new(mm(w), mm(h)),
        order,
        copies_per_page,
        fill_last_sheet,
        duplex_mode,
    }
}

fn simple_nup(rows: u32, cols: u32, size: (f64, f64), duplex: DuplexMode) -> Generator {
    nup(
        rows,
        cols,
        size,
        duplex,
        NUpOrder::ZRow,
        1,
        FillLastSheet::Blank,
    )
}

fn step(
    rows: Count,
    cols: Count,
    (w, h): (f64, f64),
    rotation: SlotRotation,
    front: Pattern,
    back: BackPattern,
) -> Generator {
    Generator::StepRepeat {
        rows,
        cols,
        slot_size: Size::new(mm(w), mm(h)),
        rotation,
        spacing: Spacing::default(),
        row_heights: None,
        col_widths: None,
        front,
        back,
        fill_last_sheet: FillLastSheet::Blank,
    }
}

fn upright() -> SlotRotation {
    SlotRotation::Fixed {
        rotation: Quadrant::R0,
    }
}

fn cut(rows: u32, cols: u32) -> Generator {
    Generator::CutStack {
        rows,
        cols,
        slot_size: Size::new(mm(90.0), mm(50.0)),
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

/// A job of `pages` pages of `size` mm with 3 mm bleed on one layout.
fn flat(
    pages: usize,
    size: (f64, f64),
    generator: Generator,
    sheet: (f64, f64),
    style: WorkStyle,
) -> TestJob {
    TestJob::new(pages, size, 3.0).layout(generator, sheet, style)
}

fn insert_builtin(t: &mut TestJob, kinds: &[AssetKind]) {
    let library = Library::builtin();
    for &kind in kinds {
        for asset in library.list(kind) {
            t.library.insert(asset.doc.clone());
        }
    }
}

fn builtin_fold(id: &str) -> FoldScheme {
    let r = AssetRef::new(AssetKind::FoldScheme, AssetId::new(id).expect("id"));
    match Library::builtin().get(&r).expect(id) {
        Asset::FoldScheme(s) => s.clone(),
        other => panic!("{id} is {other:?}"),
    }
}

fn manual_slot(
    n: u128,
    (x, y): (f64, f64),
    (w, h): (f64, f64),
    rotation: spork_geom::Rotation,
    content: SlotContent,
) -> SlotDef {
    SlotDef {
        id: SlotId(id(n)),
        trim_rect: LengthRect {
            x0: mm(x),
            y0: mm(y),
            x1: mm(x + w),
            y1: mm(y + h),
        },
        rotation,
        bleed: Default::default(),
        content,
        crop_marks: Default::default(),
        label: None,
    }
}

// Signatures (copied from the signature tests).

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
        id: AssetId::new(id).expect("id"),
        name: id.into(),
        pages: 2 * cols * rows,
        grid: Grid { cols, rows },
        folds,
        panels: vec![],
        spine_fold_index: None,
        jdf_name: None,
    }
}

fn f4() -> FoldScheme {
    scheme("fold.f4", 2, 1, vec![half(FoldAxis::V, FoldPart::First)])
}

fn f8() -> FoldScheme {
    use FoldAxis::{H, V};
    use FoldPart::{First, Second};
    scheme("fold.f8", 2, 2, vec![half(H, Second), half(V, First)])
}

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

struct Sig {
    scheme: FoldScheme,
    n_up: Grid,
    content: BlockContent,
    collect: Collect,
    sheets: Count,
    plan: SignaturePlan,
    cell: StripCellParams,
}

impl Sig {
    fn new(scheme: FoldScheme) -> Self {
        Self {
            scheme,
            n_up: Grid::default(),
            content: BlockContent::Successive,
            collect: Collect::Gathering,
            sheets: Count::Auto,
            plan: SignaturePlan::default(),
            cell: open_spine(),
        }
    }

    fn generator(&self) -> Generator {
        Generator::Signature {
            scheme: self.scheme.id.clone(),
            n_up: self.n_up,
            block_content: self.content,
            collect: self.collect,
            sheets_per_section: self.sheets,
            signature_plan: self.plan.clone(),
            blanks: Default::default(),
            cell: self.cell,
        }
    }

    fn inserting(mut self) -> Self {
        self.collect = Collect::Inserting;
        self
    }
}

/// Margins that leave only the spine without a gap.
fn open_spine() -> StripCellParams {
    StripCellParams {
        trim_head: mm(3.0),
        trim_foot: mm(4.0),
        trim_face: mm(5.0),
        ..StripCellParams::default()
    }
}

/// A job of `pages` A5 pages with a signature layout; extra schemes go to the library too.
fn sig_job(pages: usize, sig: &Sig, extra: &[FoldScheme], sheet: (f64, f64)) -> TestJob {
    let mut t = TestJob::new(pages, A5, 3.0).layout(sig.generator(), sheet, WorkStyle::WorkAndBack);
    // The schemes have a vertical spine: run the grain the same way.
    t.last_layout().sheet.grain = if sheet.0 > sheet.1 {
        Grain::Short
    } else {
        Grain::Long
    };
    for s in extra.iter().chain([&sig.scheme]) {
        t.library.fold_schemes.insert(s.id.clone(), s.clone());
    }
    t
}

fn with_paper(t: &mut TestJob, um: f64) {
    let id = AssetId::new("paper.test").expect("id");
    t.library.papers.insert(
        id.clone(),
        Paper {
            id: id.clone(),
            name: "Test".into(),
            size: None,
            grain: Grain::Long,
            weight_gsm: 100.0,
            thickness: PaperThickness::Micrometers { um },
            coating: Coating::default(),
            price_per_1000: None,
        },
    );
    for layout in &mut t.job.layouts {
        layout.sheet.paper = Some(id.clone());
    }
}

fn saddle(pages: usize, scheme: FoldScheme) -> TestJob {
    job_for_saddle(pages, scheme, (700.0, 500.0))
}

fn job_for_saddle(pages: usize, scheme: FoldScheme, sheet: (f64, f64)) -> TestJob {
    let sig = Sig::new(scheme).inserting();
    sig_job(pages, &sig, &[], sheet)
}

fn saddle_creep(method: CreepMethod) -> ImposedJob {
    let mut t = saddle(32, f8());
    with_paper(&mut t, 100.0);
    t.last_layout().creep = CreepSettings {
        method,
        amount: CreepAmount::default(),
    };
    t.impose()
}

// ---------------------------------------------------------------------------------------------
// Sequential n-up

golden!(nup_2x2_simplex, {
    flat(
        10,
        A5,
        simple_nup(2, 2, A5, DuplexMode::Off),
        SHEET,
        WorkStyle::Simplex,
    )
    .impose()
});

golden!(nup_2x2_duplex_work_and_back, {
    let mut t = flat(
        8,
        A5,
        simple_nup(2, 2, A5, DuplexMode::DuplexPairs),
        SHEET,
        WorkStyle::WorkAndBack,
    );
    t.last_layout().alignment = BlockAlignment::Gripper;
    t.impose()
});

golden!(nup_2x2_duplex_perfecting, {
    let mut t = flat(
        8,
        A5,
        simple_nup(2, 2, A5, DuplexMode::DuplexPairs),
        SHEET,
        WorkStyle::Perfecting,
    );
    t.last_layout().alignment = BlockAlignment::Gripper;
    t.impose()
});

golden!(nup_1x2_duplex_work_and_turn, {
    flat(
        8,
        A5,
        simple_nup(1, 2, A5, DuplexMode::DuplexPairs),
        (650.0, 230.0),
        WorkStyle::WorkAndTurn,
    )
    .quantity(1000)
    .impose()
});

golden!(nup_2x1_duplex_work_and_tumble, {
    flat(
        8,
        (148.0, 105.0),
        simple_nup(2, 1, (148.0, 105.0), DuplexMode::DuplexPairs),
        (225.0, 450.0),
        WorkStyle::WorkAndTumble,
    )
    .quantity(1000)
    .impose()
});

golden!(nup_2x2_column_order, {
    flat(
        7,
        (90.0, 50.0),
        nup(
            2,
            2,
            (90.0, 50.0),
            DuplexMode::Off,
            NUpOrder::NCol,
            1,
            FillLastSheet::Blank,
        ),
        SHEET,
        WorkStyle::Simplex,
    )
    .impose()
});

golden!(nup_2x2_cyclic_fill, {
    flat(
        6,
        (90.0, 50.0),
        nup(
            2,
            2,
            (90.0, 50.0),
            DuplexMode::Off,
            NUpOrder::ZRow,
            1,
            FillLastSheet::Cycle,
        ),
        SHEET,
        WorkStyle::Simplex,
    )
    .impose()
});

fn head_bound(back: HeadBindBack) -> ImposedJob {
    TestJob::new(6, (210.0, 148.0), 3.0)
        .binding(Binding::HeadBind {
            back,
            hole_margin: None,
        })
        .layout(
            simple_nup(1, 1, (210.0, 148.0), DuplexMode::DuplexPairs),
            (320.0, 225.0),
            WorkStyle::WorkAndBack,
        )
        .impose()
}

golden!(nup_head_bind_rotated, head_bound(HeadBindBack::Rotated180));
golden!(nup_head_bind_reversed, head_bound(HeadBindBack::Reversed));

golden!(nup_two_copies_per_page, {
    let mut t = flat(
        5,
        (90.0, 50.0),
        nup(
            2,
            2,
            (90.0, 50.0),
            DuplexMode::Off,
            NUpOrder::ZRow,
            2,
            FillLastSheet::Cycle,
        ),
        SHEET,
        WorkStyle::Simplex,
    );
    t.job.pages[4].adjust.copies = Some(1);
    t.impose()
});

// ---------------------------------------------------------------------------------------------
// Step and repeat

golden!(step_auto_fit_cards, {
    flat(
        1,
        CARD,
        step(
            Count::Auto,
            Count::Auto,
            CARD,
            upright(),
            Pattern::SamePage,
            BackPattern::None,
        ),
        SHEET,
        WorkStyle::Simplex,
    )
    .impose()
});

golden!(step_auto_best_dutch_cut, {
    flat(
        1,
        CARD,
        step(
            Count::Auto,
            Count::Auto,
            CARD,
            SlotRotation::AutoBest,
            Pattern::SamePage,
            BackPattern::None,
        ),
        SHEET,
        WorkStyle::Simplex,
    )
    .impose()
});

golden!(step_duplex_work_and_back, {
    flat(
        8,
        CARD,
        step(
            Count::Fixed(2),
            Count::Fixed(2),
            CARD,
            SlotRotation::default(),
            Pattern::Sequence { copies_per_page: 1 },
            BackPattern::DuplexPairs,
        ),
        SHEET,
        WorkStyle::WorkAndBack,
    )
    .impose()
});

golden!(step_same_back_page, {
    let back = BackPattern::SamePage { page: page_id(3) };
    flat(
        4,
        CARD,
        step(
            Count::Fixed(2),
            Count::Fixed(2),
            CARD,
            SlotRotation::default(),
            Pattern::Sequence { copies_per_page: 1 },
            back,
        ),
        SHEET,
        WorkStyle::WorkAndBack,
    )
    .impose()
});

golden!(step_work_and_turn, {
    flat(
        2,
        CARD,
        step(
            Count::Auto,
            Count::Auto,
            CARD,
            SlotRotation::default(),
            Pattern::SamePage,
            BackPattern::DuplexPairs,
        ),
        SHEET,
        WorkStyle::WorkAndTurn,
    )
    .quantity(1000)
    .impose()
});

golden!(step_work_and_tumble, {
    flat(
        2,
        CARD,
        step(
            Count::Auto,
            Count::Auto,
            CARD,
            SlotRotation::default(),
            Pattern::SamePage,
            BackPattern::DuplexPairs,
        ),
        SHEET,
        WorkStyle::WorkAndTumble,
    )
    .quantity(1000)
    .impose()
});

golden!(step_row_rotation, {
    flat(
        1,
        (100.0, 50.0),
        step(
            Count::Fixed(2),
            Count::Fixed(3),
            (100.0, 50.0),
            SlotRotation::PerRow {
                rotations: vec![Quadrant::R180, Quadrant::R0],
            },
            Pattern::SamePage,
            BackPattern::None,
        ),
        (320.0, 225.0),
        WorkStyle::Simplex,
    )
    .impose()
});

golden!(step_pitch_grid, {
    let mut t = flat(
        1,
        (70.0, 36.0),
        step(
            Count::Auto,
            Count::Auto,
            (70.0, 36.0),
            SlotRotation::default(),
            Pattern::SamePage,
            BackPattern::None,
        ),
        (210.0, 297.0),
        WorkStyle::Simplex,
    );
    if let Generator::StepRepeat { spacing, .. } = &mut t.last_layout().generator {
        *spacing = Spacing::Pitch {
            x: mm(70.0),
            y: mm(36.0),
            origin: Point::new(Length::ZERO, mm(4.5)),
        };
    }
    t.impose()
});

golden!(step_row_heights_col_widths, {
    let mut t = flat(
        1,
        CARD,
        step(
            Count::Fixed(2),
            Count::Fixed(2),
            CARD,
            SlotRotation::default(),
            Pattern::SamePage,
            BackPattern::None,
        ),
        SHEET,
        WorkStyle::Simplex,
    );
    if let Generator::StepRepeat {
        row_heights,
        col_widths,
        ..
    } = &mut t.last_layout().generator
    {
        *row_heights = Some(vec![mm(60.0)]);
        *col_widths = Some(vec![mm(85.0), mm(90.0)]);
    }
    t.impose()
});

golden!(step_overrides, {
    let mut t = flat(
        1,
        (90.0, 50.0),
        step(
            Count::Fixed(2),
            Count::Fixed(2),
            (90.0, 50.0),
            upright(),
            Pattern::SamePage,
            BackPattern::None,
        ),
        (320.0, 225.0),
        WorkStyle::Simplex,
    )
    .quantity(100);
    t.last_layout().overrides.push(SlotOverride {
        slot: SlotKey {
            side: Side::Front,
            index: 3,
        },
        offset: Point::new(Length::ZERO, Length::ZERO),
        rotation: None,
        hidden: true,
    });
    t.last_layout().overrides.push(SlotOverride {
        slot: SlotKey {
            side: Side::Front,
            index: 1,
        },
        offset: Point::new(mm(5.0), mm(-3.0)),
        rotation: None,
        hidden: false,
    });
    t.impose()
});

// ---------------------------------------------------------------------------------------------
// Cut and stack

fn cut_job(items: usize, generator: Generator, style: WorkStyle) -> TestJob {
    TestJob::new(items, (90.0, 50.0), 0.0).layout(generator, SHEET, style)
}

fn cut_with(rows: u32, cols: u32, f: impl FnOnce(&mut Generator)) -> Generator {
    let mut g = cut(rows, cols);
    f(&mut g);
    g
}

golden!(
    cut_100_cards,
    cut_job(100, cut(4, 3), WorkStyle::Simplex).impose()
);

golden!(cut_snake, {
    let g = cut_with(2, 2, |g| {
        if let Generator::CutStack { stack_order, .. } = g {
            *stack_order = StackOrder::Snake;
        }
    });
    cut_job(10, g, WorkStyle::Simplex).impose()
});

golden!(cut_column_order, {
    let g = cut_with(2, 2, |g| {
        if let Generator::CutStack { stack_order, .. } = g {
            *stack_order = StackOrder::ColMajor;
        }
    });
    cut_job(10, g, WorkStyle::Simplex).impose()
});

golden!(cut_duplex, {
    let g = cut_with(2, 2, |g| {
        if let Generator::CutStack { duplex, copies, .. } = g {
            *duplex = true;
            *copies = 2;
        }
    });
    cut_job(12, g, WorkStyle::WorkAndBack).impose()
});

golden!(cut_max_stack, {
    let g = cut_with(2, 2, |g| {
        if let Generator::CutStack { max_stack, .. } = g {
            *max_stack = Some(3);
        }
    });
    cut_job(40, g, WorkStyle::Simplex).impose()
});

golden!(cut_lanes, {
    let g = cut_with(2, 3, |g| {
        if let Generator::CutStack {
            sequential_lanes, ..
        } = g
        {
            *sequential_lanes = 2;
        }
    });
    cut_job(24, g, WorkStyle::Simplex).impose()
});

golden!(cut_blank_slots_spread, {
    let g = cut_with(2, 2, |g| {
        if let Generator::CutStack { blank_slots, .. } = g {
            *blank_slots = BlankSlots::Spread;
        }
    });
    cut_job(10, g, WorkStyle::Simplex).impose()
});

golden!(cut_items_per_slot, {
    let g = cut_with(2, 2, |g| {
        if let Generator::CutStack { items_per_slot, .. } = g {
            *items_per_slot = 2;
        }
    });
    cut_job(12, g, WorkStyle::Simplex).impose()
});

// Variable data (Spec VDP): one card, two pieces per slot, nine records; a number, an address
// and a barcode per piece, with the crop marks of the digital mark set.
golden!(vdp_cut_stack_records, {
    use spork_model::marks::{MarkDefRef, MarkInstance};
    let g = cut_with(2, 2, |g| {
        if let Generator::CutStack { items_per_slot, .. } = g {
            *items_per_slot = 2;
        }
    });
    let mut t = with_mark_set(cut_job(1, g, WorkStyle::Simplex), "markset.digital");
    t.last_layout().variable_data = true;
    t.job.data = Some(spork_model::DataSource::new(
        "/daten/karten.csv",
        spork_model::DataFormat::delimited(),
    ));
    t.records = Some(std::sync::Arc::new(spork_engine::Table {
        fields: vec!["Name".into(), "Ort".into()],
        rows: (1..=9)
            .map(|i| vec![format!("Name {i}"), format!("Ort {i}")])
            .collect(),
    }));
    let marks = [
        serde_json::json!({
            "id": "golden.number", "name": "Nummer",
            "kind": { "kind": "numbering", "start": 1, "digits": 4, "font": "Inter", "size": "7pt" },
            "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "top_left" }, "offset": { "x": "3mm", "y": "3mm" } },
            "repeat": { "kind": "per_slot" }
        }),
        serde_json::json!({
            "id": "golden.address", "name": "Adresse",
            "kind": { "kind": "text", "template": "{data.Name}\n{data.Ort}", "font": "Inter", "size": "7pt" },
            "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "left" }, "offset": { "x": "3mm", "y": "0mm" } },
            "repeat": { "kind": "per_slot" }
        }),
        serde_json::json!({
            "id": "golden.code", "name": "Code",
            "kind": { "kind": "barcode", "symbology": { "kind": "code128" }, "data": "{record}", "size": { "w": "20mm", "h": "6mm" } },
            "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "right" }, "offset": { "x": "3mm", "y": "0mm" } },
            "repeat": { "kind": "per_slot" }
        }),
    ];
    for (n, piece) in [(0u128, 1u32), (1, 1), (2, 1), (3, 2)] {
        let def = marks[usize::try_from(n.min(2)).expect("index")].clone();
        t.last_layout().marks.push(MarkInstance {
            id: spork_model::MarkId(id(700 + n)),
            def: MarkDefRef::Inline {
                def: Box::new(serde_json::from_value(def).expect("mark")),
            },
            enabled: true,
            overrides: serde_json::Map::new(),
            piece,
        });
    }
    t.impose()
});

// ---------------------------------------------------------------------------------------------
// Signatures

golden!(saddle_8, saddle(8, f8()).impose());
golden!(saddle_16, saddle(16, f8()).impose());
golden!(saddle_32, saddle(32, f16()).impose());
golden!(saddle_64, saddle(64, f16()).impose());

golden!(perfect_binding_mixed, {
    let mut sig = Sig::new(f4());
    sig.plan = SignaturePlan::Manual {
        schemes: vec![f16().id, f8().id],
    };
    sig_job(28, &sig, &[f16(), f8()], (700.0, 500.0))
        .binding(Binding::PerfectBound { milling: mm(3.0) })
        .impose()
});

golden!(sig_auto_plan_52, {
    let mut sig = Sig::new(f16());
    sig.plan = SignaturePlan::Auto {
        schemes: vec![f8().id, f4().id],
        small: SmallSignatures::Auto,
        weights: PlanWeights::default(),
    };
    sig_job(52, &sig, &[f8(), f4()], (700.0, 500.0))
        .binding(Binding::PerfectBound { milling: mm(3.0) })
        .impose()
});

golden!(sig_sections_of_two_sheets, {
    let mut sig = Sig::new(f4());
    sig.sheets = Count::Fixed(2);
    sig_job(8, &sig, &[], (500.0, 350.0)).impose()
});

golden!(sig_two_up_repeat, {
    let mut sig = Sig::new(f8());
    sig.n_up = Grid { cols: 1, rows: 2 };
    sig.content = BlockContent::Repeat;
    sig.cell.cut_gutter_h = mm(6.0);
    sig_job(8, &sig, &[], (700.0, 1000.0))
        .quantity(1000)
        .impose()
});

golden!(sig_head_to_head, {
    let mut sig = Sig::new(f4());
    sig.n_up = Grid { cols: 1, rows: 2 };
    sig.cell.orientation_policy = OrientationPolicy::HeadToHead;
    sig_job(8, &sig, &[], (500.0, 700.0)).impose()
});

golden!(sig_work_and_turn, {
    let mut sig = Sig::new(f8());
    sig.n_up = Grid { cols: 2, rows: 1 };
    let mut t = sig_job(16, &sig, &[], (1300.0, 600.0));
    t.last_layout().sheet.work_style = WorkStyle::WorkAndTurn;
    t.quantity(1000).impose()
});

golden!(sig_work_and_tumble, {
    let mut sig = Sig::new(f8());
    sig.n_up = Grid { cols: 1, rows: 2 };
    let mut t = sig_job(16, &sig, &[], (600.0, 1800.0));
    t.last_layout().sheet.work_style = WorkStyle::WorkAndTumble;
    t.quantity(1000).impose()
});

golden!(sig_perfecting, {
    let sig = Sig::new(f8());
    let mut t = sig_job(16, &sig, &[], (700.0, 500.0));
    t.last_layout().sheet.work_style = WorkStyle::Perfecting;
    t.impose()
});

golden!(sig_lip, {
    let mut sig = Sig::new(f4());
    sig.cell.lip_side = Side::Back;
    sig_job(8, &sig, &[], (500.0, 350.0))
        .binding(Binding::SaddleStitch { lip: mm(8.0) })
        .impose()
});

golden!(
    sig_creep_shift,
    saddle_creep(CreepMethod::Shift {
        zero_leaf: LeafIndex::default()
    })
);

golden!(sig_creep_scale, saddle_creep(CreepMethod::Scale));

golden!(sig_head_bind, {
    let sig = Sig::new(f4());
    sig_job(8, &sig, &[], (500.0, 350.0))
        .binding(Binding::HeadBind {
            back: HeadBindBack::Rotated180,
            hole_margin: Some(mm(8.0)),
        })
        .impose()
});

golden!(sig_right_to_left, {
    let sig = Sig::new(f8());
    let mut t = sig_job(16, &sig, &[], (700.0, 500.0));
    t.job.products[0].reading_direction = ReadingDirection::Rtl;
    t.impose()
});

golden!(sig_blanks, {
    let sig = Sig::new(f8());
    sig_job(10, &sig, &[], (700.0, 500.0)).impose()
});

// ---------------------------------------------------------------------------------------------
// Marks

fn with_mark_set(mut t: TestJob, set: &str) -> TestJob {
    insert_builtin(&mut t, &[AssetKind::MarkDef, AssetKind::MarkSet]);
    t.job.meta.name = "Golden".into();
    t.job.mark_sets.push(AssetId::new(set).expect("id"));
    t
}

golden!(marks_standard_signatures, {
    let sig = Sig::new(f8());
    with_mark_set(sig_job(16, &sig, &[], (700.0, 500.0)), "markset.standard").impose()
});

golden!(marks_offset_nup, {
    let t = flat(
        8,
        A5,
        simple_nup(2, 2, A5, DuplexMode::DuplexPairs),
        (450.0, 640.0),
        WorkStyle::WorkAndBack,
    );
    with_mark_set(t, "markset.offset").impose()
});

golden!(marks_digital_step, {
    let t = flat(
        2,
        CARD,
        step(
            Count::Fixed(3),
            Count::Fixed(3),
            CARD,
            upright(),
            Pattern::SamePage,
            BackPattern::DuplexPairs,
        ),
        SHEET,
        WorkStyle::WorkAndBack,
    );
    with_mark_set(t, "markset.digital").impose()
});

// ---------------------------------------------------------------------------------------------
// Other

golden!(manual_free_rotation, {
    use spork_geom::Rotation;
    let quarter = Rotation::Quadrant(Quadrant::R0);
    TestJob::new(4, (90.0, 50.0), 3.0)
        .layout(
            Generator::Manual {
                slots: vec![
                    manual_slot(
                        500,
                        (10.0, 10.0),
                        (90.0, 50.0),
                        quarter,
                        SlotContent::Assigned { index: 0 },
                    ),
                    manual_slot(
                        501,
                        (120.0, 10.0),
                        (50.0, 90.0),
                        Rotation::Quadrant(Quadrant::R90),
                        SlotContent::Assigned { index: 1 },
                    ),
                    manual_slot(
                        502,
                        (20.0, 110.0),
                        (90.0, 50.0),
                        Rotation::Free(30.0),
                        SlotContent::Assigned { index: 2 },
                    ),
                    manual_slot(
                        503,
                        (190.0, 110.0),
                        (90.0, 50.0),
                        Rotation::Free(-15.0),
                        SlotContent::Page { page: page_id(0) },
                    ),
                ],
            },
            (320.0, 225.0),
            WorkStyle::Simplex,
        )
        .impose()
});

golden!(manual_sheet_from_layout, {
    let mut t = TestJob::new(5, (90.0, 50.0), 3.0).layout(
        Generator::Manual {
            slots: vec![
                manual_slot(
                    500,
                    (0.0, 0.0),
                    (90.0, 50.0),
                    spork_geom::Rotation::Quadrant(Quadrant::R0),
                    SlotContent::Assigned { index: 0 },
                ),
                manual_slot(
                    501,
                    (100.0, 0.0),
                    (90.0, 50.0),
                    spork_geom::Rotation::Quadrant(Quadrant::R0),
                    SlotContent::Assigned { index: 1 },
                ),
                manual_slot(
                    502,
                    (0.0, 60.0),
                    (90.0, 50.0),
                    spork_geom::Rotation::Quadrant(Quadrant::R180),
                    SlotContent::Assigned { index: 2 },
                ),
            ],
        },
        (320.0, 225.0),
        WorkStyle::Simplex,
    );
    t.last_layout().sheet.sheet_size = SheetSizeSpec::FromLayout {
        margins: spork_geom::Insets {
            left: mm(10.0),
            right: mm(12.0),
            top: mm(8.0),
            bottom: mm(14.0),
        },
    };
    t.impose()
});

fn flyer(pages: usize, size: (f64, f64), fold: &str, closed: (f64, f64)) -> TestJob {
    let mut t = TestJob::new(pages, size, 3.0);
    let id = AssetId::new(fold).expect("id");
    let product = &mut t.job.products[0];
    product.kind = ProductKind::Folded { fold: id.clone() };
    product.finished_size = SizeSpec::Fixed {
        size: Size::new(mm(closed.0), mm(closed.1)),
    };
    t.library.fold_schemes.insert(id, builtin_fold(fold));
    t
}

golden!(folded_montage_roll_6, {
    let t = flyer(2, (295.0, 210.0), "fold.roll-6", (99.0, 210.0));
    let generator = step(
        Count::Fixed(2),
        Count::Fixed(1),
        (295.0, 210.0),
        SlotRotation::default(),
        Pattern::SamePage,
        BackPattern::DuplexPairs,
    );
    t.layout(generator, SHEET, WorkStyle::WorkAndBack).impose()
});

golden!(folded_single_panels_gate_8, {
    let t = flyer(8, (99.0, 210.0), "fold.gate-8", (99.0, 210.0));
    let generator = Generator::Signature {
        scheme: AssetId::new("fold.gate-8").expect("id"),
        n_up: Grid { cols: 1, rows: 2 },
        block_content: BlockContent::Repeat,
        collect: Collect::Gathering,
        sheets_per_section: Count::Auto,
        signature_plan: SignaturePlan::default(),
        blanks: Default::default(),
        cell: StripCellParams {
            cut_gutter_h: mm(6.0),
            cut_gutter_v: mm(6.0),
            ..StripCellParams::default()
        },
    };
    t.layout(generator, (450.0, 450.0), WorkStyle::WorkAndBack)
        .impose()
});

golden!(spreads_split, {
    let mut t = flat(
        3,
        A5,
        simple_nup(1, 1, A5, DuplexMode::Off),
        SHEET,
        WorkStyle::Simplex,
    );
    // Page 2 is delivered as a reader spread and split into its two halves.
    let (w, h, b) = (148.0 * MM, 210.0 * MM, 3.0 * MM);
    let meta = t.sources.values_mut().next().expect("source");
    let boxes = &mut meta.pages[1].boxes;
    boxes.media = Rect::new(0.0, 0.0, 2.0 * w + 2.0 * b, h + 2.0 * b);
    boxes.bleed = Some(boxes.media);
    boxes.trim = Some(Rect::new(b, b, b + 2.0 * w, b + h));
    let spread = t.job.pages[1].clone();
    let halves = [(10, SpreadHalf::Left), (11, SpreadHalf::Right)].map(|(n, side)| {
        let mut page = spread.clone();
        page.id = page_id(n);
        page.adjust.spread_half = Some(side);
        page
    });
    t.job.pages.remove(1);
    t.job.pages.insert(1, halves[1].clone());
    t.job.pages.insert(1, halves[0].clone());
    let part = &mut t.job.products[0].parts[0];
    part.pages.remove(1);
    part.pages.insert(1, page_id(11));
    part.pages.insert(1, page_id(10));
    t.impose()
});

golden!(bleed_generated_mirror, {
    use spork_model::job::{BleedChoice, BleedMode};
    let mut t = TestJob::new(2, A5, 0.0).layout(
        simple_nup(1, 2, A5, DuplexMode::Off),
        (450.0, 320.0),
        WorkStyle::Simplex,
    );
    t.last_layout().gutters.between_columns = mm(4.0);
    for page in &mut t.job.pages {
        page.adjust.bleed_source = BleedChoice::Generate {
            mode: BleedMode::Mirror,
            width: mm(3.0),
        };
    }
    t.impose()
});

golden!(press_gripper_and_plate, {
    let mut t = flat(
        12,
        A5,
        simple_nup(3, 2, A5, DuplexMode::DuplexPairs),
        (520.0, 740.0),
        WorkStyle::WorkAndBack,
    );
    insert_builtin(&mut t, &[AssetKind::Press]);
    t.last_layout().sheet.press = Some(AssetId::new("press.offset-52x74").expect("id"));
    t.last_layout().alignment = BlockAlignment::Gripper;
    t.impose()
});

// ---------------------------------------------------------------------------------------------
// Gang runs

/// A gang of `items` (size in mm, pages, quantity, priority) with `bleed` mm of bleed box.
fn gang(
    items: &[((f64, f64), usize, u64, u32)],
    bleed: f64,
    configure: impl FnOnce(&mut Generator),
    sheet: (f64, f64),
    style: WorkStyle,
) -> TestJob {
    let mut t = TestJob::new(0, (10.0, 10.0), 0.0);
    let mut list = Vec::new();
    let mut parts = Vec::new();
    for (n, &(size, pages, quantity, priority)) in items.iter().enumerate() {
        let (product, part) = t.add_product(n as u128, size, bleed, pages);
        parts.push(part);
        list.push(GangItem {
            id: GangItemId(id(4_000 + n as u128)),
            product,
            quantity,
            allow_rotation: true,
            priority,
        });
    }
    let mut generator = Generator::Gang {
        items: list,
        strategy: GangStrategy::MinSheets,
        guillotine_only: false,
        blocks: false,
        spacing: Length::ZERO,
        max_forms: None,
        form_cost: 0.0,
    };
    configure(&mut generator);
    let mut t = t.layout(generator, sheet, style);
    t.last_layout().parts = parts;
    t
}

golden!(gang_mixed_two_sided, {
    gang(
        &[
            ((105.0, 74.0), 2, 2_500, 0),
            ((148.0, 105.0), 1, 800, 0),
            ((99.0, 210.0), 2, 1_200, 0),
            ((210.0, 148.0), 1, 400, 0),
        ],
        3.0,
        |_| {},
        (450.0, 320.0),
        WorkStyle::WorkAndBack,
    )
    .impose()
});

golden!(gang_guillotine_form_limit, {
    gang(
        &[
            ((90.0, 50.0), 1, 5_000, 1),
            ((148.0, 210.0), 1, 600, 3),
            ((105.0, 74.0), 1, 1_500, 0),
            ((120.0, 120.0), 1, 900, 2),
            ((210.0, 99.0), 1, 700, 0),
            ((60.0, 60.0), 1, 2_000, 1),
        ],
        2.0,
        |g| {
            if let Generator::Gang {
                strategy,
                guillotine_only,
                spacing,
                max_forms,
                form_cost,
                ..
            } = g
            {
                *strategy = GangStrategy::MinWaste;
                *guillotine_only = true;
                *spacing = mm(2.0);
                *max_forms = Some(2);
                *form_cost = 50.0;
            }
        },
        (320.0, 450.0),
        WorkStyle::Simplex,
    )
    .impose()
});

golden!(gang_blocks_form_limit, {
    // The gang of the example set of hold point 2 in blocks: four products, one of them two
    // sided, 4 mm spacing, at most three forms.
    gang(
        &[
            ((85.0, 55.0), 1, 2_500, 2),
            ((105.0, 148.0), 1, 1_000, 1),
            ((74.0, 105.0), 1, 1_500, 0),
            ((148.0, 210.0), 2, 400, 0),
        ],
        2.0,
        |g| {
            if let Generator::Gang {
                blocks,
                spacing,
                max_forms,
                ..
            } = g
            {
                *blocks = true;
                *spacing = mm(4.0);
                *max_forms = Some(3);
            }
        },
        (450.0, 320.0),
        WorkStyle::WorkAndBack,
    )
    .impose()
});

// ---------------------------------------------------------------------------------------------
// Tiling

golden!(tile_a1_on_a3_glue_right, {
    // A1 landscape with 3 mm bleed on A3: the turned grid of 4 × 2 tiles, 10 mm glue strips
    // on the right, overlap on both edges between the rows, labels and alignment marks.
    TestJob::new(1, (841.0, 594.0), 3.0)
        .layout(
            Generator::Tiling {
                overlap: mm(10.0),
                glue_edge: Some(spork_geom::Edge::Right),
                tile_order: Axis::Rows,
                tile_size: TileSize::Equal,
                labels: true,
                align_marks: true,
            },
            (420.0, 297.0),
            WorkStyle::Simplex,
        )
        .impose()
});

golden!(tile_two_posters_smaller_edges_by_cols, {
    // Two 1000 × 300 posters on 450 × 320, full tiles first, counted by columns.
    TestJob::new(2, (1000.0, 300.0), 0.0)
        .layout(
            Generator::Tiling {
                overlap: mm(5.0),
                glue_edge: None,
                tile_order: Axis::Cols,
                tile_size: TileSize::SmallerEdges,
                labels: true,
                align_marks: false,
            },
            (450.0, 320.0),
            WorkStyle::Simplex,
        )
        .impose()
});
