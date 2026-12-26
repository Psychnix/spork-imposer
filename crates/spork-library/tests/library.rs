// SPDX-License-Identifier: GPL-3.0-or-later

//! Layers, saving and snapshots of the library, on real folders.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use spork_library::{
    Layer, Library, LibraryDirs, Resolver, SaveError, TeamDir, adopt_library_versions,
    changed_presets, embed_snapshots,
};
use spork_model::{
    Asset, AssetFile, AssetId, AssetKind, AssetRef, IssueCode, Job, PartId, Product, ProductPart,
    to_file_string,
};
use uuid::Uuid;

/// A fresh, empty folder for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("spork-library")
        .join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn asset(value: Value) -> Asset {
    serde_json::from_value(value).unwrap()
}

fn paper(id: &str, name: &str, gsm: f64) -> Asset {
    asset(json!({"paper": {
        "id": id, "name": name, "weight_gsm": gsm,
        "thickness": {"kind": "volume", "factor": 1.0}
    }}))
}

fn crop_mark(id: &str) -> Asset {
    asset(json!({"mark_def": {
        "id": id, "name": "Schnittmarken",
        "kind": {"kind": "crop", "length": "5mm", "offset": "3mm", "width": "0.25pt"},
        "anchor": {"kind": "sheet", "anchor": "center"}
    }}))
}

fn mark_set(id: &str, mark: &str) -> Asset {
    asset(json!({"mark_set": {
        "id": id, "name": "Standard",
        "marks": [{"kind": "library", "id": mark}]
    }}))
}

fn write(root: &Path, rel: &str, a: &Asset) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, to_file_string(&AssetFile::new(a.clone()))).unwrap();
}

fn aref(kind: AssetKind, id: &str) -> AssetRef {
    AssetRef::new(kind, AssetId::new(id).unwrap())
}

#[test]
fn higher_layers_hide_lower_ones() {
    let team = scratch("overlay-team");
    let user = scratch("overlay-user");
    write(
        &team,
        "papers/paper.a.json",
        &paper("paper.a", "Team A", 90.0),
    );
    write(
        &team,
        "papers/paper.b.json",
        &paper("paper.b", "Team B", 115.0),
    );
    write(
        &user,
        "papers/paper.a.json",
        &paper("paper.a", "Meins A", 100.0),
    );
    let lib = Library::load(&LibraryDirs {
        team: vec![TeamDir {
            path: team,
            read_only: true,
        }],
        user: Some(user),
    });
    assert_eq!(lib.problems(), &[]);
    let a = lib.resolve(&aref(AssetKind::Paper, "paper.a")).unwrap();
    assert_eq!(a.doc.name(), "Meins A");
    assert_eq!(a.layer, Layer::User);
    assert!(a.overrides_lower);
    let b = lib.resolve(&aref(AssetKind::Paper, "paper.b")).unwrap();
    assert_eq!((b.layer, b.overrides_lower), (Layer::Team(0), false));
    let names: Vec<&str> = lib
        .list(AssetKind::Paper)
        .iter()
        .filter(|r| r.layer != Layer::Builtin)
        .map(|r| r.doc.name())
        .collect();
    assert_eq!(names, ["Meins A", "Team B"]);
    assert_eq!(lib.writable_layers(), [Layer::User]);
}

#[test]
fn broken_files_are_listed_and_skipped() {
    let user = scratch("broken");
    write(
        &user,
        "presses/paper.c.json",
        &paper("paper.c", "Falscher Ordner", 80.0),
    );
    fs::create_dir_all(user.join("papers")).unwrap();
    fs::write(user.join("papers/bad.json"), "{ nope").unwrap();
    fs::write(
        user.join("papers/new.json"),
        r#"{"schema_version": 9, "paper": {}}"#,
    )
    .unwrap();
    fs::write(user.join("papers/readme.txt"), "ignored").unwrap();
    fs::write(user.join("papers/.hidden.json"), "ignored").unwrap();
    let lib = Library::load(&LibraryDirs {
        team: vec![],
        user: Some(user),
    });
    let files: Vec<&str> = lib.problems().iter().map(|p| p.file.as_str()).collect();
    assert_eq!(
        files,
        ["papers/bad.json", "papers/new.json", "presses/paper.c.json"]
    );
    assert!(lib.problems()[1].message.contains("version 9"));
    assert!(lib.get(&aref(AssetKind::Paper, "paper.c")).is_none());
}

