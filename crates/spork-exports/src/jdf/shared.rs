// SPDX-License-Identifier: GPL-3.0-or-later

//! What the JDF and XJDF writers read from the model, derived once (spec sections 2 to 4).
//!
//! Both writers take the same [`Plan`], so that they differ only in the XML they write. Gaps
//! that depend on the model alone are noted here; the writers add the gaps of their format.

use spork_geom::{Point, Rect, Side, Transform};
use spork_model::IssueLoc;
use spork_model::common::Grain;
use spork_model::common::{AssetId, LayoutId, SourceId};
use spork_model::imposed::{Cut, ImposedSheet, Placement, SigInfo, SourcePage, Surface};
use spork_model::job::SourceDoc;
use spork_model::layout::{Generator, Layout, WorkStyle};
use spork_model::library::{Paper, PaperThickness, Press};
use spork_model::marks::FoldScheme;

use crate::{ExportInput, Gaps, OutputRef, names, num};

/// Tolerance for "is zero" in transforms, in the unit of the matrix entries.
const EPS: f64 = 1e-6;

/// Read-only view of the input with the lookups both writers need.
pub(crate) struct Facts<'a> {
    pub(crate) input: &'a ExportInput<'a>,
    /// First `Ord` of each source: the sum of the page counts of the sources before it.
    offsets: Vec<(SourceId, u32)>,
}

impl<'a> Facts<'a> {
    pub(crate) fn new(input: &'a ExportInput<'a>) -> Self {
        let mut offsets = Vec::new();
        let mut next = 0_u32;
        for doc in &input.job.sources {
            offsets.push((doc.id, next));
            next = next.saturating_add(doc.page_count);
        }
        Self { input, offsets }
    }

    /// `JobID`: the order number, else the job id. With `token` every character that an
    /// `xs:NMTOKEN` does not allow becomes `_`.
    pub(crate) fn job_id(&self, token: bool) -> String {
        let job = self.input.job;
        let raw = if job.meta.order_number.is_empty() {
            job.id.to_string()
        } else {
            job.meta.order_number.clone()
        };
        if token { to_token(&raw) } else { raw }
    }

    /// The `Ord` of a source page, or `None` if the source is not part of the job.
    pub(crate) fn ord(&self, page: &SourcePage) -> Option<u32> {
        self.offsets
            .iter()
            .find(|(id, _)| *id == page.source)
            .map(|(_, first)| first.saturating_add(page.page_index))
    }
}

/// A string that is a valid `xs:NMTOKEN`: letters, digits and `. - _ :` only; the rest is
/// replaced by `_`. Empty input gives `_`.
pub(crate) fn to_token(raw: &str) -> String {
    let token: String = raw
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if token.is_empty() {
        "_".to_owned()
    } else {
        token
    }
}

// -------------------------------------------------------------------------------------------
// Number formats

/// `"x0 y0 x1 y1"`.
pub(crate) fn rect(r: Rect) -> String {
    num::pts(&[r.x0, r.y0, r.x1, r.y1])
}

/// `"a b c d e f"` in PDF order.
pub(crate) fn matrix(t: Transform) -> String {
    num::pts(&t.to_array())
}

/// `box` relative to `paper`, six decimals (a three-decimal fraction would be a few points
/// off on a large sheet).
pub(crate) fn relative_box(b: Rect, paper: Rect) -> String {
    let (w, h) = (paper.width(), paper.height());
    let rel = |v: f64, origin: f64, size: f64| {
        if size > 0.0 {
            num::fixed((v - origin) / size, 6)
        } else {
            "0".to_owned()
        }
    };
    format!(
        "{} {} {} {}",
        rel(b.x0, paper.x0, w),
        rel(b.y0, paper.y0, h),
        rel(b.x1, paper.x0, w),
        rel(b.y1, paper.y0, h)
    )
}

/// URL of a source file: `path_rel` if set, else a `file://` URL of `path_abs`. Space, `%`,
/// `#`, `?` and non-ASCII characters are percent-encoded.
pub(crate) fn source_url(doc: &SourceDoc) -> String {
    if let Some(rel) = &doc.path_rel {
        return encode_path(&rel.replace('\\', "/"));
    }
    absolute_url(&doc.path_abs)
}

