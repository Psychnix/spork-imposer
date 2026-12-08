// SPDX-License-Identifier: GPL-3.0-or-later

//! Drawings of the mark kinds in mark space (spec section 7).

use std::collections::BTreeMap;

use spork_expr::{Context, EvalOptions, Template};
use spork_geom::{Anchor9, EPS, Edge, EffectiveBoxes, Point, Rect, Size, Transform};
use spork_model::IssueCode;
use spork_model::imposed::{FormSource, Path, PathSeg, Stroke, TextRun};
use spork_model::marks::{
    BackMode, MarkColor, MarkKind, PatchSource, RegistrationStyle, ShapeGeom, Symbology, TextAlign,
    TextFit,
};

use super::{LineMetrics, TextMeasure};

/// Line width of marks without a width field.
pub(super) const LINE: f64 = 0.25;
/// Line width of centre marks.
const CENTER_LINE: f64 = 0.5;
/// Control point distance of a quarter circle of radius 1.
const KAPPA: f64 = 0.552_284_749_830_793_6;
/// Line spacing in units of the font size.
const LEADING: f64 = 1.2;
/// Each shrink step of text that does not fit.
const SHRINK: f64 = 0.95;
/// Smallest size text shrinks to.
const MIN_SIZE: f64 = 1.0;
/// One millimetre in points.
const MM: f64 = 72.0 / 25.4;
/// Font of collating mark texts.
const COLLATING_FONT: &str = "Inter";
/// Magenta and yellow of a grey balance patch per unit of cyan (50/40/40).
const GRAY_BALANCE: f64 = 0.8;
/// Alternate of a spot colour whose definition the analysis did not give.
const UNKNOWN_ALTERNATE: [f64; 4] = [0.0, 0.0, 0.0, 1.0];

/// One drawing in mark space.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Drawing {
    /// Vector path.
    Path {
        path: Path,
        stroke: Option<Stroke>,
        fill: bool,
    },
    /// Set text.
    Text {
        runs: Vec<TextRun>,
        font: String,
        size: f64,
        /// Text space to mark space.
        ctm: Transform,
        /// Box of the lines in text space.
        bounds: Rect,
    },
    /// A filled rectangle in a colour of its own (colour bar patches).
    Patch { rect: Rect, color: MarkColor },
    /// Barcode modules.
    Barcode {
        /// Modules in barcode space (modules, y up).
        modules: Path,
        /// Barcode space to mark space.
        ctm: Transform,
        /// Mark rectangle with the quiet zone, in mark space.
        bounds: Rect,
    },
    /// A file placed as form.
    Form {
        source: FormSource,
        /// Form space to mark space.
        ctm: Transform,
        /// The page in mark space.
        bounds: Rect,
    },
}

impl Drawing {
    /// Bounding box in mark space, strokes included.
    pub(super) fn bounds(&self) -> Option<Rect> {
        match self {
            Self::Path { path, stroke, .. } => {
                let half = stroke.as_ref().map_or(0.0, |s| s.width / 2.0);
                path.bounds()
                    .map(|r| Rect::new(r.x0 - half, r.y0 - half, r.x1 + half, r.y1 + half))
            }
            Self::Text { ctm, bounds, .. } => Some(ctm.apply_rect(*bounds)),
            Self::Patch { rect, .. } => Some(*rect),
            Self::Barcode { bounds, .. } | Self::Form { bounds, .. } => Some(*bounds),
        }
    }
}

/// What a kind draws.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Drawn {
    pub items: Vec<Drawing>,
    /// Already placed in the frame of the reference rectangle (strips): no alignment.
    pub absolute: bool,
}

/// A reason a mark cannot be drawn: an issue code with its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Fault {
    pub code: IssueCode,
    pub args: Vec<(&'static str, String)>,
}

impl Fault {
    /// `E_INVALID_VALUE` with the field and the reason.
    pub(super) fn new(field: &'static str, reason: impl Into<String>) -> Self {
        Self {
            code: IssueCode::InvalidValue,
            args: vec![("field", field.to_owned()), ("reason", reason.into())],
        }
    }
}

