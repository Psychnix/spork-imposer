// SPDX-License-Identifier: GPL-3.0-or-later

//! The analysis cache: by file hash, in memory and on disk, atomic, version-checked.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use spork_geom::{PageBoxes, Rect};
use spork_model::analysis::{
    ANALYSIS_VERSION, PageMeta, PreflightReport, SourceAnalysis, SourceMeta,
};
use spork_session::AnalysisCache;

fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn analysis(sha: char, pages: usize) -> SourceAnalysis {
    SourceAnalysis {
        version: ANALYSIS_VERSION,
        sha256: sha.to_string().repeat(64),
        size: 10,
        meta: SourceMeta {
            pdf_version: "1.7".into(),
            spot_alternates: Vec::new(),
            pages: (0..pages)
                .map(|_| PageMeta {
                    boxes: PageBoxes::media_only(Rect::new(0.0, 0.0, 100.0, 200.0)),
                    spot_colors: Vec::new(),
                    objects: None,
                })
                .collect(),
            spot_colors: Vec::new(),
            image: None,
        },
        report: PreflightReport::default(),
    }
}

#[test]
fn results_survive_a_new_cache_on_the_same_directory() {
    let dir = temp_dir("analysis-cache-disk");
    let mut cache = AnalysisCache::with_dir(&dir);
    assert!(cache.get(&"a".repeat(64)).is_none());
    let (stored, written) = cache.put(analysis('a', 3));
    written.expect("write");
    assert!(Arc::ptr_eq(&stored, &cache.get(&"a".repeat(64)).unwrap()));

    let mut later = AnalysisCache::with_dir(&dir);
    assert_eq!(*later.get(&"a".repeat(64)).unwrap(), analysis('a', 3));
    let names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        [format!("{}.json", "a".repeat(64))],
        "no temporary files remain"
    );
}

#[test]
fn other_versions_foreign_hashes_and_garbage_count_as_missing() {
    let dir = temp_dir("analysis-cache-stale");
    let mut cache = AnalysisCache::with_dir(&dir);
    cache.put(analysis('b', 1)).1.unwrap();
    let file = dir.join(format!("{}.json", "b".repeat(64)));

    let mut old = analysis('b', 1);
    old.version = ANALYSIS_VERSION + 1;
    fs::write(&file, serde_json::to_string(&old).unwrap()).unwrap();
    assert!(AnalysisCache::with_dir(&dir).get(&"b".repeat(64)).is_none());

    let foreign = analysis('c', 1);
    fs::write(&file, serde_json::to_string(&foreign).unwrap()).unwrap();
    assert!(AnalysisCache::with_dir(&dir).get(&"b".repeat(64)).is_none());

    fs::write(&file, "{ not json").unwrap();
    assert!(AnalysisCache::with_dir(&dir).get(&"b".repeat(64)).is_none());
}

#[test]
fn keys_that_are_not_hashes_never_touch_the_disk() {
    let dir = temp_dir("analysis-cache-keys");
    fs::create_dir_all(&dir).unwrap();
    let outside = dir.with_file_name("analysis-cache-keys-outside.json");
    fs::write(&outside, serde_json::to_string(&analysis('d', 1)).unwrap()).unwrap();
    let mut cache = AnalysisCache::with_dir(&dir);
    assert!(cache.get("../analysis-cache-keys-outside").is_none());

    let mut bad = analysis('d', 1);
    bad.sha256 = "../escape".into();
    let (_, written) = cache.put(bad);
    assert!(written.is_err());
    assert!(!dir.with_file_name("escape.json").exists());
    let _ = fs::remove_file(outside);
}

#[test]
fn clearing_removes_only_cache_files() {
    let dir = temp_dir("analysis-cache-clear");
    let mut cache = AnalysisCache::with_dir(&dir);
    cache.put(analysis('e', 1)).1.unwrap();
    cache.put(analysis('f', 1)).1.unwrap();
    fs::write(dir.join("notes.txt"), "keep").unwrap();
    cache.clear().unwrap();
    assert!(cache.get(&"e".repeat(64)).is_none());
    let names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["notes.txt"]);
}

#[test]
fn memory_only_caches_keep_results_for_the_session() {
    let mut cache = AnalysisCache::in_memory();
    assert!(cache.dir().is_none());
    cache.put(analysis('a', 2)).1.unwrap();
    assert_eq!(cache.get(&"a".repeat(64)).unwrap().meta.pages.len(), 2);
    cache.clear().unwrap();
    assert!(cache.get(&"a".repeat(64)).is_none());
}
