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

use pdfium_render::prelude::{
    PdfBitmap, PdfBitmapFormat, PdfDocument, PdfMatrix, PdfPageIndex, PdfPageObject,
    PdfPageObjectCommon, PdfPageObjectsCommon, PdfRenderConfig, Pdfium,
};
use spork_ipc::Reply;
use spork_render::{
    Bounds, DocId, Image, ImageInfo, MAX_IMAGE_BYTES, MAX_TILE_EDGE, PROTOCOL, PageObjects,
    Request, Response, TILE_SIZE, page_image_size, tile_grid,
};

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
            Request::Open { path, password } => {
                let document = self
                    .pdfium
                    .load_pdf_from_file(&path, password.as_ref().map(|p| p.0.as_str()))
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
            Request::Tile {
                doc,
                page,
                edge,
                col,
                row,
            } => {
                let document = self.document(doc)?;
                tile(document, page, edge, col, row).map(|(image, (full_width, full_height))| {
                    Response::Tile {
                        image,
                        full_width,
                        full_height,
                    }
                })
            }
            Request::Objects { doc, page } => {
                let document = self.document(doc)?;
                page_objects(document, page).map(Response::Objects)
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

/// Looks up page `page` (from 0).
fn get_page<'d>(
    document: &'d PdfDocument<'_>,
    page: u32,
) -> Result<pdfium_render::prelude::PdfPage<'d>, String> {
    let count = document.pages().len();
    let index = PdfPageIndex::try_from(page)
        .ok()
        .filter(|i| *i < count)
        .ok_or_else(|| format!("page {page} does not exist ({count} pages)"))?;
    document
        .pages()
        .get(index)
        .map_err(|e| format!("page {page}: {e}"))
}

/// Content area and placed images of `page`.
///
/// All coordinates are those PDFium reports for page objects: PDF user space of the page
/// content stream. They are not rotated by `/Rotate` and not shifted to the MediaBox origin
/// (`FPDFPageObj_GetBounds` and the object matrices are plain content-stream space).
fn page_objects(document: &PdfDocument<'_>, page: u32) -> Result<PageObjects, String> {
    let pdf_page = get_page(document, page)?;
    let mut content: Option<Bounds> = None;
    let mut images = Vec::new();
    for object in pdf_page.objects().iter() {
        // Objects whose bounds cannot be read are skipped.
        if let Ok(quad) = object.bounds() {
            let rect = quad.to_rect();
            let b = Bounds {
                x0: f64::from(rect.left().value),
                y0: f64::from(rect.bottom().value),
                x1: f64::from(rect.right().value),
                y1: f64::from(rect.top().value),
            };
            if [b.x0, b.y0, b.x1, b.y1].iter().all(|v| v.is_finite()) {
                content = Some(content.map_or(b, |c| union(c, b)));
            }
        }
        collect_images(&object, Affine::IDENTITY, &mut images, 0);
    }
    Ok(PageObjects { content, images })
}

fn union(a: Bounds, b: Bounds) -> Bounds {
    Bounds {
        x0: a.x0.min(b.x0),
        y0: a.y0.min(b.y0),
        x1: a.x1.max(b.x1),
        y1: a.y1.max(b.y1),
    }
}

/// Deepest form XObject nesting followed; deeper (or cyclic) content is ignored.
const MAX_FORM_DEPTH: u32 = 16;

/// A PDF matrix `[a b c d e f]` for row vectors: `(x, y) -> (a x + c y + e, b x + d y + f)`.
#[derive(Clone, Copy)]
struct Affine([f64; 6]);

impl Affine {
    const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn from_pdfium(m: &PdfMatrix) -> Self {
        Self([m.a(), m.b(), m.c(), m.d(), m.e(), m.f()].map(f64::from))
    }

    /// `self` first, then `then` (PDF `self × then`).
    fn then(self, then: Self) -> Self {
        let [a1, b1, c1, d1, e1, f1] = self.0;
        let [a2, b2, c2, d2, e2, f2] = then.0;
        Self([
            a1 * a2 + b1 * c2,
            a1 * b2 + b1 * d2,
            c1 * a2 + d1 * c2,
            c1 * b2 + d1 * d2,
            e1 * a2 + f1 * c2 + e2,
            e1 * b2 + f1 * d2 + f2,
        ])
    }

    fn apply(self, x: f64, y: f64) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }
}

