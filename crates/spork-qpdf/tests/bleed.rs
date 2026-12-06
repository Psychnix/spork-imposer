// SPDX-License-Identifier: GPL-3.0-or-later

//! M1 spike acceptance: two source pages with bleed as form XObjects on one sheet;
//! the output passes qpdf's check, keeps the bleed and is byte-identical on rerun.

use std::fs;
use std::path::PathBuf;

use spork_qpdf::spike::{self, BLEED};
use spork_qpdf::{Composer, check_file};

fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn two_pages_with_bleed_on_one_sheet() {
    let dir = temp_dir("bleed-spike");
    let source = dir.join("source.pdf");
    let output = dir.join("sheet.pdf");

    spike::write_bleed_source(&source).expect("write source");
    let source_check = check_file(&source).expect("check source");
    assert!(source_check.is_clean(), "source: {}", source_check.output);

    let placements = spike::impose_two_up(&source, &output).expect("impose");
    assert_eq!(placements.len(), 2);

    let report = check_file(&output).expect("check output");
    assert!(report.is_clean(), "qpdf --check: {}", report.output);

    // The forms must cover the whole source page including bleed (plan 6.4), not the trim box
    // qpdf would choose on its own.
    let (media, trim) = spike::source_boxes();
    let mut composer = Composer::new().expect("composer");
    let out = composer.open_source(&output).expect("open output");
    assert_eq!(composer.page_count(out).expect("pages"), 1);
    for name in ["P1", "P2"] {
        let bbox = composer.xobject_bbox(out, 0, name).expect("bbox");
        for (got, want) in [
            (bbox.llx, media.llx),
            (bbox.lly, media.lly),
            (bbox.urx, media.urx),
            (bbox.ury, media.ury),
        ] {
            assert!(
                (got - want).abs() < 1e-4,
                "{name} /BBox {bbox:?} must be the MediaBox {media:?}"
            );
        }
        assert!(bbox.width() > trim.width() + 2.0 * BLEED - 1e-4);
    }
    assert!(
        composer
            .take_source_warnings(out)
            .expect("warnings")
            .is_empty()
    );
}

#[test]
fn output_is_deterministic() {
    let dir = temp_dir("bleed-determinism");
    let source = dir.join("source.pdf");
    spike::write_bleed_source(&source).expect("write source");
    let a = dir.join("a.pdf");
    let b = dir.join("b.pdf");
    spike::impose_two_up(&source, &a).expect("impose a");
    spike::impose_two_up(&source, &b).expect("impose b");
    assert_eq!(fs::read(&a).expect("read a"), fs::read(&b).expect("read b"));
}

#[test]
fn damaged_input_is_an_error_not_a_crash() {
    let dir = temp_dir("bleed-damaged");
    let path = dir.join("broken.pdf");
    fs::write(&path, b"%PDF-1.7\nthis is not a pdf").expect("write");
    let mut composer = Composer::new().expect("composer");
    assert!(composer.open_source(&path).is_err());
}
