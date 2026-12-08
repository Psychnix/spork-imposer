// SPDX-License-Identifier: GPL-3.0-or-later

//! Content of marks and cut lines on the output pages (plan 6.4 items 5 and 6).
//!
//! Marks are drawn in sheet points, inside the same transformation as the placed pages.
//! Each mark is one `q … Q` group: first its knockout (the bounding box grown by the margin,
//! filled with paper white without overprint, so all separations are cleared), then the
//! overprint state if the mark overprints, then the drawing. Colours: registration as
//! `Separation /All`, spot colours as `Separation` with a CMYK alternate, process colours
//! as `DeviceCMYK`; tints as the separation value.
//!
//! Layers: with [`spork_model::output::OutputSettings::marks_layer`] all marks lie in the
//! optional content group „Spork – Marken“; marks with a layer name of their own in a group
//! below it, made visible by both (an `OCMD` with `/AllOn`). Cut lines go, when asked for,
//! into the group „Spork – Schnitt“, marked as ISO 19593-1 processing step „Cutting“.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use spork_geom::{Point, Rect, Transform};
use spork_model::imposed::{FormSource, Line, MarkGeom, Path as MarkPath, PlacedMark, TextRun};
use spork_model::marks::MarkColor;
use spork_model::{Issue, IssueCode, IssueLoc};
use spork_qpdf::{Composer, FormBBox, ObjRef, SourceId};

use crate::compose::{ComposeError, num, text};
use crate::fonts::{DEFAULT_FAMILY, EmbeddedFonts, FontBook, pdf_name};
use crate::image::{ImageOptions, wrap_image};

/// Name of the layer of all marks.
pub const MARKS_LAYER: &str = "Spork – Marken";
/// Name of the cut line layer.
pub const CUT_LAYER: &str = "Spork – Schnitt";
/// Spot colour of the cut lines.
pub const CUT_COLOR: &str = "CutContour";
/// Line width of the cut lines in points.
const CUT_WIDTH: f64 = 0.25;
/// Text size of barcode text when the mark gives none, in barcode units.
const BARCODE_TEXT_SIZE: f64 = 8.0;
/// Resolution of image marks without one of their own.
const IMAGE_DPI: f64 = 300.0;

/// Resources the content of one page refers to, by name.
#[derive(Debug, Default)]
pub struct PageResources {
    /// `/Font`.
    pub fonts: BTreeMap<String, ObjRef>,
    /// `/ColorSpace`.
    pub spaces: BTreeMap<String, ObjRef>,
    /// `/ExtGState`.
    pub states: BTreeMap<String, ObjRef>,
    /// `/Properties` (optional content).
    pub properties: BTreeMap<String, ObjRef>,
    /// `/XObject`.
    pub xobjects: BTreeMap<String, ObjRef>,
}

impl PageResources {
    /// The entries of the `/Resources` dictionary, without the brackets.
    #[must_use]
    pub fn entries(&self) -> String {
        let mut out = String::new();
        for (key, map) in [
            ("ColorSpace", &self.spaces),
            ("ExtGState", &self.states),
            ("Font", &self.fonts),
            ("Properties", &self.properties),
            ("XObject", &self.xobjects),
        ] {
            if map.is_empty() {
                continue;
            }
            let _ = write!(out, "/{key} << ");
            for (name, object) in map {
                let _ = write!(out, "/{name} {} {} R ", object.id, object.generation);
            }
            out.push_str(">> ");
        }
        out
    }
}

/// Everything one page of marks needs from its document.
pub struct PageContext<'a> {
    /// The document.
    pub composer: &'a mut Composer,
    /// Fonts.
    pub book: &'a mut FontBook,
    /// Resources of the page, filled while drawing.
    pub resources: &'a mut PageResources,
    /// Where findings are reported.
    pub location: IssueLoc,
}

impl std::fmt::Debug for PageContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageContext")
            .field("resources", &self.resources)
            .field("location", &self.location)
            .finish_non_exhaustive()
    }
}

/// Marks of one output document: shared resources and the findings.
#[derive(Debug)]
pub struct MarkWriter {
    marks_layer: bool,
    fonts: EmbeddedFonts,
    /// Colour spaces by their PDF text: name and object.
    spaces: BTreeMap<String, (String, ObjRef)>,
    overprint: Option<ObjRef>,
    layers: Option<Layers>,
    cut_layer: Option<ObjRef>,
    /// Form marks by file and page: name, object and box in form space.
    forms: BTreeMap<(String, u32), (String, ObjRef, Rect)>,
    /// PDF files of form marks, opened once each.
    pdfs: BTreeMap<String, SourceId>,
    issues: BTreeMap<(IssueCode, String), Issue>,
}

