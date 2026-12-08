// SPDX-License-Identifier: GPL-3.0-or-later

//! Gang runs (plan 5.9, spec `engine-geometrie` 7h): patterns, runs per form, overrun, the
//! form limit, guillotine-only and block patterns and the items that cannot take part.

mod common;

use common::*;
use spork_geom::{Length, Point, Rect, Side};
use spork_model::imposed::GangPlan;
use spork_model::layout::{
    GangItem, GangStrategy, Generator, SheetSizeSpec, SlotKey, SlotOverride, WorkStyle,
};
use spork_model::{GangItemId, ImposedJob, IssueCode, PageId};

/// One gang item.
struct It {
    size: (f64, f64),
    pages: usize,
    quantity: u64,
    priority: u32,
    turnable: bool,
}

fn it(size: (f64, f64), quantity: u64) -> It {
    It {
        size,
        pages: 1,
        quantity,
        priority: 0,
        turnable: true,
    }
}

/// Gang settings.
struct Gang {
    strategy: GangStrategy,
    guillotine_only: bool,
    blocks: bool,
    spacing_mm: f64,
    max_forms: Option<u32>,
    form_cost: f64,
}

impl Default for Gang {
    fn default() -> Self {
        Self {
            strategy: GangStrategy::MinSheets,
            guillotine_only: false,
            blocks: false,
            spacing_mm: 0.0,
            max_forms: None,
            form_cost: 0.0,
        }
    }
}

/// A job whose only layout gangs `items` on a sheet of `sheet_mm`.
fn job(items: &[It], gang: &Gang, sheet_mm: (f64, f64), style: WorkStyle, bleed: f64) -> TestJob {
    let mut t = TestJob::new(0, (10.0, 10.0), 0.0);
    let mut gang_items = Vec::new();
    let mut parts = Vec::new();
    for (n, item) in items.iter().enumerate() {
        let (product, part) = t.add_product(n as u128, item.size, bleed, item.pages);
        parts.push(part);
        gang_items.push(GangItem {
            id: GangItemId(id(4_000 + n as u128)),
            product,
            quantity: item.quantity,
            allow_rotation: item.turnable,
            priority: item.priority,
        });
    }
    let generator = Generator::Gang {
        items: gang_items,
        strategy: gang.strategy,
        guillotine_only: gang.guillotine_only,
        blocks: gang.blocks,
        spacing: Length::mm(gang.spacing_mm),
        max_forms: gang.max_forms,
        form_cost: gang.form_cost,
    };
    let mut t = t.layout(generator, sheet_mm, style);
    t.last_layout().parts = parts;
    t
}

fn plan_of(out: &ImposedJob) -> &GangPlan {
    assert_eq!(out.gang_plans.len(), 1, "{:?}", out.issues);
    &out.gang_plans[0]
}

fn sheets(out: &ImposedJob) -> u64 {
    out.sheets.iter().map(|s| s.copies).sum()
}

/// Every item that takes part is printed at least as often as needed; the sheets meet the
/// geometry checks and the cut plans replay.
fn assert_sound(out: &ImposedJob) {
    for code in [
        IssueCode::SlotOverlap,
        IssueCode::SlotOutsideSheet,
        IssueCode::SlotOutsidePrintable,
        IssueCode::SheetTooSmall,
    ] {
        assert!(
            out.issues.iter().all(|i| i.code != code),
            "{code:?}: {:?}",
            out.issues
        );
    }
    assert_cut_plans(out);
    let plan = plan_of(out);
    for o in &plan.items {
        assert!(o.produced == 0 || o.produced >= o.quantity, "{o:?}");
    }
    assert!(sheets(out) >= plan.lp_sheets);
}

/// The first page of item `n`: the products' pages follow one another.
fn first_page(items: &[It], n: usize) -> PageId {
    page_id(items[..n].iter().map(|i| i.pages).sum())
}

/// Pieces of item `n` on the work side of a sheet: placements showing its first page.
fn pieces_of(out: &ImposedJob, items: &[It], sheet: usize, n: usize) -> usize {
    let first = first_page(items, n);
    out.sheets[sheet]
        .front
        .placements
        .iter()
        .filter(|p| p.logical_page == Some(first))
        .count()
}

