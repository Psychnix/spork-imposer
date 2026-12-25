// SPDX-License-Identifier: GPL-3.0-or-later

//! Job packages with a real session (spec `session-rpc` 10b, `ui/files.md` 5 and 16 no. 11
//! and 12), and single asset files (`import_asset`, `export_asset`).

#[path = "../../spork-engine/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::TestJob;
use serde_json::{Value, json};
use spork_library::{Library, LibraryDirs};
use spork_model::analysis::{ANALYSIS_VERSION, PreflightReport, SourceAnalysis, sha256_of};
use spork_model::data::{DataFormat, DataSource};
use spork_model::{Job, RenderContext, to_file_string};
use spork_session::defaults::{FileArt, file_mark};
use spork_session::{
    DocId, Event, Identity, LibraryLayer, PackOpened, Request, Response, RpcError, Session, Slice,
    SliceData, TaskOutcome, TaskSpec,
};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

fn session_with(library: Library) -> Session {
    let identity = Identity {
        user: "anna".into(),
        host: "press-room".into(),
    };
    Session::new(Arc::new(library), identity).with_context(RenderContext::default)
}

fn session() -> Session {
    session_with(Library::builtin())
}

fn ask(s: &mut Session, request: Request) -> Response {
    s.handle(request).expect("the session answers")
}

fn open_request(path: &Path, unpack_to: Option<&Path>) -> Request {
    Request::Open {
        path: path.display().to_string(),
        read_only: false,
        take_over_lock: false,
        unpack_to: unpack_to.map(|p| p.display().to_string()),
    }
}

fn open(s: &mut Session, path: &Path, unpack_to: Option<&Path>) -> (DocId, Option<PackOpened>) {
    match ask(s, open_request(path, unpack_to)) {
        Response::Opened { doc, pack, .. } => (doc, pack),
        other => panic!("not opened: {other:?}"),
    }
}

fn pack(s: &mut Session, doc: DocId, file: &Path, allow_missing: bool) -> TaskOutcome {
    s.take_events();
    ask(
        s,
        Request::StartTask {
            task: Box::new(TaskSpec::Pack {
                doc,
                file: file.display().to_string(),
                allow_missing,
            }),
        },
    );
    assert!(s.wait_for_tasks(Duration::from_secs(30)));
    s.take_events()
        .into_iter()
        .find_map(|e| match e {
            Event::TaskFinished { outcome, .. } => Some(outcome),
            _ => None,
        })
        .expect("finished")
}

fn packed(outcome: TaskOutcome, file: &Path) {
    match outcome {
        TaskOutcome::Done { files, .. } => assert_eq!(files, [file.display().to_string()]),
        other => panic!("not packed: {other:?}"),
    }
    assert!(!part(file).exists());
}

fn part(path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.part", path.display()))
}

fn slice(s: &mut Session, doc: DocId, slice: Slice) -> SliceData {
    match ask(s, Request::GetSlice { doc, slice }) {
        Response::Slice { data, .. } => data,
        other => panic!("no slice: {other:?}"),
    }
}

fn job_of(s: &mut Session, doc: DocId) -> Job {
    match slice(s, doc, Slice::Job) {
        SliceData::Job { job } => *job,
        other => panic!("{other:?}"),
    }
}

/// Every sheet of the document with its findings.
fn sheets(s: &mut Session, doc: DocId) -> Vec<SliceData> {
    let SliceData::Imposed { sheets } = slice(s, doc, Slice::Imposed { layout: None }) else {
        panic!("no sheet list");
    };
    assert!(!sheets.is_empty());
    sheets
        .iter()
        .map(|sheet| {
            slice(
                s,
                doc,
                Slice::Sheet {
                    layout: sheet.id.layout,
                    index: sheet.id.index,
                },
            )
        })
        .collect()
}

/// A path as it appears inside a JSON string (backslashes are escaped on Windows).
fn in_json(path: &Path) -> String {
    let quoted = serde_json::to_string(&path.display().to_string()).expect("JSON");
    quoted[1..quoted.len() - 1].to_owned()
}

