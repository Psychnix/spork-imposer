// SPDX-License-Identifier: GPL-3.0-or-later

//! The boxes of a source page as outlines in the preview: which of them the file defines, how
//! big they are and where they lie in the picture of the page.

use egui::{Color32, Pos2, Rect};
use spork_model::analysis::PageMeta;

use crate::canvas::colours::Colours;
use crate::design::tokens::Tokens;

/// An outline of the preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The `MediaBox`: the paper of the picture.
    Media,
    /// The `CropBox`.
    Crop,
    /// The `BleedBox`.
    Bleed,
    /// The `TrimBox`.
    Trim,
    /// The rectangle around the objects of the page (the content area).
    Content,
}

impl Kind {
    /// In the order of the switches and of the footer.
    pub const ALL: [Self; 5] = [
        Self::Media,
        Self::Crop,
        Self::Bleed,
        Self::Trim,
        Self::Content,
    ];

    /// The Fluent id of the name.
    #[must_use]
    pub fn text_key(self) -> &'static str {
        match self {
            Self::Media => "panel-preview-box-media",
            Self::Crop => "panel-preview-box-crop",
            Self::Bleed => "panel-preview-box-bleed",
            Self::Trim => "panel-preview-box-trim",
            Self::Content => "panel-preview-box-content",
        }
    }

    /// The colour of the outline: bleed and trim as in the canvas (`canvas.md` 4.4), the others
    /// from the colours of the overlays that are free (the guide colour, the grey of the text).
    #[must_use]
    pub fn colour(self, colours: &Colours, t: &Tokens) -> Color32 {
        match self {
            Self::Media => t.text_secondary,
            Self::Crop => colours.guide,
            Self::Bleed => colours.bleed,
            Self::Trim => colours.cut,
            Self::Content => colours.printable,
        }
    }
}

/// The boxes of a page as it appears: the media box at the origin, the others inside it, in
/// points (`PageBoxes::effective`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outlines {
    media: spork_geom::Rect,
    crop: Option<spork_geom::Rect>,
    bleed: Option<spork_geom::Rect>,
    trim: Option<spork_geom::Rect>,
    content: Option<spork_geom::Rect>,
}

impl Outlines {
    /// The outlines of an analysed page. A box the file does not define is left out: it would
    /// lie on the box it falls back to.
    #[must_use]
    pub fn of(meta: &PageMeta) -> Self {
        let boxes = meta.boxes.effective();
        Self {
            media: boxes.media,
            crop: boxes.given.crop.then_some(boxes.crop),
            bleed: boxes.given.bleed.then_some(boxes.bleed),
            trim: boxes.given.trim.then_some(boxes.trim),
            content: meta
                .objects
                .as_ref()
                .and_then(|objects| objects.content)
                .map(|content| boxes.to_page.apply_rect(content)),
        }
    }

    /// Whether the outline exists.
    #[must_use]
    pub fn has(&self, kind: Kind) -> bool {
        self.rect(kind).is_some()
    }

    fn rect(&self, kind: Kind) -> Option<spork_geom::Rect> {
        match kind {
            Kind::Media => Some(self.media),
            Kind::Crop => self.crop,
            Kind::Bleed => self.bleed,
            Kind::Trim => self.trim,
            Kind::Content => self.content,
        }
    }

    /// The size of the page as it appears, in points.
    #[must_use]
    pub fn media_size(&self) -> (f64, f64) {
        (self.media.width(), self.media.height())
    }

    /// The size of a box in points, if it exists.
    #[must_use]
    pub fn size_of(&self, kind: Kind) -> Option<(f64, f64)> {
        self.rect(kind).map(|r| (r.width(), r.height()))
    }

