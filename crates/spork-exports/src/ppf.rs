// SPDX-License-Identifier: GPL-3.0-or-later

//! CIP3 PPF 3.0, one file per press sheet, without previews (spec section 5).
//!
//! The file is PostScript text. Keywords without operands (`CIP3BeginSheet`, …) stand on a
//! line of their own; a key with its value is written operand first, `value CIP3Key`, as the
//! operators of the PPF prolog take their operands from the stack. Strings are PostScript
//! strings in parentheses, arrays are written `[ … ]` and names `/Name`. All lengths are in
//! points (the unit of the PostScript coordinate system), the paper thickness in millimetres
//! and the grammage in g/m².

use std::fmt::Write as _;

use spork_geom::Rect;
use spork_model::imposed::{ImposedSheet, SigInfo};
use spork_model::layout::Generator;
use spork_model::marks::{Fold, FoldAxis, FoldDirection, FoldPosition, FoldScheme};
use spork_model::{IssueLoc, SheetKey};

use crate::names::{agent, sheet_label, sheet_name, signature_name};
use crate::num::{fixed, iso8601, pt, to_mm};
use crate::{Export, ExportInput, Gaps};

/// A PostScript string: parentheses around the text, `(`, `)` and `\` escaped, control
/// characters and every byte above 126 (the bytes of the UTF-8 form) as `\ooo` octal.
#[must_use]
pub fn ps_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('(');
    for byte in text.bytes() {
        match byte {
            b'(' | b')' | b'\\' => {
                out.push('\\');
                out.push(char::from(byte));
            }
            32..=126 => out.push(char::from(byte)),
            _ => {
                let _ = write!(out, "\\{byte:03o}");
            }
        }
    }
    out.push(')');
    out
}

/// `[ a b c d ]` of lengths in points.
fn array(values: &[f64]) -> String {
    let mut out = String::from("[");
    for v in values {
        out.push(' ');
        out.push_str(&pt(*v));
    }
    out.push_str(" ]");
    out
}

fn rect_array(r: Rect) -> String {
    array(&[r.x0, r.y0, r.x1, r.y1])
}

/// The key `key` with `value`: `value key`.
fn put(out: &mut String, key: &str, value: &str) {
    let _ = writeln!(out, "{value} {key}");
}

/// The pieces of one sheet: one block per signature on the sheet, or one per distinct front
/// trim.
fn pieces(sheet: &ImposedSheet, signatures: &[&SigInfo]) -> Vec<Rect> {
    let placed: Vec<_> = sheet
        .front
        .placements
        .iter()
        .filter(|p| p.source.is_some() || p.folio.is_some())
        .collect();
    if signatures.is_empty() {
        let mut out: Vec<Rect> = Vec::new();
        for p in placed {
            if !out.contains(&p.trim_rect) {
                out.push(p.trim_rect);
            }
        }
        return out;
    }
    signatures
        .iter()
        .filter_map(|sig| {
            placed
                .iter()
                .filter(|p| {
                    p.logical_page
                        .is_some_and(|id| sig.pages.contains(&Some(id)))
                })
                .map(|p| p.trim_rect)
                .reduce(Rect::union)
        })
        .collect()
}

/// The fold scheme of the sheet: that of its first signature, otherwise the one of the
/// layout's signature generator.
fn fold_scheme<'a>(
    input: &ExportInput<'a>,
    key: &SheetKey,
    signatures: &[&SigInfo],
) -> Option<&'a FoldScheme> {
    let from_signature = signatures
        .iter()
        .find_map(|s| s.fold_scheme.as_ref())
        .and_then(|id| input.library.fold_schemes.get(id));
    from_signature.or_else(|| {
        let layout = input.job.layouts.iter().find(|l| l.id == key.layout)?;
        match &layout.generator {
            Generator::Signature { scheme, .. } => input.library.fold_schemes.get(scheme),
            _ => None,
        }
    })
}

/// A fold as `[ /Axis position /Direction ]`: `/Vertical` or `/Horizontal`, the distance of
/// the fold line from the left or lower edge of the stack at that time in points, and
/// `/Over` or `/Under`. `size` is the width and height of the stack before the fold; it is
/// updated to the size after the fold.
fn fold_proc(fold: &Fold, size: &mut (f64, f64)) -> String {
    let vertical = fold.axis == FoldAxis::V;
    let extent = if vertical { size.0 } else { size.1 };
    let at = match fold.at {
        FoldPosition::Fraction { value } => value * extent,
        FoldPosition::Absolute { offset } => offset.to_pt(),
    };
    let folded = at.max(extent - at);
    if vertical {
        size.0 = folded;
    } else {
        size.1 = folded;
    }
    let direction = match fold.direction {
        FoldDirection::Over => "/Over",
        FoldDirection::Under => "/Under",
    };
    format!(
        "[ {} {} {direction} ]",
        if vertical { "/Vertical" } else { "/Horizontal" },
        pt(at)
    )
}

