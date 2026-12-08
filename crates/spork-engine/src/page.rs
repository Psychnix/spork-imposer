// SPDX-License-Identifier: GPL-3.0-or-later

//! Page geometry and placement (plan 5.2): the effective page, its trimmed size and available
//! bleed, the transformation onto a slot, the clip path and the neighbour rule.
//!
//! Spaces: *raw page space* is the PDF user space of the source page. The *page frame* is the
//! effective page (`/Rotate` and `/UserUnit` applied, origin at the bottom left) after the
//! page adjustment's quarter turn and mirror. Slots live in sheet space.

use spork_geom::PageBoxes;
use spork_geom::{Anchor9, Edge, Insets, Point, Quadrant, Rect, Size, Transform};
use spork_model::job::{BleedChoice, BleedMode, BoxChoice, PageAdjust, ScaleMode, SpreadHalf};
use spork_model::layout::{BleedSource, BleedSpec};
use spork_model::{Issue, IssueCode, IssueLoc, PageId};

/// Scales within this distance of 1 count as unscaled.
const SCALE_EPS: f64 = 1e-9;

/// Sizes that differ by less than this (in points) count as equal.
const SIZE_TOLERANCE: f64 = 0.01;

/// A page in its frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageFrame {
    /// Raw page space → page frame.
    pub to_frame: Transform,
    /// The trimmed page in the frame.
    pub trim: Rect,
    /// Bleed available beyond the trim, per edge of the frame (never negative).
    pub bleed: Insets,
    /// No trim box was given; another box stands in (`I_TRIMBOX_FALLBACK`).
    pub trim_fallback: bool,
}

impl PageFrame {
    /// The frame of a source page with `boxes`, adjusted by `adjust`.
    #[must_use]
    pub fn of_source(boxes: &PageBoxes, adjust: &PageAdjust) -> Self {
        let eff = boxes.effective();
        let (trim, trim_fallback) = match &adjust.trim_source {
            BoxChoice::Trim => (eff.trim, !eff.given.trim),
            BoxChoice::Crop => (eff.crop, false),
            BoxChoice::Media => (eff.media, false),
            BoxChoice::Art => (eff.art, !eff.given.art),
            BoxChoice::Custom { rect } => (rect.to_pt(), false),
        };
        let mut bleed_box = match adjust.bleed_source {
            BleedChoice::FromBleedBox | BleedChoice::Generate { .. } => {
                eff.bleed.union(trim).intersect(eff.media).unwrap_or(trim)
            }
            BleedChoice::None => trim,
        };
        // Half of a reader spread: the trim is split at its middle, and the bleed ends there.
        let mut trim = trim;
        if let Some(half) = adjust.spread_half {
            let mid = (trim.x0 + trim.x1) / 2.0;
            match half {
                SpreadHalf::Left => {
                    trim.x1 = mid;
                    bleed_box.x1 = mid;
                }
                SpreadHalf::Right => {
                    trim.x0 = mid;
                    bleed_box.x0 = mid;
                }
            }
        }
        // The adjustment's turn and mirror act on the whole effective page.
        let size = eff.size();
        let turn = Transform::quadrant_in_place(adjust.rotate, size);
        let turned = adjust.rotate.rotate_size(size);
        let mirror = if adjust.mirror {
            Transform::mirror_x(turned.w)
        } else {
            Transform::IDENTITY
        };
        let adjust_t = turn.then(mirror);
        let trim = adjust_t.apply_rect(trim);
        let bleed_box = adjust_t.apply_rect(bleed_box);
        let bleed = Insets {
            left: (trim.x0 - bleed_box.x0).max(0.0),
            right: (bleed_box.x1 - trim.x1).max(0.0),
            top: (bleed_box.y1 - trim.y1).max(0.0),
            bottom: (trim.y0 - bleed_box.y0).max(0.0),
        };
        Self {
            to_frame: eff.to_page.then(adjust_t),
            trim,
            bleed,
            trim_fallback,
        }
    }

    /// The frame of a page without source (blank or placeholder) of `size`.
    #[must_use]
    pub fn empty(size: Size) -> Self {
        Self {
            to_frame: Transform::IDENTITY,
            trim: Rect::from_size(size),
            bleed: Insets::ZERO,
            trim_fallback: false,
        }
    }
}

