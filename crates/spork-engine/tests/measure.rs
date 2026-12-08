// SPDX-License-Identifier: GPL-3.0-or-later

//! Engine budgets (plan 9.4): imposing a book of 1,024 pages (64 sheets of 16 pages) in under
//! 50 ms, recomputing one layout in under 10 ms; planning a gang run of 30 items in under 2 s
//! (M5 acceptance); suggesting layouts for 64 pages over the built-in library in under 1 s
//! (spec `engine-planung` 9).
//!
//! Measurements, not tests: they run in an optimized build only, with `cargo nextest run -p
//! spork-engine --cargo-profile measure --run-ignored only -E 'test(/^measure_/)' --no-capture`.
//! Every figure is the median of 25 runs after 3 runs to warm up.

mod common;

use std::hint::black_box;
use std::time::{Duration, Instant};

use common::{TestJob, part_id};
use spork_engine::{ImposePlan, Input, MonoMeasure, plan};
use spork_geom::Length;
use spork_library::Library;
use spork_model::common::{Count, Grain, Grid};
use spork_model::job::{PartKind, ProductPart};
use spork_model::layout::{BlockContent, Collect, SignaturePlan, StripCellParams, WorkStyle};
use spork_model::marks::{Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme};
use spork_model::{AssetId, AssetKind, Generator, PartId};

const IMPOSE_BUDGET: Duration = Duration::from_millis(50);
const RECOMPUTE_BUDGET: Duration = Duration::from_millis(10);

fn half(axis: FoldAxis, which: FoldPart) -> Fold {
    Fold {
        axis,
        at: FoldPosition::Fraction { value: 0.5 },
        direction: FoldDirection::Under,
        which,
    }
}

/// Octavo: 16 pages, 4 × 2 a side.
fn f16() -> FoldScheme {
    use FoldAxis::{H, V};
    use FoldPart::{First, Second};
    FoldScheme {
        id: AssetId::new("fold.f16").expect("id"),
        name: "F16".into(),
        pages: 16,
        grid: Grid { cols: 4, rows: 2 },
        folds: vec![half(V, First), half(H, Second), half(V, First)],
        panels: vec![],
        spine_fold_index: None,
        jdf_name: None,
    }
}

