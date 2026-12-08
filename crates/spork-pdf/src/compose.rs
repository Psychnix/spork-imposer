// SPDX-License-Identifier: GPL-3.0-or-later

//! Writes the output files of a job on top of `spork-qpdf` (plan 6.4).
//!
//! Each source page becomes a form XObject once per file and is placed as often as the
//! sheets need it: `q <clip> W n <ctm> cm /Fx Do Q`. Nothing of the source is decoded,
//! converted or rastered. The result depends only on the request (ADR-0016): the time comes
//! from its render context, document ids from a hash of the request.
//!
//! Coordinates: placements are in points on the sheet. The output page is the media (paper
//! or plate) moved to the origin, turned by the page's quarter turn, corrected by the duplex
//! registration (content only, not the boxes) and, for sheets above 14 400 pt, scaled into
//! `/UserUnit`.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use spork_geom::{Point, Quadrant, Rect, Side, Size, Transform};
use spork_model::analysis::SourceAnalysis;
use spork_model::analysis::{IccInfo, OutputIntentInfo, PDFX_INTENT};
use spork_model::compose::{
    ComposeFile, ComposePage, ComposeRequest, ComposeResult, ComposeSource, FileContent,
    HeaderMarkFile, PdfxSource, StreamHeader, pdfx_findings, pdfx_version, standard_name,
};
use spork_model::imposed::{
    FormSource, MarkGeom, MarkOrigin, Path as ClipPath, PathSeg, PlacedMark, Placement, Surface,
};
use spork_model::job::{BleedMode, SourceKind};
use spork_model::layout::DuplexOffset;
use spork_model::output::{FileConflict, OutputMedia, PdfStandard, TrimBoxChoice, VariableMarks};
use spork_model::{ImposedSheet, Issue, IssueCode, IssueLoc, SourceId};
use spork_qpdf::{Composer, FormBBox, ObjRef, WriteSpec};

use crate::analyze::analyze_with;
use crate::fonts::FontBook;
use crate::image::{ImageError, ImageOptions, wrap_image};
use crate::marks::{MarkForms, MarkWriter, PageContext, PageResources, import_mark_file};
use crate::writer::{BaseRoots, PdfOut, reference};

/// Largest page edge PDF allows without `/UserUnit`: 200 in.
pub const MAX_PAGE_EDGE: f64 = 14_400.0;

/// Width of the edge strip that "stretch" spreads over the bleed: 1 mm.
const STRETCH_STRIP: f64 = 72.0 / 25.4;

