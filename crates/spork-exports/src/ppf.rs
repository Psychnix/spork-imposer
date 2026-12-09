// SPDX-License-Identifier: GPL-3.0-or-later

//! CIP3 PPF 3.0, one file per press sheet, without previews (spec section 5).
//!
//! The file is PostScript text. After the two lines that identify it comes the third header
//! line of PPF 3.0, `%` and four bytes above 127, so that transfer programs treat the file as
//! binary. Keywords without operands (`CIP3BeginSheet`, …) stand on a line of their own; an
//! attribute is defined with the PostScript `def` operator, `/CIP3Key value def`, so a key
//! appears at most once per scope. The administration data stand in the sheet; the cut blocks
//! and the fold procedures in the front surface, as the structure rules of PPF 3.0 place them
//! (`Sheet ::= Surface?, Surface?` and `Surface ::= …, CutData?, FoldProcedures?, …`).
//!
//! Strings are PostScript strings in parentheses: plain ASCII as it is, any other text in
//! UTF-16 with the byte order mark, the form PPF defines for Unicode. Arrays are written
//! `[ … ]` and names `/Name`. Numbers without a unit are points, the unit of the PostScript
//! coordinate system; the paper thickness carries the unit `mm`, the grammage is in g/m².

use std::collections::BTreeSet;
use std::fmt::Write as _;

use spork_geom::Rect;
use spork_model::imposed::{ImposedSheet, SigInfo};
use spork_model::layout::Generator;
use spork_model::marks::{Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme};
use spork_model::{IssueLoc, LayoutId, SheetKey};

use crate::names::{sheet_label, sheet_name, signature_name};
use crate::num::{fixed, pdf_date, pt, to_mm};
use crate::{Export, ExportInput, Gaps};

/// The two lines that identify a PPF file and the third one that marks it as binary.
const HEADER: &[u8] = b"%!PS-Adobe-3.0\n%%CIP3-File Version 3.0\n%\xE2\xE3\xCF\xD3\n";

/// The process colours under the names PPF requires for them, in printing order.
const PROCESS: [&str; 4] = ["Cyan", "Magenta", "Yellow", "Black"];

/// A PostScript string: parentheses around the text, `(`, `)` and `\` escaped, control
/// characters and every byte above 126 as `\ooo` octal. A text with a character beyond ASCII
/// is written in UTF-16 (big-endian) after the byte order mark `\376\377`.
#[must_use]
pub fn ps_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('(');
    if text.is_ascii() {
        for byte in text.bytes() {
            push_byte(&mut out, byte);
        }
    } else {
        push_byte(&mut out, 0xFE);
        push_byte(&mut out, 0xFF);
        for unit in text.encode_utf16() {
            for byte in unit.to_be_bytes() {
                push_byte(&mut out, byte);
            }
        }
    }
    out.push(')');
    out
}

fn push_byte(out: &mut String, byte: u8) {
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

/// A cut block: its frame on the sheet and the fold scheme of the signature it carries.
struct Block<'a> {
    rect: Rect,
    scheme: Option<&'a FoldScheme>,
}

/// The blocks of one sheet: one per signature on the sheet, or one per distinct front trim.
fn blocks<'a>(
    input: &ExportInput<'a>,
    sheet: &ImposedSheet,
    signatures: &[&SigInfo],
) -> Vec<Block<'a>> {
    let placed: Vec<_> = sheet
        .front
        .placements
        .iter()
        .filter(|p| p.source.is_some() || p.folio.is_some())
        .collect();
    if signatures.is_empty() {
        let mut out: Vec<Block<'a>> = Vec::new();
        for p in placed {
            if !out.iter().any(|b| b.rect == p.trim_rect) {
                out.push(Block {
                    rect: p.trim_rect,
                    scheme: None,
                });
            }
        }
        return out;
    }
    let layout_scheme = layout_scheme(input, sheet.id.layout);
    signatures
        .iter()
        .filter_map(|sig| {
            let rect = placed
                .iter()
                .filter(|p| {
                    p.logical_page
                        .is_some_and(|id| sig.pages.contains(&Some(id)))
                })
                .map(|p| p.trim_rect)
                .reduce(Rect::union)?;
            let scheme = sig
                .fold_scheme
                .as_ref()
                .and_then(|id| input.library.fold_schemes.get(id))
                .or(layout_scheme);
            Some(Block { rect, scheme })
        })
        .collect()
}

