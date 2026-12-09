// SPDX-License-Identifier: GPL-3.0-or-later

//! Thin C++ shim around qpdf, built from vendored sources without CMake (ADR-0004, ADR-0018).
//!
//! Only the CLI links this crate (ADR-0014): app and service never parse foreign PDFs in
//! their own process. The safe entry point is [`Composer`]: it owns the output document and
//! every opened source, so sources live until the output is written (qpdf copies foreign
//! stream data lazily).

use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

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
        art: Rect,
        has_crop: bool,
        has_bleed: bool,
        has_trim: bool,
        has_art: bool,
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

    /// Indirect object inside a document (usually the output).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
    struct ObjRef {
        id: i32,
        generation: i32,
    }

    /// An optional content group (layer) of a source, copied into the output.
    #[derive(Debug, Clone, PartialEq)]
    struct LayerRef {
        /// The copied group in the output.
        object: ObjRef,
        name: String,
        /// Visible in the source's default configuration.
        visible: bool,
    }

    /// How the output is written.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct WriteSpec {
        /// Minimum PDF version, e.g. `"1.6"`; empty keeps qpdf's choice.
        min_version: String,
        /// Pack objects into object streams (PDF 1.5 and later).
        object_streams: bool,
        /// Linearize ("fast web view").
        linearize: bool,
    }

    /// An object of a written base and where it starts in the file.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct BaseObject {
        id: i32,
        offset: u64,
    }

    /// What the page writer needs of a base written by qpdf (ADR-0021): the kept objects
    /// and catalog, page tree and information dictionary under their new numbers, and the
    /// objects in the file.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct BaseInfo {
        keep: Vec<ObjRef>,
        root: ObjRef,
        pages: ObjRef,
        /// `0 0` when the base has none.
        info: ObjRef,
        objects: Vec<BaseObject>,
    }

    /// Result of qpdf's structural check (`qpdf --check`).
    #[derive(Debug, Clone)]
    struct CheckReport {
        /// 0 = ok, 2 = errors, 3 = warnings only (qpdf exit codes).
        exit_code: i32,
        output: String,
    }

    /// A spot colour definition found by [`scan_page`].
    #[derive(Debug, Clone, PartialEq)]
    struct ScanSpot {
        /// Colorant name.
        name: String,
        /// Family of the alternate space (see [`PageScan::families`]), empty if unknown.
        alternate: String,
        /// Whether `full_tint` is known (exponential tint transform).
        has_full_tint: bool,
        /// Alternate colour of the full tint.
        full_tint: Vec<f64>,
    }

    /// A font found by [`scan_page`].
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct ScanFont {
        /// Object number (0 for a direct object).
        id: i32,
        /// Generation number.
        generation: i32,
        /// `/BaseFont` (or `/Name` of a Type 3 font) as written, with any subset prefix.
        name: String,
        /// `/Subtype` without slash.
        kind: String,
        /// The font program is in the file.
        embedded: bool,
    }

    /// An annotation found by [`scan_page`].
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct ScanAnnot {
        /// `/Subtype` without slash.
        kind: String,
        /// `/F` flags.
        flags: i32,
    }

    /// What the content of one page uses (see `scan.cc`).
    #[derive(Debug, Clone, PartialEq)]
    struct PageScan {
        /// Colour space families, sorted: `DeviceGray`, `DeviceRGB`, `DeviceCMYK`, `CalGray`,
        /// `CalRGB`, `Lab`, `ICC1`, `ICC3`, `ICC4`, `ICC` (other component count),
        /// `Separation`, `DeviceN`.
        families: Vec<String>,
        /// Spot colour definitions.
        spots: Vec<ScanSpot>,
        /// Fonts selected by text operators.
        fonts: Vec<ScanFont>,
        /// Annotations, in file order.
        annotations: Vec<ScanAnnot>,
        /// The page has a transparency group.
        group: bool,
        /// Something uses transparency.
        transparency: bool,
        /// Something overprints.
        overprint: bool,
    }

    /// An output intent found by [`scan_document`].
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct IntentScan {
        subtype: String,
        condition_identifier: String,
        condition: String,
        registry: String,
        info: String,
        /// `/DestOutputProfile` is present and readable.
        has_profile: bool,
        /// `/N` of the profile stream.
        components: i32,
        /// Decoded profile bytes.
        profile: Vec<u8>,
    }

    /// A layer found by [`scan_document`].
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct LayerScan {
        name: String,
        /// Visible in the default configuration.
        visible: bool,
    }

    /// Document-level facts (see `scan.cc`).
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct DocScan {
        /// PDF version: the higher of header and catalog `/Version`.
        version: String,
        encrypted: bool,
        /// `GTS_PDFXVersion` from the document information or XMP, empty if none.
        pdfx_version: String,
        intents: Vec<IntentScan>,
        layers: Vec<LayerScan>,
    }

    unsafe extern "C++" {
        include!("spork-qpdf/src/shim.h");

        type Doc;

        fn qpdf_version() -> String;
        fn open_file(path: &str, password: &str) -> Result<UniquePtr<Doc>>;
        fn open_memory(data: &[u8], description: &str) -> Result<UniquePtr<Doc>>;
        fn empty_doc() -> Result<UniquePtr<Doc>>;
        fn page_count(doc: Pin<&mut Doc>) -> Result<usize>;
        fn page_info(doc: Pin<&mut Doc>, index: usize) -> Result<PageInfo>;
        fn take_warnings(doc: Pin<&mut Doc>) -> Vec<String>;
        fn take_repairs(doc: Pin<&mut Doc>) -> Vec<String>;
        fn scan_document(doc: Pin<&mut Doc>) -> Result<DocScan>;
        fn scan_page(doc: Pin<&mut Doc>, index: usize) -> Result<PageScan>;
        fn import_page_as_form(
            target: Pin<&mut Doc>,
            source: Pin<&mut Doc>,
            index: usize,
            bbox_from_crop: bool,
        ) -> Result<ObjRef>;
        fn add_page(
            doc: Pin<&mut Doc>,
            spec: &PageSpec,
            content: &[u8],
            names: &[String],
            forms: &[ObjRef],
        ) -> Result<()>;
        fn write_encrypted(
            doc: Pin<&mut Doc>,
            path: &str,
            user_password: &str,
            owner_password: &str,
        ) -> Result<()>;
        fn xobject_bbox(doc: Pin<&mut Doc>, page: usize, name: &str) -> Result<Rect>;

        fn add_object(doc: Pin<&mut Doc>, pdf: &str) -> Result<ObjRef>;
        fn add_stream(doc: Pin<&mut Doc>, dict: &str, data: &[u8]) -> Result<ObjRef>;
        fn set_object_key(doc: Pin<&mut Doc>, object: ObjRef, key: &str, pdf: &str) -> Result<()>;
        fn set_root_key(doc: Pin<&mut Doc>, key: &str, pdf: &str) -> Result<()>;
        fn set_info(doc: Pin<&mut Doc>, dict: &str) -> Result<()>;
        fn append_page(doc: Pin<&mut Doc>, dict: &str) -> Result<()>;
        fn flatten_annotations(doc: Pin<&mut Doc>) -> Result<()>;
        fn import_layers(target: Pin<&mut Doc>, source: Pin<&mut Doc>) -> Result<Vec<LayerRef>>;
        fn import_output_intents(
            target: Pin<&mut Doc>,
            source: Pin<&mut Doc>,
        ) -> Result<Vec<ObjRef>>;
        fn write_output(doc: Pin<&mut Doc>, path: &str, spec: &WriteSpec) -> Result<()>;
        fn write_base(doc: Pin<&mut Doc>, path: &str, keep: &[ObjRef]) -> Result<BaseInfo>;
        fn rewrite_file(input: &str, output: &str, spec: &WriteSpec) -> Result<()>;
        fn check_file(path: &str) -> Result<CheckReport>;
        fn structure_json(doc: Pin<&mut Doc>) -> Result<String>;
    }
}

