// SPDX-License-Identifier: GPL-3.0-or-later

//! The pages of a sheet as the tile service needs them (spec `canvas.md` 3.2): which page of
//! which file each placement shows, how large its image must be on the screen and which part of
//! it is visible. The result of a frame is mapped back to the placements for the painter.

use std::collections::HashMap;
use std::sync::Arc;

use spork_canvas::{Panel, Viewport};
use spork_geom::{Point, Rect};
use spork_model::SourceId;
use spork_model::analysis::{PageMeta, SourceMeta};
use spork_model::imposed::{Placement, SourcePage, Surface};
use spork_model::job::{BoxChoice, PageAdjust, SourceDoc, SourceKind, SourceStatus, SpreadHalf};
use spork_session::{Slice, SliceData};

use super::bleed;
use super::paint::{PageImage, Shown};
use super::scenes::Loaded;
use crate::render::key::Sha;
use crate::render::level;
use crate::render::service::{Drawing, Frame, PageInfo, Region, Visible};
use crate::session::SliceStore;

/// The slices a window needs besides the sheet: the sources and, for each source on the sheet,
/// its analysis (page boxes).
#[must_use]
pub fn slices_for(loaded: &Loaded<'_>) -> Vec<Slice> {
    slices_of(std::iter::once(&loaded.sheet.front).chain(loaded.sheet.back.as_ref()))
}

/// The same for any sides: the sources and the analysis of each source used on one of them.
#[must_use]
pub fn slices_of<'a>(surfaces: impl IntoIterator<Item = &'a Surface>) -> Vec<Slice> {
    let mut sources: Vec<SourceId> = Vec::new();
    for surface in surfaces {
        for placement in &surface.placements {
            if let Some(page) = placement.source
                && !sources.contains(&page.source)
            {
                sources.push(page.source);
            }
        }
    }
    std::iter::once(Slice::Sources)
        .chain(sources.into_iter().map(|source| Slice::Analysis { source }))
        .collect()
}

/// The files and the page boxes of the sources on the sheet.
#[derive(Debug)]
pub struct Pages<'a> {
    sources: &'a [SourceDoc],
    metas: HashMap<SourceId, &'a SourceMeta>,
    infos: HashMap<(SourceId, u32), Arc<PageInfo>>,
}

impl<'a> Pages<'a> {
    /// What the store holds about the sources of the sheet that is shown.
    #[must_use]
    pub fn new(store: &'a SliceStore, loaded: &Loaded<'_>) -> Self {
        Self::of(store, &slices_for(loaded))
    }

    /// What the store holds about the sources among `slices` (from [`slices_of`]).
    #[must_use]
    pub fn of(store: &'a SliceStore, slices: &[Slice]) -> Self {
        let sources = match store.get(&Slice::Sources).and_then(|e| e.data.as_ref()) {
            Some(SliceData::Sources { sources }) => sources.as_slice(),
            _ => &[],
        };
        let mut metas = HashMap::new();
        for slice in slices {
            let Slice::Analysis { source } = slice else {
                continue;
            };
            if let Some(entry) = store.get(slice)
                && let Some(SliceData::Analysis { meta, .. }) = &entry.data
            {
                metas.insert(*source, &**meta);
            }
        }
        Self {
            sources,
            metas,
            infos: HashMap::new(),
        }
    }

