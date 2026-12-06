// SPDX-License-Identifier: GPL-3.0-or-later

//! Writing the output never damages a source: qpdf reads source streams lazily while it
//! writes, so the output goes to a partial file first and replaces the destination only
//! after a complete write.

use std::fs;
use std::path::{Path, PathBuf};

use spork_qpdf::spike;
use spork_qpdf::{Error, check_file};

fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn file_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("read dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn output_that_is_a_source_is_refused() {
    let dir = temp_dir("output-is-source");
    fs::create_dir_all(dir.join("sub")).expect("create sub dir");
    let source = dir.join("source.pdf");
    spike::write_bleed_source(&source).expect("write source");
    let original = fs::read(&source).expect("read source");

    // The same file under its own name and under another spelling.
    for output in [
        source.clone(),
        dir.join("sub").join("..").join("source.pdf"),
    ] {
        let err = spike::impose_two_up(&source, &output).expect_err("must refuse");
        assert!(matches!(err, Error::OutputIsSource(_)), "{err}");
        assert!(
            fs::read(&source).expect("read source") == original,
            "source changed"
        );
    }
    assert_eq!(file_names(&dir), ["source.pdf", "sub"]);
}

#[test]
fn output_linked_to_a_source_leaves_the_source_intact() {
    let dir = temp_dir("output-hard-link");
    let source = dir.join("source.pdf");
    let link = dir.join("sheet.pdf");
    spike::write_bleed_source(&source).expect("write source");
    let original = fs::read(&source).expect("read source");
    fs::hard_link(&source, &link).expect("hard link");

    match spike::impose_two_up(&source, &link) {
        Ok(_) => {
            let report = check_file(&link).expect("check output");
            assert!(report.is_clean(), "qpdf --check: {}", report.output);
        }
        // Windows may refuse to replace a name of a file that is still open.
        Err(e) if cfg!(windows) => eprintln!("hard link not replaced: {e}"),
        Err(e) => panic!("impose onto a hard link: {e}"),
    }
    assert!(
        fs::read(&source).expect("read source") == original,
        "source changed"
    );
    let report = check_file(&source).expect("check source");
    assert!(report.is_clean(), "qpdf --check: {}", report.output);
    assert_eq!(file_names(&dir), ["sheet.pdf", "source.pdf"]);
}

#[test]
fn failed_write_leaves_neither_output_nor_partial_file() {
    let dir = temp_dir("output-failed");
    let source = dir.join("source.pdf");
    spike::write_bleed_source(&source).expect("write source");
    // The destination is a directory: the write succeeds, replacing it fails.
    let output = dir.join("sheet.pdf");
    fs::create_dir(&output).expect("create dir");
    fs::write(output.join("keep.txt"), b"keep").expect("write keep");

    assert!(spike::impose_two_up(&source, &output).is_err());
    assert_eq!(file_names(&dir), ["sheet.pdf", "source.pdf"]);
    assert_eq!(file_names(&output), ["keep.txt"]);
}
