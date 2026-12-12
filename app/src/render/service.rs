// SPDX-License-Identifier: GPL-3.0-or-later

//! The tile service: what the canvas asks for in a frame, and what it can draw (spec
//! `ui/canvas` 3).
//!
//! Once per frame the canvas hands in a [`Frame`]: the pages that are visible with the size they
//! need on the screen, the pages of the next and previous sheet, and the pages of the page
//! panel. The service answers with a [`Drawing`] for every visible page: the pieces that exist,
//! the best level available for each part of the page, and the state for the placeholder when
//! there is nothing yet.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};

use super::disk::DiskCache;
use super::key::{Sha, TileKey};
use super::level::{self, PixelRect};
use super::pool::{Backend, Failure, Job, MAX_OPEN, Outcome, Pool, Wake, default_size};
use super::queue::{Class, Queue, Want};
use super::ram::RamCache;

/// Most pixel bytes sent to the graphics card in one frame; one image is always sent, so a
/// large one cannot starve.
pub const UPLOAD_BUDGET: usize = 8 * 1024 * 1024;

/// How often the index of the disk cache is written.
const INDEX_EVERY: Duration = Duration::from_secs(60);

/// The sizes of the caches, from the settings `render_cache_mb` and `disk_cache_mb`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Memory for textures in megabytes.
    pub ram_mb: usize,
    /// Disk for the cache in megabytes; 0 switches the disk cache off.
    pub disk_mb: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            ram_mb: 512,
            disk_mb: 2048,
        }
    }
}

/// A page of a PDF source.
#[derive(Clone, Debug, PartialEq)]
pub struct PageInfo {
    /// Checksum of the file.
    pub source: Sha,
    /// The file.
    pub path: PathBuf,
    /// Password of the file, if it has one.
    pub password: Option<String>,
    /// Page index from 0.
    pub index: u32,
    /// Size of the page as the worker renders it, in points (the crop box, turned by
    /// `/Rotate`).
    pub size_pt: (f32, f32),
}

/// A part of a page in fractions of its size, from the top left; `0..=1` is the whole page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    /// Left.
    pub x0: f64,
    /// Top.
    pub y0: f64,
    /// Right.
    pub x1: f64,
    /// Bottom.
    pub y1: f64,
}

impl Region {
    /// The whole page.
    pub const WHOLE: Self = Self {
        x0: 0.0,
        y0: 0.0,
        x1: 1.0,
        y1: 1.0,
    };

    fn intersect(self, other: Self) -> Option<Self> {
        let r = Self {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        };
        (r.x1 > r.x0 && r.y1 > r.y0).then_some(r)
    }
}

/// A page the canvas shows.
#[derive(Clone, Debug)]
pub struct Visible {
    /// The page.
    pub page: Arc<PageInfo>,
    /// The longest edge of the page on the screen in physical pixels (`level::needed_edge`).
    pub needed_edge: f64,
    /// The part of the page that is on the screen.
    pub region: Region,
    /// Distance of the page from the centre of the canvas; nearer pages are rendered first.
    pub distance: f64,
}

/// What a window wants for one frame.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    /// The pages on the screen.
    pub visible: Vec<Visible>,
    /// The pages of the next and the previous sheet.
    pub neighbours: Vec<Arc<PageInfo>>,
    /// The pages of the page panel.
    pub panel: Vec<Arc<PageInfo>>,
}

/// A piece of a page image on a texture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    /// The texture.
    pub texture: TextureId,
    /// The part of the page the piece shows.
    pub region: Region,
    /// The part of the texture that holds it, in fractions from the top left.
    pub uv: Region,
    /// The level of the image the piece comes from.
    pub level: u8,
}

/// Why a page has no image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Some image is there or on its way.
    Loading,
    /// This page could not be rendered (canvas text `canvas-render-failed`).
    Failed(Failure),
    /// No page can be rendered, PDFium is missing or the worker does not start
    /// (`canvas-render-unavailable`).
    Unavailable(String),
}

/// What to draw for a visible page.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    /// The pieces, the best level available for each part of the visible region first
    /// replaced by the exact level where it exists. Empty: draw the placeholder.
    pub pieces: Vec<Piece>,
    /// The state, for the text of the placeholder.
    pub status: Status,
}

type PageKey = (Sha, u32);

/// The service of one window.
pub struct TileService {
    ctx: Context,
    pool: Pool,
    disk: Arc<DiskCache>,
    ram: RamCache<TextureHandle>,
    queue: Queue,
    /// Answers waiting to be sent to the graphics card.
    incoming: VecDeque<(TileKey, ColorImage)>,
    /// Size of the whole page image, as the worker reported it.
    grids: HashMap<(Sha, u32, u8), (u32, u32)>,
    sources: HashMap<Sha, (PathBuf, Option<String>)>,
    failed: HashMap<PageKey, Failure>,
    /// Failures nobody has been told about yet.
    unreported: Vec<(PageKey, Failure)>,
    unavailable: Option<String>,
    last_index_save: Instant,
    /// The sizes of the caches now.
    limits: Limits,
}

