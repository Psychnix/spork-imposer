// SPDX-License-Identifier: GPL-3.0-or-later

//! Reference jobs for the export tests (spec `docs/specs/exporte.md` section 10): saddle
//! stitched, perfect bound with sections, cards with a cut plan, a gang run and a tiled poster.
//! They reuse the job builder of the engine tests.

#![allow(dead_code)]

#[path = "../../../spork-engine/tests/common/mod.rs"]
pub mod engine;

use engine::{MM, TestJob};
use spork_exports::{ExportInput, OutputRef};
use spork_geom::{Length, Side, Size};
use spork_library::Library;
use spork_model::common::{Axis, Count, Grain, Grid, LengthRect};
use spork_model::job::Binding;
use spork_model::layout::{
    BackPattern, BlockContent, Collect, FillLastSheet, GangItem, GangStrategy, Generator, Pattern,
    SignaturePlan, SlotRotation, Spacing, StripCellParams, TileSize, WorkStyle,
};
use spork_model::library::{Coating, Paper, PaperThickness};
use spork_model::marks::{Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme};
use spork_model::{Asset, AssetId, AssetKind, AssetRef, GangItemId, ImposedJob, RenderContext};

/// Name of the program in the exports of the tests.
pub const PRODUCER: &str = "Spork Imposer 0.0.0-test";

/// A fixed time: 2026-12-09T16:30:00+01:00 (15:30 UTC).
pub fn context() -> RenderContext {
    RenderContext {
        now: 1_796_830_200,
        utc_offset_minutes: 60,
        user: String::new(),
        host: String::new(),
    }
}

/// A reference job and its imposition.
pub struct Case {
    /// Short name, used for golden file names.
    pub name: &'static str,
    /// The job with its library.
    pub job: TestJob,
    /// The imposition.
    pub imposed: ImposedJob,
    /// One PDF with every sheet side in output order.
    pub outputs: Vec<OutputRef>,
    /// Time of the export.
    pub context: RenderContext,
}

impl Case {
    fn new(name: &'static str, mut job: TestJob) -> Self {
        job.job.meta.name = format!("Test {name}");
        job.job.meta.order_number = "A-2026-0042".into();
        job.job.meta.customer = "Testkunde".into();
        let imposed = job.impose();
        let outputs = vec![OutputRef {
            url: format!("{name}.pdf"),
            sides: imposed
                .sheets
                .iter()
                .flat_map(|s| {
                    let back = s.back.is_some().then_some((s.id, Side::Back));
                    std::iter::once((s.id, Side::Front)).chain(back)
                })
                .collect(),
        }];
        Self {
            name,
            job,
            imposed,
            outputs,
            context: context(),
        }
    }

    /// The input of an export of this case.
    pub fn input(&self) -> ExportInput<'_> {
        ExportInput {
            job: &self.job.job,
            imposed: &self.imposed,
            library: &self.job.library,
            context: &self.context,
            producer: PRODUCER,
            outputs: &self.outputs,
            sources: &self.job.sources,
        }
    }
}

/// The five reference jobs.
pub fn cases() -> Vec<Case> {
    vec![
        Case::new("saddle-16", saddle_16()),
        Case::new("perfect-sections", perfect_sections()),
        Case::new("cards-cut", cards_cut()),
        Case::new("gang", gang()),
        Case::new("tiles", tiles()),
    ]
}

/// One reference job by name.
pub fn case(name: &str) -> Case {
    cases()
        .into_iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("no case {name}"))
}

// ---------------------------------------------------------------------------------------------
// Jobs

const A5: (f64, f64) = (148.0, 210.0);

fn mm(v: f64) -> Length {
    Length::mm(v)
}

fn half(axis: FoldAxis, which: FoldPart) -> Fold {
    Fold {
        axis,
        at: FoldPosition::Fraction { value: 0.5 },
        direction: FoldDirection::Under,
        which,
    }
}

fn scheme(id: &str, cols: u32, rows: u32, folds: Vec<Fold>, jdf_name: Option<&str>) -> FoldScheme {
    FoldScheme {
        id: AssetId::new(id).expect("id"),
        name: id.into(),
        pages: 2 * cols * rows,
        grid: Grid { cols, rows },
        folds,
        panels: vec![],
        spine_fold_index: None,
        jdf_name: jdf_name.map(str::to_owned),
    }
}

