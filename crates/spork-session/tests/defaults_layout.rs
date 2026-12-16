// SPDX-License-Identifier: GPL-3.0-or-later

//! Defaults for new layouts, parts and products (`docs/specs/ui/panels-core.md` 5.5, L6): pure
//! functions of the kind, the job and the settings; the tests pin every row of the tables.

use spork_geom::{Insets, Length, Side, Size};
use spork_library::Library;
use spork_model::common::{Axis, Grain, Orientation, SideLay};
use spork_model::job::{
    Binding, CoverSource, CoverSpec, Flaps, PartKind, Product, ProductKind, ProductPart, SizeSpec,
};
use spork_model::layout::{
    BackPattern, BlankPlacement, BlankSlots, BleedSource, BlockContent, Collect, CreepAmount,
    CreepMethod, CreepModel, DuplexMode, FillLastSheet, GangStrategy, Generator, NUpOrder,
    OrientationPolicy, Pattern, SheetSizeSpec, SignaturePlan, SlotRotation, Spacing, StackOrder,
    TileSize, WorkStyle,
};
use spork_model::library::{Asset, AssetKind, AssetRef, Paper, Press};
use spork_model::{AssetId, Count, Job, Layout, PageId, PartId, ProductId};
use spork_session::defaults::{LayoutDefaults, LayoutKind, layout, part, product};
use uuid::Uuid;

fn mm(v: f64) -> Length {
    Length::mm(v)
}

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn press(name: &str) -> Press {
    let library = Library::builtin();
    let r = AssetRef::new(AssetKind::Press, AssetId::new(name).unwrap());
    match library.get(&r) {
        Some(Asset::Press(p)) => p.clone(),
        other => panic!("{name}: {other:?}"),
    }
}

fn paper(name: &str) -> Paper {
    let library = Library::builtin();
    let r = AssetRef::new(AssetKind::Paper, AssetId::new(name).unwrap());
    match library.get(&r) {
        Some(Asset::Paper(p)) => p.clone(),
        other => panic!("{name}: {other:?}"),
    }
}

fn empty_job() -> Job {
    Job::new(spork_model::common::JobId(id(1)))
}

/// A job with one product of one part of `pages` pages.
fn job_with_part(pages: usize, finished: SizeSpec, binding: Binding) -> (Job, PartId) {
    let mut job = empty_job();
    job.meta.name = "Katalog".to_owned();
    let part_id = PartId(id(30));
    let mut p = ProductPart::new(part_id, "Inhalt", PartKind::Body);
    for n in 0..pages {
        p.pages.push_back(PageId(id(1_000 + n as u128)));
    }
    let mut prod = Product::new(ProductId(id(20)), "Katalog", ProductKind::Bound);
    prod.finished_size = finished;
    prod.binding = binding;
    prod.parts.push_back(p);
    job.products.push_back(prod);
    (job, part_id)
}

fn defaults<'a>(kind: LayoutKind, job: &'a Job) -> LayoutDefaults<'a> {
    LayoutDefaults {
        kind,
        id: spork_model::LayoutId(id(500)),
        part: None,
        job,
        press: None,
        paper: None,
        trim: None,
        base_name: "Layout",
    }
}

#[test]
fn all_kinds_are_listed_with_their_fluent_keys() {
    let i18n = spork_i18n::I18n::new();
    assert_eq!(LayoutKind::ALL.len(), 7);
    for kind in LayoutKind::ALL {
        let key = kind.name_key();
        assert!(key.starts_with("ui-layout-name-"), "{key}");
        for lang in spork_i18n::Lang::ALL {
            assert!(i18n.has(lang, key), "{lang}: {key} is missing");
        }
    }
    let job = empty_job();
    for kind in LayoutKind::ALL {
        // The kind of the generator and the kind that made it are the same.
        let made = layout(&defaults(kind, &job));
        assert_eq!(LayoutKind::of(&made.generator), kind);
    }
}