pub use ffi::{
    BaseInfo, BaseObject, CheckReport, DocScan, IntentScan, LayerRef, LayerScan, ObjRef, PageInfo,
    PageScan, PageSpec, Rect, ScanAnnot, ScanFont, ScanSpot, WriteSpec,
};

/// Errors of the qpdf layer.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// qpdf raised an exception (damaged file, I/O error, invalid argument …).
    #[error("qpdf: {0}")]
    Qpdf(String),
    /// The file is encrypted and needs a (user) password that was not given or is wrong.
    #[error("the file needs a password: {0}")]
    Password(String),
    /// qpdf takes UTF-8 file names on every system; this path is not valid UTF-8.
    #[error("path is not valid UTF-8: {0}")]
    NonUtf8Path(PathBuf),
    /// A [`SourceId`] that this composer did not hand out.
    #[error("unknown source {0}")]
    UnknownSource(usize),
    /// The output path names a source of this composition; writing would destroy it.
    #[error("output {0} is a source of this composition")]
    OutputIsSource(PathBuf),
    /// The written output could not replace the destination.
    #[error("cannot write {path}: {source}")]
    Replace {
        /// Destination of the output.
        path: PathBuf,
        /// Cause reported by the system.
        #[source]
        source: io::Error,
    },
}

impl From<cxx::Exception> for Error {
    fn from(e: cxx::Exception) -> Self {
        // The shim marks a wrong or missing password with this prefix (open_file).
        match e.what().strip_prefix("password: ") {
            Some(detail) => Self::Password(detail.to_owned()),
            None => Self::Qpdf(e.what().to_owned()),
        }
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

/// A source opened for analysis (plan 6.2).
pub struct Analyzer {
    doc: UniquePtr<ffi::Doc>,
    encrypted_with_user_password: bool,
}

impl fmt::Debug for Analyzer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Analyzer").finish_non_exhaustive()
    }
}