/// Writing the output failed.
#[derive(Debug, thiserror::Error)]
pub enum ComposeError {
    /// Output files exist and the settings say to ask first.
    #[error("output files exist: {}", .0.join(", "))]
    FilesExist(Vec<String>),
    /// Two files of the request would get the same name.
    #[error("two output files are named {0}")]
    DuplicateOutput(String),
    /// An output file would replace a source.
    #[error("output {0} is a source")]
    OutputIsSource(String),
    /// A placement or page refers to something the request does not contain.
    #[error("the request has no {0}")]
    Missing(String),
    /// A source needs a password that was not given or is wrong.
    #[error("source {0} needs a password")]
    Password(SourceId),
    /// An image source cannot be read.
    #[error("image {path}: {source}")]
    Image {
        /// The image file.
        path: String,
        /// What went wrong.
        #[source]
        source: ImageError,
    },
    /// A file cannot be read or written.
    #[error("{path}: {source}")]
    Io {
        /// The file.
        path: String,
        /// Cause reported by the system.
        #[source]
        source: io::Error,
    },
    /// qpdf failed.
    #[error(transparent)]
    Qpdf(#[from] spork_qpdf::Error),
    /// A file of an image or PDF mark cannot be read.
    #[error("mark file {path}: {message}")]
    MarkFile {
        /// The file.
        path: String,
        /// What went wrong.
        message: String,
    },
    /// A font of a mark cannot be embedded.
    #[error(transparent)]
    Font(#[from] crate::fonts::FontError),
    /// The output cannot be written.
    #[error("output: {0}")]
    Write(#[from] io::Error),
    /// The caller cancelled; no output file was written or changed.
    #[error("output cancelled")]
    Cancelled,
}

/// Progress of the output: steps done and steps in all (pages plus files). Returning `false`
/// cancels. The call with `done == total` comes last, once every file is complete next to
/// its destination and before any destination is replaced; a cancel there still leaves
/// every destination as it was.
pub type Progress<'a> = &'a mut dyn FnMut(u64, u64) -> bool;

/// Writes the files of `request`.
///
/// All files are written next to their destination first and replace it only when every
/// file is complete; on an error or a cancel no destination changes. `passwords` holds the
/// user passwords of encrypted sources.
///
/// # Errors
/// See [`ComposeError`].
pub fn compose(
    request: &ComposeRequest,
    passwords: &BTreeMap<SourceId, String>,
    progress: Progress<'_>,
) -> Result<ComposeResult, ComposeError> {
    let mut feed = Feed {
        whole: &request.sheets,
        fetch: None,
        last: None,
    };
    compose_feed(request, passwords, &mut feed, progress)
}

/// Writes the files of `request` like [`compose`], but takes the sheets one at a time from
/// `fetch` instead of `request.sheets` (spec `vdp` 8). Every file needs its header. Sheets
/// are asked for in the order of the pages; only the last one is kept, so a sheet needed
/// again is asked for again.
///
/// # Errors
/// See [`ComposeError`]; errors of `fetch` end the output.
pub fn compose_stream(
    request: &ComposeRequest,
    passwords: &BTreeMap<SourceId, String>,
    fetch: &mut dyn FnMut(u32) -> Result<ImposedSheet, ComposeError>,
    progress: Progress<'_>,
) -> Result<ComposeResult, ComposeError> {
    let mut feed = Feed {
        whole: &[],
        fetch: Some(fetch),
        last: None,
    };
    compose_feed(request, passwords, &mut feed, progress)
}

/// Where the sheets come from: the request, or one at a time from the caller.
struct Feed<'a> {
    whole: &'a [ImposedSheet],
    fetch: Option<&'a mut dyn FnMut(u32) -> Result<ImposedSheet, ComposeError>>,
    /// The sheet asked for last.
    last: Option<(u32, ImposedSheet)>,
}

impl Feed<'_> {
    fn streamed(&self) -> bool {
        self.fetch.is_some()
    }

    fn sheet(&mut self, index: u32) -> Result<&ImposedSheet, ComposeError> {
        let Some(fetch) = self.fetch.as_mut() else {
            return usize::try_from(index)
                .ok()
                .and_then(|i| self.whole.get(i))
                .ok_or_else(|| ComposeError::Missing(format!("sheet {index}")));
        };
        if self.last.as_ref().is_none_or(|(i, _)| *i != index) {
            // Drop the last sheet before the next one arrives.
            self.last = None;
            let sheet = fetch(index)?;
            self.last = Some((index, sheet));
        }
        self.last
            .as_ref()
            .map(|(_, sheet)| sheet)
            .ok_or_else(|| ComposeError::Missing(format!("sheet {index}")))
    }
}

fn compose_feed(
    request: &ComposeRequest,
    passwords: &BTreeMap<SourceId, String>,
    feed: &mut Feed<'_>,
    progress: Progress<'_>,
) -> Result<ComposeResult, ComposeError> {
    let headers = request
        .files
        .iter()
        .enumerate()
        .map(|(i, file)| match &file.header {
            Some(header) => Ok(effective(header.clone(), file.content)),
            None if feed.streamed() => Err(ComposeError::Missing(format!("header of file {i}"))),
            None => header_of(request, file, feed),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let targets = targets(request, &headers)?;
    let used = used_pages(request, &headers)?;
    let mark_files = mark_files(&headers)?;
    let (intent, intent_source) = choose_intent(request, &used)?;
    let mut issues = pdfx_issues(
        request,
        &used,
        &mark_files,
        intent.as_ref().map(|(info, _)| info),
    );
    let standard = request.settings.standard;
    let mut labelled = standard != PdfStandard::Pdf17
        && !issues.iter().any(|i| i.code == IssueCode::PdfxNotLabeled);
    let needs_user_unit = headers.iter().any(|h| h.max_media_edge > MAX_PAGE_EDGE);
    if labelled && standard == PdfStandard::PdfX1a && needs_user_unit {
        issues.push(
            Issue::new(IssueCode::PdfxNotLabeled, IssueLoc::Job)
                .arg("standard", standard_name(standard))
                .arg("reason", "page_size"),
        );
        labelled = false;
    }
    // Marks and cut lines are drawn in CMYK and separations, which PDF/X allows only with a
    // CMYK output intent.
    let other_intent = intent
        .as_ref()
        .and_then(|(info, _)| info.profile.as_ref())
        .is_some_and(|p| !p.color_space.trim().eq_ignore_ascii_case("CMYK"));
    let has_marks = headers
        .iter()
        .any(|h| h.marks || request.cut_layer && h.cut_lines);
    // Cut lines need their layer, which PDF/X-1a does not have.
    let has_cut_lines = request.cut_layer && headers.iter().any(|h| h.cut_lines);
    if labelled && standard == PdfStandard::PdfX1a && has_cut_lines {
        issues.push(
            Issue::new(IssueCode::PdfxNotLabeled, IssueLoc::Job)
                .arg("standard", standard_name(standard))
                .arg("reason", "layers"),
        );
        labelled = false;
    }
    if labelled && other_intent && has_marks {
        issues.push(
            Issue::new(IssueCode::PdfxNotLabeled, IssueLoc::Job)
                .arg("standard", standard_name(standard))
                .arg("reason", "color")
                .arg("color", "DeviceCMYK"),
        );
        labelled = false;
    }
    // Optional content came with PDF 1.5; marks go into layers except under PDF/X-1a.
    let layered = has_cut_lines
        || request.settings.marks_layer && standard != PdfStandard::PdfX1a && has_marks;
    let version = output_version(
        request,
        &used,
        &mark_files,
        labelled,
        Minimum {
            user_unit: needs_user_unit,
            layers: layered,
        },
    );
    let spec = WriteSpec {
        object_streams: request.settings.object_streams
            && standard != PdfStandard::PdfX1a
            && version_at_least(&version, "1.5"),
        linearize: request.settings.linearize,
        min_version: version,
    };

    let total = request
        .files
        .iter()
        .map(|f| f.pages.len() as u64 + 1)
        .sum::<u64>();
    let mut done = 0;
    let mut staged = Staged::default();
    let ctx = FileContext {
        request,
        passwords,
        intent: intent.as_ref(),
        intent_source,
        labelled,
        seed: seed(request),
    };
    let mut book = FontBook::new();
    for (index, target) in targets.iter().enumerate() {
        let partial = staged.add(target)?;
        let found = ctx.build(
            index,
            &headers[index],
            feed,
            &mut book,
            &partial,
            &spec,
            &mut |step| {
                done += step;
                progress(done, total)
            },
        )?;
        for issue in found {
            if !issues.contains(&issue) {
                issues.push(issue);
            }
        }
        done += 1;
        if !progress(done, total) {
            return Err(ComposeError::Cancelled);
        }
    }
    let files = staged.commit()?;
    Ok(ComposeResult {
        files,
        pdfx: labelled,
        issues,
    })
}

/// Whether a file of `content` shows `mark`; the variable data add the fixed marks of
/// `extra`.
fn shows(content: FileContent, extra: VariableMarks, mark: &PlacedMark) -> bool {
    match content {
        FileContent::All => true,
        FileContent::Background => !mark.variable,
        FileContent::Variable => {
            mark.variable
                || match extra {
                    VariableMarks::None => false,
                    VariableMarks::Crop => mark.crop,
                    VariableMarks::All => true,
                }
        }
    }
}

/// What a file of `content` takes of `header`: the variable data place no pages and draw no
/// cut lines.
fn effective(mut header: StreamHeader, content: FileContent) -> StreamHeader {
    if content == FileContent::Variable {
        header.pages.clear();
        header.cut_lines = false;
    }
    header
}

/// The header of `file` from its sheets.
fn header_of(
    request: &ComposeRequest,
    file: &ComposeFile,
    feed: &mut Feed<'_>,
) -> Result<StreamHeader, ComposeError> {
    let mut header = StreamHeader::default();
    for page in &file.pages {
        let sheet = feed.sheet(page.sheet)?;
        let surface = side(sheet, page.side);
        if file.content != FileContent::Variable {
            for p in surface.placements.iter().filter_map(|p| p.source) {
                header
                    .pages
                    .entry(p.source)
                    .or_default()
                    .insert(p.page_index);
            }
            header.cut_lines |= !surface.cut_lines.is_empty();
        }
        let extra = request.settings.variable_marks;
        for mark in surface
            .marks
            .iter()
            .filter(|m| shows(file.content, extra, m))
        {
            header.marks = true;
            let MarkGeom::Form { source, .. } = &mark.geom else {
                continue;
            };
            let (path, index, image) = match source {
                FormSource::Image { path } => (path, 0, true),
                FormSource::Pdf { path, page } => (path, *page, false),
            };
            match header.mark_files.iter_mut().find(|m| &m.path == path) {
                Some(known) => {
                    known.pages.insert(index);
                }
                None => header.mark_files.push(HeaderMarkFile {
                    path: path.clone(),
                    pages: BTreeSet::from([index]),
                    image,
                    location: match &mark.origin {
                        MarkOrigin::Instance { layout, id } => IssueLoc::Mark {
                            layout: *layout,
                            id: *id,
                        },
                        MarkOrigin::Set { .. }
                        | MarkOrigin::Tiling { .. }
                        | MarkOrigin::RegistrationTest => IssueLoc::Sheet {
                            layout: sheet.id.layout,
                            index: sheet.id.index,
                        },
                    },
                }),
            }
        }
        let m = media(request, sheet);
        header.max_media_edge = header.max_media_edge.max(m.width().max(m.height()));
    }
    Ok(header)
}

/// Source pages placed anywhere in the output, by source.
fn used_pages(
    request: &ComposeRequest,
    headers: &[StreamHeader],
) -> Result<BTreeMap<SourceId, BTreeSet<u32>>, ComposeError> {
    let mut used: BTreeMap<SourceId, BTreeSet<u32>> = BTreeMap::new();
    for (id, pages) in headers.iter().flat_map(|h| &h.pages) {
        source(request, *id)?;
        used.entry(*id).or_default().extend(pages);
    }
    Ok(used)
}

/// Ids of the documents: from the request without its sheets and file headers, so that the
/// same request gives the same file whether its sheets come at once or one by one.
fn seed(request: &ComposeRequest) -> String {
    let files: Vec<_> = request
        .files
        .iter()
        .map(|f| (&f.path, &f.pages, f.content))
        .collect();
    serde_json::to_string(&(
        &request.title,
        &request.producer,
        &request.context,
        &request.settings,
        &request.sources,
        files,
        &request.output_intent,
        request.cut_layer,
    ))
    .unwrap_or_default()
}

/// The header of every file of `request` from its sheets: what the output places, so that the
/// same request can be composed with its sheets one at a time (spec `vdp` 8).
///
/// # Errors
/// If a page refers to a sheet the request lacks.
pub fn file_headers(request: &ComposeRequest) -> Result<Vec<StreamHeader>, ComposeError> {
    let mut feed = Feed {
        whole: &request.sheets,
        fetch: None,
        last: None,
    };
    request
        .files
        .iter()
        .map(|file| header_of(request, file, &mut feed))
        .collect()
}

/// Everything a single file needs besides its pages.
struct FileContext<'a> {
    request: &'a ComposeRequest,
    passwords: &'a BTreeMap<SourceId, String>,
    /// Output intent: its description and, for a profile of the user, its ICC bytes.
    intent: Option<&'a (OutputIntentInfo, Option<Vec<u8>>)>,
    /// Source whose output intents are copied when the user chose no profile.
    intent_source: Option<SourceId>,
    labelled: bool,
    /// Seed of the document ids.
    seed: String,
}

/// What the base of a file holds, under the numbers of the finished file.
struct Base {
    /// Forms of source pages: XObject name and object.
    forms: BTreeMap<(SourceId, u32), (String, ObjRef)>,
    marks: MarkForms,
    intents: Vec<ObjRef>,
    /// Layers of the sources and mark files: group, name, visible.
    layers: Vec<(ObjRef, String, bool)>,
}

impl FileContext<'_> {
    /// Writes file `index` to `path` and returns the findings of its marks; `step(1)` after
    /// each page returns `false` to cancel.
    #[allow(clippy::too_many_arguments, reason = "private helper with one caller")]
    fn build(
        &self,
        index: usize,
        header: &StreamHeader,
        feed: &mut Feed<'_>,
        book: &mut FontBook,
        path: &Path,
        spec: &WriteSpec,
        step: &mut dyn FnMut(u64) -> bool,
    ) -> Result<Vec<Issue>, ComposeError> {
        let request = self.request;
        let file = &request.files[index];
        let base_path = sibling(path, "base")?;
        let _remove_base = RemoveOnDrop(base_path.clone());
        let (mut out, roots, base) = self.base(header, path, &base_path, &spec.min_version)?;

        // PDF/X-1a has no optional content: marks are plain content there.
        let mut marks = MarkWriter::new(
            request.settings.marks_layer && request.settings.standard != PdfStandard::PdfX1a,
            base.marks.clone(),
        );
        let mut tree = PageTree::new(roots.pages, file.pages.len(), request.settings.page_labels);
        // The last background page, to leave out pages equal to it (spec `vdp` 7).
        let mut previous: Option<blake3::Hash> = None;
        for page in &file.pages {
            let sheet = feed.sheet(page.sheet)?;
            let surface = side(sheet, page.side);
            let (content, dict, resources) = self.page(
                &mut out,
                &base,
                sheet,
                surface,
                page,
                file.content,
                &mut marks,
                book,
            )?;
            if file.content == FileContent::Background {
                let mut hasher = blake3::Hasher::new();
                hasher.update(content.as_bytes());
                hasher.update(dict.as_bytes());
                hasher.update(resources.as_bytes());
                let hash = hasher.finalize();
                if previous == Some(hash) {
                    if !step(1) {
                        return Err(ComposeError::Cancelled);
                    }
                    continue;
                }
                previous = Some(hash);
            }
            let stream = out.add_stream("<< >>", content.as_bytes())?;
            let parent = tree.parent(&mut out);
            let object = out.add_object(&format!(
                "<< /Type /Page /Parent {} {dict} /Contents {} /Resources << {resources}>> >>",
                reference(parent),
                reference(stream),
            ))?;
            tree.add(&mut out, object, page)?;
            if !step(1) {
                return Err(ComposeError::Cancelled);
            }
        }

        let finished = marks.finish(book, &mut out)?;
        let mut catalog = format!("<< /Type /Catalog /Pages {}", reference(roots.pages));
        if !base.intents.is_empty() {
            let _ = write!(
                catalog,
                " /OutputIntents {}",
                array(base.intents.iter().copied())
            );
        }
        // Layers of the sources (plan 6.4 item 7), of PDF marks and of the marks (item 6).
        if !base.layers.is_empty() || !finished.groups.is_empty() {
            let sources = base.layers.iter().map(|(o, _, _)| *o);
            let all = array(sources.clone().chain(finished.groups.iter().copied()));
            let order: String = sources.map(|o| format!("{} ", reference(o))).collect();
            let off = array(
                base.layers
                    .iter()
                    .filter(|(_, _, v)| !v)
                    .map(|(o, _, _)| *o),
            );
            let _ = write!(
                catalog,
                " /OCProperties << /OCGs {all} /D << /Name {} /Order [{order}{}] /OFF {off} >> >>",
                text(&request.title),
                finished.order
            );
        }
        // The tree before the catalog: the catalog needs the page labels.
        let labels = tree.finish(&mut out)?;
        if let Some(labels) = labels {
            let _ = write!(catalog, " /PageLabels {labels}");
        }
        // Metadata (plan 6.4 item 10).
        let meta = Metadata::new(&self.seed, request, index, self.labelled);
        let xmp =
            out.add_plain_stream("<< /Type /Metadata /Subtype /XML >>", meta.xmp().as_bytes())?;
        let _ = write!(catalog, " /Metadata {} >>", reference(xmp));
        out.write_object(roots.info, &meta.info())?;
        out.write_object(roots.root, &catalog)?;
        out.finish(roots)?;

        // Object streams and linearization (ADR-0021).
        if spec.object_streams || spec.linearize {
            let packed = sibling(path, "packed")?;
            let _remove_packed = RemoveOnDrop(packed.clone());
            spork_qpdf::rewrite(path, &packed, spec)?;
            fs::rename(&packed, path).map_err(|e| ComposeError::Io {
                path: path.display().to_string(),
                source: e,
            })?;
        }
        Ok(finished.issues)
    }

    /// Builds the base of a file with qpdf, writes it to `base_path` and starts the file at
    /// `path` with its objects.
    fn base(
        &self,
        header: &StreamHeader,
        path: &Path,
        base_path: &Path,
        version: &str,
    ) -> Result<(PdfOut, BaseRoots, Base), ComposeError> {
        let request = self.request;
        let mut out = Output {
            composer: Composer::new()?,
            opened: BTreeMap::new(),
            request,
            passwords: self.passwords,
        };
        let crop = if request.settings.clip_to_crop_box {
            FormBBox::CropBox
        } else {
            FormBBox::MediaBox
        };
        let mut forms = BTreeMap::new();
        for (&id, pages) in &header.pages {
            let handle = out.open(id)?;
            for &page in pages {
                let index = usize::try_from(page).unwrap_or(usize::MAX);
                if index >= out.composer.page_count(handle)? {
                    return Err(ComposeError::Missing(format!(
                        "page {} of source {id}",
                        page + 1
                    )));
                }
                let form = out.composer.import_page(handle, index, crop)?;
                forms.insert((id, page), (format!("P{}", forms.len()), form));
            }
        }
        let mut mark_forms = MarkForms::new();
        let mut mark_pdfs = Vec::new();
        for file in &header.mark_files {
            if let Some(handle) = import_mark_file(
                &mut out.composer,
                &file.path,
                &file.pages,
                file.image,
                &mut mark_forms,
            )? {
                mark_pdfs.push(handle);
            }
        }

        // Output intent (plan 6.4 item 8).
        let intents = match self.intent {
            Some((info, Some(icc))) => {
                let profile = out.composer.add_stream(
                    &format!(
                        "<< /N {} >>",
                        info.profile.as_ref().map_or(4, |p| p.components)
                    ),
                    icc,
                )?;
                vec![out.composer.add_object(&format!(
                    "<< /Type /OutputIntent /S /GTS_PDFX /OutputConditionIdentifier {} \
                     /OutputCondition {} /RegistryName {} /Info {} /DestOutputProfile {} >>",
                    text(&info.condition_identifier),
                    text(&info.condition),
                    text(&info.registry),
                    text(&info.info),
                    reference(profile)
                ))?]
            }
            _ => match self.intent_source {
                Some(source) => {
                    let handle = out.open(source)?;
                    out.composer.import_output_intents(handle)?
                }
                None => Vec::new(),
            },
        };

        // Layers of the sources and of PDF marks (plan 6.4 item 7), names made unique.
        let mut layers: Vec<(ObjRef, String, bool)> = Vec::new();
        let opened: Vec<_> = out.opened.values().chain(&mark_pdfs).copied().collect();
        for handle in opened {
            for layer in out.composer.import_layers(handle)? {
                if layers.iter().any(|(o, _, _)| *o == layer.object) {
                    continue;
                }
                let mut name = layer.name.clone();
                let mut n = 2;
                while layers.iter().any(|(_, existing, _)| *existing == name) {
                    name = format!("{} ({n})", layer.name);
                    n += 1;
                }
                if name != layer.name {
                    out.composer
                        .set_object_key(layer.object, "/Name", &text(&name))?;
                }
                layers.push((layer.object, name, layer.visible));
            }
        }

        let keep: Vec<ObjRef> = forms
            .values()
            .map(|(_, o)| *o)
            .chain(mark_forms.values().map(|(_, o, _)| *o))
            .chain(intents.iter().copied())
            .chain(layers.iter().map(|(o, _, _)| *o))
            .collect();
        let info = out.composer.write_base(base_path, &keep)?;
        let renumbered: BTreeMap<ObjRef, ObjRef> = keep
            .iter()
            .copied()
            .zip(info.keep.iter().copied())
            .collect();
        let new = |o: ObjRef| renumbered.get(&o).copied().unwrap_or(o);
        let base = Base {
            forms: forms
                .into_iter()
                .map(|(k, (name, o))| (k, (name, new(o))))
                .collect(),
            marks: mark_forms
                .into_iter()
                .map(|(k, (name, o, bbox))| (k, (name, new(o), bbox)))
                .collect(),
            intents: intents.into_iter().map(new).collect(),
            layers: layers
                .into_iter()
                .map(|(o, name, visible)| (new(o), name, visible))
                .collect(),
        };
        // The sources stay open only while qpdf writes the base.
        drop(out);
        let (writer, roots) =
            PdfOut::create(path, version, base_path, &info).map_err(|e| ComposeError::Io {
                path: path.display().to_string(),
                source: e,
            })?;
        Ok((writer, roots, base))
    }

    /// The content, the page dictionary entries without `/Type`, `/Parent`, `/Contents` and
    /// `/Resources`, and the resource entries of one sheet side; `content` says what it shows.
    #[allow(clippy::too_many_arguments, reason = "private helper with one caller")]
    fn page(
        &self,
        out: &mut PdfOut,
        base: &Base,
        sheet: &ImposedSheet,
        surface: &Surface,
        page: &ComposePage,
        content: FileContent,
        marks: &mut MarkWriter,
        book: &mut FontBook,
    ) -> Result<(String, String, String), ComposeError> {
        let request = self.request;
        let settings = &request.settings;
        let media = media(request, sheet);
        let geometry = PageGeometry::new(media, page.turn, page.registration.as_deref());
        let mut resources = PageResources::default();

        // Marks below the pages, the pages, marks above, cut lines (plan 6.4 items 3, 5, 6).
        let mut stream = String::new();
        let _ = writeln!(stream, "q {} cm", matrix(geometry.content));
        let mut cx = PageContext {
            out,
            book,
            resources: &mut resources,
            location: IssueLoc::Sheet {
                layout: sheet.id.layout,
                index: sheet.id.index,
            },
        };
        for mark in surface
            .marks
            .iter()
            .filter(|m| !m.above_content && shows(content, settings.variable_marks, m))
        {
            marks.draw(&mut cx, mark, &mut stream)?;
        }
        if content != FileContent::Variable {
            for placement in &surface.placements {
                if let Some(source) = placement.source {
                    let (name, form) = base
                        .forms
                        .get(&(source.source, source.page_index))
                        .ok_or_else(|| {
                            ComposeError::Missing(format!(
                                "page {} of source {} in the base",
                                source.page_index + 1,
                                source.source
                            ))
                        })?;
                    cx.resources.xobjects.insert(name.clone(), *form);
                    draw_placement(&mut stream, placement, name);
                }
            }
        }
        for mark in surface
            .marks
            .iter()
            .filter(|m| m.above_content && shows(content, settings.variable_marks, m))
        {
            marks.draw(&mut cx, mark, &mut stream)?;
        }
        if request.cut_layer && content != FileContent::Variable {
            marks.cut_lines(&mut cx, &surface.cut_lines, &mut stream)?;
        }
        stream.push_str("Q\n");

        let trim = match settings.trim_box {
            TrimBoxChoice::Sheet => Some(sheet.paper_rect),
            TrimBoxChoice::Block => surface
                .placements
                .iter()
                .map(|p| p.trim_rect)
                .reduce(Rect::union),
            TrimBoxChoice::Custom { rect } => {
                let r = rect.to_pt();
                Some(r.translate(sheet.paper_rect.x0, sheet.paper_rect.y0))
            }
        }
        .and_then(|r| r.intersect(media))
        .unwrap_or(media);
        let mut dict = format!(
            "/MediaBox {} /TrimBox {}",
            pdf_rect(geometry.boxes.apply_rect(media)),
            pdf_rect(geometry.boxes.apply_rect(trim))
        );
        if settings.bleed_box {
            let bleed = surface
                .placements
                .iter()
                .filter_map(|p| p.clip.bounds())
                .fold(trim, Rect::union)
                .intersect(media)
                .unwrap_or(media);
            let _ = write!(
                dict,
                " /BleedBox {}",
                pdf_rect(geometry.boxes.apply_rect(bleed))
            );
        }
        if geometry.user_unit > 1.0 {
            let _ = write!(dict, " /UserUnit {}", num(geometry.user_unit));
        }
        Ok((stream, dict, resources.entries()))
    }
}

/// Removes a file when dropped, if it is still there.
struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// The sources opened for the base of one file.
struct Output<'a> {
    composer: Composer,
    /// Sources opened in this document.
    opened: BTreeMap<SourceId, spork_qpdf::SourceId>,
    request: &'a ComposeRequest,
    passwords: &'a BTreeMap<SourceId, String>,
}