#[derive(Debug)]
struct Layers {
    root: ObjRef,
    /// Named sub-layers: group and the membership dictionary of group and root.
    children: BTreeMap<String, (ObjRef, ObjRef)>,
}

/// The optional content and findings of the marks of a document.
#[derive(Debug, Default)]
pub struct FinishedMarks {
    /// Groups to add to `/OCGs`, all visible.
    pub groups: Vec<ObjRef>,
    /// Their part of `/Order`.
    pub order: String,
    /// The PDF files of form marks, whose layers the output takes over like those of the
    /// placed sources.
    pub sources: Vec<SourceId>,
    /// Findings, e.g. replaced fonts.
    pub issues: Vec<Issue>,
}

impl MarkWriter {
    /// A writer; `marks_layer` puts the marks into optional content groups.
    #[must_use]
    pub fn new(marks_layer: bool) -> Self {
        Self {
            marks_layer,
            fonts: EmbeddedFonts::default(),
            spaces: BTreeMap::new(),
            overprint: None,
            layers: None,
            cut_layer: None,
            forms: BTreeMap::new(),
            pdfs: BTreeMap::new(),
            issues: BTreeMap::new(),
        }
    }

    /// Appends the content of `mark` to `out`.
    ///
    /// # Errors
    /// If a form mark cannot be read or qpdf rejects an object.
    pub fn draw(
        &mut self,
        cx: &mut PageContext<'_>,
        mark: &PlacedMark,
        out: &mut String,
    ) -> Result<(), ComposeError> {
        let mut body = String::new();
        let bounds = match &mark.geom {
            MarkGeom::Path {
                path,
                stroke,
                fill,
                color,
            } => {
                let colour = self.color(cx, color)?;
                if let Some(stroke) = stroke {
                    let _ = write!(body, "{} {} w ", colour.stroke, num(stroke.width));
                    if !stroke.dash.is_empty() {
                        let dash: Vec<_> = stroke.dash.iter().map(|d| num(*d)).collect();
                        let _ = write!(body, "[{}] 0 d ", dash.join(" "));
                    }
                }
                if *fill {
                    let _ = write!(body, "{} ", colour.fill);
                }
                let paint = match (stroke.is_some(), *fill) {
                    (true, true) => "B",
                    (true, false) => "S",
                    (false, true) => "f",
                    (false, false) => "n",
                };
                let _ = writeln!(body, "{}{paint}", path_ops(path));
                let half = stroke.as_ref().map_or(0.0, |s| s.width / 2.0);
                path.bounds().map(|r| grow(r, half))
            }
            MarkGeom::Text {
                runs,
                font,
                size,
                color,
                ctm,
            } => {
                let colour = self.color(cx, color)?;
                let _ = writeln!(body, "{} cm {}", matrix(*ctm), colour.fill);
                self.text(cx, font, *size, runs, &mut body)?
                    .map(|r| ctm.apply_rect(r))
            }
            MarkGeom::Barcode {
                modules,
                text: runs,
                text_size,
                color,
                ctm,
            } => {
                let colour = self.color(cx, color)?;
                let _ = writeln!(
                    body,
                    "{} cm {} {}f",
                    matrix(*ctm),
                    colour.fill,
                    path_ops(modules)
                );
                let size = text_size.unwrap_or(BARCODE_TEXT_SIZE);
                let label = self.text(cx, DEFAULT_FAMILY, size, runs, &mut body)?;
                let local = match (modules.bounds(), label) {
                    (Some(a), Some(b)) => Some(a.union(b)),
                    (a, b) => a.or(b),
                };
                local.map(|r| ctm.apply_rect(r))
            }
            MarkGeom::Form { source, ctm, clip } => {
                let (name, object, bbox) = self.form(cx, source)?;
                cx.resources.xobjects.insert(name.clone(), object);
                if let Some(clip) = clip {
                    let _ = write!(body, "{}W n ", path_ops(clip));
                }
                let _ = writeln!(body, "{} cm /{name} Do", matrix(*ctm));
                let placed = ctm.apply_rect(bbox);
                match clip.as_ref().and_then(MarkPath::bounds) {
                    Some(c) => placed.intersect(c),
                    None => Some(placed),
                }
            }
        };

        let layer = self.layer(cx, mark.layer.as_deref())?;
        if let Some(name) = &layer {
            let _ = writeln!(out, "/OC /{name} BDC");
        }
        out.push_str("q\n");
        if let Some(clip) = mark.clip {
            let _ = writeln!(out, "{} re W n", rect_ops(clip));
        }
        if let (Some(margin), Some(bounds)) = (mark.knockout, bounds) {
            let r = grow(bounds, margin.max(0.0));
            let _ = writeln!(out, "q 0 0 0 0 k {} re f Q", rect_ops(r));
        }
        if mark.overprint
            && !matches!(
                mark.geom,
                MarkGeom::Path {
                    color: MarkColor::White,
                    ..
                }
            )
        {
            let state = self.overprint_state(cx)?;
            let _ = writeln!(out, "/{state} gs");
        }
        out.push_str(&body);
        out.push_str("Q\n");
        if layer.is_some() {
            out.push_str("EMC\n");
        }
        Ok(())
    }