/// Where a page goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotGeom {
    /// The trimmed slot on the sheet.
    pub trim: Rect,
    /// Turn of the page head on the sheet (`R90`: head to the right).
    pub turn: Quadrant,
    /// Bleed the slot wants, per edge of the page.
    pub bleed: BleedSpec,
}

/// A page placed into a slot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedPage {
    /// Raw page space → sheet.
    pub ctm: Transform,
    /// Scale factors applied to the page.
    pub scale: (f64, f64),
    /// Bleed that is drawn, per edge of the page; negative values cut into the trim.
    pub bleed: Insets,
    /// Bleed that was wanted but the page does not have, per edge of the page.
    pub missing: Insets,
    /// The bleed is generated (plan 5.12): mirrored or stretched strips around the trim, or the
    /// page enlarged until its own bleed covers the slot's.
    pub generated: Option<BleedMode>,
}

impl PlacedPage {
    /// The bleed per edge of the sheet.
    #[must_use]
    pub fn sheet_bleed(&self, turn: Quadrant) -> Insets {
        turn_insets(self.bleed, turn)
    }
}

/// The transformation that puts the trim of `page` onto `slot`, with its scale, anchor and
/// offset from `adjust`, and the bleed that results (plan 5.2 items 2, 3 and 5).
#[must_use]
pub fn place(page: &PageFrame, adjust: &PageAdjust, slot: &SlotGeom) -> PlacedPage {
    // The slot in the page's own orientation.
    let local = slot.turn.inverse().rotate_size(slot.trim.size());
    let trim = page.trim.size();
    let ratio = |a: f64, b: f64| if b > 0.0 { a / b } else { 1.0 };
    let (sx, sy) = match adjust.scale {
        ScaleMode::None => (1.0, 1.0),
        ScaleMode::Fit => {
            let s = ratio(local.w, trim.w).min(ratio(local.h, trim.h));
            (s, s)
        }
        ScaleMode::Fill => {
            let s = ratio(local.w, trim.w).max(ratio(local.h, trim.h));
            (s, s)
        }
        ScaleMode::Stretch => (ratio(local.w, trim.w), ratio(local.h, trim.h)),
        ScaleMode::Percent { x, y } => (x / 100.0, y / 100.0),
    };
    let scaled = Size::new(trim.w * sx, trim.h * sy);
    let at = adjust.anchor.place(Rect::from_size(local), scaled);
    let offset = Point::new(adjust.offset.x.to_pt(), adjust.offset.y.to_pt());
    // Page frame → sheet.
    let to_sheet = Transform::translate(-page.trim.x0, -page.trim.y0)
        .then(Transform::scale(sx, sy))
        .then(Transform::translate(at.x + offset.x, at.y + offset.y))
        .then(Transform::quadrant_in_place(slot.turn, local))
        .then(Transform::translate(slot.trim.x0, slot.trim.y0));
    let ctm = page.to_frame.then(to_sheet);

    // Bleed (5.2 item 2): min(available, wanted, maximum), in sheet units.
    let available = Insets {
        left: page.bleed.left * sx,
        right: page.bleed.right * sx,
        top: page.bleed.top * sy,
        bottom: page.bleed.bottom * sy,
    };
    let wanted = match slot.bleed.source {
        BleedSource::FromPage => available,
        BleedSource::Fixed { insets } => insets.to_pt(),
    };
    let max = slot.bleed.max.map(Insets::to_pt);
    let each = |a: f64, w: f64, m: Option<f64>| {
        let b = a.min(w);
        m.map_or(b, |m| b.min(m))
    };
    let bleed = Insets {
        left: each(available.left, wanted.left, max.map(|m| m.left)),
        right: each(available.right, wanted.right, max.map(|m| m.right)),
        top: each(available.top, wanted.top, max.map(|m| m.top)),
        bottom: each(available.bottom, wanted.bottom, max.map(|m| m.bottom)),
    };
    let short = |w: f64, a: f64, m: Option<f64>| (m.map_or(w, |m| w.min(m)) - a).max(0.0);
    let missing = Insets {
        left: short(wanted.left, available.left, max.map(|m| m.left)),
        right: short(wanted.right, available.right, max.map(|m| m.right)),
        top: short(wanted.top, available.top, max.map(|m| m.top)),
        bottom: short(wanted.bottom, available.bottom, max.map(|m| m.bottom)),
    };
    let mut placed = PlacedPage {
        ctm,
        scale: (sx, sy),
        bleed,
        missing,
        generated: None,
    };
    if let BleedChoice::Generate { mode, width } = adjust.bleed_source {
        generate(
            &mut placed,
            page,
            slot,
            to_sheet,
            mode,
            width.to_pt(),
            available,
        );
    }
    placed
}