    /// Where a box lies when the media box fills `page`; the page space points up, the screen
    /// down.
    #[must_use]
    pub fn rect_of(&self, kind: Kind, page: Rect) -> Option<Rect> {
        let r = self.rect(kind)?;
        let (mw, mh) = (self.media.width(), self.media.height());
        if mw <= 0.0 || mh <= 0.0 {
            return None;
        }
        let (sx, sy) = (f64::from(page.width()) / mw, f64::from(page.height()) / mh);
        let at = |x: f64, y: f64| {
            Pos2::new(
                page.min.x + ((x - self.media.x0) * sx) as f32,
                page.min.y + ((self.media.y1 - y) * sy) as f32,
            )
        };
        Some(Rect::from_two_pos(at(r.x0, r.y0), at(r.x1, r.y1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spork_geom::{PageBoxes, Quadrant};
    use spork_model::analysis::PageObjects;

    fn meta(boxes: PageBoxes, content: Option<spork_geom::Rect>) -> PageMeta {
        PageMeta {
            boxes,
            spot_colors: Vec::new(),
            objects: Some(PageObjects {
                content,
                images: Vec::new(),
            }),
        }
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> spork_geom::Rect {
        spork_geom::Rect { x0, y0, x1, y1 }
    }

    #[test]
    fn only_the_boxes_the_file_defines_are_outlines() {
        let mut boxes = PageBoxes::media_only(rect(0.0, 0.0, 300.0, 400.0));
        let plain = Outlines::of(&meta(boxes, None));
        assert!(plain.has(Kind::Media));
        for kind in [Kind::Crop, Kind::Bleed, Kind::Trim, Kind::Content] {
            assert!(!plain.has(kind), "{kind:?}");
        }
        boxes.bleed = Some(rect(5.0, 5.0, 295.0, 395.0));
        boxes.trim = Some(rect(14.0, 14.0, 286.0, 386.0));
        let outlines = Outlines::of(&meta(boxes, Some(rect(20.0, 30.0, 200.0, 300.0))));
        assert_eq!(outlines.size_of(Kind::Trim), Some((272.0, 372.0)));
        assert_eq!(outlines.size_of(Kind::Bleed), Some((290.0, 390.0)));
        assert!(!outlines.has(Kind::Crop));
        assert_eq!(outlines.size_of(Kind::Content), Some((180.0, 270.0)));
    }

    #[test]
    fn a_box_lies_where_it_is_in_the_page_with_the_top_at_the_top() {
        let mut boxes = PageBoxes::media_only(rect(0.0, 0.0, 300.0, 400.0));
        boxes.trim = Some(rect(30.0, 40.0, 270.0, 360.0));
        let outlines = Outlines::of(&meta(boxes, None));
        // The page is drawn at half size, 100 px from the left and 20 from the top.
        let page = Rect::from_min_max(Pos2::new(100.0, 20.0), Pos2::new(250.0, 220.0));
        let trim = outlines.rect_of(Kind::Trim, page).expect("a trim box");
        assert_eq!(trim.min, Pos2::new(115.0, 40.0));
        assert_eq!(trim.max, Pos2::new(235.0, 200.0));
        assert_eq!(outlines.rect_of(Kind::Media, page), Some(page));
        assert_eq!(outlines.rect_of(Kind::Crop, page), None);
    }

    #[test]
    fn the_content_area_follows_the_rotation_and_the_origin_of_the_page() {
        // A media box that does not start at the origin, turned a quarter: the content area is
        // given in the user space of the page and appears in the turned page.
        let mut boxes = PageBoxes::media_only(rect(100.0, 100.0, 400.0, 300.0));
        boxes.rotate = Quadrant::R90;
        let outlines = Outlines::of(&meta(boxes, Some(rect(100.0, 100.0, 200.0, 200.0))));
        assert_eq!(outlines.media_size(), (200.0, 300.0));
        let (w, h) = outlines.size_of(Kind::Content).expect("content");
        assert!(
            (w - 100.0).abs() < 1e-9 && (h - 100.0).abs() < 1e-9,
            "{w} x {h}"
        );
        // The lower left corner of the user space lies at the top left after a clockwise
        // quarter turn: the content area is in the upper left of the turned page.
        let page = Rect::from_min_max(Pos2::ZERO, Pos2::new(200.0, 300.0));
        let content = outlines.rect_of(Kind::Content, page).expect("content");
        assert!(
            content.min.x.abs() < 1e-3 && content.min.y.abs() < 1e-3,
            "{content:?}"
        );
    }
}
