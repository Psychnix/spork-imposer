// SPDX-License-Identifier: GPL-3.0-or-later

//! Property tests: stored lengths read back unchanged, transformations invert, page boxes stay
//! inside the media box.

use proptest::prelude::*;
use spork_geom::{Length, PageBoxes, Point, Quadrant, Rect, Size, Transform, Unit};

fn unit() -> impl Strategy<Value = Unit> {
    prop_oneof![
        Just(Unit::Pt),
        Just(Unit::Mm),
        Just(Unit::Cm),
        Just(Unit::In),
        (1u32..=4800).prop_map(|dpi| Unit::Px { dpi }),
    ]
}

fn quadrant() -> impl Strategy<Value = Quadrant> {
    prop_oneof![
        Just(Quadrant::R0),
        Just(Quadrant::R90),
        Just(Quadrant::R180),
        Just(Quadrant::R270),
    ]
}

fn rect() -> impl Strategy<Value = Rect> {
    (
        -500.0..500.0f64,
        -500.0..500.0f64,
        1.0..2000.0f64,
        1.0..2000.0f64,
    )
        .prop_map(|(x, y, w, h)| Rect::new(x, y, x + w, y + h))
}

proptest! {
    #[test]
    fn stored_length_reads_back_exactly(value in -1.0e9..1.0e9f64, unit in unit()) {
        let length = Length::new(value, unit).unwrap();
        let text = length.to_string();
        prop_assert_eq!(Length::parse(&text).unwrap(), length);
        let json = serde_json::to_string(&length).unwrap();
        prop_assert_eq!(serde_json::from_str::<Length>(&json).unwrap(), length);
    }

    #[test]
    fn conversion_is_stable(value in -1.0e5..1.0e5f64, from in unit(), to in unit()) {
        let once = Length::new(value, from).unwrap().convert(to);
        prop_assert_eq!(once.convert(to), once);
        // Six decimal places in the target unit; a pixel at 1 dpi is the coarsest unit.
        prop_assert!((once.to_pt() - Length::new(value, from).unwrap().to_pt()).abs() < 1e-3);
    }

    #[test]
    fn transform_inverts(
        dx in -1000.0..1000.0f64, dy in -1000.0..1000.0f64,
        sx in 0.1..10.0f64, sy in 0.1..10.0f64,
        deg in -720.0..720.0f64,
        px in -1000.0..1000.0f64, py in -1000.0..1000.0f64,
    ) {
        let t = Transform::translate(dx, dy)
            .then(Transform::scale(sx, sy))
            .then(Transform::rotate_cw(deg));
        let inv = t.inverse().unwrap();
        let p = Point::new(px, py);
        let back = inv.apply(t.apply(p));
        prop_assert!((back.x - p.x).abs() < 1e-6 && (back.y - p.y).abs() < 1e-6);
    }

    #[test]
    fn quarter_turns_compose(a in quadrant(), b in quadrant(), w in 1.0..1000.0f64, h in 1.0..1000.0f64) {
        let size = Size::new(w, h);
        let ab = Transform::quadrant_in_place(a, size)
            .then(Transform::quadrant_in_place(b, a.rotate_size(size)));
        let direct = Transform::quadrant_in_place(a.then(b), size);
        prop_assert!(ab.approx_eq(direct));
    }

    #[test]
    fn effective_boxes_stay_in_the_media_box(
        media in rect(),
        crop in proptest::option::of(rect()),
        bleed in proptest::option::of(rect()),
        trim in proptest::option::of(rect()),
        rotate in quadrant(),
        user_unit in prop_oneof![Just(1.0f64), 0.5..4.0f64],
    ) {
        let boxes = PageBoxes { media, crop, bleed, trim, art: None, rotate, user_unit };
        let e = boxes.effective();
        prop_assert!(e.media.x0 == 0.0 && e.media.y0 == 0.0);
        let expected = rotate.rotate_size(Size::new(media.width() * user_unit, media.height() * user_unit));
        prop_assert!(e.size().approx_eq(expected));
        for b in [e.crop, e.bleed, e.trim, e.art] {
            prop_assert!(e.media.contains_rect(b));
        }
        prop_assert!(e.to_page.apply_rect(media).approx_eq(e.media));
    }
}