impl std::fmt::Debug for TileService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TileService")
            .field("pool", &self.pool)
            .field("textures", &self.ram.len())
            .field("waiting", &self.queue.waiting())
            .finish_non_exhaustive()
    }
}

impl TileService {
    /// A service with `workers` worker threads (`pool::default_size` for the machine) that
    /// keeps its disk cache below `cache_dir`.
    #[must_use]
    pub fn new(
        ctx: &Context,
        backend: &Arc<dyn Backend>,
        cache_dir: &std::path::Path,
        limits: Limits,
        workers: usize,
    ) -> Self {
        Self::with_open_limit(ctx, backend, cache_dir, limits, workers, MAX_OPEN)
    }

    /// Like [`TileService::new`] with the number of documents each worker keeps open.
    #[must_use]
    pub fn with_open_limit(
        ctx: &Context,
        backend: &Arc<dyn Backend>,
        cache_dir: &std::path::Path,
        limits: Limits,
        workers: usize,
        max_open: usize,
    ) -> Self {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let disk = Arc::new(DiskCache::open(
            cache_dir,
            limits.disk_mb * 1024 * 1024,
            now,
        ));
        let wake_ctx = ctx.clone();
        let pool = Pool::new(
            backend,
            &disk,
            workers,
            max_open,
            &(Arc::new(move || wake_ctx.request_repaint()) as Wake),
        );
        Self {
            ctx: ctx.clone(),
            pool,
            disk,
            ram: RamCache::new(limits.ram_mb * 1024 * 1024),
            queue: Queue::new(),
            incoming: VecDeque::new(),
            grids: HashMap::new(),
            sources: HashMap::new(),
            failed: HashMap::new(),
            unreported: Vec::new(),
            unavailable: None,
            last_index_save: Instant::now(),
            limits,
        }
    }

    /// The number of workers for this machine.
    #[must_use]
    pub fn default_workers() -> usize {
        default_size(
            std::thread::available_parallelism()
                .map(std::num::NonZero::get)
                .unwrap_or(1),
        )
    }

    /// The size in pixels of a page image a worker has reported, of the smallest level that is
    /// known: the shape of the page as it is really rendered.
    #[must_use]
    pub fn page_shape(&self, page: &PageInfo) -> Option<(u32, u32)> {
        (0..=level::MAX_LEVEL)
            .find_map(|level| {
                self.grids
                    .get(&(page.source.clone(), page.index, level))
                    .copied()
            })
            .filter(|(w, h)| *w > 0 && *h > 0)
    }

    /// Why nothing can be rendered, when that is so (the status bar shows it for good).
    #[must_use]
    pub fn unavailable(&self) -> Option<&str> {
        self.unavailable.as_deref()
    }

    /// The sizes of the caches now.
    #[must_use]
    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Changes the sizes of the caches. Memory above the new size goes with the next frame (what
    /// is on the screen stays), the disk is trimmed at once, and `0` switches it off.
    pub fn set_limits(&mut self, limits: Limits) {
        self.limits = limits;
        self.ram.set_limit(limits.ram_mb * 1024 * 1024);
        self.disk.set_limit(limits.disk_mb * 1024 * 1024);
    }

    /// Empties the memory and the disk and forgets what failed ("clear cache").
    pub fn clear_caches(&mut self) {
        self.ram.clear();
        self.disk.clear();
        self.incoming.clear();
        self.queue.clear_waiting();
        self.failed.clear();
    }

    /// The sources were checked: pages that failed are asked for again.
    pub fn sources_checked(&mut self) {
        self.failed.clear();
    }

    /// The failures nobody has been told about yet, once each: file and page for the toast.
    pub fn take_failures(&mut self) -> Vec<(PathBuf, u32, Failure)> {
        std::mem::take(&mut self.unreported)
            .into_iter()
            .map(|((source, page), failure)| {
                let path = self.sources.get(&source).map(|s| s.0.clone());
                (path.unwrap_or_default(), page, failure)
            })
            .collect()
    }

    /// Number of textures held.
    #[must_use]
    pub fn textures(&self) -> usize {
        self.ram.len()
    }

    /// Bytes of textures held.
    #[must_use]
    pub fn texture_bytes(&self) -> usize {
        self.ram.bytes()
    }

    /// Whether images are being rendered or wait for it.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.queue.waiting() > 0 || self.queue.running() > 0 || !self.incoming.is_empty()
    }

