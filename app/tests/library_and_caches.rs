// SPDX-License-Identifier: GPL-3.0-or-later

//! The team folders of the library and the caches in the app with a real session
//! (`docs/specs/ui/files.md` 16 no. 14 and 15).

#[path = "../../crates/spork-engine/tests/common/mod.rs"]
mod engine_common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use egui::accesskit::Role;
use egui::{Key, Modifiers, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use engine_common::TestJob;
use serde_json::{Value, json};
use spork_app::canvas::Render;
use spork_app::commands::invocation::Invocation;
use spork_app::commands::keymap::Os;
use spork_app::design;
use spork_app::panels::settings::{self, Group};
use spork_app::render::disk::DiskCache;
use spork_app::render::key::{Sha, TileKey};
use spork_app::session::Connection;
use spork_app::shell::chrome::Shell;
use spork_app::shell::files::{Answered, Ask, Picker, Purpose};
use spork_app::shell::recent;
use spork_app::texts::Texts;
use spork_i18n::Lang;
use spork_library::{Layer, Library, LibraryDirs};
use spork_model::analysis::{ANALYSIS_VERSION, PreflightReport, SourceAnalysis, sha256_of};
use spork_model::{Asset, Job, RenderContext};
use spork_session::{
    AnalysisCache, Cancel, ExportJob, Exported, Identity, LibraryLayer, Request, Response,
    RpcError, Secret, Session, SessionHandle, Settings, TaskSpec, TeamLibrary, Workers, task_error,
};

/// Every file is a PDF of one page; counts how often it was read.
struct Reader(Arc<AtomicUsize>);

impl Workers for Reader {
    fn analyze(
        &self,
        file: &Path,
        _password: Option<&Secret>,
        _fallback_dpi: Option<u32>,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<SourceAnalysis, RpcError> {
        self.0.fetch_add(1, Ordering::SeqCst);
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

fn session(dir: &Path, reads: &Arc<AtomicUsize>) -> Session {
    let identity = Identity {
        user: "tester".into(),
        host: "test-host".into(),
    };
    Session::new(Arc::new(Library::builtin()), identity)
        .with_context(RenderContext::default)
        .with_workers(Arc::new(Reader(reads.clone())))
        .with_analysis_cache(AnalysisCache::with_dir(dir.join("cache/analysis")))
        .with_library_dirs(Some(dir.join("data/library")))
}

struct App {
    h: Harness<'static, Shell>,
    dialogs: Dialogs,
}

/// The app on `session`, with its cache folder in `dir`.
fn start(dir: &Path, session: Session) -> App {
    let dialogs = Dialogs::default();
    let cache = dir.join("cache");
    let client = SessionHandle::spawn(session, || {});
    let mut connection = Connection::new(Box::new(client), Instant::now());
    connection.bootstrap();
    let mut shell = Shell::new(connection, Texts::new(Lang::En), None, Os::Linux)
        .with_picker(Box::new(dialogs.clone()));
    shell.set_render(Render {
        backend: None,
        cache_dir: cache.clone(),
    });
    let h = Harness::builder()
        .with_size(Vec2::new(1440.0, 900.0))
        .with_context_setup(design::fonts::install)
        .build_ui_state(|ui, shell: &mut Shell| shell.ui(ui, &mut |_, _| {}), shell);
    App { h, dialogs }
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

    fn shows_containing(&mut self, part: &str) {
        let part = part.to_owned();
        self.until(&part.clone(), move |h| {
            h.query_all_by_label_contains(&part).next().is_some()
        });
    }

    fn run(&mut self, command: &str, args: Value) {
        let ctx = self.h.ctx.clone();
        self.h
            .state_mut()
            .run(&ctx, &Invocation::with(command, args));
        self.h.run_steps(4);
    }

    fn click(&mut self, label: &str) {
        self.h
            .get_all_by_role_and_label(Role::Button, label)
            .last()
            .expect("the button")
            .click_accesskit();
        self.h.run_steps(6);
    }

    /// The library panel beside a new document, on the tab of the papers.
    fn open_papers(&mut self) {
        self.run("file.new", json!({}));
        self.until("a document", |h| h.state().active().is_some());
        self.h.run_steps(8);
        self.h.get_by_role_and_label(Role::Tab, "Impose").click();
        self.h.run_steps(8);
        self.run("window.panel", json!({"panel": "library"}));
        self.h.run_steps(8);
        self.h.get_by_role_and_label(Role::Tab, "Papers").click();
        self.h.run_steps(8);
    }

    fn open_settings(&mut self, group: Group) {
        self.run("file.settings", json!({}));
        settings::goto(&self.h.ctx, group, "");
        self.h.run_steps(6);
    }

    fn focus_lost_and_gained(&mut self) {
        self.h.input_mut().focused = false;
        self.h.run_steps(2);
        self.h.input_mut().focused = true;
        self.h.run_steps(4);
    }

    fn settings(&self) -> Settings {
        self.h.state().connection().state().settings.clone()
    }

    fn set_settings(&mut self, settings: Settings) {
        self.h
            .state_mut()
            .connection_mut()
            .send(Request::SetSettings {
                settings: Box::new(settings),
            });
        self.h.run_steps(4);
    }
}

fn files_below(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .flat_map(|e| {
            if e.path().is_dir() {
                files_below(&e.path())
            } else {
                vec![e.path()]
            }
        })
        .collect()
}

fn tile(page: u32) -> TileKey {
    TileKey::new(Sha::new(&"cd".repeat(32)).expect("sha"), page, 0, 0, 0)
}

/// An image in the tile cache of the canvas and of the panels, and a thumbnail.
fn fill(cache: &Path) {
    for root in [cache.to_path_buf(), cache.join("panels")] {
        let disk = DiskCache::open(&root, 1 << 20);
        disk.put(&tile(0), 4, 4, &[9; 64]);
        disk.save_index();
    }
    recent::Thumbnail {
        width: 2,
        height: 2,
        rgba: vec![0; 16],
    }
    .write(&recent::path(cache, "/jobs/a.spork"))
    .expect("a thumbnail");
}

fn tiles(cache: &Path) -> usize {
    files_below(&cache.join("tiles")).len() + files_below(&cache.join("panels/tiles")).len()
}

/// Acceptance test 14: the disk cache off holds no file; "Clear cache" empties the folders and
/// the session's analyses without reading the sources of the open job again.
#[test]
fn clearing_the_cache_empties_the_folders_and_reads_nothing_again() {
    let dir = tempfile::tempdir().expect("a folder");
    let reads = Arc::new(AtomicUsize::new(0));
    let source = dir.path().join("a.pdf");
    fs::write(&source, "a page").expect("written");
    let mut s = session(dir.path(), &reads);
    let Response::Opened { doc, .. } = s
        .handle(Request::New { name: "A".into() })
        .expect("a document")
    else {
        panic!("not opened");
    };
    s.handle(Request::StartTask {
        task: Box::new(TaskSpec::AddSources {
            doc,
            files: vec![source.display().to_string()],
            part: None,
            at: None,
            after: None,
            passwords: std::collections::BTreeMap::new(),
            remember: spork_session::Remember::Session,
        }),
    })
    .expect("started");
    assert!(s.wait_for_tasks(Duration::from_secs(30)));
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    let analyses = dir.path().join("cache/analysis");
    assert_eq!(files_below(&analyses).len(), 1);

    // An image nobody used for longer than the age limit goes at the start.
    let cache = dir.path().join("cache");
    fill(&cache);
    let old = cache
        .join("tiles/cd")
        .join("cd".repeat(32))
        .join("7-0-0-0.zst");
    fs::copy(old.with_file_name("0-0-0-0.zst"), &old).expect("copied");
    fs::File::options()
        .write(true)
        .open(&old)
        .and_then(|f| f.set_modified(SystemTime::now() - Duration::from_secs(60 * 86_400)))
        .expect("aged");

    let mut app = start(dir.path(), s);
    app.until("pruned", |_| !old.exists());
    assert!(cache.join("tiles/index.json").is_file());

    // The settings page shows sizes and offers to clear.
    app.open_settings(Group::History);
    app.shows("The cache may contain contents of your jobs.");
    app.shows_containing("Tiles: 0.0 MB");

    app.run("help.clear_cache", json!({}));
    app.shows_containing("MB freed");
    assert_eq!(tiles(&cache), 0, "{:?}", files_below(&cache));
    assert!(!recent::folder(&cache).exists());
    assert!(files_below(&analyses).is_empty());
    assert_eq!(reads.load(Ordering::SeqCst), 1, "nothing read again");

    // Off: what is there goes at once, and nothing is written there.
    fill(&cache);
    assert!(tiles(&cache) > 0);
    let mut off = app.settings();
    off.disk_cache_mb = 0;
    app.set_settings(off);
    app.until("the tiles are gone", |_| tiles(&cache) == 0);
}

fn paper(id: &str, name: &str) -> Asset {
    serde_json::from_value(json!({"paper": {
        "id": id, "name": name, "weight_gsm": 90.0,
        "thickness": {"kind": "volume", "factor": 1.0}
    }}))
    .expect("a paper")
}

fn save_into(dir: &Path, asset: Asset) {
    let mut library = Library::load(&LibraryDirs {
        team: Vec::new(),
        user: Some(dir.to_path_buf()),
    });
    library.save(asset, Layer::User).expect("saved");
}

/// Acceptance test 15, first part: adding a team folder shows its assets, an unreachable one is
/// marked, the order can be changed with the keyboard, and a folder is listed once.
#[test]
fn team_folders_are_added_marked_and_moved_on_the_settings_page() {
    let dir = tempfile::tempdir().expect("a folder");
    let reads = Arc::new(AtomicUsize::new(0));
    let (one, two) = (dir.path().join("team-one"), dir.path().join("team-two"));
    save_into(&one, paper("paper.one", "Paper of team one"));
    fs::create_dir_all(&two).expect("made");
    let mut app = start(dir.path(), session(dir.path(), &reads));
    app.h.run_steps(8);
    app.open_settings(Group::Library);
    app.shows("No team folders.");
    let before = app.h.state().connection().state().library_generation;

    locked(&app.dialogs.answers).push(one.clone());
    app.click("Add folder…");
    app.until("listed", |h| {
        h.query_all_by_label("Entries: 1").next().is_some()
    });
    assert_eq!(
        app.settings().team_libraries,
        [TeamLibrary {
            path: one.display().to_string(),
            read_only: false
        }]
    );
    assert!(app.h.state().connection().state().library_generation > before);
    assert_eq!(
        locked(&app.dialogs.asked).last().map(|a| a.purpose),
        Some(Purpose::TeamFolder)
    );

    // The same folder again is refused with a toast.
    locked(&app.dialogs.answers).push(one.clone());
    app.click("Add folder…");
    app.until("the toast", |h| {
        h.state()
            .toasts()
            .items()
            .iter()
            .any(|t| t.text == "This folder is already in the list.")
    });
    assert_eq!(app.settings().team_libraries.len(), 1);

    locked(&app.dialogs.answers).push(two.clone());
    app.click("Add folder…");
    app.until("two folders", |h| {
        h.query_all_by_label("Move up").count() == 2
    });

    // Alt+Up moves the row that has the focus, and the focus goes with it.
    app.h
        .get_all_by_role_and_label(Role::Button, "Remove")
        .last()
        .expect("the second row")
        .focus();
    app.h.run_steps(3);
    for (key, expected) in [(Key::ArrowUp, [&two, &one]), (Key::ArrowDown, [&one, &two])] {
        app.h.key_press_modifiers(Modifiers::ALT, key);
        let paths: Vec<String> = expected.iter().map(|p| p.display().to_string()).collect();
        app.until("moved", move |h| {
            h.state()
                .connection()
                .state()
                .settings
                .team_libraries
                .iter()
                .map(|t| t.path.clone())
                .collect::<Vec<_>>()
                == paths
        });
    }

    // The folder goes away; the focus of the window reads the library again.
    fs::remove_dir_all(&one).expect("removed");
    app.focus_lost_and_gained();
    app.shows("⚠ not reachable");
    app.until("its paper is gone", |h| {
        h.query_all_by_label("Entries: 0").count() == 2
    });
}

/// Acceptance test 15, second part: two sessions change the same asset; the second one is told
/// and has both ways out.
#[test]
fn a_change_by_another_session_offers_to_reload_or_to_save_a_copy() {
    let dir = tempfile::tempdir().expect("a folder");
    let reads = Arc::new(AtomicUsize::new(0));
    let team = dir.path().join("team");
    save_into(&team, paper("paper.team", "Team paper"));
    let settings = Settings {
        team_libraries: vec![TeamLibrary {
            path: team.display().to_string(),
            read_only: false,
        }],
        ..Settings::default()
    };
    let team_session = |reads: &Arc<AtomicUsize>| {
        let mut s = session(dir.path(), reads);
        s.handle(Request::SetSettings {
            settings: Box::new(settings.clone()),
        })
        .expect("set");
        s
    };
    let mut app = start(dir.path(), team_session(&reads));
    let mut other = team_session(&reads);
    let other_saves = |other: &mut Session, name: &str| {
        other.handle(Request::ReloadLibrary).expect("reloaded");
        other
            .handle(Request::SaveAsset {
                asset: Box::new(paper("paper.team", name)),
                layer: LibraryLayer::Team(0),
            })
            .expect("saved");
    };
    app.open_papers();
    app.shows("Team paper, Paper, Team 1");
    app.h
        .get_by_role_and_label(Role::ListItem, "Team paper, Paper, Team 1")
        .click();
    app.h.run_steps(8);
    app.click("Edit");
    app.shows("Edit Team paper");

    other_saves(&mut other, "Changed by a colleague");
    app.click("Save");
    app.shows("The file was changed since it was loaded.");
    app.h
        .get_by_role_and_label(Role::Button, "Reload and discard my change");
    app.h.get_by_role_and_label(Role::Button, "Save as a copy");

    // A copy keeps what is in the editor under a new id and leaves the other change alone.
    app.click("Save as a copy");
    app.until("the copy", |_| {
        team.join("papers/paper.team-kopie.json").is_file()
    });
    let text = fs::read_to_string(team.join("papers/paper.team-kopie.json")).expect("read");
    assert!(text.contains("Team paper (copy)"), "{text}");
    let original = fs::read_to_string(team.join("papers/paper.team.json")).expect("read");
    assert!(original.contains("Changed by a colleague"), "{original}");

    // Once more, and this time the change of the colleague wins.
    app.h
        .get_by_role_and_label(Role::ListItem, "Team paper, Paper, Team 1")
        .click();
    app.h.run_steps(8);
    app.click("Edit");
    other_saves(&mut other, "Changed again");
    app.click("Save");
    app.shows("The file was changed since it was loaded.");
    app.click("Reload and discard my change");
    app.shows("Reload?");
    app.click("Reload");
    app.shows("Changed again, Paper, Team 1");
    assert!(app.h.query_all_by_label("Save as a copy").next().is_none());

    // A change that arrives while the editor is open shows the bar before any save, so the old
    // values are never written over it.
    app.h
        .get_by_role_and_label(Role::ListItem, "Changed again, Paper, Team 1")
        .click();
    app.h.run_steps(8);
    app.click("Edit");
    app.shows("Edit Changed again");
    other_saves(&mut other, "Changed a third time");
    app.focus_lost_and_gained();
    app.shows("The file was changed since it was loaded.");
    // The reload took in the colleague's file, but Save stays closed until a way out is chosen.
    app.click("Save");
    app.h.run_steps(8);
    let original = fs::read_to_string(team.join("papers/paper.team.json")).expect("read");
    assert!(original.contains("Changed a third time"), "{original}");
    app.shows("The file was changed since it was loaded.");
}

/// A read-only team folder offers to copy the asset into the user's library.
#[test]
fn a_read_only_team_asset_is_copied_into_the_users_library_to_be_edited() {
    let dir = tempfile::tempdir().expect("a folder");
    let reads = Arc::new(AtomicUsize::new(0));
    let team = dir.path().join("team");
    save_into(&team, paper("paper.team", "Team paper"));
    let mut s = session(dir.path(), &reads);
    let mut settings = s.settings().clone();
    settings.team_libraries = vec![TeamLibrary {
        path: team.display().to_string(),
        read_only: true,
    }];
    s.handle(Request::SetSettings {
        settings: Box::new(settings),
    })
    .expect("set");
    let mut app = start(dir.path(), s);
    app.open_papers();
    app.shows("Team paper, Paper, Team 1");
    app.h
        .get_by_role_and_label(Role::ListItem, "Team paper, Paper, Team 1")
        .click();
    app.h.run_steps(8);
    app.click("Copy to my library and edit there");
    app.shows("Edit Team paper");
    let mine = dir.path().join("data/library/papers/paper.team.json");
    app.until("the copy", |_| mine.is_file());
}