/// A `file://` URL of an absolute path (Unix, Windows drive or UNC).
pub(crate) fn absolute_url(path: &str) -> String {
    let bytes = path.as_bytes();
    let windows_drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    if windows_drive {
        format!("file:///{}", encode_path(&path.replace('\\', "/")))
    } else if let Some(unc) = path.strip_prefix("\\\\") {
        format!("file://{}", encode_path(&unc.replace('\\', "/")))
    } else if path.starts_with('/') {
        format!("file://{}", encode_path(path))
    } else {
        format!("file:///{}", encode_path(&path.replace('\\', "/")))
    }
}

pub(crate) fn encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'/' | b':') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `WorkStyle` of JDF and XJDF; the schemas know no twist.
pub(crate) fn work_style_name(style: WorkStyle) -> Option<&'static str> {
    match style {
        WorkStyle::Simplex => Some("Simplex"),
        WorkStyle::WorkAndBack => Some("WorkAndBack"),
        WorkStyle::WorkAndTurn => Some("WorkAndTurn"),
        WorkStyle::WorkAndTumble => Some("WorkAndTumble"),
        WorkStyle::Perfecting => Some("Perfecting"),
        WorkStyle::WorkAndTwist => None,
    }
}

// -------------------------------------------------------------------------------------------
// The plan

/// Everything derived from the model.
pub(crate) struct Plan<'a> {
    pub(crate) layouts: Vec<LayoutData<'a>>,
    pub(crate) devices: Vec<DeviceInfo<'a>>,
    pub(crate) has_cuts: bool,
    pub(crate) has_folds: bool,
    pub(crate) has_stripping: bool,
}

/// A layout that has sheets.
pub(crate) struct LayoutData<'a> {
    pub(crate) layout: &'a Layout,
    /// `SignatureName`.
    pub(crate) signature: String,
    pub(crate) media: Option<MediaInfo<'a>>,
    pub(crate) sheets: Vec<SheetPlan<'a>>,
    pub(crate) is_signature: bool,
}

/// Paper of a layout.
pub(crate) struct MediaInfo<'a> {
    pub(crate) paper: &'a Paper,
    /// Size of the sheet.
    pub(crate) size: Option<(f64, f64)>,
    /// Thickness in micrometres.
    pub(crate) thickness_um: f64,
    /// `XDirection` or `YDirection`.
    pub(crate) grain: Option<&'static str>,
}

/// A press of a layout.
pub(crate) struct DeviceInfo<'a> {
    pub(crate) press: &'a Press,
}

/// A sheet with everything written for it.
pub(crate) struct SheetPlan<'a> {
    pub(crate) sheet: &'a ImposedSheet,
    /// `SheetName`.
    pub(crate) name: String,
    pub(crate) sides: Vec<SidePlan>,
    /// Signature layouts: the fold scheme of the sheet.
    pub(crate) fold: Option<Fold>,
    /// Signature layouts: the strip cell parameters.
    pub(crate) cell: Option<CellInfo>,
    /// Signature layouts: positions of the fold blocks on the front.
    pub(crate) blocks: Vec<Block>,
    /// Sheets in a cut plan.
    pub(crate) cut: Option<CutInfo<'a>>,
}

/// One side of a sheet.
pub(crate) struct SidePlan {
    pub(crate) side: Side,
    pub(crate) objects: Vec<ObjectInfo>,
    /// Corner marks of the finished sizes: `(MarkType, Position)`; empty without crop marks.
    pub(crate) cut_marks: Vec<(&'static str, Point)>,
    /// URL of the output file and the page index of the side in it.
    pub(crate) output: Option<(String, usize)>,
    /// Fold blocks of this side (signature layouts).
    pub(crate) blocks: Vec<Block>,
}

/// A placed page.
pub(crate) struct ObjectInfo {
    pub(crate) ord: u32,
    pub(crate) ctm: Transform,
    /// `TrimCTM`, width and height of the finished page.
    pub(crate) trim: Option<(Transform, f64, f64)>,
    pub(crate) clip_box: Option<Rect>,
}

/// A fold scheme as the exports name it.
pub(crate) struct Fold {
    pub(crate) name: String,
    /// `jdf_name` of the scheme.
    pub(crate) catalog: Option<String>,
    pub(crate) cols: u32,
    pub(crate) rows: u32,
}

/// `StripCellParams` in points.
pub(crate) struct CellInfo {
    pub(crate) trim_head: f64,
    pub(crate) trim_foot: f64,
    pub(crate) trim_face: f64,
    pub(crate) spine: f64,
    pub(crate) milling: f64,
    /// Finished size of a page in page orientation.
    pub(crate) trim_size: Option<(f64, f64)>,
}

/// A block of finished pages on the sheet.
#[derive(Clone, Copy)]
pub(crate) struct Block {
    pub(crate) bbox: Rect,
    /// `Rotate0`, `Rotate90`, `Rotate180` or `Rotate270` of the first page; none for mirrored.
    pub(crate) orientation: Option<&'static str>,
}

/// The cut plan of a sheet.
pub(crate) struct CutInfo<'a> {
    pub(crate) blocks: Vec<Block>,
    pub(crate) cuts: &'a [Cut],
}

