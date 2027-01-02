// SPDX-License-Identifier: GPL-3.0-or-later

//! Golden tests of the `spork` command line (spec `cli` 7): every command runs through the built
//! program with a fixed `--now`, `--no-user-library` and `--lang de`. Compared with the files in
//! `tests/golden/cli/` are the exit code, the `--json` output on stdout and the SHA-256 of the
//! output files (they are part of the report). Job files hold the folder of the run and PNG
//! files depend on the PDFium build, so their hashes are masked; the size of a PNG stays in the
//! report.
//!
//! Policy, selected with the environment variable `SPORK_SNAPSHOTS` (as in the engine tests):
//!
//! - `update`: the golden file is written and the test passes.
//! - The file is missing: with `require` or `lenient` the test fails with a hint to create it
//!   with `SPORK_SNAPSHOTS=update`; without the variable it is written and the test passes.
//! - The file differs: the test fails, also with `lenient`.
//!
//! Cases that need the generated fixtures (`cargo xtask gen-fixtures`) or PDFium
//! (`cargo xtask fetch-pdfium`, and `spork-render-worker` built) are skipped with a note unless
//! `SPORK_REQUIRE_FIXTURES` or `SPORK_REQUIRE_PDFIUM` is set.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

use serde_json::{Value, json};
use spork_engine::output::{plan_output, press_output};
use spork_engine::{Input, MonoMeasure};
use spork_ipc::Worker;
use spork_ipc::pdf::PROTOCOL;
use spork_library::{Library, LibraryDirs};
use spork_model::analysis::sha256_of;
use spork_model::compose::{ComposeFile, ComposeRequest, ComposeSource};
use spork_model::job::SourceKind;
use spork_model::suggest::SuggestRequest;
use spork_model::{AssetKind, RenderContext, SourceId, load_job, to_file_string};
use spork_pdf::analyze::analyze_with;
use spork_pdf::image::ImageOptions;
use spork_session::compose_in_worker;

const NOW: &str = "2026-12-09T14:30:00+01:00";
/// `NOW` in seconds since 1970 (UTC).
const NOW_SECONDS: i64 = 1_796_823_000;

// ---------------------------------------------------------------------------------------------
// Running the program

fn spork() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_spork"));
    command
        .env_remove("SOURCE_DATE_EPOCH")
        .env_remove("SPORK_RENDER_WORKER")
        .env_remove("SPORK_PDFIUM");
    command
}

fn run_in(dir: &Path, args: &[&str]) -> Output {
    spork()
        .current_dir(dir)
        .args(["--now", NOW, "--no-user-library", "--lang", "de"])
        .args(args)
        .output()
        .expect("run spork")
}

/// The folder a case runs in.
fn run_dir(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("cli-golden")
        .join(name)
}

