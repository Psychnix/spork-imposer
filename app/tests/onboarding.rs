// SPDX-License-Identifier: GPL-3.0-or-later

//! Onboarding and help with a real session (`docs/specs/ui/files.md` 16 no. 9, 10 and 18, and
//! 2.3, 7.3): the page of the first start, the tour, `F1`, the example jobs and the thumbnails
//! of the recent files.

#[path = "../../crates/spork-engine/tests/common/mod.rs"]
mod engine_common;

mod common;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::accesskit::{Live, Role, Toggled};
use egui::{Key, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use engine_common::TestJob;
use serde_json::{Value, json};
use spork_app::commands::invocation::Invocation;
use spork_app::commands::keymap::Os;
use spork_app::design;
use spork_app::help::RecordingOpener;
use spork_app::render::disk::DiskCache;
use spork_app::render::key::{Sha, TileKey};
use spork_app::session::Connection;
use spork_app::shell::chrome::Shell;
use spork_app::shell::files::{Answered, Ask, Picker, Purpose};
use spork_app::shell::resources::Resources;
use spork_app::shell::{examples, recent};
use spork_app::texts::Texts;
use spork_geom::{Length, Size};
use spork_i18n::Lang;
use spork_library::{Library, LibraryDirs};
use spork_model::analysis::{ANALYSIS_VERSION, PreflightReport, SourceAnalysis, sha256_of};
use spork_model::layout::{DuplexMode, FillLastSheet, Generator, NUpOrder, WorkStyle};
use spork_model::{Job, RenderContext};
use spork_session::{
    Cancel, ExportJob, Exported, Identity, Request, RpcError, Secret, Session, SessionHandle,
    Theme, Workers, task_error,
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

/// The folders of one test.
struct Folders {
    dir: tempfile::TempDir,
}

impl Folders {
    fn new() -> Self {
        let folders = Self {
            dir: tempfile::tempdir().expect("a folder"),
        };
        // The committed jobs, with stand-ins for the sources `gen-examples` would write.
        let committed = Path::new(env!("CARGO_MANIFEST_DIR")).join("../resources/examples");
        for name in examples::NAMES {
            let dir = folders.resources().join("examples").join(name);
            fs::create_dir_all(dir.join("sources")).expect("made");
            fs::write(dir.join("sources").join(format!("{name}.pdf")), name).expect("written");
            // The job remembers its stand-in, so it opens unchanged.
            let text = fs::read_to_string(committed.join(name).join("job.spork")).expect("a job");
            let mut job: Value = serde_json::from_str(&text).expect("JSON");
            let (sha, size) = sha256_of(name.as_bytes()).expect("hashed");
            job["sources"][0]["sha256"] = json!(sha);
            job["sources"][0]["size"] = json!(size);
            fs::write(dir.join("job.spork"), job.to_string()).expect("written");
        }
        let help = Path::new(env!("CARGO_MANIFEST_DIR")).join("../resources/help");
        for lang in Lang::ALL {
            let to = folders.resources().join("help").join(lang.tag());
            fs::create_dir_all(&to).expect("made");
            for entry in fs::read_dir(help.join(lang.tag())).expect("the pages") {
                let entry = entry.expect("a page");
                fs::copy(entry.path(), to.join(entry.file_name())).expect("copied");
            }
        }
        folders
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn resources(&self) -> PathBuf {
        self.path("resources")
    }
}

fn session(folders: &Folders) -> Session {
    let identity = Identity {
        user: "tester".into(),
        host: "test-host".into(),
    };
    let library = Library::load(&LibraryDirs {
        team: Vec::new(),
        user: Some(folders.path("library")),
    });
    Session::new(Arc::new(library), identity)
        .with_context(RenderContext::default)
        .with_workers(Arc::new(Reader))
        .with_config_dir(&folders.path("config"))
}

struct App {
    h: Harness<'static, Shell>,
    opener: RecordingOpener,
}

/// The dialogs of the system, answered at once: "Save as" writes `renamed.spork` next to the
/// saved job, every other dialog is cancelled.
struct Answers {
    save_as: PathBuf,
    answers: Vec<Answered>,
}

impl Picker for Answers {
    fn ask(&mut self, _ctx: &egui::Context, ask: Ask) {
        let path = matches!(ask.purpose, Purpose::SaveAs(_)).then(|| self.save_as.clone());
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

fn start(folders: &Folders, lang: Lang, first_run: bool) -> App {
    let client = SessionHandle::spawn(session(folders), || {});
    let mut connection = Connection::new(Box::new(client), Instant::now());
    connection.bootstrap();
    let opener = RecordingOpener::default();
    let mut shell = Shell::new(connection, Texts::new(lang), None, Os::Linux)
        .with_data_dir(Some(folders.path("data")))
        .with_resources(Resources::at(folders.resources()))
        .with_opener(Box::new(opener.clone()))
        .with_picker(Box::new(Answers {
            save_as: folders.path("jobs").join("renamed.spork"),
            answers: Vec::new(),
        }));
    if first_run {
        shell = shell.with_first_run();
    }
    shell.set_render(spork_app::canvas::Render {
        backend: None,
        cache_dir: folders.path("cache"),
    });
    let h = Harness::builder()
        .with_size(Vec2::new(1440.0, 900.0))
        .with_context_setup(design::fonts::install)
        .build_ui_state(|ui, shell: &mut Shell| shell.ui(ui, &mut |_, _| {}), shell);
    let mut app = App { h, opener };
    app.until("the settings", |h| {
        h.state().connection_mut_ref().state().settings_generation > 0
    });
    app
}

/// Reads the connection of a shell the harness holds.
trait ConnectionRef {
    fn connection_mut_ref(&self) -> &Connection;
}

impl ConnectionRef for Shell {
    fn connection_mut_ref(&self) -> &Connection {
        &self.connection
    }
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

    fn run(&mut self, command: &str, args: Value) {
        let ctx = self.h.ctx.clone();
        self.h
            .state_mut()
            .run(&ctx, &Invocation::with(command, args));
        self.h.run_steps(4);
    }

    fn has(&self, label: &str) -> bool {
        self.h.query_all_by_label(label).next().is_some()
    }

    fn shows(&mut self, label: &'static str) {
        self.until(label, |h| h.query_all_by_label(label).next().is_some());
    }

    fn click(&mut self, label: &str) {
        self.h
            .get_all_by_role_and_label(Role::Button, label)
            .last()
            .expect("the button")
            .click();
        self.h.run_steps(4);
    }

    fn radio(&mut self, label: &str) {
        let found = self.h.query_by_role_and_label(Role::RadioButton, label);
        found.unwrap_or_else(|| panic!("no radio {label}")).click();
        self.h.run_steps(4);
    }

    fn press(&mut self, key: Key) {
        self.h.key_press(key);
        self.h.run_steps(4);
    }

    fn settings(&self) -> spork_session::Settings {
        self.h.state().connection_mut_ref().state().settings.clone()
    }

    /// The text of the live region of the tour.
    fn live(&self) -> Option<String> {
        self.h
            .query_all_by(|n| n.live() == Live::Polite)
            .find_map(|n| {
                n.accesskit_node()
                    .value()
                    .filter(|v| v.starts_with("Step ") || v.starts_with("Schritt "))
            })
    }

    fn open_path(&self) -> Option<PathBuf> {
        let shell = self.h.state();
        let doc = shell.active()?;
        let state = shell.connection_mut_ref().state();
        state.document(doc)?.path.clone().map(PathBuf::from)
    }
}

/// A job with a layout, in a folder of its own: a copy of an example.
fn saved_job(folders: &Folders) -> PathBuf {
    let dir = folders.path("jobs");
    let from = folders.resources().join("examples/business-cards");
    fs::create_dir_all(dir.join("sources")).expect("made");
    for file in ["job.spork", "sources/business-cards.pdf"] {
        fs::copy(from.join(file), dir.join(file)).expect("copied");
    }
    fs::canonicalize(dir.join("job.spork")).expect("there")
}

#[test]
fn the_first_start_page_applies_every_choice_and_comes_once() {
    let folders = Folders::new();
    let mut app = start(&folders, Lang::De, true);
    app.shows("Willkommen bei Spork Imposer");
    let update = app
        .h
        .get_by_role_and_label(Role::CheckBox, "Beim Start nach Updates suchen");
    assert_eq!(update.accesskit_node().toggled(), Some(Toggled::False));
    assert!(!app.settings().update_check);
    // The language has the focus and takes effect at once.
    assert!(
        app.h
            .get_by_role_and_label(Role::RadioButton, "Deutsch")
            .is_focused()
    );
    app.radio("English");
    app.shows("Welcome to Spork Imposer");
    app.radio("cm");
    app.radio("Light");
    app.radio("No single keys");
    app.until("the choices", |h| {
        let s = &h.state().connection_mut_ref().state().settings;
        s.language == Some(spork_session::Language::En)
            && s.units == spork_session::Units::Cm
            && s.theme == Theme::Light
            && s.keymap == spork_session::Keymap::NoSingleKeys
    });
    assert!(!app.settings().first_run_done);
    app.click("Get started");
    app.until("done", |h| {
        h.state()
            .connection_mut_ref()
            .state()
            .settings
            .first_run_done
    });
    assert!(!app.has("Welcome to Spork Imposer"));
    drop(app);
    // The next start shows the start workspace.
    let mut again = start(&folders, Lang::En, true);
    again.h.run_steps(8);
    assert!(again.settings().first_run_done);
    assert!(!again.has("Welcome to Spork Imposer"));
    assert!(again.has("Choose PDF files…") || again.has("Recent"));
}

#[test]
fn mod_enter_leaves_the_first_start_page() {
    let folders = Folders::new();
    let mut app = start(&folders, Lang::En, true);
    app.shows("Welcome to Spork Imposer");
    app.h
        .key_press_modifiers(egui::Modifiers::COMMAND, Key::Enter);
    app.h.run_steps(4);
    app.until("done", |h| {
        h.state()
            .connection_mut_ref()
            .state()
            .settings
            .first_run_done
    });
}

#[test]
fn first_start_snapshots() {
    for (lang, lang_name) in [(Lang::De, "de"), (Lang::En, "en")] {
        for (theme, theme_name) in [(Theme::Dark, "dark"), (Theme::Light, "light")] {
            let folders = Folders::new();
            let mut session = session(&folders);
            let mut settings = session.settings().clone();
            settings.theme = theme;
            session
                .handle(Request::SetSettings {
                    settings: Box::new(settings),
                })
                .expect("set");
            drop(session);
            let mut app = start(&folders, lang, true);
            app.until("the lists", |h| {
                let state = h.state().connection_mut_ref().state();
                state.assets_of(spork_model::AssetKind::Press).is_some()
                    && state.assets_of(spork_model::AssetKind::Paper).is_some()
            });
            app.h.run_steps(6);
            let _ = common::snapshot(
                &mut app.h,
                &format!("first-run-{lang_name}-{theme_name}"),
                theme == Theme::Light,
                false,
            );
        }
    }
}

#[test]
fn the_tour_goes_through_five_steps_with_the_keyboard() {
    let folders = Folders::new();
    let mut app = start(&folders, Lang::En, true);
    app.shows("Welcome to Spork Imposer");
    app.click("Start the tour");
    app.until("the example", |h| h.state().active().is_some());
    assert!(app.settings().first_run_done);
    let expected = [
        "Step 1 of 5: Every task has its workspace.",
        "Step 2 of 5: Drop a PDF here.",
        "Step 3 of 5: Every value is here, with where it comes from.",
        "Step 4 of 5: Findings lead to the place they are about.",
        "Step 5 of 5: Every command is found with Ctrl+K. \"Export\" writes the print files.",
    ];
    for (step, text) in expected.iter().enumerate() {
        assert_eq!(app.h.state().tour_step(), Some(step));
        assert_eq!(app.live().as_deref(), Some(*text), "step {step}");
        if step < 4 {
            // "Next" has the focus.
            app.press(Key::Enter);
        }
    }
    app.click("Back");
    assert_eq!(app.h.state().tour_step(), Some(3));
    app.press(Key::Escape);
    assert_eq!(app.h.state().tour_step(), None);
    assert_eq!(app.live(), None);
    // The command starts it again.
    app.run("help.tour", json!({}));
    assert_eq!(app.h.state().tour_step(), Some(0));
    app.click("End");
    assert_eq!(app.h.state().tour_step(), None);
}

#[test]
fn f1_opens_the_page_of_the_focused_field_or_of_its_panel() {
    let folders = Folders::new();
    let job = saved_job(&folders);
    let mut app = start(&folders, Lang::De, false);
    app.run("file.open_recent", json!({ "path": job }));
    app.until("the job", |h| h.state().active().is_some());
    app.run("window.panel", json!({ "panel": "inspector" }));
    app.shows("Kunde");
    let english = app.h.state().texts().lang() == Lang::En;
    assert!(!english);
    for (label, anchor) in [
        ("Kunde", "#field-job-meta-customer"),
        ("Auftragsnummer", ""),
    ] {
        app.h.get_by_role_and_label(Role::TextInput, label).focus();
        app.h.run_steps(3);
        app.press(Key::F1);
        let url = app.opener.opened().pop().expect("a page");
        assert!(url.starts_with("file://"), "{url}");
        assert!(
            url.ends_with(&format!("/help/de/panel-inspector.html{anchor}")),
            "{url}"
        );
    }
}

#[test]
fn an_example_is_copied_and_a_reset_is_asked_for() {
    let folders = Folders::new();
    let mut app = start(&folders, Lang::En, false);
    app.run("help.examples", json!({}));
    app.shows("Folded flyer");
    app.click("Open \"Business cards\"");
    app.until("the example", |h| h.state().active().is_some());
    let copy = folders.path("data").join("examples/business-cards");
    assert_eq!(
        app.open_path().map(|p| fs::canonicalize(p).expect("there")),
        Some(fs::canonicalize(copy.join("job.spork")).expect("there"))
    );
    app.run("file.close", json!({}));
    app.until("closed", |h| h.state().active().is_none());
    let changed = copy.join("mine.txt");
    fs::write(&changed, "mine").expect("written");
    // "Open the existing one" keeps what is there.
    app.run("help.examples", json!({}));
    app.click("Open \"Business cards\"");
    app.shows("Reset the example?");
    app.click("Open the existing one");
    app.until("the example", |h| h.state().active().is_some());
    assert_eq!(fs::read_to_string(&changed).expect("read"), "mine");
    app.run("file.close", json!({}));
    app.until("closed", |h| h.state().active().is_none());
    // "Reset" writes it afresh.
    app.run("help.examples", json!({}));
    app.click("Open \"Business cards\"");
    app.shows("Reset the example?");
    app.click("Reset");
    app.until("the example", |h| h.state().active().is_some());
    assert!(!changed.exists());
}

#[test]
fn a_saved_job_gets_a_thumbnail_that_goes_with_its_entry() {
    let folders = Folders::new();
    let job = saved_job(&folders);
    let cache = folders.path("cache");
    let path = job.to_string_lossy().into_owned();
    let picture = recent::path(&cache, &path);
    let mut app = start(&folders, Lang::En, false);
    app.run("file.open_recent", json!({ "path": job }));
    app.until("the job", |h| h.state().active().is_some());
    assert!(!picture.exists());
    app.run("file.save", json!({}));
    app.until("the thumbnail", |_| picture.is_file());
    let image = recent::Thumbnail::read(&picture).expect("a thumbnail");
    assert!(image.width <= recent::MAX_WIDTH && image.height <= recent::MAX_HEIGHT);
    // Closing a saved job draws it again.
    fs::remove_file(&picture).expect("removed");
    app.run("file.close", json!({}));
    app.until("closed", |h| h.state().active().is_none());
    assert!(picture.is_file());

    // A file that is gone is said to be so and can be taken out of the list.
    app.run("window.panel", json!({ "panel": "recent" }));
    app.h.run_steps(6);
    fs::remove_file(&job).expect("removed");
    app.shows("Remove from the list");
    app.click("Remove from the list");
    app.until("forgotten", |h| {
        h.state()
            .connection_mut_ref()
            .state()
            .settings
            .recent_files
            .is_empty()
    });
    assert!(!picture.exists());
}

/// "Save as" draws the thumbnail of the new file and leaves the one of the old file alone.
#[test]
fn save_as_draws_the_thumbnail_of_the_new_file() {
    let folders = Folders::new();
    let job = saved_job(&folders);
    let cache = folders.path("cache");
    let old = recent::path(&cache, &job.to_string_lossy());
    let mut app = start(&folders, Lang::En, false);
    app.run("file.open_recent", json!({ "path": job }));
    app.until("the job", |h| h.state().active().is_some());
    app.run("file.save_as", json!({}));
    let renamed = folders.path("jobs").join("renamed.spork");
    app.until("the saved copy", |_| renamed.is_file());
    let new = recent::path(
        &cache,
        &fs::canonicalize(&renamed).expect("there").to_string_lossy(),
    );
    app.until("the thumbnail of the new file", |_| new.is_file());
    assert!(
        !old.exists(),
        "the old file keeps no thumbnail of the new one"
    );
}

#[test]
fn clearing_the_list_removes_every_thumbnail() {
    let folders = Folders::new();
    let job = saved_job(&folders);
    let cache = folders.path("cache");
    let picture = recent::path(&cache, &job.to_string_lossy());
    let mut app = start(&folders, Lang::En, false);
    app.run("file.open_recent", json!({ "path": job }));
    app.until("the job", |h| h.state().active().is_some());
    app.run("file.close", json!({}));
    app.until("closed", |h| h.state().active().is_none());
    assert!(picture.is_file());
    app.run("window.panel", json!({ "panel": "recent" }));
    app.shows("Clear list");
    app.click("Clear list");
    app.until("gone", |_| !recent::folder(&cache).exists());
}

/// The front of the first sheet: white paper, the pages from the lowest level of the tile cache
/// in their slots, grey where there is no image.
#[test]
fn a_thumbnail_draws_the_pages_from_the_tile_cache() {
    let size = (148.0, 210.0);
    let t = TestJob::new(2, size, 3.0).layout(
        Generator::NUpSequential {
            rows: 1,
            cols: 2,
            slot_size: Size::new(Length::mm(size.0), Length::mm(size.1)),
            order: NUpOrder::ZRow,
            copies_per_page: 1,
            fill_last_sheet: FillLastSheet::Blank,
            duplex_mode: DuplexMode::Off,
        },
        (450.0, 320.0),
        WorkStyle::Simplex,
    );
    let sheet = t.impose().sheets.remove(0);
    let sources: Vec<_> = t.job.sources.iter().cloned().collect();
    let metas: HashMap<_, _> = t.sources.clone().into_iter().collect();
    let dir = tempfile::tempdir().expect("a folder");
    let draw = || {
        recent::draw(&recent::Input {
            sheet: &sheet,
            sources: &sources,
            metas: &metas,
            caches: &[dir.path().to_path_buf()],
        })
        .expect("a thumbnail")
    };
    let count = |image: &recent::Thumbnail, colour: [u8; 3]| {
        image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[..3] == colour)
            .count()
    };
    let without = draw();
    assert_eq!((without.width, without.height), (281, 200));
    assert!(count(&without, [224, 224, 224]) > 10_000, "missing pages");
    assert!(count(&without, [255, 255, 255]) > 1_000, "paper");
    // A red image of the first page only.
    let cache = DiskCache::open(dir.path(), 1 << 20, 0);
    let sha = Sha::new(&sources[0].sha256).expect("a checksum");
    let red = [200, 0, 0, 255].repeat(16);
    cache.put(&TileKey::new(sha, 0, 0, 0, 0), 4, 4, &red);
    let with = draw();
    assert!(count(&with, [200, 0, 0]) > 5_000);
    assert!(count(&with, [224, 224, 224]) > 5_000);
}
