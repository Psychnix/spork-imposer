// SPDX-License-Identifier: GPL-3.0-or-later

//! CIP3 PPF 3.0, one file per press sheet, without previews (spec section 5).
//!
//! The file is PostScript text. Keywords without operands (`CIP3BeginSheet`, …) stand on a
//! line of their own; an attribute is defined with the PostScript `def` operator,
//! `/CIP3Key value def`, so a key appears at most once per scope. Strings are PostScript
//! strings in parentheses, arrays are written `[ … ]` and names `/Name`. All lengths are in
//! points (the unit of the PostScript coordinate system), the paper thickness in millimetres
//! and the grammage in g/m².

use std::fmt::Write as _;

use spork_geom::Rect;
use spork_model::imposed::{ImposedSheet, SigInfo};
use spork_model::layout::Generator;
use spork_model::marks::{Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme};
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

/// Defines the attribute `key` as `value`: `/key value def`.
fn put(out: &mut String, key: &str, value: &str) {
    let _ = writeln!(out, "/{key} {value} def");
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

/// The folds of a scheme as one fold procedure: `[ /From travel /To … ]` with one triple per
/// fold, as in the `Fold` element of JDF, which takes them from PPF. `/From` is `/Left` for a
/// vertical fold line and `/Front` (the lower edge) for a horizontal one, `travel` the distance
/// of the fold line from that edge in points, `/To` `/Up` for a valley fold (the left or lower
/// part comes over the other) and `/Down` for a mountain fold. `size` is the width and height of
/// the sheet that enters the folder.
///
/// PPF always moves the left or lower part and keeps the other still; the model keeps the part
/// that `which` does not name. Where the two move different parts, the packet of PPF is the
/// packet of the model turned over the fold line: its frame is mirrored along that axis and
/// looks at the other face, which turns valleys into mountains. `mirrored` keeps track of
/// that for both axes.
fn fold_procedure(folds: &[Fold], size: (f64, f64)) -> String {
    let (mut w, mut h) = size;
    let mut mirrored = (false, false);
    let mut ops = Vec::with_capacity(folds.len());
    for fold in folds {
        let vertical = fold.axis == FoldAxis::V;
        let extent = if vertical { w } else { h };
        let at = match fold.at {
            FoldPosition::Fraction { value } => value * extent,
            FoldPosition::Absolute { offset } => offset.to_pt(),
        };
        let along = if vertical { mirrored.0 } else { mirrored.1 };
        let travel = if along { extent - at } else { at };
        let same_face = mirrored.0 == mirrored.1;
        let valley = (fold.direction == FoldDirection::Over) == same_face;
        ops.push(format!(
            "{} {} {}",
            if vertical { "/Left" } else { "/Front" },
            pt(travel),
            if valley { "/Up" } else { "/Down" }
        ));
        // The model moves the left or lower part with `First`; PPF moves the part that is left
        // or lower in its own frame.
        let same_part = (fold.which == FoldPart::First) != along;
        if !same_part {
            if vertical {
                mirrored.0 = !mirrored.0;
            } else {
                mirrored.1 = !mirrored.1;
            }
        }
        let folded = at.max(extent - at);
        if vertical {
            w = folded;
        } else {
            h = folded;
        }
    }
    format!("[ {} ]", ops.join(" "))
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
    let paper_size = [sheet.paper_rect.width(), sheet.paper_rect.height()];
    put(&mut out, "CIP3AdmPSExtent", &array(&paper_size));
    put(&mut out, "CIP3AdmPaperExtent", &array(&paper_size));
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
        // The sheet that enters the folder is one block of the signature.
        let block = blocks.first().copied().unwrap_or(sheet.paper_rect);
        let size = (block.width(), block.height());
        out.push_str("CIP3BeginFoldProcedures\n");
        put(&mut out, "CIP3FoldSheetIn", &array(&[size.0, size.1]));
        put(
            &mut out,
            "CIP3FoldProc",
            &fold_procedure(&scheme.folds, size),
        );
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

    fn fold(axis: FoldAxis, value: f64, direction: FoldDirection, which: FoldPart) -> Fold {
        Fold {
            axis,
            at: FoldPosition::Fraction { value },
            direction,
            which,
        }
    }

    #[test]
    fn a_fold_of_the_left_part_is_written_as_it_is() {
        let folds = [fold(
            FoldAxis::V,
            0.5,
            FoldDirection::Under,
            FoldPart::First,
        )];
        assert_eq!(
            fold_procedure(&folds, (400.0, 300.0)),
            "[ /Left 200 /Down ]"
        );
        let folds = [
            fold(FoldAxis::H, 0.5, FoldDirection::Over, FoldPart::First),
            fold(FoldAxis::V, 0.5, FoldDirection::Over, FoldPart::First),
        ];
        assert_eq!(
            fold_procedure(&folds, (400.0, 300.0)),
            "[ /Front 150 /Up /Left 200 /Up ]"
        );
    }

    #[test]
    fn moving_the_other_part_turns_the_frame_of_later_folds() {
        // The model folds the right half over and keeps the left half; PPF folds the left
        // half up and keeps the right one, so its packet is the model's turned over: the
        // second fold, 50 pt from the model's left edge, is 150 pt from the fold line and a
        // mountain seen from the other face.
        let folds = [
            fold(FoldAxis::V, 0.5, FoldDirection::Over, FoldPart::Second),
            fold(FoldAxis::V, 0.25, FoldDirection::Over, FoldPart::First),
        ];
        assert_eq!(
            fold_procedure(&folds, (400.0, 300.0)),
            "[ /Left 200 /Up /Left 150 /Down ]"
        );
        // A horizontal fold after it keeps its travel but sees the other face.
        let folds = [
            fold(FoldAxis::V, 0.5, FoldDirection::Over, FoldPart::Second),
            fold(FoldAxis::H, 0.25, FoldDirection::Under, FoldPart::First),
        ];
        assert_eq!(
            fold_procedure(&folds, (400.0, 300.0)),
            "[ /Left 200 /Up /Front 75 /Up ]"
        );
    }

    #[test]
    fn attributes_are_defined_with_def() {
        let mut out = String::new();
        put(&mut out, "CIP3AdmJobName", &ps_string("Job"));
        assert_eq!(out, "/CIP3AdmJobName (Job) def\n");
    }
}
