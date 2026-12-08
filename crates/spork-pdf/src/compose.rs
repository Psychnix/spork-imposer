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
    ComposePage, ComposeRequest, ComposeResult, ComposeSource, PdfxSource, pdfx_findings,
    pdfx_version, standard_name,
};
use spork_model::imposed::{
    FormSource, MarkGeom, MarkOrigin, Path as ClipPath, PathSeg, Placement, Surface,
};
use spork_model::job::{BleedMode, SourceKind};
use spork_model::layout::DuplexOffset;
use spork_model::output::{FileConflict, OutputMedia, PdfStandard, TrimBoxChoice};
use spork_model::{ImposedSheet, Issue, IssueCode, IssueLoc, SourceId};
use spork_qpdf::{Composer, FormBBox, ObjRef, WriteSpec};

use crate::analyze::analyze_with;
use crate::fonts::FontBook;
use crate::image::{ImageError, ImageOptions, wrap_image};
use crate::marks::{MarkWriter, PageContext, PageResources};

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
    let targets = targets(request)?;
    let used = used_pages(request)?;
    let mark_files = mark_files(request)?;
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
    let needs_user_unit = request.files.iter().flat_map(|f| &f.pages).any(|page| {
        sheet(request, page.sheet).is_ok_and(|s| {
            let m = media(request, s);
            m.width().max(m.height()) > MAX_PAGE_EDGE
        })
    });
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
    let has_marks = request.files.iter().flat_map(|f| &f.pages).any(|page| {
        sheet(request, page.sheet).is_ok_and(|s| {
            let surface = side(s, page.side);
            !surface.marks.is_empty() || request.cut_layer && !surface.cut_lines.is_empty()
        })
    });
    // Cut lines need their layer, which PDF/X-1a does not have.
    let has_cut_lines = request.cut_layer
        && request.files.iter().flat_map(|f| &f.pages).any(|page| {
            sheet(request, page.sheet).is_ok_and(|s| !side(s, page.side).cut_lines.is_empty())
        });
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
    };
    let mut book = FontBook::new();
    for (index, target) in targets.iter().enumerate() {
        let (mut composer, found) = ctx.build(index, &mut book, &mut |step| {
            done += step;
            progress(done, total)
        })?;
        for issue in found {
            if !issues.contains(&issue) {
                issues.push(issue);
            }
        }
        let partial = staged.add(target)?;
        composer.write_with(&partial, &spec)?;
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

/// Everything a single file needs besides its pages.
struct FileContext<'a> {
    request: &'a ComposeRequest,
    passwords: &'a BTreeMap<SourceId, String>,
    /// Output intent: its description and, for a profile of the user, its ICC bytes.
    intent: Option<&'a (OutputIntentInfo, Option<Vec<u8>>)>,
    /// Source whose output intents are copied when the user chose no profile.
    intent_source: Option<SourceId>,
    labelled: bool,
}