fn impose(items: &[It], gang: &Gang, sheet_mm: (f64, f64), style: WorkStyle) -> ImposedJob {
    job(items, gang, sheet_mm, style, 0.0).impose()
}

#[test]
fn two_cards_of_one_size_share_one_form() {
    let items = [it((85.0, 55.0), 1000), it((85.0, 55.0), 1000)];
    // Without form costs the plan reaches the bound of its patterns: with an odd number of
    // pieces a sheet, a second form evens the counts out.
    let free = impose(&items, &Gang::default(), (320.0, 450.0), WorkStyle::Simplex);
    assert_sound(&free);
    assert_eq!(sheets(&free), plan_of(&free).lp_sheets);
    // A form that costs ten sheets is not worth the three it saves.
    let gang = Gang {
        form_cost: 10.0,
        ..Gang::default()
    };
    let out = impose(&items, &gang, (320.0, 450.0), WorkStyle::Simplex);
    assert_sound(&out);
    assert_eq!(out.sheets.len(), 1, "one form");
    let (a, b) = (pieces_of(&out, &items, 0, 0), pieces_of(&out, &items, 0, 1));
    assert!(a.abs_diff(b) <= 1, "{a} and {b}");
    assert_eq!(out.sheets[0].copies, 1000_u64.div_ceil(a.min(b) as u64));
    assert!(sheets(&out) <= sheets(&free) + 10);
}

#[test]
fn quantities_steer_the_mix() {
    let items = [it((100.0, 100.0), 3000), it((100.0, 100.0), 1000)];
    let out = impose(&items, &Gang::default(), (400.0, 200.0), WorkStyle::Simplex);
    assert_sound(&out);
    assert_eq!(out.sheets.len(), 1);
    assert_eq!(
        (pieces_of(&out, &items, 0, 0), pieces_of(&out, &items, 0, 1)),
        (6, 2)
    );
    assert_eq!(out.sheets[0].copies, 500);
    assert_eq!(out.sheets[0].yield_per_sheet, 8);
    let plan = plan_of(&out);
    let produced: Vec<u64> = plan.items.iter().map(|o| o.produced).collect();
    assert_eq!(produced, [3000, 1000]);
    assert_eq!(plan.lp_sheets, 500);
}

#[test]
fn a_two_sided_item_backs_its_front() {
    let mut card = it((85.0, 55.0), 500);
    card.pages = 2;
    let items = [card, it((85.0, 55.0), 500)];
    let out = impose(
        &items,
        &Gang::default(),
        (320.0, 225.0),
        WorkStyle::WorkAndBack,
    );
    assert_sound(&out);
    let back = out.sheets[0].back.as_ref().expect("a back side");
    let paper = out.sheets[0].paper_rect;
    let (front_page, back_page) = (page_id(0), page_id(1));
    let mut found = 0;
    for f in out.sheets[0]
        .front
        .placements
        .iter()
        .filter(|p| p.logical_page == Some(front_page))
    {
        // Work and back turns over the vertical axis.
        let behind = back
            .placements
            .iter()
            .find(|b| {
                approx(b.trim_rect.x0, paper.x1 - f.trim_rect.x1)
                    && approx(b.trim_rect.y0, f.trim_rect.y0)
            })
            .expect("a backing slot");
        assert_eq!(behind.logical_page, Some(back_page));
        found += 1;
    }
    assert!(found > 0);
}

#[test]
fn items_that_cannot_take_part_are_reported() {
    let mut three = it((85.0, 55.0), 100);
    three.pages = 3;
    let items = [
        it((85.0, 55.0), 1000),
        it((500.0, 100.0), 100),
        three,
        it((100.0, 100.0), 0),
    ];
    let mut t = job(
        &items,
        &Gang::default(),
        (320.0, 450.0),
        WorkStyle::Simplex,
        0.0,
    );
    // A second item with the product of the first.
    if let Generator::Gang { items, .. } = &mut t.last_layout().generator {
        let mut again = items[0];
        again.id = GangItemId(id(4_100));
        items.push(again);
    }
    let out = t.impose();
    let causes: Vec<(String, String)> = out
        .issues
        .iter()
        .filter(|i| i.code == IssueCode::GangItemLeftOut)
        .map(|i| (i.args["product"].clone(), i.args["cause"].clone()))
        .collect();
    assert_eq!(
        causes,
        [
            ("Produkt 1".to_owned(), "size".to_owned()),
            ("Produkt 2".to_owned(), "pages".to_owned()),
            ("Produkt 0".to_owned(), "duplicate".to_owned()),
        ]
    );
    let produced: Vec<u64> = plan_of(&out).items.iter().map(|o| o.produced).collect();
    assert!(produced[0] >= 1000);
    assert_eq!(&produced[1..], [0, 0, 0, 0]);
}