    /// Appends the cut lines to `out`, in the cut line layer.
    ///
    /// # Errors
    /// If qpdf rejects an object.
    pub fn cut_lines(
        &mut self,
        cx: &mut PageContext<'_>,
        lines: &[Line],
        out: &mut String,
    ) -> Result<(), ComposeError> {
        if lines.is_empty() {
            return Ok(());
        }
        let group = match self.cut_layer {
            Some(group) => group,
            None => {
                let group = cx.composer.add_object(&format!(
                    "<< /Type /OCG /Name {} /GTS_Metadata << /GTS_ProcStepsGroup /Structural \
                     /GTS_ProcStepsType /Cutting >> >>",
                    text(CUT_LAYER)
                ))?;
                self.cut_layer = Some(group);
                group
            }
        };
        cx.resources.properties.insert("LC".to_owned(), group);
        let colour = self.color(
            cx,
            &MarkColor::Spot {
                name: CUT_COLOR.to_owned(),
                alt_cmyk: [0.0, 1.0, 0.0, 0.0],
                tint: 1.0,
            },
        )?;
        let state = self.overprint_state(cx)?;
        let _ = writeln!(
            out,
            "/OC /LC BDC q /{state} gs {} {} w",
            colour.stroke,
            num(CUT_WIDTH)
        );
        for line in lines {
            let _ = writeln!(out, "{} m {} l S", point(line.from), point(line.to));
        }
        out.push_str("Q EMC\n");
        Ok(())
    }

    /// Embeds the fonts and returns the optional content groups and findings.
    ///
    /// # Errors
    /// If a font cannot be embedded.
    pub fn finish(
        self,
        book: &FontBook,
        composer: &mut Composer,
    ) -> Result<FinishedMarks, ComposeError> {
        self.fonts.finish(book, composer)?;
        let mut done = FinishedMarks {
            issues: self.issues.into_values().collect(),
            sources: self.pdfs.into_values().collect(),
            ..FinishedMarks::default()
        };
        if let Some(layers) = self.layers {
            done.groups.push(layers.root);
            let _ = write!(done.order, "{} ", reference(layers.root));
            if !layers.children.is_empty() {
                done.order.push('[');
                for (group, _) in layers.children.values() {
                    done.groups.push(*group);
                    let _ = write!(done.order, "{} ", reference(*group));
                }
                done.order.push_str("] ");
            }
        }
        if let Some(group) = self.cut_layer {
            done.groups.push(group);
            let _ = write!(done.order, "{} ", reference(group));
        }
        Ok(done)
    }

    /// The property name of the layer of a mark, creating the groups on first use.
    fn layer(
        &mut self,
        cx: &mut PageContext<'_>,
        name: Option<&str>,
    ) -> Result<Option<String>, ComposeError> {
        if !self.marks_layer {
            return Ok(None);
        }
        let layers = match &mut self.layers {
            Some(layers) => layers,
            None => {
                let root = cx
                    .composer
                    .add_object(&format!("<< /Type /OCG /Name {} >>", text(MARKS_LAYER)))?;
                self.layers.insert(Layers {
                    root,
                    children: BTreeMap::new(),
                })
            }
        };
        let Some(name) = name.filter(|n| !n.is_empty() && *n != MARKS_LAYER) else {
            cx.resources.properties.insert("L0".to_owned(), layers.root);
            return Ok(Some("L0".to_owned()));
        };
        let membership = match layers.children.get(name) {
            Some((_, membership)) => *membership,
            None => {
                let group = cx
                    .composer
                    .add_object(&format!("<< /Type /OCG /Name {} >>", text(name)))?;
                let membership = cx.composer.add_object(&format!(
                    "<< /Type /OCMD /OCGs [{} {}] /P /AllOn >>",
                    reference(layers.root),
                    reference(group)
                ))?;
                layers.children.insert(name.to_owned(), (group, membership));
                membership
            }
        };
        let property = format!("L{}", hash_name(name));
        cx.resources.properties.insert(property.clone(), membership);
        Ok(Some(property))
    }

