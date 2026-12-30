// SPDX-License-Identifier: GPL-3.0-or-later

//! The app from a dropped PDF to the exported sheets, with a real session and the real worker
//! processes (`docs/specs/ui/panels-core.md` 13.1 no. 4): the 16-page A5 PDF with 3 mm bleed
//! from `cargo xtask gen-fixtures` is dropped on the start page, the quick start suggests the
//! brochure, the first layout suggestion is taken, the impose workspace shows the sheet, the job
//! is saved and exported, and the PDF is the same, byte for byte, as `spork impose` makes from
//! the saved job with the same `SOURCE_DATE_EPOCH`.
//!
//! The test needs the `spork` program next to the test binaries (a workspace build makes it)
//! and the generated fixtures. Without them it says `SKIPPED` and passes, unless
//! `SPORK_REQUIRE_FIXTURES=1` (as in CI).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Event, Role, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use spork_app::commands::invocation::Invocation;
use spork_app::commands::keymap::Os;
use spork_app::design;
use spork_app::session::Connection;
use spork_app::shell::chrome::Shell;
use spork_app::shell::files::{Answered, Ask, Picker, Purpose};
use spork_app::texts::Texts;
use spork_i18n::Lang;
use spork_library::Library;
use spork_model::RenderContext;
use spork_session::{Identity, ProcessWorkers, Session, SessionHandle, Workers};

/// The time the session and the command line program both write into the PDF.
const EPOCH: i64 = 1_765_000_000;

fn require() -> bool {
    std::env::var("SPORK_REQUIRE_FIXTURES").is_ok_and(|v| v == "1")
}

/// The `spork` program of the build the test belongs to: the test binary lies in a folder below
/// it (`deps`, or `build/<package>/<hash>`).
fn spork() -> PathBuf {
    let exe = std::env::current_exe().expect("the test binary");
    let name = format!("spork{}", std::env::consts::EXE_SUFFIX);
    exe.ancestors()
        .skip(1)
        .map(|dir| dir.join(&name))
        .find(|path| path.is_file())
        .unwrap_or_else(|| exe.with_file_name(&name))
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/generated/a5-bleed3.pdf")
}

/// The dialogs of the system, answered at once: the job is saved as `job.spork` in `dir`.
struct Answers {
    dir: PathBuf,
    answers: Vec<Answered>,
}

impl Picker for Answers {
    fn ask(&mut self, _ctx: &egui::Context, ask: Ask) {
        let path = match ask.purpose {
            Purpose::SaveAs(_) => Some(self.dir.join("job.spork")),
            Purpose::Export(_) | Purpose::OutputDir(_) => Some(self.dir.clone()),
            Purpose::Open
            | Purpose::AddSources(_)
            | Purpose::MarkFile { .. }
            | Purpose::MarkPath { .. }
            | Purpose::DataFile { .. }
            | Purpose::OpenAfterExport
            | Purpose::AddSelected(_)
            | Purpose::ReplaceSource(..)
            | Purpose::SearchSources(_)
            | Purpose::Proof(..)
            | Purpose::ExportData(..)
            | Purpose::JobSchema
            | Purpose::Pack(_)
            | Purpose::ImportKeymap
            | Purpose::TeamFolder
            | Purpose::UnpackTo
            | Purpose::RegistrationSheet(..)
            | Purpose::SaveDiagnostics
            | Purpose::SaveBackup
            | Purpose::OpenBackup
            | Purpose::TestFile
            | Purpose::RuleDir(_)
            | Purpose::CliInput
            | Purpose::CliOutput => None,
        };
        self.answers.push(Answered {
            purpose: ask.purpose,
            path,
        });
    }

    fn poll(&mut self) -> Vec<Answered> {
        std::mem::take(&mut self.answers)
    }

    fn busy(&self) -> bool {
        false
    }
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Err("the app reads dropped files by their path".to_owned())
    }
}