#[test]
fn the_form_limit_leaves_out_the_lowest_priority() {
    // Two of these never share a sheet, upright or turned.
    let mut high = it((250.0, 300.0), 100);
    high.priority = 2;
    let low = it((250.0, 300.0), 100);
    let gang = Gang {
        max_forms: Some(1),
        ..Gang::default()
    };
    let out = impose(&[low, high], &gang, (320.0, 450.0), WorkStyle::Simplex);
    assert_sound(&out);
    assert_eq!(out.sheets.len(), 1);
    let left: Vec<&str> = out
        .issues
        .iter()
        .filter(|i| i.code == IssueCode::GangItemLeftOut)
        .map(|i| i.args["product"].as_str())
        .collect();
    assert_eq!(left, ["Produkt 0"]);
    let produced: Vec<u64> = plan_of(&out).items.iter().map(|o| o.produced).collect();
    assert_eq!(produced, [0, 100]);
    // Of equal priorities the last item goes.
    let same = [it((250.0, 300.0), 100), it((250.0, 300.0), 100)];
    let out = impose(&same, &gang, (320.0, 450.0), WorkStyle::Simplex);
    let left: Vec<&str> = out
        .issues
        .iter()
        .filter(|i| i.code == IssueCode::GangItemLeftOut)
        .map(|i| i.args["product"].as_str())
        .collect();
    assert_eq!(left, ["Produkt 1"]);
}

#[test]
fn the_form_limit_merges_forms() {
    let items = [
        it((90.0, 50.0), 5000),
        it((148.0, 105.0), 300),
        it((99.0, 210.0), 700),
        it((55.0, 55.0), 2500),
    ];
    let free = impose(&items, &Gang::default(), (320.0, 450.0), WorkStyle::Simplex);
    assert_sound(&free);
    let gang = Gang {
        max_forms: Some(1),
        ..Gang::default()
    };
    let one = impose(&items, &gang, (320.0, 450.0), WorkStyle::Simplex);
    assert_sound(&one);
    assert_eq!(one.sheets.len(), 1);
    assert!(
        one.issues
            .iter()
            .all(|i| i.code != IssueCode::GangItemLeftOut)
    );
    // One form costs sheets.
    assert!(sheets(&one) >= sheets(&free));
}

#[test]
fn form_costs_save_forms() {
    let items = [
        it((100.0, 100.0), 20_000),
        it((100.0, 100.0), 300),
        it((50.0, 100.0), 900),
    ];
    let cheap = impose(&items, &Gang::default(), (400.0, 300.0), WorkStyle::Simplex);
    assert_sound(&cheap);
    let gang = Gang {
        form_cost: 10_000.0,
        ..Gang::default()
    };
    let dear = impose(&items, &gang, (400.0, 300.0), WorkStyle::Simplex);
    assert_sound(&dear);
    assert_eq!(dear.sheets.len(), 1);
    assert!(cheap.sheets.len() >= dear.sheets.len());
    assert!(sheets(&cheap) <= sheets(&dear));
}

#[test]
fn guillotine_only_patterns_can_be_cut() {
    let items = [
        it((90.0, 50.0), 2000),
        it((148.0, 105.0), 400),
        it((99.0, 210.0), 600),
        it((60.0, 60.0), 1500),
        it((210.0, 74.0), 500),
    ];
    let gang = Gang {
        guillotine_only: true,
        spacing_mm: 2.0,
        ..Gang::default()
    };
    let out = impose(&items, &gang, (320.0, 450.0), WorkStyle::Simplex);
    assert_sound(&out);
    assert!(
        out.issues
            .iter()
            .all(|i| i.code != IssueCode::NotGuillotineCuttable)
    );
    assert_eq!(
        out.cut_plans.iter().map(|p| p.sheets.len()).sum::<usize>(),
        out.sheets.len()
    );
}

