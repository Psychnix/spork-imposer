// SPDX-License-Identifier: GPL-3.0-or-later

//! What a canvas window keeps between two runs (spec `canvas.md` 12, "Speichern"): the values of
//! the second row (view mode, side mode, overlays), the snap switches and tolerance, the push
//! switch, the zoom in percent and the centre of the surface in the coordinates of the sheet.
//! The session owns the rest of the view; the tool options and the transient state (hover, card,
//! gesture, preview) are not kept.
//!
//! The file of a document is made by [`crate::shell`]; this module is the form of one window in
//! it and the way back into a [`Canvas`]. Nothing here trusts the file: a word that is unknown, a
//! number that is no number or out of its range leaves the default of that value.

use serde::{Deserialize, Serialize};
use spork_canvas::viewport::{MAX_PERCENT, MIN_PERCENT};
use spork_canvas::{ScreenPoint, ScreenSize, Viewport};
use spork_model::LayoutId;

use super::Canvas;
use super::window::{Mode, Overlay, Overlays, Pair, TOLERANCE};

/// A coordinate beyond this (in points) is not believed: it is far outside any sheet.
const LIMIT: f64 = 1.0e7;

/// One window of a document, as it is written.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// `view.mode.<name>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// The side mode: `single`, `side_by_side` or `see_through`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pair: Option<String>,
    /// The overlays that are on, by `view.overlay.<name>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overlays: Option<Vec<String>>,
    /// The snap switches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snap: Option<SavedSnap>,
    /// Slots in the way give way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push_neighbours: Option<bool>,
    /// Where the sheet lies on the surface.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
}

/// The snap switches of a window.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedSnap {
    /// Guides.
    pub guides: Option<bool>,
    /// Edges of other slots.
    pub slots: Option<bool>,
    /// Paper edges.
    pub paper: Option<bool>,
    /// Centres.
    pub centres: Option<bool>,
    /// The printable area.
    pub printable: Option<bool>,
    /// Tolerance in screen pixels.
    pub tolerance_px: Option<f64>,
}

/// Where the sheet lies on the surface: the zoom and the point of the sheet in the middle of the
/// surface. It belongs to one layout and one side mode, and is not used for another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// The layout the place was taken on.
    pub layout: LayoutId,
    /// The side mode it was taken in (the world of two sides is wider than that of one).
    pub pair: String,
    /// Zoom in percent of the natural size.
    pub zoom_percent: f64,
    /// The point in the middle of the surface, in points of the arrangement of the sides (the
    /// coordinates of the sheet while one side is shown).
    pub centre: [f64; 2],
}

impl Saved {
    /// What `canvas` keeps.
    #[must_use]
    pub fn of(canvas: &Canvas) -> Self {
        let view = &canvas.view;
        let place = match (&canvas.viewport, canvas.fitted) {
            (Some(viewport), Some((layout, pair))) => {
                let centre = viewport.to_world(viewport.size.center());
                Some(Place {
                    layout,
                    pair: pair.name().to_owned(),
                    zoom_percent: viewport.percent(),
                    centre: [centre.x, centre.y],
                })
            }
            // The sheet was not shown in this run: what was read stays.
            _ => canvas.restore.clone(),
        };
        Self {
            // A mode the output preview panel fixed is not the window's own.
            mode: Some(canvas.forced_from.unwrap_or(view.mode).name().to_owned()),
            pair: Some(view.pair.name().to_owned()),
            overlays: Some(
                Overlay::ALL
                    .into_iter()
                    .filter(|o| view.overlays.contains(*o))
                    .map(|o| o.name().to_owned())
                    .collect(),
            ),
            snap: Some(SavedSnap {
                guides: Some(view.snap.guides),
                slots: Some(view.snap.slots),
                paper: Some(view.snap.paper),
                centres: Some(view.snap.centres),
                printable: Some(view.snap.printable),
                tolerance_px: Some(view.snap.tolerance_px),
            }),
            push_neighbours: Some(view.push_neighbours),
            place,
        }
    }