/// The fold scheme of the layout's signature generator, for signatures that name none.
fn layout_scheme<'a>(input: &ExportInput<'a>, layout: LayoutId) -> Option<&'a FoldScheme> {
    let layout = input.job.layouts.iter().find(|l| l.id == layout)?;
    match &layout.generator {
        Generator::Signature { scheme, .. } => input.library.fold_schemes.get(scheme),
        _ => None,
    }
}

/// A fold procedure of the sheet: the folds of one scheme on a block of one size.
struct Procedure<'a> {
    name: String,
    scheme: &'a FoldScheme,
    size: (f64, f64),
}

/// The fold procedures the blocks refer to, one per scheme and block size, in block order;
/// `refs[i]` is the index of block *i*'s procedure. A procedure is named after the id of its
/// scheme as a PostScript name (letters, digits, `.`, `-` and `_`; any other character becomes
/// `_`), with `-2`, `-3`, … for further sizes of the same scheme.
fn procedures<'a>(blocks: &[Block<'a>]) -> (Vec<Procedure<'a>>, Vec<Option<usize>>) {
    let mut out: Vec<Procedure<'a>> = Vec::new();
    let mut refs = Vec::with_capacity(blocks.len());
    let same = |a: (f64, f64), b: (f64, f64)| pt(a.0) == pt(b.0) && pt(a.1) == pt(b.1);
    for block in blocks {
        let Some(scheme) = block.scheme else {
            refs.push(None);
            continue;
        };
        let size = (block.rect.width(), block.rect.height());
        if let Some(i) = out
            .iter()
            .position(|p| p.scheme.id == scheme.id && same(p.size, size))
        {
            refs.push(Some(i));
            continue;
        }
        let base = ps_name(scheme.id.as_str());
        let mut name = base.clone();
        let mut n = 2;
        while out.iter().any(|p| p.name == name) {
            name = format!("{base}-{n}");
            n += 1;
        }
        refs.push(Some(out.len()));
        out.push(Procedure { name, scheme, size });
    }
    (out, refs)
}

/// `id` as the text of a PostScript name.
fn ps_name(id: &str) -> String {
    let name: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if name.is_empty() {
        "Fold".to_owned()
    } else {
        name
    }
}