impl FileContext<'_> {
    /// Builds file `index` and returns it with the findings of its marks; `step(1)` after
    /// each page returns `false` to cancel.
    fn build(
        &self,
        index: usize,
        book: &mut FontBook,
        step: &mut dyn FnMut(u64) -> bool,
    ) -> Result<(Composer, Vec<Issue>), ComposeError> {
        let request = self.request;
        let file = &request.files[index];
        let mut out = Output {
            composer: Composer::new()?,
            opened: BTreeMap::new(),
            forms: BTreeMap::new(),
            request,
            passwords: self.passwords,
        };
        let crop = if request.settings.clip_to_crop_box {
            FormBBox::CropBox
        } else {
            FormBBox::MediaBox
        };
        // PDF/X-1a has no optional content: marks are plain content there.
        let mut marks = MarkWriter::new(
            request.settings.marks_layer && request.settings.standard != PdfStandard::PdfX1a,
        );
        let mut labels = Vec::new();
        for (number, page) in file.pages.iter().enumerate() {
            let sheet = sheet(request, page.sheet)?;
            let surface = side(sheet, page.side);
            let mut resources = PageResources::default();
            for placement in &surface.placements {
                if let Some(source) = placement.source {
                    let (name, form) = out.form(source.source, source.page_index, crop)?;
                    resources.xobjects.insert(name, form);
                }
            }
            let page_dict = out.page(sheet, surface, page, &mut marks, book, resources)?;
            out.composer.append_page(&page_dict)?;
            labels.push(page_label(number, page));
            if !step(1) {
                return Err(ComposeError::Cancelled);
            }
        }

        // Output intent (plan 6.4 item 8).
        match self.intent {
            Some((info, Some(icc))) => {
                let profile = out.composer.add_stream(
                    &format!(
                        "<< /N {} >>",
                        info.profile.as_ref().map_or(4, |p| p.components)
                    ),
                    icc,
                )?;
                let intent = out.composer.add_object(&format!(
                    "<< /Type /OutputIntent /S /GTS_PDFX /OutputConditionIdentifier {} \
                     /OutputCondition {} /RegistryName {} /Info {} /DestOutputProfile {} >>",
                    text(&info.condition_identifier),
                    text(&info.condition),
                    text(&info.registry),
                    text(&info.info),
                    reference(profile)
                ))?;
                out.composer
                    .set_root_key("/OutputIntents", &format!("[{}]", reference(intent)))?;
            }
            _ => {
                if let Some(source) = self.intent_source {
                    let handle = out.open(source)?;
                    let intents = out.composer.import_output_intents(handle)?;
                    if !intents.is_empty() {
                        out.composer
                            .set_root_key("/OutputIntents", &array(intents.iter().copied()))?;
                    }
                }
            }
        }

        let finished = marks.finish(book, &mut out.composer)?;

        // Layers of the sources (plan 6.4 item 7), of PDF marks and of the marks (item 6).
        let mut layers: Vec<(ObjRef, String, bool)> = Vec::new();
        let opened: Vec<_> = out
            .opened
            .values()
            .chain(&finished.sources)
            .copied()
            .collect();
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
        if !layers.is_empty() || !finished.groups.is_empty() {
            let sources = layers.iter().map(|(o, _, _)| *o);
            let all = array(sources.clone().chain(finished.groups.iter().copied()));
            let order: String = sources.map(|o| format!("{} ", reference(o))).collect();
            let off = array(layers.iter().filter(|(_, _, v)| !v).map(|(o, _, _)| *o));
            out.composer.set_root_key(
                "/OCProperties",
                &format!(
                    "<< /OCGs {all} /D << /Name {} /Order [{order}{}] /OFF {off} >> >>",
                    text(&request.title),
                    finished.order
                ),
            )?;
        }

        if request.settings.page_labels {
            let nums: String = labels
                .iter()
                .enumerate()
                .map(|(i, label)| format!("{i} {label} "))
                .collect();
            out.composer
                .set_root_key("/PageLabels", &format!("<< /Nums [ {nums}] >>"))?;
        }

        // Metadata (plan 6.4 item 10).
        let meta = Metadata::new(request, index, self.labelled);
        out.composer.set_info(&meta.info())?;
        let xmp = out
            .composer
            .add_stream("<< /Type /Metadata /Subtype /XML >>", meta.xmp().as_bytes())?;
        out.composer.set_root_key("/Metadata", &reference(xmp))?;
        Ok((out.composer, finished.issues))
    }
}

/// One output document under construction.
struct Output<'a> {
    composer: Composer,
    /// Sources opened in this document.
    opened: BTreeMap<SourceId, spork_qpdf::SourceId>,
    /// Forms of source pages: XObject name and object.
    forms: BTreeMap<(SourceId, u32), (String, ObjRef)>,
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

    /// Name and object of the form of a source page, imported on first use.
    fn form(
        &mut self,
        id: SourceId,
        page: u32,
        bbox: FormBBox,
    ) -> Result<(String, ObjRef), ComposeError> {
        if let Some(found) = self.forms.get(&(id, page)) {
            return Ok(found.clone());
        }
        let handle = self.open(id)?;
        let index = usize::try_from(page).unwrap_or(usize::MAX);
        if index >= self.composer.page_count(handle)? {
            return Err(ComposeError::Missing(format!(
                "page {} of source {id}",
                page + 1
            )));
        }
        let form = self.composer.import_page(handle, index, bbox)?;
        let name = format!("P{}", self.forms.len());
        self.forms.insert((id, page), (name.clone(), form));
        Ok((name, form))
    }

    /// The page dictionary of one sheet side; adds its content stream. `resources` holds the
    /// forms of the placed pages.
    fn page(
        &mut self,
        sheet: &ImposedSheet,
        surface: &Surface,
        page: &ComposePage,
        marks: &mut MarkWriter,
        book: &mut FontBook,
        mut resources: PageResources,
    ) -> Result<String, ComposeError> {
        let request = self.request;
        let settings = &request.settings;
        let media = media(request, sheet);
        let geometry = PageGeometry::new(media, page.turn, page.registration.as_ref());

        // Marks below the pages, the pages, marks above, cut lines (plan 6.4 items 3, 5, 6).
        let mut content = String::new();
        let _ = writeln!(content, "q {} cm", matrix(geometry.content));
        let mut cx = PageContext {
            composer: &mut self.composer,
            book,
            resources: &mut resources,
            location: IssueLoc::Sheet {
                layout: sheet.id.layout,
                index: sheet.id.index,
            },
        };
        for mark in surface.marks.iter().filter(|m| !m.above_content) {
            marks.draw(&mut cx, mark, &mut content)?;
        }
        for placement in &surface.placements {
            if let Some(source) = placement.source
                && let Some((name, _)) = self.forms.get(&(source.source, source.page_index))
            {
                draw_placement(&mut content, placement, name);
            }
        }
        for mark in surface.marks.iter().filter(|m| m.above_content) {
            marks.draw(&mut cx, mark, &mut content)?;
        }
        if request.cut_layer {
            marks.cut_lines(&mut cx, &surface.cut_lines, &mut content)?;
        }
        content.push_str("Q\n");
        let stream = self.composer.add_stream("<< >>", content.as_bytes())?;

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
            "<< /Type /Page /MediaBox {} /TrimBox {}",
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
        let _ = write!(
            dict,
            " /Contents {} /Resources << {}>> >>",
            reference(stream),
            resources.entries()
        );
        Ok(dict)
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
            Some(r) => placed.then(registration_transform(r, page)),
            None => placed,
        };
        Self {
            boxes: placed.then(unit),
            content: corrected.then(unit),
            user_unit,
        }
    }
}