/// Inputs of a drawing.
pub(super) struct DrawCtx<'a> {
    pub measure: &'a dyn TextMeasure,
    pub vars: &'a dyn Context,
    /// Anchor point, for the orientation of edge marks.
    pub anchor: Anchor9,
    /// Signature index from 0 and spine length, for collating marks.
    pub spine: Option<(u32, f64)>,
    /// Reference rectangle in the placement frame, for strips.
    pub reference: Option<Rect>,
    /// Inward offset, for strips.
    pub offset: Point,
    /// Process and spot colours of the side, for colour bars from the analysis.
    pub inks: &'a [MarkColor],
    /// CropBox of every page of the mark files, by path.
    pub forms: &'a BTreeMap<String, Vec<EffectiveBoxes>>,
    /// The mark is on the back of the sheet.
    pub back: bool,
}

/// The drawing of `kind`; `Ok(None)` when there is nothing to draw.
pub(super) fn draw(kind: &MarkKind, cx: &DrawCtx<'_>) -> Result<Option<Drawn>, Fault> {
    let drawn = |items: Vec<Drawing>| {
        Ok(Some(Drawn {
            items,
            absolute: false,
        }))
    };
    match kind {
        MarkKind::Registration { style, size } => drawn(registration(*style, size.to_pt())),
        MarkKind::CenterMark { size } => {
            let s = size.to_pt();
            let to = if matches!(cx.anchor, Anchor9::Left | Anchor9::Right) {
                Point::new(s, 0.0)
            } else {
                Point::new(0.0, s)
            };
            drawn(vec![stroked(
                Path::line(Point::new(0.0, 0.0), to),
                CENTER_LINE,
            )])
        }
        MarkKind::SideLay { size } => {
            let s = size.to_pt();
            drawn(vec![filled(Path::rect(Rect::new(0.0, 0.0, s, s / 5.0)))])
        }
        MarkKind::Gripper { size } => {
            let s = size.to_pt();
            let top = cx.anchor.fractions().1 >= 1.0;
            let (base, tip) = if top { (0.0, s / 2.0) } else { (s / 2.0, 0.0) };
            drawn(vec![filled(polygon(&[
                Point::new(-s / 2.0, base),
                Point::new(s / 2.0, base),
                Point::new(0.0, tip),
            ]))])
        }
        MarkKind::Shape { geom, stroke, fill } => {
            shape(*geom, stroke.map(spork_geom::Length::to_pt), *fill, cx)
        }
        MarkKind::Text {
            template,
            font,
            size,
            align,
            frame,
            wrap,
            fit,
        } => {
            let text = render(template, cx.vars)?;
            let style = TextStyle {
                font,
                size: size.to_pt(),
                align: *align,
                frame: frame.map(Size::to_pt),
                wrap: *wrap,
                fit: *fit,
            };
            Ok(set_text(cx.measure, &text, &style).map(|t| Drawn {
                items: vec![t],
                absolute: false,
            }))
        }
        MarkKind::Numbering {
            start,
            end,
            step,
            digits,
            prefix,
            suffix,
            font,
            size,
        } => {
            let Some(counter) = cx
                .vars
                .lookup(&["counter".to_owned()])
                .and_then(|v| v.as_number())
            else {
                return Err(Fault::new("anchor", "numbering needs a slot anchor"));
            };
            #[expect(clippy::cast_possible_truncation, reason = "counter is a whole number")]
            let n = start.saturating_add(step.saturating_mul(counter as i64 - 1));
            let past = end.is_some_and(|e| if *step < 0 { n < e } else { n > e });
            if past {
                return Ok(None);
            }
            let width = *digits as usize;
            let number = if n < 0 {
                format!("-{:0width$}", n.unsigned_abs())
            } else {
                format!("{n:0width$}")
            };
            let style = TextStyle {
                font,
                size: size.to_pt(),
                align: TextAlign::Left,
                frame: None,
                wrap: false,
                fit: TextFit::None,
            };
            Ok(
                set_text(cx.measure, &format!("{prefix}{number}{suffix}"), &style).map(|t| Drawn {
                    items: vec![t],
                    absolute: false,
                }),
            )
        }
        MarkKind::Collating { w, h, step, text } => {
            let Some((index, length)) = cx.spine else {
                return Err(Fault::new(
                    "anchor",
                    "collating marks need the signature spine",
                ));
            };
            let (w, h, step) = (w.to_pt(), h.to_pt(), step.to_pt());
            let room = length - h;
            let p = if room > EPS {
                (f64::from(index) * step).rem_euclid(room)
            } else {
                0.0
            };
            let mut items = vec![filled(Path::rect(Rect::new(
                -w / 2.0,
                -(p + h),
                w / 2.0,
                -p,
            )))];
            if let Some(template) = text {
                let text = render(template, cx.vars)?;
                let size = 0.8 * w;
                let m = cx.measure.line(COLLATING_FONT, size, &text);
                if !text.is_empty() {
                    // Reading along the spine towards the foot.
                    let along = Transform::new(0.0, -1.0, 1.0, 0.0, 0.0, 0.0).then(
                        Transform::translate(-(m.ascent + m.descent) / 2.0, -(p + h + MM)),
                    );
                    items.push(Drawing::Text {
                        runs: vec![TextRun {
                            text,
                            origin: Point::new(0.0, 0.0),
                        }],
                        font: COLLATING_FONT.to_owned(),
                        size,
                        ctm: along,
                        bounds: Rect::new(0.0, m.descent, m.width, m.ascent),
                    });
                }
            }
            drawn(items)
        }
        MarkKind::Crop { .. } | MarkKind::Bleed { .. } | MarkKind::Fold { .. } => {
            unreachable!("strokes are drawn by the strokes module")
        }
        MarkKind::Barcode {
            symbology,
            data,
            size,
            quiet_zone,
        } => {
            let text = render(data, cx.vars)?;
            barcode(*symbology, &text, size.to_pt(), quiet_zone.to_pt()).map(|d| drawn(vec![d]))?
        }
        MarkKind::ColorBar {
            patches,
            patch_size,
            tint_steps,
            gray_balance,
        } => {
            let inks = match patches {
                PatchSource::FromAnalysis => cx.inks.to_vec(),
                PatchSource::List { colors } => {
                    if colors.iter().any(|c| matches!(c, MarkColor::PerSeparation)) {
                        return Err(Fault::new(
                            "patches",
                            "a listed colour cannot be one patch per separation",
                        ));
                    }
                    colors.clone()
                }
            };
            drawn(color_bar(
                &inks,
                patch_size.to_pt(),
                tint_steps,
                *gray_balance,
            ))
        }
        MarkKind::Image { path, back } => {
            form(cx, FormSource::Image { path: path.clone() }, path, 1, *back)
                .map(|d| drawn(vec![d]))?
        }
        MarkKind::PdfMark { source, page, back } => form(
            cx,
            FormSource::Pdf {
                path: source.clone(),
                page: page.saturating_sub(1),
            },
            source,
            *page,
            *back,
        )
        .map(|d| drawn(vec![d]))?,
        // The marks of the profile take its place when the marks are loaded.
        MarkKind::CutterRegistration { .. } => Ok(None),
    }
}

