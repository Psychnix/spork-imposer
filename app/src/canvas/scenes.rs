// SPDX-License-Identifier: GPL-3.0-or-later

//! The scenes of the sheet a window shows, built from the session's slices (spec `canvas.md` 1
//! and 13). A scene is built once per revision of the sheet and the layout and is only drawn
//! from then on; while a newer revision loads, the old data stays on the screen.

use std::collections::HashMap;

use spork_canvas::Scene;
use spork_geom::Side;
use spork_model::job::{LogicalPage, PageKind};
use spork_model::{ImposedSheet, Issue, Layout, LayoutId, PageId, Product};
use spork_session::{Slice, SliceData, ViewState};

use super::window::Mode;
use crate::session::SliceStore;

/// How many pages of the pool one slice holds.
pub const POOL_CHUNK: u32 = 1000;

/// The first part of the page pool: the imposition pattern reads it to tell a template of
/// placeholders from a job with files, and the reader to know what its pages are.
#[must_use]
pub const fn pool() -> Slice {
    Slice::Pages {
        start: 0,
        count: POOL_CHUNK,
    }
}

/// The rest of the pool, in chunks of [`POOL_CHUNK`] pages, once the first part has said how many
/// pages there are. The window asks for all of them: a page is found by its id, and the pool does
/// not say where a page of a product lies.
#[must_use]
pub fn pool_slices(store: &SliceStore) -> Vec<Slice> {
    let Some(SliceData::Pages { total, .. }) = store.get(&pool()).and_then(|e| e.data.as_ref())
    else {
        return Vec::new();
    };
    (1..total.div_ceil(POOL_CHUNK))
        .map(|chunk| Slice::Pages {
            start: chunk * POOL_CHUNK,
            count: POOL_CHUNK,
        })
        .collect()
}

/// The pages of the pool that the window has loaded, by id.
#[must_use]
pub fn pool_pages(store: &SliceStore) -> HashMap<PageId, &LogicalPage> {
    let mut pages = HashMap::new();
    for slice in std::iter::once(pool()).chain(pool_slices(store)) {
        if let Some(SliceData::Pages { pages: chunk, .. }) =
            store.get(&slice).and_then(|entry| entry.data.as_ref())
        {
            pages.extend(chunk.iter().map(|page| (page.id, page)));
        }
    }
    pages
}

/// The slices a window asks for in a mode that shows one sheet (spec 2, rows "Bogen",
/// "Ausschießmuster" and "Ausgabevorschau") or the list of all of them ("Übersicht").
#[must_use]
pub fn slices_for(view: &ViewState, mode: Mode) -> Vec<Slice> {
    let Some(layout) = view.active_layout else {
        return if mode == Mode::Reader {
            vec![Slice::Products, pool()]
        } else {
            vec![Slice::Products]
        };
    };
    if mode == Mode::Overview {
        // The cells ask for their own sheets (`overview::State::wanted`).
        return vec![
            Slice::Layout { id: layout },
            Slice::Imposed { layout: None },
            Slice::Products,
        ];
    }
    if mode == Mode::Reader {
        // The pages come from the products and the pool; the sources of the pages on the
        // screen are asked for by the reader (`reader::State::wanted`).
        return vec![
            Slice::Layout { id: layout },
            Slice::Imposed { layout: None },
            Slice::Products,
            pool(),
        ];
    }
    let mut slices = vec![
        Slice::Layout { id: layout },
        Slice::Sheet {
            layout,
            index: view.active_sheet,
        },
        Slice::Imposed { layout: None },
        Slice::Products,
    ];
    if mode == Mode::Scheme {
        slices.push(pool());
    }
    slices
}

/// The number of pages of the part the sheet belongs to, when that part consists of placeholders
/// only (a template without files): its pages are then numbered "f" in the first half and "n",
/// "n−1", … in the second (spec 2). Blank pages count neither way; a page that is not in the
/// part of the pool the window has loaded so far makes the answer `None`.
#[must_use]
pub fn open_pages(store: &SliceStore, loaded: &Loaded<'_>) -> Option<u32> {
    let pages = pool_pages(store);
    let first = std::iter::once(&loaded.sheet.front)
        .chain(loaded.sheet.back.as_ref())
        .flat_map(|surface| surface.placements.iter())
        .find_map(|placement| placement.logical_page)?;
    let part = loaded
        .products
        .iter()
        .flat_map(|product| product.parts.iter())
        .find(|part| part.pages.iter().any(|page| *page == first))?;
    let mut placeholders = 0_u32;
    for id in &part.pages {
        match &pages.get(id)?.kind {
            PageKind::Placeholder { .. } => placeholders += 1,
            PageKind::Blank => {}
            PageKind::Content { .. } => return None,
        }
    }
    (placeholders > 0).then(|| u32::try_from(part.pages.len()).unwrap_or(u32::MAX))
}