#[test]
fn part_names_are_fluent_keys_in_both_languages() {
    let i18n = spork_i18n::I18n::new();
    for kind in [
        PartKind::Cover,
        PartKind::Body,
        PartKind::Insert,
        PartKind::Jacket,
        PartKind::Flat,
        PartKind::Custom,
    ] {
        let key = spork_session::defaults::part_name_key(kind);
        assert!(key.starts_with("ui-part-name-"), "{key}");
        for lang in spork_i18n::Lang::ALL {
            assert!(i18n.has(lang, key), "{lang}: {key} is missing");
        }
    }
}

#[test]
fn the_name_counts_the_layouts_of_the_same_kind() {
    let mut job = empty_job();
    let first = layout(&defaults(LayoutKind::StepRepeat, &job));
    assert_eq!(first.name, "Layout 1");
    job.layouts.push_back(first);
    let mut second = layout(&defaults(LayoutKind::StepRepeat, &job));
    assert_eq!(second.name, "Layout 2");
    second.id = spork_model::LayoutId(id(501));
    job.layouts.push_back(second);
    // Another kind starts at 1 again; a renamed layout still counts by its generator.
    assert_eq!(
        layout(&defaults(LayoutKind::Signature, &job)).name,
        "Layout 1"
    );
    job.layouts[0].name = "Etiketten".to_owned();
    assert_eq!(
        layout(&defaults(LayoutKind::StepRepeat, &job)).name,
        "Layout 3"
    );
}

#[test]
fn the_part_is_the_only_part_of_the_layout_or_none() {
    let (job, part_id) = job_with_part(8, SizeSpec::FromPages, Binding::None);
    let mut d = defaults(LayoutKind::Manual, &job);
    assert!(layout(&d).parts.is_empty());
    d.part = Some(part_id);
    assert_eq!(layout(&d).parts, vec![part_id]);
}

#[test]
fn without_press_a_manual_layout_gets_a_fixed_sheet_and_the_rest_a_sheet_from_the_layout() {
    let job = empty_job();
    let manual = layout(&defaults(LayoutKind::Manual, &job));
    assert_eq!(
        manual.sheet.sheet_size,
        SheetSizeSpec::Fixed {
            size: Size::new(mm(320.0), mm(450.0))
        }
    );
    for kind in LayoutKind::ALL {
        if kind == LayoutKind::Manual {
            continue;
        }
        assert_eq!(
            layout(&defaults(kind, &job)).sheet.sheet_size,
            SheetSizeSpec::FromLayout {
                margins: Insets::uniform(mm(0.0))
            },
            "{kind:?}"
        );
    }
}

#[test]
fn the_sheet_follows_press_and_paper() {
    let job = empty_job();
    let p = press("press.digital-32x45");
    let pa = paper("paper.coated-135");
    let mut d = defaults(LayoutKind::Manual, &job);
    d.press = Some(&p);
    d.paper = Some(&pa);
    let l = layout(&d);
    assert_eq!(l.sheet.press, Some(p.id.clone()));
    assert_eq!(l.sheet.paper, Some(pa.id.clone()));
    assert_eq!(
        l.sheet.sheet_size,
        SheetSizeSpec::Fixed { size: p.max_sheet }
    );
    assert_eq!(l.sheet.plate, p.plate);
    assert_eq!(l.sheet.gripper, p.gripper);
    assert_eq!(l.sheet.grain, pa.grain);
    // Everything else is the same with and without a press.
    assert_eq!(l.sheet.orientation, Orientation::Portrait);
    assert_eq!(l.sheet.side_lay, SideLay::Left);
    assert_eq!(l.sheet.non_printable, None);
    assert_eq!(l.sheet.back_registration, None);
}

#[test]
fn without_press_and_paper_the_sheet_has_neutral_values() {
    let job = empty_job();
    let l = layout(&defaults(LayoutKind::Signature, &job));
    assert_eq!(l.sheet.press, None);
    assert_eq!(l.sheet.paper, None);
    assert_eq!(l.sheet.plate, None);
    assert_eq!(l.sheet.gripper, mm(0.0));
    assert_eq!(l.sheet.grain, Grain::Long);
}