    /// The file of a source.
    #[must_use]
    pub fn source(&self, id: SourceId) -> Option<&'a SourceDoc> {
        self.sources.iter().find(|s| s.id == id)
    }

    /// The name of the file of a source, for the labels.
    #[must_use]
    pub fn file_name(&self, id: SourceId) -> Option<String> {
        let doc = self.source(id)?;
        let path = doc.path_rel.as_deref().unwrap_or(&doc.path_abs);
        std::path::Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
    }

    /// What the analysis says about a source page, once it is there.
    #[must_use]
    pub fn page_meta(&self, page: SourcePage) -> Option<&'a PageMeta> {
        self.metas
            .get(&page.source)?
            .pages
            .get(page.page_index as usize)
    }

    /// Where the image of a source page lies, once its analysis is there.
    #[must_use]
    pub fn image(&self, page: SourcePage) -> Option<PageImage> {
        let meta = self.metas.get(&page.source)?;
        let boxes = meta.pages.get(page.page_index as usize)?.boxes;
        let effective = boxes.effective();
        Some(PageImage {
            rect: effective.crop,
            // `effective` only uses a positive user unit, so the inverse exists.
            to_raw: effective
                .to_page
                .inverse()
                .unwrap_or(spork_geom::Transform::IDENTITY),
        })
    }

    /// The part of the image of a source page that a logical page with `adjust` shows: all of
    /// it, or one half of it for the half of a split spread (`pages.split_spreads`). The image
    /// is cut at the middle of the trimmed page, the way the engine cuts the trim for the
    /// imposition (`PageFrame::of_source`); what lies beyond the trim stays
    /// with its half.
    #[must_use]
    pub fn part(&self, page: SourcePage, adjust: &PageAdjust) -> Option<Part> {
        let meta = self.metas.get(&page.source)?;
        let boxes = meta.pages.get(page.page_index as usize)?.boxes;
        let effective = boxes.effective();
        let image = effective.crop;
        let (w, h) = (image.width(), image.height());
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let (x0, x1) = match adjust.spread_half {
            None => (image.x0, image.x1),
            Some(half) => {
                let trim = match &adjust.trim_source {
                    BoxChoice::Trim => effective.trim,
                    BoxChoice::Crop => effective.crop,
                    BoxChoice::Media => effective.media,
                    BoxChoice::Art => effective.art,
                    BoxChoice::Custom { rect } => rect.to_pt(),
                };
                let middle = ((trim.x0 + trim.x1) / 2.0).clamp(image.x0, image.x1);
                match half {
                    SpreadHalf::Left => (image.x0, middle),
                    SpreadHalf::Right => (middle, image.x1),
                }
            }
        };
        (x1 > x0).then(|| Part {
            size: (x1 - x0, h),
            of: Region {
                x0: (x0 - image.x0) / w,
                y0: 0.0,
                x1: (x1 - image.x0) / w,
                y1: 1.0,
            },
        })
    }

    /// The request for a page of a PDF source that exists and can be read.
    pub(super) fn info(&mut self, page: SourcePage) -> Option<Arc<PageInfo>> {
        if let Some(info) = self.infos.get(&(page.source, page.page_index)) {
            return Some(Arc::clone(info));
        }
        let doc = self.source(page.source)?;
        if doc.kind != SourceKind::Pdf || doc.status == SourceStatus::Missing {
            return None;
        }
        let image = self.image(page)?;
        let info = Arc::new(PageInfo {
            source: Sha::new(&doc.sha256)?,
            path: doc.path_abs.clone().into(),
            // The password comes from the keychain and is added by the session client (M12).
            password: None,
            index: page.page_index,
            size_pt: (image.rect.width() as f32, image.rect.height() as f32),
        });
        self.infos
            .insert((page.source, page.page_index), Arc::clone(&info));
        Some(info)
    }

    /// Whether the file of a placement's source is missing.
    fn missing(&self, placement: &Placement) -> bool {
        placement
            .source
            .and_then(|page| self.source(page.source))
            .is_some_and(|doc| doc.status == SourceStatus::Missing)
    }
}

/// The part of the image of a source page a logical page shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    /// The size of the part, in points.
    pub size: (f64, f64),
    /// The part, in fractions of the whole image from its top left.
    pub of: Region,
}

/// Which placement a visible page of the frame belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    /// Index of the side in the list of panels.
    pub side: usize,
    /// Index in `surface.placements`.
    pub placement: usize,
}

/// What a window asks of the tile service in one frame.
#[derive(Clone, Debug, Default)]
pub struct Wanted {
    /// The pages on the screen.
    pub frame: Frame,
    /// For each entry of `frame.visible`, its placement.
    pub at: Vec<At>,
}

