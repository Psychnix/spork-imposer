// SPDX-License-Identifier: GPL-3.0-or-later

//! The built-in library data (`resources/library`).

use std::fs;
use std::path::{Path, PathBuf};

use spork_library::{Library, kind_dir};
use spork_model::{Asset, AssetId, AssetKind, AssetRef, load_asset, to_file_string};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/library")
}

/// All asset files (`.json`) below the library root, as (folder name, path).
fn asset_files() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for dir in fs::read_dir(root()).unwrap() {
        let dir = dir.unwrap().path();
        if !dir.is_dir() {
            continue;
        }
        let folder = dir.file_name().unwrap().to_string_lossy().into_owned();
        for file in fs::read_dir(&dir).unwrap() {
            let path = file.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) == Some("json") {
                out.push((folder.clone(), path));
            }
        }
    }
    out.sort();
    out
}

fn r(kind: AssetKind, id: &str) -> AssetRef {
    AssetRef::new(kind, AssetId::new(id).unwrap())
}

#[test]
fn builtin_loads_without_problems() {
    let lib = Library::builtin();
    assert_eq!(lib.problems(), &[]);
}

#[test]
fn expected_assets_exist() {
    let lib = Library::builtin();
    let mut expected: Vec<AssetRef> = Vec::new();
    for s in ["50x70", "52x74", "64x90", "70x100", "72x102"] {
        expected.push(r(AssetKind::Press, &format!("press.offset-{s}")));
    }
    for s in ["32x45", "33x48.3", "33x48.8", "33x70"] {
        expected.push(r(AssetKind::Press, &format!("press.digital-{s}")));
    }
    for g in [80, 90, 100, 115, 120, 135, 150, 170, 200, 250, 300, 350] {
        expected.push(r(AssetKind::Paper, &format!("paper.coated-{g}")));
        expected.push(r(AssetKind::Paper, &format!("paper.uncoated-{g}")));
    }
    for s in [
        "50x70", "52x74", "63x88", "64x90", "70x100", "72x102", "32x45", "33x48.3", "33x48.8",
        "33x70",
    ] {
        expected.push(r(AssetKind::SheetFormat, &format!("sheet.{s}")));
    }
    for s in [
        "standard",
        "minimal",
        "offset",
        "digital",
        "cutter.generic",
        "cutter.duplo",
        "cutter.kongsberg",
        "cutter.mimaki",
        "cutter.summa-opos",
        "cutter.zuend",
    ] {
        expected.push(r(AssetKind::MarkSet, &format!("markset.{s}")));
    }
    for s in [
        "roll-6", "roll-8", "zigzag-6", "zigzag-8", "gate-8", "cross-8", "single-4", "cross-16",
        "cross-32",
    ] {
        expected.push(r(AssetKind::FoldScheme, &format!("fold.{s}")));
    }
    for s in ["pdf-x4", "pdf-17", "proof"] {
        expected.push(r(AssetKind::OutputProfile, &format!("output.{s}")));
    }
    for e in expected {
        assert!(lib.get(&e).is_some(), "missing built-in asset {e:?}");
    }
}

#[test]
fn files_are_canonical_and_named_by_id() {
    let files = asset_files();
    assert!(!files.is_empty());
    for (folder, path) in files {
        let text = fs::read_to_string(&path).unwrap();
        let doc = load_asset(&text)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
            .doc;
        assert_eq!(
            to_file_string(&doc),
            text,
            "{} is not in canonical form",
            path.display()
        );
        let asset_ref = doc.asset.asset_ref();
        assert_eq!(
            path.file_name().unwrap().to_string_lossy(),
            format!("{}.json", asset_ref.id),
            "file name of {}",
            path.display()
        );
        assert_eq!(
            folder,
            kind_dir(asset_ref.kind),
            "folder of {}",
            path.display()
        );
    }
}

#[test]
fn all_references_resolve() {
    let lib = Library::builtin();
    for (_, path) in asset_files() {
        let doc = load_asset(&fs::read_to_string(&path).unwrap()).unwrap().doc;
        for dep in doc.asset.asset_refs() {
            assert!(
                lib.get(&dep).is_some(),
                "{} refers to missing {dep:?}",
                path.display()
            );
        }
    }
}

#[test]
fn paper_leaves_have_plausible_thickness() {
    let lib = Library::builtin();
    let mm_to_pt = 72.0 / 25.4;
    let papers = lib.list(AssetKind::Paper);
    assert!(papers.len() >= 24);
    for p in papers {
        let Asset::Paper(paper) = p.doc else {
            panic!("not a paper");
        };
        let pt = paper.thickness.leaf_pt(paper.weight_gsm);
        assert!(
            (0.05 * mm_to_pt..=0.5 * mm_to_pt).contains(&pt),
            "{}: leaf {pt} pt out of range",
            paper.id
        );
    }
}
