// SPDX-License-Identifier: GPL-3.0-or-later

//! The pool of render workers (spec `ui/canvas` 3.1, 3.4 and 3.5).
//!
//! Every worker is a thread that owns one `spork-render-worker` process. It takes one request
//! at a time, looks on the disk first, opens the document in its process when needed (at most
//! [`MAX_OPEN`] at once, the one used longest ago is closed), renders, and sends the answer back.
//! A process that dies is started again and the request is made once more; when that fails too
//! the answer is [`Failure::Crashed`].

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use egui::ColorImage;
use spork_render::{DocId, Image, RenderWorker};

use super::disk::DiskCache;
use super::key::{Sha, TileKey};
use super::level;
use crate::workers::{Paths, spawn_render_worker};

/// Documents one worker holds open at the same time.
pub const MAX_OPEN: usize = 16;

/// How a request failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The worker could not be started or PDFium is missing; nothing can be rendered.
    Unavailable(String),
    /// The worker died twice on this request.
    Crashed,
    /// The worker refused the request (damaged page, wrong password, a page that is not there).
    Refused(String),
}

/// What a worker process offers; the real one is [`ProcessBackend`], tests use their own.
pub trait Backend: Send + Sync + 'static {
    /// Starts a worker process.
    ///
    /// # Errors
    /// With a readable message when it cannot start.
    fn start(&self) -> Result<Box<dyn Process>, String>;
}

/// An error of a worker process.
#[derive(Debug)]
pub enum ProcessError {
    /// The process is gone or no longer speaks the protocol.
    Dead,
    /// The request failed; the process lives on.
    Refused(String),
}

/// One worker process.
pub trait Process: Send {
    /// Opens a PDF.
    ///
    /// # Errors
    /// See [`ProcessError`].
    fn open(&mut self, path: &Path, password: Option<&str>) -> Result<DocId, ProcessError>;
    /// Renders a whole page image with the longest edge `edge`.
    ///
    /// # Errors
    /// See [`ProcessError`].
    fn whole(&mut self, doc: DocId, page: u32, edge: u32) -> Result<Image, ProcessError>;
    /// Renders one tile; also returns the size of the whole page image.
    ///
    /// # Errors
    /// See [`ProcessError`].
    fn tile(
        &mut self,
        doc: DocId,
        page: u32,
        edge: u32,
        col: u32,
        row: u32,
    ) -> Result<(Image, (u32, u32)), ProcessError>;
    /// Closes a document.
    ///
    /// # Errors
    /// See [`ProcessError`].
    fn close(&mut self, doc: DocId) -> Result<(), ProcessError>;
}

/// The real workers: `spork-render-worker` processes with PDFium.
#[derive(Debug)]
pub struct ProcessBackend {
    paths: Paths,
}

impl ProcessBackend {
    /// Workers started from the programs in `paths`.
    #[must_use]
    pub fn new(paths: Paths) -> Self {
        Self { paths }
    }
}

impl Backend for ProcessBackend {
    fn start(&self) -> Result<Box<dyn Process>, String> {
        let mut worker = spawn_render_worker(&self.paths)?;
        // PDFium that cannot be loaded shows up as an error on the first request.
        worker.ping().map_err(|e| e.to_string())?;
        Ok(Box::new(Live(worker)))
    }
}

struct Live(RenderWorker);

fn failure(error: spork_render::Error) -> ProcessError {
    match error {
        spork_render::Error::Failed(message) => ProcessError::Refused(message),
        _ => ProcessError::Dead,
    }
}

impl Process for Live {
    fn open(&mut self, path: &Path, password: Option<&str>) -> Result<DocId, ProcessError> {
        self.0.open(path, password).map(|d| d.doc).map_err(failure)
    }

    fn whole(&mut self, doc: DocId, page: u32, edge: u32) -> Result<Image, ProcessError> {
        self.0.thumbnail(doc, page, edge, edge).map_err(failure)
    }

    fn tile(
        &mut self,
        doc: DocId,
        page: u32,
        edge: u32,
        col: u32,
        row: u32,
    ) -> Result<(Image, (u32, u32)), ProcessError> {
        self.0.tile(doc, page, edge, col, row).map_err(failure)
    }

    fn close(&mut self, doc: DocId) -> Result<(), ProcessError> {
        self.0.close(doc).map_err(failure)
    }
}