fn shell(dir: &Path) -> Shell {
    let workers = ProcessWorkers {
        cli: spork(),
        render: None,
        pdfium: None,
    };
    let session = Session::new(Arc::new(Library::builtin()), Identity::default())
        .with_context(|| RenderContext {
            now: EPOCH,
            ..RenderContext::default()
        })
        .with_workers(Arc::new(workers) as Arc<dyn Workers>);
    let mut connection = Connection::new(
        Box::new(SessionHandle::spawn(session, || {})),
        Instant::now(),
    );
    connection.bootstrap();
    Shell::new(connection, Texts::new(Lang::En), None, Os::Linux).with_picker(Box::new(Answers {
        dir: dir.to_owned(),
        answers: Vec::new(),
    }))
}

/// Runs frames until `done` holds; the session and the workers answer from threads and
/// processes of their own.
fn until(
    h: &mut Harness<'static, Shell>,
    what: &str,
    done: impl Fn(&Harness<'static, Shell>) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done(h) {
        if Instant::now() > deadline {
            let labels: Vec<String> = h
                .query_all_by_role(Role::Label)
                .chain(h.query_all_by_role(Role::Button))
                .filter_map(|n| n.accesskit_node().label())
                .collect();
            panic!(
                "waited in vain: {what}; workspace {}, on the screen: {labels:?}",
                h.state().workspace()
            );
        }
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    h.run_steps(2);
}

fn has(h: &Harness<'static, Shell>, label: &str) -> bool {
    h.query_by_label(label).is_some()
}

fn has_part(h: &Harness<'static, Shell>, part: &str) -> bool {
    h.query_by_label_contains(part).is_some()
}

fn enabled(h: &Harness<'static, Shell>, role: Role, label: &str) -> bool {
    h.query_by_role_and_label(role, label)
        .is_some_and(|node| !node.accesskit_node().is_disabled())
}

fn click(h: &mut Harness<'static, Shell>, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).click();
    h.run_steps(4);
}

fn run(h: &mut Harness<'static, Shell>, command: &str, args: serde_json::Value) {
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::with(command, args));
    h.run_steps(4);
}