impl Output<'_> {
    fn open(&mut self, id: SourceId) -> Result<spork_qpdf::SourceId, ComposeError> {
        if let Some(&handle) = self.opened.get(&id) {
            return Ok(handle);
        }
        let source = source(self.request, id)?;
        let handle = match source.kind {
            SourceKind::Pdf => {
                let password = self.passwords.get(&id).map(String::as_str);
                self.composer
                    .open_source_with(Path::new(&source.path), password)
                    .map_err(|e| match e {
                        spork_qpdf::Error::Password(_) => ComposeError::Password(id),
                        other => other.into(),
                    })?
            }
            SourceKind::Image => {
                let bytes = fs::read(&source.path).map_err(|e| ComposeError::Io {
                    path: source.path.clone(),
                    source: e,
                })?;
                let options = ImageOptions {
                    fallback_dpi: f64::from(source.fallback_dpi.unwrap_or(300)),
                };
                let wrapped = wrap_image(&bytes, &options).map_err(|e| ComposeError::Image {
                    path: source.path.clone(),
                    source: e,
                })?;
                self.composer.open_source_memory(&wrapped.pdf, "image")?
            }
        };
        if self.request.settings.flatten_annotations {
            self.composer.flatten_annotations(handle)?;
        }
        self.opened.insert(id, handle);
        Ok(handle)
    }
}