/// Generated bleed (plan 5.12): where the page's own bleed falls short of the target on any
/// edge, the whole page gets the target bleed of `width`, capped like any bleed.
fn generate(
    placed: &mut PlacedPage,
    page: &PageFrame,
    slot: &SlotGeom,
    to_sheet: Transform,
    mode: BleedMode,
    width: f64,
    available: Insets,
) {
    let wanted = match slot.bleed.source {
        BleedSource::FromPage => Insets::uniform(width),
        BleedSource::Fixed { insets } => insets.to_pt(),
    };
    let max = slot.bleed.max.map(Insets::to_pt);
    let cap = |w: f64, m: Option<f64>| m.map_or(w, |m| w.min(m)).max(0.0);
    let target = Insets {
        left: cap(wanted.left, max.map(|m| m.left)),
        right: cap(wanted.right, max.map(|m| m.right)),
        top: cap(wanted.top, max.map(|m| m.top)),
        bottom: cap(wanted.bottom, max.map(|m| m.bottom)),
    };
    let short = Edge::ALL
        .into_iter()
        .any(|e| get(available, e) + SIZE_TOLERANCE < get(target, e));
    if !short {
        return;
    }
    if mode == BleedMode::Scale {
        // Enlarge about the trim centre until the page's bleed box (or its trim) covers the
        // slot with the target bleed.
        let own = Rect::new(
            page.trim.x0 - page.bleed.left,
            page.trim.y0 - page.bleed.bottom,
            page.trim.x1 + page.bleed.right,
            page.trim.y1 + page.bleed.top,
        );
        let have = to_sheet.apply_rect(own);
        let c = to_sheet.apply(page.trim.center());
        let need = clip_rect(slot.trim, turn_insets(target, slot.turn));
        let ratio = |reach: f64, has: f64| if has > 0.0 { reach / has } else { 1.0 };
        let s = [
            ratio(c.x - need.x0, c.x - have.x0),
            ratio(need.x1 - c.x, have.x1 - c.x),
            ratio(c.y - need.y0, c.y - have.y0),
            ratio(need.y1 - c.y, have.y1 - c.y),
        ]
        .into_iter()
        .fold(1.0_f64, f64::max);
        placed.ctm = placed.ctm.then(
            Transform::translate(-c.x, -c.y)
                .then(Transform::scale(s, s))
                .then(Transform::translate(c.x, c.y)),
        );
    }
    placed.bleed = target;
    placed.missing = Insets::ZERO;
    placed.generated = Some(mode);
}

/// Insets per page edge → per sheet edge for a page turned by `turn`.
#[must_use]
pub fn turn_insets(insets: Insets, turn: Quadrant) -> Insets {
    let mut out = Insets::ZERO;
    for edge in Edge::ALL {
        set(&mut out, edge.rotated(turn), get(insets, edge));
    }
    out
}

/// Insets per sheet edge → per page edge for a page turned by `turn`.
#[must_use]
pub fn page_insets(insets: Insets, turn: Quadrant) -> Insets {
    turn_insets(insets, turn.inverse())
}

/// The inset at `edge`.
#[must_use]
pub fn get(insets: Insets, edge: Edge) -> f64 {
    match edge {
        Edge::Top => insets.top,
        Edge::Right => insets.right,
        Edge::Bottom => insets.bottom,
        Edge::Left => insets.left,
    }
}

/// Sets the inset at `edge`.
pub fn set(insets: &mut Insets, edge: Edge, value: f64) {
    match edge {
        Edge::Top => insets.top = value,
        Edge::Right => insets.right = value,
        Edge::Bottom => insets.bottom = value,
        Edge::Left => insets.left = value,
    }
}