#[test]
fn spacing_keeps_pieces_apart() {
    let items = [it((85.0, 55.0), 500), it((85.0, 55.0), 500)];
    let gang = Gang {
        spacing_mm: 4.0,
        ..Gang::default()
    };
    let out = impose(&items, &gang, (320.0, 450.0), WorkStyle::Simplex);
    assert_sound(&out);
    let trims: Vec<_> = out.sheets[0]
        .front
        .placements
        .iter()
        .map(|p| p.trim_rect)
        .collect();
    for (n, a) in trims.iter().enumerate() {
        for b in &trims[n + 1..] {
            let dx = (b.x0 - a.x1).max(a.x0 - b.x1);
            let dy = (b.y0 - a.y1).max(a.y0 - b.y1);
            assert!(dx.max(dy) >= 4.0 * MM - 1e-6, "{a:?} {b:?}");
        }
    }
}

#[test]
fn an_upright_item_is_never_turned() {
    let mut tall = it((99.0, 210.0), 600);
    tall.turnable = false;
    let items = [tall, it((90.0, 50.0), 2000)];
    let out = impose(&items, &Gang::default(), (450.0, 320.0), WorkStyle::Simplex);
    assert_sound(&out);
    for sheet in &out.sheets {
        for p in sheet
            .front
            .placements
            .iter()
            .filter(|p| p.logical_page == Some(first_page(&items, 0)))
        {
            assert!(approx(p.trim_rect.width(), 99.0 * MM), "{:?}", p.trim_rect);
        }
    }
}

fn hidden(index: u32) -> SlotOverride {
    SlotOverride {
        slot: SlotKey {
            side: Side::Front,
            index,
        },
        offset: Point::new(Length::ZERO, Length::ZERO),
        rotation: None,
        hidden: true,
    }
}

/// The plan counts on every slot of a form; a hidden slot takes its pieces off every sheet.
/// The run grows until the quantity is reached again, and an item whose pieces are all
/// hidden is missing from the gang run.
#[test]
fn hidden_slots_raise_the_run() {
    let items = [it((100.0, 100.0), 400)];
    let mut t = job(
        &items,
        &Gang::default(),
        (200.0, 200.0),
        WorkStyle::Simplex,
        0.0,
    );
    let out = t.impose();
    assert_sound(&out);
    assert_eq!(out.sheets.len(), 1);
    assert_eq!(
        (out.sheets[0].yield_per_sheet, out.sheets[0].copies),
        (4, 100)
    );

    t.last_layout().overrides.push(hidden(0));
    let out = t.impose();
    assert_sound(&out);
    // Three pieces a sheet: 134 sheets give 402.
    assert_eq!(
        (out.sheets[0].yield_per_sheet, out.sheets[0].copies),
        (3, 134)
    );
    assert_eq!(out.sheets[0].run_length, 134);
    assert_eq!(plan_of(&out).items[0].produced, 402);
    assert!(
        out.issues
            .iter()
            .all(|i| i.code != IssueCode::GangItemLeftOut)
    );

    for index in 1..4 {
        t.last_layout().overrides.push(hidden(index));
    }
    let out = t.impose();
    assert_eq!(plan_of(&out).items[0].produced, 0);
    let left: Vec<(&str, &str)> = out
        .issues
        .iter()
        .filter(|i| i.code == IssueCode::GangItemLeftOut)
        .map(|i| (i.args["product"].as_str(), i.args["cause"].as_str()))
        .collect();
    assert_eq!(left, [("Produkt 0", "hidden")]);
}

