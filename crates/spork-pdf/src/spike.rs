// SPDX-License-Identifier: GPL-3.0-or-later

//! M1 spike: the two-up imposition of `spork-qpdf` plus a QR code drawn as a vector path.
//!
//! This is spike code; the real marks and barcode placement come with the composition in M3.

use std::fmt::Write as _;
use std::path::Path;

use spork_barcode::{Hexagon, Options, QrEcc, Symbol, Symbology, encode};
use spork_qpdf::spike::{MM, Placement, impose_two_up_with, num};

/// Imposition with a barcode failed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The payload cannot be encoded.
    #[error("barcode: {0}")]
    Barcode(#[from] spork_barcode::Error),
    /// Reading the source or writing the sheet failed.
    #[error(transparent)]
    Qpdf(#[from] spork_qpdf::Error),
}

/// Bézier control point distance for a quarter circle, relative to the radius.
const KAPPA: f64 = 0.552_284_749_830_793_4;
/// Quiet zone around the spike QR code in modules (ISO/IEC 18004).
const QUIET_MODULES: f64 = 4.0;
/// Width of the spike QR code on the sheet.
const QR_WIDTH: f64 = 15.0 * MM;
/// Distance of the QR code from the left and lower sheet edge.
const QR_MARGIN: f64 = 10.0 * MM;

/// Content stream operators that draw `symbol` in black (`0 0 0 1 k`), wrapped in `q … Q`.
///
/// `(x, y)` is the lower left corner of the symbol on the page and `module` the size of one
/// module in points. The symbol's top left / y down coordinates are converted to PDF's
/// y up. Rectangles, discs and hexagons are filled in one operation, rings are stroked.
/// An empty symbol gives `q\nQ\n`.
#[must_use]
pub fn vector_path(symbol: &Symbol, x: f64, y: f64, module: f64) -> String {
    let px = |sx: f64| x + sx * module;
    let py = |sy: f64| y + (symbol.height - sy) * module;

    let mut fill = String::new();
    for r in &symbol.rects {
        let _ = writeln!(
            fill,
            "{} {} {} {} re",
            num(px(r.x)),
            num(py(r.y + r.height)),
            num(r.width * module),
            num(r.height * module)
        );
    }
    for h in &symbol.hexagons {
        hexagon_path(&mut fill, h, &px, &py);
    }
    for c in symbol.circles.iter().filter(|c| c.ring_width <= 0.0) {
        circle_path(&mut fill, c.x, c.y, c.diameter / 2.0, &px, &py);
    }

    let mut out = String::from("q\n");
    if !fill.is_empty() {
        out.push_str("0 0 0 1 k\n");
        out.push_str(&fill);
        out.push_str("f\n");
    }
    for c in symbol.circles.iter().filter(|c| c.ring_width > 0.0) {
        // Zint's diameter excludes the ring: the stroke is centred on its outer edge less
        // half the width, i.e. the radius grows by half the ring width.
        let radius = c.diameter / 2.0 + c.ring_width / 2.0;
        let _ = writeln!(out, "0 0 0 1 K {} w", num(c.ring_width * module));
        let mut path = String::new();
        circle_path(&mut path, c.x, c.y, radius, &px, &py);
        out.push_str(&path);
        out.push_str("S\n");
    }
    out.push_str("Q\n");
    out
}

fn circle_path(
    out: &mut String,
    cx: f64,
    cy: f64,
    r: f64,
    px: &dyn Fn(f64) -> f64,
    py: &dyn Fn(f64) -> f64,
) {
    let k = KAPPA * r;
    let p = |dx: f64, dy: f64| format!("{} {}", num(px(cx + dx)), num(py(cy + dy)));
    let _ = writeln!(out, "{} m", p(r, 0.0));
    let _ = writeln!(out, "{} {} {} c", p(r, k), p(k, r), p(0.0, r));
    let _ = writeln!(out, "{} {} {} c", p(-k, r), p(-r, k), p(-r, 0.0));
    let _ = writeln!(out, "{} {} {} c", p(-r, -k), p(-k, -r), p(0.0, -r));
    let _ = writeln!(out, "{} {} {} c", p(k, -r), p(r, -k), p(r, 0.0));
    out.push_str("h\n");
}

fn hexagon_path(out: &mut String, h: &Hexagon, px: &dyn Fn(f64) -> f64, py: &dyn Fn(f64) -> f64) {
    // Circumradius of a hexagon from its short diameter; apex at the top for rotation 0,
    // rotation clockwise (y down).
    let radius = h.diameter / 3.0_f64.sqrt();
    for i in 0..6 {
        let angle = (-90.0 + 60.0 * f64::from(i) + f64::from(h.rotation)).to_radians();
        let _ = writeln!(
            out,
            "{} {} {}",
            num(px(h.x + radius * libm::cos(angle))),
            num(py(h.y + radius * libm::sin(angle))),
            if i == 0 { "m" } else { "l" }
        );
    }
    out.push_str("h\n");
}

/// Imposes pages 1 and 2 of `source` two-up (see [`impose_two_up_with`]) and adds a QR code
/// (error correction M) of `payload`, 15 mm wide, as vector path in the white sheet margin
/// at the lower left, 10 mm from the sheet edges. The nearest other content is the bleed of
/// the first page, more than 30 mm away, far beyond the quiet zone of 4 modules.
///
/// # Errors
/// If a file cannot be read or written, or the payload cannot be encoded as QR code.
pub fn impose_two_up_with_qr(
    source: &Path,
    output: &Path,
    payload: &str,
) -> Result<Vec<Placement>, Error> {
    let options = Options {
        qr_ecc: QrEcc::M,
        ..Options::default()
    };
    let symbol = encode(Symbology::Qr, payload.as_bytes(), &options)?;
    let module = QR_WIDTH / symbol.width;
    debug_assert!(QR_MARGIN > QUIET_MODULES * module);
    let content = vector_path(&symbol, QR_MARGIN, QR_MARGIN, module);
    Ok(impose_two_up_with(source, output, &content)?)
}