/// The clip rectangle of a slot: its trim widened by the bleed per sheet edge.
#[must_use]
pub fn clip_rect(trim: Rect, sheet_bleed: Insets) -> Rect {
    Rect::new(
        trim.x0 - sheet_bleed.left,
        trim.y0 - sheet_bleed.bottom,
        trim.x1 + sheet_bleed.right,
        trim.y1 + sheet_bleed.top,
    )
}

/// `x` with two decimals; a difference that rounds to zero shows as `0.00`, never `-0.00`, so
/// that the same finding reads the same everywhere.
pub(crate) fn hundredths(x: f64) -> String {
    let x = if x.abs() < 0.005 { 0.0 } else { x };
    format!("{x:.2}")
}

/// The neighbour rule (plan 5.2 item 4). `slots` holds trim and bleed per sheet edge of the
/// slots of one sheet side; where the gap to a neighbour is smaller than both bleeds together,
/// both are cut at the middle of the gap. Returns, per slot, the sheet edges that were cut.
pub fn clip_neighbours(slots: &mut [(Rect, Insets)]) -> Vec<Vec<Edge>> {
    let mut cut = vec![Vec::new(); slots.len()];
    for i in 0..slots.len() {
        for j in i + 1..slots.len() {
            let (a, b) = (slots[i].0, slots[j].0);
            let overlap_y = a.y1 > b.y0 && b.y1 > a.y0;
            let overlap_x = a.x1 > b.x0 && b.x1 > a.x0;
            // (edge of i, edge of j, gap)
            let facing = if overlap_y && a.x1 <= b.x0 + SIZE_TOLERANCE {
                Some((Edge::Right, Edge::Left, b.x0 - a.x1))
            } else if overlap_y && b.x1 <= a.x0 + SIZE_TOLERANCE {
                Some((Edge::Left, Edge::Right, a.x0 - b.x1))
            } else if overlap_x && a.y1 <= b.y0 + SIZE_TOLERANCE {
                Some((Edge::Top, Edge::Bottom, b.y0 - a.y1))
            } else if overlap_x && b.y1 <= a.y0 + SIZE_TOLERANCE {
                Some((Edge::Bottom, Edge::Top, a.y0 - b.y1))
            } else {
                None
            };
            let Some((ei, ej, gap)) = facing else {
                continue;
            };
            let gap = gap.max(0.0);
            let (bi, bj) = (get(slots[i].1, ei), get(slots[j].1, ej));
            if bi + bj > gap + SIZE_TOLERANCE {
                let half = gap / 2.0;
                if bi > half {
                    set(&mut slots[i].1, ei, half);
                    cut[i].push(ei);
                }
                if bj > half {
                    set(&mut slots[j].1, ej, half);
                    cut[j].push(ej);
                }
            }
        }
    }
    cut
}

/// Findings of placing `page` (plan 5.2): scaled, size mismatch, missing bleed, trim box
/// fallback. `generate` says whether missing bleed is generated instead of reported.
#[must_use]
pub fn placement_issues(
    id: PageId,
    page: &PageFrame,
    placed: &PlacedPage,
    slot: &SlotGeom,
    generate: bool,
) -> Vec<Issue> {
    let at = IssueLoc::Page { id };
    let mut out = Vec::new();
    if page.trim_fallback {
        out.push(Issue::new(IssueCode::TrimboxFallback, at.clone()));
    }
    let (sx, sy) = placed.scale;
    let scaled = (sx - 1.0).abs() > SCALE_EPS || (sy - 1.0).abs() > SCALE_EPS;
    if scaled {
        out.push(
            Issue::new(IssueCode::Scaled, at.clone())
                .arg("x", format!("{:.1}", sx * 100.0))
                .arg("y", format!("{:.1}", sy * 100.0)),
        );
    }
    // A page of another size than its slot; once it is scaled, `W_SCALED` says so.
    let local = slot.turn.inverse().rotate_size(slot.trim.size());
    let trim = page.trim.size();
    let (dw, dh) = (trim.w - local.w, trim.h - local.h);
    if !scaled && (dw.abs() > SIZE_TOLERANCE || dh.abs() > SIZE_TOLERANCE) {
        out.push(
            Issue::new(IssueCode::PageSizeMismatch, at.clone())
                .arg("dw", hundredths(dw))
                .arg("dh", hundredths(dh)),
        );
    }
    if let Some(mode) = placed.generated {
        let mode = match mode {
            BleedMode::Mirror => "mirror",
            BleedMode::Stretch => "stretch",
            BleedMode::Scale => "scale",
        };
        out.push(Issue::new(IssueCode::BleedGenerated, at.clone()).arg("mode", mode));
    }
    let m = placed.missing;
    if !generate && m.left.max(m.right).max(m.top).max(m.bottom) > SIZE_TOLERANCE {
        out.push(Issue::new(IssueCode::BleedMissing, at).arg(
            "missing",
            format!("{:.2}", m.left.max(m.right).max(m.top).max(m.bottom)),
        ));
    }
    out
}

