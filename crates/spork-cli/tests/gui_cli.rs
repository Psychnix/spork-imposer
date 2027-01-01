// SPDX-License-Identifier: GPL-3.0-or-later

//! GUI and CLI give the same bytes (plan 8.2, `hotfolder.md` 14 no. 19 with M12e5): a job exported
//! through the session, as the app does it with "Exportieren", and the same job written by the
//! command line that "CLI-Befehl für diesen Auftrag kopieren" puts on the clipboard, in the
//! reproducible mode (`SOURCE_DATE_EPOCH`), give byte-identical files.
//!
//! The fixture comes from `cargo xtask gen-fixtures`; without it the test is skipped unless
//! `SPORK_REQUIRE_FIXTURES` is set.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use spork_library::Library;
use spork_model::RenderContext;
use spork_session::{
    Event, Identity, ProcessWorkers, Request, Response, Session, TaskOutcome, TaskSpec,
};

const SPORK: &str = env!("CARGO_BIN_EXE_spork");
/// 2026-06-01T00:00:00Z.
const NOW: i64 = 1_780_272_000;
const USER: &str = "Setzerei";
const HOST: &str = "vorstufe-1";

fn fixture(name: &str) -> Option<PathBuf> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/generated")
        .join(name);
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

fn spork(dir: &Path, args: &[&str]) -> std::process::Output {
    let output = Command::new(SPORK)
        .current_dir(dir)
        .env("SOURCE_DATE_EPOCH", NOW.to_string())
        .args(args)
        .output()
        .expect("spork runs");
    assert!(
        output.status.success(),
        "spork {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

/// The files at `dir` by name with their bytes: the file itself when the program wrote one file
/// there (`-o` names the file when exactly one results).
fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    if dir.is_file() {
        return vec![(String::new(), fs::read(dir).expect("file"))];
    }
    let mut found: Vec<(String, Vec<u8>)> = fs::read_dir(dir)
        .expect("output folder")
        .map(|e| {
            let e = e.expect("entry");
            (
                e.file_name().to_string_lossy().into_owned(),
                fs::read(e.path()).expect("file"),
            )
        })
        .collect();
    found.sort();
    found
}

/// Exports the job at `job` through a session with the workers of the installed program, as the
/// app does, into `out`.
fn export_in_session(job: &Path, out: &Path) {
    let mut session = Session::new(
        Arc::new(Library::builtin()),
        Identity {
            user: USER.to_owned(),
            host: HOST.to_owned(),
        },
    )
    .with_context(|| RenderContext {
        now: NOW,
        utc_offset_minutes: 0,
        user: USER.to_owned(),
        host: HOST.to_owned(),
    })
    .with_workers(Arc::new(ProcessWorkers {
        cli: PathBuf::from(SPORK),
        render: None,
        pdfium: None,
    }));
    let Response::Opened { doc, .. } = session
        .handle(Request::Open {
            path: job.display().to_string(),
            read_only: true,
            take_over_lock: false,
            unpack_to: None,
        })
        .expect("the job opens")
    else {
        panic!("not opened");
    };
    session.settle();
    let Response::TaskStarted { task } = session
        .handle(Request::StartTask {
            task: Box::new(TaskSpec::Export {
                doc,
                profile: None,
                dir: Some(out.display().to_string()),
                on_conflict: None,
            }),
        })
        .expect("the export starts")
    else {
        panic!("not started");
    };
    assert!(
        session.wait_for_tasks(Duration::from_secs(120)),
        "the export did not end"
    );
    let outcome = session
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            Event::TaskFinished { task: t, outcome } if t == task => Some(outcome),
            _ => None,
        })
        .expect("the export finished");
    assert!(
        matches!(outcome, TaskOutcome::Done { .. }),
        "the export failed: {outcome:?}"
    );
}

#[test]
fn the_export_of_the_app_and_the_copied_command_line_write_the_same_bytes() {
    let Some(source) = fixture("a5-bleed3.pdf") else {
        return;
    };
    let root = tempfile::tempdir().expect("temp dir");
    let dir = root.path();
    fs::copy(&source, dir.join("src.pdf")).expect("source");
    spork(
        dir,
        &[
            "--no-user-library",
            "template",
            "apply",
            "template.booklet-saddle",
            "src.pdf",
            "-o",
            "job.spork",
        ],
    );
    let job = dir.join("job.spork");
    let out = dir.join("out");

    export_in_session(&job, &out);
    let from_app = files(&out);
    assert!(!from_app.is_empty(), "the app wrote no file");
    if out.is_dir() {
        fs::remove_dir_all(&out).expect("clean");
    } else {
        fs::remove_file(&out).expect("clean");
    }

    // The line the app copies (`cli_line` in `app/src/shell/chrome/command_ops.rs`: the job, the
    // folder, the user and the host of the marks; no language is set here), run as it stands.
    spork(
        dir,
        &[
            "impose",
            &job.display().to_string(),
            "-o",
            &out.display().to_string(),
            "--user",
            USER,
            "--host",
            HOST,
        ],
    );
    let from_cli = files(&out);
    assert_eq!(
        from_app.iter().map(|(n, _)| n).collect::<Vec<_>>(),
        from_cli.iter().map(|(n, _)| n).collect::<Vec<_>>(),
        "the same files"
    );
    for ((name, app), (_, cli)) in from_app.iter().zip(&from_cli) {
        assert!(
            app == cli,
            "{name} differs between the app and the command line"
        );
    }
}
