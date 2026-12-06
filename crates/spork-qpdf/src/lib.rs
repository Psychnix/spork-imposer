// SPDX-License-Identifier: GPL-3.0-or-later

//! Thin C++ shim around qpdf, built from vendored sources without CMake (ADR-0004, ADR-0018).
//!
//! Only the CLI links this crate (ADR-0014): app and service never parse foreign PDFs in
//! their own process. The safe entry point is [`Composer`]: it owns the output document and
//! every opened source, so sources live until the output is written (qpdf copies foreign
//! stream data lazily).

use std::fmt;
use std::path::{Path, PathBuf};

use cxx::UniquePtr;

pub mod spike;

#[allow(unsafe_code, unused_qualifications)]
#[cxx::bridge(namespace = "spork_qpdf")]
mod ffi {
    /// Normalized rectangle in PDF user space (`llx <= urx`, `lly <= ury`).
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Rect {
        llx: f64,
        lly: f64,
        urx: f64,
        ury: f64,
    }

    /// Boxes and transformations of one page, with the PDF fallback rules applied.
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct PageInfo {
        media: Rect,
        crop: Rect,
        bleed: Rect,
        trim: Rect,
        has_crop: bool,
        has_bleed: bool,
        has_trim: bool,
        /// Clockwise page rotation in degrees, normalized to 0, 90, 180 or 270 for valid files.
        rotate: i32,
        user_unit: f64,
    }

    /// A new page of the output document.
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct PageSpec {
        media: Rect,
        trim: Rect,
        bleed: Rect,
        has_trim: bool,
        has_bleed: bool,
    }

    /// Indirect object of a form XObject inside the output document.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
    struct FormRef {
        id: i32,
        generation: i32,
    }

    /// Result of qpdf's structural check (`qpdf --check`).
    #[derive(Debug, Clone)]
    struct CheckReport {
        /// 0 = ok, 2 = errors, 3 = warnings only (qpdf exit codes).
        exit_code: i32,
        output: String,
    }

    unsafe extern "C++" {
        include!("spork-qpdf/src/shim.h");

        type Doc;

        fn qpdf_version() -> String;
        fn open_file(path: &str) -> Result<UniquePtr<Doc>>;
        fn empty_doc() -> Result<UniquePtr<Doc>>;
        fn page_count(doc: Pin<&mut Doc>) -> Result<usize>;
        fn page_info(doc: Pin<&mut Doc>, index: usize) -> Result<PageInfo>;
        fn take_warnings(doc: Pin<&mut Doc>) -> Vec<String>;
        fn import_page_as_form(
            target: Pin<&mut Doc>,
            source: Pin<&mut Doc>,
            index: usize,
            bbox_from_crop: bool,
        ) -> Result<FormRef>;
        fn add_page(
            doc: Pin<&mut Doc>,
            spec: &PageSpec,
            content: &[u8],
            names: &[String],
            forms: &[FormRef],
        ) -> Result<()>;
        fn write_file(doc: Pin<&mut Doc>, path: &str, min_version: &str) -> Result<()>;
        fn xobject_bbox(doc: Pin<&mut Doc>, page: usize, name: &str) -> Result<Rect>;
        fn check_file(path: &str) -> Result<CheckReport>;
    }
}

pub use ffi::{CheckReport, FormRef, PageInfo, PageSpec, Rect};

/// Errors of the qpdf layer.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// qpdf raised an exception (damaged file, I/O error, invalid argument …).
    #[error("qpdf: {0}")]
    Qpdf(String),
    /// qpdf takes UTF-8 file names on every system; this path is not valid UTF-8.
    #[error("path is not valid UTF-8: {0}")]
    NonUtf8Path(PathBuf),
    /// A [`SourceId`] that this composer did not hand out.
    #[error("unknown source {0}")]
    UnknownSource(usize),
}

impl From<cxx::Exception> for Error {
    fn from(e: cxx::Exception) -> Self {
        Self::Qpdf(e.what().to_owned())
    }
}

/// Result type of this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Version of the linked qpdf library.
#[must_use]
pub fn qpdf_version() -> String {
    ffi::qpdf_version()
}

/// Runs qpdf's structural check on a file, like `qpdf --check`.
///
/// # Errors
/// If the path is not UTF-8 or qpdf cannot run the check at all.
pub fn check_file(path: &Path) -> Result<CheckReport> {
    Ok(ffi::check_file(utf8(path)?)?)
}

impl CheckReport {
    /// True if qpdf found neither errors nor warnings.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.exit_code == 0
    }
}

impl Rect {
    /// Creates a normalized rectangle.
    #[must_use]
    pub fn new(llx: f64, lly: f64, urx: f64, ury: f64) -> Self {
        Self {
            llx: llx.min(urx),
            lly: lly.min(ury),
            urx: llx.max(urx),
            ury: lly.max(ury),
        }
    }

    /// Width in user space units.
    #[must_use]
    pub fn width(&self) -> f64 {
        self.urx - self.llx
    }

    /// Height in user space units.
    #[must_use]
    pub fn height(&self) -> f64 {
        self.ury - self.lly
    }
}

impl PageSpec {
    /// A page with only a MediaBox.
    #[must_use]
    pub fn new(media: Rect) -> Self {
        Self {
            media,
            trim: media,
            bleed: media,
            has_trim: false,
            has_bleed: false,
        }
    }

    /// Sets the TrimBox.
    #[must_use]
    pub fn with_trim(mut self, trim: Rect) -> Self {
        self.trim = trim;
        self.has_trim = true;
        self
    }

    /// Sets the BleedBox.
    #[must_use]
    pub fn with_bleed(mut self, bleed: Rect) -> Self {
        self.bleed = bleed;
        self.has_bleed = true;
        self
    }
}