    /// One frame: takes the answers that arrived, sends images to the graphics card within the
    /// budget, orders new requests, and returns what to draw for every visible page (in the order
    /// of `frame.visible`).
    pub fn frame(&mut self, frame: &Frame) -> Vec<Drawing> {
        self.receive();
        self.upload();
        for page in frame
            .visible
            .iter()
            .map(|v| &v.page)
            .chain(&frame.neighbours)
            .chain(&frame.panel)
        {
            // The newest page info wins: a corrected password or a file that moved (same
            // checksum, other place) has to reach the next request.
            match self.sources.get_mut(&page.source) {
                Some(known) if known.0 != page.path || known.1 != page.password => {
                    *known = (page.path.clone(), page.password.clone());
                }
                Some(_) => {}
                None => {
                    self.sources.insert(
                        page.source.clone(),
                        (page.path.clone(), page.password.clone()),
                    );
                }
            }
        }
        let (drawings, mut in_use) = self.draw(frame);
        self.order(frame, &mut in_use);
        self.dispatch();
        self.ram.evict(&in_use);
        if self.last_index_save.elapsed() >= INDEX_EVERY {
            self.disk.save_index();
            self.last_index_save = Instant::now();
        }
        drawings
    }

    fn receive(&mut self) {
        for outcome in self.pool.poll() {
            match outcome {
                Outcome::Image {
                    key, image, full, ..
                } => {
                    self.queue.finished(&key);
                    if let Some(full) = full {
                        self.grids
                            .insert((key.source.clone(), key.page, key.level), full);
                    }
                    self.incoming.push_back((key, image));
                }
                Outcome::Failed { key, failure } => {
                    self.queue.finished(&key);
                    if let Failure::Unavailable(message) = &failure {
                        self.unavailable = Some(message.clone());
                        continue;
                    }
                    let page = (key.source, key.page);
                    if self.failed.insert(page.clone(), failure.clone()).is_none() {
                        self.unreported.push((page, failure));
                    }
                }
            }
        }
    }

    fn upload(&mut self) {
        let mut sent = 0;
        while let Some((key, image)) = self.incoming.front() {
            let bytes = image.width() * image.height() * 4;
            if sent > 0 && sent + bytes > UPLOAD_BUDGET {
                break;
            }
            sent += bytes;
            let name = format!("tile-{}-{}", key.page, key.file_stem());
            let Some((key, image)) = self.incoming.pop_front() else {
                break;
            };
            let texture = self.ctx.load_texture(name, image, TextureOptions::LINEAR);
            self.ram.insert(key, texture, bytes);
        }
        // What is left goes out in the next frame. Every worker may be done already, and then
        // nothing else would wake the interface.
        if !self.incoming.is_empty() {
            self.ctx.request_repaint();
        }
    }

    /// The size of the page image of `level`: as reported by a worker, else computed.
    fn size_of(&self, page: &PageInfo, level: u8) -> (u32, u32) {
        self.grids
            .get(&(page.source.clone(), page.index, level))
            .copied()
            .unwrap_or_else(|| level::image_size(page.size_pt.0, page.size_pt.1, level))
    }

    fn key(page: &PageInfo, level: u8, col: u32, row: u32) -> TileKey {
        TileKey::new(page.source.clone(), page.index, level, col, row)
    }

    /// The tiles `(col, row)` of `level` that cover `region`.
    fn tiles(&self, page: &PageInfo, level: u8, region: Region) -> Vec<(u32, u32)> {
        let size = self.size_of(page, level);
        let (w, h) = (f64::from(size.0), f64::from(size.1));
        level::tiles_in(
            level,
            size,
            PixelRect {
                x0: region.x0 * w,
                y0: region.y0 * h,
                x1: region.x1 * w,
                y1: region.y1 * h,
            },
        )
    }

    /// The part of the page that tile `(col, row)` of `level` covers.
    fn tile_region(&self, page: &PageInfo, level: u8, col: u32, row: u32) -> Region {
        if !level::is_tiled(level) {
            return Region::WHOLE;
        }
        let size = self.size_of(page, level);
        let (w, h) = (f64::from(size.0), f64::from(size.1));
        let tile = f64::from(spork_render::TILE_SIZE);
        Region {
            x0: f64::from(col) * tile / w,
            y0: f64::from(row) * tile / h,
            x1: ((f64::from(col) + 1.0) * tile).min(w) / w,
            y1: ((f64::from(row) + 1.0) * tile).min(h) / h,
        }
    }

    fn draw(&mut self, frame: &Frame) -> (Vec<Drawing>, HashSet<TileKey>) {
        let mut in_use = HashSet::new();
        let drawings = frame
            .visible
            .iter()
            .map(|visible| self.draw_page(visible, &mut in_use))
            .collect();
        (drawings, in_use)
    }