/// A barcode in the rectangle (0, 0)–`size` with the quiet zone on every side (7.11).
fn barcode(symbology: Symbology, text: &str, size: Size, quiet: f64) -> Result<Drawing, Fault> {
    use spork_barcode::Symbology as Zint;
    let zint = match symbology {
        Symbology::Code128 => Zint::Code128,
        Symbology::Ean13 => Zint::Ean13,
        Symbology::Ean8 => Zint::Ean8,
        Symbology::UpcA => Zint::UpcA,
        Symbology::Code39 => Zint::Code39,
        Symbology::Itf14 => Zint::Itf14,
        Symbology::DataMatrix => Zint::DataMatrix,
        Symbology::Qr => Zint::Qr,
        Symbology::Pdf417 => Zint::Pdf417,
        Symbology::Aztec => Zint::Aztec,
        Symbology::Other { zint } => Zint::Zint(zint),
    };
    let inner = Size::new(size.w - 2.0 * quiet, size.h - 2.0 * quiet);
    if inner.w <= EPS || inner.h <= EPS {
        return Err(Fault::new("quiet_zone", "no room left for the code"));
    }
    let symbol = spork_barcode::encode(zint, text.as_bytes(), &spork_barcode::Options::default())
        .map_err(|e| Fault::new("data", e.to_string()))?;
    let (sw, sh) = (symbol.width, symbol.height);
    if sw <= 0.0 || sh <= 0.0 {
        return Err(Fault::new("data", "empty symbol"));
    }
    let ctm = if zint.is_linear() {
        Transform::new(inner.w / sw, 0.0, 0.0, inner.h / sh, quiet, quiet)
    } else {
        let k = (inner.w / sw).min(inner.h / sh);
        Transform::new(
            k,
            0.0,
            0.0,
            k,
            quiet + (inner.w - k * sw) / 2.0,
            quiet + (inner.h - k * sh) / 2.0,
        )
    };
    // Zint measures from the top left, y down.
    let up = |x: f64, y: f64| Point::new(x, sh - y);
    let mut segs = Vec::new();
    for r in &symbol.rects {
        segs.extend(Path::rect(Rect::new(r.x, sh - r.y - r.height, r.x + r.width, sh - r.y)).0);
    }
    for c in &symbol.circles {
        let centre = up(c.x, c.y);
        let outer = c.diameter / 2.0 + c.ring_width / 2.0;
        let disc = |r: f64| Rect::new(centre.x - r, centre.y - r, centre.x + r, centre.y + r);
        segs.extend(ellipse(disc(outer)));
        if c.ring_width > 0.0 {
            // The hole runs the other way round, so that non-zero filling leaves it open.
            segs.extend(reversed(&ellipse(disc(outer - c.ring_width))));
        }
    }
    for h in &symbol.hexagons {
        let centre = up(h.x, h.y);
        // Corner radius from the inscribed diameter; apex at the top for rotation 0.
        let r = h.diameter / 3f64.sqrt();
        let points: Vec<Point> = (0..6)
            .map(|i| {
                let a = f64::from(90 - h.rotation + 60 * i).to_radians();
                Point::new(centre.x + r * libm::cos(a), centre.y + r * libm::sin(a))
            })
            .collect();
        segs.extend(polygon(&points).0);
    }
    Ok(Drawing::Barcode {
        modules: Path(segs),
        ctm,
        bounds: Rect::new(0.0, 0.0, size.w, size.h),
    })
}