#[test]
fn the_work_style_follows_the_kind_and_the_press() {
    let job = empty_job();
    let perfector = press("press.offset-52x74-perfector");
    let plain = press("press.digital-32x45");
    assert!(perfector.perfector && !plain.perfector);
    for (kind, back, simplex) in [
        (LayoutKind::Signature, true, false),
        (LayoutKind::StepRepeat, true, false),
        (LayoutKind::CutStack, false, true),
        (LayoutKind::NUpSequential, false, true),
        (LayoutKind::Gang, false, true),
        (LayoutKind::Tiling, false, true),
        (LayoutKind::Manual, false, true),
    ] {
        let none = layout(&defaults(kind, &job)).sheet.work_style;
        let mut d = defaults(kind, &job);
        d.press = Some(&plain);
        let with_plain = layout(&d).sheet.work_style;
        d.press = Some(&perfector);
        let with_perfector = layout(&d).sheet.work_style;
        if back {
            assert_eq!(none, WorkStyle::WorkAndBack, "{kind:?}");
            assert_eq!(with_plain, WorkStyle::WorkAndBack, "{kind:?}");
            assert_eq!(with_perfector, WorkStyle::Perfecting, "{kind:?}");
        }
        if simplex {
            assert_eq!(none, WorkStyle::Simplex, "{kind:?}");
            assert_eq!(with_plain, WorkStyle::Simplex, "{kind:?}");
            assert_eq!(with_perfector, WorkStyle::Simplex, "{kind:?}");
        }
    }
}

#[test]
fn every_layout_starts_without_marks_overrides_guides_and_with_neutral_settings() {
    let job = empty_job();
    for kind in LayoutKind::ALL {
        let l = layout(&defaults(kind, &job));
        assert!(l.assignment.rules.is_empty(), "{kind:?}");
        assert!(l.marks.is_empty() && l.overrides.is_empty() && l.guides.is_empty());
        assert_eq!(l.gutters.between_columns, mm(0.0));
        assert_eq!(l.gutters.between_rows, mm(0.0));
        assert_eq!(l.creep.method, CreepMethod::Off);
        assert_eq!(
            l.creep.amount,
            CreepAmount::FromPaper {
                factor: 1.0,
                model: CreepModel::Linear
            }
        );
        assert_eq!(l.alignment, Default::default());
        assert!(!l.variable_data);
    }
}

#[test]
fn the_slot_size_comes_from_the_product_then_the_trim_then_85_by_55() {
    let slot = |l: &Layout| match &l.generator {
        Generator::StepRepeat { slot_size, .. } => *slot_size,
        other => panic!("{other:?}"),
    };
    let fixed = SizeSpec::Fixed {
        size: Size::new(mm(148.0), mm(210.0)),
    };
    let trim = Some(Size::new(mm(100.0), mm(100.0)));

    // A fixed finished size wins over the trim.
    let (job, part_id) = job_with_part(4, fixed, Binding::None);
    let mut d = defaults(LayoutKind::StepRepeat, &job);
    d.part = Some(part_id);
    d.trim = trim;
    assert_eq!(slot(&layout(&d)), Size::new(mm(148.0), mm(210.0)));

    // Without a fixed size the trim is used, and without a trim 85 x 55 mm.
    let (job, part_id) = job_with_part(4, SizeSpec::FromPages, Binding::None);
    let mut d = defaults(LayoutKind::StepRepeat, &job);
    d.part = Some(part_id);
    d.trim = trim;
    assert_eq!(slot(&layout(&d)), Size::new(mm(100.0), mm(100.0)));
    d.trim = None;
    assert_eq!(slot(&layout(&d)), Size::new(mm(85.0), mm(55.0)));

    // Without a part the first product answers.
    let (job, _) = job_with_part(4, fixed, Binding::None);
    assert_eq!(
        slot(&layout(&defaults(LayoutKind::StepRepeat, &job))),
        Size::new(mm(148.0), mm(210.0))
    );
}