/// The duplex registration correction about the centre of the output page: scale, shear,
/// rotation clockwise, then the shift (plan 5.15).
fn registration_transform(r: &DuplexOffset, page: Size) -> Transform {
    let (cx, cy) = (page.w / 2.0, page.h / 2.0);
    Transform::translate(-cx, -cy)
        .then(Transform::scale(r.scale_x, r.scale_y))
        .then(Transform::new(1.0, 0.0, r.shear, 1.0, 0.0, 0.0))
        .then(Transform::rotate_cw(r.rotation))
        .then(Transform::translate(cx + r.dx.to_pt(), cy + r.dy.to_pt()))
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

fn reference(o: ObjRef) -> String {
    format!("{} {} R", o.id, o.generation)
}

fn array(objects: impl Iterator<Item = ObjRef>) -> String {
    let refs: Vec<String> = objects.map(reference).collect();
    format!("[{}]", refs.join(" "))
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

fn sheet(request: &ComposeRequest, index: u32) -> Result<&ImposedSheet, ComposeError> {
    usize::try_from(index)
        .ok()
        .and_then(|i| request.sheets.get(i))
        .ok_or_else(|| ComposeError::Missing(format!("sheet {index}")))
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

/// Source pages placed anywhere in the output, by source.
fn used_pages(request: &ComposeRequest) -> Result<BTreeMap<SourceId, BTreeSet<u32>>, ComposeError> {
    let mut used: BTreeMap<SourceId, BTreeSet<u32>> = BTreeMap::new();
    for page in request.files.iter().flat_map(|f| &f.pages) {
        let sheet = sheet(request, page.sheet)?;
        let surface = match page.side {
            Side::Front => &sheet.front,
            Side::Back => sheet.back.as_ref().unwrap_or(&sheet.front),
        };
        for p in surface.placements.iter().filter_map(|p| p.source) {
            source(request, p.source)?;
            used.entry(p.source).or_default().insert(p.page_index);
        }
    }
    Ok(used)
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

/// The files of the form marks on the pages of the request, analysed.
fn mark_files(request: &ComposeRequest) -> Result<Vec<MarkFile>, ComposeError> {
    let mut found: Vec<MarkFile> = Vec::new();
    for page in request.files.iter().flat_map(|f| &f.pages) {
        let sheet = sheet(request, page.sheet)?;
        for mark in &side(sheet, page.side).marks {
            let MarkGeom::Form { source, .. } = &mark.geom else {
                continue;
            };
            let (path, index) = match source {
                FormSource::Image { path } => (path, 0),
                FormSource::Pdf { path, page } => (path, *page),
            };
            if let Some(known) = found.iter_mut().find(|m| &m.path == path) {
                known.pages.insert(index);
                continue;
            }
            let analysis = analyze_with(
                Path::new(path),
                None,
                &ImageOptions::default(),
                &mut |_, _| true,
            )
            .map_err(|e| ComposeError::MarkFile {
                path: path.clone(),
                message: e.to_string(),
            })?;
            let hash = blake3::hash(path.as_bytes());
            let mut bytes = [0u8; 16];
            bytes.copy_from_slice(&hash.as_bytes()[..16]);
            let location = match &mark.origin {
                MarkOrigin::Instance { layout, id } => IssueLoc::Mark {
                    layout: *layout,
                    id: *id,
                },
                MarkOrigin::Set { .. } | MarkOrigin::Tiling { .. } => IssueLoc::Sheet {
                    layout: sheet.id.layout,
                    index: sheet.id.index,
                },
            };
            found.push(MarkFile {
                id: SourceId(uuid::Uuid::new_v8(bytes)),
                path: path.clone(),
                analysis,
                pages: BTreeSet::from([index]),
                location,
            });
        }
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
fn targets(request: &ComposeRequest) -> Result<Vec<PathBuf>, ComposeError> {
    // Everything the output reads: sources, the files of image and PDF marks and the ICC
    // profile of the output intent.
    let marks = request
        .sheets
        .iter()
        .flat_map(|s| std::iter::once(&s.front).chain(s.back.as_ref()))
        .flat_map(|surface| &surface.marks)
        .filter_map(|m| match &m.geom {
            MarkGeom::Form {
                source: FormSource::Image { path } | FormSource::Pdf { path, .. },
                ..
            } => Some(path),
            _ => None,
        });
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
    fn new(request: &ComposeRequest, file: usize, labelled: bool) -> Self {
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
        let seed = serde_json::to_string(request).unwrap_or_default();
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