/// Transformations from sheet points to an output page.
struct PageGeometry {
    /// For the boxes: media to the origin, turned, scaled into user units.
    boxes: Transform,
    /// For the content: as `boxes`, with the duplex registration before the scaling.
    content: Transform,
    user_unit: f64,
}

impl PageGeometry {
    fn new(media: Rect, turn: Quadrant, registration: Option<&DuplexOffset>) -> Self {
        let size = Size::new(media.width(), media.height());
        let placed = Transform::translate(-media.x0, -media.y0)
            .then(Transform::quadrant_in_place(turn, size));
        let page = turn.rotate_size(size);
        let longest = page.w.max(page.h);
        let user_unit = if longest > MAX_PAGE_EDGE {
            (longest / MAX_PAGE_EDGE).ceil()
        } else {
            1.0
        };
        let unit = Transform::scale(1.0 / user_unit, 1.0 / user_unit);
        let corrected = match registration {
            Some(r) => placed.then(r.transform(page)),
            None => placed,
        };
        Self {
            boxes: placed.then(unit),
            content: corrected.then(unit),
            user_unit,
        }
    }
}

/// Draws one placement: the page clipped to its clip path and, for generated bleed, its
/// mirrored or stretched copies on the bleed strips (plan 6.4 items 3 and 4).
fn draw_placement(out: &mut String, placement: &Placement, form: &str) {
    let clip = path_ops(&placement.clip);
    let ctm = matrix(placement.ctm);
    let generated = placement
        .generated_bleed
        .filter(|g| g.mode != BleedMode::Scale);
    let Some(bleed) = generated else {
        let _ = writeln!(out, "q {clip}W n {ctm} cm /{form} Do Q");
        return;
    };
    // A freely rotated slot: the strips are laid out in the frame of the trim before the
    // rotation, and the frame is turned into place on the sheet.
    let framed = bleed
        .frame
        .and_then(|f| f.turn.inverse().map(|back| (f, back)));
    let (t, turn, ctm) = match framed {
        Some((f, back)) => (
            f.trim,
            format!("{} cm ", matrix(f.turn)),
            matrix(placement.ctm.then(back)),
        ),
        None => (placement.trim_rect, String::new(), ctm),
    };
    let _ = writeln!(
        out,
        "q {clip}W n {turn}{} re W n {ctm} cm /{form} Do Q",
        rect_ops(t)
    );
    let ins = bleed.insets;
    // Copies left, right, bottom, top and the four corners: the strip, and the reflection
    // (or stretch) of the page across the trim edge(s) of that strip.
    let mode = bleed.mode;
    let left = (
        t.x0 - ins.left,
        t.x0,
        edge_map(t.x0, ins.left, t.width(), mode),
    );
    let right = (
        t.x1,
        t.x1 + ins.right,
        edge_map(t.x1, ins.right, t.width(), mode),
    );
    let bottom = (
        t.y0 - ins.bottom,
        t.y0,
        edge_map(t.y0, ins.bottom, t.height(), mode),
    );
    let top = (
        t.y1,
        t.y1 + ins.top,
        edge_map(t.y1, ins.top, t.height(), mode),
    );
    let middle_x = (t.x0, t.x1, None);
    let middle_y = (t.y0, t.y1, None);
    for (x, y) in [
        (left, middle_y),
        (right, middle_y),
        (middle_x, bottom),
        (middle_x, top),
        (left, bottom),
        (right, bottom),
        (left, top),
        (right, top),
    ] {
        let strip = Rect::new(x.0, y.0, x.1, y.1);
        if strip.width() <= 0.0 || strip.height() <= 0.0 {
            continue;
        }
        let (sx, ex) = x.2.unwrap_or((1.0, 0.0));
        let (sy, ey) = y.2.unwrap_or((1.0, 0.0));
        let map = Transform::new(sx, 0.0, 0.0, sy, ex, ey);
        let _ = writeln!(
            out,
            "q {clip}W n {turn}{} re W n {} cm {ctm} cm /{form} Do Q",
            rect_ops(strip),
            matrix(map)
        );
    }
}