fn manifest(file: &Path) -> Value {
    let mut zip = ZipArchive::new(File::open(file).expect("there")).expect("a ZIP");
    let mut text = String::new();
    zip.by_name("manifest.json")
        .expect("manifest")
        .read_to_string(&mut text)
        .expect("text");
    serde_json::from_str(&text).expect("JSON")
}

/// The job of the recording `cards-step-repeat` with `business-card.pdf` of the fixtures as
/// its source, saved in `dir`, and the analysis of that file.
fn cards(dir: &Path) -> (PathBuf, SourceAnalysis) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let recording: Value = serde_json::from_str(
        &fs::read_to_string(root.join("mock-session/cards-step-repeat.json")).expect("recording"),
    )
    .expect("JSON");
    let job = recording["exchanges"]
        .as_array()
        .expect("exchanges")
        .iter()
        .find_map(|e| e.pointer("/result/Ok/data/job"))
        .expect("a job")
        .clone();
    let mut job: Job = serde_json::from_value(job).expect("a job");
    let source = dir.join("input/business-card.pdf");
    fs::create_dir_all(source.parent().expect("folder")).expect("folder");
    fs::copy(root.join("generated/business-card.pdf"), &source).expect("copied");
    let (sha256, size) = sha256_of(File::open(&source).expect("there")).expect("hashed");
    for s in &mut job.sources {
        s.path_abs = source.display().to_string();
        s.sha256.clone_from(&sha256);
        s.size = size;
    }
    // A preset of the library, so that the package has one to bring along.
    job.mark_sets
        .push(spork_model::AssetId::new("markset.cutter.generic").expect("an id"));
    let file = dir.join("job.spork");
    fs::write(&file, to_file_string(&job)).expect("written");
    let meta = TestJob::new(2, (85.0, 55.0), 3.0)
        .sources
        .into_values()
        .next()
        .expect("meta");
    let analysis = SourceAnalysis {
        version: ANALYSIS_VERSION,
        sha256,
        size,
        meta,
        report: PreflightReport::default(),
    };
    (file, analysis)
}

#[test]
fn a_package_has_the_same_bytes_and_opens_to_the_same_sheets() {
    let dir = tempfile::tempdir().expect("folder");
    let (file, analysis) = cards(dir.path());
    let mut a = session();
    a.add_analysis(analysis.clone());
    let (doc, _) = open(&mut a, &file, None);
    let original = sheets(&mut a, doc);

    let first = dir.path().join("first.sporkpack");
    let second = dir.path().join("second.SporkPack");
    let outcome = pack(&mut a, doc, &first, false);
    packed(outcome, &first);
    let outcome = pack(&mut a, doc, &second, false);
    packed(outcome, &second);
    assert_eq!(
        fs::read(&first).expect("read"),
        fs::read(&second).expect("read")
    );

    // A task that writes the same file at the same time keeps its own temporary file.
    let third = dir.path().join("third.sporkpack");
    fs::write(part(&third), "another task").expect("written");
    match pack(&mut a, doc, &third, false) {
        TaskOutcome::Done { .. } => {}
        other => panic!("not packed: {other:?}"),
    }
    assert_eq!(
        fs::read(&third).expect("read"),
        fs::read(&first).expect("read")
    );
    assert_eq!(
        fs::read_to_string(part(&third)).expect("read"),
        "another task"
    );
    let paths: Vec<String> = manifest(&first)["files"]
        .as_array()
        .expect("files")
        .iter()
        .map(|f| f["path"].as_str().expect("path").to_owned())
        .collect();
    assert!(paths.is_sorted(), "{paths:?}");
    assert!(paths.contains(&"sources/business-card.pdf".to_owned()));
    assert!(paths.iter().any(|p| p.starts_with("library/")));

    let empty = dir.path().join("unpacked");
    fs::create_dir(&empty).expect("folder");
    let mut b = session();
    b.add_analysis(analysis.clone());
    let (doc, opened) = open(&mut b, &second, Some(&empty));
    let opened = opened.expect("a package");
    assert_eq!(opened.dir, empty.display().to_string());
    assert!(opened.skipped.is_empty());
    assert!(!opened.presets.is_empty());
    for preset in &opened.presets {
        assert!(Path::new(&preset.file).is_file(), "{preset:?}");
    }
    assert_eq!(sheets(&mut b, doc), original);
    let source = &job_of(&mut b, doc).sources[0];
    assert_eq!(
        source.path_abs,
        empty
            .join("sources")
            .join("business-card.pdf")
            .display()
            .to_string()
    );
    assert_eq!(
        source.path_rel.as_deref(),
        Some("sources/business-card.pdf")
    );
    assert!(!part(&empty).exists());
    // The package stays as it is.
    assert_eq!(
        fs::read(&first).expect("read"),
        fs::read(&second).expect("read")
    );

    // Without a folder: next to the package, under its name, numbered when that is taken.
    let mut c = session();
    let (_, opened) = open(&mut c, &first, None);
    assert_eq!(
        opened.expect("a package").dir,
        dir.path().join("first").display().to_string()
    );
    let (_, opened) = open(&mut c, &first, None);
    assert_eq!(
        opened.expect("a package").dir,
        dir.path().join("first (2)").display().to_string()
    );
    // A folder that holds something is not written into.
    let refused = c
        .handle(open_request(&first, Some(&empty)))
        .expect_err("not empty");
    assert_eq!(refused.code, "io");
}

