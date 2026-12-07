// SPDX-License-Identifier: GPL-3.0-or-later

//! M1 spike with a QR code: the two-up sheet carries a vector QR code, passes qpdf's check
//! and is byte-identical on rerun.

use std::fs;
use std::path::PathBuf;

use spork_barcode::{Rect, Symbol};
use spork_pdf::spike::{impose_two_up_with_qr, vector_path};
use spork_qpdf::check_file;
use spork_qpdf::spike::write_bleed_source;

const PAYLOAD: &str = "SPORK1;doc=spike;p=1;n=1";

fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn sheet_with_vector_qr_is_valid_and_reproducible() {
    let dir = temp_dir("qr-spike");
    let source = dir.join("source.pdf");
    let sheet = dir.join("sheet.pdf");
    let again = dir.join("sheet-again.pdf");

    write_bleed_source(&source).expect("write source");
    let placements = impose_two_up_with_qr(&source, &sheet, PAYLOAD).expect("impose");
    assert_eq!(placements.len(), 2);
    let report = check_file(&sheet).expect("check sheet");
    assert!(report.is_clean(), "sheet: {}", report.output);

    impose_two_up_with_qr(&source, &again, PAYLOAD).expect("impose again");
    assert_eq!(
        fs::read(&sheet).expect("read sheet"),
        fs::read(&again).expect("read again"),
        "output must be byte-identical"
    );
    // Without a QR code the file is smaller: the vector path really is in the content.
    let plain = dir.join("plain.pdf");
    spork_qpdf::spike::impose_two_up(&source, &plain).expect("plain");
    assert_ne!(fs::read(&sheet).unwrap(), fs::read(&plain).unwrap());
}

#[test]
fn vector_path_flips_y_and_scales() {
    let symbol = Symbol {
        width: 2.0,
        height: 2.0,
        rects: vec![
            Rect {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            },
            Rect {
                x: 1.0,
                y: 1.0,
                width: 1.0,
                height: 1.0,
            },
        ],
        circles: Vec::new(),
        hexagons: Vec::new(),
    };
    assert_eq!(
        vector_path(&symbol, 10.0, 20.0, 2.5),
        "q\n0 0 0 1 k\n10 22.5 2.5 2.5 re\n12.5 20 2.5 2.5 re\nf\nQ\n"
    );
}

#[test]
fn empty_symbol_draws_nothing() {
    let symbol = Symbol {
        width: 1.0,
        height: 1.0,
        rects: Vec::new(),
        circles: Vec::new(),
        hexagons: Vec::new(),
    };
    assert_eq!(vector_path(&symbol, 0.0, 0.0, 1.0), "q\nQ\n");
}
