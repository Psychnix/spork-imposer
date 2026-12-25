// SPDX-License-Identifier: GPL-3.0-or-later

//! Recovery files and the settings of `files.md` 1.3 (`session-rpc.md` 10 and 10a).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::json;
use spork_library::Library;
use spork_model::PropertyPath;
use spork_model::common::EntityPath;
use spork_session::{
    AnalysisCache, Command, DocId, Identity, LockInfo, RecoveryItem, Request, Response, Session,
    Settings, TeamLibrary,
};

fn session(dir: &Path) -> Session {
    let identity = Identity {
        user: "anna".into(),
        host: "press-room".into(),
    };
    Session::new(Arc::new(Library::builtin()), identity).with_recovery_dir(dir.join("recovery"))
}

fn ask(s: &mut Session, request: Request) -> Response {
    s.handle(request).expect("the session answers")
}

fn opened(response: Response) -> (DocId, Option<LockInfo>) {
    match response {
        Response::Opened {
            doc, lock_holder, ..
        } => (doc, lock_holder),
        other => panic!("not opened: {other:?}"),
    }
}

fn new_job(s: &mut Session) -> DocId {
    opened(ask(
        s,
        Request::New {
            name: "Flyer".into(),
        },
    ))
    .0
}

fn rename(s: &mut Session, doc: DocId, name: &str) {
    let command = Command::SetProperty {
        path: PropertyPath {
            target: EntityPath::Job,
            pointer: "/meta/name".into(),
        },
        value: json!(name),
    };
    ask(
        s,
        Request::Dispatch {
            doc,
            command,
            if_revision: None,
        },
    );
}

fn list(s: &mut Session) -> Vec<RecoveryItem> {
    match ask(s, Request::ListRecovery) {
        Response::Recovery { items } => items,
        other => panic!("{other:?}"),
    }
}

fn write(s: &mut Session, doc: DocId, now: i64) -> String {
    match ask(s, Request::WriteRecovery { doc, now }) {
        Response::RecoveryWritten { entry } => entry,
        other => panic!("{other:?}"),
    }
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir.join("recovery"))
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    files.sort();
    files
}

#[test]
fn writing_leaves_the_document_as_it_is_and_saving_and_closing_remove_the_entry() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut s = session(dir.path());
    let doc = new_job(&mut s);
    let before = {
        let d = s.document(doc).expect("open");
        (d.revision(), d.is_dirty(), d.job().clone())
    };
    let entry = write(&mut s, doc, 1000);
    let d = s.document(doc).expect("open");
    assert_eq!((d.revision(), d.is_dirty(), d.job().clone()), before);
    assert_eq!(files(dir.path()).len(), 2);
    let items = list(&mut s);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].entry, entry);
    assert_eq!(items[0].meta.name, "Flyer");
    assert_eq!(items[0].meta.path, None);
    assert_eq!(items[0].meta.written, 1000);
    assert_eq!(items[0].meta.host, "press-room");
    assert_eq!(items[0].meta.pid, std::process::id());

    // The same job again: one entry, the new one.
    rename(&mut s, doc, "Flyer 2");
    write(&mut s, doc, 2000);
    assert_eq!(list(&mut s)[0].meta.name, "Flyer 2");

    // What a save writes is what the entry holds.
    let kept = fs::read(dir.path().join("recovery").join(format!("{entry}.spork"))).expect("kept");
    let job = dir.path().join("job.spork");
    ask(
        &mut s,
        Request::SaveAs {
            doc,
            path: job.display().to_string(),
        },
    );
    assert_eq!(fs::read(&job).expect("saved"), kept);
    assert!(files(dir.path()).is_empty(), "saving removes the entry");

    rename(&mut s, doc, "Flyer 3");
    write(&mut s, doc, 3000);
    ask(&mut s, Request::Save { doc, force: false });
    assert!(files(dir.path()).is_empty(), "saving removes the entry");

    rename(&mut s, doc, "Flyer 4");
    write(&mut s, doc, 4000);
    ask(&mut s, Request::Close { doc, discard: true });
    assert!(files(dir.path()).is_empty(), "closing removes the entry");
}