impl Analyzer {
    /// Opens a file. Without a password first; the password is tried only if the file needs
    /// one to open.
    ///
    /// # Errors
    /// [`Error::Password`] if the file needs a password and `password` is missing or wrong;
    /// [`Error::Qpdf`] if qpdf cannot read the file at all.
    pub fn open(path: &Path, password: Option<&str>) -> Result<Self> {
        let path = utf8(path)?;
        match ffi::open_file(path, "") {
            Ok(doc) => Ok(Self {
                doc,
                encrypted_with_user_password: false,
            }),
            Err(e) => match (Error::from(e), password) {
                (Error::Password(_), Some(password)) if !password.is_empty() => Ok(Self {
                    doc: ffi::open_file(path, password)?,
                    encrypted_with_user_password: true,
                }),
                (e, _) => Err(e),
            },
        }
    }

    /// Opens a document held in memory, e.g. the wrapper PDF of an image. `description`
    /// names it in messages.
    ///
    /// # Errors
    /// If qpdf cannot read the data.
    pub fn open_memory(data: &[u8], description: &str) -> Result<Self> {
        Ok(Self {
            doc: ffi::open_memory(data, description)?,
            encrypted_with_user_password: false,
        })
    }

    /// Whether opening needed the user password.
    #[must_use]
    pub fn needed_password(&self) -> bool {
        self.encrypted_with_user_password
    }

    /// Number of pages.
    ///
    /// # Errors
    /// If the page tree is broken beyond repair.
    pub fn page_count(&mut self) -> Result<usize> {
        Ok(ffi::page_count(self.doc.pin_mut())?)
    }

    /// Boxes, rotation and user unit of a page, with inherited values and fallbacks applied.
    ///
    /// # Errors
    /// If the page does not exist.
    pub fn page_info(&mut self, page: usize) -> Result<PageInfo> {
        Ok(ffi::page_info(self.doc.pin_mut(), page)?)
    }

    /// Document-level facts: version, encryption, PDF/X version, output intents, layers.
    ///
    /// # Errors
    /// If qpdf cannot read the document catalog.
    pub fn scan_document(&mut self) -> Result<DocScan> {
        Ok(ffi::scan_document(self.doc.pin_mut())?)
    }

    /// What the content of a page uses. Unreadable content is noted in
    /// [`take_repairs`](Self::take_repairs) and scanned as far as it could be read.
    ///
    /// # Errors
    /// If the page does not exist.
    pub fn scan_page(&mut self, page: usize) -> Result<PageScan> {
        Ok(ffi::scan_page(self.doc.pin_mut(), page)?)
    }

    /// Repairs and problems found since the last call, without file names.
    pub fn take_repairs(&mut self) -> Vec<String> {
        ffi::take_repairs(self.doc.pin_mut())
    }

    /// Every object of the document as qpdf JSON version 2, without stream data: the key
    /// `qpdf` holds the header and then `obj:N G R` and `trailer`. Names are written `/Name`,
    /// strings `u:text` or `b:hex`, references `N G R`; a stream is
    /// `{"stream": {"dict": …}}`. For structure checks in tests.
    ///
    /// # Errors
    /// If qpdf cannot write the JSON.
    pub fn structure_json(&mut self) -> Result<String> {
        Ok(ffi::structure_json(self.doc.pin_mut())?)
    }
}

/// Writes an AES-256 encrypted copy of `input` that only allows printing and accessibility.
/// For test files: Spork Imposer never encrypts its output.
///
/// # Errors
/// If qpdf cannot read `input` or write `output`.
#[doc(hidden)]
pub fn write_encrypted_copy(
    input: &Path,
    output: &Path,
    user_password: &str,
    owner_password: &str,
) -> Result<()> {
    let mut doc = ffi::open_file(utf8(input)?, "")?;
    ffi::write_encrypted(doc.pin_mut(), utf8(output)?, user_password, owner_password)?;
    Ok(())
}

