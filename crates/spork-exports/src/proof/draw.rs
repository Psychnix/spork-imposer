// SPDX-License-Identifier: GPL-3.0-or-later

//! Drawing helpers shared by the proofs and the job report: text measuring, items, and the
//! picture of one sheet side (paper, trims with page numbers, cut and fold lines).

use spork_geom::{Point, Quadrant, Rect, Transform};
use spork_model::drawing::{Color, DrawItem, Pen, TextAnchor};
use spork_model::imposed::{LabelKind, Line, Path, Placement, Surface};

/// Grey of the paper outline.
const PAPER_GREY: Color = Color::Gray { level: 0.45 };
/// Fill of a trim.
const TRIM_FILL: Color = Color::Gray { level: 0.94 };
/// Cut lines.
const CUT_COLOR: Color = Color::Rgb {
    r: 0.8,
    g: 0.0,
    b: 0.0,
};
/// Fold lines.
const FOLD_COLOR: Color = Color::Rgb {
    r: 0.0,
    g: 0.3,
    b: 0.75,
};

/// Estimated width of `text` in points: no font metrics are available here, so this is only
/// good for deciding about wrapping and truncation.
#[must_use]
pub(crate) fn text_width(text: &str, size: f64) -> f64 {
    0.55 * size * text.chars().count() as f64
}

/// `text`, shortened with an ellipsis if its estimated width exceeds `max_width`.
#[must_use]
pub(crate) fn fit_text(text: &str, size: f64, max_width: f64) -> String {
    if text_width(text, size) <= max_width {
        return text.to_owned();
    }
    let keep = ((max_width / (0.55 * size)).floor() as usize).saturating_sub(1);
    let mut out: String = text.chars().take(keep).collect();
    out.push('…');
    out
}

/// `text` split at spaces into lines of at most `max_width` estimated width. Words that are
/// wider than a line are cut.
#[must_use]
pub(crate) fn wrap_text(text: &str, size: f64, max_width: f64) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if text_width(&candidate, size) <= max_width || line.is_empty() {
                line = candidate;
                if text_width(&line, size) > max_width {
                    // A single word that does not fit.
                    lines.push(fit_text(&line, size, max_width));
                    line.clear();
                }
            } else {
                lines.push(std::mem::take(&mut line));
                line = word.to_owned();
                if text_width(&line, size) > max_width {
                    lines.push(fit_text(&line, size, max_width));
                    line.clear();
                }
            }
        }
        if !line.is_empty() || paragraph.trim().is_empty() {
            lines.push(line);
        }
    }
    lines
}

/// A line of black text.
#[must_use]
pub(crate) fn text(
    text: impl Into<String>,
    at: Point,
    size: f64,
    anchor: TextAnchor,
    bold: bool,
) -> DrawItem {
    DrawItem::Text {
        text: text.into(),
        at,
        size,
        angle: 0.0,
        anchor,
        bold,
        color: Color::BLACK,
    }
}

/// A stroked and/or filled rectangle.
#[must_use]
pub(crate) fn rect(r: Rect, stroke: Option<Pen>, fill: Option<Color>) -> DrawItem {
    DrawItem::Path {
        path: Path::rect(r),
        stroke,
        fill,
    }
}

/// A stroked straight line.
#[must_use]
pub(crate) fn line(from: Point, to: Point, pen: Pen) -> DrawItem {
    DrawItem::Path {
        path: Path::line(from, to),
        stroke: Some(pen),
        fill: None,
    }
}

/// Direction the head of a page points to, as a unit vector in sheet space (y up).
fn head_vector(q: Quadrant) -> (f64, f64) {
    match q {
        Quadrant::R0 => (0.0, 1.0),
        Quadrant::R90 => (1.0, 0.0),
        Quadrant::R180 => (0.0, -1.0),
        Quadrant::R270 => (-1.0, 0.0),
    }
}

/// Rotation of the text of a page: the head of the page points in direction `q` (clockwise
/// from up); text turns counter-clockwise by `angle` degrees.
fn text_angle(q: Quadrant) -> f64 {
    f64::from((360 - q.degrees()) % 360)
}

/// The head direction of a placement: the rotation of the folio or slot label inside its trim.
/// Placements without a label read upright.
#[must_use]
pub(crate) fn head_of(placement: &Placement, surface: &Surface) -> Quadrant {
    let inside = |l: &&spork_model::imposed::Label| placement.trim_rect.contains_point(l.at);
    surface
        .labels
        .iter()
        .filter(inside)
        .find(|l| l.kind == LabelKind::Folio)
        .or_else(|| surface.labels.iter().find(inside))
        .map_or(Quadrant::R0, |l| l.rotation)
}