fn octavo() -> Generator {
    Generator::Signature {
        scheme: f16().id,
        n_up: Grid::default(),
        block_content: BlockContent::Successive,
        collect: Collect::Gathering,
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

/// 1,024 A5 pages with 3 mm bleed in octavo signatures, work and back, with the standard marks
/// of the library. With `parts` > 1 the pages are split into that many parts, each with a
/// layout of its own.
fn book(parts: usize) -> TestJob {
    let mut t = TestJob::new(1024, (148.0, 210.0), 3.0);
    if parts > 1 {
        let product = &mut t.job.products[0];
        let pages: Vec<_> = product.parts[0].pages.iter().copied().collect();
        product.parts.clear();
        for (n, chunk) in pages.chunks(pages.len() / parts).enumerate() {
            let mut part = ProductPart::new(
                PartId(common::id(10 + n as u128)),
                format!("Teil {n}"),
                PartKind::Body,
            );
            part.pages.extend(chunk.iter().copied());
            product.parts.push_back(part);
        }
    }
    for n in 0..parts.max(1) {
        t = t.layout(octavo(), (660.0, 480.0), WorkStyle::WorkAndBack);
        let layout = t.last_layout();
        layout.sheet.grain = Grain::Short;
        if parts > 1 {
            layout.parts = vec![PartId(common::id(10 + n as u128))];
        } else {
            layout.parts = vec![part_id()];
        }
    }
    let scheme = f16();
    t.library.fold_schemes.insert(scheme.id.clone(), scheme);
    let library = Library::builtin();
    for kind in [AssetKind::MarkDef, AssetKind::MarkSet] {
        for asset in library.list(kind) {
            t.library.insert(asset.doc.clone());
        }
    }
    t.job
        .mark_sets
        .push(AssetId::new("markset.standard").expect("id"));
    t
}

fn input(t: &TestJob) -> Input<'_> {
    Input {
        job: &t.job,
        sources: &t.sources,
        library: &t.library,
        context: &t.context,
        measure: std::sync::Arc::new(MonoMeasure),
        mark_files: &t.mark_files,
        records: None,
    }
}

/// The median time of `f` over 25 runs, after 3 runs to warm up.
// ADR-0016 keeps the clock out of the engine; here it only times the engine from outside.
#[allow(clippy::disallowed_methods)]
fn median(mut f: impl FnMut()) -> Duration {
    for _ in 0..3 {
        f();
    }
    let mut times: Vec<Duration> = (0..25)
        .map(|_| {
            let start = Instant::now();
            f();
            start.elapsed()
        })
        .collect();
    times.sort_unstable();
    times[times.len() / 2]
}

fn optimized() -> bool {
    if cfg!(debug_assertions) {
        eprintln!("SKIPPED: measure in an optimized build (--cargo-profile measure)");
        return false;
    }
    true
}

/// Imposing the whole book: plan, every sheet with its marks, statistics.
#[test]
#[ignore = "measurement; run in an optimized build"]
fn measure_impose_book_1024() {
    if !optimized() {
        return;
    }
    let t = book(1);
    let input = input(&t);
    let out = plan(&input).impose();
    assert_eq!(out.sheets.len(), 64);
    assert!(out.sheets.iter().all(|s| s.front.placements.len() == 8));
    let time = median(|| {
        black_box(plan(black_box(&input)).impose());
    });
    println!("engine, impose of a 1,024-page book (64 sheets, 16 pages each, standard marks):");
    println!("  time: {time:.2?} (budget {IMPOSE_BUDGET:?})");
    assert!(time < IMPOSE_BUDGET, "over budget: {time:?}");
}

/// Recomputing one layout of four after a change: the plan of the job, then the 16 sheets of
/// that layout. The other layouts' sheets are not built again.
#[test]
#[ignore = "measurement; run in an optimized build"]
fn measure_recompute_one_layout() {
    if !optimized() {
        return;
    }
    let mut t = book(4);
    let check: ImposePlan = plan(&input(&t));
    assert_eq!(check.len(), 64);
    let time = median(|| {
        // A change to the second layout: its gripper margin grows or shrinks by 1 mm.
        let sheet = &mut t.job.layouts[1].sheet;
        sheet.gripper = Length::mm(if sheet.gripper.to_pt() > 30.0 {
            10.0
        } else {
            11.0
        });
        let planned = plan(black_box(&input(&t)));
        for i in 16..32 {
            black_box(planned.sheet(i));
        }
    });
    let planning = median(|| {
        black_box(plan(black_box(&input(&t))));
    });
    println!("engine, recompute of one layout (1,024 pages in 4 layouts of 16 sheets):");
    println!("  time: {time:.2?} (budget {RECOMPUTE_BUDGET:?}), planning the job {planning:.2?}");
    assert!(time < RECOMPUTE_BUDGET, "over budget: {time:?}");
}

const GANG_BUDGET: Duration = Duration::from_secs(2);

/// Thirty gang items of common sizes and quantities on an SRA2-like sheet.
fn gang_30(blocks: bool) -> TestJob {
    use spork_model::GangItemId;
    use spork_model::layout::{GangItem, GangStrategy};
    let sizes = [
        (85.0, 55.0),
        (90.0, 50.0),
        (105.0, 148.0),
        (148.0, 210.0),
        (99.0, 210.0),
        (55.0, 55.0),
        (210.0, 297.0),
        (100.0, 70.0),
        (120.0, 120.0),
        (74.0, 105.0),
    ];
    let mut t = TestJob::new(0, (10.0, 10.0), 0.0);
    let mut items = Vec::new();
    let mut parts = Vec::new();
    for k in 0..30u128 {
        let (product, part) = t.add_product(k, sizes[k as usize % sizes.len()], 0.0, 1);
        parts.push(part);
        items.push(GangItem {
            id: GangItemId(common::id(4_000 + k)),
            product,
            quantity: 250 * (1 + (k as u64 * 7) % 13),
            allow_rotation: true,
            priority: 0,
        });
    }
    let generator = Generator::Gang {
        items,
        strategy: GangStrategy::MinSheets,
        guillotine_only: false,
        blocks,
        spacing: Length::ZERO,
        max_forms: None,
        form_cost: 0.0,
    };
    let mut t = t.layout(generator, (450.0, 640.0), WorkStyle::Simplex);
    t.last_layout().parts = parts;
    t
}

/// Planning a gang run of 30 items (plan 10, M5 acceptance: under 2 s), freely and in blocks.
#[test]
#[ignore = "measurement; run in an optimized build"]
fn measure_gang_30_items() {
    if !optimized() {
        return;
    }
    for blocks in [false, true] {
        let t = gang_30(blocks);
        let input = input(&t);
        let out = plan(&input).impose();
        let gang = &out.gang_plans[0];
        assert!(gang.items.iter().all(|o| o.produced >= o.quantity));
        let sheets: u64 = out.sheets.iter().map(|s| s.copies).sum();
        let time = median(|| {
            black_box(plan(black_box(&input)).impose());
        });
        let how = if blocks { "in blocks" } else { "free" };
        println!("engine, gang run of 30 items, {how}:");
        println!(
            "  forms: {}, sheets: {sheets}, LP bound: {}",
            out.sheets.len(),
            gang.lp_sheets
        );
        println!("  time: {time:.2?} (budget {GANG_BUDGET:?})");
        assert!(time < GANG_BUDGET, "over budget: {time:?}");
    }
}

const SUGGEST_BUDGET: Duration = Duration::from_secs(1);

/// Suggestions for a saddle-stitched booklet of 64 A5 pages over every press, sheet format and
/// fold scheme of the built-in library, with the standard marks.
#[test]
#[ignore = "measurement; run in an optimized build"]
fn measure_suggest_64_pages() {
    use spork_engine::suggest::suggest;
    use spork_model::job::{Binding, ColorIntent};
    use spork_model::suggest::{SuggestRequest, SuggestStatus};
    if !optimized() {
        return;
    }
    let mut t = TestJob::new(64, (148.0, 210.0), 3.0);
    let product = &mut t.job.products[0];
    product.binding = Binding::SaddleStitch { lip: Length::ZERO };
    product.quantity = Some(5_000);
    product.parts[0].colors = Some(ColorIntent { front: 4, back: 4 });
    let library = Library::builtin();
    for kind in [
        AssetKind::Press,
        AssetKind::SheetFormat,
        AssetKind::FoldScheme,
        AssetKind::Paper,
        AssetKind::MarkDef,
        AssetKind::MarkSet,
    ] {
        for asset in library.list(kind) {
            t.library.insert(asset.doc.clone());
        }
    }
    t.job
        .mark_sets
        .push(AssetId::new("markset.standard").expect("id"));
    let mut request = SuggestRequest::new(part_id(), common::layout_id(9));
    request.paper = Some(AssetId::new("paper.coated-135").expect("id"));
    let input = input(&t);
    let out = suggest(&input, &request);
    assert_eq!(out.status, SuggestStatus::Ok);
    let time = median(|| {
        black_box(suggest(black_box(&input), &request));
    });
    println!("engine, suggestions for 64 pages over the built-in library:");
    println!(
        "  candidates: {}, valid: {}, shown: {}",
        out.candidates,
        out.valid,
        out.list.len()
    );
    println!("  time: {time:.2?} (budget {SUGGEST_BUDGET:?})");
    assert!(time < SUGGEST_BUDGET, "over budget: {time:?}");
}