#[test]
fn data_and_mark_files_go_into_the_package_and_get_new_paths() {
    let dir = tempfile::tempdir().expect("folder");
    let (file, _) = cards(dir.path());
    let mut job: Job =
        serde_json::from_str(&fs::read_to_string(&file).expect("read")).expect("job");
    // Two files of one name, one of them used twice.
    for (folder, content) in [("a", "one"), ("b", "two")] {
        fs::create_dir(dir.path().join(folder)).expect("folder");
        fs::write(dir.path().join(folder).join("logo.png"), content).expect("written");
    }
    fs::write(dir.path().join("list.csv"), "name\nAda\n").expect("written");
    let logo = |folder: &str| dir.path().join(folder).join("logo.png");
    let layout = job.layouts.iter_mut().next().expect("a layout");
    for (n, folder) in ["a", "b", "a"].iter().enumerate() {
        let def = file_mark(FileArt::Image, &logo(folder).display().to_string());
        let mark = serde_json::from_value(json!({
            "id": format!("00000000-0000-0000-0000-0000000009{n:02}"),
            "def": def,
        }))
        .expect("a mark");
        layout.marks.push(mark);
    }
    job.data = Some(DataSource::new(
        dir.path().join("list.csv").display().to_string(),
        DataFormat::Delimited {
            delimiter: Default::default(),
            encoding: Default::default(),
            header: true,
        },
    ));
    fs::write(&file, to_file_string(&job)).expect("written");

    let mut a = session();
    let (doc, _) = open(&mut a, &file, None);
    let out = dir.path().join("marks.sporkpack");
    let outcome = pack(&mut a, doc, &out, false);
    packed(outcome, &out);
    let listed = manifest(&out);
    let of = |role: &str| -> Vec<(String, String)> {
        listed["files"]
            .as_array()
            .expect("files")
            .iter()
            .filter(|f| f["role"] == role)
            .map(|f| {
                (
                    f["path"].as_str().expect("path").to_owned(),
                    f["ref"].as_str().expect("ref").to_owned(),
                )
            })
            .collect()
    };
    assert_eq!(
        of("mark"),
        [
            (
                "marks/logo-2.png".to_owned(),
                "/layouts/0/marks/1".to_owned()
            ),
            ("marks/logo.png".to_owned(), "/layouts/0/marks/0".to_owned()),
        ]
    );
    assert_eq!(
        of("data"),
        [("data/list.csv".to_owned(), "data".to_owned())]
    );

    let to = dir.path().join("out");
    let mut b = session();
    let (doc, _) = open(&mut b, &out, Some(&to));
    let job = job_of(&mut b, doc);
    let text = to_file_string(&job);
    for name in ["logo.png", "logo-2.png"] {
        let path = to.join("marks").join(name);
        assert!(path.is_file());
        assert!(text.contains(&in_json(&path)), "{name}");
    }
    assert_eq!(
        job.data.expect("data").path_abs,
        to.join("data").join("list.csv").display().to_string()
    );
    assert!(!text.contains(&in_json(&logo("a"))));
}

