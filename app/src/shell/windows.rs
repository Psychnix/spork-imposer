// SPDX-License-Identifier: GPL-3.0-or-later

//! Windows of their own (`docs/specs/ui/shell.md` 3 and 10): the popouts of panels and the
//! second windows of a document.
//!
//! This is the model: which windows there are, how they are named and where they open. The shell
//! draws them (`Shell::window_ui`) and the application hands them to the window system as
//! deferred viewports (ADR-0013).

use egui::{ViewportBuilder, ViewportId, ViewportInfo};
use spork_session::DocId;

use crate::panels::PanelId;
use crate::workspaces::defaults;
use crate::workspaces::model::Workspace;

/// The smallest size of a window of its own, in points.
pub const MIN_SIZE: [f32; 2] = [320.0, 200.0];
/// Where and how big a second window opens when nothing says otherwise: `[x, y, width, height]`.
pub const SECOND_RECT: [f32; 4] = [200.0, 150.0, 1000.0, 700.0];
/// No coordinate or edge beyond this is believed.
const LIMIT: f32 = 30_000.0;

/// Which window.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// The window of panels of a workspace, named by its first panel.
    Popout {
        /// The workspace the window belongs to.
        workspace: String,
        /// The first panel of the window.
        panel: PanelId,
    },
    /// A further window of a document ("window 2", "window 3" …).
    Second {
        /// The document.
        doc: DocId,
        /// The number of the window; the one of the main window is 1.
        number: u32,
    },
}

impl Key {
    /// The id the window system knows the window by.
    #[must_use]
    pub fn viewport(&self) -> ViewportId {
        ViewportId::from_hash_of(("spork-window", self))
    }
}

/// Where a further window of a document lies (spec `files.md` 15.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    /// Position of the window and size with its frame, `[x, y, width, height]` in logical points.
    pub rect: [f32; 4],
    /// Size of the content in logical points: what the window is opened with.
    pub inner: [f32; 2],
    /// Pixels per logical point of its screen.
    pub ppp: f32,
    /// The window is maximised; position and size stay those of the normal window.
    pub maximized: bool,
}

impl Default for Geometry {
    fn default() -> Self {
        let [_, _, width, height] = SECOND_RECT;
        Self {
            rect: SECOND_RECT,
            inner: [width, height],
            ppp: 1.0,
            maximized: false,
        }
    }
}

impl Geometry {
    /// What the builder opens the window with: the position, and the size of the content.
    #[must_use]
    pub fn opening(&self) -> [f32; 4] {
        [self.rect[0], self.rect[1], self.inner[0], self.inner[1]]
    }

    /// The same window with the outer rectangle `rect`: the content changes by as much.
    #[must_use]
    pub fn moved_to(self, rect: [f32; 4]) -> Self {
        Self {
            rect,
            inner: [
                self.inner[0] + (rect[2] - self.rect[2]),
                self.inner[1] + (rect[3] - self.rect[3]),
            ],
            ..self
        }
    }

    /// Takes over what the window reports, in the points the builder takes (the interface scale
    /// `zoom` stretches what it reports). A maximised window keeps the place of the normal one;
    /// what cannot be used leaves what was there.
    pub fn update(&mut self, info: &ViewportInfo, zoom: f32) {
        if let Some(maximized) = info.maximized {
            self.maximized = maximized;
        }
        if let Some(ppp) = info
            .native_pixels_per_point
            .filter(|ppp| ppp.is_finite() && *ppp > 0.0)
        {
            self.ppp = ppp;
        }
        if let Some([x, y, width, height]) = read_rect(info, zoom)
            && let Some(outer) = info.outer_rect
        {
            self.rect = [x, y, outer.width() * zoom, outer.height() * zoom];
            self.inner = [width, height];
        }
    }
}

/// A further window of a document with its own layout (`shell.md` 10: the canvas, and the panels
/// that are moved to it). It is saved with the state of its document and comes back with it
/// (`files.md` 15.1).
#[derive(Clone, Debug)]
pub struct Second {
    /// The document the window shows.
    pub doc: DocId,
    /// The number in the title.
    pub number: u32,
    /// The layout of the window.
    pub layout: Workspace,
    /// The window shows its canvas alone (`view.focus_mode`); each window has its own.
    pub focus_mode: bool,
    /// Where the window lies.
    pub geometry: Geometry,
}