/// What is drawn on a sheet side.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SideStyle {
    /// Sheet units per point of the drawing: lines and text are sized in drawing points.
    pub unit: f64,
    /// Whether fold lines carry the number of their fold.
    pub fold_numbers: bool,
    /// Largest page number size in drawing points.
    pub max_label: f64,
}

/// The picture of one sheet side in sheet coordinates: paper outline, every trim with its page
/// number reading like the page, cut lines solid, fold lines dashed.
#[must_use]
pub(crate) fn side_items(surface: &Surface, paper: Rect, style: SideStyle) -> Vec<DrawItem> {
    let u = style.unit;
    let mut items = vec![rect(
        paper,
        Some(Pen::solid(PAPER_GREY, 0.6 * u)),
        Some(Color::WHITE),
    )];
    for p in &surface.placements {
        items.push(rect(
            p.trim_rect,
            Some(Pen::solid(Color::BLACK, 0.6 * u)),
            Some(TRIM_FILL),
        ));
    }
    for cut in &surface.cut_lines {
        items.push(line(cut.from, cut.to, Pen::solid(CUT_COLOR, 0.6 * u)));
    }
    for fold in &surface.fold_lines {
        items.push(line(
            fold.line.from,
            fold.line.to,
            Pen::dashed(FOLD_COLOR, 0.6 * u, vec![4.0 * u, 2.5 * u]),
        ));
        if style.fold_numbers {
            items.push(fold_number(fold.line, fold.order, u));
        }
    }
    for p in &surface.placements {
        let label = p.folio.unwrap_or(p.slot.index + 1).to_string();
        let q = head_of(p, surface);
        let size = (0.35 * p.trim_rect.width().min(p.trim_rect.height()))
            .min(style.max_label * u)
            .max(3.0 * u);
        let (hx, hy) = head_vector(q);
        let c = p.trim_rect.center();
        // Centre the glyphs on the middle of the trim: the baseline lies below the middle of
        // the text, along the head direction.
        let at = Point::new(c.x - 0.35 * size * hx, c.y - 0.35 * size * hy);
        items.push(DrawItem::Text {
            text: label,
            at,
            size,
            angle: text_angle(q),
            anchor: TextAnchor::Middle,
            bold: false,
            color: Color::BLACK,
        });
    }
    items
}

/// The number of a fold, a little inside the line near its start.
fn fold_number(line: Line, order: u32, u: f64) -> DrawItem {
    let (dx, dy) = (line.to.x - line.from.x, line.to.y - line.from.y);
    let len = (dx * dx + dy * dy).sqrt();
    let (ux, uy) = if len > 0.0 {
        (dx / len, dy / len)
    } else {
        (1.0, 0.0)
    };
    // Along the line by 9 units, next to it by 3.
    let at = Point::new(
        line.from.x + 9.0 * u * ux - 3.0 * u * uy,
        line.from.y + 9.0 * u * uy + 3.0 * u * ux,
    );
    DrawItem::Text {
        text: order.to_string(),
        at,
        size: 7.0 * u,
        angle: 0.0,
        anchor: TextAnchor::Middle,
        bold: true,
        color: FOLD_COLOR,
    }
}

/// A group that maps sheet space with `map`.
#[must_use]
pub(crate) fn group(map: Transform, items: Vec<DrawItem>) -> DrawItem {
    DrawItem::Group {
        transform: map,
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates_and_truncates() {
        assert!((text_width("abcd", 10.0) - 22.0).abs() < 1e-9);
        assert_eq!(fit_text("abcd", 10.0, 100.0), "abcd");
        let cut = fit_text("abcdefghij", 10.0, 22.0);
        assert!(cut.ends_with('…'));
        assert!(text_width(&cut, 10.0) <= 22.0 + 1e-9);
    }

    #[test]
    fn wraps_at_spaces_and_keeps_paragraphs() {
        let lines = wrap_text("aa bb cc dd", 10.0, 28.0);
        assert_eq!(lines, ["aa bb", "cc dd"]);
        let lines = wrap_text("one\ntwo", 10.0, 100.0);
        assert_eq!(lines, ["one", "two"]);
        // A word wider than the line is cut, not dropped.
        let lines = wrap_text("abcdefghijklmnop", 10.0, 22.0);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].ends_with('…'));
    }

    #[test]
    fn text_turns_with_the_head() {
        assert!(text_angle(Quadrant::R0).abs() < 1e-12);
        assert!((text_angle(Quadrant::R90) - 270.0).abs() < 1e-12);
        assert!((text_angle(Quadrant::R180) - 180.0).abs() < 1e-12);
        assert!((text_angle(Quadrant::R270) - 90.0).abs() < 1e-12);
    }
}