    fn overprint_state(&mut self, cx: &mut PageContext<'_>) -> Result<String, ComposeError> {
        let state = match self.overprint {
            Some(state) => state,
            None => {
                let state = cx
                    .composer
                    .add_object("<< /Type /ExtGState /OP true /op true /OPM 1 >>")?;
                self.overprint = Some(state);
                state
            }
        };
        cx.resources.states.insert("GO".to_owned(), state);
        Ok("GO".to_owned())
    }

    /// Fill and stroke operators of a colour.
    fn color(
        &mut self,
        cx: &mut PageContext<'_>,
        color: &MarkColor,
    ) -> Result<Colour, ComposeError> {
        let (space, value) = match color {
            MarkColor::Registration { tint } => (separation("All", [1.0; 4]), unit(*tint)),
            // Colour bars are expanded by the engine; a single patch prints on all.
            MarkColor::PerSeparation => (separation("All", [1.0; 4]), 1.0),
            MarkColor::Spot {
                name,
                alt_cmyk,
                tint,
            } => (separation(name, *alt_cmyk), unit(*tint)),
            MarkColor::Process { c, m, y, k } => {
                let v = [c, m, y, k].map(|v| num(unit(*v))).join(" ");
                return Ok(Colour {
                    fill: format!("{v} k"),
                    stroke: format!("{v} K"),
                });
            }
            MarkColor::White => {
                return Ok(Colour {
                    fill: "0 0 0 0 k".to_owned(),
                    stroke: "0 0 0 0 K".to_owned(),
                });
            }
        };
        let (name, object) = match self.spaces.get(&space) {
            Some(found) => found.clone(),
            None => {
                let object = cx.composer.add_object(&space)?;
                let name = format!("CS{}", self.spaces.len());
                self.spaces.insert(space, (name.clone(), object));
                (name, object)
            }
        };
        cx.resources.spaces.insert(name.clone(), object);
        let v = num(value);
        Ok(Colour {
            fill: format!("/{name} cs {v} scn"),
            stroke: format!("/{name} CS {v} SCN"),
        })
    }

    /// Lays out and draws text runs in the current coordinate system; returns their box.
    fn text(
        &mut self,
        cx: &mut PageContext<'_>,
        family: &str,
        size: f64,
        runs: &[TextRun],
        out: &mut String,
    ) -> Result<Option<Rect>, ComposeError> {
        let mut bounds: Option<Rect> = None;
        for run in runs.iter().filter(|r| !r.text.is_empty()) {
            let line = cx.book.layout(family, size, &run.text);
            if let Some(requested) = &line.substituted {
                self.report(
                    IssueCode::FontSubstituted,
                    requested,
                    Issue::new(IssueCode::FontSubstituted, cx.location.clone())
                        .arg("font", requested)
                        .arg("used", DEFAULT_FAMILY),
                );
            }
            if !line.missing.is_empty() {
                let chars: String = line.missing.iter().collect();
                self.report(
                    IssueCode::GlyphMissing,
                    &chars,
                    Issue::new(IssueCode::GlyphMissing, cx.location.clone())
                        .arg("chars", &chars)
                        .arg("font", family),
                );
            }
            out.push_str("BT\n");
            let mut current = None;
            for glyph in &line.glyphs {
                let (name, cid, object) = self.fonts.cid(cx.book, cx.composer, glyph)?;
                cx.resources.fonts.insert(name.clone(), object);
                if current.as_ref() != Some(&name) {
                    let _ = writeln!(out, "/{name} {} Tf", num(size));
                    current = Some(name);
                }
                let _ = writeln!(
                    out,
                    "1 0 0 1 {} {} Tm <{cid:04X}> Tj",
                    num(run.origin.x + glyph.x),
                    num(run.origin.y + glyph.y)
                );
            }
            out.push_str("ET\n");
            let r = Rect::new(
                run.origin.x,
                run.origin.y + line.descent,
                run.origin.x + line.width,
                run.origin.y + line.ascent,
            );
            bounds = Some(bounds.map_or(r, |b| b.union(r)));
        }
        Ok(bounds)
    }