    /// Puts what is valid into `canvas`; the rest keeps the default of a new window.
    pub fn apply(&self, canvas: &mut Canvas) {
        let view = &mut canvas.view;
        if let Some(mode) = self.mode.as_deref().and_then(Mode::from_name) {
            view.mode = mode;
        }
        if let Some(pair) = self.pair.as_deref().and_then(Pair::from_name) {
            view.pair = pair;
        }
        if let Some(names) = &self.overlays {
            view.overlays = names
                .iter()
                .filter_map(|name| Overlay::from_name(name))
                .collect::<Overlays>();
        }
        if let Some(snap) = &self.snap {
            let flags = [
                (snap.guides, &mut view.snap.guides),
                (snap.slots, &mut view.snap.slots),
                (snap.paper, &mut view.snap.paper),
                (snap.centres, &mut view.snap.centres),
                (snap.printable, &mut view.snap.printable),
            ];
            for (saved, flag) in flags {
                if let Some(on) = saved {
                    *flag = on;
                }
            }
            if let Some(px) = snap.tolerance_px.filter(|px| px.is_finite()) {
                view.snap.tolerance_px = px.clamp(TOLERANCE.0, TOLERANCE.1);
            }
        }
        if let Some(on) = self.push_neighbours {
            view.push_neighbours = on;
        }
        canvas.restore = self.place.clone().filter(Place::is_valid);
    }
}