/// Eight pages, two folds; no catalog name, so JDF names it only.
fn f8() -> FoldScheme {
    use FoldAxis::{H, V};
    use FoldPart::{First, Second};
    scheme("fold.f8", 2, 2, vec![half(H, Second), half(V, First)], None)
}

/// Sixteen pages, three folds. The catalog name is test data: it checks that the name is
/// written, not that this scheme matches the catalog entry.
fn f16() -> FoldScheme {
    use FoldAxis::{H, V};
    use FoldPart::{First, Second};
    scheme(
        "fold.f16",
        4,
        2,
        vec![half(V, First), half(H, Second), half(V, First)],
        Some("F16-7"),
    )
}

fn signature(scheme: &FoldScheme, collect: Collect, plan: SignaturePlan) -> Generator {
    Generator::Signature {
        scheme: scheme.id.clone(),
        n_up: Grid::default(),
        block_content: BlockContent::Successive,
        collect,
        sheets_per_section: Count::Auto,
        signature_plan: plan,
        blanks: Default::default(),
        cell: StripCellParams {
            trim_head: mm(3.0),
            trim_foot: mm(4.0),
            trim_face: mm(5.0),
            ..StripCellParams::default()
        },
    }
}

/// Paper `paper.test` (100 µm, 115 g/m², long grain) and the built-in 52 × 74 press on every
/// layout.
fn with_paper_and_press(t: &mut TestJob) {
    let paper = AssetId::new("paper.test").expect("id");
    t.library.papers.insert(
        paper.clone(),
        Paper {
            id: paper.clone(),
            name: "Bilderdruck 115".into(),
            size: None,
            grain: Grain::Long,
            weight_gsm: 115.0,
            thickness: PaperThickness::Micrometers { um: 100.0 },
            coating: Coating::default(),
            price_per_1000: None,
        },
    );
    let press = AssetRef::new(
        AssetKind::Press,
        AssetId::new("press.offset-52x74").expect("id"),
    );
    match Library::builtin().get(&press).expect("built-in press") {
        Asset::Press(p) => {
            t.library.presses.insert(p.id.clone(), p.clone());
        }
        other => panic!("not a press: {other:?}"),
    }
    for layout in &mut t.job.layouts {
        layout.sheet.paper = Some(paper.clone());
        layout.sheet.press = Some(press.id.clone());
    }
}

/// Sixteen A5 pages saddle stitched: two inserted 8-page signatures on 700 × 500 mm.
fn saddle_16() -> TestJob {
    let f8 = f8();
    let mut t = TestJob::new(16, A5, 3.0).layout(
        signature(&f8, Collect::Inserting, SignaturePlan::default()),
        (700.0, 500.0),
        WorkStyle::WorkAndBack,
    );
    t.last_layout().sheet.grain = Grain::Short;
    t.library.fold_schemes.insert(f8.id.clone(), f8);
    with_paper_and_press(&mut t);
    t
}

/// 28 A5 pages perfect bound in a 16- and an 8-page signature and a 4-page section, gathered.
fn perfect_sections() -> TestJob {
    let (f8, f16) = (f8(), f16());
    let f4 = scheme(
        "fold.f4",
        2,
        1,
        vec![half(FoldAxis::V, FoldPart::First)],
        None,
    );
    let mut t = TestJob::new(28, A5, 3.0)
        .layout(
            signature(
                &f4,
                Collect::Gathering,
                SignaturePlan::Manual {
                    schemes: vec![f16.id.clone(), f8.id.clone()],
                },
            ),
            (700.0, 500.0),
            WorkStyle::WorkAndBack,
        )
        .binding(Binding::PerfectBound { milling: mm(3.0) });
    t.last_layout().sheet.grain = Grain::Short;
    for s in [f4, f8, f16] {
        t.library.fold_schemes.insert(s.id.clone(), s);
    }
    with_paper_and_press(&mut t);
    t
}