    fn draw_page(&mut self, visible: &Visible, in_use: &mut HashSet<TileKey>) -> Drawing {
        let page = &*visible.page;
        let wanted = level::level_for(visible.needed_edge);
        let mut pieces = Vec::new();
        for (col, row) in self.tiles(page, wanted, visible.region) {
            let region = self.tile_region(page, wanted, col, row);
            if let Some(piece) = self.piece(page, wanted, col, row, region, in_use) {
                pieces.push(piece);
            }
        }
        // Even the smallest image of the page is on screen as a start, whatever the zoom.
        if pieces.is_empty()
            && let Some(piece) = self.piece(page, 0, 0, 0, Region::WHOLE, in_use)
        {
            pieces.push(piece);
        }
        let status = if let Some(message) = &self.unavailable {
            Status::Unavailable(message.clone())
        } else if let Some(failure) = self.failed.get(&(page.source.clone(), page.index)) {
            Status::Failed(failure.clone())
        } else {
            Status::Loading
        };
        Drawing { pieces, status }
    }

    /// The image of `(level, col, row)` for `region`, or the best smaller level that has the
    /// part.
    fn piece(
        &mut self,
        page: &PageInfo,
        level: u8,
        col: u32,
        row: u32,
        region: Region,
        in_use: &mut HashSet<TileKey>,
    ) -> Option<Piece> {
        let centre = (
            f64::midpoint(region.x0, region.x1),
            f64::midpoint(region.y0, region.y1),
        );
        for l in (0..=level).rev() {
            let (c, r) = if l == level {
                (col, row)
            } else {
                // The tile of the smaller level that holds the middle of the region.
                let probe = Region {
                    x0: centre.0,
                    y0: centre.1,
                    x1: centre.0 + 1e-9,
                    y1: centre.1 + 1e-9,
                };
                self.tiles(page, l, probe)
                    .first()
                    .copied()
                    .unwrap_or((0, 0))
            };
            let key = Self::key(page, l, c, r);
            let covers = self.tile_region(page, l, c, r);
            let Some(texture) = self.ram.get(&key).map(TextureHandle::id) else {
                continue;
            };
            let Some(shown) = covers.intersect(region) else {
                continue;
            };
            in_use.insert(key);
            let (cw, ch) = (covers.x1 - covers.x0, covers.y1 - covers.y0);
            return Some(Piece {
                texture,
                region: shown,
                uv: Region {
                    x0: (shown.x0 - covers.x0) / cw,
                    y0: (shown.y0 - covers.y0) / ch,
                    x1: (shown.x1 - covers.x0) / cw,
                    y1: (shown.y1 - covers.y0) / ch,
                },
                level: l,
            });
        }
        None
    }

    /// Whether `key` is neither there nor on its way, and its page has not failed.
    fn missing(&self, key: &TileKey) -> bool {
        !self.ram.contains(key)
            && !self.incoming.iter().any(|(k, _)| k == key)
            && !self.failed.contains_key(&(key.source.clone(), key.page))
    }

    /// Queues what the frame needs. Prefetched images that fit in the room the drawn ones leave
    /// are added to `keep`; the others are not asked for, since they would be dropped right
    /// after their upload and asked for again in the next frame.
    fn order(&mut self, frame: &Frame, keep: &mut HashSet<TileKey>) {
        let mut wants = Vec::new();
        if self.unavailable.is_none() {
            for visible in &frame.visible {
                let page = &*visible.page;
                let wanted = level::level_for(visible.needed_edge);
                let tiles = if wanted > 0 {
                    self.tiles(page, wanted, visible.region)
                } else {
                    Vec::new()
                };
                // The smallest image is the stand-in until the needed ones are there. When they
                // all are, it is not asked for again: under memory pressure it is the first to
                // go, and asking for it would never end.
                let covered = !tiles.is_empty()
                    && tiles
                        .iter()
                        .all(|&(col, row)| !self.missing(&Self::key(page, wanted, col, row)));
                let base = Self::key(page, 0, 0, 0);
                if !covered && self.missing(&base) {
                    wants.push(Want {
                        key: base,
                        class: Class::MissingBase,
                        distance: visible.distance,
                    });
                }
                for (col, row) in tiles {
                    let key = Self::key(page, wanted, col, row);
                    if self.missing(&key) {
                        wants.push(Want {
                            key,
                            class: Class::Needed,
                            distance: visible.distance,
                        });
                    }
                }
            }
            let drawn: usize = keep.iter().filter_map(|k| self.ram.bytes_of(k)).sum();
            let mut room = self.ram.limit().saturating_sub(drawn);
            for (pages, level, class) in [
                (&frame.neighbours, 0, Class::Neighbour),
                (&frame.panel, 1, Class::Panel),
            ] {
                for page in pages {
                    let key = Self::key(page, level, 0, 0);
                    let (width, height) = self.size_of(page, level);
                    let bytes = self
                        .ram
                        .bytes_of(&key)
                        .unwrap_or(width as usize * height as usize * 4);
                    if bytes > room {
                        continue;
                    }
                    room -= bytes;
                    if self.ram.contains(&key) {
                        keep.insert(key);
                    } else if self.missing(&key) {
                        wants.push(Want {
                            key,
                            class,
                            distance: 0.0,
                        });
                    }
                }
            }
        }
        self.queue.set_wanted(wants);
    }