#[test]
fn the_grid_fills_a_fixed_sheet_and_is_two_by_two_otherwise() {
    let grid = |l: &Layout| match &l.generator {
        Generator::CutStack { rows, cols, .. } | Generator::NUpSequential { rows, cols, .. } => {
            (*rows, *cols)
        }
        other => panic!("{other:?}"),
    };
    let job = empty_job();
    // No press: the sheet is from the layout, so 2 x 2.
    assert_eq!(grid(&layout(&defaults(LayoutKind::CutStack, &job))), (2, 2));
    assert_eq!(
        grid(&layout(&defaults(LayoutKind::NUpSequential, &job))),
        (2, 2)
    );

    // 320 x 450 mm sheet, 85 x 55 mm slots: floor(310 / 91) = 3 columns, floor(440 / 61) = 7 rows.
    let p = press("press.digital-32x45");
    assert_eq!(
        (p.max_sheet.w.convert(spork_geom::Unit::Mm).value().round() as i64),
        320
    );
    let mut d = defaults(LayoutKind::CutStack, &job);
    d.press = Some(&p);
    assert_eq!(grid(&layout(&d)), (7, 3));
    d.kind = LayoutKind::NUpSequential;
    assert_eq!(grid(&layout(&d)), (7, 3));

    // A slot larger than the sheet still gets one row and one column.
    d.trim = Some(Size::new(mm(900.0), mm(900.0)));
    assert_eq!(grid(&layout(&d)), (1, 1));
}

#[test]
fn a_signature_layout_picks_the_scheme_by_page_count_and_the_collecting_by_the_binding() {
    let scheme = |l: &Layout| match &l.generator {
        Generator::Signature {
            scheme, collect, ..
        } => (scheme.to_string(), *collect),
        other => panic!("{other:?}"),
    };
    for (pages, expected) in [
        (2, "fold.single-4"),
        (7, "fold.single-4"),
        (8, "fold.cross-8"),
        (15, "fold.cross-8"),
        (16, "fold.cross-16"),
        (64, "fold.cross-16"),
    ] {
        let (job, part_id) = job_with_part(pages, SizeSpec::FromPages, Binding::None);
        let mut d = defaults(LayoutKind::Signature, &job);
        d.part = Some(part_id);
        assert_eq!(scheme(&layout(&d)).0, expected, "{pages} pages");
    }
    let (job, part_id) = job_with_part(
        16,
        SizeSpec::FromPages,
        Binding::SaddleStitch { lip: mm(0.0) },
    );
    let mut d = defaults(LayoutKind::Signature, &job);
    d.part = Some(part_id);
    assert_eq!(scheme(&layout(&d)).1, Collect::Inserting);
    let (job, part_id) = job_with_part(
        16,
        SizeSpec::FromPages,
        Binding::PerfectBound { milling: mm(3.0) },
    );
    d.job = &job;
    d.part = Some(part_id);
    assert_eq!(scheme(&layout(&d)).1, Collect::Gathering);
    // Without a part: the scheme for no pages.
    let empty = empty_job();
    assert_eq!(
        scheme(&layout(&defaults(LayoutKind::Signature, &empty))).0,
        "fold.single-4"
    );
}

#[test]
fn a_signature_layout_of_a_folded_product_takes_its_fold_and_repeats_the_open_flyer() {
    // Six single panels of a zigzag flyer: the scheme is the product's own, not one of the
    // page count, and the open flyer is the block.
    for (fold, pages) in [
        ("fold.single-4", 4),
        ("fold.zigzag-6", 6),
        ("fold.gate-8", 8),
    ] {
        let (mut job, part_id) = job_with_part(pages, SizeSpec::FromPages, Binding::None);
        job.products[0].kind = ProductKind::Folded {
            fold: AssetId::new(fold).unwrap(),
        };
        let mut d = defaults(LayoutKind::Signature, &job);
        d.part = Some(part_id);
        let Generator::Signature {
            scheme,
            block_content,
            collect,
            ..
        } = layout(&d).generator
        else {
            panic!("a signature");
        };
        assert_eq!(scheme.to_string(), fold, "{pages} pages");
        assert_eq!(block_content, BlockContent::Repeat);
        assert_eq!(collect, Collect::Gathering);
    }
}