/// Which source box becomes the `/BBox` of a page's form XObject (plan 6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FormBBox {
    /// The whole page including bleed (default). The placement clips.
    #[default]
    MediaBox,
    /// The CropBox, when the user chose "clip to CropBox".
    CropBox,
}

/// Handle of a source document opened by a [`Composer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourceId(usize);

/// Settings for [`Composer::write`].
#[derive(Debug, Clone, Default)]
pub struct WriteOptions {
    /// Minimum PDF version of the output, e.g. `"1.6"`; empty keeps qpdf's choice.
    pub min_pdf_version: String,
}

/// Builds one output PDF from pages of source PDFs.
pub struct Composer {
    output: UniquePtr<ffi::Doc>,
    sources: Vec<UniquePtr<ffi::Doc>>,
}

impl fmt::Debug for Composer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Composer")
            .field("sources", &self.sources.len())
            .finish_non_exhaustive()
    }
}

impl Composer {
    /// Starts an empty output document.
    ///
    /// # Errors
    /// If qpdf cannot create the document.
    pub fn new() -> Result<Self> {
        Ok(Self {
            output: ffi::empty_doc()?,
            sources: Vec::new(),
        })
    }

    /// Opens a source PDF. It stays open until the composer is dropped.
    ///
    /// # Errors
    /// If the file cannot be read or is too damaged for qpdf's recovery.
    pub fn open_source(&mut self, path: &Path) -> Result<SourceId> {
        let doc = ffi::open_file(utf8(path)?)?;
        self.sources.push(doc);
        Ok(SourceId(self.sources.len() - 1))
    }

    /// Number of pages of a source.
    ///
    /// # Errors
    /// If the source is unknown or its page tree is broken.
    pub fn page_count(&mut self, source: SourceId) -> Result<usize> {
        Ok(ffi::page_count(self.source(source)?.pin_mut())?)
    }

    /// Boxes, rotation and user unit of a source page.
    ///
    /// # Errors
    /// If the source or page is unknown or a box is invalid.
    pub fn page_info(&mut self, source: SourceId, page: usize) -> Result<PageInfo> {
        Ok(ffi::page_info(self.source(source)?.pin_mut(), page)?)
    }

    /// Turns a source page into a form XObject of the output (once per page; place it as
    /// often as needed).
    ///
    /// # Errors
    /// If the source or page is unknown or qpdf cannot copy the page.
    pub fn import_page(
        &mut self,
        source: SourceId,
        page: usize,
        bbox: FormBBox,
    ) -> Result<FormRef> {
        let index = source.0;
        let src = self
            .sources
            .get_mut(index)
            .ok_or(Error::UnknownSource(index))?;
        Ok(ffi::import_page_as_form(
            self.output.pin_mut(),
            src.pin_mut(),
            page,
            bbox == FormBBox::CropBox,
        )?)
    }

    /// Appends a page to the output. `content` is the page's content stream; it may draw
    /// the given form XObjects by name (`/<name> Do`).
    ///
    /// # Errors
    /// If a name is invalid or a form does not belong to this output.
    pub fn add_page(
        &mut self,
        spec: &PageSpec,
        content: &[u8],
        xobjects: &[(&str, FormRef)],
    ) -> Result<()> {
        let names: Vec<String> = xobjects.iter().map(|(n, _)| (*n).to_owned()).collect();
        let forms: Vec<FormRef> = xobjects.iter().map(|(_, f)| *f).collect();
        Ok(ffi::add_page(
            self.output.pin_mut(),
            spec,
            content,
            &names,
            &forms,
        )?)
    }

    /// Writes the output. Same input, same bytes (ADR-0016); source streams are copied as
    /// they are, never decoded and re-encoded.
    ///
    /// # Errors
    /// If the file cannot be written or a source stream cannot be read.
    pub fn write(&mut self, path: &Path, options: &WriteOptions) -> Result<()> {
        Ok(ffi::write_file(
            self.output.pin_mut(),
            utf8(path)?,
            &options.min_pdf_version,
        )?)
    }

    /// Warnings qpdf collected while reading a source (e.g. repaired cross-reference table).
    ///
    /// # Errors
    /// If the source is unknown.
    pub fn take_source_warnings(&mut self, source: SourceId) -> Result<Vec<String>> {
        Ok(ffi::take_warnings(self.source(source)?.pin_mut()))
    }

    /// `/BBox` of the form XObject `name` in the resources of a source page.
    ///
    /// # Errors
    /// If the source, page or XObject is unknown.
    pub fn xobject_bbox(&mut self, source: SourceId, page: usize, name: &str) -> Result<Rect> {
        Ok(ffi::xobject_bbox(
            self.source(source)?.pin_mut(),
            page,
            name,
        )?)
    }

    fn source(&mut self, source: SourceId) -> Result<&mut UniquePtr<ffi::Doc>> {
        self.sources
            .get_mut(source.0)
            .ok_or(Error::UnknownSource(source.0))
    }
}

fn utf8(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| Error::NonUtf8Path(path.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_qpdf_12() {
        assert!(qpdf_version().starts_with("12."), "{}", qpdf_version());
    }

    #[test]
    fn rect_is_normalized() {
        let r = Rect::new(10.0, 20.0, 0.0, 5.0);
        assert_eq!(
            r,
            Rect {
                llx: 0.0,
                lly: 5.0,
                urx: 10.0,
                ury: 20.0
            }
        );
        assert!((r.width() - 10.0).abs() < 1e-9);
        assert!((r.height() - 15.0).abs() < 1e-9);
    }
}