    fn dispatch(&mut self) {
        while self.pool.idle() > 0 {
            let Some(want) = self.queue.take() else {
                break;
            };
            let Some((path, password)) = self.sources.get(&want.key.source).cloned() else {
                self.queue.finished(&want.key);
                continue;
            };
            let job = Job {
                key: want.key.clone(),
                path,
                password,
            };
            if !self.pool.submit(job) {
                self.queue.finished(&want.key);
                break;
            }
        }
    }
}

impl Drop for TileService {
    fn drop(&mut self) {
        self.disk.save_index();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::super::fake::{Fake, Log};
    use super::*;

    fn sha(digit: char) -> Sha {
        Sha::new(&digit.to_string().repeat(64)).expect("sha")
    }

    /// An A4 page of the file `file`, checksum `digit` repeated.
    fn page(digit: char, index: u32) -> Arc<PageInfo> {
        Arc::new(PageInfo {
            source: sha(digit),
            path: PathBuf::from(format!("{digit}.pdf")),
            password: None,
            index,
            size_pt: (595.28, 841.89),
        })
    }

    /// What a page of A4 needs at `zoom` times natural size on a screen of factor 1.
    fn needed(zoom: f64) -> f64 {
        level::needed_edge(841.89, 1.0, 96.0 / 72.0 * zoom, 1.0)
    }

    fn visible(page: &Arc<PageInfo>, zoom: f64, distance: f64) -> Visible {
        Visible {
            page: page.clone(),
            needed_edge: needed(zoom),
            region: Region::WHOLE,
            distance,
        }
    }

    fn service(
        log: &Arc<Log>,
        dir: &std::path::Path,
        workers: usize,
        limits: Limits,
    ) -> TileService {
        TileService::new(
            &Context::default(),
            &(Arc::new(Fake(log.clone())) as Arc<dyn Backend>),
            dir,
            limits,
            workers,
        )
    }

    fn limits() -> Limits {
        Limits {
            ram_mb: 64,
            disk_mb: 0,
        }
    }

    #[test]
    fn new_limits_reach_the_caches_of_a_service_that_exists() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        let mut service = service(
            &log,
            dir.path(),
            1,
            Limits {
                ram_mb: 64,
                disk_mb: 4,
            },
        );
        assert_eq!(service.limits().disk_mb, 4);
        assert!(!service.disk.is_off());
        let smaller = Limits {
            ram_mb: 16,
            disk_mb: 0,
        };
        service.set_limits(smaller);
        assert_eq!(service.limits(), smaller);
        assert_eq!(service.ram.limit(), 16 * 1024 * 1024);
        assert!(service.disk.is_off());
    }

