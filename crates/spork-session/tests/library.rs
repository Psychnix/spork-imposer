// SPDX-License-Identifier: GPL-3.0-or-later

//! The library folders of the session (spec `session-rpc` 9, `ui/files.md` 12) and
//! `clear_caches`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::json;
use spork_geom::{PageBoxes, Rect};
use spork_library::{Layer, Library, LibraryDirs};
use spork_model::analysis::{
    ANALYSIS_VERSION, PageMeta, PreflightReport, SourceAnalysis, SourceMeta,
};
use spork_model::job::{SourceDoc, SourceKind, SourceStatus};
use spork_model::{Asset, AssetKind, SourceId};
use spork_session::{
    AnalysisCache, Command, DocId, Event, Identity, LibraryLayer, Request, Response, Session,
    Settings, Slice, TeamLibrary,
};
use uuid::Uuid;

fn paper(id: &str, name: &str) -> Asset {
    serde_json::from_value(json!({"paper": {
        "id": id, "name": name, "weight_gsm": 90.0,
        "thickness": {"kind": "volume", "factor": 1.0}
    }}))
    .expect("a paper")
}

/// Writes `asset` into the folder `dir` as a library does.
fn put(dir: &Path, asset: Asset) -> PathBuf {
    let mut library = Library::load(&LibraryDirs {
        team: Vec::new(),
        user: Some(dir.to_path_buf()),
    });
    library.save(asset, Layer::User).expect("saved")
}

fn session(user: &Path) -> Session {
    Session::new(Arc::new(Library::builtin()), Identity::default())
        .with_library_dirs(Some(user.to_path_buf()))
}

fn team_settings(s: &Session, dirs: &[(&Path, bool)]) -> Settings {
    let mut settings = s.settings().clone();
    settings.team_libraries = dirs
        .iter()
        .map(|(path, read_only)| TeamLibrary {
            path: path.display().to_string(),
            read_only: *read_only,
        })
        .collect();
    settings
}

fn set_team(s: &mut Session, dirs: &[(&Path, bool)]) {
    let settings = team_settings(s, dirs);
    s.handle(Request::SetSettings {
        settings: Box::new(settings),
    })
    .expect("set");
}

fn library_events(s: &mut Session) -> Vec<(usize, bool)> {
    s.take_events()
        .into_iter()
        .filter_map(|e| match e {
            Event::LibraryChanged { kinds, templates } => Some((kinds.len(), templates)),
            _ => None,
        })
        .collect()
}

fn papers(s: &mut Session) -> Vec<(String, LibraryLayer, bool)> {
    let Response::Assets { items } = s
        .handle(Request::ListAssets {
            kind: AssetKind::Paper,
            query: Some("team".into()),
            layer: None,
        })
        .expect("listed")
    else {
        panic!("not a list");
    };
    items
        .into_iter()
        .map(|i| (i.name, i.layer, i.writable))
        .collect()
}

#[test]
fn a_change_of_the_team_folders_reloads_and_an_unchanged_reload_is_silent() {
    let dir = tempfile::tempdir().expect("a folder");
    let (user, team) = (dir.path().join("user"), dir.path().join("team"));
    let file = put(&team, paper("paper.team", "Team paper"));
    let mut s = session(&user);
    assert!(papers(&mut s).is_empty());
    s.take_events();

    set_team(&mut s, &[(&team, false)]);
    assert_eq!(library_events(&mut s), [(7, true)]);
    assert_eq!(
        papers(&mut s),
        [("Team paper".into(), LibraryLayer::Team(0), true)]
    );

    // Nothing changed: no event, neither for a file written in another way.
    s.handle(Request::ReloadLibrary).expect("reloaded");
    let text = fs::read_to_string(&file).expect("read");
    fs::write(&file, format!("{text}\n\n")).expect("written");
    s.handle(Request::ReloadLibrary).expect("reloaded");
    assert!(library_events(&mut s).is_empty());
    // The reload knows the file as it is now: it can be saved over.
    s.handle(Request::SaveAsset {
        asset: Box::new(paper("paper.team", "Team paper 2")),
        layer: LibraryLayer::Team(0),
    })
    .expect("saved");
    library_events(&mut s);

    put(&team, paper("paper.team-b", "Second team paper"));
    let response = s.handle(Request::ReloadLibrary).expect("reloaded");
    assert_eq!(library_events(&mut s).len(), 1);
    let Response::LibraryStatus { teams, .. } = response else {
        panic!("not a status");
    };
    assert_eq!(teams[0].assets, 2);

    // Read-only is a change of the settings, not of the content.
    set_team(&mut s, &[(&team, true)]);
    assert!(library_events(&mut s).is_empty());
    assert!(!papers(&mut s)[0].2);
    // Other settings leave the library alone.
    let mut settings = s.settings().clone();
    settings.autosave_seconds = 120;
    s.handle(Request::SetSettings {
        settings: Box::new(settings),
    })
    .expect("set");
    assert!(library_events(&mut s).is_empty());
}