/// What the store holds for the sheet that is shown.
#[derive(Clone, Copy, Debug)]
pub struct Loaded<'a> {
    /// The layout.
    pub layout: &'a Layout,
    /// The sheet.
    pub sheet: &'a ImposedSheet,
    /// The findings that name the sheet or a slot on it.
    pub issues: &'a [Issue],
    /// The products, once they are there.
    pub products: &'a [Product],
    /// Revision of the layout.
    pub layout_revision: u64,
    /// Revision of the sheet.
    pub sheet_revision: u64,
    /// The newest revision the layout is known to be right at.
    pub layout_valid: u64,
    /// The newest revision the sheet is known to be right at.
    pub sheet_valid: u64,
}

impl Loaded<'_> {
    /// The revision a gesture on these scenes must name: the newest at which both are known to
    /// be right, the smaller of the two. A gesture on an old state ends with `stale` instead of
    /// wrong values; an edit that left both alone (the title, the order of other pages) does
    /// not hold the revision back (spec 1, "Context füllen").
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.layout_valid.min(self.sheet_valid)
    }
}

/// The layout and the sheet of the view, if both are in the store. The data of a slice that is
/// out of date counts: it is what the screen shows until the new one arrives.
#[must_use]
pub fn load<'a>(store: &'a SliceStore, view: &ViewState) -> Option<Loaded<'a>> {
    let layout_id = view.active_layout?;
    let layout = store.get(&Slice::Layout { id: layout_id })?;
    let sheet = store.get(&Slice::Sheet {
        layout: layout_id,
        index: view.active_sheet,
    })?;
    let Some(SliceData::Layout {
        layout: shown_layout,
    }) = &layout.data
    else {
        return None;
    };
    let Some(SliceData::Sheet {
        sheet: shown_sheet,
        issues,
    }) = &sheet.data
    else {
        return None;
    };
    let products = match store.get(&Slice::Products).and_then(|e| e.data.as_ref()) {
        Some(SliceData::Products { products }) => products.as_slice(),
        _ => &[],
    };
    Some(Loaded {
        layout: shown_layout,
        sheet: shown_sheet,
        issues,
        products,
        layout_revision: layout.revision,
        sheet_revision: sheet.revision,
        layout_valid: layout.valid_at,
        sheet_valid: sheet.valid_at,
    })
}

/// What a set of scenes was built from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Built {
    layout: LayoutId,
    index: u32,
    layout_revision: u64,
    sheet_revision: u64,
}

/// The front and back scene of the shown sheet.
#[derive(Clone, Debug, Default)]
pub struct Scenes {
    built: Option<Built>,
    /// The front first, then the back if the sheet has one.
    list: Vec<Scene>,
    builds: u32,
}

impl Scenes {
    /// Brings the scenes up to date with `loaded`; they are built again only when the layout, the
    /// sheet or one of the revisions changed. Returns whether they were built.
    pub fn update(&mut self, loaded: &Loaded<'_>) -> bool {
        let now = Built {
            layout: loaded.layout.id,
            index: loaded.sheet.id.index,
            layout_revision: loaded.layout_revision,
            sheet_revision: loaded.sheet_revision,
        };
        if self.built == Some(now) {
            return false;
        }
        let guides = &loaded.layout.guides;
        self.list = [Side::Front, Side::Back]
            .into_iter()
            .filter_map(|side| Scene::build(loaded.sheet, side, guides))
            .collect();
        self.built = Some(now);
        self.builds += 1;
        true
    }

    /// Forgets the scenes (another document or no sheet).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The scene of a side, if the sheet has one.
    #[must_use]
    pub fn scene(&self, side: Side) -> Option<&Scene> {
        self.list.iter().find(|scene| scene.side == side)
    }

    /// The scenes of the sheet, the front first: what a gesture reads.
    #[must_use]
    pub fn all(&self) -> &[Scene] {
        &self.list
    }

    /// Whether the sheet has a back of its own.
    #[must_use]
    pub fn has_back(&self) -> bool {
        self.scene(Side::Back).is_some()
    }