#[test]
fn a_file_used_as_source_and_as_mark_goes_into_both_folders() {
    let dir = tempfile::tempdir().expect("folder");
    let (file, _) = cards(dir.path());
    let mut job: Job =
        serde_json::from_str(&fs::read_to_string(&file).expect("read")).expect("job");
    let source = job.sources[0].path_abs.clone();
    let def = file_mark(FileArt::Pdf, &source);
    let mark = serde_json::from_value(json!({
        "id": "00000000-0000-0000-0000-000000000990",
        "def": def,
    }))
    .expect("a mark");
    job.layouts
        .iter_mut()
        .next()
        .expect("a layout")
        .marks
        .push(mark);
    fs::write(&file, to_file_string(&job)).expect("written");

    let mut a = session();
    let (doc, _) = open(&mut a, &file, None);
    let out = dir.path().join("shared.sporkpack");
    packed(pack(&mut a, doc, &out, false), &out);
    let paths: Vec<String> = manifest(&out)["files"]
        .as_array()
        .expect("files")
        .iter()
        .map(|f| f["path"].as_str().expect("path").to_owned())
        .collect();
    let name = Path::new(&source)
        .file_name()
        .expect("a name")
        .to_string_lossy();
    assert!(paths.contains(&format!("sources/{name}")), "{paths:?}");
    assert!(paths.contains(&format!("marks/{name}")), "{paths:?}");

    let to = dir.path().join("out");
    let mut b = session();
    let (doc, _) = open(&mut b, &out, Some(&to));
    let text = to_file_string(&job_of(&mut b, doc));
    assert!(text.contains(&in_json(&to.join("marks").join(name.as_ref()))));
}

#[test]
fn a_missing_source_stops_the_package_unless_it_is_allowed() {
    let dir = tempfile::tempdir().expect("folder");
    let (file, _) = cards(dir.path());
    let source = dir.path().join("input/business-card.pdf");
    fs::remove_file(&source).expect("removed");
    let mut s = session();
    let (doc, _) = open(&mut s, &file, None);
    let out = dir.path().join("job.sporkpack");
    fs::write(&out, "before").expect("written");
    let TaskOutcome::Failed { error } = pack(&mut s, doc, &out, false) else {
        panic!("packed");
    };
    assert_eq!(error.code, "source-missing");
    assert_eq!(
        error.missing.expect("listed").0,
        [source.display().to_string()]
    );
    assert_eq!(fs::read_to_string(&out).expect("read"), "before");
    assert!(!part(&out).exists());

    let outcome = pack(&mut s, doc, &out, true);
    packed(outcome, &out);
    let listed = manifest(&out);
    let entry = listed["files"]
        .as_array()
        .expect("files")
        .iter()
        .find(|f| f["role"] == "source")
        .expect("the source");
    assert_eq!(entry["missing"], true);
    assert!(entry.get("sha256").is_none() && entry.get("size").is_none());
    let mut b = session();
    let (_, opened) = open(&mut b, &out, None);
    let unpacked = PathBuf::from(opened.expect("a package").dir);
    assert!(!unpacked.join("sources").join("business-card.pdf").exists());
}

// -------------------------------------------------------------------------------------------
// Hostile archives.