/// Appends the images of `object` (and of the forms inside it) in drawing order.
///
/// `outer` maps the coordinate space of the object's parent to page space. PDFium stores the
/// matrix of an object relative to its enclosing form (the form's `/Matrix` is already part of
/// the children's matrices; the form object's own matrix is the CTM at `Do`), so the full
/// matrix is: child matrix, then the form object's matrix, then the outer ones.
fn collect_images(
    object: &PdfPageObject<'_>,
    outer: Affine,
    images: &mut Vec<ImageInfo>,
    depth: u32,
) {
    if let Some(form) = object.as_x_object_form_object() {
        if depth >= MAX_FORM_DEPTH {
            return;
        }
        let Ok(matrix) = form.matrix() else { return };
        let inner = Affine::from_pdfium(&matrix).then(outer);
        for index in 0..form.len() {
            if let Ok(child) = form.get(index) {
                collect_images(&child, inner, images, depth + 1);
            }
        }
    } else if let Some(image) = object.as_image_object() {
        let (Ok(matrix), Ok(width), Ok(height)) = (image.matrix(), image.width(), image.height())
        else {
            return;
        };
        if let Some(info) = image_info(Affine::from_pdfium(&matrix).then(outer), width, height) {
            images.push(info);
        }
    }
}

/// Placement of an image with `width` × `height` pixels under the full matrix `m`.
/// Returns `None` for an empty image or a degenerate placement.
fn image_info(m: Affine, width: i32, height: i32) -> Option<ImageInfo> {
    let (width_px, height_px) = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    if width_px == 0 || height_px == 0 {
        return None;
    }
    let [a, b, c, d, ..] = m.0;
    let (width_pt, height_pt) = (a.hypot(b), c.hypot(d));
    if !(width_pt > 1e-9 && height_pt > 1e-9) {
        return None;
    }
    let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(x, y)| m.apply(x, y));
    let fold = |pick: fn((f64, f64)) -> f64, init: f64, f: fn(f64, f64) -> f64| {
        corners.iter().map(|p| pick(*p)).fold(init, f)
    };
    let bounds = Bounds {
        x0: fold(|p| p.0, f64::INFINITY, f64::min),
        y0: fold(|p| p.1, f64::INFINITY, f64::min),
        x1: fold(|p| p.0, f64::NEG_INFINITY, f64::max),
        y1: fold(|p| p.1, f64::NEG_INFINITY, f64::max),
    };
    let ppi =
        (f64::from(width_px) / (width_pt / 72.0)).min(f64::from(height_px) / (height_pt / 72.0));
    if !ppi.is_finite()
        || ![bounds.x0, bounds.y0, bounds.x1, bounds.y1]
            .iter()
            .all(|v| v.is_finite())
    {
        return None;
    }
    Some(ImageInfo {
        bounds,
        width_px,
        height_px,
        ppi,
    })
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

/// Renders tile `(col, row)` of the page image whose longest edge is `edge_px`.
///
/// The whole page image is never allocated: PDFium draws the page at its full size into a
/// bitmap of the size of the tile, shifted so that the tile lies at the origin.
fn tile(
    document: &PdfDocument<'_>,
    page: u32,
    edge_px: u32,
    col: u32,
    row: u32,
) -> Result<(Image, (u32, u32)), String> {
    if !(1..=MAX_TILE_EDGE).contains(&edge_px) {
        return Err(format!("tile edge {edge_px} outside 1…{MAX_TILE_EDGE}"));
    }
    let pdf_page = get_page(document, page)?;
    let (width, height) = (pdf_page.width().value, pdf_page.height().value);
    if !(width > 0.0 && height > 0.0) {
        return Err(format!("page {page} has no area"));
    }
    let (full_w, full_h) = page_image_size(width, height, edge_px);
    let (cols, rows) = tile_grid((full_w, full_h));
    if col >= cols || row >= rows {
        return Err(format!(
            "tile ({col}, {row}) outside the {cols} × {rows} tiles of page {page}"
        ));
    }
    let (x0, y0) = (col * TILE_SIZE, row * TILE_SIZE);
    let (tile_w, tile_h) = ((full_w - x0).min(TILE_SIZE), (full_h - y0).min(TILE_SIZE));
    let mut bitmap = PdfBitmap::empty(pixels(tile_w), pixels(tile_h), PdfBitmapFormat::default())
        .map_err(|e| format!("page {page}: {e}"))?;
    let config = PdfRenderConfig::new()
        .set_fixed_size(pixels(full_w), pixels(full_h))
        .set_origin(-pixels(x0), -pixels(y0));
    pdf_page
        .render_into_bitmap_with_config(&mut bitmap, &config)
        .map_err(|e| format!("page {page}: {e}"))?;
    let rgba = bitmap.as_rgba_bytes();
    if rgba.len() != tile_w as usize * tile_h as usize * 4 {
        return Err(format!("page {page}: unexpected bitmap layout"));
    }
    Ok((
        Image {
            width: tile_w,
            height: tile_h,
            rgba,
        },
        (full_w, full_h),
    ))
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
