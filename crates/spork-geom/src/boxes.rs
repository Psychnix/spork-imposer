// SPDX-License-Identifier: GPL-3.0-or-later

//! PDF page boxes and their effective values (ISO 32000-2, 14.11.2).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Quadrant, Rect, Size, Transform};

/// The boxes of a PDF page as they are in the file, in default user space units.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PageBoxes {
    /// `/MediaBox`.
    pub media: Rect,
    /// `/CropBox`, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<Rect>,
    /// `/BleedBox`, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bleed: Option<Rect>,
    /// `/TrimBox`, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim: Option<Rect>,
    /// `/ArtBox`, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art: Option<Rect>,
    /// `/Rotate`, clockwise.
    #[serde(default)]
    pub rotate: Quadrant,
    /// `/UserUnit` (points per user space unit, default 1).
    #[serde(default = "one")]
    pub user_unit: f64,
}

fn one() -> f64 {
    1.0
}

impl PageBoxes {
    /// A page with only a media box.
    #[must_use]
    pub fn media_only(media: Rect) -> Self {
        Self {
            media,
            crop: None,
            bleed: None,
            trim: None,
            art: None,
            rotate: Quadrant::R0,
            user_unit: 1.0,
        }
    }

    /// The boxes as the page appears: scaled by the user unit, turned by `/Rotate`, moved so
    /// that the media box starts at the origin, missing boxes filled in and every box clipped to
    /// the media box.
    ///
    /// Defaults follow the PDF specification: the crop box defaults to the media box, the bleed,
    /// trim and art boxes default to the crop box. A box that does not overlap the media box
    /// counts as missing. An invalid user unit (not finite or not above zero) counts as 1.
    #[must_use]
    pub fn effective(&self) -> EffectiveBoxes {
        let media = self.media;
        let clip = |b: Option<Rect>| b.and_then(|r| r.intersect(media));
        let crop_given = clip(self.crop);
        let crop = crop_given.unwrap_or(media);
        let bleed_given = clip(self.bleed);
        let trim_given = clip(self.trim);
        let art_given = clip(self.art);

        let user_unit = if self.user_unit.is_finite() && self.user_unit > 0.0 {
            self.user_unit
        } else {
            1.0
        };
        let scaled = Size::new(media.width() * user_unit, media.height() * user_unit);
        let steps = [
            Transform::translate(-media.x0, -media.y0),
            Transform::scale(user_unit, user_unit),
            Transform::quadrant_in_place(self.rotate, scaled),
        ];
        let to_page = steps[0].then(steps[1]).then(steps[2]);
        // Step by step instead of the composed matrix: fewer rounding steps, so that boxes that
        // share an edge with the media box keep sharing it.
        let map = |r: Rect| steps.iter().fold(r, |r, t| t.apply_rect(r));

        EffectiveBoxes {
            media: Rect::from_size(self.rotate.rotate_size(scaled)),
            crop: map(crop),
            bleed: map(bleed_given.unwrap_or(crop)),
            trim: map(trim_given.unwrap_or(crop)),
            art: map(art_given.unwrap_or(crop)),
            given: GivenBoxes {
                crop: crop_given.is_some(),
                bleed: bleed_given.is_some(),
                trim: trim_given.is_some(),
                art: art_given.is_some(),
            },
            to_page,
        }
    }
}

/// The boxes of a page as it appears, in points with the media box at the origin.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EffectiveBoxes {
    /// Media box; its lower-left corner is the origin.
    pub media: Rect,
    /// Crop box.
    pub crop: Rect,
    /// Bleed box.
    pub bleed: Rect,
    /// Trim box.
    pub trim: Rect,
    /// Art box.
    pub art: Rect,
    /// Which boxes the file defined with a usable value (the rest are defaults).
    pub given: GivenBoxes,
    /// From PDF user space of the page to these coordinates.
    pub to_page: Transform,
}

impl EffectiveBoxes {
    /// The size of the page as it appears (the media box).
    #[must_use]
    pub fn size(&self) -> Size {
        self.media.size()
    }
}

/// Which boxes are defined in the file with a value that overlaps the media box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GivenBoxes {
    /// `/CropBox` present and usable.
    pub crop: bool,
    /// `/BleedBox` present and usable.
    pub bleed: bool,
    /// `/TrimBox` present and usable.
    pub trim: bool,
    /// `/ArtBox` present and usable.
    pub art: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a4_with_bleed() -> PageBoxes {
        // 210 × 297 mm trim with 3 mm bleed, media box offset like some generators do.
        let mm = |v: f64| v * 72.0 / 25.4;
        PageBoxes {
            media: Rect::new(100.0, 100.0, 100.0 + mm(216.0), 100.0 + mm(303.0)),
            crop: None,
            bleed: Some(Rect::new(
                100.0,
                100.0,
                100.0 + mm(216.0),
                100.0 + mm(303.0),
            )),
            trim: Some(Rect::new(
                100.0 + mm(3.0),
                100.0 + mm(3.0),
                100.0 + mm(213.0),
                100.0 + mm(300.0),
            )),
            art: None,
            rotate: Quadrant::R0,
            user_unit: 1.0,
        }
    }

    #[test]
    fn defaults_and_origin() {
        let e = a4_with_bleed().effective();
        assert_eq!(e.media.x0, 0.0);
        assert_eq!(e.media.y0, 0.0);
        assert_eq!(e.crop, e.media);
        assert_eq!(e.art, e.crop);
        assert!(e.given.trim && e.given.bleed && !e.given.crop && !e.given.art);
        let mm3 = 3.0 * 72.0 / 25.4;
        assert!(
            e.trim
                .approx_eq(Rect::new(mm3, mm3, e.media.x1 - mm3, e.media.y1 - mm3))
        );
    }

    #[test]
    fn rotate_turns_the_boxes() {
        let mut boxes = a4_with_bleed();
        boxes.trim = Some(Rect::new(110.0, 120.0, 200.0, 300.0));
        boxes.rotate = Quadrant::R90;
        let e = boxes.effective();
        let plain = PageBoxes {
            rotate: Quadrant::R0,
            ..boxes
        }
        .effective();
        assert!(e.size().approx_eq(plain.size().swapped()));
        // Trim was 10 pt from the left, 20 pt from the bottom; after a clockwise quarter turn
        // the left margin becomes the top margin and the bottom margin the left margin.
        assert!((e.media.y1 - e.trim.y1 - 10.0).abs() < 1e-9);
        assert!((e.trim.x0 - 20.0).abs() < 1e-9);
        assert!(e.media.contains_rect(e.trim));
    }

    #[test]
    fn clips_to_media_and_drops_disjoint_boxes() {
        let mut boxes = PageBoxes::media_only(Rect::new(0.0, 0.0, 100.0, 100.0));
        boxes.crop = Some(Rect::new(-10.0, -10.0, 50.0, 50.0));
        boxes.trim = Some(Rect::new(200.0, 200.0, 300.0, 300.0));
        let e = boxes.effective();
        assert_eq!(e.crop, Rect::new(0.0, 0.0, 50.0, 50.0));
        assert_eq!(e.trim, e.crop);
        assert!(!e.given.trim);
    }

    #[test]
    fn user_unit_scales() {
        let mut boxes = PageBoxes::media_only(Rect::new(0.0, 0.0, 100.0, 50.0));
        boxes.user_unit = 2.0;
        assert_eq!(boxes.effective().size(), Size::new(200.0, 100.0));
        boxes.user_unit = 0.0;
        assert_eq!(boxes.effective().size(), Size::new(100.0, 50.0));
    }
}