/// The patches of a colour bar, left to right (7.12).
fn color_bar(inks: &[MarkColor], patch: Size, steps: &[f64], gray_balance: bool) -> Vec<Drawing> {
    let mut colors: Vec<MarkColor> = Vec::new();
    for ink in inks {
        colors.push(ink.clone());
        colors.extend(steps.iter().map(|&t| tinted(ink, t / 100.0)));
        let black = matches!(ink, MarkColor::Process { c, m, y, k }
            if *c == 0.0 && *m == 0.0 && *y == 0.0 && *k > 0.0);
        if gray_balance && black {
            let gray = |t: f64| MarkColor::Process {
                c: t,
                m: GRAY_BALANCE * t,
                y: GRAY_BALANCE * t,
                k: 0.0,
            };
            if steps.is_empty() {
                colors.push(gray(0.5));
            } else {
                colors.extend(steps.iter().map(|&t| gray(t / 100.0)));
            }
        }
    }
    (0u32..)
        .zip(colors)
        .map(|(i, color)| {
            let x = f64::from(i) * patch.w;
            Drawing::Patch {
                rect: Rect::new(x, 0.0, x + patch.w, patch.h),
                color,
            }
        })
        .collect()
}

/// `color` at `tint` (0 to 1) of its full value.
fn tinted(color: &MarkColor, tint: f64) -> MarkColor {
    let t = tint.clamp(0.0, 1.0);
    match color {
        MarkColor::Process { c, m, y, k } => MarkColor::Process {
            c: c * t,
            m: m * t,
            y: y * t,
            k: k * t,
        },
        MarkColor::Spot {
            name,
            alt_cmyk,
            tint,
        } => MarkColor::Spot {
            name: name.clone(),
            alt_cmyk: *alt_cmyk,
            tint: tint * t,
        },
        MarkColor::Registration { tint } => MarkColor::Registration { tint: tint * t },
        other => other.clone(),
    }
}