#[test]
fn the_generators_start_with_the_values_of_the_table() {
    let job = empty_job();
    let g = |kind| layout(&defaults(kind, &job)).generator;

    let Generator::Signature {
        n_up,
        block_content,
        sheets_per_section,
        signature_plan,
        blanks,
        cell,
        ..
    } = g(LayoutKind::Signature)
    else {
        panic!("signature");
    };
    assert_eq!((n_up.cols, n_up.rows), (1, 1));
    assert_eq!(block_content, BlockContent::Successive);
    assert_eq!(sheets_per_section, Count::Auto);
    assert!(matches!(signature_plan, SignaturePlan::Auto { .. }));
    assert_eq!(blanks, BlankPlacement::End);
    for length in [
        cell.trim_head,
        cell.trim_foot,
        cell.trim_face,
        cell.spine,
        cell.milling,
        cell.lip,
        cell.cut_gutter_h,
        cell.cut_gutter_v,
    ] {
        assert_eq!(length, mm(0.0));
    }
    assert_eq!(cell.lip_side, Side::Front);
    assert_eq!(
        cell.bleed.source,
        BleedSource::Fixed {
            insets: Insets::uniform(mm(3.0))
        }
    );
    assert_eq!(cell.bleed.max, None);
    assert_eq!(cell.orientation_policy, OrientationPolicy::Auto);

    let Generator::StepRepeat {
        rows,
        cols,
        slot_size,
        rotation,
        spacing,
        row_heights,
        col_widths,
        front,
        back,
        fill_last_sheet,
    } = g(LayoutKind::StepRepeat)
    else {
        panic!("step_repeat");
    };
    assert_eq!((rows, cols), (Count::Auto, Count::Auto));
    assert_eq!(slot_size, Size::new(mm(85.0), mm(55.0)));
    assert_eq!(rotation, SlotRotation::AutoBest);
    assert_eq!(
        spacing,
        Spacing::Gutters {
            h: mm(6.0),
            v: mm(6.0)
        }
    );
    assert_eq!((row_heights, col_widths), (None, None));
    assert_eq!(front, Pattern::SamePage);
    assert_eq!(back, BackPattern::DuplexPairs);
    assert_eq!(fill_last_sheet, FillLastSheet::Blank);

    let Generator::CutStack {
        stack_order,
        max_stack,
        blank_slots,
        duplex,
        copies,
        items_per_slot,
        sequential_lanes,
        lane_axis,
        ..
    } = g(LayoutKind::CutStack)
    else {
        panic!("cut_stack");
    };
    assert_eq!(stack_order, StackOrder::RowMajor);
    assert_eq!(max_stack, None);
    assert_eq!(blank_slots, BlankSlots::AtEnd);
    assert!(!duplex);
    assert_eq!((copies, items_per_slot, sequential_lanes), (1, 1, 0));
    assert_eq!(lane_axis, Axis::Rows);

    let Generator::NUpSequential {
        order,
        copies_per_page,
        fill_last_sheet,
        duplex_mode,
        ..
    } = g(LayoutKind::NUpSequential)
    else {
        panic!("n_up_sequential");
    };
    assert_eq!(order, NUpOrder::ZRow);
    assert_eq!(copies_per_page, 1);
    assert_eq!(fill_last_sheet, FillLastSheet::Blank);
    assert_eq!(duplex_mode, DuplexMode::Off);

    let Generator::Gang {
        items,
        strategy,
        guillotine_only,
        blocks,
        spacing,
        max_forms,
        form_cost,
    } = g(LayoutKind::Gang)
    else {
        panic!("gang");
    };
    assert!(items.is_empty());
    assert_eq!(strategy, GangStrategy::MinSheets);
    assert!(guillotine_only && blocks);
    assert_eq!(spacing, mm(0.0));
    assert_eq!(max_forms, None);
    assert!(form_cost.abs() < f64::EPSILON);

    let Generator::Tiling {
        overlap,
        glue_edge,
        tile_order,
        tile_size,
        labels,
        align_marks,
    } = g(LayoutKind::Tiling)
    else {
        panic!("tiling");
    };
    assert_eq!(overlap, mm(10.0));
    assert_eq!(glue_edge, None);
    assert_eq!(tile_order, Axis::Rows);
    assert_eq!(tile_size, TileSize::Equal);
    assert!(labels && align_marks);

    assert_eq!(
        g(LayoutKind::Manual),
        Generator::Manual { slots: Vec::new() }
    );
}