/// The folder a case runs in, emptied.
fn temp_dir(name: &str) -> PathBuf {
    let dir = run_dir(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/generated")
}

/// A fixture file, or `None` with a note when it is missing (an error with
/// `SPORK_REQUIRE_FIXTURES`).
fn fixture(name: &str) -> Option<PathBuf> {
    let path = fixtures_dir().join(name);
    if path.is_file() {
        return Some(path);
    }
    assert!(
        std::env::var_os("SPORK_REQUIRE_FIXTURES").is_none(),
        "{} is missing: run `cargo xtask gen-fixtures`",
        path.display()
    );
    eprintln!("SKIPPED: fixture {name} is missing (cargo xtask gen-fixtures)");
    None
}

/// The two-page A5 source with bleed that the other tests use.
fn spike(dir: &Path, name: &str) {
    spork_qpdf::spike::write_bleed_source(&dir.join(name)).expect("write source");
}

/// PDFium and the render worker for `render`; `None` with a note when they are missing.
fn render_env() -> Option<(PathBuf, PathBuf)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let library = spork_render::pdfium::dev_library(&root).filter(|p| p.is_file());
    let exe = Path::new(env!("CARGO_BIN_EXE_spork"));
    let worker = exe.with_file_name(format!(
        "spork-render-worker{}",
        std::env::consts::EXE_SUFFIX
    ));
    match library {
        Some(library) if worker.is_file() => Some((worker, library)),
        _ => {
            assert!(
                std::env::var_os("SPORK_REQUIRE_PDFIUM").is_none(),
                "PDFium or spork-render-worker is missing; run `cargo xtask fetch-pdfium` and \
                 build the worker"
            );
            eprintln!("SKIPPED: PDFium or spork-render-worker is missing");
            None
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Cases

/// A step before the command that is compared.
enum Step<'a> {
    /// The generated test source.
    Spike(&'a str),
    /// A generated fixture, copied under `as`.
    Fixture(&'a str, &'a str),
    /// A file with this text.
    Text(&'a str, &'a str),
    /// A command that must succeed.
    Run(&'a [&'a str]),
    /// Removes a file.
    Remove(&'a str),
    /// Replaces text in a file (all occurrences).
    Replace(&'a str, &'a str, &'a str),
}

struct Case<'a> {
    name: &'a str,
    setup: Vec<Step<'a>>,
    args: Vec<&'a str>,
    /// The expected exit code.
    code: i32,
    /// The standard output is compared as its SHA-256 (long texts such as schemas).
    digest_stdout: bool,
    /// The program needs PDFium and the render worker.
    render: bool,
    /// The language of the run.
    lang: &'a str,
}

impl<'a> Case<'a> {
    fn new(name: &'a str, args: &[&'a str]) -> Self {
        Self {
            name,
            setup: Vec::new(),
            args: args.to_vec(),
            code: 0,
            digest_stdout: false,
            render: false,
            lang: "de",
        }
    }

    fn setup(mut self, steps: Vec<Step<'a>>) -> Self {
        self.setup = steps;
        self
    }

    fn code(mut self, code: i32) -> Self {
        self.code = code;
        self
    }

    fn digest(mut self) -> Self {
        self.digest_stdout = true;
        self
    }

    fn render(mut self) -> Self {
        self.render = true;
        self
    }
}

const CSV: &str = "Name;Ort\nAnna;Bonn\nBerta;Köln\nCarl;Ulm\n";

/// Runs the setup and the command, and returns what the golden file records, or `None` when
/// the case is skipped.
fn execute(case: &Case<'_>) -> Option<Value> {
    let dir = temp_dir(case.name);
    let mut render_vars = None;
    if case.render {
        render_vars = Some(render_env()?);
    }
    for step in &case.setup {
        match step {
            Step::Spike(name) => spike(&dir, name),
            Step::Fixture(file, to) => {
                let from = fixture(file)?;
                fs::copy(from, dir.join(to)).expect("copy fixture");
            }
            Step::Text(name, text) => fs::write(dir.join(name), text).expect("write file"),
            Step::Run(args) => {
                let out = run_in(&dir, args);
                assert!(
                    out.status.success(),
                    "setup `{}` failed: {}",
                    args.join(" "),
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            Step::Remove(name) => fs::remove_file(dir.join(name)).expect("remove file"),
            Step::Replace(name, from, to) => {
                let path = dir.join(name);
                let text = fs::read_to_string(&path).expect("read file");
                assert!(text.contains(from), "{name} has no `{from}`");
                fs::write(&path, text.replace(from, to)).expect("write file");
            }
        }
    }
    let mut command = spork();
    command
        .current_dir(&dir)
        .args(["--now", NOW, "--no-user-library", "--lang", case.lang])
        .args(&case.args);
    if let Some((worker, library)) = &render_vars {
        command
            .env("SPORK_RENDER_WORKER", worker)
            .env("SPORK_PDFIUM", library);
    }
    let out = command.output().expect("run spork");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let code = out.status.code().expect("exit code");
    assert_eq!(code, case.code, "{}: stderr:\n{stderr}", case.name);
    let stdout = String::from_utf8_lossy(&out.stdout).replace(&dir.display().to_string(), "<tmp>");
    let stdout = same_on_every_system(&stdout);
    let stdout = if case.digest_stdout {
        let (sha256, bytes) = sha256_of(stdout.as_bytes()).expect("hash");
        json!({ "sha256": sha256, "bytes": bytes })
    } else if case.args.contains(&"--json") {
        let mut value: Value = serde_json::from_str(&stdout)
            .unwrap_or_else(|e| panic!("{}: stdout is not JSON ({e}):\n{stdout}", case.name));
        mask(&mut value);
        value
    } else {
        Value::String(stdout)
    };
    // Nothing the program says may contain the environment.
    assert!(
        !stderr.contains("SOURCE_DATE_EPOCH") || case.code != 0,
        "{}: {stderr}",
        case.name
    );
    Some(json!({ "exit_code": code, "stdout": stdout }))
}

/// The texts Windows gives for system errors, as the golden files hold them (from Linux).
fn same_on_every_system(text: &str) -> String {
    if !cfg!(windows) {
        return text.to_owned();
    }
    text.replace(
        "The system cannot find the file specified.",
        "No such file or directory",
    )
    .replace(
        "The system cannot find the path specified.",
        "No such file or directory",
    )
}

/// Hides what depends on the machine: the hashes of job files and XJDF packages (they name
/// the folder of the run) and of PNG files (they depend on the PDFium build). Paths of written
/// files use `/` as on Linux; Windows writes `\`.
fn mask(value: &mut Value) {
    if let Some(files) = value.get_mut("files").and_then(Value::as_array_mut) {
        for file in files {
            if let Some(path) = file.get_mut("path")
                && let Some(text) = path.as_str()
            {
                *path = json!(text.replace('\\', "/"));
            }
            let kind = file.get("kind").and_then(Value::as_str).unwrap_or("");
            if matches!(kind, "job" | "png" | "zip")
                && let Some(entry) = file.as_object_mut()
            {
                entry.insert("sha256".into(), json!("<varies>"));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Comparison

fn golden_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join("cli")
        .join(format!("{name}.json"))
}

fn write_golden(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("create golden directory");
    fs::write(path, text).expect("write golden file");
}

fn check(name: &str, actual: &Value) {
    let mut text = serde_json::to_string_pretty(actual).expect("serialize");
    text.push('\n');
    let path = golden_path(name);
    let policy = std::env::var("SPORK_SNAPSHOTS").unwrap_or_default();
    if policy == "update" {
        write_golden(&path, &text);
        return;
    }
    let expected = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            assert!(
                policy != "require" && policy != "lenient",
                "golden file missing; create it with SPORK_SNAPSHOTS=update: {}",
                path.display()
            );
            write_golden(&path, &text);
            eprintln!(
                "WARNING: golden file {} was missing and has been written",
                path.display()
            );
            return;
        }
        Err(e) => panic!("cannot read {}: {e}", path.display()),
    };
    if expected == text {
        return;
    }
    let (mut want, mut got) = (expected.lines(), text.lines());
    let mut line = 0;
    loop {
        line += 1;
        let (w, g) = (want.next(), got.next());
        if w != g {
            panic!(
                "golden file {} differs at line {line}:\n  expected: {}\n  actual:   {}\n\
                 After reviewing the change, rerun with SPORK_SNAPSHOTS=update.",
                path.display(),
                w.unwrap_or("<end of file>"),
                g.unwrap_or("<end of file>"),
            );
        }
        if w.is_none() {
            panic!(
                "golden file {} differs in line endings or the final newline",
                path.display()
            );
        }
    }
}

fn golden(case: &Case<'_>) {
    if let Some(actual) = execute(case) {
        check(case.name, &actual);
    }
}

/// The steps that make `job.spork` from the test source.
fn booklet_job() -> Vec<Step<'static>> {
    vec![
        Step::Spike("src.pdf"),
        Step::Run(&[
            "template",
            "apply",
            "template.booklet-saddle",
            "src.pdf",
            "-o",
            "job.spork",
        ]),
    ]
}

// ---------------------------------------------------------------------------------------------
// impose

#[test]
fn impose_job() {
    golden(
        &Case::new(
            "impose-job",
            &["--json", "impose", "job.spork", "-o", "out/"],
        )
        .setup(booklet_job()),
    );
}

#[test]
fn impose_one_sheet_for_a_preview() {
    golden(
        &Case::new(
            "impose-sheet",
            &[
                "--json",
                "impose",
                "job.spork",
                "--sheet",
                "1",
                "-o",
                "out/",
            ],
        )
        .setup(booklet_job()),
    );
}

#[test]
fn impose_a_sheet_the_job_does_not_have_is_exit_code_2() {
    golden(
        &Case::new(
            "impose-sheet-too-large",
            &[
                "--json",
                "impose",
                "job.spork",
                "--sheet",
                "99",
                "-o",
                "out/",
            ],
        )
        .setup(booklet_job())
        .code(2),
    );
}

#[test]
fn impose_the_third_of_many_sheets_for_a_preview() {
    golden(
        &Case::new(
            "impose-sheet-of-many",
            &[
                "--json",
                "impose",
                "job.spork",
                "--sheet",
                "3",
                "-o",
                "out/",
            ],
        )
        .setup(vec![
            Step::Fixture("book-1024.pdf", "src.pdf"),
            Step::Run(&[
                "template",
                "apply",
                "template.booklet-saddle",
                "src.pdf",
                "-o",
                "job.spork",
            ]),
        ]),
    );
}

#[test]
fn impose_sheet_counts_the_sheets_of_the_job_whatever_the_order_in_the_files() {
    let Some(source) = fixture("book-1024.pdf") else {
        return;
    };
    let dir = temp_dir("impose-sheet-descending");
    fs::copy(source, dir.join("src.pdf")).expect("copy the source");
    let made = run_in(
        &dir,
        &[
            "template",
            "apply",
            "template.booklet-saddle",
            "src.pdf",
            "-o",
            "job.spork",
        ],
    );
    assert!(made.status.success(), "{made:?}");

    // The bytes of the preview of sheet 3.
    let preview = |folder: &str| {
        let out = run_in(&dir, &["impose", "job.spork", "--sheet", "3", "-o", folder]);
        assert!(out.status.success(), "{out:?}");
        let file = fs::read_dir(dir.join(folder))
            .expect("the output folder")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| path.extension().is_some_and(|e| e == "pdf"))
            .expect("one PDF");
        fs::read(file).expect("read the PDF")
    };
    let ascending = preview("ascending/");

    // Sheets last first in the files: the number of the sheet stays the sheet of the job.
    let text = fs::read_to_string(dir.join("job.spork")).expect("read the job");
    assert_eq!(text.matches("\"output\": {").count(), 1);
    fs::write(
        dir.join("job.spork"),
        text.replace(
            "\"output\": {",
            "\"output\": {\n    \"sheet_order\": \"descending\",",
        ),
    )
    .expect("write the job");
    let descending = preview("descending/");
    // The identifiers follow from the job, and the job changed; the rest is the sheet.
    assert_eq!(without_ids(&ascending), without_ids(&descending));
}

#[test]
fn impose_sheet_is_one_pdf_with_the_front_first_whatever_the_split_and_the_order() {
    let Some(source) = fixture("book-1024.pdf") else {
        return;
    };
    let dir = temp_dir("impose-sheet-split");
    fs::copy(source, dir.join("src.pdf")).expect("copy the source");
    let made = run_in(
        &dir,
        &[
            "template",
            "apply",
            "template.booklet-saddle",
            "src.pdf",
            "-o",
            "job.spork",
        ],
    );
    assert!(made.status.success(), "{made:?}");

    // Every PDF a preview of sheet 2 writes, by name.
    let preview = |folder: &str| {
        let out = run_in(&dir, &["impose", "job.spork", "--sheet", "2", "-o", folder]);
        assert!(out.status.success(), "{out:?}");
        let mut files: Vec<_> = fs::read_dir(dir.join(folder))
            .expect("the output folder")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|e| e == "pdf"))
            .collect();
        files.sort();
        files
            .iter()
            .map(|file| without_ids(&fs::read(file).expect("read the PDF")))
            .collect::<Vec<_>>()
    };
    let plain = preview("plain/");
    assert_eq!(plain.len(), 1);

    // The preview of a sheet is the one file the session hands to the window, front and back
    // in this order: the split and the order of the files of the job do not touch it.
    let text = fs::read_to_string(dir.join("job.spork")).expect("read the job");
    assert_eq!(text.matches("\"output\": {").count(), 1);
    assert_eq!(text.matches("\"split\": \"single\"").count(), 1);
    assert!(
        !text.contains("\"sheet_order\""),
        "the job sets no order yet"
    );
    for (n, (from, to)) in [
        ("\"split\": \"single\"", "\"split\": \"per_side\""),
        ("\"split\": \"single\"", "\"split\": \"fronts_and_backs\""),
        (
            "\"output\": {",
            "\"output\": {\n    \"sheet_order\": \"backs_first\",",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(dir.join("job.spork"), text.replace(from, to)).expect("write the job");
        let found = preview(&format!("out-{n}/"));
        assert_eq!(found.len(), 1, "{to}: {} PDFs", found.len());
        assert!(found[0] == plain[0], "{to}: not the same bytes");
    }
}

/// A PDF with the identifiers blanked that follow from the job (the document and instance
/// ids of the metadata and the trailer id); the lengths stay, so the offsets stay.
fn without_ids(pdf: &[u8]) -> Vec<u8> {
    fn blank_after(pdf: &mut [u8], marker: &[u8], more: impl Fn(u8) -> bool) {
        let mut from = 0;
        while let Some(found) = pdf[from..].windows(marker.len()).position(|w| w == marker) {
            let start = from + found + marker.len();
            let len = pdf[start..].iter().take_while(|b| more(**b)).count();
            pdf[start..start + len].fill(b'#');
            from = start + len;
        }
    }
    let mut out = pdf.to_vec();
    blank_after(&mut out, b"uuid:", |b| b.is_ascii_hexdigit() || b == b'-');
    blank_after(&mut out, b"/ID [", |b| b != b']');
    out
}

#[test]
fn impose_template_with_set() {
    golden(
        &Case::new(
            "impose-template-set",
            &[
                "--json",
                "impose",
                "--template",
                "template.flat-nup",
                "src.pdf",
                "--set",
                "finished=148x210mm",
                "--set",
                "gap=5mm",
                "--set",
                "marks=markset.minimal",
                "-o",
                "out/",
            ],
        )
        .setup(vec![Step::Spike("src.pdf")]),
    );
}

#[test]
fn impose_template_with_fixture() {
    golden(
        &Case::new(
            "impose-template-fixture",
            &[
                "--json",
                "impose",
                "--template",
                "template.booklet-saddle",
                "a5.pdf",
                "-o",
                "out/",
            ],
        )
        .setup(vec![Step::Fixture("a5-bleed3.pdf", "a5.pdf")]),
    );
}

#[test]
fn impose_every_built_in_template() {
    // Each built-in template makes sheets from a matching input.
    for (id, name) in [
        ("template.book-perfect", "impose-book-perfect"),
        ("template.cut-stack", "impose-cut-stack"),
        ("template.flyer-folded", "impose-flyer-folded"),
    ] {
        golden(
            &Case::new(
                name,
                &[
                    "--json",
                    "impose",
                    "--template",
                    id,
                    "src.pdf",
                    "-o",
                    "out/",
                ],
            )
            .setup(vec![Step::Spike("src.pdf")]),
        );
    }
}

#[test]
fn impose_variable_data() {
    golden(
        &Case::new(
            "impose-vdp",
            &[
                "--json",
                "impose",
                "job.spork",
                "--set",
                "/layouts/0/variable_data=true",
                "--set",
                "/layouts/0/generator/duplex=true",
                "--set",
                "/layouts/0/sheet/work_style=\"work_and_back\"",
                "--data",
                "adressen.csv",
                "-o",
                "out/",
            ],
        )
        .setup(vec![
            Step::Spike("src.pdf"),
            Step::Text("adressen.csv", CSV),
            Step::Run(&[
                "template",
                "apply",
                "template.cut-stack",
                "src.pdf",
                "-o",
                "job.spork",
            ]),
        ]),
    );
}

#[test]
fn impose_with_job_exports() {
    // `job.exports` switches on JDF, CIP3, SVG cut data and the HTML report; they are written
    // next to the PDF and named by their templates.
    golden(
        &Case::new(
            "impose-job-exports",
            &[
                "--json",
                "impose",
                "job.spork",
                "--set",
                r#"/exports/jdf={"version":"jdf17","file_name":"{job.name}.jdf"}"#,
                "--set",
                r#"/exports/cip3={"file_name":"{job.name}.ppf"}"#,
                "--set",
                r#"/exports/cut_data={"format":"svg","file_name":"{job.name}-cut.svg"}"#,
                "--set",
                r#"/exports/report={"file_name":"{job.name}-bericht.html"}"#,
                "-o",
                "out/",
            ],
        )
        .setup(booklet_job()),
    );
}

#[test]
fn impose_with_a_source_dir_names_the_sources_there_in_the_ticket() {
    // A service moves the inputs after the run and the ticket with the outputs: the ticket names
    // each source where it will lie, by absolute path, not relative to the folder it is written
    // in.
    let dir = temp_dir("impose-source-dir");
    spike(&dir, "src.pdf");
    let made = run_in(
        &dir,
        &[
            "template",
            "apply",
            "template.booklet-saddle",
            "src.pdf",
            "-o",
            "job.spork",
        ],
    );
    assert!(made.status.success(), "{made:?}");
    let done = dir.join("done");
    let done_arg = done.display().to_string();
    let output = run_in(
        &dir,
        &[
            "impose",
            "job.spork",
            "--set",
            r#"/exports/jdf={"version":"jdf17","file_name":"t.jdf"}"#,
            "--source-dir",
            &done_arg,
            "-o",
            "out/",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let ticket = fs::read_to_string(dir.join("out/t.jdf")).expect("ticket");
    // Absolute and in the folder given; the URL encoding of the rest of the path does not
    // matter here.
    assert!(
        ticket.contains("URL=\"file:///") || ticket.contains("URL=\"file://"),
        "{ticket}"
    );
    assert!(ticket.contains("/done/src.pdf\""), "{ticket}");
    assert!(!ticket.contains("\"../src.pdf\""), "{ticket}");
}

// ---------------------------------------------------------------------------------------------
// export-data

#[test]
fn export_data_every_format() {
    golden(
        &Case::new(
            "export-data-all",
            &[
                "--json",
                "export-data",
                "job.spork",
                "--jdf",
                "--xjdf",
                "--cip3",
                "--cut-csv",
                "--cut-dxf",
                "--cut-svg",
                "--cut-plan",
                "--report",
                "--report-html",
                "--proof-reader",
                "--proof-scheme",
                "--proof-dummy",
                "-o",
                "out/",
            ],
        )
        .setup(booklet_job()),
    );
}

#[test]
fn export_data_xjdf_package() {
    // One file: `-o` names it, its folder is created.
    golden(
        &Case::new(
            "export-data-xjdf-zip",
            &[
                "--json",
                "export-data",
                "job.spork",
                "--xjdf-zip",
                "--jdf-version",
                "2.1",
                "-o",
                "out/paket.zip",
            ],
        )
        .setup(booklet_job()),
    );
    let package =
        fs::read(run_dir("export-data-xjdf-zip").join("out/paket.zip")).expect("read package");
    let contains = |name: &str| package.windows(name.len()).any(|w| w == name.as_bytes());
    assert!(package.starts_with(b"PK\x03\x04"), "no ZIP file");
    assert!(contains("job.xjdf") && contains("Broschüre.pdf"));
}

#[test]
fn export_data_without_a_format_is_exit_code_2() {
    golden(
        &Case::new(
            "export-data-none",
            &["--json", "export-data", "job.spork", "-o", "out/"],
        )
        .setup(booklet_job())
        .code(2),
    );
}

// ---------------------------------------------------------------------------------------------
// info, suggest, render

#[test]
fn info() {
    golden(&Case::new("info", &["--json", "info", "src.pdf"]).setup(vec![Step::Spike("src.pdf")]));
}

#[test]
fn suggest() {
    golden(
        &Case::new(
            "suggest",
            &[
                "--json",
                "suggest",
                "src.pdf",
                "--product",
                "booklet",
                "--finished",
                "A5",
                "--binding",
                "saddle",
                "--top",
                "2",
            ],
        )
        .setup(vec![Step::Spike("src.pdf")]),
    );
}

#[test]
fn suggest_apply_writes_a_job_that_imposes() {
    golden(
        &Case::new(
            "suggest-apply",
            &[
                "--json",
                "suggest",
                "src.pdf",
                "--product",
                "booklet",
                "--finished",
                "A5",
                "--binding",
                "saddle",
                "--top",
                "1",
                "--apply",
                "1",
                "-o",
                "sug.spork",
            ],
        )
        .setup(vec![Step::Spike("src.pdf")]),
    );
    // The saved job imposes.
    let dir = temp_dir("suggest-apply-impose");
    spike(&dir, "src.pdf");
    let out = run_in(
        &dir,
        &[
            "suggest",
            "src.pdf",
            "--product",
            "booklet",
            "--finished",
            "A5",
            "--binding",
            "saddle",
            "--top",
            "1",
            "--apply",
            "1",
            "-o",
            "sug.spork",
        ],
    );
    assert!(out.status.success());
    let out = run_in(&dir, &["impose", "sug.spork", "-o", "out/"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn render_page_and_sheet() {
    golden(
        &Case::new(
            "render-pdf",
            &[
                "--json", "render", "src.pdf", "--page", "2", "--dpi", "36", "-o", "page.png",
            ],
        )
        .setup(vec![Step::Spike("src.pdf")])
        .render(),
    );
    golden(
        &Case::new(
            "render-sheet",
            &[
                "--json",
                "render",
                "job.spork",
                "--sheet",
                "1",
                "--side",
                "back",
                "--dpi",
                "18",
                "-o",
                "sheet.png",
            ],
        )
        .setup(booklet_job())
        .render(),
    );
}

#[test]
fn render_refuses_images_beyond_the_limit() {
    let dir = temp_dir("render-limit");
    spike(&dir, "src.pdf");
    let out = run_in(
        &dir,
        &["render", "src.pdf", "--dpi", "5000", "-o", "big.png"],
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(!dir.join("big.png").exists());
}

// ---------------------------------------------------------------------------------------------
// validate

#[test]
fn validate_ok() {
    golden(&Case::new("validate-ok", &["--json", "validate", "job.spork"]).setup(booklet_job()));
}

#[test]
fn validate_warning_fails_with_fail_on() {
    golden(
        &Case::new(
            "validate-warning",
            &["--json", "validate", "job.spork", "--fail-on", "warning"],
        )
        .setup(vec![
            Step::Spike("src.pdf"),
            Step::Run(&[
                "template",
                "apply",
                "template.cut-stack",
                "src.pdf",
                "-o",
                "job.spork",
            ]),
        ])
        .code(1),
    );
}

#[test]
fn validate_error() {
    // The job names a page that the source does not have.
    let mut setup = booklet_job();
    setup.push(Step::Replace(
        "job.spork",
        "\"page_index\": 1",
        "\"page_index\": 7",
    ));
    golden(
        &Case::new("validate-error", &["--json", "validate", "job.spork"])
            .setup(setup)
            .code(1),
    );
}

#[test]
fn validate_template() {
    golden(&Case::new(
        "validate-template",
        &["--json", "validate", "template.flyer-folded"],
    ));
}

// ---------------------------------------------------------------------------------------------
// template, library, schema

#[test]
fn template_list_show_apply() {
    golden(&Case::new("template-list", &["--json", "template", "list"]));
    golden(&Case::new(
        "template-show",
        &["--json", "template", "show", "template.booklet-saddle"],
    ));
    golden(&Case::new(
        "template-apply",
        &[
            "--json",
            "template",
            "apply",
            "template.cut-stack",
            "--set",
            "cols=4",
            "--set",
            "rows=5",
            "-o",
            "stack.spork",
        ],
    ));
}

#[test]
fn library_list_import_export() {
    golden(&Case::new(
        "library-list",
        &["--json", "library", "list", "--kind", "press"],
    ));
    golden(&Case::new(
        "library-list-text",
        &["library", "list", "--kind", "template"],
    ));
    // Built-in names in the language of the run (release.md 9).
    golden(&Case {
        lang: "en",
        ..Case::new(
            "library-list-text-en",
            &["library", "list", "--kind", "template"],
        )
    });
    golden(&Case::new(
        "library-export",
        &[
            "--json",
            "library",
            "export",
            "press.offset-50x70",
            "template.flat-nup",
            "-o",
            "exp/",
        ],
    ));
    golden(
        &Case::new(
            "library-import",
            &[
                "--json",
                "library",
                "import",
                "exp/press.offset-50x70.json",
                "--layer",
                "team:team",
            ],
        )
        .setup(vec![Step::Run(&[
            "library",
            "export",
            "press.offset-50x70",
            "-o",
            "exp/",
        ])]),
    );
    // An id that exists in the layer needs --replace.
    golden(
        &Case::new(
            "library-import-exists",
            &[
                "--json",
                "library",
                "import",
                "exp/press.offset-50x70.json",
                "--layer",
                "team:team",
            ],
        )
        .setup(vec![
            Step::Run(&["library", "export", "press.offset-50x70", "-o", "exp/"]),
            Step::Run(&[
                "library",
                "import",
                "exp/press.offset-50x70.json",
                "--layer",
                "team:team",
            ]),
        ])
        .code(2),
    );
}

#[test]
fn schema() {
    for kind in ["job", "template", "asset", "hotfolders", "sidecar"] {
        let name = format!("schema-{kind}");
        golden(&Case::new(&name, &["schema", kind]).digest());
    }
    golden(&Case::new("schema-unknown", &["--json", "schema", "nothing"]).code(2));
}

#[test]
fn schema_session_prints_the_message_schema() {
    let dir = temp_dir("schema-session");
    let out = spork()
        .current_dir(&dir)
        .args(["schema", "session"])
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(0));
    let value: Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(value["title"], "Spork Imposer session messages");
}

#[test]
fn hotfolder_run_refuses_a_configuration_with_errors() {
    golden(
        &Case::new(
            "hotfolder",
            &[
                "--json",
                "hotfolder",
                "run",
                "x.toml",
                "--address",
                "run/h.sock",
            ],
        )
        .setup(vec![Step::Text("x.toml", "schema_version = \"one\"\n")])
        .code(1),
    );
}

// ---------------------------------------------------------------------------------------------
// exit codes 1 to 3

#[test]
fn exit_code_1_findings_fail_the_run() {
    golden(
        &Case::new("exit-1", &["--json", "impose", "job.spork", "-o", "out/"])
            .setup({
                let mut setup = booklet_job();
                setup.push(Step::Remove("src.pdf"));
                setup
            })
            .code(1),
    );
}

#[test]
fn exit_code_2_input_cannot_be_used() {
    golden(&Case::new("exit-2", &["--json", "impose", "missing.spork"]).code(2));
}

#[test]
fn exit_code_3_existing_file_with_fail() {
    let mut setup = booklet_job();
    setup.push(Step::Run(&["impose", "job.spork", "-o", "out/"]));
    golden(
        &Case::new(
            "exit-3",
            &[
                "--json",
                "impose",
                "job.spork",
                "-o",
                "out/",
                "--on-conflict",
                "fail",
            ],
        )
        .setup(setup)
        .code(3),
    );
}

#[test]
fn conflicts_number_and_overwrite() {
    let dir = temp_dir("conflict");
    spike(&dir, "src.pdf");
    let apply = [
        "template",
        "apply",
        "template.booklet-saddle",
        "src.pdf",
        "-o",
        "job.spork",
    ];
    assert!(run_in(&dir, &apply).status.success());
    for _ in 0..2 {
        let out = run_in(&dir, &["impose", "job.spork", "-o", "out/"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let names: Vec<String> = fs::read_dir(dir.join("out"))
        .expect("out")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert!(!names.is_empty());
    let out = run_in(
        &dir,
        &[
            "impose",
            "job.spork",
            "-o",
            "out/",
            "--on-conflict",
            "number",
        ],
    );
    assert!(out.status.success());
    let after = fs::read_dir(dir.join("out")).expect("out").count();
    assert_eq!(after, names.len() + 1, "{names:?}");
    let out = run_in(
        &dir,
        &[
            "impose",
            "job.spork",
            "-o",
            "out/",
            "--on-conflict",
            "overwrite",
        ],
    );
    assert!(out.status.success());
    assert_eq!(fs::read_dir(dir.join("out")).expect("out").count(), after);
}

// ---------------------------------------------------------------------------------------------
// The CLI writes the same bytes as the worker

fn pdf_worker(cwd: &Path) -> Worker {
    let mut command = Command::new(env!("CARGO_BIN_EXE_spork"));
    command.args(["__worker", "pdf"]).current_dir(cwd);
    Worker::spawn(command, PROTOCOL).expect("spawn pdf worker")
}

#[test]
fn impose_is_bit_identical_to_the_worker() {
    let dir = temp_dir("bit-identical");
    spike(&dir, "src.pdf");
    let apply = run_in(
        &dir,
        &[
            "template",
            "apply",
            "template.booklet-saddle",
            "src.pdf",
            "-o",
            "job.spork",
        ],
    );
    assert!(apply.status.success());
    let out = run_in(&dir, &["--json", "impose", "job.spork", "-o", "out/"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).expect("json");
    let files = report["files"].as_array().expect("files");
    assert_eq!(files.len(), 1);
    let relative_output = files[0]["path"].as_str().expect("path").to_owned();
    let cli_bytes = fs::read(dir.join(&relative_output)).expect("pdf");

    // The worker runs in a folder of its own with the same relative paths: the ids in the file
    // come from the request, so that the paths must read the same.
    let other = temp_dir("bit-identical-worker");
    fs::copy(dir.join("src.pdf"), other.join("src.pdf")).expect("copy source");
    fs::create_dir_all(other.join("out")).expect("out folder");

    // The same job through the engine and the PDF worker, as the app does it.
    let job = load_job(&fs::read_to_string(dir.join("job.spork")).expect("job"))
        .expect("load job")
        .doc;
    let mut analyses = BTreeMap::new();
    let mut sources = Vec::new();
    for source in &job.sources {
        let path = dir.join(source.path_rel.as_deref().expect("relative path"));
        let analysis =
            spork_pdf::analyze::analyze(&path, None, &mut |_, _| true).expect("analysis");
        analyses.insert(source.id, analysis.meta.clone());
        sources.push(ComposeSource {
            id: source.id,
            path: source.path_rel.clone().expect("relative path"),
            kind: SourceKind::Pdf,
            fallback_dpi: None,
            analysis,
        });
    }
    let context = RenderContext {
        now: NOW_SECONDS,
        utc_offset_minutes: 60,
        user: String::new(),
        host: String::new(),
    };
    let metas: BTreeMap<SourceId, _> = analyses;
    let plan = spork_engine::plan(&Input {
        job: &job,
        sources: &metas,
        library: &job.overrides,
        context: &context,
        measure: Arc::new(MonoMeasure),
        mark_files: &BTreeMap::new(),
        records: None,
    });
    let imposed = plan.impose();
    let planned = plan_output(&plan.outlines(), &job.output, &|s| {
        press_output(&job, &job.overrides, s.id.layout)
    });
    assert_eq!(planned.len(), 1);
    let request = ComposeRequest {
        title: job.meta.name.clone(),
        producer: format!("Spork Imposer {}", env!("CARGO_PKG_VERSION")),
        context,
        settings: job.output.clone(),
        sources,
        sheets: imposed.sheets,
        files: vec![ComposeFile {
            path: relative_output.clone(),
            pages: planned[0].pages.clone(),
            content: planned[0].key.content,
            header: None,
        }],
        output_intent: None,
        cut_layer: false,
    };
    let mut worker = pdf_worker(&other);
    compose_in_worker(&mut worker, &request, &BTreeMap::new(), &mut |_, _| true)
        .expect("compose in worker");
    assert!(worker.shutdown().expect("shutdown").success());
    let worker_bytes = fs::read(other.join(&relative_output)).expect("worker pdf");
    assert!(
        cli_bytes == worker_bytes,
        "the CLI wrote {} bytes, the worker {}; they must be identical",
        cli_bytes.len(),
        worker_bytes.len()
    );
}

// ---------------------------------------------------------------------------------------------
// Properties of the output that are not golden files

#[test]
fn json_goes_to_stdout_and_text_to_stderr() {
    let dir = temp_dir("streams");
    spike(&dir, "src.pdf");
    let out = run_in(&dir, &["--json", "info", "src.pdf"]);
    assert!(out.status.success());
    let value: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON object");
    assert_eq!(value["command"], "info");
    assert_eq!(value["ok"], true);
}

#[test]
fn the_hidden_worker_command_is_not_listed() {
    let out = spork().arg("--help").output().expect("run");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("impose"));
    assert!(!text.contains("__worker"));
}

#[test]
fn a_bad_time_is_an_input_error() {
    let dir = temp_dir("bad-time");
    let out = spork()
        .current_dir(&dir)
        .args(["--now", "gestern", "schema", "job"])
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(2));
}

// ---------------------------------------------------------------------------------------------
// `auto_layout`, `--dry-run` and `--pages` (spec `hotfolder` 13, H1 and H2)

const FLAT_NUP: &str =
    include_str!("../../../resources/library/templates/template.flat-nup.spork-template");

/// A copy of `template.flat-nup` with `auto_layout` switched on, and the business card.
fn auto_layout_setup() -> Vec<Step<'static>> {
    vec![
        Step::Fixture("business-card.pdf", "card.pdf"),
        Step::Text("auto.spork-template", FLAT_NUP),
        Step::Replace(
            "auto.spork-template",
            "\"auto_layout\": false",
            "\"auto_layout\": true",
        ),
    ]
}

/// With the gap of the template (6 mm) the crop marks of every sheet the planning tries do not
/// fit, so the cases that need a suggestion widen it.
const AUTO_GAP: &str = "gap=12mm";

#[test]
fn impose_auto_layout() {
    golden(
        &Case::new(
            "impose-auto-layout",
            &[
                "--json",
                "impose",
                "--template",
                "auto.spork-template",
                "card.pdf",
                "--set",
                AUTO_GAP,
                "-o",
                "out/",
            ],
        )
        .setup(auto_layout_setup()),
    );
}

#[test]
fn impose_auto_layout_without_a_suggestion_is_exit_code_1() {
    golden(
        &Case::new(
            "impose-auto-layout-none",
            &[
                "--json",
                "impose",
                "--template",
                "auto.spork-template",
                "card.pdf",
                "-o",
                "out/",
            ],
        )
        .setup(auto_layout_setup())
        .code(1),
    );
}

/// Runs a command that must succeed and returns its JSON report.
fn report(dir: &Path, args: &[&str]) -> Value {
    let out = run_in(dir, args);
    assert!(
        out.status.success(),
        "`{}` failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("JSON report")
}

fn file_paths(report: &Value) -> Vec<String> {
    report["files"]
        .as_array()
        .expect("files")
        .iter()
        .map(|f| f["path"].as_str().expect("path").replace('\\', "/"))
        .collect()
}

#[test]
fn auto_layout_equals_planning_and_applying_the_first_suggestion() {
    let Some(card) = fixture("business-card.pdf") else {
        return;
    };
    let dir = temp_dir("auto-layout-equivalence");
    fs::copy(card, dir.join("card.pdf")).expect("copy");
    let template = FLAT_NUP.replace("\"auto_layout\": false", "\"auto_layout\": true");
    fs::write(dir.join("auto.spork-template"), template).expect("write");
    let auto = report(
        &dir,
        &[
            "--json",
            "impose",
            "--template",
            "auto.spork-template",
            "card.pdf",
            "--set",
            AUTO_GAP,
            "-o",
            "out/",
        ],
    );

    // The same job without the planning, then planned and applied here.
    report(
        &dir,
        &[
            "--json",
            "template",
            "apply",
            "auto.spork-template",
            "card.pdf",
            "--set",
            AUTO_GAP,
            "-o",
            "job.spork",
        ],
    );
    let mut job = load_job(&fs::read_to_string(dir.join("job.spork")).expect("job"))
        .expect("load")
        .doc;
    let library = Library::load(&LibraryDirs {
        team: Vec::new(),
        user: None,
    });
    let mut presets = job.overrides.clone();
    for kind in [
        AssetKind::Press,
        AssetKind::Paper,
        AssetKind::SheetFormat,
        AssetKind::FoldScheme,
        AssetKind::MarkDef,
        AssetKind::MarkSet,
    ] {
        for entry in library.list(kind) {
            if !presets.contains(&entry.doc.asset_ref()) {
                presets.insert(entry.doc.clone());
            }
        }
    }
    let source = &job.sources[0];
    let analysis = analyze_with(
        &dir.join("card.pdf"),
        None,
        &ImageOptions::default(),
        &mut |_, _| true,
    )
    .expect("analyse");
    let sources = BTreeMap::from([(source.id, analysis.meta)]);
    let part = job.products[0].parts[0].id;
    let base = job.layouts[0].clone();
    let mut request = SuggestRequest::new(part, base.id);
    request.top = 1;
    request.presses = base.sheet.press.iter().cloned().collect();
    request.work_styles = vec![base.sheet.work_style];
    let context = RenderContext {
        now: NOW_SECONDS,
        utc_offset_minutes: 60,
        user: String::new(),
        host: String::new(),
    };
    let suggestions = spork_engine::suggest::suggest(
        &Input {
            job: &job,
            sources: &sources,
            library: &presets,
            context: &context,
            measure: Arc::new(MonoMeasure),
            mark_files: &BTreeMap::new(),
            records: None,
        },
        &request,
    );
    let first = suggestions.list.first().expect("a suggestion");
    assert_ne!(first.layout, base, "the planning changes the layout");
    spork_engine::suggest::apply(&mut job, first);
    let _ = spork_library::embed_snapshots(&mut job, &library);
    fs::write(dir.join("applied.spork"), to_file_string(&job)).expect("write job");
    // Into the same folder: the document ids of a PDF depend on its path.
    fs::remove_dir_all(dir.join("out")).expect("remove the first output");
    let manual = report(&dir, &["--json", "impose", "applied.spork", "-o", "out/"]);

    assert_eq!(auto["files"][0]["sha256"], manual["files"][0]["sha256"]);
    assert_eq!(auto["stats"], manual["stats"]);
}

/// Every file below `dir`.
fn files_below(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).expect("read dir") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            out.extend(files_below(&path));
        }
        out.push(path);
    }
    out.sort();
    out
}

#[test]
fn impose_dry_run() {
    golden(
        &Case::new(
            "impose-dry-run",
            &[
                "--json",
                "impose",
                "--template",
                "template.booklet-saddle",
                "src.pdf",
                "--dry-run",
                "-o",
                "out/",
            ],
        )
        .setup(vec![Step::Spike("src.pdf")]),
    );
}

#[test]
fn dry_run_names_the_files_of_the_real_run_and_writes_nothing() {
    let dir = temp_dir("dry-run-equivalence");
    spike(&dir, "src.pdf");
    report(
        &dir,
        &[
            "--json",
            "template",
            "apply",
            "template.booklet-saddle",
            "src.pdf",
            "-o",
            "job.spork",
        ],
    );
    // Exports of the job, one PDF per sheet side, and existing files that get numbers.
    let args = [
        "--json",
        "impose",
        "job.spork",
        "--set",
        "/output/split=\"per_side\"",
        "--set",
        "/exports/jdf={\"version\":\"xjdf22\",\"file_name\":\"{job.name}.xjdf\"}",
        "--set",
        "/exports/cip3={\"file_name\":\"{job.name}.ppf\"}",
        "--set",
        "/exports/report={\"file_name\":\"{job.name}-report.html\"}",
        "--on-conflict",
        "number",
        "-o",
        "out/",
    ];
    let dry_args: Vec<&str> = args.iter().copied().chain(["--dry-run"]).collect();
    for round in 0..2 {
        let before = files_below(&dir);
        let dry = report(&dir, &dry_args);
        assert_eq!(
            files_below(&dir),
            before,
            "round {round}: nothing is written"
        );
        assert!(dry["files"][0].get("sha256").is_none());
        let real = report(&dir, &args);
        assert_eq!(file_paths(&dry), file_paths(&real), "round {round}");
        let kinds = |r: &Value| -> Vec<Value> {
            r["files"]
                .as_array()
                .expect("files")
                .iter()
                .map(|f| json!([f["kind"], f["pages"]]))
                .collect()
        };
        assert_eq!(kinds(&dry), kinds(&real), "round {round}");
    }

    // Without --json the names are printed, one per line.
    let out = run_in(&dir, &["impose", "job.spork", "--dry-run", "-o", "fresh/"]);
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout).replace('\\', "/");
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(text.starts_with("fresh/") && text.trim_end().ends_with(".pdf"));
    assert!(!dir.join("fresh").exists());
}

#[test]
fn dry_run_counts_the_planned_pdfs_when_an_export_takes_their_name() {
    let dir = temp_dir("dry-run-shared-name");
    spike(&dir, "src.pdf");
    report(
        &dir,
        &[
            "--json",
            "template",
            "apply",
            "template.booklet-saddle",
            "src.pdf",
            "-o",
            "job.spork",
        ],
    );
    let args = |conflict: &'static str| {
        vec![
            "--json",
            "impose",
            "job.spork",
            "--set",
            "/output/file_name=\"result.pdf\"",
            "--set",
            "/exports/report={\"file_name\":\"result.pdf\"}",
            "--on-conflict",
            conflict,
            "-o",
            "out/",
        ]
    };
    // Numbered: the report takes the next free name after the PDF, as in the real run.
    let numbered = args("number");
    let dry_args: Vec<&str> = numbered.iter().copied().chain(["--dry-run"]).collect();
    let dry = report(&dir, &dry_args);
    let names = file_paths(&dry);
    assert_eq!(names.len(), 2, "{names:?}");
    assert_ne!(names[0], names[1], "{names:?}");
    let real = report(&dir, &numbered);
    assert_eq!(names, file_paths(&real));

    // Fail: the dry run fails where the real run would, in a fresh folder.
    let failing = args("fail");
    let mut dry_args: Vec<&str> = failing.iter().copied().chain(["--dry-run"]).collect();
    let at = dry_args.iter().position(|a| *a == "out/").expect("out");
    dry_args[at] = "fresh/";
    let out = run_in(&dir, &dry_args);
    assert_eq!(
        out.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(!dir.join("fresh").exists());
}

fn pages_case<'a>(name: &'a str, pages: &'a str) -> Case<'a> {
    Case::new(
        name,
        &[
            "--json",
            "impose",
            "--template",
            "template.booklet-saddle",
            "book.pdf",
            "--pages",
            pages,
            "-o",
            "out/",
        ],
    )
    .setup(vec![Step::Fixture("book-1024.pdf", "book.pdf")])
}

#[test]
fn impose_selected_pages() {
    golden(&pages_case("impose-pages", "book.pdf=1-4"));
}

#[test]
fn impose_pages_of_an_unknown_file_or_a_bad_range_is_exit_code_2() {
    golden(&pages_case("impose-pages-unknown-file", "other.pdf=1-4").code(2));
    golden(&pages_case("impose-pages-bad-range", "book.pdf=1-4,").code(2));
    golden(&pages_case("impose-pages-out-of-range", "book.pdf=2000").code(2));
}

#[test]
fn selected_pages_are_what_the_template_distributes() {
    let Some(book) = fixture("book-1024.pdf") else {
        return;
    };
    let dir = temp_dir("pages-selection");
    fs::copy(book, dir.join("book.pdf")).expect("copy");
    let impose = |pages: &str, out: &str| {
        report(
            &dir,
            &[
                "--json",
                "impose",
                "--template",
                "template.booklet-saddle",
                "book.pdf",
                "--pages",
                pages,
                "-o",
                out,
            ],
        )
    };
    let four = impose("book.pdf=1-4", "four/");
    let eight = impose("book.pdf=1-8", "eight/");
    let later = impose("book.pdf=5-8", "later/");
    // Four pages of a saddle booklet are one sheet with two sides, eight are two.
    assert_eq!(four["stats"]["sheets"], 1);
    assert_eq!(four["stats"]["sides"], 2);
    assert_eq!(four["stats"]["blank_pages"], 0);
    assert_eq!(eight["stats"]["sheets"], 2);
    // The same number of other pages is another output.
    assert_eq!(later["stats"]["sheets"], 1);
    assert_ne!(four["files"][0]["sha256"], later["files"][0]["sha256"]);
}

#[test]
fn pages_need_a_template() {
    let dir = temp_dir("pages-without-template");
    let out = run_in(&dir, &["impose", "job.spork", "--pages", "a.pdf=1"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--template"));
}
