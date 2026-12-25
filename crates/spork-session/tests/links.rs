// SPDX-License-Identifier: GPL-3.0-or-later

//! Linked files of the sources with a real session (`ui/files.md` A6 to A8, 16 no. 6 to 8):
//! real files, the workers in the process read them.

#[path = "../../spork-engine/tests/common/mod.rs"]
mod common;

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use common::TestJob;
use spork_library::Library;
use spork_model::RenderContext;
use spork_model::analysis::{ANALYSIS_VERSION, PreflightReport, SourceAnalysis, sha256_of};
use spork_model::common::SourceId;
use spork_model::job::SourceStatus;
use spork_session::{
    Cancel, DocId, ExportJob, Exported, Identity, MatchKind, RelinkItem, Request, Response,
    RpcError, Secret, Session, SourceCandidate, SourceCheck, TaskSpec, Workers, task_error,
};

/// Reads a file whose content is `pages:<n>:<anything>`.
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
        let text = String::from_utf8_lossy(&content);
        let pages: usize = text
            .strip_prefix("pages:")
            .and_then(|rest| rest.split(':').next())
            .and_then(|n| n.parse().ok())
            .ok_or_else(|| task_error("task-failed", "not a file"))?;
        progress(1, 1);
        let meta = TestJob::new(pages, (210.0, 297.0), 3.0)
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
        _job: &spork_model::Job,
        _export: &ExportJob,
        _cancel: &Cancel,
    ) -> Result<Exported, RpcError> {
        Err(task_error("task-failed", "no export"))
    }
}

fn session(user: &str) -> Session {
    let identity = Identity {
        user: user.into(),
        host: "press-room".into(),
    };
    Session::new(Arc::new(Library::builtin()), identity)
        .with_context(RenderContext::default)
        .with_workers(Arc::new(Reader))
}

fn ask(s: &mut Session, request: Request) -> Response {
    s.handle(request).expect("the session answers")
}

fn doc_of(response: Response) -> (DocId, bool) {
    match response {
        Response::Opened { doc, read_only, .. } => (doc, read_only),
        other => panic!("not opened: {other:?}"),
    }
}

fn run(s: &mut Session, spec: TaskSpec) {
    ask(
        s,
        Request::StartTask {
            task: Box::new(spec),
        },
    );
    assert!(s.wait_for_tasks(Duration::from_secs(30)));
}

fn file(dir: &Path, name: &str, content: &str) -> String {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
    fs::write(&path, content).expect("written");
    path.display().to_string()
}

/// A saved job `job.spork` in `dir` with the sources at `files`.
fn job_with(s: &mut Session, dir: &Path, files: &[String]) -> DocId {
    let (doc, _) = doc_of(ask(s, Request::New { name: "Job".into() }));
    run(
        s,
        TaskSpec::AddSources {
            doc,
            files: files.to_vec(),
            part: None,
            at: None,
            after: None,
            passwords: Default::default(),
            remember: Default::default(),
        },
    );
    ask(
        s,
        Request::SaveAs {
            doc,
            path: dir.join("job.spork").display().to_string(),
        },
    );
    doc
}

fn check(s: &mut Session, doc: DocId) -> Vec<SourceCheck> {
    match ask(s, Request::CheckSources { doc }) {
        Response::SourcesChecked { sources, .. } => sources,
        other => panic!("{other:?}"),
    }
}

fn steps(s: &Session, doc: DocId) -> Vec<String> {
    s.document(doc)
        .expect("open")
        .history()
        .items()
        .iter()
        .map(|i| i.label.key.clone())
        .collect()
}

fn ids(s: &Session, doc: DocId) -> Vec<SourceId> {
    s.document(doc)
        .expect("open")
        .job()
        .sources
        .iter()
        .map(|src| src.id)
        .collect()
}