/// What goes into an archive made by hand.
enum Entry<'a> {
    File(&'a str, &'a [u8]),
    Link(&'a str, &'a str),
}

/// A manifest that lists `files` with the checksums of the given contents.
fn listing(files: &[(&str, &[u8])]) -> Vec<u8> {
    let files: Vec<Value> = files
        .iter()
        .map(|(path, content)| {
            let (sha256, size) = sha256_of(*content).expect("hashed");
            json!({ "path": path, "sha256": sha256, "size": size, "role": "mark", "ref": "x" })
        })
        .collect();
    serde_json::to_vec(&json!({
        "format": "sporkpack", "version": 1, "app": "test", "job": "job.spork", "files": files,
    }))
    .expect("JSON")
}

fn archive(file: &Path, manifest: &[u8], entries: &[Entry<'_>]) {
    let job = to_file_string(&Job::new(spork_model::JobId(common::id(7))));
    let mut zip = ZipWriter::new(File::create(file).expect("created"));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, content) in [("manifest.json", manifest), ("job.spork", job.as_bytes())] {
        zip.start_file(name, options).expect("entry");
        zip.write_all(content).expect("written");
    }
    for entry in entries {
        match entry {
            Entry::File(name, content) => {
                zip.start_file(*name, options).expect("entry");
                zip.write_all(content).expect("written");
            }
            Entry::Link(name, target) => zip.add_symlink(*name, *target, options).expect("link"),
        }
    }
    zip.finish().expect("finished");
}

/// Every path under `dir`.
fn tree(dir: &Path) -> BTreeSet<PathBuf> {
    let mut all = BTreeSet::new();
    for entry in fs::read_dir(dir).expect("folder") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            all.extend(tree(&path));
        }
        all.insert(path);
    }
    all
}

fn refused(dir: &Path, file: &Path) -> RpcError {
    let before = tree(dir);
    let error = session()
        .handle(open_request(file, None))
        .expect_err("refused");
    assert_eq!(tree(dir), before, "{error:?}");
    error
}

#[test]
fn hostile_packages_are_refused_and_leave_nothing_behind() {
    let dir = tempfile::tempdir().expect("folder");
    // One level down, so that `..` would still be inside what is looked at.
    let here = dir.path().join("here");
    fs::create_dir(&here).expect("folder");
    let file = here.join("bad.sporkpack");

    for name in ["../x", "/abs", "C:\\x", "a\\..\\b", "marks/../../x"] {
        archive(&file, &listing(&[]), &[Entry::File(name, b"x")]);
        assert_eq!(refused(dir.path(), &file).code, "pack-invalid", "{name}");
        // Listed in the manifest it is no better.
        archive(&file, &listing(&[(name, b"x")]), &[Entry::File(name, b"x")]);
        assert_eq!(refused(dir.path(), &file).code, "pack-invalid", "{name}");
    }

    archive(&file, &listing(&[]), &[Entry::Link("marks/link", "/etc")]);
    assert_eq!(refused(dir.path(), &file).code, "pack-invalid", "link");

    let cases: [(&str, Vec<u8>); 3] = [
        ("checksum", listing(&[("marks/a", b"other")])),
        ("case", listing(&[("marks/a", b"abc"), ("marks/A", b"abc")])),
        ("absent", listing(&[("marks/b", b"abc")])),
    ];
    for (what, manifest) in cases {
        archive(&file, &manifest, &[Entry::File("marks/a", b"abc")]);
        assert_eq!(refused(dir.path(), &file).code, "pack-invalid", "{what}");
    }

    let zeros = vec![0_u8; 2_000_000];
    archive(
        &file,
        &listing(&[("marks/zeros", &zeros)]),
        &[Entry::File("marks/zeros", &zeros)],
    );
    let error = refused(dir.path(), &file);
    assert_eq!(error.code, "pack-invalid", "ratio: {error:?}");

    // A preset is read whole: one claiming more than the bound of the job is refused before
    // anything is unpacked.
    let huge = serde_json::to_vec(&json!({
        "format": "sporkpack", "version": 1, "app": "test", "job": "job.spork",
        "files": [{
            "path": "library/mark_set/x.json", "sha256": "00", "size": 300_u64 << 20,
            "role": "library", "ref": "mark_set/x",
        }],
    }))
    .expect("JSON");
    archive(
        &file,
        &huge,
        &[Entry::File("library/mark_set/x.json", b"{}")],
    );
    let error = refused(dir.path(), &file);
    assert_eq!(error.code, "pack-invalid", "preset size: {error:?}");

    fs::write(&file, "no archive").expect("written");
    assert_eq!(refused(dir.path(), &file).code, "pack-invalid");
}