impl<'a> Plan<'a> {
    /// Derives the plan from the model and notes what is missing.
    pub(crate) fn build(facts: &Facts<'a>, gaps: &mut Gaps) -> Self {
        let input = facts.input;
        let mut layouts = Vec::new();
        let mut devices: Vec<DeviceInfo<'a>> = Vec::new();
        for layout in &input.job.layouts {
            let mut sheets: Vec<&ImposedSheet> = input
                .imposed
                .sheets
                .iter()
                .filter(|s| s.id.layout == layout.id)
                .collect();
            if sheets.is_empty() {
                continue;
            }
            sheets.sort_by_key(|s| s.id.index);
            let loc = IssueLoc::Layout { id: layout.id };
            let is_signature = matches!(layout.generator, Generator::Signature { .. });
            let media = media_info(facts, layout, sheets[0], gaps);
            match layout
                .sheet
                .press
                .as_ref()
                .and_then(|id| input.library.presses.get(id))
            {
                Some(press) => {
                    if !devices.iter().any(|d| d.press.id == press.id) {
                        devices.push(DeviceInfo { press });
                    }
                }
                None => gaps.missing("device", loc.clone()),
            }
            let sheets = sheets
                .into_iter()
                .map(|s| sheet_plan(facts, layout, s, is_signature, gaps))
                .collect();
            layouts.push(LayoutData {
                layout,
                signature: names::signature_name(input.job, layout.id),
                media,
                sheets,
                is_signature,
            });
        }
        let has_cuts = layouts
            .iter()
            .any(|l| l.sheets.iter().any(|s| s.cut.is_some()));
        let has_folds = layouts
            .iter()
            .any(|l| l.sheets.iter().any(|s| s.fold.is_some()));
        let has_stripping = layouts.iter().any(|l| l.is_signature);
        Self {
            layouts,
            devices,
            has_cuts,
            has_folds,
            has_stripping,
        }
    }
}

fn media_info<'a>(
    facts: &Facts<'a>,
    layout: &Layout,
    first_sheet: &ImposedSheet,
    gaps: &mut Gaps,
) -> Option<MediaInfo<'a>> {
    let paper = layout
        .sheet
        .paper
        .as_ref()
        .and_then(|id| facts.input.library.papers.get(id));
    let Some(paper) = paper else {
        gaps.missing("media", IssueLoc::Layout { id: layout.id });
        return None;
    };
    let (w, h) = (
        first_sheet.paper_rect.width(),
        first_sheet.paper_rect.height(),
    );
    let thickness_um = match paper.thickness {
        PaperThickness::Micrometers { um } => um,
        PaperThickness::Volume { factor } => paper.weight_gsm * factor,
    };
    // Grain parallel to the long side runs along x on a landscape sheet and along y on a
    // portrait one.
    let long_is_x = w >= h;
    let grain = match (layout.sheet.grain, long_is_x) {
        (Grain::Long, true) | (Grain::Short, false) => "XDirection",
        (Grain::Long, false) | (Grain::Short, true) => "YDirection",
    };
    Some(MediaInfo {
        paper,
        size: Some((w, h)),
        thickness_um,
        grain: Some(grain),
    })
}

