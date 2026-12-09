// SPDX-License-Identifier: GPL-3.0-or-later

//! Drawing page to SVG text, for the schemes in the HTML report.

use std::fmt::Write as _;

use spork_geom::Transform;
use spork_model::drawing::{Color, DrawItem, DrawPage, Pen, TextAnchor};
use spork_model::imposed::{Path, PathSeg};

use crate::num::{fixed, pt};

/// Escapes text for XML content and attribute values.
pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// A colour as an SVG paint. CMYK is converted naively; the report is a screen document.
fn paint(color: Color) -> String {
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let (r, g, b) = match color {
        Color::Gray { level } => (byte(level), byte(level), byte(level)),
        Color::Rgb { r, g, b } => (byte(r), byte(g), byte(b)),
        Color::Cmyk { c, m, y, k } => (
            byte((1.0 - c) * (1.0 - k)),
            byte((1.0 - m) * (1.0 - k)),
            byte((1.0 - y) * (1.0 - k)),
        ),
    };
    format!("rgb({r},{g},{b})")
}

/// The path data of a path.
fn path_data(path: &Path) -> String {
    let mut d = String::new();
    for seg in &path.0 {
        if !d.is_empty() {
            d.push(' ');
        }
        match *seg {
            PathSeg::MoveTo { to } => {
                let _ = write!(d, "M{} {}", pt(to.x), pt(to.y));
            }
            PathSeg::LineTo { to } => {
                let _ = write!(d, "L{} {}", pt(to.x), pt(to.y));
            }
            PathSeg::CurveTo { c1, c2, to } => {
                let _ = write!(
                    d,
                    "C{} {} {} {} {} {}",
                    pt(c1.x),
                    pt(c1.y),
                    pt(c2.x),
                    pt(c2.y),
                    pt(to.x),
                    pt(to.y)
                );
            }
            PathSeg::Close => d.push('Z'),
        }
    }
    d
}

fn stroke_attrs(pen: &Pen) -> String {
    let mut out = format!(
        " stroke=\"{}\" stroke-width=\"{}\"",
        paint(pen.color),
        fixed(pen.width, 4)
    );
    if !pen.dash.is_empty() {
        let dash: Vec<String> = pen.dash.iter().map(|d| fixed(*d, 4)).collect();
        let _ = write!(out, " stroke-dasharray=\"{}\"", dash.join(" "));
    }
    out
}

fn matrix(t: Transform) -> String {
    let n = |v: f64| fixed(v, 5);
    format!(
        "matrix({} {} {} {} {} {})",
        n(t.a),
        n(t.b),
        n(t.c),
        n(t.d),
        n(t.e),
        n(t.f)
    )
}

fn item(out: &mut String, it: &DrawItem) {
    match it {
        DrawItem::Path { path, stroke, fill } => {
            let _ = write!(out, "<path d=\"{}\"", path_data(path));
            match fill {
                Some(c) => {
                    let _ = write!(out, " fill=\"{}\"", paint(*c));
                }
                None => out.push_str(" fill=\"none\""),
            }
            if let Some(pen) = stroke {
                out.push_str(&stroke_attrs(pen));
            }
            out.push_str("/>");
        }
        DrawItem::Text {
            text,
            at,
            size,
            angle,
            anchor,
            bold,
            color,
        } => {
            // The page is flipped by one group transform; the text turns back so that it
            // reads upright, then turns counter-clockwise on screen.
            let mut transform = format!("translate({} {}) scale(1 -1)", pt(at.x), pt(at.y));
            let turn = fixed(-angle, 3);
            if turn != "0" {
                let _ = write!(transform, " rotate({turn})");
            }
            let anchor = match anchor {
                TextAnchor::Start => "start",
                TextAnchor::Middle => "middle",
                TextAnchor::End => "end",
            };
            let _ = write!(
                out,
                "<text transform=\"{transform}\" font-family=\"sans-serif\" font-size=\"{}\" \
                 text-anchor=\"{anchor}\" fill=\"{}\"",
                fixed(*size, 4),
                paint(*color)
            );
            if *bold {
                out.push_str(" font-weight=\"bold\"");
            }
            let _ = write!(out, ">{}</text>", escape(text));
        }
        DrawItem::Group { transform, items } => {
            let _ = write!(out, "<g transform=\"{}\">", matrix(*transform));
            for child in items {
                item(out, child);
            }
            out.push_str("</g>");
        }
    }
}

/// A drawing page as an SVG element. The page keeps its size in points (`width`, `height` and
/// `viewBox`); y is flipped by one group transform, so the items keep the y-up coordinates of
/// the drawing. Texts use `font-family="sans-serif"`. Every text is escaped.
#[must_use]
pub fn svg_of_page(page: &DrawPage) -> String {
    let (w, h) = (pt(page.size.w), pt(page.size.h));
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" width=\"{w}\" \
         height=\"{h}\" role=\"img\"><g transform=\"matrix(1 0 0 -1 0 {h})\">"
    );
    for it in &page.items {
        item(&mut out, it);
    }
    out.push_str("</g></svg>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use spork_geom::{Point, Rect, Size};

    #[test]
    fn escapes_markup_in_texts() {
        let page = DrawPage {
            size: Size::new(100.0, 50.0),
            items: vec![DrawItem::Text {
                text: "<b>&\"'".into(),
                at: Point::new(1.0, 2.0),
                size: 8.0,
                angle: 90.0,
                anchor: TextAnchor::Middle,
                bold: true,
                color: Color::BLACK,
            }],
        };
        let svg = svg_of_page(&page);
        assert!(svg.contains("&lt;b&gt;&amp;&quot;&#39;"), "{svg}");
        assert!(!svg.contains("<b>"));
        assert!(svg.contains("font-family=\"sans-serif\""));
        assert!(svg.contains("rotate(-90)"));
        assert!(svg.contains("matrix(1 0 0 -1 0 50)"));
    }

    #[test]
    fn writes_paths_groups_and_dashes() {
        let page = DrawPage {
            size: Size::new(10.0, 10.0),
            items: vec![DrawItem::Group {
                transform: Transform::scale(2.0, 2.0),
                items: vec![DrawItem::Path {
                    path: Path::rect(Rect::new(0.0, 0.0, 1.0, 1.0)),
                    stroke: Some(Pen::dashed(Color::BLACK, 0.5, vec![3.0, 2.0])),
                    fill: Some(Color::WHITE),
                }],
            }],
        };
        let svg = svg_of_page(&page);
        assert!(
            svg.contains("<g transform=\"matrix(2 0 0 2 0 0)\">"),
            "{svg}"
        );
        assert!(svg.contains("d=\"M0 0 L1 0 L1 1 L0 1 Z\""), "{svg}");
        assert!(svg.contains("stroke-dasharray=\"3 2\""), "{svg}");
        assert!(svg.contains("fill=\"rgb(255,255,255)\""), "{svg}");
    }
}