#[test]
fn a_dropped_pdf_becomes_a_brochure_and_the_export_matches_the_command_line() {
    let (spork, pdf) = (spork(), fixture());
    if !spork.is_file() || !pdf.is_file() {
        let reason = format!("needs {} and {}", spork.display(), pdf.display());
        assert!(!require(), "{reason}");
        println!("SKIPPED: {reason}");
        return;
    }
    let dir = tempfile::tempdir().expect("a folder");
    let mut h = Harness::builder()
        .with_size(Vec2::new(1440.0, 900.0))
        .with_context_setup(design::fonts::install)
        .build_ui_state(
            |ui, shell: &mut Shell| shell.ui(ui, &mut |_, _| {}),
            shell(dir.path()),
        );
    until(&mut h, "the start page", |h| {
        has(h, "Drop a PDF here or choose a file")
    });

    // The PDF is dropped on the start page.
    let at = h
        .get_by_label("Drop a PDF here or choose a file")
        .rect()
        .center();
    h.event(Event::PointerMoved(at));
    h.run_steps(2);
    h.input_mut().dropped_files = vec![Arc::new(Dropped(pdf.clone())) as egui::DroppedFileHandle];
    h.run_steps(3);

    // Step 1 lists the file once the worker has read it.
    until(&mut h, "the file is read", |h| {
        has_part(h, "a5-bleed3.pdf · 16 pages") && enabled(h, Role::Button, "Next")
    });
    click(&mut h, Role::Button, "Next");

    // Step 2 suggests the brochure.
    until(&mut h, "the product step", |h| {
        has(h, "Step 2 of 3, Product, current")
    });
    assert!(
        h.get_by_role_and_label(Role::RadioButton, "Brochure (saddle stitch)")
            .accesskit_node()
            .toggled()
            .is_some_and(|t| t == egui::accesskit::Toggled::True),
        "the brochure is suggested"
    );
    click(&mut h, Role::Button, "Next");

    // Step 3 shows the suggestions of the planning; the first one is taken.
    until(&mut h, "the suggestions", |h| {
        has(h, "Step 3 of 3, Layout, current") && enabled(h, Role::Button, "Use layout")
    });
    let chosen: Vec<String> = h
        .query_all_by_role(Role::RadioButton)
        .filter(|node| {
            node.accesskit_node()
                .toggled()
                .is_some_and(|t| t == egui::accesskit::Toggled::True)
        })
        .filter_map(|node| node.accesskit_node().label())
        .filter(|label| label.starts_with("Variant "))
        .collect();
    assert!(
        matches!(&chosen[..], [one] if one.starts_with("Variant 1")),
        "the first suggestion is chosen: {chosen:?}"
    );
    click(&mut h, Role::Button, "Use layout");
    // Taking a layout leads to the impose workspace, which shows the sheet.
    until(&mut h, "the sheets in the impose workspace", |h| {
        h.state().workspace() == "impose" && has_part(h, "2 sheets")
    });
    h.get_by_role_and_label(Role::ListBoxOption, "Sheet 1 of 2");

    // The job is saved, then exported next to its file.
    run(&mut h, "file.save_as", json!({}));
    let job = dir.path().join("job.spork");
    until(&mut h, "the saved job", |_| job.is_file());
    until(&mut h, "the saved state", |h| {
        h.state()
            .connection
            .state()
            .documents
            .iter()
            .any(|d| d.path.is_some() && !d.dirty)
    });
    run(&mut h, "file.export", json!({}));
    // The checks name warnings: the popover at the button asks before the export.
    until(&mut h, "the warnings before the export", |h| {
        has(h, "Export anyway")
    });
    click(&mut h, Role::Button, "Export anyway");
    let exported = |dir: &Path| -> Vec<PathBuf> {
        let mut pdfs: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|e| e == "pdf"))
                    .collect()
            })
            .unwrap_or_default();
        pdfs.sort();
        pdfs
    };
    until(&mut h, "the export is finished", |h| {
        h.state()
            .connection
            .state()
            .tasks
            .ordered()
            .iter()
            .any(|t| t.kind.starts_with("export") && !t.is_running())
    });
    let from_app = exported(dir.path());
    assert_eq!(from_app.len(), 1, "{from_app:?}");

    // The export wrote exactly the files of the file list of the panel Ausgabe
    // (`panels-domain.md` 11.8 Nr. 11).
    let listed = Arc::new(std::sync::Mutex::new(None::<Vec<String>>));
    let into = listed.clone();
    let doc = h.state().connection.state().documents[0].doc;
    h.state_mut().connection.request(
        spork_session::Request::GetSlice {
            doc,
            slice: spork_session::Slice::OutputFiles {
                dir: Some(dir.path().to_string_lossy().into_owned()),
            },
        },
        move |_, result| {
            if let Ok(spork_session::Response::Slice {
                data: spork_session::SliceData::OutputFiles { files },
                ..
            }) = result
            {
                let names = files.into_iter().map(|f| f.name).collect();
                *into.lock().expect("the list") = Some(names);
            }
        },
    );
    until(&mut h, "the file list", |_| {
        listed.lock().expect("the list").is_some()
    });
    let mut written: Vec<String> = std::fs::read_dir(dir.path())
        .expect("the folder")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| !name.ends_with(".spork") && !name.starts_with('.'))
        .collect();
    written.sort();
    let mut names = listed.lock().expect("the list").clone().unwrap_or_default();
    names.sort();
    assert_eq!(
        written, names,
        "the files written are the files of the list"
    );

    // The command line program makes the same file from the saved job, at the same place (the
    // ids of the file come from what it is made from, its path included).
    let a = std::fs::read(&from_app[0]).expect("the export");
    std::fs::remove_file(&from_app[0]).expect("the export can be moved away");
    let output = Command::new(&spork)
        .arg("impose")
        .arg(&job)
        .env("SOURCE_DATE_EPOCH", EPOCH.to_string())
        .output()
        .expect("spork runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(exported(dir.path()), from_app, "the same file name");
    let b = std::fs::read(&from_app[0]).expect("the file of the command line");
    assert!(a.starts_with(b"%PDF-"));
    if let Some(at) = a.iter().zip(&b).position(|(x, y)| x != y) {
        let near = |bytes: &[u8]| {
            String::from_utf8_lossy(&bytes[at.saturating_sub(80)..(at + 80).min(bytes.len())])
                .into_owned()
        };
        panic!(
            "the export differs from `spork impose` at byte {at}:\n{}\n---\n{}",
            near(&a),
            near(&b)
        );
    }
    assert_eq!(
        a.len(),
        b.len(),
        "the export and the file of `spork impose`"
    );
}