/// The inks of a colour bar from the analysis: C, M, Y, K, then the spot colours by name (7.12).
pub(super) fn analysis_inks<'a>(
    spots: impl IntoIterator<Item = &'a str>,
    alternates: &BTreeMap<String, [f64; 4]>,
) -> Vec<MarkColor> {
    let process = |c, m, y, k| MarkColor::Process { c, m, y, k };
    let mut inks = vec![
        process(1.0, 0.0, 0.0, 0.0),
        process(0.0, 1.0, 0.0, 0.0),
        process(0.0, 0.0, 1.0, 0.0),
        process(0.0, 0.0, 0.0, 1.0),
    ];
    let names: std::collections::BTreeSet<&str> = spots.into_iter().collect();
    inks.extend(names.into_iter().map(|name| MarkColor::Spot {
        name: name.to_owned(),
        alt_cmyk: alternates.get(name).copied().unwrap_or(UNKNOWN_ALTERNATE),
        tint: 1.0,
    }));
    inks
}

/// Page `page` (from 1) of the mark file at `path` as a form at its natural size (7.13).
fn form(
    cx: &DrawCtx<'_>,
    source: FormSource,
    path: &str,
    page: u32,
    back: BackMode,
) -> Result<Drawing, Fault> {
    let Some(pages) = cx.forms.get(path) else {
        return Err(Fault {
            code: IssueCode::SourceMissing,
            args: vec![("path", path.to_owned())],
        });
    };
    let boxes = page
        .checked_sub(1)
        .and_then(|i| pages.get(usize::try_from(i).ok()?))
        .ok_or_else(|| Fault {
            code: IssueCode::PageIndexOutOfRange,
            args: vec![("path", path.to_owned()), ("page", page.to_string())],
        })?;
    // The page as it appears: `/Rotate` and `/UserUnit` applied, its crop box at the origin.
    let crop = boxes.crop;
    let (w, h) = (crop.width(), crop.height());
    let mut ctm = boxes.to_page.then(Transform::translate(-crop.x0, -crop.y0));
    if cx.back && back == BackMode::Mirrored {
        ctm = ctm.then(Transform::new(-1.0, 0.0, 0.0, 1.0, w, 0.0));
    }
    Ok(Drawing::Form {
        source,
        ctm,
        bounds: Rect::new(0.0, 0.0, w, h),
    })
}

/// `segs` run backwards.
fn reversed(segs: &[PathSeg]) -> Vec<PathSeg> {
    // Points of the subpath with the segment that ends in each.
    let mut start = None;
    let mut ends: Vec<(Point, PathSeg)> = Vec::new();
    for seg in segs {
        match *seg {
            PathSeg::MoveTo { to } => start = Some(to),
            PathSeg::LineTo { to } | PathSeg::CurveTo { to, .. } => ends.push((to, *seg)),
            PathSeg::Close => {}
        }
    }
    let Some(first) = start else {
        return Vec::new();
    };
    let mut out = vec![PathSeg::MoveTo {
        to: ends.last().map_or(first, |e| e.0),
    }];
    for (i, (_, seg)) in ends.iter().enumerate().rev() {
        let back_to = if i == 0 { first } else { ends[i - 1].0 };
        out.push(match *seg {
            PathSeg::CurveTo { c1, c2, .. } => PathSeg::CurveTo {
                c1: c2,
                c2: c1,
                to: back_to,
            },
            _ => PathSeg::LineTo { to: back_to },
        });
    }
    out.push(PathSeg::Close);
    out
}

/// Renders a template with the variables.
fn render(template: &Template, vars: &dyn Context) -> Result<String, Fault> {
    template
        .render(vars, &EvalOptions::default())
        .map_err(|e| Fault::new("template", e.to_string()))
}

