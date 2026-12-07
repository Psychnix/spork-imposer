// SPDX-License-Identifier: GPL-3.0-or-later

//! Drawings of the mark kinds in mark space (spec section 7).

use spork_expr::{Context, EvalOptions, Template};
use spork_geom::{Anchor9, EPS, Edge, Point, Rect, Size, Transform};
use spork_model::imposed::{Path, PathSeg, Stroke, TextRun};
use spork_model::marks::{MarkKind, RegistrationStyle, ShapeGeom, TextAlign, TextFit};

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

/// A reason a mark cannot be drawn: `E_INVALID_VALUE` with field and reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Fault {
    pub field: &'static str,
    pub reason: String,
}

impl Fault {
    pub(super) fn new(field: &'static str, reason: impl Into<String>) -> Self {
        Self {
            field,
            reason: reason.into(),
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
        MarkKind::ColorBar { .. }
        | MarkKind::Barcode { .. }
        | MarkKind::Image { .. }
        | MarkKind::PdfMark { .. }
        | MarkKind::CutterRegistration { .. } => Ok(None),
    }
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