/// The map of one axis for a bleed strip at trim edge `edge`: `x → scale·x + offset`.
/// Mirroring reflects across the edge; stretching reflects the outer 1 mm of the page and
/// spreads it over the bleed width, so the strip joins the page without a seam.
fn edge_map(edge: f64, width: f64, page: f64, mode: BleedMode) -> Option<(f64, f64)> {
    if width <= 0.0 {
        return None;
    }
    let factor = match mode {
        BleedMode::Stretch => width / STRETCH_STRIP.min(page),
        BleedMode::Mirror | BleedMode::Scale => 1.0,
    };
    // x' = edge − factor·(x − edge)
    Some((-factor, edge * (1.0 + factor)))
}

/// PDF path operators of a clip path, ending with a space before `W`.
pub(crate) fn path_ops(path: &ClipPath) -> String {
    let mut s = String::new();
    for seg in &path.0 {
        let _ = match *seg {
            PathSeg::MoveTo { to } => write!(s, "{} m ", point(to)),
            PathSeg::LineTo { to } => write!(s, "{} l ", point(to)),
            PathSeg::CurveTo { c1, c2, to } => {
                write!(s, "{} {} {} c ", point(c1), point(c2), point(to))
            }
            PathSeg::Close => write!(s, "h "),
        };
    }
    s
}

fn point(p: Point) -> String {
    format!("{} {}", num(p.x), num(p.y))
}

fn rect_ops(r: Rect) -> String {
    format!(
        "{} {} {} {}",
        num(r.x0),
        num(r.y0),
        num(r.width()),
        num(r.height())
    )
}

fn pdf_rect(r: Rect) -> String {
    format!("[{} {} {} {}]", num(r.x0), num(r.y0), num(r.x1), num(r.y1))
}

fn matrix(t: Transform) -> String {
    t.to_array().map(num).join(" ")
}

/// A number for PDF: rounded to 4 decimals, without trailing zeros (ADR-0016).
#[must_use]
pub fn num(value: f64) -> String {
    let mut s = format!("{value:.4}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" { "0".to_owned() } else { s }
}

fn array(objects: impl Iterator<Item = ObjRef>) -> String {
    let mut out = String::from("[");
    for (i, o) in objects.enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let _ = write!(out, "{} {} R", o.id, o.generation);
    }
    out.push(']');
    out
}

/// Pages per node of the page tree and per leaf of the page label tree of a long file, so
/// that the writer keeps the pages of one node only (spec `vdp` 8).
const PAGES_PER_NODE: usize = 1024;

/// The page tree and the page labels of a file as its pages are written. A file of at most
/// [`PAGES_PER_NODE`] pages gets a flat tree and its labels in the catalog; a longer one a
/// node per [`PAGES_PER_NODE`] pages under the root, written as soon as it is full, and a
/// number tree with a leaf per node.
struct PageTree {
    root: ObjRef,
    chunked: bool,
    labelled: bool,
    /// The node the next page goes under, reserved with its first page.
    node: Option<ObjRef>,
    /// Pages of the current node (all pages of a flat tree).
    kids: Vec<ObjRef>,
    /// Their labels, `index label` each.
    labels: String,
    /// Index of the first page of the current node.
    first: usize,
    /// Pages written.
    count: usize,
    /// Written nodes.
    nodes: Vec<ObjRef>,
    /// Written leaves of the label tree.
    leaves: Vec<ObjRef>,
}

impl PageTree {
    fn new(root: ObjRef, pages: usize, labelled: bool) -> Self {
        Self {
            root,
            chunked: pages > PAGES_PER_NODE,
            labelled,
            node: None,
            kids: Vec::new(),
            labels: String::new(),
            first: 0,
            count: 0,
            nodes: Vec::new(),
            leaves: Vec::new(),
        }
    }

    /// The parent of the next page.
    fn parent(&mut self, out: &mut PdfOut) -> ObjRef {
        if self.chunked {
            *self.node.get_or_insert_with(|| out.reserve())
        } else {
            self.root
        }
    }

    /// Adds the page `object`, written under [`Self::parent`].
    fn add(&mut self, out: &mut PdfOut, object: ObjRef, page: &ComposePage) -> io::Result<()> {
        if self.labelled {
            let _ = write!(
                self.labels,
                "{} {} ",
                self.count,
                page_label(self.count, page)
            );
        }
        self.kids.push(object);
        self.count += 1;
        if self.chunked && self.kids.len() == PAGES_PER_NODE {
            self.flush(out)?;
        }
        Ok(())
    }

    /// Writes the current node and its label leaf.
    fn flush(&mut self, out: &mut PdfOut) -> io::Result<()> {
        let Some(node) = self.node.take() else {
            return Ok(());
        };
        out.write_object(
            node,
            &format!(
                "<< /Type /Pages /Parent {} /Kids {} /Count {} >>",
                reference(self.root),
                array(self.kids.iter().copied()),
                self.kids.len()
            ),
        )?;
        self.nodes.push(node);
        if self.labelled {
            let leaf = out.add_object(&format!(
                "<< /Limits [{} {}] /Nums [ {}] >>",
                self.first,
                self.count - 1,
                self.labels
            ))?;
            self.leaves.push(leaf);
        }
        self.kids.clear();
        self.labels.clear();
        self.first = self.count;
        Ok(())
    }

