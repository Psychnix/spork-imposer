// SPDX-License-Identifier: GPL-3.0-or-later

//! The diagnostics package and the settings backup in the app with a real session
//! (`docs/specs/ui/files.md` 16 no. 13 and 16).

#[path = "../../crates/spork-engine/tests/common/mod.rs"]
mod engine_common;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use egui::Vec2;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use engine_common::TestJob;
use serde_json::json;
use spork_app::commands::invocation::Invocation;
use spork_app::commands::keymap::Os;
use spork_app::design;
use spork_app::panels::settings::{self, Group};
use spork_app::session::Connection;
use spork_app::shell::chrome::Shell;
use spork_app::shell::files::{Answered, Ask, Picker};
use spork_app::texts::Texts;
use spork_app::{crash, logging};
use spork_i18n::Lang;
use spork_library::Library;
use spork_model::analysis::{ANALYSIS_VERSION, PreflightReport, SourceAnalysis, sha256_of};
use spork_model::{AssetKind, AssetRef, Job, RenderContext};
use spork_session::{
    AnalysisCache, Cancel, ExportJob, Exported, Identity, LibraryLayer, Request, Response,
    RpcError, Secret, Session, SessionHandle, Settings, TaskSpec, Theme, Units, Workers,
    task_error,
};

/// Every file is a PDF of one page.
struct Reader;