/// The part of the page image that is on the screen, from the top left in fractions; `None`
/// when none is.
fn visible_region(to_world: spork_geom::Transform, rect: Rect, visible: Rect) -> Option<Region> {
    let inverse = to_world.inverse()?;
    let r = inverse.apply_rect(visible);
    let (w, h) = (rect.width(), rect.height());
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let region = Region {
        x0: ((r.x0 - rect.x0) / w).max(0.0),
        y0: ((rect.y1 - r.y1) / h).max(0.0),
        x1: ((r.x1 - rect.x0) / w).min(1.0),
        y1: ((rect.y1 - r.y0) / h).min(1.0),
    };
    (region.x1 > region.x0 && region.y1 > region.y0).then_some(region)
}

/// The part of the page image that is on the screen through any drawing of the page (see
/// [`bleed::drawn`]); a drawing that shows a strip of the sheet only counts for what lies in it.
fn visible_in_layers(
    placement: &Placement,
    panel: &Panel,
    image: PageImage,
    visible: Rect,
) -> Option<Region> {
    bleed::drawn(placement)
        .into_iter()
        .filter_map(|(ctm, area)| {
            let seen = match area {
                Some(corners) => {
                    let world = corners.map(|p| panel.transform.apply(p));
                    let (min, max) = world.iter().fold((world[0], world[0]), |(lo, hi), p| {
                        (
                            Point::new(lo.x.min(p.x), lo.y.min(p.y)),
                            Point::new(hi.x.max(p.x), hi.y.max(p.y)),
                        )
                    });
                    visible.intersect(Rect::new(min.x, min.y, max.x, max.y))?
                }
                None => visible,
            };
            let to_world = image.to_raw.then(ctm).then(panel.transform);
            visible_region(to_world, image.rect, seen)
        })
        .reduce(|a, b| Region {
            x0: a.x0.min(b.x0),
            y0: a.y0.min(b.y0),
            x1: a.x1.max(b.x1),
            y1: a.y1.max(b.y1),
        })
}

/// The pages of `sides` that are on the screen, with the size each needs. A page that is out of
/// view or whose analysis has not arrived is left out.
#[must_use]
pub fn wanted(
    pages: &mut Pages<'_>,
    sides: &[(Panel, &Surface)],
    viewport: &Viewport,
    pixels_per_point: f32,
) -> Wanted {
    let mut out = Wanted::default();
    let visible = viewport.visible();
    let centre = viewport.size.center();
    for (side, (panel, surface)) in sides.iter().enumerate() {
        for (index, placement) in surface.placements.iter().enumerate() {
            let Some(source) = placement.source else {
                continue;
            };
            let Some(info) = pages.info(source) else {
                continue;
            };
            let Some(image) = pages.image(source) else {
                continue;
            };
            let to_world = image.to_raw.then(placement.ctm).then(panel.transform);
            // The page is drawn once for the placement and, with generated bleed, again in each
            // strip around it: the part of the image any of them shows is on the screen.
            let Some(region) = visible_in_layers(placement, panel, image, visible) else {
                continue;
            };
            let origin = to_world.apply(Point::new(image.rect.x0, image.rect.y0));
            let along_x = to_world.apply(Point::new(image.rect.x0 + 1.0, image.rect.y0));
            let scale = (along_x.x - origin.x).hypot(along_x.y - origin.y);
            let longest = f64::from(info.size_pt.0.max(info.size_pt.1));
            let needed =
                level::needed_edge(longest, scale, viewport.zoom, f64::from(pixels_per_point));
            let middle = to_world.apply(image.rect.center());
            let on_screen = viewport.to_screen(middle);
            out.frame.visible.push(Visible {
                page: info,
                needed_edge: needed,
                region,
                distance: on_screen.distance(centre),
            });
            out.at.push(At {
                side,
                placement: index,
            });
        }
    }
    out
}