    /// Runs frames until nothing is rendered or waiting, and returns the last drawings.
    fn settle(service: &mut TileService, frame: &Frame) -> Vec<Drawing> {
        let start = Instant::now();
        loop {
            let drawings = service.frame(frame);
            if !service.busy() {
                return drawings;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "hangs");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn one(page: &Arc<PageInfo>, zoom: f64) -> Frame {
        Frame {
            visible: vec![visible(page, zoom, 0.0)],
            ..Frame::default()
        }
    }

    #[test]
    fn a_page_is_a_placeholder_until_its_first_image_arrives() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        let mut service = service(&log, dir.path(), 1, limits());
        let a = page('a', 0);
        let first = service.frame(&one(&a, 1.0));
        assert!(first[0].pieces.is_empty(), "nothing is there yet");
        assert_eq!(first[0].status, Status::Loading);
        let done = settle(&mut service, &one(&a, 1.0));
        let pieces = &done[0].pieces;
        assert_eq!(pieces.len(), 1);
        // 100 % of an A4 page needs level 2, and that image is whole.
        assert_eq!(pieces[0].level, 2);
        assert_eq!(pieces[0].region, Region::WHOLE);
        assert_eq!(pieces[0].uv, Region::WHOLE);
        assert_eq!(service.textures(), 2, "level 0 and level 2");
    }

    #[test]
    fn the_level_follows_the_zoom() {
        let dir = tempfile::tempdir().expect("dir");
        for (zoom, edges) in [(0.25, vec![128, 512]), (1.0, vec![128, 2048])] {
            let log = Arc::new(Log::default());
            let mut service = service(&log, dir.path(), 1, limits());
            let a = page('a', 0);
            settle(&mut service, &one(&a, zoom));
            let mut seen: Vec<u32> = log.rendered.lock().unwrap().iter().map(|r| r.1).collect();
            seen.sort_unstable();
            assert_eq!(seen, edges, "zoom {zoom}");
        }
        // At 400 % the page is cut into tiles of level 4 (8192 px): 16 × 16 of them, of which
        // the visible quarter is asked for.
        let log = Arc::new(Log::default());
        let mut service = service(&log, dir.path(), 2, limits());
        let a = page('a', 0);
        let mut frame = one(&a, 4.0);
        frame.visible[0].region = Region {
            x0: 0.0,
            y0: 0.0,
            x1: 0.25,
            y1: 0.25,
        };
        let drawings = settle(&mut service, &frame);
        let rendered = log.rendered.lock().unwrap().clone();
        let tiles: Vec<_> = rendered.iter().filter(|r| r.1 == 8192).collect();
        assert!(!tiles.is_empty());
        assert!(tiles.iter().all(|r| r.2 < 4 && r.3 < 4), "{tiles:?}");
        assert!(rendered.iter().any(|r| r.1 == 128), "the base level");
        assert!(
            drawings[0].pieces.iter().all(|p| p.level == 4),
            "{drawings:?}"
        );
    }

    #[test]
    fn a_smaller_level_stands_in_until_the_needed_one_has_arrived() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        let mut service = service(&log, dir.path(), 1, limits());
        let a = page('a', 0);
        settle(&mut service, &one(&a, 0.25));
        // Zooming in to 100 % needs level 2, which is not there: level 1 is shown meanwhile.
        let zoomed = one(&a, 1.0);
        let at_once = service.frame(&zoomed);
        assert_eq!(at_once[0].pieces.len(), 1);
        assert_eq!(at_once[0].pieces[0].level, 1);
        let later = settle(&mut service, &zoomed);
        assert_eq!(later[0].pieces[0].level, 2);
    }

