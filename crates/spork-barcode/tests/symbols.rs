// SPDX-License-Identifier: GPL-3.0-or-later

//! Encoding tests for the vector output of libzint, including a cross-check of the QR
//! modules against an independent implementation.

use qrcodegen::{Mask, QrCode, QrCodeEcc, QrSegment, Version};
use spork_barcode::{Error, Options, QrEcc, Symbol, Symbology, encode};

const PAYLOAD: &[u8] = b"SPORK1;doc=spike;p=1;n=1";

fn assert_inside(symbol: &Symbol) {
    assert!(!symbol.rects.is_empty());
    for r in &symbol.rects {
        assert!(r.width > 0.0 && r.height > 0.0, "empty rect {r:?}");
        assert!(
            r.x >= 0.0 && r.y >= 0.0,
            "rect left of or above symbol: {r:?}"
        );
        assert!(r.x + r.width <= symbol.width, "rect right of symbol: {r:?}");
        assert!(r.y + r.height <= symbol.height, "rect below symbol: {r:?}");
    }
}

#[test]
fn qr_version_1_is_21_modules() {
    let symbol = encode(Symbology::Qr, b"HELLO", &Options::default()).expect("encode");
    assert!((symbol.width - 21.0).abs() < 1e-9, "width {}", symbol.width);
    assert!(
        (symbol.height - 21.0).abs() < 1e-9,
        "height {}",
        symbol.height
    );
    assert_inside(&symbol);
    assert!(symbol.circles.is_empty() && symbol.hexagons.is_empty());
}

#[test]
fn qr_of_the_spike_payload_stays_in_bounds() {
    let symbol = encode(Symbology::Qr, PAYLOAD, &Options::default()).expect("encode");
    assert!((symbol.width - symbol.height).abs() < 1e-9);
    assert!(symbol.width >= 21.0);
    assert_inside(&symbol);
}

#[test]
fn encoding_is_deterministic() {
    for symbology in [Symbology::Qr, Symbology::DataMatrix, Symbology::Code128] {
        let a = encode(symbology, PAYLOAD, &Options::default()).expect("first");
        let b = encode(symbology, PAYLOAD, &Options::default()).expect("second");
        assert_eq!(a, b, "{symbology:?}");
    }
}

#[test]
fn code128_has_the_requested_height() {
    let options = Options {
        bar_height: 30.0,
        ..Options::default()
    };
    let symbol = encode(Symbology::Code128, b"abc123", &options).expect("encode");
    assert!(symbol.width > 0.0);
    assert!(
        (symbol.height - 30.0).abs() < 1e-9,
        "height {}",
        symbol.height
    );
    assert_inside(&symbol);
}

#[test]
fn data_matrix_is_square() {
    let symbol = encode(Symbology::DataMatrix, b"abc", &Options::default()).expect("encode");
    assert!((symbol.width - symbol.height).abs() < 1e-9);
    assert!(
        (symbol.width - 10.0).abs() < 1e-9,
        "10 x 10 is the smallest ECC 200"
    );
    assert_inside(&symbol);
}

#[test]
fn invalid_input_is_an_error() {
    let options = Options::default();
    for symbology in [Symbology::Qr, Symbology::DataMatrix, Symbology::Code128] {
        let err = encode(symbology, b"", &options).expect_err("empty payload");
        assert!(
            matches!(&err, Error::Zint(text) if !text.is_empty()),
            "{err:?}"
        );
    }
    // Oversized payloads exceed the capacity of the symbology.
    let too_long = vec![b'a'; 5000];
    assert!(encode(Symbology::Code128, &too_long, &options).is_err());
    assert!(encode(Symbology::DataMatrix, &vec![b'a'; 5000], &options).is_err());
}

/// Rasterises the rectangles of a QR symbol into a module grid.
fn grid_of(symbol: &Symbol) -> Vec<Vec<bool>> {
    let size = symbol.width.round() as usize;
    let mut grid = vec![vec![false; size]; size];
    for r in &symbol.rects {
        for (v, value) in [r.x, r.y, r.width, r.height].into_iter().enumerate() {
            assert!(
                (value - value.round()).abs() < 1e-9,
                "rect[{v}] not on the module grid"
            );
        }
        let (x0, x1) = (r.x.round() as usize, (r.x + r.width).round() as usize);
        let (y0, y1) = (r.y.round() as usize, (r.y + r.height).round() as usize);
        for row in &mut grid[y0..y1] {
            row[x0..x1].fill(true);
        }
    }
    grid
}

#[test]
fn qr_matches_an_independent_encoder() {
    // Lower case only, so both encoders pick the byte mode for the whole payload.
    let text = "spork;doc=spike;page=front";
    for (ours, theirs) in [
        (QrEcc::L, QrCodeEcc::Low),
        (QrEcc::M, QrCodeEcc::Medium),
        (QrEcc::Q, QrCodeEcc::Quartile),
        (QrEcc::H, QrCodeEcc::High),
    ] {
        for mask in [0_u8, 3, 7] {
            let options = Options {
                qr_ecc: ours,
                qr_mask: Some(mask),
                ..Options::default()
            };
            let symbol = encode(Symbology::Qr, text.as_bytes(), &options).expect("encode");
            let segments = [QrSegment::make_bytes(text.as_bytes())];
            let reference = QrCode::encode_segments_advanced(
                &segments,
                theirs,
                Version::MIN,
                Version::MAX,
                Some(Mask::new(mask)),
                false,
            )
            .expect("reference encode");
            let grid = grid_of(&symbol);
            assert_eq!(
                grid.len(),
                reference.size() as usize,
                "{ours:?} mask {mask}"
            );
            for (y, row) in grid.iter().enumerate() {
                for (x, &dark) in row.iter().enumerate() {
                    assert_eq!(
                        dark,
                        reference.get_module(x as i32, y as i32),
                        "{ours:?} mask {mask} module ({x}, {y})"
                    );
                }
            }
        }
    }
}

#[test]
fn retail_and_stacked_symbologies_encode() {
    let options = Options::default();
    // Module widths of the retail codes without quiet zones: guards plus 7 modules a digit.
    for (symbology, data, width) in [
        (Symbology::Ean13, &b"400638133393"[..], Some(95.0)),
        (Symbology::Ean8, b"9638507", Some(67.0)),
        (Symbology::UpcA, b"03600029145", Some(95.0)),
        (Symbology::Code39, b"SPORK-1", None),
        (Symbology::Itf14, b"1234567890123", None),
        (Symbology::Pdf417, b"Spork Imposer", None),
        (Symbology::Aztec, b"Spork Imposer", None),
    ] {
        let symbol = encode(symbology, data, &options).expect("encode");
        assert!(!symbol.rects.is_empty(), "{symbology:?}");
        if let Some(w) = width {
            assert!(
                (symbol.width - w).abs() < 1e-9,
                "{symbology:?}: {}",
                symbol.width
            );
        }
        assert_eq!(
            symbology.is_linear(),
            !matches!(symbology, Symbology::Pdf417 | Symbology::Aztec)
        );
        assert_inside(&symbol);
    }
    // Retail codes take digits only.
    assert!(encode(Symbology::Ean13, b"ABC", &options).is_err());
    // A zint number gives the same symbol as the named symbology.
    assert_eq!(
        encode(Symbology::Zint(20), b"abc123", &options).expect("zint 20"),
        encode(Symbology::Code128, b"abc123", &options).expect("code 128")
    );
}
