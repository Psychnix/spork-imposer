// SPDX-License-Identifier: GPL-3.0-or-later

//! Golden round-trip tests for the v1 file formats.
//!
//! The files in `tests/data/v1/` must stay loadable forever. When the format changes, add a
//! migration step and new `v2` fixtures; never edit the v1 files. The v1 files are also their
//! own canonical form: writing a loaded document gives back the same bytes.

use std::fmt::Debug;
use std::fs;
use std::path::PathBuf;

use serde::Serialize;
use serde::de::DeserializeOwned;
use spork_model::migrate::{LoadError, MigrateError};
use spork_model::{
    AssetFile, Job, JobTemplate, Loaded, load_asset, load_job, load_template, to_file_string,
    validate,
};

fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/v1")
        .join(name);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()))
}

/// Loads, checks the version, the golden bytes and the second round trip.
fn check<T>(name: &str, load: fn(&str) -> Result<Loaded<T>, LoadError>) -> T
where
    T: Serialize + DeserializeOwned + PartialEq + Debug,
{
    let text = fixture(name);
    let loaded = load(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(loaded.from, 1, "{name}: stored version");
    let written = to_file_string(&loaded.doc);
    assert_eq!(
        written, text,
        "{name}: not byte-identical to the golden file"
    );
    let again: T = serde_json::from_str(&written).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(again, loaded.doc, "{name}: second read differs");
    loaded.doc
}

fn check_job(name: &str) -> Job {
    let job = check(name, load_job);
    assert_eq!(validate(&job), vec![], "{name}: validation findings");
    job
}

#[test]
fn full_job_round_trips() {
    let job = check_job("job-full.spork");
    assert!(job.layouts.len() > 10);
}

#[test]
fn minimal_job_round_trips() {
    let job = check_job("job-minimal.spork");
    assert!(job.pages.is_empty() && job.layouts.is_empty());
}

#[test]
fn full_template_round_trips() {
    let template: JobTemplate = check("template-full.spork-template", load_template);
    assert_eq!(template.parameters.len(), 7);
    assert_eq!(template.input_mapping.rules.len(), 3);
}

#[test]
fn asset_files_round_trip() {
    for name in [
        "asset-press.json",
        "asset-paper.json",
        "asset-sheet-format.json",
        "asset-fold-scheme.json",
        "asset-mark-def.json",
        "asset-mark-set.json",
        "asset-output-profile.json",
    ] {
        let _: AssetFile = check(name, load_asset);
    }
}

#[test]
fn a_job_with_an_unknown_field_is_rejected() {
    let mut value: serde_json::Value = serde_json::from_str(&fixture("job-minimal.spork"))
        .unwrap_or_else(|e| unreachable!("fixture is JSON: {e}"));
    value["colour_mode"] = "cmyk".into();
    let result = load_job(&value.to_string());
    assert!(
        matches!(result, Err(LoadError::Json { .. })),
        "unexpected: {result:?}"
    );
}

#[test]
fn a_job_of_a_newer_version_is_refused() {
    let text =
        fixture("job-minimal.spork").replace("\"schema_version\": 1", "\"schema_version\": 2");
    let result = load_job(&text);
    assert!(
        matches!(
            result,
            Err(LoadError::Migrate(MigrateError::Newer {
                found: 2,
                supported: 1,
                ..
            }))
        ),
        "unexpected: {result:?}"
    );
}