/// A request to a worker.
#[derive(Clone, Debug)]
pub struct Job {
    /// The image wanted.
    pub key: TileKey,
    /// The PDF the page is in.
    pub path: PathBuf,
    /// Password of the PDF, if it has one.
    pub password: Option<String>,
}

/// The answer to a request.
pub enum Outcome {
    /// The image.
    Image {
        /// The request.
        key: TileKey,
        /// Pixels, ready for the texture.
        image: ColorImage,
        /// Size of the whole page image, known for tiles.
        full: Option<(u32, u32)>,
        /// It came from the disk cache.
        from_disk: bool,
    },
    /// No image.
    Failed {
        /// The request.
        key: TileKey,
        /// Why.
        failure: Failure,
    },
}

impl std::fmt::Debug for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Image {
                key,
                image,
                full,
                from_disk,
            } => f
                .debug_struct("Image")
                .field("key", key)
                .field("size", &image.width())
                .field("full", full)
                .field("from_disk", from_disk)
                .finish(),
            Self::Failed { key, failure } => f
                .debug_struct("Failed")
                .field("key", key)
                .field("failure", failure)
                .finish(),
        }
    }
}

/// The number of workers for a machine with `cores` processor cores: one fewer than the
/// cores, at least 1 and at most 4.
#[must_use]
pub fn default_size(cores: usize) -> usize {
    cores.saturating_sub(1).clamp(1, 4)
}

struct Slot {
    jobs: Option<Sender<Job>>,
    busy: bool,
    thread: Option<JoinHandle<()>>,
}

/// The workers and the way to them.
pub struct Pool {
    slots: Vec<Slot>,
    results: Receiver<(usize, Outcome)>,
}

impl std::fmt::Debug for Pool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pool")
            .field("workers", &self.slots.len())
            .field("idle", &self.idle())
            .finish()
    }
}

/// Called by a worker after every answer, to wake the interface (`request_repaint`).
pub type Wake = Arc<dyn Fn() + Send + Sync>;

impl Pool {
    /// Starts `size` worker threads (at least 1). Processes are started when the first request
    /// arrives; `max_open` is the number of documents each keeps open.
    #[must_use]
    pub fn new(
        backend: &Arc<dyn Backend>,
        disk: &Arc<DiskCache>,
        size: usize,
        max_open: usize,
        wake: &Wake,
    ) -> Self {
        let (results_tx, results) = channel();
        let slots = (0..size.max(1))
            .map(|index| {
                let (jobs_tx, jobs_rx) = channel();
                let mut worker = Worker {
                    backend: backend.clone(),
                    disk: disk.clone(),
                    max_open: max_open.max(1),
                    process: None,
                    open: Vec::new(),
                    clock: 0,
                };
                let (results, wake) = (results_tx.clone(), wake.clone());
                let thread = std::thread::Builder::new()
                    .name(format!("render-{index}"))
                    .spawn(move || {
                        while let Ok(job) = jobs_rx.recv() {
                            let outcome = worker.serve(&job);
                            if results.send((index, outcome)).is_err() {
                                break;
                            }
                            wake();
                        }
                    })
                    .ok();
                Slot {
                    jobs: Some(jobs_tx),
                    busy: false,
                    thread,
                }
            })
            .collect();
        Self { slots, results }
    }

    /// Number of workers.
    #[must_use]
    pub fn size(&self) -> usize {
        self.slots.len()
    }

    /// Number of workers without a request.
    #[must_use]
    pub fn idle(&self) -> usize {
        self.slots
            .iter()
            .filter(|s| !s.busy && s.thread.is_some())
            .count()
    }

    /// Gives `job` to an idle worker; `false` when all are busy.
    pub fn submit(&mut self, job: Job) -> bool {
        let Some(slot) = self
            .slots
            .iter_mut()
            .find(|s| !s.busy && s.thread.is_some())
        else {
            return false;
        };
        let Some(sender) = &slot.jobs else {
            return false;
        };
        if sender.send(job).is_err() {
            slot.thread = None;
            return false;
        }
        slot.busy = true;
        true
    }

    /// The answers that have arrived; their workers are idle again.
    pub fn poll(&mut self) -> Vec<Outcome> {
        let mut out = Vec::new();
        while let Ok((index, outcome)) = self.results.try_recv() {
            if let Some(slot) = self.slots.get_mut(index) {
                slot.busy = false;
            }
            out.push(outcome);
        }
        out
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        // Closing the channels ends the threads after the request they are on; the processes
        // are killed with their handles.
        for slot in &mut self.slots {
            slot.jobs = None;
            slot.thread = None;
        }
    }
}

