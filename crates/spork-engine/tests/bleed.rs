// SPDX-License-Identifier: GPL-3.0-or-later

//! Generated bleed (plan 5.12): mirrored or stretched strips for pages without enough bleed,
//! or the page enlarged until its own bleed covers the slot.

mod common;

use common::{MM, TestJob, trim_corners};
use spork_geom::{Insets, Length, Point, Rect, Side, Size, Transform};
use spork_model::imposed::Path;
use spork_model::job::{BleedChoice, BleedMode};
use spork_model::layout::{
    DuplexMode, FillLastSheet, Generator, NUpOrder, SlotKey, SlotOverride, WorkStyle,
};
use spork_model::{ImposedJob, IssueCode, Placement};

const A5: (f64, f64) = (148.0, 210.0);

/// Two A5 pages side by side, `gap_mm` apart, each asking for 3 mm of generated bleed.
fn job(bleed_mm: f64, mode: BleedMode, gap_mm: f64) -> ImposedJob {
    setup(bleed_mm, mode, gap_mm).impose()
}

fn setup(bleed_mm: f64, mode: BleedMode, gap_mm: f64) -> TestJob {
    let mut t = TestJob::new(2, A5, bleed_mm).layout(
        Generator::NUpSequential {
            rows: 1,
            cols: 2,
            slot_size: Size::new(Length::mm(A5.0), Length::mm(A5.1)),
            order: NUpOrder::ZRow,
            copies_per_page: 1,
            fill_last_sheet: FillLastSheet::Blank,
            duplex_mode: DuplexMode::Off,
        },
        (450.0, 320.0),
        WorkStyle::Simplex,
    );
    t.last_layout().gutters.between_columns = Length::mm(gap_mm);
    for page in &mut t.job.pages {
        page.adjust.bleed_source = BleedChoice::Generate {
            mode,
            width: Length::mm(3.0),
        };
    }
    t
}

fn bounds(clip: &Path) -> Rect {
    clip.bounds().expect("clip")
}

fn first(out: &ImposedJob) -> &Placement {
    &out.sheets[0].front.placements[0]
}

fn count(out: &ImposedJob, code: IssueCode) -> usize {
    out.issues.iter().filter(|i| i.code == code).count()
}

#[test]
fn mirrored_bleed_fills_pages_without_bleed() {
    for mode in [BleedMode::Mirror, BleedMode::Stretch] {
        let out = job(0.0, mode, 10.0);
        let p = first(&out);
        let generated = p.generated_bleed.expect("generated");
        assert_eq!(generated.mode, mode);
        assert!(insets_eq(generated.insets, Insets::uniform(3.0 * MM)));
        let clip = bounds(&p.clip);
        let t = p.trim_rect;
        assert!(clip.approx_eq(Rect::new(
            t.x0 - 3.0 * MM,
            t.y0 - 3.0 * MM,
            t.x1 + 3.0 * MM,
            t.y1 + 3.0 * MM
        )));
        // One finding per page, no missing bleed.
        assert_eq!(count(&out, IssueCode::BleedGenerated), 2);
        assert_eq!(count(&out, IssueCode::BleedMissing), 0);
    }
}

#[test]
fn a_freely_turned_empty_slot_turns_its_trim() {
    // One page on two slots: the second stays empty.
    let empty = |rotation: Option<spork_geom::Rotation>| {
        let mut t = setup(0.0, BleedMode::Mirror, 10.0);
        t.job.products[0].parts[0].pages.pop_back();
        t.last_layout().overrides.push(SlotOverride {
            slot: SlotKey {
                side: Side::Front,
                index: 1,
            },
            offset: Point::new(Length::ZERO, Length::ZERO),
            rotation,
            hidden: false,
        });
        let out = t.impose();
        let p = out.sheets[0].front.placements[1].clone();
        assert!(p.source.is_none());
        p
    };
    let (a, b) = (empty(None), empty(Some(spork_geom::Rotation::Free(30.0))));
    let c = a.trim_rect.center();
    let about = Transform::translate(-c.x, -c.y)
        .then(Transform::rotate_cw(30.0))
        .then(Transform::translate(c.x, c.y));
    assert!(b.trim_rect.approx_eq(about.apply_rect(a.trim_rect)));
    assert!(bounds(&b.clip).approx_eq(about.apply_rect(bounds(&a.clip))));
    assert!(!b.trim_rect.approx_eq(a.trim_rect));
}