#[test]
fn a_document_that_did_not_write_an_entry_leaves_it_alone() {
    let dir = tempfile::tempdir().expect("a folder");
    let job = dir.path().join("job.spork");
    let mut s = session(dir.path());
    let doc = new_job(&mut s);
    ask(
        &mut s,
        Request::SaveAs {
            doc,
            path: job.display().to_string(),
        },
    );
    rename(&mut s, doc, "Changed");
    write(&mut s, doc, 1000);
    drop(s);

    // The next run opens the job itself and closes it: what can be restored stays.
    let mut s = session(dir.path());
    // The first session ended without releasing anything it did not drop.
    let (doc, _) = opened(ask(
        &mut s,
        Request::Open {
            path: job.display().to_string(),
            read_only: true,
            take_over_lock: false,
            unpack_to: None,
        },
    ));
    ask(
        &mut s,
        Request::Close {
            doc,
            discard: false,
        },
    );
    assert_eq!(list(&mut s).len(), 1);
}

#[test]
fn an_entry_opens_unsaved_with_the_file_of_the_job_and_can_be_discarded() {
    let dir = tempfile::tempdir().expect("a folder");
    let job = dir.path().join("job.spork");
    let mut first = session(dir.path());
    let doc = new_job(&mut first);
    ask(
        &mut first,
        Request::SaveAs {
            doc,
            path: job.display().to_string(),
        },
    );
    rename(&mut first, doc, "Changed");
    let entry = write(&mut first, doc, 1000);
    let original = fs::read(&job).expect("the job");

    // While the first session holds the job, the entry opens without a file.
    let mut second = session(dir.path());
    let (locked, holder) = opened(ask(
        &mut second,
        Request::OpenRecovery {
            entry: entry.clone(),
        },
    ));
    assert_eq!(holder.map(|h| h.user), Some("anna".to_owned()));
    let d = second.document(locked).expect("open");
    assert!(d.path().is_none() && d.is_dirty());
    assert_eq!(d.job().meta.name, "Changed");
    drop(second);
    drop(first);

    let mut third = session(dir.path());
    let (doc, holder) = opened(ask(
        &mut third,
        Request::OpenRecovery {
            entry: entry.clone(),
        },
    ));
    assert_eq!(holder, None);
    let d = third.document(doc).expect("open");
    assert_eq!(d.path(), Some(job.as_path()));
    assert!(d.is_dirty() && d.history().cursor() == 0);
    assert_eq!(fs::read(&job).expect("the job"), original, "untouched");
    assert_eq!(list(&mut third).len(), 1, "kept until saved or closed");

    ask(
        &mut third,
        Request::DiscardRecovery {
            entry: entry.clone(),
        },
    );
    assert!(files(dir.path()).is_empty());
    // Discarding what is not there, or a name that is no entry, is no error.
    ask(
        &mut third,
        Request::DiscardRecovery {
            entry: entry.clone(),
        },
    );
    ask(
        &mut third,
        Request::DiscardRecovery {
            entry: "../job".into(),
        },
    );
    assert!(job.is_file());
}

#[test]
fn the_lock_the_writer_left_behind_is_taken_over() {
    let dir = tempfile::tempdir().expect("a folder");
    let job = dir.path().join("job.spork");
    let mut s = session(dir.path());
    let doc = new_job(&mut s);
    ask(
        &mut s,
        Request::SaveAs {
            doc,
            path: job.display().to_string(),
        },
    );
    rename(&mut s, doc, "Changed");
    let entry = write(&mut s, doc, 1000);
    drop(s);
    // As after a crash: the entry and the lock name a process that is not this one.
    let meta = dir.path().join("recovery").join(format!("{entry}.json"));
    let mut json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&meta).expect("meta")).expect("json");
    json["pid"] = json!(1_999_999);
    fs::write(&meta, json.to_string()).expect("meta");
    let lock = dir.path().join(".job.spork.lock");
    fs::write(
        &lock,
        r#"{"user":"anna","host":"press-room","pid":1999999,"since":1,"token":"x"}"#,
    )
    .expect("a lock");

    let mut s = session(dir.path());
    let (doc, holder) = opened(ask(&mut s, Request::OpenRecovery { entry }));
    assert_eq!(holder, None);
    assert_eq!(s.document(doc).expect("open").path(), Some(job.as_path()));
    // Restored, the entry names this process, so another instance does not offer it again.
    let items = list(&mut s);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].meta.pid, std::process::id());
    assert_eq!(items[0].meta.host, "press-room");
}

