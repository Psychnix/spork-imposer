// SPDX-License-Identifier: GPL-3.0-or-later

//! M1 spike: two source pages with bleed placed as form XObjects on one sheet (plan M1, 6.4).
//!
//! This is spike code. The real composition moves to `spork-pdf` in M3; until then the
//! functions here prove the qpdf path and serve as fixtures for tests and the CI artifact.

use std::fmt::Write as _;
use std::path::Path;

use crate::{Composer, FormBBox, PageSpec, Rect, Result, WriteOptions};

/// 1 mm in PDF points.
pub const MM: f64 = 72.0 / 25.4;
/// Bleed of the spike source pages: 3 mm.
pub const BLEED: f64 = 3.0 * MM;
/// A5 portrait trim size in points.
pub const A5: (f64, f64) = (148.0 * MM, 210.0 * MM);
/// A3 landscape sheet in points.
pub const A3_LANDSCAPE: (f64, f64) = (420.0 * MM, 297.0 * MM);

/// Formats a number for a content stream: rounded to 4 decimals, no trailing zeros
/// (ADR-0016: round only when writing).
#[must_use]
pub fn num(value: f64) -> String {
    let mut s = format!("{value:.4}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" { "0".to_owned() } else { s }
}

/// Media and trim box of a spike source page (A5 with 3 mm bleed on every side).
#[must_use]
pub fn source_boxes() -> (Rect, Rect) {
    let media = Rect::new(0.0, 0.0, A5.0 + 2.0 * BLEED, A5.1 + 2.0 * BLEED);
    let trim = Rect::new(BLEED, BLEED, BLEED + A5.0, BLEED + A5.1);
    (media, trim)
}

/// Writes a two-page source PDF: each page fills its bleed area magenta (the frame that
/// must stay visible after imposition), the trim area white, and marks its page number with
/// a cyan block (page 1 top left, page 2 top right).
///
/// # Errors
/// If qpdf cannot write the file.
pub fn write_bleed_source(path: &Path) -> Result<()> {
    let (media, trim) = source_boxes();
    let mut composer = Composer::new()?;
    for page in 1..=2_u32 {
        let block_x = if page == 1 {
            trim.llx + 10.0 * MM
        } else {
            trim.urx - 40.0 * MM
        };
        let mut content = String::new();
        // Magenta over the whole page, i.e. into the bleed.
        let _ = writeln!(
            content,
            "0 1 0 0 k {} {} {} {} re f",
            num(media.llx),
            num(media.lly),
            num(media.width()),
            num(media.height())
        );
        // White trim area.
        let _ = writeln!(
            content,
            "0 0 0 0 k {} {} {} {} re f",
            num(trim.llx),
            num(trim.lly),
            num(trim.width()),
            num(trim.height())
        );
        // Cyan page marker.
        let _ = writeln!(
            content,
            "1 0 0 0 k {} {} {} {} re f",
            num(block_x),
            num(trim.ury - 40.0 * MM),
            num(30.0 * MM),
            num(30.0 * MM)
        );
        let spec = PageSpec::new(media).with_trim(trim).with_bleed(media);
        composer.add_page(&spec, content.as_bytes(), &[])?;
    }
    composer.write(path, &WriteOptions::default())
}

/// Where a trim box lands on the sheet, and the clip that keeps its bleed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Lower left corner of the trim box on the sheet.
    pub trim_origin: (f64, f64),
    /// Bleed kept around the trim box (the clip path).
    pub bleed: f64,
}

/// Imposes pages 1 and 2 of `source` side by side on an A3 landscape sheet, each with its
/// full 3 mm bleed, and writes `output`. Returns the placements used.
///
/// # Errors
/// If a file cannot be read or written.
pub fn impose_two_up(source: &Path, output: &Path) -> Result<Vec<Placement>> {
    impose_two_up_with(source, output, "")
}

/// Like [`impose_two_up`], with `extra_content` (content stream operators) appended to the
/// sheet's content stream after the placed pages, e.g. marks or a barcode.
///
/// # Errors
/// If a file cannot be read or written.
pub fn impose_two_up_with(
    source: &Path,
    output: &Path,
    extra_content: &str,
) -> Result<Vec<Placement>> {
    let mut composer = Composer::new()?;
    let src = composer.open_source(source)?;
    let gap = 20.0 * MM;
    let left = (A3_LANDSCAPE.0 - 2.0 * A5.0 - gap) / 2.0;
    let bottom = (A3_LANDSCAPE.1 - A5.1) / 2.0;

    let mut content = String::new();
    let mut xobjects = Vec::new();
    let mut placements = Vec::new();
    let names = ["P1", "P2"];
    for (index, name) in names.iter().enumerate() {
        let info = composer.page_info(src, index)?;
        let form = composer.import_page(src, index, FormBBox::MediaBox)?;
        let offset = if index == 0 { 0.0 } else { A5.0 + gap };
        let placement = Placement {
            trim_origin: (left + offset, bottom),
            bleed: BLEED,
        };
        // The form keeps the source coordinates; move its trim origin onto the sheet.
        let tx = placement.trim_origin.0 - info.trim.llx;
        let ty = placement.trim_origin.1 - info.trim.lly;
        let _ = writeln!(
            content,
            "q {} {} {} {} re W n 1 0 0 1 {} {} cm /{} Do Q",
            num(placement.trim_origin.0 - placement.bleed),
            num(placement.trim_origin.1 - placement.bleed),
            num(info.trim.width() + 2.0 * placement.bleed),
            num(info.trim.height() + 2.0 * placement.bleed),
            num(tx),
            num(ty),
            name
        );
        xobjects.push((*name, form));
        placements.push(placement);
    }
    content.push_str(extra_content);
    let sheet = Rect::new(0.0, 0.0, A3_LANDSCAPE.0, A3_LANDSCAPE.1);
    composer.add_page(&PageSpec::new(sheet), content.as_bytes(), &xobjects)?;
    composer.write(
        output,
        &WriteOptions {
            min_pdf_version: "1.6".to_owned(),
        },
    )?;
    Ok(placements)
}

#[cfg(test)]
mod tests {
    use super::num;

    #[test]
    fn numbers_are_rounded_and_trimmed() {
        assert_eq!(num(1.0), "1");
        assert_eq!(num(8.503_937_007_874), "8.5039");
        assert_eq!(num(-0.000_01), "0");
        assert_eq!(num(419.5), "419.5");
    }
}