/// What each placement of each side shows, from the answer of the tile service for `wanted`
/// (`drawings` in the order of `wanted.frame.visible`).
#[must_use]
pub fn shown<'a>(
    pages: &Pages<'_>,
    sides: &[(Panel, &Surface)],
    wanted: &Wanted,
    drawings: &'a [Drawing],
) -> Vec<Vec<Option<Shown<'a>>>> {
    let mut out: Vec<Vec<Option<Shown<'a>>>> = sides
        .iter()
        .map(|(_, surface)| vec![None; surface.placements.len()])
        .collect();
    for (side, (_, surface)) in sides.iter().enumerate() {
        for (index, placement) in surface.placements.iter().enumerate() {
            if pages.missing(placement) {
                out[side][index] = Some(Shown::Missing);
            }
        }
    }
    for (at, drawing) in wanted.at.iter().zip(drawings) {
        let Some(placement) = sides
            .get(at.side)
            .and_then(|(_, s)| s.placements.get(at.placement))
        else {
            continue;
        };
        let Some(image) = placement.source.and_then(|page| pages.image(page)) else {
            continue;
        };
        out[at.side][at.placement] = Some(Shown::Image { drawing, image });
    }
    out
}

#[cfg(test)]
mod tests {
    use spork_canvas::{Arrangement, ScreenSize, SideMode};
    use spork_session::ViewState;

    use super::*;
    use crate::canvas::scenes;
    use crate::canvas::testing::{booklet, store_of};
    use crate::render::service::Status;

    fn setup() -> (SliceStore, ViewState, Viewport) {
        let (store, view) = booklet();
        let loaded = scenes::load(&store, &view).unwrap();
        let size = ScreenSize::new(800.0, 600.0);
        let arrangement = Arrangement::new(
            loaded.sheet.paper_rect,
            loaded.sheet.work_style,
            true,
            SideMode::Front,
            size,
            24.0,
        );
        let mut viewport = Viewport::new(size);
        viewport.fit(arrangement.bounds, 24.0);
        (store, view, viewport)
    }

    #[test]
    fn a_window_also_asks_for_the_sources_and_their_analyses() {
        let (store, view) = booklet();
        let loaded = scenes::load(&store, &view).unwrap();
        let slices = slices_for(&loaded);
        assert_eq!(slices[0], Slice::Sources);
        assert_eq!(slices.len(), 2, "one source on the sheet: {slices:?}");
        assert!(matches!(slices[1], Slice::Analysis { .. }));
    }

    #[test]
    fn every_page_on_the_screen_is_asked_for_once_with_the_edge_it_needs() {
        let (store, view, viewport) = setup();
        let loaded = scenes::load(&store, &view).unwrap();
        let mut pages = Pages::new(&store, &loaded);
        let panel = Panel {
            side: spork_geom::Side::Front,
            transform: spork_geom::Transform::IDENTITY,
            faded: false,
        };
        let sides = [(panel, &loaded.sheet.front)];
        let wanted = wanted(&mut pages, &sides, &viewport, 1.0);
        assert_eq!(wanted.frame.visible.len(), 4);
        assert_eq!(wanted.at.len(), 4);
        // The sheet is fitted to 800 × 600 px, so an A5 page is a few hundred pixels long.
        for visible in &wanted.frame.visible {
            assert!(
                (100.0..800.0).contains(&visible.needed_edge),
                "{}",
                visible.needed_edge
            );
            assert_eq!(visible.region, Region::WHOLE);
        }
        // Twice the screen factor, twice the edge.
        let twice = super::wanted(&mut pages, &sides, &viewport, 2.0);
        let first = wanted.frame.visible[0].needed_edge;
        assert!((twice.frame.visible[0].needed_edge - 2.0 * first).abs() < 1e-6);
    }