/// A stroked path in the line width.
fn stroked(path: Path, width: f64) -> Drawing {
    Drawing::Path {
        path,
        stroke: Some(Stroke {
            width,
            dash: Vec::new(),
        }),
        fill: false,
    }
}

/// A filled path.
fn filled(path: Path) -> Drawing {
    Drawing::Path {
        path,
        stroke: None,
        fill: true,
    }
}

/// A closed polygon.
fn polygon(points: &[Point]) -> Path {
    let mut segs = Vec::with_capacity(points.len() + 1);
    for (i, &p) in points.iter().enumerate() {
        segs.push(if i == 0 {
            PathSeg::MoveTo { to: p }
        } else {
            PathSeg::LineTo { to: p }
        });
    }
    segs.push(PathSeg::Close);
    Path(segs)
}

/// An ellipse in `r` from four Bézier quarters.
fn ellipse(r: Rect) -> Vec<PathSeg> {
    let c = r.center();
    let (rx, ry) = (r.width() / 2.0, r.height() / 2.0);
    let (kx, ky) = (KAPPA * rx, KAPPA * ry);
    let p = |x: f64, y: f64| Point::new(c.x + x, c.y + y);
    vec![
        PathSeg::MoveTo { to: p(rx, 0.0) },
        PathSeg::CurveTo {
            c1: p(rx, ky),
            c2: p(kx, ry),
            to: p(0.0, ry),
        },
        PathSeg::CurveTo {
            c1: p(-kx, ry),
            c2: p(-rx, ky),
            to: p(-rx, 0.0),
        },
        PathSeg::CurveTo {
            c1: p(-rx, -ky),
            c2: p(-kx, -ry),
            to: p(0.0, -ry),
        },
        PathSeg::CurveTo {
            c1: p(kx, -ry),
            c2: p(rx, -ky),
            to: p(rx, 0.0),
        },
        PathSeg::Close,
    ]
}

/// A circle about the origin.
fn circle(r: f64) -> Vec<PathSeg> {
    ellipse(Rect::new(-r, -r, r, r))
}

/// Registration mark about the origin (7.6).
fn registration(style: RegistrationStyle, s: f64) -> Vec<Drawing> {
    let half = s / 2.0;
    let cross = || {
        let mut segs = Path::line(Point::new(-half, 0.0), Point::new(half, 0.0)).0;
        segs.extend(Path::line(Point::new(0.0, -half), Point::new(0.0, half)).0);
        segs
    };
    match style {
        RegistrationStyle::CrossCircle => {
            let mut segs = cross();
            segs.extend(circle(0.3 * s));
            vec![stroked(Path(segs), LINE)]
        }
        RegistrationStyle::Cross => vec![stroked(Path(cross()), LINE)],
        RegistrationStyle::Circle => {
            let mut segs = circle(0.3 * s);
            segs.extend(circle(0.15 * s));
            vec![stroked(Path(segs), LINE)]
        }
        RegistrationStyle::Star => {
            // 36 sectors of 10°, every second one filled; chords instead of arcs differ by
            // less than 0.4 % of the radius.
            let mut segs = Vec::new();
            for k in (0..36u32).step_by(2) {
                let a = Transform::rotate_cw(f64::from(k * 10)).apply(Point::new(0.0, half));
                let b = Transform::rotate_cw(f64::from(k * 10 + 10)).apply(Point::new(0.0, half));
                segs.extend(polygon(&[Point::new(0.0, 0.0), a, b]).0);
            }
            vec![filled(Path(segs))]
        }
    }
}