    /// Writes the root; returns the page labels for the catalog, if wanted.
    fn finish(mut self, out: &mut PdfOut) -> io::Result<Option<String>> {
        if self.chunked {
            self.flush(out)?;
            out.write_object(
                self.root,
                &format!(
                    "<< /Type /Pages /Kids {} /Count {} >>",
                    array(self.nodes.iter().copied()),
                    self.count
                ),
            )?;
            Ok(self
                .labelled
                .then(|| format!("<< /Kids {} >>", array(self.leaves.iter().copied()))))
        } else {
            out.write_object(
                self.root,
                &format!(
                    "<< /Type /Pages /Kids {} /Count {} >>",
                    array(self.kids.iter().copied()),
                    self.count
                ),
            )?;
            Ok(self
                .labelled
                .then(|| format!("<< /Nums [ {}] >>", self.labels)))
        }
    }
}

/// A PDF text string: literal for printable ASCII, UTF-16BE with byte order mark otherwise.
#[must_use]
pub fn text(s: &str) -> String {
    if s.chars().all(|c| (' '..='~').contains(&c)) {
        let mut out = String::from("(");
        for c in s.chars() {
            if matches!(c, '(' | ')' | '\\') {
                out.push('\\');
            }
            out.push(c);
        }
        out.push(')');
        return out;
    }
    let mut out = String::from("<FEFF");
    for unit in s.encode_utf16() {
        let _ = write!(out, "{unit:04X}");
    }
    out.push('>');
    out
}

/// Page label entry of the `/PageLabels` number tree.
fn page_label(index: usize, page: &ComposePage) -> String {
    match &page.label {
        Some(label) => format!("<< /P {} >>", text(label)),
        None => format!("<< /S /D /St {} >>", index + 1),
    }
}

/// One side of a sheet; a sheet without a back of its own prints the front on both.
fn side(sheet: &ImposedSheet, side: Side) -> &Surface {
    match side {
        Side::Front => &sheet.front,
        Side::Back => sheet.back.as_ref().unwrap_or(&sheet.front),
    }
}

fn source(request: &ComposeRequest, id: SourceId) -> Result<&ComposeSource, ComposeError> {
    request
        .sources
        .iter()
        .find(|s| s.id == id)
        .ok_or_else(|| ComposeError::Missing(format!("source {id}")))
}

/// MediaBox of a sheet in sheet coordinates.
fn media(request: &ComposeRequest, sheet: &ImposedSheet) -> Rect {
    match (request.settings.media, sheet.plate_rect) {
        (OutputMedia::Plate, Some(plate)) => plate,
        _ => sheet.paper_rect,
    }
}

/// The output intent: the user's profile, else the first intent of the first placed source
/// that has one (plan 6.4 item 8).
#[allow(clippy::type_complexity, reason = "private helper with one caller")]
fn choose_intent(
    request: &ComposeRequest,
    used: &BTreeMap<SourceId, BTreeSet<u32>>,
) -> Result<
    (
        Option<(OutputIntentInfo, Option<Vec<u8>>)>,
        Option<SourceId>,
    ),
    ComposeError,
> {
    if let Some(profile) = &request.output_intent {
        let icc = fs::read(&profile.path).map_err(|e| ComposeError::Io {
            path: profile.path.clone(),
            source: e,
        })?;
        let space = icc
            .get(16..20)
            .map(|b| String::from_utf8_lossy(b).trim().to_owned())
            .unwrap_or_default();
        let components = match space.as_str() {
            "GRAY" => 1,
            "RGB" | "Lab" => 3,
            _ => 4,
        };
        let info = OutputIntentInfo {
            subtype: PDFX_INTENT.into(),
            condition_identifier: profile.identifier.clone(),
            condition: profile.condition.clone(),
            registry: profile.registry.clone(),
            info: profile.condition.clone(),
            profile: Some(IccInfo {
                description: profile.condition.clone(),
                color_space: space,
                components,
                hash: blake3::hash(&icc).to_hex().to_string(),
            }),
        };
        return Ok((Some((info, Some(icc))), None));
    }
    // The first PDF/X intent of a placed source. Plain PDF also takes another kind (e.g. of
    // PDF/A) when there is none; under PDF/X that would claim a printing condition the file
    // does not have, so the label is withheld instead (`pdfx_findings`).
    let placed = || {
        request
            .sources
            .iter()
            .filter(|s| used.contains_key(&s.id))
            .flat_map(|s| s.analysis.report.output_intents.iter().map(|i| (s.id, i)))
    };
    let found = placed().find(|(_, i)| i.is_pdfx()).or_else(|| {
        if request.settings.standard == PdfStandard::Pdf17 {
            placed().next()
        } else {
            None
        }
    });
    Ok(found.map_or((None, None), |(id, info)| {
        (Some((info.clone(), None)), Some(id))
    }))
}

fn pdfx_issues(
    request: &ComposeRequest,
    used: &BTreeMap<SourceId, BTreeSet<u32>>,
    mark_files: &[MarkFile],
    intent: Option<&OutputIntentInfo>,
) -> Vec<Issue> {
    let sources: Vec<PdfxSource<'_>> = request
        .sources
        .iter()
        .filter_map(|s| {
            used.get(&s.id).map(|pages| PdfxSource {
                id: s.id,
                analysis: &s.analysis,
                pages,
            })
        })
        .chain(mark_files.iter().map(|m| PdfxSource {
            id: m.id,
            analysis: &m.analysis,
            pages: &m.pages,
        }))
        .collect();
    let mut issues = pdfx_findings(request.settings.standard, &sources, intent);
    // Findings of mark files point to the mark, not to a source.
    for issue in &mut issues {
        if let IssueLoc::Source { id } = issue.location
            && let Some(mark) = mark_files.iter().find(|m| m.id == id)
        {
            issue.location = mark.location.clone();
            issue.args.insert("file".to_owned(), mark.path.clone());
        }
    }
    issues
}

/// A PDF or image placed by a form mark, with its analysis for the PDF/X check.
struct MarkFile {
    /// Stand-in source id, derived from the path.
    id: SourceId,
    path: String,
    analysis: SourceAnalysis,
    /// Pages placed, from 0.
    pages: BTreeSet<u32>,
    /// The first mark that places it.
    location: IssueLoc,
}

/// The files of the form marks of every file, analysed.
fn mark_files(headers: &[StreamHeader]) -> Result<Vec<MarkFile>, ComposeError> {
    let mut found: Vec<MarkFile> = Vec::new();
    for file in headers.iter().flat_map(|h| &h.mark_files) {
        if let Some(known) = found.iter_mut().find(|m| m.path == file.path) {
            known.pages.extend(&file.pages);
            continue;
        }
        let analysis = analyze_with(
            Path::new(&file.path),
            None,
            &ImageOptions::default(),
            &mut |_, _| true,
        )
        .map_err(|e| ComposeError::MarkFile {
            path: file.path.clone(),
            message: e.to_string(),
        })?;
        let hash = blake3::hash(file.path.as_bytes());
        let mut bytes = [0u8; 16];
        bytes.copy_from_slice(&hash.as_bytes()[..16]);
        found.push(MarkFile {
            id: SourceId(uuid::Uuid::new_v8(bytes)),
            path: file.path.clone(),
            analysis,
            pages: file.pages.clone(),
            location: file.location.clone(),
        });
    }
    Ok(found)
}

/// Features of the output that need a newer PDF version than the standard's.
#[derive(Clone, Copy, Debug)]
struct Minimum {
    /// `UserUnit` (PDF 1.6).
    user_unit: bool,
    /// Generated optional content groups (PDF 1.5).
    layers: bool,
}

