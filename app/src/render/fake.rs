// SPDX-License-Identifier: GPL-3.0-or-later

//! Render workers for tests: no process, no PDFium, but the same dying and refusing.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use spork_render::{DocId, Image, page_image_size};

use super::pool::{Backend, Process, ProcessError};

/// What the fake workers saw, across restarts, and what they are told to do.
#[derive(Default)]
pub struct Log {
    /// Processes started.
    pub started: AtomicUsize,
    /// Documents opened, by path, in order.
    pub opened: Mutex<Vec<String>>,
    /// Documents closed.
    pub closed: Mutex<Vec<DocId>>,
    /// Renders as `(page, edge, col, row)`; whole images have the column and row 0.
    pub rendered: Mutex<Vec<(u32, u32, u32, u32)>>,
    /// Pages that kill the process once (a restart cures it).
    pub die_once: Mutex<BTreeSet<u32>>,
    /// Pages that always kill the process.
    pub die_always: Mutex<BTreeSet<u32>>,
    /// Pages the worker refuses.
    pub refuse: Mutex<BTreeSet<u32>>,
    /// The next start fails with this message.
    pub cannot_start: Mutex<Option<String>>,
    /// Opening a document is refused unless it comes with this password.
    pub password_needed: Mutex<Option<String>>,
    /// Whole images have the size of an A4 page image of their level, not a few pixels, so
    /// that they weigh what the real ones do.
    pub full_size: AtomicBool,
}

/// The backend of fake processes.
pub struct Fake(pub Arc<Log>);

impl Backend for Fake {
    fn start(&self) -> Result<Box<dyn Process>, String> {
        if let Some(message) = self.0.cannot_start.lock().unwrap().clone() {
            return Err(message);
        }
        self.0.started.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Proc {
            log: self.0.clone(),
            next: 1,
        }))
    }
}

struct Proc {
    log: Arc<Log>,
    next: u32,
}

impl Proc {
    fn check(&self, page: u32) -> Result<(), ProcessError> {
        if self.log.die_always.lock().unwrap().contains(&page)
            || self.log.die_once.lock().unwrap().remove(&page)
        {
            return Err(ProcessError::Dead);
        }
        if self.log.refuse.lock().unwrap().contains(&page) {
            return Err(ProcessError::Refused(format!("page {page} is damaged")));
        }
        Ok(())
    }
}

fn image(width: u32, height: u32) -> Image {
    Image {
        width,
        height,
        rgba: vec![255; width as usize * height as usize * 4],
    }
}

impl Process for Proc {
    fn open(&mut self, path: &Path, password: Option<&str>) -> Result<DocId, ProcessError> {
        self.log
            .opened
            .lock()
            .unwrap()
            .push(path.display().to_string());
        if let Some(needed) = self.log.password_needed.lock().unwrap().as_deref()
            && password != Some(needed)
        {
            return Err(ProcessError::Refused("the password is wrong".to_owned()));
        }
        self.next += 1;
        Ok(DocId(self.next))
    }

    fn whole(&mut self, _: DocId, page: u32, edge: u32) -> Result<Image, ProcessError> {
        self.check(page)?;
        self.log.rendered.lock().unwrap().push((page, edge, 0, 0));
        if self.log.full_size.load(Ordering::SeqCst) {
            let (width, height) = page_image_size(595.28, 841.89, edge);
            return Ok(image(width, height));
        }
        Ok(image(edge.min(8), 4))
    }

    fn tile(
        &mut self,
        _: DocId,
        page: u32,
        edge: u32,
        col: u32,
        row: u32,
    ) -> Result<(Image, (u32, u32)), ProcessError> {
        self.check(page)?;
        self.log
            .rendered
            .lock()
            .unwrap()
            .push((page, edge, col, row));
        Ok((image(4, 4), (2896, 4096)))
    }

    fn close(&mut self, doc: DocId) -> Result<(), ProcessError> {
        self.log.closed.lock().unwrap().push(doc);
        Ok(())
    }
}