    #[test]
    fn zooming_in_asks_for_a_larger_edge_and_only_the_visible_part() {
        let (store, view, mut viewport) = setup();
        let loaded = scenes::load(&store, &view).unwrap();
        let mut pages = Pages::new(&store, &loaded);
        let panel = Panel {
            side: spork_geom::Side::Front,
            transform: spork_geom::Transform::IDENTITY,
            faded: false,
        };
        let sides = [(panel, &loaded.sheet.front)];
        let before = wanted(&mut pages, &sides, &viewport, 1.0);
        let anchor = viewport.size.center();
        viewport.zoom_at(viewport.zoom * 8.0, anchor);
        let after = wanted(&mut pages, &sides, &viewport, 1.0);
        assert!(after.frame.visible.len() <= before.frame.visible.len());
        let page = &after.frame.visible[0];
        assert!(page.needed_edge > before.frame.visible[0].needed_edge * 4.0);
        // The middle of the sheet is zoomed in on: every page is cut at an edge.
        assert!(
            after
                .frame
                .visible
                .iter()
                .all(|v| v.region != Region::WHOLE),
            "{:?}",
            after
                .frame
                .visible
                .iter()
                .map(|v| v.region)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn half_of_a_spread_shows_half_of_the_image() {
        use spork_model::job::SpreadHalf;

        let (store, view) = booklet();
        let loaded = scenes::load(&store, &view).unwrap();
        let pages = Pages::new(&store, &loaded);
        let page = loaded.sheet.front.placements[0].source.unwrap();
        let whole = pages.part(page, &PageAdjust::default()).unwrap();
        assert_eq!(whole.of, Region::WHOLE);
        assert!((whole.size.0 - 419.53).abs() < 1e-6 && (whole.size.1 - 595.28).abs() < 1e-6);

        let half = |side| {
            let adjust = PageAdjust {
                spread_half: Some(side),
                ..PageAdjust::default()
            };
            pages.part(page, &adjust).unwrap()
        };
        // The page has no trim box of its own: the middle of the page is the cut.
        let (left, right) = (half(SpreadHalf::Left), half(SpreadHalf::Right));
        assert_eq!(
            left.of,
            Region {
                x0: 0.0,
                y0: 0.0,
                x1: 0.5,
                y1: 1.0
            }
        );
        assert_eq!(
            right.of,
            Region {
                x0: 0.5,
                y0: 0.0,
                x1: 1.0,
                y1: 1.0
            }
        );
        assert!((left.size.0 - 419.53 / 2.0).abs() < 1e-6, "{:?}", left.size);
        assert!((left.size.1 - 595.28).abs() < 1e-6);
        assert_eq!(left.size, right.size);
    }

    #[test]
    fn a_page_without_analysis_or_with_a_missing_file_is_not_asked_for() {
        let (store, view) = store_of("booklet-saddle-16");
        let loaded = scenes::load(&store, &view).unwrap();
        let mut pages = Pages::new(&store, &loaded);
        let panel = Panel {
            side: spork_geom::Side::Front,
            transform: spork_geom::Transform::IDENTITY,
            faded: false,
        };
        let sides = [(panel, &loaded.sheet.front)];
        let (_, _, viewport) = setup();
        // The recording has no analysis: nothing to ask, nothing to show yet.
        let none = wanted(&mut pages, &sides, &viewport, 1.0);
        assert!(none.frame.visible.is_empty());
        let drawings: Vec<Drawing> = Vec::new();
        let shown = shown(&pages, &sides, &none, &drawings);
        assert!(shown[0].iter().all(Option::is_none));
    }

    #[test]
    fn the_answer_of_the_service_goes_back_to_the_right_placement() {
        let (store, view, viewport) = setup();
        let loaded = scenes::load(&store, &view).unwrap();
        let mut pages = Pages::new(&store, &loaded);
        let panel = Panel {
            side: spork_geom::Side::Front,
            transform: spork_geom::Transform::IDENTITY,
            faded: false,
        };
        let sides = [(panel, &loaded.sheet.front)];
        let asked = wanted(&mut pages, &sides, &viewport, 1.0);
        let drawings: Vec<Drawing> = (0..asked.at.len())
            .map(|i| Drawing {
                pieces: Vec::new(),
                status: if i == 2 {
                    Status::Failed(crate::render::pool::Failure::Crashed)
                } else {
                    Status::Loading
                },
            })
            .collect();
        let shown = shown(&pages, &sides, &asked, &drawings);
        for (i, at) in asked.at.iter().enumerate() {
            match shown[at.side][at.placement] {
                Some(Shown::Image { drawing, .. }) => assert_eq!(drawing, &drawings[i]),
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn a_missing_file_is_shown_as_missing_and_never_asked_for() {
        let (mut store, view, viewport) = setup();
        let sources = match store.get(&Slice::Sources).and_then(|e| e.data.clone()) {
            Some(SliceData::Sources { mut sources }) => {
                sources[0].status = SourceStatus::Missing;
                sources
            }
            _ => panic!("sources"),
        };
        let revision = store.highest_revision();
        store.apply(
            &Slice::Sources,
            Ok((revision, SliceData::Sources { sources })),
        );
        let loaded = scenes::load(&store, &view).unwrap();
        let mut pages = Pages::new(&store, &loaded);
        let panel = Panel {
            side: spork_geom::Side::Front,
            transform: spork_geom::Transform::IDENTITY,
            faded: false,
        };
        let sides = [(panel, &loaded.sheet.front)];
        let asked = wanted(&mut pages, &sides, &viewport, 1.0);
        assert!(asked.frame.visible.is_empty());
        let shown = shown(&pages, &sides, &asked, &[]);
        assert!(shown[0].iter().all(|s| matches!(s, Some(Shown::Missing))));
    }

    #[test]
    fn a_view_that_lies_in_a_strip_of_generated_bleed_still_asks_for_the_page() {
        use spork_geom::Insets;
        use spork_model::imposed::BleedGen;
        use spork_model::job::BleedMode;

        let (store, view, mut viewport) = setup();
        let loaded = scenes::load(&store, &view).unwrap();
        let mut pages = Pages::new(&store, &loaded);
        let panel = Panel {
            side: spork_geom::Side::Front,
            transform: spork_geom::Transform::IDENTITY,
            faded: false,
        };
        let mut surface = loaded.sheet.front.clone();
        // The trim is where the image of the page lies: the recording has a bit of margin.
        let trim = surface.placements[0]
            .ctm
            .apply_rect(Rect::new(0.0, 0.0, 419.53, 595.28));
        surface.placements[0].trim_rect = trim;
        surface.placements[0].generated_bleed = Some(BleedGen {
            mode: BleedMode::Mirror,
            insets: Insets {
                left: 10.0,
                right: 10.0,
                top: 10.0,
                bottom: 10.0,
            },
            frame: None,
        });
        // A few points of the left strip, next to the middle of the page: no part of the page
        // itself is on the screen, only what the output draws in the strip.
        let y = trim.center().y;
        viewport.fit(
            Rect::new(trim.x0 - 8.0, y - 3.0, trim.x0 - 2.0, y + 3.0),
            0.0,
        );
        assert!(viewport.visible().x1 < trim.x0);

        let plain = [(panel, &loaded.sheet.front)];
        let without = wanted(&mut pages, &plain, &viewport, 1.0);
        assert!(
            without.at.iter().all(|a| a.placement != 0),
            "a page without bleed is out of view"
        );

        let sides = [(panel, &surface)];
        let asked = wanted(&mut pages, &sides, &viewport, 1.0);
        let i = asked
            .at
            .iter()
            .position(|a| a.placement == 0)
            .expect("the strip shows the page, mirrored");
        let region = asked.frame.visible[i].region;
        // The strip mirrors the left edge of the page: what is that far outside the trim shows
        // what is that far inside it, at the middle of the height.
        let (width, seen) = (trim.width(), viewport.visible());
        assert!(
            (region.x0 - (trim.x0 - seen.x1) / width).abs() < 1e-6,
            "{region:?}"
        );
        assert!(
            (region.x1 - (trim.x0 - seen.x0) / width).abs() < 1e-6,
            "{region:?}"
        );
        assert!(region.y0 > 0.3 && region.y1 < 0.7, "{region:?}");
    }

    #[test]
    fn the_file_name_is_the_last_part_of_the_path() {
        let (store, view) = booklet();
        let loaded = scenes::load(&store, &view).unwrap();
        let pages = Pages::new(&store, &loaded);
        let id = pages.sources[0].id;
        assert_eq!(pages.file_name(id).as_deref(), Some("source.pdf"));
    }
}