#[test]
fn saving_is_atomic_and_refuses_foreign_changes() {
    let user = scratch("save-user");
    let team = scratch("save-team");
    let dirs = LibraryDirs {
        team: vec![TeamDir {
            path: team,
            read_only: true,
        }],
        user: Some(user.clone()),
    };
    let mut lib = Library::load(&dirs);
    let path = lib.save(paper("paper.x", "X", 120.0), Layer::User).unwrap();
    assert_eq!(path, user.join("papers/paper.x.json"));
    assert!(!user.join("papers/.paper.x.json.tmp").exists());

    // A second save of our own version works.
    lib.save(paper("paper.x", "X2", 120.0), Layer::User)
        .unwrap();
    let reloaded = Library::load(&dirs);
    assert_eq!(
        reloaded
            .get(&aref(AssetKind::Paper, "paper.x"))
            .unwrap()
            .name(),
        "X2"
    );

    // Someone else changes the file: no overwrite.
    write(
        &user,
        "papers/paper.x.json",
        &paper("paper.x", "Fremd", 120.0),
    );
    let err = lib
        .save(paper("paper.x", "X3", 120.0), Layer::User)
        .unwrap_err();
    assert!(matches!(err, SaveError::ChangedOnDisk { .. }), "{err}");

    // Someone else created a file we did not load: no overwrite either.
    write(
        &user,
        "papers/paper.y.json",
        &paper("paper.y", "Fremd", 120.0),
    );
    let err = lib
        .save(paper("paper.y", "Y", 120.0), Layer::User)
        .unwrap_err();
    assert!(matches!(err, SaveError::ChangedOnDisk { .. }));

    for layer in [Layer::Team(0), Layer::Builtin] {
        let err = lib.save(paper("paper.z", "Z", 120.0), layer).unwrap_err();
        assert!(matches!(err, SaveError::ReadOnly(l) if l == layer));
    }
}

#[test]
fn saving_keeps_the_file_an_asset_was_loaded_from() {
    let user = scratch("save-renamed");
    write(
        &user,
        "papers/mein-papier.json",
        &paper("paper.x", "X", 120.0),
    );
    let dirs = LibraryDirs {
        team: Vec::new(),
        user: Some(user.clone()),
    };
    let mut lib = Library::load(&dirs);
    assert!(lib.problems().is_empty(), "{:?}", lib.problems());

    let path = lib
        .save(paper("paper.x", "X2", 120.0), Layer::User)
        .unwrap();
    assert_eq!(path, user.join("papers/mein-papier.json"));
    assert!(!user.join("papers/paper.x.json").exists());
    let reloaded = Library::load(&dirs);
    assert!(reloaded.problems().is_empty(), "{:?}", reloaded.problems());
    assert_eq!(
        reloaded
            .get(&aref(AssetKind::Paper, "paper.x"))
            .unwrap()
            .name(),
        "X2"
    );

    // A new asset whose usual file name holds another entry is refused.
    write(&user, "papers/paper.y.json", &paper("paper.z", "Z", 90.0));
    let mut lib = Library::load(&dirs);
    let err = lib
        .save(paper("paper.y", "Y", 120.0), Layer::User)
        .unwrap_err();
    assert!(matches!(err, SaveError::NameTaken { .. }), "{err}");
}

fn job_with_paper_and_marks(paper_id: &str, set: &str) -> Job {
    let mut job = Job::new(Uuid::from_u128(1).into());
    let mut product = Product::new(
        Uuid::from_u128(2).into(),
        "Flyer",
        spork_model::job::ProductKind::Flat,
    );
    let part_id: PartId = Uuid::from_u128(3).into();
    let mut part = ProductPart::new(part_id, "Flyer", spork_model::job::PartKind::Flat);
    part.paper = Some(AssetId::new(paper_id).unwrap());
    product.parts.push_back(part);
    job.products.push_back(product);
    job.mark_sets.push(AssetId::new(set).unwrap());
    job
}

#[test]
fn snapshots_follow_the_used_presets() {
    let user = scratch("snapshots");
    write(
        &user,
        "papers/paper.s.json",
        &paper("paper.s", "Bilderdruck 135", 135.0),
    );
    write(
        &user,
        "papers/paper.unused.json",
        &paper("paper.unused", "Nicht benutzt", 80.0),
    );
    write(&user, "marks/marks.crop.json", &crop_mark("marks.crop"));
    write(
        &user,
        "marks/markset.test.json",
        &mark_set("markset.test", "marks.crop"),
    );
    let dirs = LibraryDirs {
        team: vec![],
        user: Some(user.clone()),
    };
    let lib = Library::load(&dirs);
    assert_eq!(lib.problems(), &[]);

    let mut job = job_with_paper_and_marks("paper.s", "markset.test");
    job.overrides.insert(paper("paper.unused", "Alt", 80.0));
    let (_, issues) = changed_presets(&job, &lib);
    let codes: Vec<IssueCode> = issues.iter().map(|i| i.code).collect();
    assert_eq!(codes, [IssueCode::PresetNotEmbedded; 3]);

    assert_eq!(embed_snapshots(&mut job, &lib), []);
    let embedded: Vec<AssetRef> = job.overrides.refs().into_iter().collect();
    assert_eq!(
        embedded,
        [
            aref(AssetKind::Paper, "paper.s"),
            aref(AssetKind::MarkDef, "marks.crop"),
            aref(AssetKind::MarkSet, "markset.test"),
        ]
    );
    assert_eq!(changed_presets(&job, &lib), (vec![], vec![]));

    // The library changes; the job keeps computing with its snapshot.
    write(
        &user,
        "papers/paper.s.json",
        &paper("paper.s", "Bilderdruck 135 neu", 135.0),
    );
    let lib = Library::load(&dirs);
    let r = aref(AssetKind::Paper, "paper.s");
    assert_eq!(
        Resolver::new(&job, &lib).get(&r).unwrap().name(),
        "Bilderdruck 135"
    );
    let (changes, issues) = changed_presets(&job, &lib);
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].asset, r);
    assert_eq!(changes[0].name, "Bilderdruck 135 neu");
    assert_eq!(issues[0].code, IssueCode::PresetChanged);

    assert_eq!(
        adopt_library_versions(&mut job, &lib, std::slice::from_ref(&r)),
        []
    );
    assert_eq!(job.overrides.get(&r).unwrap().name(), "Bilderdruck 135 neu");

    // A preset nobody has.
    let mut job = job_with_paper_and_marks("paper.none", "markset.test");
    let issues = embed_snapshots(&mut job, &lib);
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].code, IssueCode::PresetMissing);
    assert_eq!(issues[0].args["id"], "paper.none");
}