/// PDF version of the output: the highest of the placed sources and the standard (plan 6.4
/// item 1), raised for what the output itself adds.
fn output_version(
    request: &ComposeRequest,
    used: &BTreeMap<SourceId, BTreeSet<u32>>,
    mark_files: &[MarkFile],
    labelled: bool,
    minimum: Minimum,
) -> String {
    let base = match request.settings.standard {
        standard @ (PdfStandard::PdfX4 | PdfStandard::PdfX1a) => {
            pdfx_version(standard).unwrap_or("1.7")
        }
        PdfStandard::Pdf17 => "1.7",
    };
    let mut version = base.to_owned();
    if !labelled {
        let placed = request
            .sources
            .iter()
            .filter(|s| used.contains_key(&s.id))
            .map(|s| &s.analysis)
            .chain(mark_files.iter().map(|m| &m.analysis));
        for analysis in placed {
            let v = &analysis.meta.pdf_version;
            if !version_at_least(&version, v) {
                version.clone_from(v);
            }
        }
    }
    let needed = [(minimum.layers, "1.5"), (minimum.user_unit, "1.6")];
    for (_, min) in needed.into_iter().filter(|(needed, _)| *needed) {
        if !version_at_least(&version, min) {
            min.clone_into(&mut version);
        }
    }
    version
}

fn version_at_least(version: &str, min: &str) -> bool {
    let parse = |v: &str| {
        let mut parts = v.trim().split('.').map(|p| p.parse::<u32>().unwrap_or(0));
        (parts.next().unwrap_or(0), parts.next().unwrap_or(0))
    };
    parse(version) >= parse(min)
}

/// Destinations of the files after the conflict strategy, checked against the sources.
fn targets(
    request: &ComposeRequest,
    headers: &[StreamHeader],
) -> Result<Vec<PathBuf>, ComposeError> {
    // Everything the output reads: sources, the files of image and PDF marks and the ICC
    // profile of the output intent.
    let marks = headers.iter().flat_map(|h| &h.mark_files).map(|m| &m.path);
    let inputs: BTreeSet<PathBuf> = request
        .sources
        .iter()
        .map(|s| &s.path)
        .chain(marks)
        .chain(request.output_intent.as_ref().map(|i| &i.path))
        .filter_map(|p| fs::canonicalize(p).ok())
        .collect();
    // Destinations are compared by their canonical folder and name, so two spellings of
    // one file count as the same.
    let identity = |p: &Path| canonical_target(p).unwrap_or_else(|| p.to_owned());
    let mut claimed = BTreeSet::new();
    let mut existing = Vec::new();
    let mut out = Vec::new();
    for file in &request.files {
        let wanted = PathBuf::from(&file.path);
        let mut target = wanted.clone();
        match request.settings.on_conflict {
            FileConflict::Number => {
                let mut n = 2;
                while target.exists() || claimed.contains(&identity(&target)) {
                    target = numbered(&wanted, n);
                    n += 1;
                }
            }
            FileConflict::Overwrite | FileConflict::Ask => {
                if claimed.contains(&identity(&target)) {
                    return Err(ComposeError::DuplicateOutput(file.path.clone()));
                }
                if request.settings.on_conflict == FileConflict::Ask && target.exists() {
                    existing.push(file.path.clone());
                }
            }
        }
        if target.is_dir() {
            return Err(ComposeError::Io {
                path: file.path.clone(),
                source: io::Error::new(io::ErrorKind::IsADirectory, "is a folder"),
            });
        }
        if inputs.contains(&identity(&target)) {
            return Err(ComposeError::OutputIsSource(file.path.clone()));
        }
        claimed.insert(identity(&target));
        out.push(target);
    }
    if !existing.is_empty() {
        return Err(ComposeError::FilesExist(existing));
    }
    Ok(out)
}

/// `name.pdf` → `name-2.pdf`.
fn numbered(path: &Path, n: u32) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default();
    let mut name = OsString::from(stem);
    name.push(format!("-{n}"));
    if let Some(ext) = path.extension() {
        name.push(".");
        name.push(ext);
    }
    path.with_file_name(name)
}

fn canonical_target(path: &Path) -> Option<PathBuf> {
    let dir = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    Some(fs::canonicalize(dir).ok()?.join(path.file_name()?))
}

/// Files written next to their destinations, waiting to replace them.
#[derive(Default)]
struct Staged {
    files: Vec<(PathBuf, PathBuf)>,
    committed: bool,
}

impl Staged {
    fn add(&mut self, target: &Path) -> Result<PathBuf, ComposeError> {
        let partial = sibling(target, "staged")?;
        self.files.push((partial.clone(), target.to_owned()));
        Ok(partial)
    }

    /// Moves every file into place. Existing destinations are first moved aside; if any
    /// step fails, the new files are taken back and the old ones restored.
    fn commit(mut self) -> Result<Vec<String>, ComposeError> {
        let mut moved_aside: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut placed: Vec<PathBuf> = Vec::new();
        let mut step = || -> Result<(), ComposeError> {
            for (partial, target) in &self.files {
                let io = |e| ComposeError::Io {
                    path: target.display().to_string(),
                    source: e,
                };
                if fs::symlink_metadata(target).is_ok() {
                    let aside = sibling(target, "old")?;
                    fs::rename(target, &aside).map_err(io)?;
                    moved_aside.push((aside, target.clone()));
                }
                fs::rename(partial, target).map_err(io)?;
                placed.push(target.clone());
            }
            Ok(())
        };
        if let Err(e) = step() {
            for target in &placed {
                let _ = fs::remove_file(target);
            }
            for (aside, target) in moved_aside.iter().rev() {
                let _ = fs::rename(aside, target);
            }
            return Err(e);
        }
        for (aside, _) in &moved_aside {
            let _ = fs::remove_file(aside);
        }
        self.committed = true;
        Ok(self
            .files
            .iter()
            .map(|(_, target)| target.display().to_string())
            .collect())
    }
}