/// A hidden slot on several forms: every item keeps its quantity, and only the runs of forms
/// that carry a short item grow.
#[test]
fn hidden_slots_on_several_forms_keep_every_quantity() {
    let items = [it((90.0, 50.0), 5000), it((148.0, 105.0), 300)];
    let mut t = job(
        &items,
        &Gang::default(),
        (320.0, 450.0),
        WorkStyle::Simplex,
        0.0,
    );
    let before = t.impose();
    assert_sound(&before);
    assert!(before.sheets.len() >= 2, "{}", before.sheets.len());
    t.last_layout().overrides.push(hidden(0));
    let after = t.impose();
    assert_sound(&after);
    for (o, b) in plan_of(&after).items.iter().zip(&plan_of(&before).items) {
        assert!(o.produced >= o.quantity, "{o:?} before {b:?}");
    }
    // Only sheets with a short item grow, by no more than needed.
    let grown: Vec<usize> = (0..after.sheets.len())
        .filter(|&i| after.sheets[i].copies != before.sheets[i].copies)
        .collect();
    assert!(grown.len() <= items.len(), "{grown:?}");
    for &i in &grown {
        assert!(after.sheets[i].copies > before.sheets[i].copies);
    }
}

#[test]
fn a_gang_needs_a_fixed_sheet() {
    let mut t = job(
        &[it((85.0, 55.0), 100)],
        &Gang::default(),
        (320.0, 450.0),
        WorkStyle::Simplex,
        0.0,
    );
    t.last_layout().sheet.sheet_size = SheetSizeSpec::FromLayout {
        margins: spork_geom::Insets::uniform(Length::ZERO),
    };
    let out = t.impose();
    assert!(out.sheets.is_empty());
    assert!(
        out.issues.iter().any(|i| i.code == IssueCode::InvalidValue
            && i.args.get("field").map(String::as_str) == Some("sheet.size")),
        "{:?}",
        out.issues
    );
}

#[test]
fn bleed_widens_the_room_a_piece_takes() {
    // 100 × 100 with 3 mm bleed takes 106 × 106: three fit across 320 mm, not more.
    let out = job(
        &[it((100.0, 100.0), 9)],
        &Gang::default(),
        (320.0, 106.0),
        WorkStyle::Simplex,
        3.0,
    )
    .impose();
    assert_sound(&out);
    assert_eq!(out.sheets[0].front.placements.len(), 3);
    assert_eq!(out.sheets[0].copies, 3);
}

#[test]
fn thirty_items_are_planned_soundly() {
    let items = thirty();
    let out = impose(&items, &Gang::default(), (450.0, 640.0), WorkStyle::Simplex);
    assert_sound(&out);
    let plan = plan_of(&out);
    assert!(plan.items.iter().all(|o| o.produced >= o.quantity));
    // Close to the bound of the patterns found.
    assert!(
        sheets(&out) as f64 <= plan.lp_sheets as f64 * 1.1 + 30.0,
        "{} vs {}",
        sheets(&out),
        plan.lp_sheets
    );
}

/// Thirty items of common sizes and quantities, deterministic.
fn thirty() -> Vec<It> {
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
    (0..30)
        .map(|k| {
            let size = sizes[k % sizes.len()];
            let quantity = 250 * (1 + (k as u64 * 7) % 13);
            it(size, quantity)
        })
        .collect()
}

#[test]
fn a_doubled_form_prints_each_piece_twice_a_sheet() {
    // The work half holds four cards, the turned or tumbled half four more: 8 a sheet.
    let mut card = it((100.0, 100.0), 1600);
    card.pages = 2;
    let items = [card];
    for (style, sheet) in [
        (WorkStyle::WorkAndTurn, (400.0, 200.0)),
        (WorkStyle::WorkAndTumble, (200.0, 400.0)),
    ] {
        let out = impose(&items, &Gang::default(), sheet, style);
        assert_sound(&out);
        assert_eq!(out.sheets.len(), 1, "{style:?}");
        assert_eq!(out.sheets[0].yield_per_sheet, 8, "{style:?}");
        assert_eq!(out.sheets[0].copies, 200, "{style:?}");
        let plan = plan_of(&out);
        assert_eq!(plan.items[0].produced, 1600, "{style:?}");
        assert_eq!(plan.lp_sheets, 200, "{style:?}");
    }
}