#[test]
fn entries_the_manifest_does_not_name_are_skipped_and_reported() {
    let dir = tempfile::tempdir().expect("folder");
    let file = dir.path().join("more.sporkpack");
    archive(
        &file,
        &listing(&[("marks/a", b"abc")]),
        &[
            Entry::File("marks/a", b"abc"),
            Entry::File("extra.txt", b"surprise"),
        ],
    );
    let mut s = session();
    let (_, opened) = open(&mut s, &file, None);
    let opened = opened.expect("a package");
    assert_eq!(opened.skipped, ["extra.txt"]);
    let target = PathBuf::from(opened.dir);
    assert!(target.join("marks").join("a").is_file());
    assert!(!target.join("extra.txt").exists());
    assert!(!part(&target).exists());
}

// -------------------------------------------------------------------------------------------
// Single assets.

#[test]
fn an_asset_goes_out_to_a_file_and_back_into_the_library() {
    let dir = tempfile::tempdir().expect("folder");
    let user = dir.path().join("library");
    let mut s = session_with(Library::load(&LibraryDirs {
        team: Vec::new(),
        user: Some(user.clone()),
    }));
    let Response::Assets { items } = ask(
        &mut s,
        Request::ListAssets {
            kind: spork_model::AssetKind::SheetFormat,
            query: None,
            layer: None,
        },
    ) else {
        panic!("no list");
    };
    let reference = items[0].reference.clone();
    let file = dir.path().join("sheet.json").display().to_string();
    let Response::AssetSaved { path } = ask(
        &mut s,
        Request::ExportAsset {
            reference: reference.clone(),
            file: file.clone(),
        },
    ) else {
        panic!("not exported");
    };
    assert_eq!(path, file);

    let import = |id: Option<&str>, replace| Request::ImportAsset {
        file: file.clone(),
        layer: LibraryLayer::User,
        id: id.map(|id| spork_model::AssetId::new(id).expect("an id")),
        replace,
    };
    let Response::AssetSaved { path } = ask(&mut s, import(None, false)) else {
        panic!("not imported");
    };
    assert!(Path::new(&path).starts_with(&user));
    let taken = s.handle(import(None, false)).expect_err("there already");
    assert_eq!(taken.code, "name-taken");
    ask(&mut s, import(None, true));
    ask(&mut s, import(Some("copy-2"), false));
    let Response::Asset { asset, layer } = ask(
        &mut s,
        Request::GetAsset {
            reference: spork_model::AssetRef::new(
                reference.kind,
                spork_model::AssetId::new("copy-2").expect("an id"),
            ),
        },
    ) else {
        panic!("no asset");
    };
    assert_eq!(layer, LibraryLayer::User);
    assert_eq!(asset.name(), items[0].name);

    let builtin = s.handle(Request::ImportAsset {
        file: file.clone(),
        layer: LibraryLayer::Builtin,
        id: None,
        replace: false,
    });
    assert_eq!(builtin.expect_err("read-only").code, "read-only");
    fs::write(&file, "{}").expect("written");
    let broken = s.handle(import(None, true)).expect_err("no asset file");
    assert_eq!(broken.code, "load-failed");
}