/// A hidden file next to `target`, unique for this process: `.name.<pid>-<n>.<kind>`.
fn sibling(target: &Path, kind: &str) -> Result<PathBuf, ComposeError> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let name = target
        .file_name()
        .ok_or_else(|| ComposeError::Missing(format!("file name in {}", target.display())))?;
    let mut hidden = OsString::from(".");
    hidden.push(name);
    hidden.push(format!(
        ".{}-{}.{kind}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    Ok(target.with_file_name(hidden))
}

impl Drop for Staged {
    fn drop(&mut self) {
        if !self.committed {
            for (partial, _) in &self.files {
                let _ = fs::remove_file(partial);
            }
        }
    }
}

/// Document information and XMP of one file.
struct Metadata {
    title: String,
    producer: String,
    /// `D:YYYYMMDDHHmmSS+HH'mm'`.
    pdf_date: String,
    /// `YYYY-MM-DDTHH:mm:SS+HH:mm`.
    xmp_date: String,
    document_id: String,
    instance_id: String,
    pdfx: Option<&'static str>,
}

impl Metadata {
    fn new(seed: &str, request: &ComposeRequest, file: usize, labelled: bool) -> Self {
        let ctx = &request.context;
        let t = spork_expr::DateTime::from_unix(ctx.now, ctx.utc_offset_minutes);
        let offset = ctx.utc_offset_minutes;
        let sign = if offset < 0 { '-' } else { '+' };
        let (oh, om) = (offset.unsigned_abs() / 60, offset.unsigned_abs() % 60);
        let pdf_date = format!(
            "D:{:04}{:02}{:02}{:02}{:02}{:02}{sign}{oh:02}'{om:02}'",
            t.year, t.month, t.day, t.hour, t.minute, t.second
        );
        let xmp_date = format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{sign}{oh:02}:{om:02}",
            t.year, t.month, t.day, t.hour, t.minute, t.second
        );
        // Ids from the request: the same request gives the same file.
        let id = |kind: &str| {
            let mut hasher = blake3::Hasher::new();
            hasher.update(seed.as_bytes());
            hasher.update(format!("\0{kind}\0{file}").as_bytes());
            uuid(hasher.finalize().as_bytes())
        };
        Self {
            title: request.title.clone(),
            producer: request.producer.clone(),
            pdf_date,
            xmp_date,
            document_id: id("document"),
            instance_id: id("instance"),
            pdfx: labelled.then(|| standard_name(request.settings.standard)),
        }
    }

    fn info(&self) -> String {
        let mut info = format!(
            "<< /Title {} /Producer {} /Creator {} /CreationDate {} /ModDate {} /Trapped /False",
            text(&self.title),
            text(&self.producer),
            text(&self.producer),
            text(&self.pdf_date),
            text(&self.pdf_date)
        );
        if let Some(pdfx) = self.pdfx {
            let _ = write!(info, " /GTS_PDFXVersion {}", text(pdfx));
        }
        info.push_str(" >>");
        info
    }

    fn xmp(&self) -> String {
        let pdfx = self.pdfx.map_or_else(String::new, |v| {
            format!(
                "   <pdfxid:GTS_PDFXVersion>{}</pdfxid:GTS_PDFXVersion>\n",
                xml(v)
            )
        });
        format!(
            "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
             <x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n\
             <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
             <rdf:Description rdf:about=\"\"\n\
             \x20 xmlns:dc=\"http://purl.org/dc/elements/1.1/\"\n\
             \x20 xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"\n\
             \x20 xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\"\n\
             \x20 xmlns:xmpMM=\"http://ns.adobe.com/xap/1.0/mm/\"\n\
             \x20 xmlns:pdfxid=\"http://www.npes.org/pdfx/ns/id/\">\n\
             \x20  <dc:format>application/pdf</dc:format>\n\
             \x20  <dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{title}</rdf:li></rdf:Alt></dc:title>\n\
             \x20  <xmp:CreateDate>{date}</xmp:CreateDate>\n\
             \x20  <xmp:ModifyDate>{date}</xmp:ModifyDate>\n\
             \x20  <xmp:MetadataDate>{date}</xmp:MetadataDate>\n\
             \x20  <xmp:CreatorTool>{producer}</xmp:CreatorTool>\n\
             \x20  <pdf:Producer>{producer}</pdf:Producer>\n\
             \x20  <pdf:Trapped>False</pdf:Trapped>\n\
             \x20  <xmpMM:DocumentID>uuid:{doc}</xmpMM:DocumentID>\n\
             \x20  <xmpMM:InstanceID>uuid:{instance}</xmpMM:InstanceID>\n\
             \x20  <xmpMM:VersionID>1</xmpMM:VersionID>\n\
             \x20  <xmpMM:RenditionClass>default</xmpMM:RenditionClass>\n\
             {pdfx}\
             </rdf:Description>\n\
             </rdf:RDF>\n\
             </x:xmpmeta>\n\
             <?xpacket end=\"w\"?>",
            title = xml(&self.title),
            date = self.xmp_date,
            producer = xml(&self.producer),
            doc = self.document_id,
            instance = self.instance_id,
        )
    }
}

/// A name-based UUID (RFC 9562 version 8) from hash bytes.
fn uuid(hash: &[u8; 32]) -> String {
    let mut b = [0u8; 16];
    b.copy_from_slice(&hash[..16]);
    b[6] = (b[6] & 0x0f) | 0x80;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

fn xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_commit_restores_the_old_files() {
        let dir = std::env::temp_dir().join(format!("spork-commit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.pdf"), dir.join("b.pdf"));
        fs::write(&a, "old a").unwrap();
        fs::write(&b, "old b").unwrap();
        let mut staged = Staged::default();
        fs::write(staged.add(&a).unwrap(), "new a").unwrap();
        // The second staged file is missing: its rename fails after `a` was replaced.
        let _ = staged.add(&b).unwrap();
        assert!(staged.commit().is_err());
        assert_eq!(fs::read_to_string(&a).unwrap(), "old a");
        assert_eq!(fs::read_to_string(&b).unwrap(), "old b");
        let mut left: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["a.pdf", "b.pdf"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn text_strings() {
        assert_eq!(text("Bogen 1 (A)"), r"(Bogen 1 \(A\))");
        assert_eq!(
            text("Rückseite"),
            "<FEFF005200FC0063006B00730065006900740065>"
        );
    }

    #[test]
    fn numbered_names() {
        assert_eq!(
            numbered(Path::new("out/a.pdf"), 2),
            PathBuf::from("out/a-2.pdf")
        );
        assert_eq!(numbered(Path::new("a"), 3), PathBuf::from("a-3"));
    }

    #[test]
    fn mirror_and_stretch_maps() {
        // Mirror across x = 10: 12 → 8.
        let (s, o) = edge_map(10.0, 3.0, 100.0, BleedMode::Mirror).unwrap();
        assert!((s * 12.0 + o - 8.0).abs() < 1e-9);
        // Stretch: the outer 1 mm inside the edge fills the 3 mm bleed.
        let (s, o) = edge_map(10.0, 3.0 * STRETCH_STRIP, 100.0, BleedMode::Stretch).unwrap();
        assert!((s * (10.0 + STRETCH_STRIP) + o - (10.0 - 3.0 * STRETCH_STRIP)).abs() < 1e-9);
        assert!((s * 10.0 + o - 10.0).abs() < 1e-9);
        assert_eq!(edge_map(10.0, 0.0, 100.0, BleedMode::Mirror), None);
    }

    #[test]
    fn large_sheets_get_a_user_unit() {
        let g = PageGeometry::new(Rect::new(0.0, 0.0, 20_000.0, 1_000.0), Quadrant::R0, None);
        assert!((g.user_unit - 2.0).abs() < 1e-12);
        let media = g.boxes.apply_rect(Rect::new(0.0, 0.0, 20_000.0, 1_000.0));
        assert!(media.approx_eq(Rect::new(0.0, 0.0, 10_000.0, 500.0)));
        let g = PageGeometry::new(Rect::new(0.0, 0.0, 14_400.0, 100.0), Quadrant::R0, None);
        assert!((g.user_unit - 1.0).abs() < 1e-12);
    }

    #[test]
    fn turned_pages_start_at_the_origin() {
        let media = Rect::new(10.0, 20.0, 310.0, 220.0);
        let g = PageGeometry::new(media, Quadrant::R90, None);
        assert!(
            g.boxes
                .apply_rect(media)
                .approx_eq(Rect::new(0.0, 0.0, 200.0, 300.0))
        );
        // The sheet's lower left corner goes to the upper left of the upright page.
        let p = g.boxes.apply(Point::new(10.0, 20.0));
        assert!(p.approx_eq(Point::new(0.0, 300.0)));
    }

    #[test]
    fn registration_shifts_the_content_only() {
        let media = Rect::new(0.0, 0.0, 200.0, 100.0);
        let r = DuplexOffset {
            dx: spork_geom::Length::pt(2.0),
            dy: spork_geom::Length::pt(-1.0),
            ..DuplexOffset::default()
        };
        let g = PageGeometry::new(media, Quadrant::R0, Some(&r));
        assert!(
            g.boxes
                .apply(Point::new(0.0, 0.0))
                .approx_eq(Point::new(0.0, 0.0))
        );
        assert!(
            g.content
                .apply(Point::new(0.0, 0.0))
                .approx_eq(Point::new(2.0, -1.0))
        );
        // A quarter turn about the page centre.
        let r = DuplexOffset {
            rotation: 90.0,
            ..DuplexOffset::default()
        };
        let g = PageGeometry::new(media, Quadrant::R0, Some(&r));
        assert!(
            g.content
                .apply(Point::new(100.0, 50.0))
                .approx_eq(Point::new(100.0, 50.0))
        );
        assert!(
            g.content
                .apply(Point::new(110.0, 50.0))
                .approx_eq(Point::new(100.0, 40.0))
        );
    }

    #[test]
    fn ids_are_uuids() {
        let id = uuid(&[0xab; 32]);
        assert_eq!(id, "abababab-abab-8bab-abab-abababababab");
    }
}
