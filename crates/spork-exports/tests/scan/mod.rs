// SPDX-License-Identifier: GPL-3.0-or-later

//! A tiny XML reader and a few model checks for the counter-checks of the JDF and XJDF tests.
//! It does not share code with the writer: it only understands what the writer produces
//! (elements, double-quoted attributes, the five predefined entities and numeric references).

#![allow(dead_code)]

use spork_model::imposed::{Placement, Surface};
use spork_model::{Job, SheetKey};

/// An element with its attributes (in document order) and child elements.
#[derive(Debug, Default)]
pub struct El {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub kids: Vec<El>,
}

impl El {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn kids_named<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a El> + 'a {
        let name = name.to_owned();
        self.kids.iter().filter(move |k| k.name == name)
    }

    pub fn kid(&self, name: &str) -> Option<&El> {
        self.kids.iter().find(|k| k.name == name)
    }

    /// All descendants (not the element itself) with this name, in document order.
    pub fn descendants<'a>(&'a self, name: &str) -> Vec<&'a El> {
        let mut out = Vec::new();
        self.collect(name, &mut out);
        out
    }

    fn collect<'a>(&'a self, name: &str, out: &mut Vec<&'a El>) {
        for k in &self.kids {
            if k.name == name {
                out.push(k);
            }
            k.collect(name, out);
        }
    }
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let end = tail.find(';').expect("unterminated entity");
        let entity = &tail[1..end];
        match entity {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            e if e.starts_with('#') => {
                let code = e[1..].parse::<u32>().expect("numeric reference");
                out.push(char::from_u32(code).expect("char"));
            }
            e => panic!("unknown entity {e}"),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Parses a document written by the exports.
pub fn parse(bytes: &[u8]) -> El {
    let text = std::str::from_utf8(bytes).expect("utf-8");
    assert!(text.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"));
    assert!(text.ends_with('\n'));
    let mut stack: Vec<El> = vec![El::default()];
    let mut rest = &text[text.find("?>").expect("declaration") + 2..];
    while let Some(i) = rest.find('<') {
        assert!(
            rest[..i].trim().is_empty(),
            "text content is not expected: {:?}",
            &rest[..i]
        );
        rest = &rest[i..];
        if let Some(tail) = rest.strip_prefix("</") {
            let end = tail.find('>').expect("end tag");
            let el = stack.pop().expect("balanced");
            assert_eq!(el.name, &tail[..end], "mismatched end tag");
            stack.last_mut().expect("root").kids.push(el);
            rest = &tail[end + 1..];
            continue;
        }
        let end = rest.find('>').expect("tag end");
        let mut tag = &rest[1..end];
        let self_closing = tag.ends_with('/');
        if self_closing {
            tag = &tag[..tag.len() - 1];
        }
        let name_end = tag.find(char::is_whitespace).unwrap_or(tag.len());
        let mut el = El {
            name: tag[..name_end].to_owned(),
            ..El::default()
        };
        let mut attrs = &tag[name_end..];
        loop {
            attrs = attrs.trim_start();
            if attrs.is_empty() {
                break;
            }
            let eq = attrs.find("=\"").expect("attribute");
            let key = &attrs[..eq];
            let value_start = eq + 2;
            let value_end = attrs[value_start..].find('"').expect("closing quote") + value_start;
            el.attrs
                .push((key.to_owned(), unescape(&attrs[value_start..value_end])));
            attrs = &attrs[value_end + 1..];
        }
        rest = &rest[end + 1..];
        if self_closing {
            stack.last_mut().expect("root").kids.push(el);
        } else {
            stack.push(el);
        }
    }
    assert_eq!(stack.len(), 1, "unclosed elements");
    stack.pop().expect("root").kids.pop().expect("root element")
}

/// Numbers separated by spaces.
pub fn nums(s: &str) -> Vec<f64> {
    s.split_whitespace()
        .map(|t| {
            t.parse::<f64>()
                .unwrap_or_else(|_| panic!("number {t:?} in {s:?}"))
        })
        .collect()
}

/// `Ord` of a placement computed from the job alone: pages of the sources in order.
pub fn expected_ord(job: &Job, p: &Placement) -> Option<u32> {
    let src = p.source.as_ref()?;
    let mut offset = 0;
    for doc in &job.sources {
        if doc.id == src.source {
            return Some(offset + src.page_index);
        }
        offset += doc.page_count;
    }
    None
}

/// The expected `Ord` values of a surface, sorted.
pub fn expected_ords(job: &Job, surface: &Surface) -> Vec<u32> {
    let mut ords: Vec<u32> = surface
        .placements
        .iter()
        .filter_map(|p| expected_ord(job, p))
        .collect();
    ords.sort_unstable();
    ords
}

/// The sides of a sheet that exist: `("Front", surface)` and `("Back", surface)`.
pub fn sides(sheet: &spork_model::ImposedSheet) -> Vec<(&'static str, &Surface)> {
    let mut v = vec![("Front", &sheet.front)];
    if let Some(b) = &sheet.back {
        v.push(("Back", b));
    }
    v
}

/// `SheetName` of a sheet key.
pub fn sheet_name(key: &SheetKey) -> String {
    format!("S{}", key.index + 1)
}

/// `SignatureName` of a layout.
pub fn signature_name(job: &Job, key: &SheetKey) -> String {
    let n = job
        .layouts
        .iter()
        .position(|l| l.id == key.layout)
        .expect("layout")
        + 1;
    format!("L{n}")
}

/// Applies a matrix `[a b c d e f]` to a point.
pub fn apply(m: &[f64], x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

pub fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// Checks that `TrimCTM` maps the finished page `[0,w] x [0,h]` onto `trim` (the bounding box
/// of its four mapped corners is `trim`), and that `CTM` has the same linear part.
pub fn check_trim(ctm: &[f64], trim_ctm: &[f64], size: &[f64], trim: spork_geom::Rect) {
    assert_eq!(&ctm[..4], &trim_ctm[..4], "linear parts differ");
    let (w, h) = (size[0], size[1]);
    let pts = [
        apply(trim_ctm, 0.0, 0.0),
        apply(trim_ctm, w, 0.0),
        apply(trim_ctm, 0.0, h),
        apply(trim_ctm, w, h),
    ];
    let min_x = pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let max_x = pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    let min_y = pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let max_y = pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    let tol = 0.01;
    assert!(
        close(min_x, trim.x0, tol)
            && close(max_x, trim.x1, tol)
            && close(min_y, trim.y0, tol)
            && close(max_y, trim.y1, tol),
        "trim box {trim:?} != mapped page {min_x} {min_y} {max_x} {max_y}"
    );
}

/// Finished sizes of the placements with a page, deduplicated (tolerance 0.01 pt).
pub fn distinct_trims(surface: &Surface) -> Vec<[f64; 4]> {
    let mut out: Vec<[f64; 4]> = Vec::new();
    for p in surface
        .placements
        .iter()
        .filter(|p| p.source.is_some() || p.folio.is_some())
    {
        let r = p.trim_rect;
        let key = [r.x0, r.y0, r.x1, r.y1];
        if !out.iter().any(|o| same_rect(o, &key)) {
            out.push(key);
        }
    }
    out
}

pub fn same_rect(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| close(*x, *y, 0.01))
}

/// Every expected rectangle appears exactly once in `found`, and there is nothing else.
pub fn assert_covers_once(expected: &[[f64; 4]], found: &[[f64; 4]]) {
    assert_eq!(expected.len(), found.len(), "number of blocks");
    for e in expected {
        let n = found.iter().filter(|f| same_rect(e, f)).count();
        assert_eq!(n, 1, "finished size {e:?} is covered {n} times");
    }
}