fn sheet_plan<'a>(
    facts: &Facts<'a>,
    layout: &'a Layout,
    sheet: &'a ImposedSheet,
    is_signature: bool,
    gaps: &mut Gaps,
) -> SheetPlan<'a> {
    let input = facts.input;
    let loc = IssueLoc::Layout { id: layout.id };
    let mut sides = Vec::new();
    let surfaces = std::iter::once((Side::Front, &sheet.front))
        .chain(sheet.back.as_ref().map(|b| (Side::Back, b)));
    for (side, surface) in surfaces {
        let objects = surface
            .placements
            .iter()
            .filter_map(|p| object(facts, p, layout.id, gaps))
            .collect();
        let output =
            OutputRef::find(input.outputs, &sheet.id, side).map(|(o, page)| (o.url.clone(), page));
        let blocks = if is_signature {
            fold_blocks(input, sheet, surface)
        } else {
            Vec::new()
        };
        sides.push(SidePlan {
            side,
            objects,
            cut_marks: cut_marks(surface),
            output,
            blocks,
        });
    }

    let sigs: Vec<&SigInfo> = input
        .imposed
        .signature_plan
        .iter()
        .filter(|s| s.sheet == sheet.id)
        .collect();
    let (fold, cell) = if let Generator::Signature { scheme, cell, .. } = &layout.generator {
        let id: &AssetId = sigs
            .iter()
            .find_map(|s| s.fold_scheme.as_ref())
            .unwrap_or(scheme);
        let fold = match input.library.fold_schemes.get(id) {
            Some(f) => Some(fold_of(f, &loc, gaps)),
            None => {
                gaps.missing("fold", loc.clone());
                None
            }
        };
        let trim_size = sides
            .first()
            .and_then(|s| s.objects.iter().find_map(|o| o.trim))
            .map(|(_, w, h)| (w, h));
        let cell = CellInfo {
            trim_head: cell.trim_head.to_pt(),
            trim_foot: cell.trim_foot.to_pt(),
            trim_face: cell.trim_face.to_pt(),
            spine: cell.spine.to_pt(),
            milling: cell.milling.to_pt(),
            trim_size,
        };
        (fold, Some(cell))
    } else {
        (None, None)
    };

    let blocks = sides.first().map(|s| s.blocks.clone()).unwrap_or_default();
    let cut = input
        .imposed
        .cut_plans
        .iter()
        .find(|p| p.sheets.contains(&sheet.id))
        .map(|plan| CutInfo {
            blocks: if is_signature {
                blocks.clone()
            } else {
                trim_blocks(&sheet.front)
            },
            cuts: plan.cuts.as_slice(),
        });

    SheetPlan {
        sheet,
        name: names::sheet_name(&sheet.id),
        sides,
        fold,
        cell,
        blocks,
        cut,
    }
}

fn fold_of(scheme: &FoldScheme, loc: &IssueLoc, gaps: &mut Gaps) -> Fold {
    let catalog = scheme.jdf_name.clone().filter(|n| !n.is_empty());
    if catalog.is_none() {
        gaps.missing("fold_catalog", loc.clone());
    }
    Fold {
        name: scheme.name.clone(),
        catalog,
        cols: scheme.grid.cols,
        rows: scheme.grid.rows,
    }
}

/// `jdf_name` is a catalog name of the form `F<pages>-<variant>` as the XJDF schema demands.
pub(crate) fn is_xjdf_catalog(name: &str) -> bool {
    let Some(rest) = name.strip_prefix('F') else {
        return false;
    };
    let Some((pages, variant)) = rest.split_once('-') else {
        return false;
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    digits(pages) && (digits(variant) || variant == "X")
}

// -------------------------------------------------------------------------------------------
// Placements

fn object(facts: &Facts, p: &Placement, layout: LayoutId, gaps: &mut Gaps) -> Option<ObjectInfo> {
    let source = p.source.as_ref()?;
    let ord = facts.ord(source)?;
    let trim = trim_of(p);
    if trim.is_none() {
        gaps.missing("free_rotation", IssueLoc::Layout { id: layout });
    }
    Some(ObjectInfo {
        ord,
        ctm: p.ctm,
        trim,
        clip_box: p.clip.bounds(),
    })
}

/// `TrimCTM` and the finished size `(w, h)` in page orientation.
///
/// The linear part of `TrimCTM` is that of the `ctm`; its translation maps the finished page
/// `[0, w] x [0, h]` onto `trim_rect`. For axis-aligned placements the size follows from
/// `|L| * (w, h) = (trim width, trim height)`; a freely rotated page needs the trim frame of the
/// generated bleed.
fn trim_of(p: &Placement) -> Option<(Transform, f64, f64)> {
    let t = p.ctm;
    let (a, b, c, d) = (t.a, t.b, t.c, t.d);
    let axis_aligned = (b.abs() < EPS && c.abs() < EPS) || (a.abs() < EPS && d.abs() < EPS);
    let (tw, th) = (p.trim_rect.width(), p.trim_rect.height());
    let (w, h) = if axis_aligned {
        let (aa, bb, cc, dd) = (a.abs(), b.abs(), c.abs(), d.abs());
        let det = aa * dd - cc * bb;
        if det.abs() < EPS {
            return None;
        }
        ((tw * dd - cc * th) / det, (aa * th - bb * tw) / det)
    } else {
        let frame = p.generated_bleed.as_ref()?.frame.as_ref()?;
        (frame.trim.width(), frame.trim.height())
    };
    let corners = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)];
    let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
    for (x, y) in corners {
        min_x = min_x.min(a * x + c * y);
        min_y = min_y.min(b * x + d * y);
    }
    let trim_ctm = Transform {
        a,
        b,
        c,
        d,
        e: p.trim_rect.x0 - min_x,
        f: p.trim_rect.y0 - min_y,
    };
    Some((trim_ctm, w, h))
}