/// The anchor used when none is given.
#[must_use]
pub fn default_anchor() -> Anchor9 {
    Anchor9::Center
}

#[cfg(test)]
mod tests {
    use spork_geom::Length;
    use spork_model::common::LengthRect;

    use super::*;

    fn a5_with_bleed() -> PageBoxes {
        // A5 trim with 3 mm bleed, media 5 mm around.
        let mm = |v: f64| Length::mm(v).to_pt();
        PageBoxes {
            media: Rect::new(0.0, 0.0, mm(158.0), mm(220.0)),
            crop: None,
            bleed: Some(Rect::new(mm(2.0), mm(2.0), mm(156.0), mm(218.0))),
            trim: Some(Rect::new(mm(5.0), mm(5.0), mm(153.0), mm(215.0))),
            art: None,
            rotate: Quadrant::R0,
            user_unit: 1.0,
        }
    }

    fn slot(trim: Rect, turn: Quadrant) -> SlotGeom {
        SlotGeom {
            trim,
            turn,
            bleed: BleedSpec::default(),
        }
    }

    #[test]
    fn the_trim_lands_on_the_slot_in_every_turn() {
        let boxes = a5_with_bleed();
        let adjust = PageAdjust::default();
        let frame = PageFrame::of_source(&boxes, &adjust);
        let size = frame.trim.size();
        for turn in Quadrant::ALL {
            let on_sheet = turn.rotate_size(size);
            let trim = Rect::from_origin_size(Point::new(100.0, 50.0), on_sheet);
            let placed = place(&frame, &adjust, &slot(trim, turn));
            let raw_trim = boxes.trim.expect("trim");
            assert!(placed.ctm.apply_rect(raw_trim).approx_eq(trim), "{turn:?}");
            // The head (top edge middle) ends at the turned edge.
            let head = Point::new(raw_trim.center().x, raw_trim.y1);
            let expected = match turn {
                Quadrant::R0 => Point::new(trim.center().x, trim.y1),
                Quadrant::R90 => Point::new(trim.x1, trim.center().y),
                Quadrant::R180 => Point::new(trim.center().x, trim.y0),
                Quadrant::R270 => Point::new(trim.x0, trim.center().y),
            };
            assert!(placed.ctm.apply(head).approx_eq(expected), "{turn:?}");
            let three = Length::mm(3.0).to_pt();
            assert!((placed.bleed.left - three).abs() < 1e-6);
        }
    }

    #[test]
    fn rotate_and_user_unit_of_the_source_are_honoured() {
        let mut boxes = a5_with_bleed();
        boxes.rotate = Quadrant::R90;
        boxes.user_unit = 2.0;
        let adjust = PageAdjust::default();
        let frame = PageFrame::of_source(&boxes, &adjust);
        // Turned and doubled: the frame is landscape and twice as large.
        let mm = |v: f64| Length::mm(v).to_pt();
        assert!((frame.trim.width() - 2.0 * mm(210.0)).abs() < 1e-6);
        assert!((frame.trim.height() - 2.0 * mm(148.0)).abs() < 1e-6);
        let trim = Rect::from_origin_size(Point::ORIGIN, frame.trim.size());
        let placed = place(&frame, &adjust, &slot(trim, Quadrant::R0));
        let raw = boxes.trim.expect("trim");
        assert!(placed.ctm.apply_rect(raw).approx_eq(trim));
    }