/// Builds one output PDF from pages of source PDFs.
pub struct Composer {
    output: UniquePtr<ffi::Doc>,
    sources: Vec<UniquePtr<ffi::Doc>>,
    /// Canonical paths of the sources, to refuse an output that would overwrite one.
    source_paths: Vec<PathBuf>,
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
            source_paths: Vec::new(),
        })
    }

    /// Opens a source PDF. It stays open until the composer is dropped.
    ///
    /// # Errors
    /// If the file cannot be read or is too damaged for qpdf's recovery.
    pub fn open_source(&mut self, path: &Path) -> Result<SourceId> {
        self.open_source_with(path, None)
    }

    /// Opens a source PDF, with the user password if it cannot be opened without one.
    ///
    /// # Errors
    /// As [`Composer::open_source`]; [`Error::Password`] if a password is missing or wrong.
    pub fn open_source_with(&mut self, path: &Path, password: Option<&str>) -> Result<SourceId> {
        let file = utf8(path)?;
        let doc = match ffi::open_file(file, "") {
            Ok(doc) => doc,
            Err(e) => match (Error::from(e), password) {
                (Error::Password(_), Some(password)) => ffi::open_file(file, password)?,
                (e, _) => return Err(e),
            },
        };
        self.sources.push(doc);
        self.source_paths
            .push(fs::canonicalize(path).unwrap_or_else(|_| path.to_owned()));
        Ok(SourceId(self.sources.len() - 1))
    }

    /// Opens a source held in memory, e.g. the wrapper PDF of an image. `description` names
    /// it in messages; it should not be a path.
    ///
    /// # Errors
    /// If qpdf cannot read the data.
    pub fn open_source_memory(&mut self, data: &[u8], description: &str) -> Result<SourceId> {
        self.sources.push(ffi::open_memory(data, description)?);
        Ok(SourceId(self.sources.len() - 1))
    }

    /// Flattens the printable, visible annotations of a source into its page content (in
    /// memory only; the file is never changed). Call before importing its pages.
    ///
    /// # Errors
    /// If the source is unknown or qpdf cannot flatten an annotation.
    pub fn flatten_annotations(&mut self, source: SourceId) -> Result<()> {
        Ok(ffi::flatten_annotations(self.source(source)?.pin_mut())?)
    }

    /// Copies the optional content groups of a source into the output, with their default
    /// visibility. Groups already copied (e.g. with a page) are not copied twice.
    ///
    /// # Errors
    /// If the source is unknown or qpdf cannot copy a group.
    pub fn import_layers(&mut self, source: SourceId) -> Result<Vec<LayerRef>> {
        let index = source.0;
        let src = self
            .sources
            .get_mut(index)
            .ok_or(Error::UnknownSource(index))?;
        Ok(ffi::import_layers(self.output.pin_mut(), src.pin_mut())?)
    }

    /// Copies the output intents of a source into the output (not yet listed anywhere).
    ///
    /// # Errors
    /// If the source is unknown or qpdf cannot copy an intent.
    pub fn import_output_intents(&mut self, source: SourceId) -> Result<Vec<ObjRef>> {
        let index = source.0;
        let src = self
            .sources
            .get_mut(index)
            .ok_or(Error::UnknownSource(index))?;
        Ok(ffi::import_output_intents(
            self.output.pin_mut(),
            src.pin_mut(),
        )?)
    }

    /// Adds an indirect object written in PDF syntax; `N G R` refers to objects of the
    /// output.
    ///
    /// # Errors
    /// If the syntax is invalid.
    pub fn add_object(&mut self, pdf: &str) -> Result<ObjRef> {
        Ok(ffi::add_object(self.output.pin_mut(), pdf)?)
    }

    /// Adds a stream with the given dictionary entries (PDF syntax) and unfiltered data; it
    /// is compressed when written.
    ///
    /// # Errors
    /// If the dictionary is invalid.
    pub fn add_stream(&mut self, dict: &str, data: &[u8]) -> Result<ObjRef> {
        Ok(ffi::add_stream(self.output.pin_mut(), dict, data)?)
    }

    /// Sets a key of a dictionary or stream dictionary of the output.
    ///
    /// # Errors
    /// If the object is not a dictionary or the value is invalid.
    pub fn set_object_key(&mut self, object: ObjRef, key: &str, pdf: &str) -> Result<()> {
        Ok(ffi::set_object_key(
            self.output.pin_mut(),
            object,
            key,
            pdf,
        )?)
    }

    /// Sets a key of the output's catalog.
    ///
    /// # Errors
    /// If the value is invalid.
    pub fn set_root_key(&mut self, key: &str, pdf: &str) -> Result<()> {
        Ok(ffi::set_root_key(self.output.pin_mut(), key, pdf)?)
    }

    /// Sets the document information dictionary of the output.
    ///
    /// # Errors
    /// If the dictionary is invalid.
    pub fn set_info(&mut self, dict: &str) -> Result<()> {
        Ok(ffi::set_info(self.output.pin_mut(), dict)?)
    }

    /// Appends a page given as a dictionary in PDF syntax (`/Type` and `/Parent` are set).
    ///
    /// # Errors
    /// If the dictionary is invalid.
    pub fn append_page(&mut self, dict: &str) -> Result<()> {
        Ok(ffi::append_page(self.output.pin_mut(), dict)?)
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
    pub fn import_page(&mut self, source: SourceId, page: usize, bbox: FormBBox) -> Result<ObjRef> {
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
        xobjects: &[(&str, ObjRef)],
    ) -> Result<()> {
        let names: Vec<String> = xobjects.iter().map(|(n, _)| (*n).to_owned()).collect();
        let forms: Vec<ObjRef> = xobjects.iter().map(|(_, f)| *f).collect();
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
    /// qpdf reads source streams while it writes, so the output first goes to a partial
    /// file next to `path` and replaces `path` only after a complete write (plan 6.5). A
    /// failed write leaves neither the partial file nor a changed destination behind.
    ///
    /// # Errors
    /// If `path` is a source of this composition, the file cannot be written, a source
    /// stream cannot be read or the partial file cannot replace `path`.
    pub fn write(&mut self, path: &Path, options: &WriteOptions) -> Result<()> {
        let spec = WriteSpec {
            min_version: options.min_pdf_version.clone(),
            object_streams: false,
            linearize: false,
        };
        self.write_with(path, &spec)
    }

    /// Writes the output with the given settings, atomically like [`Composer::write`].
    ///
    /// # Errors
    /// As [`Composer::write`].
    pub fn write_with(&mut self, path: &Path, spec: &WriteSpec) -> Result<()> {
        if let Ok(target) = fs::canonicalize(path)
            && self.source_paths.contains(&target)
        {
            return Err(Error::OutputIsSource(path.to_owned()));
        }
        let partial = partial_path(path)?;
        let written = ffi::write_output(self.output.pin_mut(), utf8(&partial)?, spec)
            .map_err(Error::from)
            .and_then(|()| {
                fs::rename(&partial, path).map_err(|source| Error::Replace {
                    path: path.to_owned(),
                    source,
                })
            });
        if written.is_err() {
            let _ = fs::remove_file(&partial);
        }
        written
    }

    /// Writes the output as the base of a file the page writer completes (ADR-0021): the
    /// objects reachable from the catalog and from `keep`, without object streams and with a
    /// classic cross-reference table. Returns the new numbers of `keep` in their order, of
    /// catalog, page tree and information dictionary, and where each object starts.
    ///
    /// # Errors
    /// If the file cannot be written or a source stream cannot be read.
    pub fn write_base(&mut self, path: &Path, keep: &[ObjRef]) -> Result<BaseInfo> {
        Ok(ffi::write_base(self.output.pin_mut(), utf8(path)?, keep)?)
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

/// Reads the PDF `input` and writes it to `output` as `spec` says: object streams,
/// linearization and the minimum version. Streams are copied as they are.
///
/// # Errors
/// If a file cannot be read or written.
pub fn rewrite(input: &Path, output: &Path, spec: &WriteSpec) -> Result<()> {
    Ok(ffi::rewrite_file(utf8(input)?, utf8(output)?, spec)?)
}

/// Partial file for an output at `path`: hidden, in the same directory (so the final
/// rename stays on one file system) and unique within this process and among processes.
fn partial_path(path: &Path) -> Result<PathBuf> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let Some(name) = path.file_name() else {
        return Err(Error::Replace {
            path: path.to_owned(),
            source: io::Error::new(io::ErrorKind::InvalidInput, "no file name"),
        });
    };
    let mut partial = OsString::from(".");
    partial.push(name);
    partial.push(format!(
        ".{}-{}.part",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    Ok(path.with_file_name(partial))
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