impl Workers for Reader {
    fn analyze(
        &self,
        file: &Path,
        _password: Option<&Secret>,
        _fallback_dpi: Option<u32>,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<SourceAnalysis, RpcError> {
        let content = fs::read(file).map_err(|e| task_error("task-failed", e.to_string()))?;
        progress(1, 1);
        let meta = TestJob::new(1, (210.0, 297.0), 3.0)
            .sources
            .into_values()
            .next()
            .expect("a source");
        let (sha256, size) = sha256_of(content.as_slice()).expect("hashed");
        Ok(SourceAnalysis {
            version: ANALYSIS_VERSION,
            sha256,
            size,
            meta,
            report: PreflightReport::default(),
        })
    }

    fn export(
        &self,
        _job: &Job,
        _export: &ExportJob,
        _cancel: &Cancel,
    ) -> Result<Exported, RpcError> {
        Err(task_error("task-failed", "no export"))
    }
}

/// The dialogs of the system, answered from a list.
#[derive(Clone, Default)]
struct Dialogs {
    answers: Arc<Mutex<Vec<PathBuf>>>,
    asked: Arc<Mutex<Vec<Ask>>>,
    ready: Arc<Mutex<Vec<Answered>>>,
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Picker for Dialogs {
    fn ask(&mut self, ctx: &egui::Context, ask: Ask) {
        let path = {
            let mut answers = locked(&self.answers);
            (!answers.is_empty()).then(|| answers.remove(0))
        };
        locked(&self.ready).push(Answered {
            purpose: ask.purpose,
            path,
        });
        locked(&self.asked).push(ask);
        ctx.request_repaint();
    }

    fn poll(&mut self) -> Vec<Answered> {
        std::mem::take(&mut *locked(&self.ready))
    }

    fn busy(&self) -> bool {
        false
    }
}

struct App {
    h: Harness<'static, Shell>,
    dialogs: Dialogs,
    config: PathBuf,
}

/// The app on a real session with its folders below `dir`.
fn start(dir: &Path) -> App {
    let config = dir.join("config");
    let data = dir.join("data");
    fs::create_dir_all(&config).expect("config");
    let identity = Identity {
        user: "maria".into(),
        host: "press-pc".into(),
    };
    let session = Session::new(Arc::new(Library::builtin()), identity)
        .with_context(RenderContext::default)
        .with_workers(Arc::new(Reader))
        .with_config_dir(&config)
        .with_analysis_cache(AnalysisCache::with_dir(dir.join("cache/analysis")))
        .with_library_dirs(Some(data.join("library")));
    let dialogs = Dialogs::default();
    let client = SessionHandle::spawn(session, || {});
    let mut connection = Connection::new(Box::new(client), Instant::now());
    connection.bootstrap();
    let shell = Shell::new(
        connection,
        Texts::new(Lang::En),
        Some(config.clone()),
        Os::Linux,
    )
    .with_data_dir(Some(data))
    .with_identity("maria", "press-pc")
    .with_picker(Box::new(dialogs.clone()));
    let h = Harness::builder()
        .with_size(Vec2::new(1440.0, 1000.0))
        .with_context_setup(design::fonts::install)
        .build_ui_state(|ui, shell: &mut Shell| shell.ui(ui, &mut |_, _| {}), shell);
    let mut app = App { h, dialogs, config };
    app.until("the settings", |h| {
        h.state().connection().state().settings_generation > 0
    });
    app
}

impl App {
    fn until(&mut self, what: &str, done: impl Fn(&Harness<'static, Shell>) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !done(&self.h) {
            assert!(
                Instant::now() < deadline,
                "waited in vain: {what}; {:?}",
                self.h.state().toasts().items()
            );
            self.h.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        self.h.run_steps(3);
    }

    fn shows(&mut self, label: &str) {
        let label = label.to_owned();
        self.until(&label.clone(), move |h| {
            h.query_all_by_label(&label).next().is_some()
        });
    }

    fn toast(&mut self, part: &str) {
        let part = part.to_owned();
        self.until(&part.clone(), move |h| {
            h.state()
                .toasts()
                .items()
                .iter()
                .any(|t| t.text.contains(&part))
        });
    }

    fn click_role(&mut self, role: Role, label: &str) {
        self.shows(label);
        // A disabled button of the same name may be on screen elsewhere.
        self.h
            .get_all_by_role_and_label(role, label)
            .rfind(|n| !n.accesskit_node().is_disabled())
            .expect("the widget")
            .click_accesskit();
        self.h.run_steps(6);
    }

    fn click(&mut self, label: &str) {
        self.click_role(Role::Button, label);
    }

    fn run(&mut self, command: &str) {
        let ctx = self.h.ctx.clone();
        self.h.state_mut().run(&ctx, &Invocation::new(command));
        self.h.run_steps(4);
    }

    /// Sends a request to the session and waits for the answer.
    fn ask(&mut self, request: Request) -> Response {
        let (tx, rx) = mpsc::channel();
        self.h
            .state_mut()
            .connection_mut()
            .request(request, move |_, result| {
                let _ = tx.send(result);
            });
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            self.h.step();
            if let Ok(result) = rx.try_recv() {
                return result.expect("an answer");
            }
            assert!(Instant::now() < deadline, "no answer");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn settings(&self) -> Settings {
        self.h.state().connection().state().settings.clone()
    }

    fn backup_page(&mut self) {
        self.run("file.settings");
        settings::goto(&self.h.ctx, Group::Backup, "");
        self.h.run_steps(6);
    }

    /// The assets of the user library as files.
    fn user_assets(&mut self, dir: &Path) -> BTreeMap<String, Vec<u8>> {
        let mut out = BTreeMap::new();
        for kind in spork_app::backup::KINDS {
            let Response::Assets { items } = self.ask(Request::ListAssets {
                kind,
                query: None,
                layer: Some(LibraryLayer::User),
            }) else {
                panic!("assets");
            };
            for item in items {
                let file = dir.join("export.json");
                self.ask(Request::ExportAsset {
                    reference: item.reference.clone(),
                    file: file.display().to_string(),
                });
                out.insert(
                    format!("{kind:?}/{}", item.reference.id),
                    fs::read(&file).expect("exported"),
                );
            }
        }
        out
    }
}

/// Every entry of a ZIP file as text.
fn zip_texts(path: &Path) -> BTreeMap<String, String> {
    let mut archive = zip::ZipArchive::new(File::open(path).expect("a file")).expect("a zip");
    (0..archive.len())
        .map(|i| {
            let mut entry = archive.by_index(i).expect("an entry");
            let mut text = String::new();
            entry.read_to_string(&mut text).expect("text");
            (entry.name().expect("a name").into_owned(), text)
        })
        .collect()
}

const CHILD: &str = "SPORK_TEST_DIAGNOSTICS_CHILD";
const MARKER: &str = "umgebung-markierung-nur-hier";
const RECORD: &str = "Datensatzwert-Unsichtbar";
/// A marker that looks like a credential.
const SECRET: &str = "AbCd1234EfGh5678IjKl9012MnOp3456";

/// Test 13. The environment marker is set for a child process of this test binary, so that no
/// other test sees it.
#[test]
fn the_diagnostics_package_holds_no_customer_data() {
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().expect("this program"))
            .args([
                "--exact",
                "the_diagnostics_package_holds_no_customer_data",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env("SPORK_DIAG_MARKER", MARKER)
            .status()
            .expect("the child runs");
        assert!(status.success(), "the child failed: {status}");
        return;
    }
    diagnostics_scenario();
}

fn diagnostics_scenario() {
    let dir = tempfile::tempdir().expect("a folder");
    let root = dir.path();
    let jobs = root.join("jobs");
    fs::create_dir_all(&jobs).expect("jobs");
    let source = jobs.join("kunde-geheim.pdf");
    fs::write(&source, b"%PDF-1.7 a page").expect("a source");
    let data = jobs.join("tickets.csv");
    fs::write(&data, format!("Name;Ort\n{RECORD};Hamburg\n")).expect("a table");
    let logs = root.join("data/logs");
    let crashes = root.join("data/crash");
    logging::init(logs);
    crash::install_panic_hook(crashes);

    let mut app = start(root);
    app.run("file.new");
    app.until("the document", |h| {
        !h.state().connection().state().documents.is_empty()
    });
    let doc = app.h.state().connection().state().documents[0].doc;
    app.h
        .state_mut()
        .connection_mut()
        .start_task(TaskSpec::AddSources {
            doc,
            files: vec![source.display().to_string()],
            part: None,
            at: None,
            after: None,
            passwords: BTreeMap::new(),
            remember: spork_session::Remember::Session,
        });
    app.ask(Request::Dispatch {
        doc,
        command: spork_session::Command::SetProperty {
            path: spork_model::PropertyPath {
                target: spork_model::EntityPath::Job,
                pointer: "/data".into(),
            },
            value: json!({"path_abs": data, "format": {"kind": "delimited"}}),
        },
        if_revision: None,
    });
    app.h
        .state_mut()
        .connection_mut()
        .start_task(TaskSpec::OpenData { doc });
    app.until("the tasks", |h| {
        let tasks = &h.state().connection().state().tasks;
        tasks.ordered().len() == 2 && tasks.ordered().iter().all(|t| !t.is_running())
    });

    // What a run writes: paths, a name, a key, and a crash that names the source.
    tracing::warn!("could not read {}", source.display());
    tracing::warn!(data = %data.display(), token = SECRET, "maria on press-pc");
    let path = source.display().to_string();
    let _ = std::thread::spawn(move || panic!("failed at {path}")).join();

    app.run("help.diagnostics");
    app.shows("system.json");
    app.shows("settings.json");
    let names: Vec<String> = fs::read_dir(root.join("data/logs"))
        .expect("logs")
        .chain(fs::read_dir(root.join("data/crash")).expect("crash"))
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    for name in &names {
        let folder = if name.starts_with("crash") {
            "crash"
        } else {
            "logs"
        };
        app.shows(&format!("{folder}/{name}"));
    }

    let zip = root.join("package.zip");
    locked(&app.dialogs.answers).push(zip.clone());
    app.click("Save as…");
    app.toast("Diagnostic package saved");
    let asked = locked(&app.dialogs.asked)
        .last()
        .cloned()
        .expect("a dialog");
    let name = asked.name.expect("a name");
    assert!(
        name.starts_with("spork-diagnose-") && name.ends_with(".zip"),
        "{name}"
    );

    let texts = zip_texts(&zip);
    assert_eq!(texts.len(), 4, "{:?}", texts.keys());
    for (name, text) in &texts {
        for forbidden in [MARKER, RECORD, SECRET, "kunde-geheim", "maria", "press-pc"] {
            assert!(!text.contains(forbidden), "{forbidden} in {name}: {text}");
            assert!(!name.contains(forbidden), "{forbidden} in {name}");
        }
    }
    let log = texts
        .iter()
        .find(|(n, _)| n.starts_with("logs/"))
        .expect("the log")
        .1;
    assert!(
        log.contains("<datei-") && log.contains("<entfernt>"),
        "{log}"
    );
    let crash = texts
        .iter()
        .find(|(n, _)| n.starts_with("crash/"))
        .expect("the crash file")
        .1;
    assert!(crash.contains("<datei-"), "{crash}");
}

/// Test 16.
#[test]
fn a_backup_restores_into_a_fresh_folder_and_asks_about_the_same_ids() {
    let dir = tempfile::tempdir().expect("a folder");
    let first = dir.path().join("first");
    let second = dir.path().join("second");
    let file = dir.path().join("backup.spork-settings");

    let mut a = start(&first);
    // A keymap, a workspace of the user, an asset and settings that differ.
    let keymap = r#"{"spork_keymap":1,"base":"standard","bindings":{}}"#;
    fs::write(a.config.join("keymap.json"), keymap).expect("keymap");
    a.h.state_mut()
        .workspaces_mut()
        .save_as("impose", "Mein Lauf");
    a.h.run_steps(4);
    let export = dir.path().join("paper.json");
    let Response::Assets { items } = a.ask(Request::ListAssets {
        kind: AssetKind::Paper,
        query: None,
        layer: None,
    }) else {
        panic!("papers");
    };
    a.ask(Request::ExportAsset {
        reference: items[0].reference.clone(),
        file: export.display().to_string(),
    });
    a.ask(Request::ImportAsset {
        file: export.display().to_string(),
        layer: LibraryLayer::User,
        id: Some(spork_model::AssetId::new("mein-papier").expect("an id")),
        replace: false,
    });
    let mut settings = a.settings();
    settings.theme = Theme::Light;
    settings.units = Units::Pt;
    settings.render_cache_mb = 640;
    settings.default_paper = Some(spork_model::AssetId::new("mein-papier").expect("an id"));
    settings.recent_files = vec!["/somewhere/else.spork".into()];
    a.ask(Request::SetSettings {
        settings: Box::new(settings.clone()),
    });
    a.until("the settings", |h| {
        h.state().connection().state().settings.units == Units::Pt
    });
    let settings = a.settings();

    a.backup_page();
    locked(&a.dialogs.answers).push(file.clone());
    a.click("Back up settings …");
    a.toast("Settings backed up");
    let names = zip_texts(&file);
    assert!(names.contains_key("manifest.json"));
    assert!(names.contains_key("library/paper/mein-papier.json"));
    assert!(!names["settings.json"].contains("recent_files"));
    let assets = a.user_assets(dir.path());
    let workspaces = |config: &Path| spork_app::backup::read_config(config).expect("the files").1;
    let saved_workspaces = workspaces(&a.config);
    assert!(!saved_workspaces.is_empty());

    let mut b = start(&second);
    b.backup_page();
    locked(&b.dialogs.answers).push(file.clone());
    b.click("Restore …");
    b.click_role(Role::CheckBox, "Take over computer-specific values");
    b.click("Apply");
    // Keymap and workspaces wait for the question.
    b.shows("Replace files?");
    assert!(!b.config.join("keymap.json").exists());
    b.click("Replace");
    b.toast("Restored");

    let mut wanted = settings.clone();
    wanted.recent_files = Vec::new();
    // The restored keymap file is the one in use from now on.
    assert_eq!(wanted.keymap, spork_session::Keymap::Standard);
    wanted.keymap = spork_session::Keymap::File("keymap.json".into());
    b.until("the settings arrive", |h| {
        let settings = &h.state().connection().state().settings;
        settings.units == Units::Pt && settings.keymap == wanted.keymap
    });
    assert_eq!(b.settings(), wanted);
    assert_eq!(
        fs::read_to_string(b.config.join("keymap.json")).expect("restored"),
        keymap
    );
    assert_eq!(workspaces(&b.config), saved_workspaces);
    assert!(
        b.h.state()
            .workspaces()
            .entries(&Texts::new(Lang::En))
            .iter()
            .any(|e| e.title == "Mein Lauf")
    );
    assert_eq!(b.user_assets(dir.path()), assets);

    // Again: the paper is there already, and the three choices are offered.
    locked(&b.dialogs.answers).push(file.clone());
    b.click("Restore …");
    b.click("Apply");
    b.shows("Replace files?");
    b.click("Cancel");
    b.shows("The library has these assets already:");
    for choice in ["skip", "replace", "as a copy"] {
        b.shows(&format!("Paper: mein-papier: {choice}"));
    }
    b.click_role(Role::RadioButton, "Paper: mein-papier: as a copy");
    b.click("Apply");
    b.toast("1 taken over, 0 skipped");
    let now = b.user_assets(dir.path());
    assert!(
        now.contains_key("Paper/mein-papier-kopie"),
        "{:?}",
        now.keys()
    );

    // Replacing asks once.
    locked(&b.dialogs.answers).push(file.clone());
    b.click("Restore …");
    // Only the library.
    let workspaces_part = format!("Workspaces ({})", saved_workspaces.len());
    for part in ["Settings", "Shortcuts", workspaces_part.as_str()] {
        b.click_role(Role::CheckBox, part);
    }
    b.click("Apply");
    b.shows("The library has these assets already:");
    b.click_role(Role::RadioButton, "Paper: mein-papier: replace");
    b.click("Apply");
    b.shows("Replace assets?");
    b.click("Replace");
    b.toast("1 taken over, 0 skipped");
    let reference = AssetRef::new(
        AssetKind::Paper,
        spork_model::AssetId::new("mein-papier").expect("an id"),
    );
    assert!(matches!(
        b.ask(Request::GetAsset { reference }),
        Response::Asset { .. }
    ));
}