impl Second {
    /// A window with the canvas alone.
    #[must_use]
    pub fn new(doc: DocId, number: u32) -> Self {
        Self {
            doc,
            number,
            // The id of the layout names the dock to egui: the document is part of it, so two
            // documents with a "window 2" each do not share what egui keeps for a dock.
            layout: defaults::canvas_only(&format!("window-{}-{number}", doc.0)),
            focus_mode: false,
            geometry: Geometry::default(),
        }
    }

    /// The key of the window.
    #[must_use]
    pub fn key(&self) -> Key {
        Key::Second {
            doc: self.doc,
            number: self.number,
        }
    }
}

/// The number for the next window of a document: the first one from 2 on that is not taken, so a
/// closed "window 2" is the next one again.
#[must_use]
pub fn next_number(taken: impl IntoIterator<Item = u32>) -> u32 {
    let taken: Vec<u32> = taken.into_iter().collect();
    (2..).find(|n| !taken.contains(n)).unwrap_or(2)
}

/// What a window opens with. The values a file holds are checked: a position that is no
/// position is left to the window system, a size below the minimum rises to it.
#[must_use]
pub fn builder(title: &str, rect: [f32; 4]) -> ViewportBuilder {
    let [x, y, width, height] = rect;
    let sane = |v: f32| v.is_finite() && v.abs() <= LIMIT;
    let builder = ViewportBuilder::default()
        .with_title(title)
        .with_app_id("spork-imposer")
        .with_min_inner_size(MIN_SIZE)
        .with_inner_size([
            if sane(width) {
                width.max(MIN_SIZE[0])
            } else {
                520.0
            },
            if sane(height) {
                height.max(MIN_SIZE[1])
            } else {
                420.0
            },
        ]);
    if sane(x) && sane(y) {
        builder.with_position([x, y])
    } else {
        builder
    }
}

/// The place and size a window reports, in the points the builder takes (the interface scale
/// `zoom` stretches what the window reports). `None` while the window is maximised, minimised or
/// full screen, or when it reports nothing usable.
#[must_use]
pub fn read_rect(info: &ViewportInfo, zoom: f32) -> Option<[f32; 4]> {
    let normal = !info.maximized.unwrap_or(false)
        && !info.fullscreen.unwrap_or(false)
        && !info.minimized.unwrap_or(false);
    if !normal || !zoom.is_finite() || zoom <= 0.0 {
        return None;
    }
    let (inner, outer) = (info.inner_rect?, info.outer_rect?);
    let rect = [
        outer.min.x * zoom,
        outer.min.y * zoom,
        inner.width() * zoom,
        inner.height() * zoom,
    ];
    let sane = rect.iter().all(|v| v.is_finite() && v.abs() <= LIMIT);
    (sane && rect[2] >= MIN_SIZE[0] && rect[3] >= MIN_SIZE[1]).then_some(rect)
}

/// Whether two rectangles are the same window place (the system rounds to whole pixels).
#[must_use]
pub fn same_place(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1.0)
}

#[cfg(test)]
mod tests {
    use egui::{Rect, pos2, vec2};

    use super::*;

    fn info(maximized: bool) -> ViewportInfo {
        ViewportInfo {
            inner_rect: Some(Rect::from_min_size(pos2(101.0, 130.0), vec2(500.0, 400.0))),
            outer_rect: Some(Rect::from_min_size(pos2(100.0, 100.0), vec2(502.0, 431.0))),
            maximized: Some(maximized),
            ..ViewportInfo::default()
        }
    }

    #[test]
    fn the_number_is_the_first_free_one_from_two() {
        assert_eq!(next_number([]), 2);
        assert_eq!(next_number([2]), 3);
        assert_eq!(next_number([2, 3, 5]), 4);
        assert_eq!(next_number([3]), 2, "a closed window 2 is free again");
    }