#[test]
fn a_restored_job_asks_before_saving_over_a_file_changed_since() {
    let dir = tempfile::tempdir().expect("a folder");
    let job = dir.path().join("job.spork");
    let mut s = session(dir.path());
    let doc = new_job(&mut s);
    ask(
        &mut s,
        Request::SaveAs {
            doc,
            path: job.display().to_string(),
        },
    );
    rename(&mut s, doc, "Changed");
    let entry = write(&mut s, doc, 1000);
    // As after a crash: the session ends without closing, its lock is taken over below.
    drop(s);
    // Someone else changes the file before the entry is restored.
    let mut text = fs::read_to_string(&job).expect("the job");
    text.push('\n');
    fs::write(&job, text).expect("changed");

    let mut s = session(dir.path());
    let lock = dir.path().join(".job.spork.lock");
    let _ = fs::remove_file(&lock);
    let (doc, _) = opened(ask(&mut s, Request::OpenRecovery { entry }));
    let refused = s
        .handle(Request::Save { doc, force: false })
        .expect_err("the file was changed since the entry was written");
    assert_eq!(refused.code, "changed-on-disk");
    ask(&mut s, Request::Save { doc, force: true });
}

#[test]
fn undoing_back_to_the_saved_state_removes_the_entry() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut s = session(dir.path());
    let doc = new_job(&mut s);
    ask(
        &mut s,
        Request::SaveAs {
            doc,
            path: dir.path().join("job.spork").display().to_string(),
        },
    );
    rename(&mut s, doc, "Changed");
    write(&mut s, doc, 1000);
    assert_eq!(list(&mut s).len(), 1);
    ask(&mut s, Request::Undo { doc });
    assert!(!s.document(doc).expect("open").is_dirty());
    assert!(
        list(&mut s).is_empty(),
        "the entry held changes that were taken back"
    );
}

#[test]
fn two_open_copies_of_a_job_keep_their_own_entries() {
    let dir = tempfile::tempdir().expect("a folder");
    let original = dir.path().join("a.spork");
    let copy = dir.path().join("b.spork");
    let mut s = session(dir.path());
    let first = new_job(&mut s);
    ask(
        &mut s,
        Request::SaveAs {
            doc: first,
            path: original.display().to_string(),
        },
    );
    ask(
        &mut s,
        Request::SaveAs {
            doc: first,
            path: copy.display().to_string(),
        },
    );
    // The original opened again: the same job id in a second document.
    let (second, _) = opened(ask(
        &mut s,
        Request::Open {
            path: original.display().to_string(),
            read_only: false,
            take_over_lock: false,
            unpack_to: None,
        },
    ));
    rename(&mut s, first, "Copy");
    rename(&mut s, second, "Original");
    let a = write(&mut s, first, 1000);
    let b = write(&mut s, second, 1001);
    assert_ne!(a, b);
    assert_eq!(write(&mut s, first, 1002), a, "a document keeps its entry");
    let mut names: Vec<String> = list(&mut s)
        .into_iter()
        .map(|item| item.meta.name)
        .collect();
    names.sort();
    assert_eq!(names, ["Copy", "Original"]);

    // An entry of an earlier run that was not restored is not overwritten either.
    drop(s);
    let mut s = session(dir.path());
    let (doc, _) = opened(ask(
        &mut s,
        Request::Open {
            path: copy.display().to_string(),
            read_only: false,
            take_over_lock: true,
            unpack_to: None,
        },
    ));
    rename(&mut s, doc, "Third");
    let c = write(&mut s, doc, 1003);
    assert!(c != a && c != b);
    assert_eq!(list(&mut s).len(), 3);
    // Each name opens.
    for entry in [a, b, c] {
        opened(ask(&mut s, Request::OpenRecovery { entry }));
    }
}

#[test]
fn the_entry_names_the_file_with_an_absolute_path() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut s = session(dir.path());
    let doc = new_job(&mut s);
    // A relative path, as a caller may give it; the test runs in the crate folder.
    let name = format!("recovery-relative-{}.spork", std::process::id());
    ask(
        &mut s,
        Request::SaveAs {
            doc,
            path: name.clone(),
        },
    );
    rename(&mut s, doc, "Changed");
    write(&mut s, doc, 1000);
    let items = list(&mut s);
    let path = PathBuf::from(items[0].meta.path.clone().expect("a file"));
    assert!(path.is_absolute(), "{path:?}");
    assert!(path.ends_with(&name));
    ask(&mut s, Request::Close { doc, discard: true });
    let _ = fs::remove_file(&name);
    let _ = fs::remove_file(format!(".{name}.lock"));
}