    /// The form of an image or PDF mark, imported on first use: name, object, box.
    fn form(
        &mut self,
        cx: &mut PageContext<'_>,
        source: &FormSource,
    ) -> Result<(String, ObjRef, Rect), ComposeError> {
        let (path, page) = match source {
            FormSource::Image { path } => (path, 0),
            FormSource::Pdf { path, page } => (path, *page),
        };
        let key = (path.clone(), page);
        if let Some(found) = self.forms.get(&key) {
            return Ok(found.clone());
        }
        let handle = match source {
            FormSource::Pdf { .. } => match self.pdfs.get(path) {
                Some(&handle) => handle,
                None => {
                    let handle = cx.composer.open_source_with(Path::new(path), None)?;
                    self.pdfs.insert(path.clone(), handle);
                    handle
                }
            },
            FormSource::Image { .. } => {
                let bytes = fs::read(path).map_err(|e| ComposeError::Io {
                    path: path.clone(),
                    source: e,
                })?;
                let wrapped = wrap_image(
                    &bytes,
                    &ImageOptions {
                        fallback_dpi: IMAGE_DPI,
                    },
                )
                .map_err(|e| ComposeError::Image {
                    path: path.clone(),
                    source: e,
                })?;
                cx.composer.open_source_memory(&wrapped.pdf, "mark image")?
            }
        };
        let index = usize::try_from(page).unwrap_or(usize::MAX);
        if index >= cx.composer.page_count(handle)? {
            return Err(ComposeError::Missing(format!(
                "page {} of mark file {path}",
                page + 1
            )));
        }
        let info = cx.composer.page_info(handle, index)?;
        let crop = Rect::new(info.crop.llx, info.crop.lly, info.crop.urx, info.crop.ury);
        let object = cx.composer.import_page(handle, index, FormBBox::CropBox)?;
        let found = (format!("M{}", self.forms.len()), object, crop);
        self.forms.insert(key, found.clone());
        Ok(found)
    }

    /// Keeps the first finding of each kind and subject.
    fn report(&mut self, code: IssueCode, subject: &str, issue: Issue) {
        self.issues
            .entry((code, subject.to_owned()))
            .or_insert(issue);
    }
}

/// Fill and stroke operators of a colour.
struct Colour {
    fill: String,
    stroke: String,
}

/// A `Separation` colour space with a CMYK alternate (tint 0 = no ink).
fn separation(name: &str, cmyk: [f64; 4]) -> String {
    let c1 = cmyk.map(|v| num(unit(v))).join(" ");
    format!(
        "[/Separation /{} /DeviceCMYK << /FunctionType 2 /Domain [0 1] /C0 [0 0 0 0] /C1 [{c1}] \
         /N 1 >>]",
        pdf_name(name)
    )
}

/// Short stable property name of a layer.
fn hash_name(name: &str) -> String {
    let hash = blake3::hash(name.as_bytes());
    hash.as_bytes()[..4]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn unit(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn grow(r: Rect, by: f64) -> Rect {
    Rect::new(r.x0 - by, r.y0 - by, r.x1 + by, r.y1 + by)
}

fn path_ops(path: &MarkPath) -> String {
    crate::compose::path_ops(path)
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

fn matrix(t: Transform) -> String {
    t.to_array().map(num).join(" ")
}

fn reference(o: ObjRef) -> String {
    format!("{} {} R", o.id, o.generation)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separations() {
        let all = separation("All", [1.0; 4]);
        assert!(all.starts_with("[/Separation /All /DeviceCMYK"), "{all}");
        assert!(all.contains("/C1 [1 1 1 1]"));
        let spot = separation("PANTONE 485 C", [0.0, 0.95, 1.0, 0.0]);
        assert!(spot.contains("/PANTONE#20485#20C"), "{spot}");
        assert!(spot.contains("/C1 [0 0.95 1 0]"));
        assert_eq!(unit(1.5), 1.0);
        assert_eq!(unit(f64::NAN), 0.0);
    }

    #[test]
    fn resources_are_listed_by_kind() {
        let mut res = PageResources::default();
        res.fonts.insert(
            "F0".into(),
            ObjRef {
                id: 7,
                generation: 0,
            },
        );
        res.spaces.insert(
            "CS0".into(),
            ObjRef {
                id: 8,
                generation: 0,
            },
        );
        assert_eq!(
            res.entries(),
            "/ColorSpace << /CS0 8 0 R >> /Font << /F0 7 0 R >> "
        );
        assert_eq!(hash_name("Schnittmarken").len(), 8);
        let _ = Point::new(0.0, 0.0);
    }
}
