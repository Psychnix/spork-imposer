// SPDX-License-Identifier: GPL-3.0-or-later

//! Rendering of PDF pages for the screen (ADR-0014).
//!
//! Foreign PDFs are rendered only in the separate process `spork-render-worker`, which loads
//! PDFium. This crate holds what both sides share: the worker protocol ([`protocol`]), the
//! parent's handle on the worker ([`RenderWorker`]) and where the PDFium library lives
//! ([`pdfium`]). It never links PDFium itself, so app and service can use it.

pub mod pdfium;
pub mod protocol;

use std::path::Path;
use std::process::{Command, ExitStatus};

pub use protocol::{
    Bounds, DocId, Image, ImageInfo, MAX_IMAGE_BYTES, MAX_TILE_EDGE, PROTOCOL, PageObjects,
    Request, Response, TILE_SIZE, page_image_size, tile_grid,
};

/// Errors seen by the parent of a render worker.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Starting or talking to the worker failed, or it exited.
    #[error(transparent)]
    Ipc(#[from] spork_ipc::Error),
    /// The worker could not carry out the request; it keeps running.
    #[error("render worker: {0}")]
    Failed(String),
    /// The worker answered with a response that does not fit the request.
    #[error("render worker sent an unexpected response to {0}")]
    Unexpected(&'static str),
    /// The path is not valid UTF-8; the protocol carries UTF-8 paths only.
    #[error("path is not valid UTF-8: {0}")]
    NonUtf8Path(String),
}

/// Result type of this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// An open document in the worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenDoc {
    /// Handle for later requests.
    pub doc: DocId,
    /// Number of pages.
    pub pages: u32,
}

/// A running render worker, seen from the parent. The process is killed when this is dropped.
#[derive(Debug)]
pub struct RenderWorker {
    worker: spork_ipc::Worker,
}

impl RenderWorker {
    /// Starts the worker program `program`. `pdfium` is the PDFium library to load; without
    /// it the worker looks next to its own executable.
    ///
    /// # Errors
    /// If the process cannot start or speaks another protocol.
    pub fn spawn(program: &Path, pdfium: Option<&Path>) -> Result<Self> {
        let mut command = Command::new(program);
        if let Some(library) = pdfium {
            command.arg("--pdfium").arg(library);
        }
        Ok(Self {
            worker: spork_ipc::Worker::spawn(command, PROTOCOL)?,
        })
    }

    /// Program and version the worker announced.
    #[must_use]
    pub fn program(&self) -> &str {
        &self.worker.hello().program
    }

    /// Liveness check. Also reports whether PDFium could be loaded.
    ///
    /// # Errors
    /// If the worker exited, or PDFium is not available.
    pub fn ping(&mut self) -> Result<()> {
        match self.request(&Request::Ping)? {
            Response::Pong => Ok(()),
            _ => Err(Error::Unexpected("Ping")),
        }
    }

    /// Opens a PDF in the worker, with `password` if the file is encrypted.
    ///
    /// # Errors
    /// If the file cannot be opened (or the password is wrong), or the worker exited.
    pub fn open(&mut self, path: &Path, password: Option<&str>) -> Result<OpenDoc> {
        let path = path
            .to_str()
            .ok_or_else(|| Error::NonUtf8Path(path.display().to_string()))?
            .to_owned();
        match self.request(&Request::Open {
            path,
            password: password.map(|p| spork_ipc::Password(p.to_owned())),
        })? {
            Response::Opened { doc, pages } => Ok(OpenDoc { doc, pages }),
            _ => Err(Error::Unexpected("Open")),
        }
    }

    /// Renders page `page` (from 0) of `doc` to fit into `max_width` × `max_height` pixels,
    /// keeping its aspect ratio.
    ///
    /// # Errors
    /// If the page does not exist or cannot be rendered, or the worker exited.
    pub fn thumbnail(
        &mut self,
        doc: DocId,
        page: u32,
        max_width: u32,
        max_height: u32,
    ) -> Result<Image> {
        match self.request(&Request::Thumbnail {
            doc,
            page,
            max_width,
            max_height,
        })? {
            Response::Image(image) => Ok(image),
            _ => Err(Error::Unexpected("Thumbnail")),
        }
    }

    /// Renders tile `(col, row)` of page `page` (from 0) of `doc` from the page image whose
    /// longest edge is `edge` pixels (at most [`MAX_TILE_EDGE`]). Returns the tile and the
    /// size of the whole page image.
    ///
    /// # Errors
    /// If the page does not exist, the edge is out of range, the tile lies outside the page
    /// image, or the worker exited.
    pub fn tile(
        &mut self,
        doc: DocId,
        page: u32,
        edge: u32,
        col: u32,
        row: u32,
    ) -> Result<(Image, (u32, u32))> {
        match self.request(&Request::Tile {
            doc,
            page,
            edge,
            col,
            row,
        })? {
            Response::Tile {
                image,
                full_width,
                full_height,
            } => Ok((image, (full_width, full_height))),
            _ => Err(Error::Unexpected("Tile")),
        }
    }

    /// Analyses the page objects of page `page` (from 0) of `doc`: the rectangle around all
    /// objects and every placed image with its effective resolution.
    ///
    /// # Errors
    /// If the page does not exist or cannot be read, or the worker exited.
    pub fn objects(&mut self, doc: DocId, page: u32) -> Result<PageObjects> {
        match self.request(&Request::Objects { doc, page })? {
            Response::Objects(objects) => Ok(objects),
            _ => Err(Error::Unexpected("Objects")),
        }
    }

    /// Closes a document in the worker.
    ///
    /// # Errors
    /// If the handle is unknown, or the worker exited.
    pub fn close(&mut self, doc: DocId) -> Result<()> {
        match self.request(&Request::Close { doc })? {
            Response::Closed => Ok(()),
            _ => Err(Error::Unexpected("Close")),
        }
    }

    /// Closes the worker's input and waits for it to end.
    ///
    /// # Errors
    /// If waiting fails.
    pub fn shutdown(self) -> Result<ExitStatus> {
        Ok(self.worker.shutdown()?)
    }

    fn request(&mut self, request: &Request) -> Result<Response> {
        match self.worker.request(request)? {
            Response::Failed { message } => Err(Error::Failed(message)),
            response => Ok(response),
        }
    }
}