fn find(s: &mut Session, doc: DocId, dir: &Path) -> Vec<SourceCandidate> {
    match ask(
        s,
        Request::FindSources {
            doc,
            dir: dir.display().to_string(),
        },
    ) {
        Response::SourceCandidates { items } => items,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_file_moved_into_the_folder_of_the_job_is_linked_there() {
    let dir = tempfile::tempdir().expect("folder");
    let home = dir.path().join("job");
    fs::create_dir(&home).expect("folder");
    let old = file(dir.path(), "in/a.pdf", "pages:2:a");
    let mut s = session("anna");
    let doc = job_with(&mut s, &home, std::slice::from_ref(&old));
    let before = steps(&s, doc).len();
    fs::rename(&old, home.join("a.pdf")).expect("moved");

    let checked = check(&mut s, doc);
    assert_eq!(checked[0].status, SourceStatus::Ok);
    assert_eq!(Path::new(&checked[0].path), home.join("a.pdf"));
    let source = &s.document(doc).expect("open").job().sources[0];
    assert_eq!(Path::new(&source.path_abs), home.join("a.pdf"));
    assert_eq!(source.path_rel.as_deref(), Some("a.pdf"));
    let all = steps(&s, doc);
    assert_eq!(all.len(), before + 1, "one step");
    assert_eq!(
        all.last().map(String::as_str),
        Some("history-check-sources")
    );
}

#[test]
fn a_read_only_job_does_not_count_a_file_it_cannot_link() {
    let dir = tempfile::tempdir().expect("folder");
    let home = dir.path().join("job");
    fs::create_dir(&home).expect("folder");
    let old = file(dir.path(), "in/a.pdf", "pages:2:a");
    let mut first = session("anna");
    job_with(&mut first, &home, std::slice::from_ref(&old));
    fs::rename(&old, home.join("a.pdf")).expect("moved");
    // Opened read-only, the job cannot take the new path; export would not find the file.
    let mut second = session("ben");
    let (doc, read_only) = doc_of(ask(
        &mut second,
        Request::Open {
            path: home.join("job.spork").display().to_string(),
            read_only: true,
            take_over_lock: false,
            unpack_to: None,
        },
    ));
    assert!(read_only);
    let checked = check(&mut second, doc);
    assert_eq!(checked[0].status, SourceStatus::Missing);
    let source = &second.document(doc).expect("open").job().sources[0];
    assert_eq!(Path::new(&source.path_abs), Path::new(&old));
}

#[test]
fn a_file_of_the_same_name_but_other_content_stays_missing() {
    let dir = tempfile::tempdir().expect("folder");
    let home = dir.path().join("job");
    fs::create_dir(&home).expect("folder");
    let old = file(dir.path(), "in/a.pdf", "pages:2:a");
    let mut s = session("anna");
    let doc = job_with(&mut s, &home, std::slice::from_ref(&old));
    fs::remove_file(&old).expect("removed");
    file(&home, "a.pdf", "pages:2:b");
    assert_eq!(check(&mut s, doc)[0].status, SourceStatus::Missing);
}

#[test]
fn a_renamed_file_relinks_without_a_change_of_content() {
    let dir = tempfile::tempdir().expect("folder");
    let old = file(dir.path(), "in/a.pdf", "pages:2:a");
    let mut s = session("anna");
    let doc = job_with(&mut s, dir.path(), std::slice::from_ref(&old));
    let new = dir.path().join("in/renamed.pdf");
    fs::rename(&old, &new).expect("renamed");
    let sha = s.document(doc).expect("open").job().sources[0]
        .sha256
        .clone();
    let source = ids(&s, doc)[0];
    run(
        &mut s,
        TaskSpec::ReplaceSource {
            doc,
            source,
            file: new.display().to_string(),
            password: None,
            remember: Default::default(),
        },
    );
    let source = &s.document(doc).expect("open").job().sources[0];
    assert_eq!(source.sha256, sha);
    assert_eq!(source.status, SourceStatus::Ok);
}

#[test]
fn a_moved_folder_is_found_by_content_and_relinked_in_one_step() {
    let dir = tempfile::tempdir().expect("folder");
    let files = vec![
        file(dir.path(), "old/a.pdf", "pages:2:a"),
        file(dir.path(), "old/b.pdf", "pages:3:b"),
    ];
    let home = dir.path().join("job");
    fs::create_dir(&home).expect("folder");
    let mut s = session("anna");
    let doc = job_with(&mut s, &home, &files);
    fs::create_dir(dir.path().join("new")).expect("folder");
    fs::rename(dir.path().join("old"), dir.path().join("new/moved")).expect("moved");
    assert!(
        check(&mut s, doc)
            .iter()
            .all(|c| c.status == SourceStatus::Missing)
    );
    let before = steps(&s, doc).len();

    let found = find(&mut s, doc, &dir.path().join("new"));
    let sources = ids(&s, doc);
    assert_eq!(
        found
            .iter()
            .map(|c| (c.source, c.matched))
            .collect::<Vec<_>>(),
        [
            (sources[0], MatchKind::SameHash),
            (sources[1], MatchKind::SameHash)
        ]
    );
    run(
        &mut s,
        TaskSpec::RelinkSources {
            doc,
            items: found
                .iter()
                .map(|c| RelinkItem {
                    source: c.source,
                    file: c.path.clone(),
                })
                .collect(),
        },
    );
    let all = steps(&s, doc);
    assert_eq!(all.len(), before + 1, "one step");
    let last = s.document(doc).expect("open").history().items();
    let label = &last.last().expect("a step").label;
    assert_eq!(label.key, "history-relink-sources");
    assert!(
        check(&mut s, doc)
            .iter()
            .all(|c| c.status == SourceStatus::Ok)
    );
}

#[test]
fn a_changed_file_is_offered_under_its_old_name_but_not_as_itself() {
    let dir = tempfile::tempdir().expect("folder");
    let old = file(dir.path(), "a.pdf", "pages:2:a");
    let mut s = session("anna");
    let doc = job_with(&mut s, dir.path(), std::slice::from_ref(&old));
    fs::write(&old, "pages:1:new version").expect("changed");
    assert!(find(&mut s, doc, dir.path()).is_empty());
    let copy = file(dir.path(), "copy/a.pdf", "pages:2:a");
    let found = find(&mut s, doc, dir.path());
    assert_eq!(found.len(), 1);
    assert_eq!(Path::new(&found[0].path), Path::new(&copy));
}

#[test]
fn a_second_session_finds_the_job_locked_and_may_open_it_read_only() {
    let dir = tempfile::tempdir().expect("folder");
    let mut first = session("anna");
    let _doc = job_with(&mut first, dir.path(), &[]);
    let path = dir.path().join("job.spork");
    let mut second = session("ben");
    let request = |read_only| Request::Open {
        path: path.display().to_string(),
        read_only,
        take_over_lock: false,
        unpack_to: None,
    };
    let error = second.handle(request(false)).expect_err("locked");
    assert_eq!(error.code, "locked");
    let holder = error.holder.expect("who holds it");
    assert_eq!(
        (holder.user.as_str(), holder.host.as_str()),
        ("anna", "press-room")
    );
    let (doc, read_only) = doc_of(second.handle(request(true)).expect("read-only"));
    assert!(read_only);
    let refused = second.handle(Request::Save { doc, force: false });
    assert_eq!(refused.expect_err("no save").code, "read-only");
}