/// Business cards 85 × 55 mm, as many as fit on 320 × 450 mm, simplex: one form with a
/// guillotine cut plan.
fn cards_cut() -> TestJob {
    let card = (85.0, 55.0);
    let mut t = TestJob::new(1, card, 3.0).layout(
        Generator::StepRepeat {
            rows: Count::Auto,
            cols: Count::Auto,
            slot_size: Size::new(mm(card.0), mm(card.1)),
            rotation: SlotRotation::Fixed {
                rotation: spork_geom::Quadrant::R0,
            },
            spacing: Spacing::default(),
            row_heights: None,
            col_widths: None,
            front: Pattern::SamePage,
            back: BackPattern::None,
            fill_last_sheet: FillLastSheet::Blank,
        },
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    with_paper_and_press(&mut t);
    t
}

/// A gang run of four flat products, one of them two-sided, on 450 × 320 mm. Paper only, no
/// press: the exports note the missing device.
fn gang() -> TestJob {
    let items: [((f64, f64), usize, u64); 4] = [
        ((105.0, 74.0), 2, 2_500),
        ((148.0, 105.0), 1, 800),
        ((99.0, 210.0), 2, 1_200),
        ((210.0, 148.0), 1, 400),
    ];
    let mut t = TestJob::new(0, (10.0, 10.0), 0.0);
    let mut list = Vec::new();
    let mut parts = Vec::new();
    for (n, &(size, pages, quantity)) in items.iter().enumerate() {
        let (product, part) = t.add_product(n as u128, size, 3.0, pages);
        parts.push(part);
        list.push(GangItem {
            id: GangItemId(engine::id(4_000 + n as u128)),
            product,
            quantity,
            allow_rotation: true,
            priority: 0,
        });
    }
    let mut t = t.layout(
        Generator::Gang {
            items: list,
            strategy: GangStrategy::MinSheets,
            guillotine_only: false,
            blocks: false,
            spacing: Length::ZERO,
            max_forms: None,
            form_cost: 0.0,
        },
        (450.0, 320.0),
        WorkStyle::WorkAndBack,
    );
    t.last_layout().parts = parts;
    with_paper_and_press(&mut t);
    for layout in &mut t.job.layouts {
        layout.sheet.press = None;
    }
    t
}

/// An A1 landscape poster with 3 mm bleed in tiles on A3 with 10 mm glue strips. No paper
/// and no press: the exports note both.
fn tiles() -> TestJob {
    TestJob::new(1, (841.0, 594.0), 3.0).layout(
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
}

/// The trim rectangle of a slot size in points, for checks.
pub fn mm_rect(x0: f64, y0: f64, x1: f64, y1: f64) -> LengthRect {
    LengthRect {
        x0: mm(x0),
        y0: mm(y0),
        x1: mm(x1),
        y1: mm(y1),
    }
}

/// Points per millimetre.
pub const PT_PER_MM: f64 = MM;

// ---------------------------------------------------------------------------------------------
// Golden files

/// Path of a golden file in `tests/golden/`.
pub fn golden_path(file_name: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join(file_name)
}

/// Compares `actual` with `tests/golden/<file_name>` byte for byte, with the policy of
/// `SPORK_SNAPSHOTS` as in the engine golden tests: `update` writes the file; a missing file
/// fails with `require` or `lenient` and is written otherwise; a differing file always fails
/// and names the first differing line.
pub fn check_golden(file_name: &str, actual: &[u8]) {
    let path = golden_path(file_name);
    let write = |path: &std::path::Path| {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create golden directory");
        std::fs::write(path, actual).expect("write golden file");
    };
    let policy = std::env::var("SPORK_SNAPSHOTS").unwrap_or_default();
    if policy == "update" {
        write(&path);
        return;
    }
    let expected = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            assert!(
                policy != "require" && policy != "lenient",
                "golden file missing; create it with SPORK_SNAPSHOTS=update: {}",
                path.display()
            );
            write(&path);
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
    let (want, got) = (
        String::from_utf8_lossy(&expected),
        String::from_utf8_lossy(actual),
    );
    let (mut want, mut got) = (want.split('\n'), got.split('\n'));
    let mut line = 0;
    loop {
        line += 1;
        let (w, g) = (want.next(), got.next());
        assert!(
            w == g,
            "golden file {} differs at line {line}:\n  expected: {:?}\n  actual:   {:?}\n\
             Exports must be identical on every system. After reviewing the change, rerun \
             with SPORK_SNAPSHOTS=update.",
            path.display(),
            w.unwrap_or("<end of file>"),
            g.unwrap_or("<end of file>"),
        );
        assert!(w.is_some(), "golden file {} differs", path.display());
    }
}