    #[test]
    fn a_page_that_fails_twice_says_so_once_and_is_not_asked_for_again() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        log.die_always.lock().unwrap().insert(1);
        let mut service = service(&log, dir.path(), 1, limits());
        let (good, bad) = (page('a', 0), page('a', 1));
        let frame = Frame {
            visible: vec![visible(&good, 0.25, 0.0), visible(&bad, 0.25, 1.0)],
            ..Frame::default()
        };
        let drawings = settle(&mut service, &frame);
        assert!(!drawings[0].pieces.is_empty());
        assert!(drawings[1].pieces.is_empty());
        assert_eq!(drawings[1].status, Status::Failed(Failure::Crashed));
        // The toast is for the page, once.
        let toasts = service.take_failures();
        assert_eq!(toasts.len(), 1);
        assert_eq!(
            (toasts[0].0.clone(), toasts[0].1),
            (PathBuf::from("a.pdf"), 1)
        );
        assert!(service.take_failures().is_empty());
        // Frames go on without another request for it.
        let started = log.started.load(Ordering::SeqCst);
        for _ in 0..5 {
            service.frame(&frame);
        }
        assert!(!service.busy());
        assert_eq!(log.started.load(Ordering::SeqCst), started);
        // After the sources were checked it is asked for again, and says so again.
        service.sources_checked();
        settle(&mut service, &frame);
        assert!(log.started.load(Ordering::SeqCst) > started);
        assert_eq!(service.take_failures().len(), 1);
    }

    #[test]
    fn without_pdfium_every_page_shows_the_unavailable_state() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        *log.cannot_start.lock().unwrap() = Some("PDFium is missing".to_owned());
        let mut service = service(&log, dir.path(), 2, limits());
        let (a, b) = (page('a', 0), page('b', 0));
        let frame = Frame {
            visible: vec![visible(&a, 1.0, 0.0), visible(&b, 1.0, 1.0)],
            ..Frame::default()
        };
        let drawings = settle(&mut service, &frame);
        for drawing in &drawings {
            assert!(drawing.pieces.is_empty());
            assert_eq!(
                drawing.status,
                Status::Unavailable("PDFium is missing".to_owned())
            );
        }
        assert_eq!(service.unavailable(), Some("PDFium is missing"));
        // No toast for each page, and no further requests.
        assert!(service.take_failures().is_empty());
        let before = log.started.load(Ordering::SeqCst);
        service.frame(&frame);
        assert!(!service.busy());
        assert_eq!(log.started.load(Ordering::SeqCst), before);
    }

    #[test]
    fn a_changed_checksum_means_new_images() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        let mut service = service(&log, dir.path(), 1, limits());
        let old = page('a', 0);
        settle(&mut service, &one(&old, 0.25));
        let count = log.rendered.lock().unwrap().len();
        // The same file name with another content: the old images do not count.
        let changed = Arc::new(PageInfo {
            source: sha('b'),
            ..(*old).clone()
        });
        let drawings = service.frame(&one(&changed, 0.25));
        assert!(drawings[0].pieces.is_empty());
        settle(&mut service, &one(&changed, 0.25));
        assert_eq!(log.rendered.lock().unwrap().len(), count * 2);
        // The unchanged file is still served from memory.
        settle(&mut service, &one(&old, 0.25));
        assert_eq!(log.rendered.lock().unwrap().len(), count * 2);
    }

    #[test]
    fn requests_go_out_visible_first_then_neighbours_then_the_panel() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        let mut service = service(&log, dir.path(), 1, limits());
        let (far, near, next, thumb) = (page('a', 0), page('a', 1), page('a', 2), page('a', 3));
        let frame = Frame {
            visible: vec![visible(&far, 0.25, 90.0), visible(&near, 0.25, 10.0)],
            neighbours: vec![next],
            panel: vec![thumb],
        };
        settle(&mut service, &frame);
        let order: Vec<(u32, u32)> = log
            .rendered
            .lock()
            .unwrap()
            .iter()
            .map(|r| (r.0, r.1))
            .collect();
        // Missing base images of what is visible, nearest first, then the level that is needed
        // (the near page first), then the neighbour, then the panel.
        assert_eq!(
            order,
            [(1, 128), (0, 128), (1, 512), (0, 512), (2, 128), (3, 512)]
        );
    }

    #[test]
    fn what_is_visible_stays_in_memory_beyond_the_limit() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        let mut service = service(
            &log,
            dir.path(),
            1,
            Limits {
                ram_mb: 0,
                disk_mb: 0,
            },
        );
        let (a, b) = (page('a', 0), page('a', 1));
        settle(&mut service, &one(&a, 0.25));
        // The limit is zero, so only what the frame draws stays.
        let drawings = service.frame(&one(&a, 0.25));
        assert!(!drawings[0].pieces.is_empty());
        assert!(service.textures() >= 1);
        // Page b takes over: a's images are not on the screen any more and go.
        settle(&mut service, &one(&b, 0.25));
        service.frame(&one(&b, 0.25));
        let held: HashSet<u32> = service.ram.entries_pages().into_iter().collect();
        assert_eq!(held, HashSet::from([1]));
    }

    #[test]
    fn a_still_view_asks_for_nothing_when_the_needed_images_cover_it() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        // No room for anything the frame does not draw: the level 0 image of the page goes
        // as soon as the needed level is there.
        let mut service = service(
            &log,
            dir.path(),
            1,
            Limits {
                ram_mb: 0,
                disk_mb: 0,
            },
        );
        let a = page('a', 0);
        let frame = one(&a, 1.0);
        let start = Instant::now();
        while service.frame(&frame)[0].pieces.first().map(|p| p.level) != Some(2) {
            assert!(start.elapsed() < Duration::from_secs(10), "hangs");
            std::thread::sleep(Duration::from_millis(1));
        }
        for _ in 0..20 {
            service.frame(&frame);
            std::thread::sleep(Duration::from_millis(2));
        }
        let rendered = log.rendered.lock().unwrap().len();
        for _ in 0..20 {
            service.frame(&frame);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(
            log.rendered.lock().unwrap().len(),
            rendered,
            "a view that does not change renders nothing more"
        );
        assert!(!service.busy());
    }

    #[test]
    fn a_corrected_password_and_a_moved_file_reach_the_worker() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        *log.password_needed.lock().unwrap() = Some("secret".to_owned());
        let mut service = service(&log, dir.path(), 1, limits());
        let wrong = Arc::new(PageInfo {
            password: Some("wrong".to_owned()),
            ..(*page('a', 0)).clone()
        });
        let drawings = settle(&mut service, &one(&wrong, 1.0));
        assert!(drawings[0].pieces.is_empty());
        assert!(matches!(drawings[0].status, Status::Failed(_)));
        // The file is the same (same checksum), but the right password came with the next
        // page info, and the sources were checked.
        service.sources_checked();
        let right = Arc::new(PageInfo {
            password: Some("secret".to_owned()),
            ..(*wrong).clone()
        });
        let drawings = settle(&mut service, &one(&right, 1.0));
        assert!(
            !drawings[0].pieces.is_empty(),
            "opened with the new password"
        );
        // The same file moved: the next page info names the new place.
        let moved = Arc::new(PageInfo {
            path: PathBuf::from("moved.pdf"),
            index: 1,
            ..(*right).clone()
        });
        let drawings = settle(&mut service, &one(&moved, 1.0));
        assert!(!drawings[0].pieces.is_empty());
        let opened = log.opened.lock().unwrap().clone();
        assert_eq!(opened.last().map(String::as_str), Some("moved.pdf"));
    }

    #[test]
    fn prefetch_that_cannot_stay_in_memory_is_not_asked_for_again() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        // What the frame draws fills the memory, so an image fetched ahead of time would be
        // dropped right after its upload and asked for in the next frame.
        let mut service = service(
            &log,
            dir.path(),
            1,
            Limits {
                ram_mb: 0,
                disk_mb: 0,
            },
        );
        let (a, b, c) = (page('a', 0), page('b', 0), page('c', 0));
        let frame = Frame {
            visible: vec![visible(&a, 1.0, 0.0)],
            neighbours: vec![b],
            panel: vec![c],
        };
        let start = Instant::now();
        while service.frame(&frame)[0].pieces.first().map(|p| p.level) != Some(2) {
            assert!(start.elapsed() < Duration::from_secs(10), "hangs");
            std::thread::sleep(Duration::from_millis(1));
        }
        for _ in 0..30 {
            service.frame(&frame);
            std::thread::sleep(Duration::from_millis(2));
        }
        let rendered = log.rendered.lock().unwrap().len();
        for _ in 0..30 {
            service.frame(&frame);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(
            log.rendered.lock().unwrap().len(),
            rendered,
            "a view that does not change renders nothing more"
        );
        assert!(!service.busy());
    }

    #[test]
    fn prefetch_stops_where_the_memory_is_full() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        log.full_size.store(true, Ordering::SeqCst);
        // 1 MB: the page on the screen (level 1, about 0.7 MB) leaves room for six of the
        // smallest images (47 KB each), not for eight.
        let mut service = service(
            &log,
            dir.path(),
            1,
            Limits {
                ram_mb: 1,
                disk_mb: 0,
            },
        );
        let a = page('a', 0);
        let neighbours: Vec<_> = ('1'..='8').map(|d| page(d, 0)).collect();
        let frame = Frame {
            visible: vec![visible(&a, 0.25, 0.0)],
            neighbours,
            panel: Vec::new(),
        };
        let start = Instant::now();
        loop {
            service.frame(&frame);
            if !service.busy() {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "hangs");
            std::thread::sleep(Duration::from_millis(1));
        }
        for _ in 0..30 {
            service.frame(&frame);
            std::thread::sleep(Duration::from_millis(2));
        }
        let rendered = log.rendered.lock().unwrap().len();
        for _ in 0..30 {
            service.frame(&frame);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(
            log.rendered.lock().unwrap().len(),
            rendered,
            "a view that does not change renders nothing more"
        );
        assert!(!service.busy());
        // What fits was fetched: the page and six neighbours (the base of the page as well).
        assert!(
            service.texture_bytes() <= 1024 * 1024,
            "{}",
            service.texture_bytes()
        );
    }

    #[test]
    fn images_left_over_after_the_budget_ask_for_another_frame() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        let repaints = Arc::new(AtomicUsize::new(0));
        let ctx = Context::default();
        {
            let repaints = repaints.clone();
            ctx.set_request_repaint_callback(move |_| {
                repaints.fetch_add(1, Ordering::SeqCst);
            });
        }
        let mut service = TileService::new(
            &ctx,
            &(Arc::new(Fake(log.clone())) as Arc<dyn Backend>),
            dir.path(),
            limits(),
            1,
        );
        for i in 0..3 {
            let image = ColorImage::filled([1024, 768], egui::Color32::WHITE);
            service
                .incoming
                .push_back((TileKey::new(sha('a'), i, 0, 0, 0), image));
        }
        service.frame(&Frame::default());
        assert_eq!(service.textures(), 2);
        assert!(
            repaints.load(Ordering::SeqCst) > 0,
            "one image is left; nothing else would wake the interface"
        );
        // The last one goes out and nothing is left to ask for.
        let before = repaints.load(Ordering::SeqCst);
        service.frame(&Frame::default());
        assert_eq!(service.textures(), 3);
        assert_eq!(repaints.load(Ordering::SeqCst), before);
    }

    #[test]
    fn answers_are_sent_to_the_graphics_card_within_the_budget() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        let mut service = service(&log, dir.path(), 1, limits());
        // Three images of 3 MB: two fit in 8 MB, the third comes in the next frame.
        for i in 0..3 {
            let image = ColorImage::filled([1024, 768], egui::Color32::WHITE);
            service
                .incoming
                .push_back((TileKey::new(sha('a'), i, 0, 0, 0), image));
        }
        service.frame(&Frame::default());
        assert_eq!(service.textures(), 2);
        service.frame(&Frame::default());
        assert_eq!(service.textures(), 3);
        // One image larger than the budget still goes out, alone.
        service.incoming.push_back((
            TileKey::new(sha('a'), 9, 0, 0, 0),
            ColorImage::filled([2048, 2048], egui::Color32::WHITE),
        ));
        service.frame(&Frame::default());
        assert_eq!(service.textures(), 4);
    }
}