/// `Rotate0`..`Rotate270` of a placement, `None` for mirrored or freely rotated ones.
fn orientation(t: Transform) -> Option<&'static str> {
    let near = |x: f64, y: f64| (x - y).abs() < 1e-3;
    if near(t.a, 1.0) && near(t.b, 0.0) && near(t.c, 0.0) && near(t.d, 1.0) {
        Some("Rotate0")
    } else if near(t.a, 0.0) && near(t.b, 1.0) && near(t.c, -1.0) && near(t.d, 0.0) {
        Some("Rotate90")
    } else if near(t.a, -1.0) && near(t.b, 0.0) && near(t.c, 0.0) && near(t.d, -1.0) {
        Some("Rotate180")
    } else if near(t.a, 0.0) && near(t.b, -1.0) && near(t.c, 1.0) && near(t.d, 0.0) {
        Some("Rotate270")
    } else {
        None
    }
}

/// Corner marks of every finished size on a surface that has crop marks; each corner once.
fn cut_marks(surface: &Surface) -> Vec<(&'static str, Point)> {
    if !surface.marks.iter().any(|m| m.crop) {
        return Vec::new();
    }
    let mut seen: Vec<(&'static str, String)> = Vec::new();
    let mut out = Vec::new();
    for p in surface
        .placements
        .iter()
        .filter(|p| p.source.is_some() || p.folio.is_some())
    {
        let r = p.trim_rect;
        let corners = [
            ("LowerLeftCutMark", Point::new(r.x0, r.y0)),
            ("LowerRightCutMark", Point::new(r.x1, r.y0)),
            ("UpperLeftCutMark", Point::new(r.x0, r.y1)),
            ("UpperRightCutMark", Point::new(r.x1, r.y1)),
        ];
        for (kind, pos) in corners {
            let key = (kind, num::pts(&[pos.x, pos.y]));
            if !seen.contains(&key) {
                seen.push(key);
                out.push((kind, pos));
            }
        }
    }
    out
}

/// Fold blocks: for each signature of the sheet the bounding box of the finished sizes of its
/// pages on `surface`.
fn fold_blocks(input: &ExportInput, sheet: &ImposedSheet, surface: &Surface) -> Vec<Block> {
    let mut out = Vec::new();
    for sig in input
        .imposed
        .signature_plan
        .iter()
        .filter(|s| s.sheet == sheet.id)
    {
        let mut bbox: Option<Rect> = None;
        let mut first: Option<&Placement> = None;
        for p in &surface.placements {
            let Some(page) = p.logical_page else { continue };
            if !sig.pages.iter().flatten().any(|q| *q == page) {
                continue;
            }
            first.get_or_insert(p);
            bbox = Some(bbox.map_or(p.trim_rect, |b| b.union(p.trim_rect)));
        }
        if let (Some(bbox), Some(first)) = (bbox, first) {
            out.push(Block {
                bbox,
                orientation: orientation(first.ctm),
            });
        }
    }
    out
}

/// Blocks of non-signature layouts: one per distinct finished size on the surface.
fn trim_blocks(surface: &Surface) -> Vec<Block> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for p in surface
        .placements
        .iter()
        .filter(|p| p.source.is_some() || p.folio.is_some())
    {
        let key = rect(p.trim_rect);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(Block {
            bbox: p.trim_rect,
            orientation: orientation(p.ctm),
        });
    }
    out
}