#[test]
fn defaults_are_the_same_every_time_and_survive_a_round_trip() {
    let (job, part_id) = job_with_part(16, SizeSpec::FromPages, Binding::None);
    let p = press("press.offset-52x74-perfector");
    let pa = paper("paper.coated-135");
    for kind in LayoutKind::ALL {
        let mut d = defaults(kind, &job);
        d.part = Some(part_id);
        d.press = Some(&p);
        d.paper = Some(&pa);
        let a = layout(&d);
        assert_eq!(a, layout(&d), "{kind:?}");
        let json = serde_json::to_string(&a).unwrap();
        let back: Layout = serde_json::from_str(&json).unwrap();
        assert_eq!(a, back, "{kind:?}");
    }
}

#[test]
fn parts_start_empty_with_the_cover_of_their_kind() {
    let pid = PartId(id(7));
    let cover = part(PartKind::Cover, pid, "Umschlag");
    assert_eq!(cover.name, "Umschlag");
    assert_eq!(cover.kind, PartKind::Cover);
    assert_eq!(
        cover.cover,
        Some(CoverSpec {
            source: CoverSource::SinglePages,
            flaps: None
        })
    );
    let jacket = part(PartKind::Jacket, pid, "Schutzumschlag");
    assert_eq!(
        jacket.cover,
        Some(CoverSpec {
            source: CoverSource::SinglePages,
            flaps: Some(Flaps {
                front: mm(80.0),
                back: mm(80.0)
            })
        })
    );
    for kind in [
        PartKind::Body,
        PartKind::Insert,
        PartKind::Flat,
        PartKind::Custom,
    ] {
        assert_eq!(part(kind, pid, "x").cover, None, "{kind:?}");
    }
    for kind in [
        PartKind::Cover,
        PartKind::Body,
        PartKind::Insert,
        PartKind::Jacket,
        PartKind::Flat,
        PartKind::Custom,
    ] {
        let p = part(kind, pid, "x");
        assert!(p.pages.is_empty());
        assert_eq!((p.paper.clone(), p.colors), (None, None));
        assert_eq!(p.id, pid);
    }
}

#[test]
fn a_product_without_one_takes_the_job_name_and_is_flat_or_saddle_stitched() {
    let mut job = empty_job();
    job.meta.name = "Frühjahr".to_owned();
    let pid = ProductId(id(9));
    let flat = product(PartKind::Flat, pid, &job);
    assert_eq!(flat.name, "Frühjahr");
    assert_eq!(flat.kind, ProductKind::Flat);
    assert_eq!(flat.binding, Binding::None);
    assert!(flat.parts.is_empty());
    for kind in [
        PartKind::Cover,
        PartKind::Body,
        PartKind::Insert,
        PartKind::Jacket,
        PartKind::Custom,
    ] {
        let bound = product(kind, pid, &job);
        assert_eq!(bound.kind, ProductKind::Bound, "{kind:?}");
        assert_eq!(bound.binding, Binding::SaddleStitch { lip: mm(0.0) });
        assert_eq!(bound.id, pid);
    }
}