/// The folds of a scheme as the steps of a PPF fold procedure, `[ travel /From /To Fold … ]`.
/// `size` is the width and height of the block that enters the folder.
///
/// PPF folds in a frame tied to the sheet lay: its front edge is the left edge of the block
/// (x = 0), its left edge the lower one (y = 0). `/Front` folds along a vertical line `travel`
/// points right of the left edge of the packet, `/Left` along a horizontal line `travel` points
/// above its lower edge. The part between that edge and the fold line moves: `/Up` over the
/// rest (towards the viewer of the front, a valley fold) and `/Down` under it (a mountain
/// fold). After each step the origin moves to the lower left corner of the packet.
///
/// PPF thus always moves the left or lower part and keeps the other still; the model keeps the
/// part that `which` does not name. Where the two move different parts, the packet of PPF is
/// the packet of the model turned over the fold line: its frame is mirrored along that axis and
/// looks at the other face, which turns valleys into mountains. `mirrored` keeps track of that
/// for both axes.
fn fold_steps(folds: &[Fold], size: (f64, f64)) -> String {
    let (mut w, mut h) = size;
    let mut mirrored = (false, false);
    let mut steps = Vec::with_capacity(folds.len());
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
        steps.push(format!(
            "{} {} {} Fold",
            pt(travel),
            if vertical { "/Front" } else { "/Left" },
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
    format!("[ {} ]", steps.join(" "))
}

/// `[ (Cyan) (Magenta) (Yellow) (Black) … ]`: the process colours, then the spot colours of the
/// source pages on both sides of the sheet, sorted by name. The names `All` and `None` of PDF
/// are no inks; a slash, which PPF does not allow in a separation name, becomes `-`.
fn separation_names(input: &ExportInput<'_>, sheet: &ImposedSheet) -> String {
    let mut spots: BTreeSet<String> = BTreeSet::new();
    for side in std::iter::once(&sheet.front).chain(sheet.back.as_ref()) {
        for page in side.placements.iter().filter_map(|p| p.source.as_ref()) {
            let Some(meta) = input
                .sources
                .get(&page.source)
                .and_then(|m| m.pages.get(page.page_index as usize))
            else {
                continue;
            };
            for name in &meta.spot_colors {
                let name = name.replace('/', "-");
                if !PROCESS.contains(&name.as_str()) && name != "All" && name != "None" {
                    spots.insert(name);
                }
            }
        }
    }
    let names: Vec<String> = PROCESS
        .iter()
        .map(|s| ps_string(s))
        .chain(spots.iter().map(|s| ps_string(s)))
        .collect();
    format!("[ {} ]", names.join(" "))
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

    let mut out = String::from("CIP3BeginSheet\n");
    put(&mut out, "CIP3AdmJobName", &ps_string(&input.job.meta.name));
    let meta = &input.job.meta;
    if !meta.order_number.is_empty() {
        put(&mut out, "CIP3AdmJobCode", &ps_string(&meta.order_number));
    }
    if !meta.customer.is_empty() {
        put(&mut out, "CIP3AdmCustomer", &ps_string(&meta.customer));
    }
    put(&mut out, "CIP3AdmSoftware", &ps_string(input.producer));
    put(
        &mut out,
        "CIP3AdmCreationTime",
        &ps_string(&pdf_date(input.context)),
    );
    put(
        &mut out,
        "CIP3AdmSheetName",
        &ps_string(&sheet_label(input.job, key)),
    );
    let paper_size = [sheet.paper_rect.width(), sheet.paper_rect.height()];
    put(&mut out, "CIP3AdmPSExtent", &array(&paper_size));
    put(&mut out, "CIP3AdmPaperExtent", &array(&paper_size));
    // From the PostScript coordinate system of the sheet to the one of the paper.
    put(
        &mut out,
        "CIP3AdmPaperTrf",
        &array(&[
            1.0,
            0.0,
            0.0,
            1.0,
            -sheet.paper_rect.x0,
            -sheet.paper_rect.y0,
        ]),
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
            put(
                &mut out,
                "CIP3AdmPaperThickness",
                &format!("{} mm", fixed(thickness, 3)),
            );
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
    put(
        &mut out,
        "CIP3AdmSeparationNames",
        &separation_names(input, sheet),
    );

    out.push_str("CIP3BeginFront\n");
    let blocks = blocks(input, sheet, &signatures);
    let (procedures, refs) = procedures(&blocks);
    out.push_str("CIP3BeginCutData\n");
    let kind = if signatures.is_empty() {
        "Piece"
    } else {
        "Sig"
    };
    for (i, (block, procedure)) in blocks.iter().zip(&refs).enumerate() {
        let r = block.rect;
        out.push_str("CIP3BeginCutBlock\n");
        put(
            &mut out,
            "CIP3BlockTrf",
            &array(&[1.0, 0.0, 0.0, 1.0, r.x0, r.y0]),
        );
        put(&mut out, "CIP3BlockSize", &array(&[r.width(), r.height()]));
        put(&mut out, "CIP3BlockElementType", "/CutElement");
        put(
            &mut out,
            "CIP3BlockName",
            &ps_string(&format!("{kind}{}", i + 1)),
        );
        put(&mut out, "CIP3BlockType", "/CutBlock");
        if let Some(p) = procedure {
            put(
                &mut out,
                "CIP3BlockFoldingProcedure",
                &format!("/{}", procedures[*p].name),
            );
        }
        out.push_str("CIP3EndCutBlock\n");
    }
    out.push_str("CIP3EndCutData\n");
    if !procedures.is_empty() {
        out.push_str("CIP3BeginFoldProcedures\n");
        for p in &procedures {
            let _ = writeln!(out, "/{} <<", p.name);
            let _ = writeln!(out, "  /CIP3FoldDescription {}", ps_string(&p.scheme.name));
            let _ = writeln!(out, "  /CIP3FoldSheetIn {}", array(&[p.size.0, p.size.1]));
            let _ = writeln!(
                out,
                "  /CIP3FoldProc {}",
                fold_steps(&p.scheme.folds, p.size)
            );
            out.push_str(">> def\n");
        }
        out.push_str("CIP3EndFoldProcedures\n");
    }
    out.push_str("CIP3EndFront\n");
    if sheet.back.is_some() {
        out.push_str("CIP3BeginBack\nCIP3EndBack\n");
    }
    out.push_str("CIP3EndSheet\n%%CIP3EndOfFile\n");
    let mut bytes = HEADER.to_vec();
    bytes.extend_from_slice(out.as_bytes());
    Export {
        bytes,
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
        // Beyond ASCII: UTF-16 after the byte order mark, surrogate pairs included, and
        // parentheses among the bytes escaped.
        assert_eq!(
            ps_string("Größe"),
            "(\\376\\377\\000G\\000r\\000\\366\\000\\337\\000e)"
        );
        assert_eq!(ps_string("ä"), "(\\376\\377\\000\\344)");
        assert_eq!(ps_string("\u{128}"), "(\\376\\377\\001\\()");
        assert_eq!(ps_string("\u{1F600}"), "(\\376\\377\\330=\\336\\000)");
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
    fn a_fold_of_the_left_or_lower_part_is_written_as_it_is() {
        let folds = [fold(
            FoldAxis::V,
            0.5,
            FoldDirection::Under,
            FoldPart::First,
        )];
        assert_eq!(
            fold_steps(&folds, (400.0, 300.0)),
            "[ 200 /Front /Down Fold ]"
        );
        let folds = [
            fold(FoldAxis::H, 0.5, FoldDirection::Over, FoldPart::First),
            fold(FoldAxis::V, 0.5, FoldDirection::Over, FoldPart::First),
        ];
        assert_eq!(
            fold_steps(&folds, (400.0, 300.0)),
            "[ 150 /Left /Up Fold 200 /Front /Up Fold ]"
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
            fold_steps(&folds, (400.0, 300.0)),
            "[ 200 /Front /Up Fold 150 /Front /Down Fold ]"
        );
        // A horizontal fold after it keeps its travel but sees the other face.
        let folds = [
            fold(FoldAxis::V, 0.5, FoldDirection::Over, FoldPart::Second),
            fold(FoldAxis::H, 0.25, FoldDirection::Under, FoldPart::First),
        ];
        assert_eq!(
            fold_steps(&folds, (400.0, 300.0)),
            "[ 200 /Front /Up Fold 75 /Left /Up Fold ]"
        );
    }

    /// A point of the flat block after folding: its place in the packet, its layer counted
    /// from the bottom, and whether the front of the block faces up there.
    #[derive(Clone, Copy, Debug)]
    struct Sample {
        x: f64,
        y: f64,
        z: i64,
        up: bool,
    }

    /// Points of a block folded step by step, written independently of `fold_steps`.
    struct Packet {
        points: Vec<Sample>,
        size: (f64, f64),
        layers: i64,
    }

    impl Packet {
        /// A grid of points on the flat block, off the lines at halves, thirds and tenths.
        fn flat(size: (f64, f64)) -> Self {
            let (nx, ny) = (24_u32, 20_u32);
            let points = (0..nx)
                .flat_map(|i| {
                    (0..ny).map(move |j| Sample {
                        x: (f64::from(i) + 0.37) / f64::from(nx) * size.0,
                        y: (f64::from(j) + 0.37) / f64::from(ny) * size.1,
                        z: 0,
                        up: true,
                    })
                })
                .collect();
            Self {
                points,
                size,
                layers: 1,
            }
        }

        /// Folds along the vertical (`vertical`) or horizontal line `at`: the part before it
        /// (`first`) or after it moves over the rest (`over`, towards the viewer) or under it;
        /// then the origin moves to the lower left corner of the packet.
        fn fold(&mut self, vertical: bool, at: f64, first: bool, over: bool) {
            let extent = if vertical { self.size.0 } else { self.size.1 };
            let layers = self.layers;
            for p in &mut self.points {
                let c = if vertical { &mut p.x } else { &mut p.y };
                assert!(
                    (*c - at).abs() > 1e-3,
                    "a point on the fold line {c} {at} {extent}"
                );
                if (*c < at) == first {
                    *c = 2.0 * at - *c;
                    p.up = !p.up;
                    p.z = if over { 2 * layers - 1 - p.z } else { -1 - p.z };
                }
            }
            let (lo, hi) = if first {
                (at, extent.max(2.0 * at))
            } else {
                ((2.0 * at - extent).min(0.0), at)
            };
            for p in &mut self.points {
                let c = if vertical { &mut p.x } else { &mut p.y };
                *c -= lo;
                if !over {
                    p.z += layers;
                }
            }
            if vertical {
                self.size.0 = hi - lo;
            } else {
                self.size.1 = hi - lo;
            }
            self.layers = 2 * layers;
        }

        /// The block folded as the model describes it.
        fn of_model(folds: &[Fold], size: (f64, f64)) -> Self {
            let mut packet = Self::flat(size);
            packet.fold_model(folds);
            packet
        }

        /// Folds the packet as the model describes `folds`.
        fn fold_model(&mut self, folds: &[Fold]) {
            let packet = self;
            for f in folds {
                let vertical = f.axis == FoldAxis::V;
                let extent = if vertical {
                    packet.size.0
                } else {
                    packet.size.1
                };
                let at = match f.at {
                    FoldPosition::Fraction { value } => value * extent,
                    FoldPosition::Absolute { offset } => offset.to_pt(),
                };
                packet.fold(
                    vertical,
                    at,
                    f.which == FoldPart::First,
                    f.direction == FoldDirection::Over,
                );
            }
        }

        /// The block folded by the steps of a PPF procedure, `[ travel /From /To Fold … ]`.
        fn of_ppf(steps: &str, size: (f64, f64)) -> Self {
            let words: Vec<&str> = steps
                .strip_prefix("[ ")
                .and_then(|s| s.strip_suffix(" ]"))
                .expect("steps")
                .split_whitespace()
                .collect();
            let mut packet = Self::flat(size);
            for w in words.chunks(4) {
                assert_eq!(w[3], "Fold", "{steps}");
                let vertical = match w[1] {
                    "/Front" => true,
                    "/Left" => false,
                    other => panic!("edge {other}"),
                };
                let over = match w[2] {
                    "/Up" => true,
                    "/Down" => false,
                    other => panic!("direction {other}"),
                };
                packet.fold(vertical, w[0].parse().expect("travel"), true, over);
            }
            packet
        }

        /// Whether `other` is the same folded paper: equal up to turning the packet over or
        /// round, which mirrors it along x, y or both. Turning it over shows the other face
        /// and reverses the layers.
        fn same_paper(&self, other: &Self) -> bool {
            let near = |u: f64, v: f64| (u - v).abs() <= 0.01;
            if !near(self.size.0, other.size.0)
                || !near(self.size.1, other.size.1)
                || self.layers != other.layers
            {
                return false;
            }
            [(false, false), (true, false), (false, true), (true, true)]
                .into_iter()
                .any(|(mx, my)| {
                    let over = mx != my;
                    self.points.iter().zip(&other.points).all(|(p, q)| {
                        let x = if mx { self.size.0 - p.x } else { p.x };
                        let y = if my { self.size.1 - p.y } else { p.y };
                        let z = if over { self.layers - 1 - p.z } else { p.z };
                        near(x, q.x) && near(y, q.y) && z == q.z && (p.up != over) == q.up
                    })
                })
        }
    }

    fn assert_same_paper(folds: &[Fold], size: (f64, f64)) {
        let steps = fold_steps(folds, size);
        let model = Packet::of_model(folds, size);
        let ppf = Packet::of_ppf(&steps, size);
        assert!(model.same_paper(&ppf), "{folds:?} gives {steps}");
    }

    #[test]
    fn ppf_steps_fold_the_paper_of_every_built_in_scheme() {
        let library = spork_library::Library::builtin();
        let mut n = 0;
        for asset in library.list(spork_model::AssetKind::FoldScheme) {
            let spork_model::Asset::FoldScheme(scheme) = &asset.doc else {
                continue;
            };
            assert_same_paper(&scheme.folds, (841.89, 595.276));
            assert_same_paper(&scheme.folds, (595.276, 841.89));
            n += 1;
        }
        assert!(n >= 9, "{n} schemes");
    }

    #[test]
    fn the_packet_stacks_the_cells_of_every_built_in_scheme_as_the_engine_does() {
        // The engine's simulation is the one the pages are placed by: leaf 0 on top, the front
        // of a cell carrying an odd page where it looks up.
        let library = spork_library::Library::builtin();
        for asset in library.list(spork_model::AssetKind::FoldScheme) {
            let spork_model::Asset::FoldScheme(scheme) = &asset.doc else {
                continue;
            };
            let layout = spork_engine::fold::simulate(scheme, spork_engine::fold::SpineSide::Left)
                .expect("the scheme folds");
            let (cols, rows) = (scheme.grid.cols, scheme.grid.rows);
            let mut packet = Packet::flat((f64::from(cols), f64::from(rows)));
            packet.points = (0..rows)
                .flat_map(|r| {
                    (0..cols).map(move |c| Sample {
                        x: f64::from(c) + 0.5,
                        y: f64::from(r) + 0.5,
                        z: 0,
                        up: true,
                    })
                })
                .collect();
            packet.fold_model(&scheme.folds);
            let mut order: Vec<usize> = (0..packet.points.len()).collect();
            order.sort_by_key(|&i| std::cmp::Reverse(packet.points[i].z));
            for (leaf, &i) in (0_u32..).zip(&order) {
                let cell = &layout.front[i];
                assert_eq!(cell.leaf, leaf, "{}: cell {i}", scheme.id);
                assert_eq!(
                    cell.folio % 2 == 1,
                    packet.points[i].up,
                    "{}: cell {i}",
                    scheme.id
                );
            }
        }
    }

    #[test]
    fn ppf_steps_fold_the_paper_of_any_three_folds() {
        let mut options = Vec::new();
        for axis in [FoldAxis::V, FoldAxis::H] {
            for which in [FoldPart::First, FoldPart::Second] {
                for direction in [FoldDirection::Over, FoldDirection::Under] {
                    for value in [0.5, 0.3, 0.7] {
                        options.push(fold(axis, value, direction, which));
                    }
                    options.push(Fold {
                        axis,
                        at: FoldPosition::Absolute {
                            offset: spork_geom::Length::pt(97.0),
                        },
                        direction,
                        which,
                    });
                }
            }
        }
        for a in &options {
            for b in &options {
                for c in &options {
                    assert_same_paper(&[*a, *b, *c], (400.0, 300.0));
                }
            }
        }
    }

    #[test]
    fn fold_procedure_names_are_postscript_names() {
        assert_eq!(ps_name("fold.single-8"), "fold.single-8");
        assert_eq!(ps_name("my fold/1 (a)"), "my_fold_1__a_");
        assert_eq!(ps_name("Größe"), "Gr__e");
        assert_eq!(ps_name(""), "Fold");
    }

    #[test]
    fn attributes_are_defined_with_def() {
        let mut out = String::new();
        put(&mut out, "CIP3AdmJobName", &ps_string("Job"));
        assert_eq!(out, "/CIP3AdmJobName (Job) def\n");
    }
}