#[test]
fn the_status_names_the_folders_the_unreachable_ones_and_the_problems() {
    let dir = tempfile::tempdir().expect("a folder");
    let (user, team, gone) = (
        dir.path().join("user"),
        dir.path().join("team"),
        dir.path().join("gone"),
    );
    put(&team, paper("paper.team", "Team paper"));
    put(&user, paper("paper.mine", "Mine"));
    fs::write(user.join("papers/broken.json"), "{").expect("written");
    let mut s = session(&user);
    set_team(&mut s, &[(&team, true), (&gone, false)]);
    let Response::LibraryStatus {
        user: mine,
        teams,
        problems,
    } = s.handle(Request::LibraryStatus).expect("status")
    else {
        panic!("not a status");
    };
    let mine = mine.expect("a user folder");
    assert_eq!(
        (mine.path.as_str(), mine.assets),
        (user.to_str().unwrap(), 1)
    );
    let flags: Vec<_> = teams
        .iter()
        .map(|t| (t.read_only, t.reachable, t.assets))
        .collect();
    assert_eq!(flags, [(true, true, 1), (false, false, 0)]);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].layer, LibraryLayer::User);
    assert_eq!(problems[0].file, "papers/broken.json");

    // The folder that goes away is noticed by the next reload.
    s.take_events();
    fs::remove_dir_all(&team).expect("removed");
    s.handle(Request::ReloadLibrary).expect("reloaded");
    assert_eq!(library_events(&mut s).len(), 1);
    assert!(papers(&mut s).is_empty());
}

#[test]
fn a_session_without_library_folders_keeps_its_library() {
    let dir = tempfile::tempdir().expect("a folder");
    let team = dir.path().join("team");
    put(&team, paper("paper.team", "Team paper"));
    let mut s = Session::new(Arc::new(Library::builtin()), Identity::default());
    s.take_events();
    set_team(&mut s, &[(&team, false)]);
    s.handle(Request::ReloadLibrary).expect("reloaded");
    assert!(library_events(&mut s).is_empty());
    assert!(papers(&mut s).is_empty());
}

fn analysis(sha: char) -> SourceAnalysis {
    SourceAnalysis {
        version: ANALYSIS_VERSION,
        sha256: sha.to_string().repeat(64),
        size: 10,
        meta: SourceMeta {
            pdf_version: "1.7".into(),
            spot_alternates: Vec::new(),
            pages: vec![PageMeta {
                boxes: PageBoxes::media_only(Rect::new(0.0, 0.0, 100.0, 200.0)),
                spot_colors: Vec::new(),
                objects: None,
            }],
            spot_colors: Vec::new(),
            image: None,
        },
        report: PreflightReport::default(),
    }
}

#[test]
fn clear_caches_frees_the_files_and_keeps_the_analyses_of_open_documents() {
    let dir = tempfile::tempdir().expect("a folder");
    let cache = dir.path().join("analysis");
    let mut s = Session::new(Arc::new(Library::builtin()), Identity::default())
        .with_analysis_cache(AnalysisCache::with_dir(&cache));
    s.add_analysis(analysis('a'));
    s.add_analysis(analysis('b'));
    fs::write(cache.join("notes.txt"), "keep me").expect("written");
    let Response::Opened { doc, .. } = s
        .handle(Request::New { name: "A".into() })
        .expect("a document")
    else {
        panic!("not opened");
    };
    let source = SourceId::from(Uuid::from_u128(1));
    add_source(&mut s, doc, source, 'a');
    let size: u64 = ['a', 'b']
        .iter()
        .map(|c| {
            let file = cache.join(format!("{}.json", c.to_string().repeat(64)));
            fs::metadata(file).expect("there").len()
        })
        .sum();
    let revision = s.document(doc).expect("open").revision();
    let cleared = |s: &mut Session, analysis| match s
        .handle(Request::ClearCaches { analysis })
        .expect("cleared")
    {
        Response::CachesCleared { bytes } => bytes,
        other => panic!("{other:?}"),
    };
    assert_eq!(cleared(&mut s, false), 0);
    assert_eq!(cleared(&mut s, true), size);
    assert!(cache.join("notes.txt").exists());
    assert_eq!(fs::read_dir(&cache).expect("there").count(), 1);
    assert_eq!(s.document(doc).expect("open").revision(), revision);
    // The open document still has its analysis, the other one is forgotten.
    s.handle(Request::GetSlice {
        doc,
        slice: Slice::Analysis { source },
    })
    .expect("still analysed");
    let other = SourceId::from(Uuid::from_u128(2));
    add_source(&mut s, doc, other, 'b');
    let refused = s
        .handle(Request::GetSlice {
            doc,
            slice: Slice::Analysis { source: other },
        })
        .expect_err("gone");
    assert_eq!(refused.code, "no-analysis");
}

fn add_source(s: &mut Session, doc: DocId, id: SourceId, sha: char) {
    let source = SourceDoc {
        id,
        kind: SourceKind::Pdf,
        path_abs: format!("/jobs/{sha}.pdf"),
        path_rel: None,
        sha256: sha.to_string().repeat(64),
        size: 10,
        mtime: None,
        page_count: 1,
        fallback_dpi: None,
        password: None,
        color_info_cache_key: None,
        status: SourceStatus::Ok,
    };
    s.handle(Request::Dispatch {
        doc,
        command: Command::AddSource { source },
        if_revision: None,
    })
    .expect("added");
}
