// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork export-data --registration-test --layout <id>` (spec `cli` 3, `engine-passer` 4):
//! the registration test sheet of a layout as a PDF of two pages.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use spork_model::load_job;

const NOW: &str = "2026-12-09T14:30:00+01:00";

fn run_in(dir: &Path, lang: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_spork"))
        .env_remove("SOURCE_DATE_EPOCH")
        .current_dir(dir)
        .args(["--now", NOW, "--no-user-library", "--lang", lang, "--json"])
        .args(args)
        .output()
        .expect("run spork")
}

fn code(out: &Output) -> i32 {
    out.status.code().expect("exit code")
}

/// A folder with a booklet job `job.spork` whose only layout prints on a digital press
/// (`press`), and the id of that layout.
fn setup(name: &str, press: bool) -> (PathBuf, String) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("registration")
        .join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    spork_qpdf::spike::write_bleed_source(&dir.join("src.pdf")).unwrap();
    let made = run_in(
        &dir,
        "de",
        &[
            "template",
            "apply",
            "template.booklet-saddle",
            "src.pdf",
            "-o",
            "job.spork",
        ],
    );
    assert_eq!(code(&made), 0, "{}", String::from_utf8_lossy(&made.stderr));
    {
        let text = fs::read_to_string(dir.join("job.spork")).unwrap();
        let mut value: Value = serde_json::from_str(&text).unwrap();
        let press = if press {
            Value::String("press.digital-32x45".into())
        } else {
            Value::Null
        };
        value["layouts"][0]["sheet"]["press"] = press;
        fs::write(
            dir.join("job.spork"),
            serde_json::to_string(&value).unwrap(),
        )
        .unwrap();
    }
    let job = load_job(&fs::read_to_string(dir.join("job.spork")).unwrap())
        .expect("job")
        .doc;
    (dir, job.layouts[0].id.to_string())
}

fn pages(path: &Path) -> usize {
    let mut pdf = spork_qpdf::Analyzer::open(path, None).expect("open the PDF");
    pdf.page_count().expect("page count")
}

#[test]
fn the_test_sheet_has_two_pages_and_is_reported() {
    let (dir, layout) = setup("two-pages", true);
    let out = run_in(
        &dir,
        "de",
        &[
            "export-data",
            "job.spork",
            "--registration-test",
            "--layout",
            &layout,
            "-o",
            "passer.pdf",
        ],
    );
    assert_eq!(code(&out), 0, "{}", String::from_utf8_lossy(&out.stderr));
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    let files = answer["files"].as_array().unwrap();
    assert_eq!(files.len(), 1, "{answer}");
    assert_eq!(files[0]["kind"], "pdf");
    assert_eq!(files[0]["pages"], 2);
    assert!(files[0]["path"].as_str().unwrap().ends_with("passer.pdf"));
    assert!(
        fs::read(dir.join("passer.pdf"))
            .unwrap()
            .starts_with(b"%PDF-")
    );
    assert_eq!(pages(&dir.join("passer.pdf")), 2);
}

#[test]
fn the_default_file_is_next_to_the_job_and_the_job_decides_about_existing_files() {
    let (dir, layout) = setup("default-file", true);
    let args = [
        "export-data",
        "job.spork",
        "--registration-test",
        "--layout",
        &layout,
    ];
    assert_eq!(code(&run_in(&dir, "en", &args)), 0);
    assert!(dir.join("job-registration.pdf").is_file());
    // The job overwrites by default: still one file.
    assert_eq!(code(&run_in(&dir, "en", &args)), 0);
    assert!(!dir.join("job-registration-2.pdf").exists());
    // With `number` the next run writes a numbered file.
    let mut numbered = args.to_vec();
    numbered.extend(["--set", "/output/on_conflict=\"number\""]);
    let out = run_in(&dir, "en", &numbered);
    assert_eq!(code(&out), 0, "{}", String::from_utf8_lossy(&out.stderr));
    assert!(dir.join("job-registration-2.pdf").is_file());
}

#[test]
fn the_titles_follow_the_language() {
    let (dir, layout) = setup("titles", true);
    let write = |lang: &str, file: &str| {
        let out = run_in(
            &dir,
            lang,
            &[
                "export-data",
                "job.spork",
                "--registration-test",
                "--layout",
                &layout,
                "-o",
                file,
            ],
        );
        assert_eq!(code(&out), 0, "{}", String::from_utf8_lossy(&out.stderr));
        fs::read(dir.join(file)).unwrap()
    };
    let (de, en) = (write("de", "de.pdf"), write("en", "en.pdf"));
    assert_ne!(de, en, "the two languages give different titles");
}

#[test]
fn wrong_arguments_are_exit_code_2() {
    let (dir, layout) = setup("errors", true);
    let cases: [&[&str]; 5] = [
        // Combined with another export.
        &["--registration-test", "--layout", &layout, "--report"],
        // No layout.
        &["--registration-test"],
        // A layout without the flag.
        &["--layout", &layout, "--report"],
        // Not an id.
        &["--registration-test", "--layout", "nope"],
        // A layout the job does not have: no press.
        &[
            "--registration-test",
            "--layout",
            "00000000-0000-0000-0000-000000000099",
        ],
    ];
    for case in cases {
        let mut args = vec!["export-data", "job.spork"];
        args.extend_from_slice(case);
        let out = run_in(&dir, "en", &args);
        assert_eq!(
            code(&out),
            2,
            "{case:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert!(!dir.join("job-registration.pdf").exists());
}

#[test]
fn a_layout_without_press_has_no_test_sheet() {
    let (dir, layout) = setup("no-press", false);
    let out = run_in(
        &dir,
        "en",
        &[
            "export-data",
            "job.spork",
            "--registration-test",
            "--layout",
            &layout,
        ],
    );
    assert_eq!(code(&out), 2);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("no-press")
            || String::from_utf8_lossy(&out.stdout).contains("no-press")
    );
}