#[test]
fn builtin_library_loads_cleanly() {
    let lib = Library::builtin();
    assert_eq!(lib.problems(), &[]);
    for kind in [AssetKind::MarkSet, AssetKind::OutputProfile] {
        for entry in lib.list(kind) {
            let asset = entry.doc;
            for r in asset.asset_refs() {
                assert!(
                    lib.get(&r).is_some(),
                    "{:?} uses missing {r:?}",
                    asset.asset_ref()
                );
            }
        }
    }
}

#[test]
fn entries_show_every_layer_and_deleting_uncovers_the_lower_one() {
    let user = scratch("entries-user");
    write(
        &user,
        "papers/paper.coated-100.json",
        &paper("paper.coated-100", "Mein Bilderdruck", 100.0),
    );
    write(
        &user,
        "papers/paper.own.json",
        &paper("paper.own", "Eigen", 80.0),
    );
    let dirs = LibraryDirs {
        team: Vec::new(),
        user: Some(user.clone()),
    };
    let mut lib = Library::load(&dirs);
    let entries = lib.entries(AssetKind::Paper);
    // User entries first, then the built-in ones; the built-in coated-100 is hidden.
    assert_eq!(entries[0].layer, Layer::User);
    assert_eq!(entries[0].asset.name(), "Eigen");
    assert_eq!(entries[1].asset.name(), "Mein Bilderdruck");
    let hidden: Vec<_> = entries
        .iter()
        .filter(|e| e.hidden)
        .map(|e| (e.layer, e.asset.asset_ref().id.to_string()))
        .collect();
    assert_eq!(
        hidden,
        vec![(Layer::Builtin, "paper.coated-100".to_owned())]
    );

    let coated = aref(AssetKind::Paper, "paper.coated-100");
    let path = lib.delete(&coated, Layer::User).unwrap();
    assert_eq!(path, user.join("papers/paper.coated-100.json"));
    assert!(!path.exists());
    assert_ne!(lib.get(&coated).unwrap().name(), "Mein Bilderdruck");
    assert!(lib.entries(AssetKind::Paper).iter().all(|e| !e.hidden));

    // Built-in assets cannot be deleted; a missing one is named; a changed file stays.
    let err = lib.delete(&coated, Layer::Builtin).unwrap_err();
    assert!(matches!(err, SaveError::ReadOnly(Layer::Builtin)), "{err}");
    let err = lib.delete(&coated, Layer::User).unwrap_err();
    assert!(matches!(err, SaveError::NotInLayer { .. }), "{err}");
    write(
        &user,
        "papers/paper.own.json",
        &paper("paper.own", "Fremd", 80.0),
    );
    let err = lib
        .delete(&aref(AssetKind::Paper, "paper.own"), Layer::User)
        .unwrap_err();
    assert!(matches!(err, SaveError::ChangedOnDisk { .. }), "{err}");
    assert!(user.join("papers/paper.own.json").exists());
}

#[test]
fn content_and_count_tell_the_layers_apart_and_notice_a_change() {
    let dir = scratch("content-and-count");
    let dirs = LibraryDirs {
        team: Vec::new(),
        user: Some(dir.clone()),
    };
    let paper = |name: &str| -> Asset {
        serde_json::from_value(serde_json::json!({"paper": {
            "id": "paper.content", "name": name, "weight_gsm": 90.0,
            "thickness": {"kind": "volume", "factor": 1.0}
        }}))
        .expect("a paper")
    };
    let mut library = Library::load(&dirs);
    let builtin = library.content();
    assert_eq!(library.count(Layer::User), 0);
    library.save(paper("One"), Layer::User).expect("saved");
    assert_eq!(library.count(Layer::User), 1);
    let one = library.content();
    assert_eq!(one.len(), builtin.len() + 1);
    assert_eq!(Library::load(&dirs).content(), one);
    library.save(paper("Two"), Layer::User).expect("saved");
    assert_ne!(library.content(), one);
}