    #[test]
    fn two_documents_with_a_window_2_have_layouts_with_ids_of_their_own() {
        let a = Second::new(DocId(1), 2).layout.id;
        let b = Second::new(DocId(2), 2).layout.id;
        assert_ne!(a, b);
        assert_ne!(a, Second::new(DocId(1), 3).layout.id);
    }

    #[test]
    fn a_window_has_its_own_id_for_each_panel_workspace_and_document() {
        let popout = |workspace: &str, panel| Key::Popout {
            workspace: workspace.to_owned(),
            panel,
        };
        let a = popout("impose", PanelId::History).viewport();
        assert_eq!(a, popout("impose", PanelId::History).viewport());
        assert_ne!(a, popout("impose", PanelId::Issues).viewport());
        assert_ne!(a, popout("marks", PanelId::History).viewport());
        let second = |doc, number| {
            Key::Second {
                doc: DocId(doc),
                number,
            }
            .viewport()
        };
        assert_eq!(second(1, 2), second(1, 2));
        assert_ne!(second(1, 2), second(2, 2));
        assert_ne!(second(1, 2), second(1, 3));
        assert_ne!(second(1, 2), a);
    }

    #[test]
    fn a_second_window_starts_with_the_canvas_alone() {
        let window = Second::new(DocId(7), 2);
        assert_eq!(window.layout.open_panels(), vec![PanelId::Canvas]);
        assert_eq!(
            window.key(),
            Key::Second {
                doc: DocId(7),
                number: 2
            }
        );
    }

    #[test]
    fn the_reported_place_is_taken_over_with_the_interface_scale_removed() {
        let rect = read_rect(&info(false), 1.25).unwrap();
        assert_eq!(rect, [125.0, 125.0, 625.0, 500.0]);
        assert_eq!(
            read_rect(&info(true), 1.0),
            None,
            "a maximised window keeps its old place"
        );
        assert_eq!(read_rect(&ViewportInfo::default(), 1.0), None);
        assert_eq!(read_rect(&info(false), 0.0), None);
    }

    #[test]
    fn a_window_that_is_maximised_keeps_the_place_of_the_normal_one() {
        let mut geometry = Geometry::default();
        let mut normal = info(false);
        normal.native_pixels_per_point = Some(1.5);
        geometry.update(&normal, 1.0);
        assert_eq!(geometry.rect, [100.0, 100.0, 502.0, 431.0]);
        assert_eq!(geometry.inner, [500.0, 400.0]);
        assert_eq!((geometry.ppp, geometry.maximized), (1.5, false));
        geometry.update(&info(true), 1.0);
        assert!(geometry.maximized);
        assert_eq!(geometry.rect, [100.0, 100.0, 502.0, 431.0]);
        let smaller = geometry.moved_to([0.0, 0.0, 402.0, 431.0]);
        assert_eq!(smaller.opening(), [0.0, 0.0, 400.0, 400.0]);
    }

    #[test]
    fn a_place_that_is_no_place_is_left_to_the_window_system() {
        let at = |b: &ViewportBuilder| b.position;
        assert!(at(&builder("t", [10.0, 20.0, 400.0, 300.0])).is_some());
        assert!(at(&builder("t", [f32::NAN, 20.0, 400.0, 300.0])).is_none());
        assert!(at(&builder("t", [1.0e9, 20.0, 400.0, 300.0])).is_none());
        let small = builder("t", [0.0, 0.0, 10.0, 10.0]);
        assert_eq!(small.inner_size, Some(vec2(MIN_SIZE[0], MIN_SIZE[1])));
        let broken = builder("t", [0.0, 0.0, f32::NAN, f32::INFINITY]);
        assert_eq!(broken.inner_size, Some(vec2(520.0, 420.0)));
    }

    #[test]
    fn the_same_place_ignores_the_rounding_of_the_system() {
        assert!(same_place([1.0, 2.0, 3.0, 4.0], [1.4, 2.0, 3.0, 3.6]));
        assert!(!same_place([1.0, 2.0, 3.0, 4.0], [3.0, 2.0, 3.0, 4.0]));
    }
}