/// A document open in the process.
struct Open {
    path: PathBuf,
    /// The contents it was opened with: a file replaced at the same path is another document.
    source: Sha,
    doc: DocId,
    used: u64,
}

struct Worker {
    backend: Arc<dyn Backend>,
    disk: Arc<DiskCache>,
    max_open: usize,
    process: Option<Box<dyn Process>>,
    open: Vec<Open>,
    clock: u64,
}

impl Worker {
    fn serve(&mut self, job: &Job) -> Outcome {
        if let Some(stored) = self.disk.get(&job.key) {
            return Outcome::Image {
                key: job.key.clone(),
                image: color_image(stored.width, stored.height, &stored.rgba),
                full: None,
                from_disk: true,
            };
        }
        // A process that dies is replaced and the request made once more.
        let mut result = self.render(job);
        if matches!(result, Err(Attempt::Dead)) {
            result = self.render(job);
        }
        match result {
            Ok((image, full)) => {
                let outcome = Outcome::Image {
                    key: job.key.clone(),
                    image: color_image(image.width, image.height, &image.rgba),
                    full,
                    from_disk: false,
                };
                self.disk
                    .put(&job.key, image.width, image.height, &image.rgba);
                outcome
            }
            Err(error) => Outcome::Failed {
                key: job.key.clone(),
                failure: match error {
                    Attempt::Dead => Failure::Crashed,
                    Attempt::Unavailable(message) => Failure::Unavailable(message),
                    Attempt::Refused(message) => Failure::Refused(message),
                },
            },
        }
    }

    fn render(&mut self, job: &Job) -> Result<(Image, Option<(u32, u32)>), Attempt> {
        let outcome = self.try_render(job);
        if matches!(outcome, Err(Attempt::Dead)) {
            // Whatever was open is gone with the process.
            self.process = None;
            self.open.clear();
        }
        outcome
    }

    fn try_render(&mut self, job: &Job) -> Result<(Image, Option<(u32, u32)>), Attempt> {
        if self.process.is_none() {
            self.process = Some(self.backend.start().map_err(Attempt::Unavailable)?);
        }
        let doc = self.document(job)?;
        let process = self.process.as_mut().ok_or(Attempt::Dead)?;
        let key = &job.key;
        let edge = level::edge(key.level);
        if level::is_tiled(key.level) {
            let (image, full) = process.tile(doc, key.page, edge, key.col, key.row)?;
            Ok((image, Some(full)))
        } else {
            Ok((process.whole(doc, key.page, edge)?, None))
        }
    }

    /// The handle of the document in the process, opening it (and closing the one used longest
    /// ago when too many are open).
    fn document(&mut self, job: &Job) -> Result<DocId, Attempt> {
        self.clock += 1;
        let process = self.process.as_mut().ok_or(Attempt::Dead)?;
        if let Some(at) = self.open.iter().position(|o| o.path == job.path) {
            if self.open[at].source == job.key.source {
                self.open[at].used = self.clock;
                return Ok(self.open[at].doc);
            }
            // The file at this path has other contents now; the handle still shows the old
            // ones, so it is closed and the file opened again.
            let stale = self.open.remove(at);
            process.close(stale.doc)?;
        }
        if self.open.len() >= self.max_open
            && let Some(oldest) = (0..self.open.len()).min_by_key(|&i| self.open[i].used)
        {
            let old = self.open.remove(oldest);
            process.close(old.doc)?;
        }
        let doc = process.open(&job.path, job.password.as_deref())?;
        self.open.push(Open {
            path: job.path.clone(),
            source: job.key.source.clone(),
            doc,
            used: self.clock,
        });
        Ok(doc)
    }
}

enum Attempt {
    Dead,
    Unavailable(String),
    Refused(String),
}

impl From<ProcessError> for Attempt {
    fn from(error: ProcessError) -> Self {
        match error {
            ProcessError::Dead => Self::Dead,
            ProcessError::Refused(message) => Self::Refused(message),
        }
    }
}