/// The PPF file of one sheet. A sheet that is not in the imposed job gives no bytes.
#[must_use]
pub fn sheet(input: &ExportInput<'_>, key: &SheetKey) -> Export {
    let Some(sheet) = input.imposed.sheets.iter().find(|s| s.id == *key) else {
        return Export::default();
    };
    let mut gaps = Gaps::new("CIP3 PPF 3.0");
    let location = IssueLoc::Sheet {
        layout: key.layout,
        index: key.index,
    };
    let signatures: Vec<&SigInfo> = input
        .imposed
        .signature_plan
        .iter()
        .filter(|s| s.sheet == *key)
        .collect();
    let (producer, _) = agent(input.producer);

    let mut out = String::new();
    out.push_str("%!PS-Adobe-3.0\n%%CIP3-File Version 3.0\nCIP3BeginSheet\n");
    put(&mut out, "CIP3AdmJobName", &ps_string(&input.job.meta.name));
    put(
        &mut out,
        "CIP3AdmJobCode",
        &ps_string(&input.job.meta.order_number),
    );
    put(&mut out, "CIP3AdmMake", &ps_string(producer));
    put(&mut out, "CIP3AdmSoftware", &ps_string(input.producer));
    put(
        &mut out,
        "CIP3AdmCreationTime",
        &ps_string(&iso8601(input.context)),
    );
    put(
        &mut out,
        "CIP3AdmSheetName",
        &ps_string(&sheet_label(input.job, key)),
    );
    put(&mut out, "CIP3AdmPSExtent", &rect_array(sheet.paper_rect));
    put(
        &mut out,
        "CIP3AdmPaperExtent",
        &rect_array(sheet.paper_rect),
    );
    put(
        &mut out,
        "CIP3AdmPaperTrf",
        &array(&[1.0, 0.0, 0.0, 1.0, sheet.paper_rect.x0, sheet.paper_rect.y0]),
    );
    let paper = input
        .job
        .layouts
        .iter()
        .find(|l| l.id == key.layout)
        .and_then(|l| l.sheet.paper.as_ref())
        .and_then(|id| input.library.papers.get(id));
    match paper {
        Some(paper) => {
            let thickness = to_mm(paper.thickness.leaf_pt(paper.weight_gsm));
            put(&mut out, "CIP3AdmPaperThickness", &fixed(thickness, 3));
            put(
                &mut out,
                "CIP3AdmPaperGrammage",
                &fixed(paper.weight_gsm, 3),
            );
        }
        None => gaps.missing("media", location.clone()),
    }
    put(
        &mut out,
        "CIP3AdmPrintVolume",
        &sheet.run_length.to_string(),
    );

    out.push_str("CIP3BeginFront\nCIP3EndFront\n");
    if sheet.back.is_some() {
        out.push_str("CIP3BeginBack\nCIP3EndBack\n");
    }

    let blocks = pieces(sheet, &signatures);
    out.push_str("CIP3BeginCutData\n");
    let kind = if signatures.is_empty() {
        "Piece"
    } else {
        "Sig"
    };
    for (i, r) in blocks.iter().enumerate() {
        out.push_str("CIP3BeginCutBlock\n");
        put(
            &mut out,
            "CIP3BlockTrf",
            &array(&[1.0, 0.0, 0.0, 1.0, r.x0, r.y0]),
        );
        put(&mut out, "CIP3BlockSize", &array(&[r.width(), r.height()]));
        put(&mut out, "CIP3BlockElementType", "1");
        put(
            &mut out,
            "CIP3BlockName",
            &ps_string(&format!("{kind}{}", i + 1)),
        );
        put(&mut out, "CIP3BlockType", "/CutBlock");
        out.push_str("CIP3EndCutBlock\n");
    }
    out.push_str("CIP3EndCutData\n");

    if let Some(scheme) = fold_scheme(input, key, &signatures) {
        let extent = blocks
            .iter()
            .copied()
            .reduce(Rect::union)
            .unwrap_or(sheet.paper_rect);
        out.push_str("CIP3BeginFoldProcedures\n");
        put(&mut out, "CIP3FoldSheetIn", &rect_array(extent));
        let mut size = (extent.width(), extent.height());
        for fold in &scheme.folds {
            put(&mut out, "CIP3FoldProc", &fold_proc(fold, &mut size));
        }
        out.push_str("CIP3EndFoldProcedures\n");
    }
    out.push_str("CIP3EndSheet\n%%CIP3EndOfFile\n");
    Export {
        bytes: out.into_bytes(),
        issues: gaps.into_issues(),
    }
}

/// One PPF file per sheet: `(<stem>-<SignatureName>-<SheetName>.ppf, file)`, in sheet order.
#[must_use]
pub fn files(input: &ExportInput<'_>, stem: &str) -> Vec<(String, Export)> {
    input
        .imposed
        .sheets
        .iter()
        .map(|s| {
            let name = format!(
                "{stem}-{}-{}.ppf",
                signature_name(input.job, s.id.layout),
                sheet_name(&s.id)
            );
            (name, sheet(input, &s.id))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_are_escaped() {
        assert_eq!(ps_string("plain"), "(plain)");
        assert_eq!(ps_string("a(b)c\\d"), "(a\\(b\\)c\\\\d)");
        assert_eq!(ps_string("Größe"), "(Gr\\303\\266\\303\\237e)");
        assert_eq!(ps_string("ä"), "(\\303\\244)");
        assert_eq!(ps_string("a\nb"), "(a\\012b)");
        assert_eq!(ps_string("~ \u{7f}"), "(~ \\177)");
        assert_eq!(ps_string(""), "()");
    }

    #[test]
    fn folds_halve_the_stack() {
        use spork_model::marks::FoldPart;
        let fold = Fold {
            axis: FoldAxis::V,
            at: FoldPosition::Fraction { value: 0.5 },
            direction: FoldDirection::Under,
            which: FoldPart::First,
        };
        let mut size = (400.0, 300.0);
        assert_eq!(fold_proc(&fold, &mut size), "[ /Vertical 200 /Under ]");
        assert_eq!(size, (200.0, 300.0));
    }
}