    #[test]
    fn scaling_and_bleed_limits() {
        let boxes = a5_with_bleed();
        let mut adjust = PageAdjust {
            scale: ScaleMode::Fit,
            ..PageAdjust::default()
        };
        let frame = PageFrame::of_source(&boxes, &adjust);
        let half = Rect::from_size(Size::new(frame.trim.width() / 2.0, frame.trim.height()));
        let mut s = slot(half, Quadrant::R0);
        s.bleed = BleedSpec {
            source: BleedSource::Fixed {
                insets: Insets::uniform(Length::mm(5.0)),
            },
            max: Some(Insets::uniform(Length::mm(1.0))),
        };
        let placed = place(&frame, &adjust, &s);
        assert!((placed.scale.0 - 0.5).abs() < 1e-9);
        // 3 mm × 0.5 available, 5 mm wanted, 1 mm at most.
        assert!((placed.bleed.top - Length::mm(1.0).to_pt()).abs() < 1e-6);
        assert!(placed.missing.top < 1e-9);
        let issues = placement_issues(PageId(uuid::Uuid::nil()), &frame, &placed, &s, false);
        let codes: Vec<_> = issues.iter().map(|i| i.code).collect();
        assert_eq!(codes, [IssueCode::Scaled]);

        // Without a maximum 1.5 mm are there, 5 mm wanted.
        s.bleed.max = None;
        adjust.scale = ScaleMode::None;
        let full = slot(Rect::from_size(frame.trim.size()), Quadrant::R0);
        let s = SlotGeom {
            bleed: s.bleed,
            ..full
        };
        let placed = place(&frame, &adjust, &s);
        assert!((placed.missing.left - Length::mm(2.0).to_pt()).abs() < 1e-6);
        let issues = placement_issues(PageId(uuid::Uuid::nil()), &frame, &placed, &s, false);
        assert_eq!(
            issues.iter().map(|i| i.code).collect::<Vec<_>>(),
            [IssueCode::BleedMissing]
        );
        assert!(placement_issues(PageId(uuid::Uuid::nil()), &frame, &placed, &s, true).is_empty());
    }

    #[test]
    fn custom_trim_and_mirror() {
        let boxes = a5_with_bleed();
        let mm = |v: f64| Length::mm(v);
        let adjust = PageAdjust {
            trim_source: BoxChoice::Custom {
                rect: LengthRect {
                    x0: mm(5.0),
                    y0: mm(5.0),
                    x1: mm(79.0),
                    y1: mm(215.0),
                },
            },
            mirror: true,
            ..PageAdjust::default()
        };
        let frame = PageFrame::of_source(&boxes, &adjust);
        assert!((frame.trim.width() - mm(74.0).to_pt()).abs() < 1e-6);
        // Mirrored: the left half of the page now lies at the right of the media.
        assert!((frame.trim.x1 - mm(153.0).to_pt()).abs() < 1e-6);
    }

    #[test]
    fn neighbours_share_the_gap() {
        let three = Insets::uniform(3.0);
        let mut slots = [
            (Rect::new(0.0, 0.0, 100.0, 100.0), three),
            (Rect::new(102.0, 0.0, 202.0, 100.0), three),
            (Rect::new(0.0, 110.0, 100.0, 210.0), three),
        ];
        let cut = clip_neighbours(&mut slots);
        assert_eq!(cut[0], [Edge::Right]);
        assert_eq!(cut[1], [Edge::Left]);
        assert!(cut[2].is_empty());
        assert!((slots[0].1.right - 1.0).abs() < 1e-9 && (slots[1].1.left - 1.0).abs() < 1e-9);
        // The gap above is wide enough.
        assert!((slots[0].1.top - 3.0).abs() < 1e-9);
        // Head to head without gap: no bleed there.
        let mut slots = [
            (Rect::new(0.0, 0.0, 100.0, 100.0), three),
            (Rect::new(0.0, 100.0, 100.0, 200.0), three),
        ];
        clip_neighbours(&mut slots);
        assert!(slots[0].1.top.abs() < 1e-9 && slots[1].1.bottom.abs() < 1e-9);
    }

    #[test]
    fn insets_turn_with_the_page() {
        let i = Insets {
            left: 1.0,
            right: 2.0,
            top: 3.0,
            bottom: 4.0,
        };
        // Head to the right: the page top is the sheet's right edge.
        let t = turn_insets(i, Quadrant::R90);
        assert_eq!((t.right, t.bottom, t.left, t.top), (3.0, 2.0, 4.0, 1.0));
        assert_eq!(page_insets(t, Quadrant::R90), i);
    }
}