    /// How often the scenes were built; the test that the frames do not rebuild them reads it.
    #[must_use]
    pub fn builds(&self) -> u32 {
        self.builds
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use spork_model::PageId;
    use spork_model::job::{LogicalPage, PageAdjust};
    use spork_session::{Changes, SliceData, ViewState};

    use super::*;
    use crate::canvas::testing::store_of;

    #[test]
    fn a_window_asks_for_the_layout_the_sheet_and_the_products() {
        let (_, view) = store_of("booklet-saddle-16");
        let layout = view.active_layout.expect("the booklet has a layout");
        let sheet = vec![
            Slice::Layout { id: layout },
            Slice::Sheet { layout, index: 0 },
            Slice::Imposed { layout: None },
            Slice::Products,
        ];
        assert_eq!(slices_for(&view, Mode::Sheet), sheet);
        assert_eq!(
            slices_for(&ViewState::default(), Mode::Sheet),
            vec![Slice::Products]
        );
        // The imposition pattern also reads the pages, to tell a template from a job with files.
        let mut scheme = sheet;
        scheme.push(pool());
        assert_eq!(slices_for(&view, Mode::Scheme), scheme);
        // The reader asks for no sheet either: it reads the products and the pool of pages.
        assert_eq!(
            slices_for(&view, Mode::Reader),
            vec![
                Slice::Layout { id: layout },
                Slice::Imposed { layout: None },
                Slice::Products,
                pool(),
            ]
        );
        assert_eq!(
            slices_for(&ViewState::default(), Mode::Reader),
            vec![Slice::Products, pool()]
        );
        // The overview asks for no sheet of its own: only the cells that are on the screen do.
        assert_eq!(
            slices_for(&view, Mode::Overview),
            vec![
                Slice::Layout { id: layout },
                Slice::Imposed { layout: None },
                Slice::Products,
            ]
        );
    }

    /// Puts the chunk of the pool that starts at `start` into `store`, in a job of `total` pages.
    fn put_pool_chunk(store: &mut SliceStore, start: u32, total: u32) {
        let slice = Slice::Pages {
            start,
            count: POOL_CHUNK,
        };
        let pages = (start..(start + POOL_CHUNK).min(total))
            .map(|n| LogicalPage {
                id: PageId(uuid::Uuid::from_u128(u128::from(n) + 1)),
                kind: PageKind::Blank,
                label: None,
                adjust: PageAdjust::default(),
            })
            .collect();
        store.want(&slice, Instant::now());
        let revision = store.highest_revision();
        store.apply(
            &slice,
            Ok((
                revision,
                SliceData::Pages {
                    total,
                    start,
                    pages,
                },
            )),
        );
    }

    #[test]
    fn a_pool_of_more_than_a_thousand_pages_is_read_in_chunks() {
        let mut store = SliceStore::new();
        // Nothing is known of the size of the pool before the first chunk is there.
        assert!(pool_slices(&store).is_empty());
        put_pool_chunk(&mut store, 0, 2_500);
        // The first chunk says how many there are: the other two are asked for.
        assert_eq!(
            pool_slices(&store),
            vec![
                Slice::Pages {
                    start: POOL_CHUNK,
                    count: POOL_CHUNK
                },
                Slice::Pages {
                    start: 2 * POOL_CHUNK,
                    count: POOL_CHUNK
                },
            ]
        );
        // A page of the third chunk is found once that chunk is in the store.
        let last = PageId(uuid::Uuid::from_u128(2_500));
        assert!(!pool_pages(&store).contains_key(&last));
        put_pool_chunk(&mut store, POOL_CHUNK, 2_500);
        put_pool_chunk(&mut store, 2 * POOL_CHUNK, 2_500);
        assert_eq!(pool_pages(&store).len(), 2_500);
        assert!(pool_pages(&store).contains_key(&last));
    }

    #[test]
    fn a_pool_that_fits_in_one_chunk_asks_for_no_more() {
        let mut store = SliceStore::new();
        put_pool_chunk(&mut store, 0, POOL_CHUNK);
        assert!(pool_slices(&store).is_empty());
        let (store, _) = store_of("booklet-saddle-16");
        assert!(pool_slices(&store).is_empty());
        assert_eq!(pool_pages(&store).len(), 16);
    }

    #[test]
    fn a_template_of_placeholders_is_numbered_open_and_a_job_with_files_is_not() {
        let (store, view) = store_of("template-booklet-16");
        let loaded = load(&store, &view).expect("the template has a sheet");
        assert_eq!(open_pages(&store, &loaded), Some(16));
        let (store, view) = store_of("booklet-saddle-16");
        let loaded = load(&store, &view).expect("the booklet has a sheet");
        assert_eq!(open_pages(&store, &loaded), None);
    }

    #[test]
    fn nothing_is_loaded_without_a_layout_and_a_sheet() {
        let (store, view) = store_of("empty");
        assert!(load(&store, &view).is_none());
        let (store, view) = store_of("booklet-saddle-16");
        let loaded = load(&store, &view).expect("layout and sheet are there");
        assert_eq!(loaded.layout.id, view.active_layout.unwrap());
        assert_eq!(loaded.sheet.id.index, 0);
        assert!(!loaded.products.is_empty());

        let mut bare = SliceStore::new();
        bare.want(&Slice::Products, Instant::now());
        assert!(load(&bare, &view).is_none());
    }

    #[test]
    fn the_scenes_are_built_once_per_revision() {
        let (store, view) = store_of("booklet-saddle-16");
        let loaded = load(&store, &view).unwrap();
        let mut scenes = Scenes::default();
        assert!(scenes.scene(Side::Front).is_none());
        assert!(scenes.update(&loaded));
        assert!(!scenes.update(&loaded));
        assert!(!scenes.update(&loaded));
        assert_eq!(scenes.builds(), 1);
        assert!(scenes.scene(Side::Front).is_some());
        assert!(scenes.has_back());
    }

    #[test]
    fn a_new_revision_a_new_sheet_or_a_cleared_window_builds_again() {
        let (store, view) = store_of("booklet-saddle-16");
        let loaded = load(&store, &view).unwrap();
        let mut scenes = Scenes::default();
        scenes.update(&loaded);

        let newer = Loaded {
            sheet_revision: loaded.sheet_revision + 1,
            ..loaded
        };
        assert!(scenes.update(&newer));
        let newer = Loaded {
            layout_revision: loaded.layout_revision + 1,
            ..newer
        };
        assert!(scenes.update(&newer));
        assert_eq!(scenes.builds(), 3);

        scenes.clear();
        assert!(scenes.scene(Side::Front).is_none());
        assert!(scenes.update(&newer));
        assert_eq!(scenes.builds(), 1);
    }

    #[test]
    fn a_gesture_names_the_older_of_the_two_revisions() {
        let (store, view) = store_of("booklet-saddle-16");
        let loaded = load(&store, &view).unwrap();
        let mixed = Loaded {
            layout_valid: 7,
            sheet_valid: 5,
            ..loaded
        };
        assert_eq!(mixed.revision(), 5);
    }

    #[test]
    fn an_edit_elsewhere_moves_the_revision_a_gesture_names_without_building_the_scenes_again() {
        let (mut store, view) = store_of("booklet-saddle-16");
        let layout = view.active_layout.unwrap();
        let mut scenes = Scenes::default();
        let first = load(&store, &view).unwrap();
        scenes.update(&first);
        let (before, layout_revision, sheet_revision) = (
            first.revision(),
            first.layout_revision,
            first.sheet_revision,
        );
        let after = before + 1;

        // The title changed: the layout and its sheet are as they were.
        store.job_changed(
            after,
            &Changes {
                meta: true,
                ..Changes::default()
            },
        );
        // The engine has not said so yet: its sheet may still differ.
        assert_eq!(load(&store, &view).unwrap().revision(), before);
        store.imposed_changed(after, &[]);
        let loaded = load(&store, &view).unwrap();
        assert_eq!(loaded.revision(), after, "the next gesture names it");
        assert_eq!(loaded.layout_revision, layout_revision);
        assert_eq!(loaded.sheet_revision, sheet_revision);
        assert!(!scenes.update(&loaded), "the scenes are those of before");

        // An edit of this layout: its data are those of the old revision until the new ones come.
        let newest = after + 1;
        store.job_changed(
            newest,
            &Changes {
                layouts: vec![layout],
                ..Changes::default()
            },
        );
        store.imposed_changed(newest, &[layout]);
        assert_eq!(load(&store, &view).unwrap().revision(), after);
    }

    #[test]
    fn the_old_data_stays_while_a_slice_is_out_of_date() {
        let (mut store, view) = store_of("booklet-saddle-16");
        let layout = view.active_layout.unwrap();
        let sheet = Slice::Sheet { layout, index: 0 };
        // The engine announces a new imposition: the sheet is out of date until it is fetched.
        store.imposed_changed(99, &[layout]);
        let entry = store.get(&sheet).expect("the sheet");
        assert_eq!(entry.state, crate::session::SliceState::Stale);
        assert!(matches!(entry.data, Some(SliceData::Sheet { .. })));
        assert!(load(&store, &view).is_some());
    }
}