#[test]
fn what_cannot_be_read_or_has_no_folder_fails() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut s = session(dir.path());
    let entry = "00000000-0000-0000-0000-000000000001";
    let recovery = dir.path().join("recovery");
    fs::create_dir_all(&recovery).expect("folder");
    // A job file without metadata is passed over.
    fs::write(recovery.join(format!("{entry}.spork")), "{}").expect("file");
    assert!(list(&mut s).is_empty());
    let meta = json!({
        "job_id": entry, "name": "x", "path": null, "revision": 1, "written": 1,
        "pid": 1, "host": "h", "app_version": "0",
    });
    fs::write(recovery.join(format!("{entry}.json")), meta.to_string()).expect("file");
    assert_eq!(list(&mut s).len(), 1);
    let error = s
        .handle(Request::OpenRecovery {
            entry: entry.into(),
        })
        .expect_err("no job");
    assert_eq!(error.code, "load-failed");

    let mut without = Session::new(Arc::new(Library::builtin()), Identity::default());
    let error = without
        .handle(Request::ListRecovery)
        .expect_err("no folder");
    assert_eq!(error.code, "io");
}

#[test]
fn the_new_settings_have_their_defaults_and_limits() {
    let d = Settings::default();
    assert_eq!((d.autosave_seconds, d.cache_max_age_days), (60, 30));
    assert!(d.team_libraries.is_empty() && !d.reload_changed_sources && !d.first_run_done);
    for (given, kept) in [(0, 0), (1, 15), (15, 15), (600, 600), (9999, 3600)] {
        let s = Settings {
            autosave_seconds: given,
            ..Settings::default()
        };
        assert_eq!(s.normalized().autosave_seconds, kept, "{given}");
    }
    let dir = tempfile::tempdir().expect("a folder");
    fs::write(
        dir.path().join("settings.json"),
        r#"{"autosave_seconds":5,"cache_max_age_days":0,"first_run_done":true,
            "reload_changed_sources":true,"team_libraries":[{"path":"/team"}]}"#,
    )
    .expect("settings");
    let s =
        Session::new(Arc::new(Library::builtin()), Identity::default()).with_config_dir(dir.path());
    let got = s.settings();
    assert_eq!((got.autosave_seconds, got.cache_max_age_days), (15, 0));
    assert!(got.first_run_done && got.reload_changed_sources);
    assert_eq!(
        got.team_libraries,
        vec![TeamLibrary {
            path: "/team".into(),
            read_only: false
        }]
    );
}

#[test]
fn old_analyses_are_removed_at_the_start_unless_the_age_is_unlimited() {
    let dir = tempfile::tempdir().expect("a folder");
    let cache = dir.path().join("analysis");
    fs::create_dir_all(&cache).expect("folder");
    let old = cache.join(format!("{}.json", "a".repeat(64)));
    let fresh = cache.join(format!("{}.json", "b".repeat(64)));
    let other = cache.join("notes.txt");
    let long_ago = SystemTime::now() - Duration::from_secs(40 * 24 * 60 * 60);
    for path in [&old, &fresh, &other] {
        fs::write(path, "{}").expect("file");
    }
    for path in [&old, &other] {
        let file = fs::File::options().write(true).open(path).expect("open");
        file.set_modified(long_ago).expect("time");
    }
    let mut unlimited = session(dir.path()).with_analysis_cache(AnalysisCache::with_dir(&cache));
    let settings = Settings {
        cache_max_age_days: 0,
        ..Settings::default()
    };
    ask(
        &mut unlimited,
        Request::SetSettings {
            settings: Box::new(settings),
        },
    );
    unlimited.prune_caches();
    assert!(old.exists());

    let mut s = session(dir.path()).with_analysis_cache(AnalysisCache::with_dir(&cache));
    s.prune_caches();
    assert!(!old.exists() && fresh.exists() && other.exists());
}
