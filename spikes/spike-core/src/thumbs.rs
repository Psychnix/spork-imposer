// SPDX-License-Identifier: GPL-3.0-or-later

//! Loads the thumbnails for the sheet view from the render worker on a background thread
//! (the tile path of 3.3: worker → pipe → app → GPU texture).

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use spork_render::{Image, RenderWorker};

use crate::measure::since_start;

/// Where to find worker, PDFium and the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sources {
    /// The `spork-render-worker` executable.
    pub worker: PathBuf,
    /// PDFium library; `None` lets the worker look next to itself.
    pub pdfium: Option<PathBuf>,
    /// The PDF whose pages become thumbnails.
    pub pdf: PathBuf,
}

/// Progress of the loader, in order: `Opened`, then `Thumb` per slot, then `Finished`;
/// or `Failed` at any point (no further events).
#[derive(Debug)]
pub enum Event {
    /// Worker runs and the document is open.
    Opened {
        /// Pages of the document.
        pages: u32,
        /// Time since process start.
        at: Duration,
    },
    /// A thumbnail for one placement.
    Thumb {
        /// Placement index.
        slot: usize,
        /// Page shown (from 0).
        page: u32,
        /// RGBA image.
        image: Image,
        /// Time since process start when it arrived.
        at: Duration,
    },
    /// All thumbnails sent.
    Finished {
        /// Time since process start.
        at: Duration,
    },
    /// Loading stopped with this error.
    Failed(String),
}

/// Starts loading `count` thumbnails of at most `edge` pixels. Slot `i` shows page
/// `i mod pages`. `notify` is called after every event, e.g. to wake the UI thread.
pub fn load(
    sources: Sources,
    count: usize,
    edge: u32,
    notify: impl Fn() + Send + 'static,
) -> Receiver<Event> {
    let (tx, rx) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name("spike-thumbnails".to_owned())
        .spawn(move || {
            if let Err(message) = run(&sources, count, edge, &tx, &notify) {
                let _ = tx.send(Event::Failed(message));
                notify();
            }
        });
    if let Err(e) = spawned {
        let (tx, rx) = mpsc::channel();
        let _ = tx.send(Event::Failed(format!("thread: {e}")));
        return rx;
    }
    rx
}

fn run(
    sources: &Sources,
    count: usize,
    edge: u32,
    tx: &Sender<Event>,
    notify: &dyn Fn(),
) -> Result<(), String> {
    let send = |event: Event| {
        let _ = tx.send(event);
        notify();
    };
    let mut worker = RenderWorker::spawn(&sources.worker, sources.pdfium.as_deref())
        .map_err(|e| format!("{}: {e}", sources.worker.display()))?;
    worker.ping().map_err(|e| e.to_string())?;
    let doc = worker
        .open(&sources.pdf, None)
        .map_err(|e| format!("{}: {e}", sources.pdf.display()))?;
    if doc.pages == 0 {
        return Err("Dokument ohne Seiten".to_owned());
    }
    send(Event::Opened {
        pages: doc.pages,
        at: since_start(),
    });
    for slot in 0..count {
        let page = u32::try_from(slot).unwrap_or(u32::MAX) % doc.pages;
        let image = worker
            .thumbnail(doc.doc, page, edge, edge)
            .map_err(|e| format!("Seite {}: {e}", page + 1))?;
        send(Event::Thumb {
            slot,
            page,
            image,
            at: since_start(),
        });
    }
    send(Event::Finished { at: since_start() });
    let _ = worker.shutdown();
    Ok(())
}
