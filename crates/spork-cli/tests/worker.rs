// SPDX-License-Identifier: GPL-3.0-or-later

//! The CLI as PDF worker process (ADR-0014): protocol, error handling, start-up cost.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use spork_ipc::pdf::{PROTOCOL, Request, Response};
use spork_ipc::{Protocol, Worker};

fn spork() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_spork"));
    command.args(["__worker", "pdf"]);
    command
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn ping_and_page_count() {
    let dir = temp_dir("worker-pages");
    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");

    let mut worker = Worker::spawn(spork(), PROTOCOL).expect("spawn");
    assert!(worker.hello().program.starts_with("spork "));
    let pong: Response = worker.request(&Request::Ping).expect("ping");
    assert_eq!(pong, Response::Pong);
    let pages: Response = worker
        .request(&Request::PageCount {
            path: source.to_string_lossy().into_owned(),
        })
        .expect("page count");
    assert_eq!(pages, Response::PageCount { pages: 2 });
    assert!(worker.shutdown().expect("shutdown").success());
}

/// Reads progress frames until the final answer of an analysis.
fn analysis_answer(
    worker: &mut Worker,
    path: &std::path::Path,
    password: Option<&str>,
) -> (Vec<(u64, u64)>, Response) {
    worker
        .send(&Request::Analyze {
            path: path.to_string_lossy().into_owned(),
            password: password.map(|p| spork_ipc::Password(p.to_owned())),
            fallback_dpi: None,
        })
        .expect("send");
    let mut progress = Vec::new();
    loop {
        match worker.receive::<Response>().expect("receive") {
            Response::Progress { done, total } => progress.push((done, total)),
            other => return (progress, other),
        }
    }
}

#[test]
fn analysis_in_worker_reports_progress_and_passwords() {
    let dir = temp_dir("worker-analyze");
    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let mut worker = Worker::spawn(spork(), PROTOCOL).expect("spawn");

    let (progress, answer) = analysis_answer(&mut worker, &source, None);
    assert_eq!(progress, [(0, 2), (1, 2), (2, 2)]);
    let Response::Analysis { json } = answer else {
        panic!("expected an analysis, got {answer:?}");
    };
    let analysis: spork_model::analysis::SourceAnalysis =
        serde_json::from_str(&json).expect("analysis json");
    assert_eq!(analysis.meta.pages.len(), 2);
    assert!(analysis.meta.pages[0].boxes.trim.is_some());

    let locked = dir.join("locked.pdf");
    spork_qpdf::write_encrypted_copy(&source, &locked, "geheim", "owner").expect("encrypt");
    let (_, answer) = analysis_answer(&mut worker, &locked, None);
    assert!(
        matches!(answer, Response::PasswordRequired { .. }),
        "{answer:?}"
    );
    let (_, answer) = analysis_answer(&mut worker, &locked, Some("geheim"));
    assert!(matches!(answer, Response::Analysis { .. }), "{answer:?}");

    let (_, answer) = analysis_answer(&mut worker, &dir.join("missing.pdf"), None);
    assert!(matches!(answer, Response::Failed { .. }), "{answer:?}");
    assert!(worker.shutdown().expect("shutdown").success());
}

#[test]
fn impose_spike_in_worker() {
    let dir = temp_dir("worker-impose");
    let source = dir.join("source.pdf");
    let output = dir.join("sheet.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let mut worker = Worker::spawn(spork(), PROTOCOL).expect("spawn");
    let done: Response = worker
        .request(&Request::ImposeSpike {
            source: source.to_string_lossy().into_owned(),
            output: output.to_string_lossy().into_owned(),
        })
        .expect("impose");
    assert_eq!(done, Response::Done);
    assert!(spork_qpdf::check_file(&output).expect("check").is_clean());
}

#[test]
fn broken_file_fails_but_worker_survives() {
    let dir = temp_dir("worker-broken");
    let broken = dir.join("broken.pdf");
    std::fs::write(&broken, b"%PDF-1.7\nnot a pdf").expect("write");
    let mut worker = Worker::spawn(spork(), PROTOCOL).expect("spawn");
    let answer: Response = worker
        .request(&Request::PageCount {
            path: broken.to_string_lossy().into_owned(),
        })
        .expect("answer");
    assert!(matches!(answer, Response::Failed { .. }), "{answer:?}");
    let pong: Response = worker.request(&Request::Ping).expect("still alive");
    assert_eq!(pong, Response::Pong);
}

#[test]
fn wrong_protocol_version_is_refused() {
    let wrong = Protocol {
        name: "pdf",
        version: PROTOCOL.version + 1,
    };
    let err = Worker::spawn(spork(), wrong).expect_err("must refuse");
    assert!(err.to_string().contains("incompatible"), "{err}");
}

/// Start-up cost of the PDF worker (plan M1, ADR-0014). Run with
/// `cargo nextest run -p spork-cli --release --run-ignored only --no-capture`.
#[test]
#[ignore = "measurement, not a check"]
fn measure_worker_startup() {
    let dir = temp_dir("worker-measure");
    let source = dir.join("source.pdf");
    spork_qpdf::spike::write_bleed_source(&source).expect("source");
    let path = source.to_string_lossy().into_owned();

    let runs = 30;
    let mut hello = Vec::new();
    let mut first_answer = Vec::new();
    for _ in 0..runs {
        let start = Instant::now();
        let mut worker = Worker::spawn(spork(), PROTOCOL).expect("spawn");
        hello.push(start.elapsed());
        let _: Response = worker
            .request(&Request::PageCount { path: path.clone() })
            .expect("pages");
        first_answer.push(start.elapsed());
        worker.shutdown().expect("shutdown");
    }
    let mut worker = Worker::spawn(spork(), PROTOCOL).expect("spawn");
    let mut warm = Vec::new();
    for _ in 0..runs {
        let start = Instant::now();
        let _: Response = worker
            .request(&Request::PageCount { path: path.clone() })
            .expect("pages");
        warm.push(start.elapsed());
    }
    println!("PDF worker, {runs} runs each (median / max):");
    println!("  spawn until hello:        {}", stats(&mut hello));
    println!("  spawn until first answer: {}", stats(&mut first_answer));
    println!("  request in running worker: {}", stats(&mut warm));
}

fn stats(samples: &mut [Duration]) -> String {
    samples.sort();
    let median = samples[samples.len() / 2];
    let max = samples[samples.len() - 1];
    format!(
        "{:.2} ms / {:.2} ms",
        median.as_secs_f64() * 1e3,
        max.as_secs_f64() * 1e3
    )
}