#[test]
fn a_freely_turned_page_keeps_the_frame_of_its_strips() {
    let mut t = setup(0.0, BleedMode::Mirror, 10.0);
    t.last_layout().overrides.push(SlotOverride {
        slot: SlotKey {
            side: Side::Front,
            index: 0,
        },
        offset: Point::new(Length::ZERO, Length::ZERO),
        rotation: Some(spork_geom::Rotation::Free(30.0)),
        hidden: false,
    });
    let out = t.impose();
    let p = first(&out);
    let frame = p.generated_bleed.and_then(|g| g.frame).expect("frame");
    // Turned into place, the frame's trim lies on the page's trim: the strips line up with
    // its edges, not with the bounding box in `trim_rect`.
    let (a, c) = trim_corners(p, A5, 0.0);
    let near = |p: Point, q: Point| (p.x - q.x).abs() < 1e-6 && (p.y - q.y).abs() < 1e-6;
    let f = frame.trim;
    assert!(
        near(frame.turn.apply(Point::new(f.x0, f.y0)), a),
        "{frame:?} {a:?}"
    );
    assert!(
        near(frame.turn.apply(Point::new(f.x1, f.y1)), c),
        "{frame:?} {c:?}"
    );
    assert!(!f.approx_eq(p.trim_rect));
    // The page beside it is not turned and needs no frame.
    let other = &out.sheets[0].front.placements[1];
    assert!(other.generated_bleed.is_some_and(|g| g.frame.is_none()));
}

#[test]
fn enough_bleed_is_used_as_it_is() {
    let out = job(3.0, BleedMode::Mirror, 10.0);
    assert!(first(&out).generated_bleed.is_none());
    assert_eq!(count(&out, IssueCode::BleedGenerated), 0);
    // Too little bleed on the page: generated after all.
    let out = job(1.0, BleedMode::Mirror, 10.0);
    assert!(first(&out).generated_bleed.is_some());
}

#[test]
fn scaling_enlarges_the_page_until_its_bleed_covers_the_slot() {
    for (bleed, factor) in [(0.0, 77.0 / 74.0), (1.0, 77.0 / 75.0)] {
        let out = job(bleed, BleedMode::Scale, 10.0);
        let p = first(&out);
        assert_eq!(p.generated_bleed.map(|g| g.mode), Some(BleedMode::Scale));
        let (a, c) = trim_corners(p, A5, bleed);
        let width = (c.x - a.x).abs();
        assert!((width - A5.0 * MM * factor).abs() < 1e-6, "{}", width / MM);
        // Centred on the slot.
        let mid = (a.x + c.x) / 2.0;
        assert!((mid - p.trim_rect.center().x).abs() < 1e-6);
        assert_eq!(count(&out, IssueCode::Scaled), 0);
    }
}

#[test]
fn generated_bleed_obeys_the_neighbour_rule() {
    let out = job(0.0, BleedMode::Mirror, 4.0);
    let (a, b) = (first(&out), &out.sheets[0].front.placements[1]);
    let (ca, cb) = (bounds(&a.clip), bounds(&b.clip));
    // Cut in the middle of the 4 mm gap.
    assert!((ca.x1 - (a.trim_rect.x1 + 2.0 * MM)).abs() < 1e-6);
    assert!((cb.x0 - (b.trim_rect.x0 - 2.0 * MM)).abs() < 1e-6);
    assert_eq!(count(&out, IssueCode::BleedClippedByNeighbor), 1);
}

fn insets_eq(a: Insets, b: Insets) -> bool {
    [
        (a.left, b.left),
        (a.right, b.right),
        (a.top, b.top),
        (a.bottom, b.bottom),
    ]
    .iter()
    .all(|(x, y)| (x - y).abs() < 1e-9)
}