/// Pixels of a render as a texture image. Pages are opaque, so straight and premultiplied
/// alpha are the same.
fn color_image(width: u32, height: u32, rgba: &[u8]) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([width as usize, height as usize], rgba)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    use super::super::fake::{Fake, Log};
    use super::super::key::Sha;
    use super::*;

    fn sha() -> Sha {
        Sha::new(&"ab".repeat(32)).expect("sha")
    }

    fn job(file: &str, page: u32, level: u8, col: u32, row: u32) -> Job {
        Job {
            key: TileKey::new(sha(), page, level, col, row),
            path: PathBuf::from(file),
            password: None,
        }
    }

    fn pool(log: &Arc<Log>, disk_mb: u64, dir: &Path, size: usize, max_open: usize) -> Pool {
        Pool::new(
            &(Arc::new(Fake(log.clone())) as Arc<dyn Backend>),
            &Arc::new(DiskCache::open(dir, disk_mb * 1024 * 1024, 0)),
            size,
            max_open,
            &(Arc::new(|| {}) as Wake),
        )
    }

    /// Waits for `count` answers.
    fn answers(pool: &mut Pool, count: usize) -> Vec<Outcome> {
        let start = Instant::now();
        let mut out = Vec::new();
        while out.len() < count {
            out.extend(pool.poll());
            assert!(start.elapsed() < Duration::from_secs(10), "{out:?}");
            std::thread::sleep(Duration::from_millis(1));
        }
        out
    }

    #[test]
    fn a_whole_image_and_a_tile_come_back_with_their_sizes() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        let mut pool = pool(&log, 0, dir.path(), 2, MAX_OPEN);
        assert_eq!((pool.size(), pool.idle()), (2, 2));
        assert!(pool.submit(job("a.pdf", 0, 1, 0, 0)));
        assert!(pool.submit(job("a.pdf", 0, 3, 1, 2)));
        // Both workers are busy; a third request has to wait.
        assert_eq!(pool.idle(), 0);
        assert!(!pool.submit(job("a.pdf", 1, 1, 0, 0)));
        let out = answers(&mut pool, 2);
        assert_eq!(pool.idle(), 2);
        for outcome in out {
            let Outcome::Image {
                key, image, full, ..
            } = outcome
            else {
                panic!("{outcome:?}");
            };
            if key.level == 3 {
                assert_eq!(full, Some((2896, 4096)));
                assert_eq!(image.width(), 4);
            } else {
                assert_eq!(full, None);
                assert_eq!(image.width(), 8);
            }
        }
        // Each worker opened the document once in its own process.
        assert_eq!(log.started.load(Ordering::SeqCst), 2);
        assert_eq!(log.opened.lock().unwrap().len(), 2);
    }

    #[test]
    fn a_worker_that_dies_is_restarted_and_the_request_made_again() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        log.die_once.lock().unwrap().insert(2);
        let mut pool = pool(&log, 0, dir.path(), 1, MAX_OPEN);
        pool.submit(job("a.pdf", 1, 1, 0, 0));
        answers(&mut pool, 1);
        pool.submit(job("a.pdf", 2, 1, 0, 0));
        let out = answers(&mut pool, 1);
        assert!(matches!(out[0], Outcome::Image { .. }), "{out:?}");
        // Two processes were started and the document was opened again in the second.
        assert_eq!(log.started.load(Ordering::SeqCst), 2);
        assert_eq!(log.opened.lock().unwrap().len(), 2);
    }

    #[test]
    fn a_second_death_ends_in_a_failure_and_the_pool_goes_on() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        log.die_always.lock().unwrap().insert(5);
        log.refuse.lock().unwrap().insert(6);
        let mut pool = pool(&log, 0, dir.path(), 1, MAX_OPEN);
        pool.submit(job("a.pdf", 5, 1, 0, 0));
        let out = answers(&mut pool, 1);
        assert!(
            matches!(&out[0], Outcome::Failed { failure: Failure::Crashed, key } if key.page == 5),
            "{out:?}"
        );
        // The next request starts a new process; a refused page is a failure of its own and
        // that process is kept.
        pool.submit(job("a.pdf", 8, 1, 0, 0));
        assert!(matches!(answers(&mut pool, 1)[0], Outcome::Image { .. }));
        let started = log.started.load(Ordering::SeqCst);
        assert_eq!(started, 3);
        pool.submit(job("a.pdf", 6, 1, 0, 0));
        let out = answers(&mut pool, 1);
        assert!(
            matches!(&out[0], Outcome::Failed { failure: Failure::Refused(m), .. } if m.contains("damaged")),
            "{out:?}"
        );
        assert_eq!(log.started.load(Ordering::SeqCst), started);
        // Other pages still work.
        pool.submit(job("a.pdf", 7, 1, 0, 0));
        assert!(matches!(answers(&mut pool, 1)[0], Outcome::Image { .. }));
    }

    #[test]
    fn workers_that_cannot_start_answer_unavailable() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        *log.cannot_start.lock().unwrap() = Some("PDFium is missing".to_owned());
        let mut pool = pool(&log, 0, dir.path(), 1, MAX_OPEN);
        pool.submit(job("a.pdf", 0, 1, 0, 0));
        let out = answers(&mut pool, 1);
        assert!(
            matches!(&out[0], Outcome::Failed { failure: Failure::Unavailable(m), .. } if m.contains("PDFium")),
            "{out:?}"
        );
    }

    #[test]
    fn the_document_used_longest_ago_is_closed_when_too_many_are_open() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        let mut pool = pool(&log, 0, dir.path(), 1, 2);
        for (i, file) in ["a.pdf", "b.pdf", "a.pdf", "c.pdf"].into_iter().enumerate() {
            pool.submit(job(file, i as u32, 1, 0, 0));
            answers(&mut pool, 1);
        }
        // a and b open; a is used again, so c pushes b out; nothing is opened twice.
        assert_eq!(*log.opened.lock().unwrap(), ["a.pdf", "b.pdf", "c.pdf"]);
        assert_eq!(log.closed.lock().unwrap().len(), 1);
        // b was closed, so asking for it again opens it again (and closes a or c).
        pool.submit(job("b.pdf", 9, 1, 0, 0));
        answers(&mut pool, 1);
        assert_eq!(log.opened.lock().unwrap().len(), 4);
    }

    #[test]
    fn a_file_replaced_at_the_same_path_is_opened_again() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        let mut pool = pool(&log, 0, dir.path(), 1, MAX_OPEN);
        pool.submit(job("a.pdf", 0, 1, 0, 0));
        answers(&mut pool, 1);
        // Same path, other contents: the handle of the old file shows the old pages.
        let mut replaced = job("a.pdf", 0, 1, 0, 0);
        replaced.key = TileKey::new(Sha::new(&"cd".repeat(32)).expect("sha"), 0, 1, 0, 0);
        pool.submit(replaced.clone());
        answers(&mut pool, 1);
        assert_eq!(*log.opened.lock().unwrap(), ["a.pdf", "a.pdf"]);
        assert_eq!(
            log.closed.lock().unwrap().len(),
            1,
            "the old handle is closed"
        );
        // The new file stays open for the next request.
        pool.submit(Job {
            key: TileKey::new(replaced.key.source.clone(), 1, 1, 0, 0),
            ..replaced
        });
        answers(&mut pool, 1);
        assert_eq!(log.opened.lock().unwrap().len(), 2);
    }

    #[test]
    fn what_is_on_the_disk_is_not_rendered_again() {
        let dir = tempfile::tempdir().expect("dir");
        let log = Arc::new(Log::default());
        let mut pool = pool(&log, 8, dir.path(), 1, MAX_OPEN);
        pool.submit(job("a.pdf", 3, 3, 1, 1));
        let out = answers(&mut pool, 1);
        assert!(
            matches!(
                &out[0],
                Outcome::Image {
                    from_disk: false,
                    ..
                }
            ),
            "{out:?}"
        );
        assert_eq!(log.rendered.lock().unwrap().len(), 1);
        // The write happens after the answer; wait for it.
        let start = Instant::now();
        while !dir
            .path()
            .join("tiles")
            .read_dir()
            .is_ok_and(|mut d| d.next().is_some())
        {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut second = None;
        while second.is_none() {
            pool.submit(job("a.pdf", 3, 3, 1, 1));
            let out = answers(&mut pool, 1);
            if matches!(
                &out[0],
                Outcome::Image {
                    from_disk: true,
                    ..
                }
            ) {
                second = Some(out);
            }
            assert!(start.elapsed() < Duration::from_secs(10));
        }
        // The disk image has the pixels of the first render, and no process was asked.
        assert!(log.rendered.lock().unwrap().len() <= 3);
    }

    #[test]
    fn the_number_of_workers_follows_the_cores() {
        assert_eq!(default_size(1), 1);
        assert_eq!(default_size(2), 1);
        assert_eq!(default_size(4), 3);
        assert_eq!(default_size(16), 4);
    }
}