#[test]
fn an_item_that_fits_only_turned_takes_part_turned() {
    let wide = it((340.0, 100.0), 300);
    let out = impose(
        &[wide],
        &Gang::default(),
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    assert_sound(&out);
    let p = &out.sheets[0].front.placements[0];
    assert!(approx(p.trim_rect.width(), 100.0 * MM), "{:?}", p.trim_rect);
    assert!(plan_of(&out).items[0].produced >= 300);
    let mut upright = it((340.0, 100.0), 300);
    upright.turnable = false;
    let out = impose(
        &[upright],
        &Gang::default(),
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    let causes: Vec<&str> = out
        .issues
        .iter()
        .filter(|i| i.code == IssueCode::GangItemLeftOut)
        .map(|i| i.args["cause"].as_str())
        .collect();
    assert_eq!(causes, ["size"]);
}

/// What tells pieces apart at the guillotine: page and trimmed size.
type Kind = (Option<PageId>, i64, i64);

/// The groups of `pieces` that through cuts along x (`along_x`) or y separate, from low to
/// high; touching pieces fall apart.
fn apart(pieces: &[(Rect, Kind)], along_x: bool) -> Vec<Vec<(Rect, Kind)>> {
    let span = |r: &Rect| if along_x { (r.x0, r.x1) } else { (r.y0, r.y1) };
    let mut sorted = pieces.to_vec();
    sorted.sort_by(|a, b| span(&a.0).0.total_cmp(&span(&b.0).0));
    let mut out: Vec<(f64, Vec<(Rect, Kind)>)> = Vec::new();
    for p in sorted {
        let (lo, hi) = span(&p.0);
        match out.last_mut() {
            Some((end, group)) if lo < *end - 1e-6 => {
                *end = end.max(hi);
                group.push(p);
            }
            _ => out.push((hi, vec![p])),
        }
    }
    out.into_iter().map(|(_, g)| g).collect()
}

/// Whether the pieces come apart in three stages, checked without the engine: through cuts
/// split them into strips, cuts across each strip into rows, cuts across each row into single
/// pieces. Each row holds one kind of piece; neighbouring rows of one kind in a strip share
/// their columns, so they form a block.
fn three_stages(pieces: &[(Rect, Kind)]) -> bool {
    [true, false].into_iter().any(|along_x| {
        apart(pieces, along_x).iter().all(|strip| {
            let rows = apart(strip, !along_x);
            let columns = |row: &[(Rect, Kind)]| -> Vec<i64> {
                let mut c: Vec<i64> = row
                    .iter()
                    .map(|(r, _)| ((if along_x { r.x0 } else { r.y0 }) * 1000.0).round() as i64)
                    .collect();
                c.sort_unstable();
                c
            };
            rows.iter().all(|row| {
                apart(row, along_x).iter().all(|g| g.len() == 1)
                    && row.iter().all(|(_, k)| *k == row[0].1)
            }) && rows
                .windows(2)
                .all(|w| w[0][0].1 != w[1][0].1 || columns(&w[0]) == columns(&w[1]))
        })
    })
}

/// A piece with its kind.
fn kind_of(r: Rect, page: Option<PageId>) -> (Rect, Kind) {
    let size = |v: f64| (v * 1000.0).round() as i64;
    (r, (page, size(r.width()), size(r.height())))
}

/// The pieces of the work side of a sheet with their kind.
fn kinds(out: &ImposedJob, sheet: usize) -> Vec<(Rect, Kind)> {
    out.sheets[sheet]
        .front
        .placements
        .iter()
        .map(|p| kind_of(p.trim_rect, p.logical_page))
        .collect()
}

/// Gang jobs of mixed sizes, printed work and back: four products like the example set on
/// SRA3 with a form limit, five with 2 mm spacing, the thirty items, and three on a small sheet.
fn mixed() -> Vec<(Vec<It>, Gang, (f64, f64))> {
    let mut a5 = it((148.0, 210.0), 400);
    a5.pages = 2;
    let mut card = it((85.0, 55.0), 2500);
    card.priority = 2;
    let mut a6 = it((105.0, 148.0), 1000);
    a6.priority = 1;
    vec![
        (
            vec![card, a6, it((74.0, 105.0), 1500), a5],
            Gang {
                spacing_mm: 4.0,
                max_forms: Some(3),
                ..Gang::default()
            },
            (450.0, 320.0),
        ),
        (
            vec![
                it((90.0, 50.0), 2000),
                it((148.0, 105.0), 400),
                it((99.0, 210.0), 600),
                it((60.0, 60.0), 1500),
                it((210.0, 74.0), 500),
            ],
            Gang {
                spacing_mm: 2.0,
                ..Gang::default()
            },
            (320.0, 450.0),
        ),
        (thirty(), Gang::default(), (450.0, 640.0)),
        (
            vec![
                it((85.0, 55.0), 900),
                it((105.0, 74.0), 300),
                it((210.0, 99.0), 200),
            ],
            Gang {
                spacing_mm: 3.0,
                form_cost: 20.0,
                ..Gang::default()
            },
            (297.0, 210.0),
        ),
    ]
}

#[test]
fn block_patterns_come_apart_in_three_stages() {
    for (n, (items, gang, sheet)) in mixed().into_iter().enumerate() {
        let gang = Gang {
            blocks: true,
            ..gang
        };
        let out = job(&items, &gang, sheet, WorkStyle::WorkAndBack, 3.0).impose();
        assert_sound(&out);
        assert!(
            plan_of(&out).items.iter().all(|o| o.produced >= o.quantity),
            "job {n}"
        );
        for k in 0..out.sheets.len() {
            assert!(
                three_stages(&kinds(&out, k)),
                "job {n}, form {k}: {:?}",
                kinds(&out, k)
            );
        }
    }
}

#[test]
fn free_patterns_need_more_than_three_stages() {
    // Without blocks, even guillotine-only patterns mix the products: some forms do not come
    // apart in three stages. This keeps the check above from passing everything.
    let mut mixed_forms = 0;
    for (items, gang, sheet) in mixed() {
        let gang = Gang {
            guillotine_only: true,
            ..gang
        };
        let out = job(&items, &gang, sheet, WorkStyle::WorkAndBack, 3.0).impose();
        assert_sound(&out);
        mixed_forms += (0..out.sheets.len())
            .filter(|&k| !three_stages(&kinds(&out, k)))
            .count();
    }
    assert!(mixed_forms > 0);
}

#[test]
fn the_three_stage_check_finds_mixed_rows_ragged_blocks_and_pinwheels() {
    let r = |x0: f64, y0: f64, x1: f64, y1: f64| Rect::new(x0, y0, x1, y1);
    let all = |pieces: &[Rect], page: usize| {
        pieces
            .iter()
            .map(|&p| kind_of(p, Some(page_id(page))))
            .collect::<Vec<_>>()
    };
    // Two pieces side by side under a wide one, a tall one beside all three: the strips run
    // along x, the lower row needs a third stage.
    let row = [
        r(0.0, 0.0, 10.0, 10.0),
        r(10.0, 0.0, 20.0, 10.0),
        r(0.0, 10.0, 20.0, 20.0),
        r(20.0, 0.0, 30.0, 20.0),
    ];
    assert!(three_stages(&all(&row, 0)));
    let mut mixed = all(&row, 0);
    mixed[1] = kind_of(row[1], Some(page_id(1)));
    assert!(!three_stages(&mixed));
    // Two rows of two beside a tall piece: aligned they form a block, offset they do not.
    let tall = r(30.0, 0.0, 40.0, 20.0);
    let block = [
        r(0.0, 0.0, 10.0, 10.0),
        r(10.0, 0.0, 20.0, 10.0),
        r(0.0, 10.0, 10.0, 20.0),
        r(10.0, 10.0, 20.0, 20.0),
        tall,
    ];
    let aligned = all(&block, 0);
    assert!(three_stages(&aligned));
    let mut offset = aligned.clone();
    offset[2] = kind_of(r(5.0, 10.0, 15.0, 20.0), Some(page_id(0)));
    offset[3] = kind_of(r(15.0, 10.0, 25.0, 20.0), Some(page_id(0)));
    assert!(!three_stages(&offset));
    // A pinwheel does not come apart at all.
    let pinwheel = [
        r(0.0, 0.0, 20.0, 10.0),
        r(20.0, 0.0, 30.0, 20.0),
        r(10.0, 20.0, 30.0, 30.0),
        r(0.0, 10.0, 10.0, 30.0),
        r(10.0, 10.0, 20.0, 20.0),
    ];
    assert!(!three_stages(&all(&pinwheel, 0)));
}
