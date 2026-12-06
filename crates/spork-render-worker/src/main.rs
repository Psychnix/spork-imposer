// SPDX-License-Identifier: GPL-3.0-or-later

//! PDFium render worker (ADR-0014).
//!
//! Started by the app with piped stdin/stdout; speaks the render protocol of `spork-render`.
//! Usage: `spork-render-worker [--pdfium <library>]`. Without `--pdfium` the library is taken
//! from the directory of this executable. If PDFium cannot be loaded, the worker still answers
//! and reports the reason in every response, so the app can show it.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use pdfium_render::prelude::{PdfDocument, PdfPageIndex, PdfRenderConfig, Pdfium};
use spork_ipc::Reply;
use spork_render::{DocId, Image, MAX_IMAGE_BYTES, PROTOCOL, Request, Response};

/// Largest accepted thumbnail edge in pixels.
const MAX_EDGE: u32 = 8192;

fn main() -> ExitCode {
    let library = match library_path() {
        Ok(path) => path,
        Err(message) => {
            eprintln!("spork-render-worker: {message}");
            return ExitCode::from(2);
        }
    };
    let program = concat!("spork-render-worker ", env!("CARGO_PKG_VERSION"));
    let pdfium = Pdfium::bind_to_library(&library)
        .map(Pdfium::new)
        .map_err(|e| format!("PDFium could not be loaded from {}: {e}", library.display()));
    let result = match &pdfium {
        Ok(pdfium) => {
            let mut documents = Documents::new(pdfium);
            spork_ipc::serve(PROTOCOL, program, |request| {
                Reply::Continue(documents.handle(request))
            })
        }
        Err(message) => {
            eprintln!("spork-render-worker: {message}");
            spork_ipc::serve(PROTOCOL, program, |_: Request| {
                Reply::Continue(Response::Failed {
                    message: message.clone(),
                })
            })
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("spork-render-worker: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The library from `--pdfium <path>`, or the one next to this executable.
fn library_path() -> Result<PathBuf, String> {
    let mut args = std::env::args_os().skip(1);
    match (args.next(), args.next(), args.next()) {
        (None, ..) => {
            let exe = std::env::current_exe().map_err(|e| format!("own path unknown: {e}"))?;
            Ok(exe.with_file_name(spork_render::pdfium::library_file_name()))
        }
        (Some(flag), Some(path), None) if flag == "--pdfium" => Ok(PathBuf::from(path)),
        _ => Err("usage: spork-render-worker [--pdfium <library>]".to_owned()),
    }
}

/// Open documents, keyed by handle.
struct Documents<'a> {
    pdfium: &'a Pdfium,
    open: BTreeMap<u32, PdfDocument<'a>>,
    next: u32,
}

impl<'a> Documents<'a> {
    fn new(pdfium: &'a Pdfium) -> Self {
        Self {
            pdfium,
            open: BTreeMap::new(),
            next: 1,
        }
    }

    fn handle(&mut self, request: Request) -> Response {
        self.try_handle(request)
            .unwrap_or_else(|message| Response::Failed { message })
    }

    fn try_handle(&mut self, request: Request) -> Result<Response, String> {
        match request {
            Request::Ping => Ok(Response::Pong),
            Request::Open { path } => {
                let document = self
                    .pdfium
                    .load_pdf_from_file(&path, None)
                    .map_err(|e| format!("cannot open {path}: {e}"))?;
                let pages = u32::try_from(document.pages().len())
                    .map_err(|_| format!("{path}: invalid page count"))?;
                let id = self.next;
                self.next = id.checked_add(1).ok_or("too many documents opened")?;
                self.open.insert(id, document);
                Ok(Response::Opened {
                    doc: DocId(id),
                    pages,
                })
            }
            Request::Thumbnail {
                doc,
                page,
                max_width,
                max_height,
            } => {
                let document = self.document(doc)?;
                thumbnail(document, page, max_width, max_height).map(Response::Image)
            }
            Request::Close { doc } => self
                .open
                .remove(&doc.0)
                .map(|_| Response::Closed)
                .ok_or_else(|| format!("unknown document {}", doc.0)),
        }
    }

    fn document(&self, doc: DocId) -> Result<&PdfDocument<'a>, String> {
        self.open
            .get(&doc.0)
            .ok_or_else(|| format!("unknown document {}", doc.0))
    }
}

/// Renders `page` to fit into `max_width` × `max_height`, keeping the aspect ratio.
fn thumbnail(
    document: &PdfDocument<'_>,
    page: u32,
    max_width: u32,
    max_height: u32,
) -> Result<Image, String> {
    if !(1..=MAX_EDGE).contains(&max_width) || !(1..=MAX_EDGE).contains(&max_height) {
        return Err(format!(
            "thumbnail size {max_width}×{max_height} outside 1…{MAX_EDGE}"
        ));
    }
    let count = document.pages().len();
    let index = PdfPageIndex::try_from(page)
        .ok()
        .filter(|i| *i < count)
        .ok_or_else(|| format!("page {page} does not exist ({count} pages)"))?;
    let pdf_page = document
        .pages()
        .get(index)
        .map_err(|e| format!("page {page}: {e}"))?;
    let (width, height) = (pdf_page.width().value, pdf_page.height().value);
    if !(width > 0.0 && height > 0.0) {
        return Err(format!("page {page} has no area"));
    }
    let (max_w, max_h) = (edge(max_width), edge(max_height));
    let scale = (max_w / width).min(max_h / height);
    // Refuse before rendering what could not be sent back (one pixel of rounding per edge).
    let fitted = |side: f32, max: f32| f64::from((side * scale).ceil().min(max) + 1.0);
    if fitted(width, max_w) * fitted(height, max_h) * 4.0 > image_limit() {
        return Err(too_large(page));
    }
    let config = PdfRenderConfig::new()
        .scale_page_by_factor(scale)
        .set_maximum_width(pixels(max_width))
        .set_maximum_height(pixels(max_height));
    let bitmap = pdf_page
        .render_with_config(&config)
        .map_err(|e| format!("page {page}: {e}"))?;
    let rgba = bitmap.as_rgba_bytes();
    let (Ok(width), Ok(height)) = (
        u32::try_from(bitmap.width()),
        u32::try_from(bitmap.height()),
    ) else {
        return Err(format!("page {page}: invalid bitmap size"));
    };
    if rgba.len() != width as usize * height as usize * 4 {
        return Err(format!("page {page}: unexpected bitmap layout"));
    }
    if rgba.len() > MAX_IMAGE_BYTES {
        return Err(too_large(page));
    }
    Ok(Image {
        width,
        height,
        rgba,
    })
}

/// [`MAX_IMAGE_BYTES`] as `f64` (exact: below 2^53).
fn image_limit() -> f64 {
    f64::from(u32::try_from(MAX_IMAGE_BYTES).unwrap_or(u32::MAX))
}

fn too_large(page: u32) -> String {
    format!(
        "page {page}: thumbnail larger than {} MiB, request a smaller size",
        MAX_IMAGE_BYTES / (1024 * 1024)
    )
}

/// A checked edge (≤ [`MAX_EDGE`]) as `f32`, exact because it fits into 16 bits.
fn edge(value: u32) -> f32 {
    f32::from(u16::try_from(value).unwrap_or(u16::MAX))
}

/// A checked edge (≤ [`MAX_EDGE`]) as PDFium pixel count.
fn pixels(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}