/// Shape marks (7.10).
fn shape(
    geom: ShapeGeom,
    stroke: Option<f64>,
    fill: bool,
    cx: &DrawCtx<'_>,
) -> Result<Option<Drawn>, Fault> {
    if stroke.is_none() && !fill {
        return Ok(None);
    }
    let (path, absolute) = match geom {
        ShapeGeom::Line { to } => (Path::line(Point::new(0.0, 0.0), to.to_pt()), false),
        ShapeGeom::Rect { size } => (Path::rect(Rect::from_size(size.to_pt())), false),
        ShapeGeom::Ellipse { size } => (Path(ellipse(Rect::from_size(size.to_pt()))), false),
        ShapeGeom::Strip { edge, thickness } => {
            let Some(r) = cx.reference else {
                return Err(Fault::new("anchor", "strips need a sheet or slot anchor"));
            };
            let t = thickness.to_pt();
            let o = cx.offset;
            let rect = match edge {
                Edge::Top => Rect::new(r.x0, r.y1 - o.y - t, r.x1, r.y1 - o.y),
                Edge::Bottom => Rect::new(r.x0, r.y0 + o.y, r.x1, r.y0 + o.y + t),
                Edge::Left => Rect::new(r.x0 + o.x, r.y0, r.x0 + o.x + t, r.y1),
                Edge::Right => Rect::new(r.x1 - o.x - t, r.y0, r.x1 - o.x, r.y1),
            };
            (Path::rect(rect), true)
        }
    };
    Ok(Some(Drawn {
        items: vec![Drawing::Path {
            path,
            stroke: stroke.map(|width| Stroke {
                width,
                dash: Vec::new(),
            }),
            fill,
        }],
        absolute,
    }))
}

/// How text is set.
struct TextStyle<'a> {
    font: &'a str,
    size: f64,
    align: TextAlign,
    frame: Option<Size>,
    wrap: bool,
    fit: TextFit,
}

/// Sets `text` (7.9); `None` when it is empty.
fn set_text(measure: &dyn TextMeasure, text: &str, style: &TextStyle<'_>) -> Option<Drawing> {
    if text.is_empty() {
        return None;
    }
    let mut size = style.size;
    let (lines, width, height) = loop {
        let lines = break_lines(measure, text, style, size);
        let width = lines.iter().map(|(_, m)| m.width).fold(0.0, f64::max);
        let ascent = lines.first().map_or(0.0, |(_, m)| m.ascent);
        let descent = lines.last().map_or(0.0, |(_, m)| m.descent);
        #[expect(clippy::cast_precision_loss, reason = "few lines")]
        let height = ascent - descent + (lines.len() - 1) as f64 * LEADING * size;
        let too_big = style
            .frame
            .is_some_and(|f| width > f.w + EPS || height > f.h + EPS);
        if style.fit == TextFit::Shrink && too_big && size * SHRINK >= MIN_SIZE {
            size *= SHRINK;
            continue;
        }
        break (lines, width, height);
    };
    let bounds = style.frame.map_or_else(
        || Rect::new(0.0, 0.0, width, height),
        |f| Rect::new(0.0, 0.0, f.w, f.h),
    );
    let ascent = lines.first().map_or(0.0, |(_, m)| m.ascent);
    let mut runs = Vec::with_capacity(lines.len());
    let mut y = bounds.y1 - ascent;
    for (line, m) in lines {
        let x = match style.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => (bounds.width() - m.width) / 2.0,
            TextAlign::Right => bounds.width() - m.width,
        };
        runs.push(TextRun {
            text: line,
            origin: Point::new(x, y),
        });
        y -= LEADING * size;
    }
    Some(Drawing::Text {
        runs,
        font: style.font.to_owned(),
        size,
        ctm: Transform::translate(0.0, 0.0),
        bounds,
    })
}

/// Lines of `text` at `size`: at line breaks, and in the frame width when wrapping.
fn break_lines(
    measure: &dyn TextMeasure,
    text: &str,
    style: &TextStyle<'_>,
    size: f64,
) -> Vec<(String, LineMetrics)> {
    let line = |s: &str| (s.to_owned(), measure.line(style.font, size, s));
    let mut out = Vec::new();
    for paragraph in text.split('\n') {
        let Some(frame) = style.frame.filter(|_| style.wrap) else {
            out.push(line(paragraph));
            continue;
        };
        let mut current = String::new();
        for word in paragraph.split(' ') {
            let candidate = if current.is_empty() {
                word.to_owned()
            } else {
                format!("{current} {word}")
            };
            if current.is_empty()
                || measure.line(style.font, size, &candidate).width <= frame.w + EPS
            {
                current = candidate;
            } else {
                out.push(line(&current));
                current = word.to_owned();
            }
        }
        out.push(line(&current));
    }
    out
}