impl Place {
    /// Whether the numbers can be believed: a zoom the viewport allows and a centre near the
    /// sheet.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.zoom_percent.is_finite()
            && (MIN_PERCENT..=MAX_PERCENT).contains(&self.zoom_percent)
            && self
                .centre
                .iter()
                .all(|c| c.is_finite() && c.abs() <= LIMIT)
            && Pair::from_name(&self.pair).is_some()
    }

    /// Whether the place was taken on this layout in this side mode.
    #[must_use]
    pub fn belongs_to(&self, layout: LayoutId, pair: Pair) -> bool {
        self.layout == layout && Pair::from_name(&self.pair) == Some(pair)
    }

    /// Lays `viewport` on the surface of `size` as the place says.
    pub fn put(&self, viewport: &mut Viewport, size: ScreenSize) {
        viewport.size = size;
        let zoom = self.zoom_percent / 100.0 * viewport.natural_zoom();
        viewport.zoom_at(zoom, size.center());
        let [x, y] = self.centre;
        viewport.pan = ScreenPoint::new(
            size.w / 2.0 - x * viewport.zoom,
            size.h / 2.0 + y * viewport.zoom,
        );
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use spork_geom::{Point, Rect};
    use uuid::Uuid;

    use super::*;
    use crate::canvas::window::{Change, Preset, Snap};

    fn layout() -> LayoutId {
        LayoutId(Uuid::from_u128(7))
    }

    fn shown(canvas: &mut Canvas, pair: Pair) {
        let size = ScreenSize::new(800.0, 600.0);
        let mut viewport = Viewport::new(size);
        viewport.fit(Rect::new(0.0, 0.0, 600.0, 400.0), 24.0);
        canvas.viewport = Some(viewport);
        canvas.fitted = Some((layout(), pair));
    }

    #[test]
    fn a_window_that_was_changed_comes_back_as_it_was() {
        let mut canvas = Canvas::new();
        canvas.apply(Change::Mode(Mode::Scheme));
        canvas.apply(Change::Pair(Pair::SideBySide));
        canvas.apply(Change::Preset(Preset::Minimal));
        canvas.apply(Change::Overlay(Overlay::Grid));
        canvas.apply(Change::Snap(Snap::Paper));
        canvas.view.snap.tolerance_px = 12.0;
        canvas.view.push_neighbours = true;
        shown(&mut canvas, Pair::SideBySide);
        let viewport = canvas.viewport.as_mut().unwrap();
        viewport.zoom_at(viewport.zoom * 3.0, ScreenPoint::new(100.0, 80.0));

        let text = serde_json::to_string(&Saved::of(&canvas)).unwrap();
        let mut back = Canvas::new();
        serde_json::from_str::<Saved>(&text)
            .unwrap()
            .apply(&mut back);

        assert_eq!(back.view.mode, Mode::Scheme);
        assert_eq!(back.view.pair, Pair::SideBySide);
        assert_eq!(back.view.overlays, canvas.view.overlays);
        assert!(!back.view.snap.paper, "the switch that was turned off");
        assert!((back.view.snap.tolerance_px - 12.0).abs() < 1e-9);
        assert!(back.view.push_neighbours);
        let place = back.restore.expect("the place of the sheet");
        assert!(place.belongs_to(layout(), Pair::SideBySide));
        assert!(!place.belongs_to(layout(), Pair::Single));
        // Put on a surface of the same size, it lies where it lay.
        let mut viewport = Viewport::new(ScreenSize::new(800.0, 600.0));
        place.put(&mut viewport, ScreenSize::new(800.0, 600.0));
        let was = canvas.viewport.unwrap();
        assert!((viewport.zoom - was.zoom).abs() < 1e-9);
        assert!((viewport.pan.x - was.pan.x).abs() < 1e-6);
        assert!((viewport.pan.y - was.pan.y).abs() < 1e-6);
    }

    #[test]
    fn the_centre_stays_when_the_surface_is_another_size() {
        let mut canvas = Canvas::new();
        shown(&mut canvas, Pair::Single);
        let was = canvas.viewport.unwrap();
        let centre = was.to_world(was.size.center());
        let place = Saved::of(&canvas).place.unwrap();
        let mut viewport = Viewport::new(ScreenSize::new(400.0, 300.0));
        place.put(&mut viewport, ScreenSize::new(400.0, 300.0));
        let now = viewport.to_world(viewport.size.center());
        assert!(
            Point::new(centre.x, centre.y).approx_eq(now),
            "{centre:?} {now:?}"
        );
        assert!((viewport.percent() - was.percent()).abs() < 1e-6);
    }

    #[test]
    fn a_window_that_never_showed_the_sheet_keeps_what_was_read() {
        let mut canvas = Canvas::new();
        shown(&mut canvas, Pair::Single);
        let saved = Saved::of(&canvas);
        let mut fresh = Canvas::new();
        saved.apply(&mut fresh);
        assert!(fresh.restore.is_some());
        assert_eq!(Saved::of(&fresh).place, saved.place);
    }

    #[test]
    fn what_is_not_valid_leaves_the_default() {
        let invalid = json!({
            "mode": "hologram",
            "pair": 3,
            "overlays": ["rulers", "sparkles"],
            "snap": { "guides": false, "tolerance_px": 1.0e9 },
            "place": {
                "layout": "00000000-0000-0000-0000-000000000007",
                "pair": "single",
                "zoom_percent": 1.0e12,
                "centre": [0.0, 0.0]
            }
        });
        // A field of the wrong type spoils the window ...
        assert!(serde_json::from_value::<Saved>(invalid.clone()).is_err());
        // ... and what is the right type but not valid is dropped value by value.
        let mut value = invalid;
        value["pair"] = json!("diagonal");
        let saved: Saved = serde_json::from_value(value).unwrap();
        let mut canvas = Canvas::new();
        saved.apply(&mut canvas);
        let defaults = Canvas::new();
        assert_eq!(canvas.view.mode, defaults.view.mode);
        assert_eq!(canvas.view.pair, defaults.view.pair);
        assert_eq!(
            canvas.view.overlays,
            [Overlay::Rulers].into_iter().collect::<Overlays>(),
            "only the overlay that exists"
        );
        assert!(!canvas.view.snap.guides);
        assert!((canvas.view.snap.tolerance_px - TOLERANCE.1).abs() < 1e-9);
        assert!(
            canvas.restore.is_none(),
            "a zoom beyond the limits is no place"
        );
    }
}
