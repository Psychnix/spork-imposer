// SPDX-License-Identifier: GPL-3.0-or-later

//! Every reference job exported as JDF 1.7, XJDF 2.1 and XJDF 2.2 validates against the CIP4
//! schemas with `xmllint` (spec section 10, ADR-0022).
//!
//! The schemas are not part of the repository: `cargo xtask fetch-schemas` downloads them to
//! `vendor/cip4-schemas/` (or set `SPORK_CIP4_SCHEMAS`). Without `xmllint` or the schemas the
//! tests are skipped, unless `SPORK_REQUIRE_XSD` is set to a non-empty value (the CI under
//! Linux does).

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use spork_exports::{jdf, xjdf};
use spork_model::output::JdfVersion;

fn schema_dir() -> PathBuf {
    match std::env::var_os("SPORK_CIP4_SCHEMAS") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("vendor")
            .join("cip4-schemas"),
    }
}

fn required() -> bool {
    std::env::var("SPORK_REQUIRE_XSD").is_ok_and(|v| !v.is_empty())
}

fn has_xmllint() -> bool {
    Command::new("xmllint")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// `Some(dir)` if validation can run; otherwise skips (or fails when it is required).
fn setup() -> Option<PathBuf> {
    let dir = schema_dir();
    let have_schemas = dir.join("jdf-1.7").join("JDF.xsd").is_file()
        && dir.join("xjdf-2.1").join("xjdf.xsd").is_file()
        && dir.join("xjdf-2.2").join("xjdf.xsd").is_file();
    let have_tool = has_xmllint();
    if have_schemas && have_tool {
        return Some(dir);
    }
    let reason = format!(
        "XSD validation needs {}{}{}",
        if have_tool {
            ""
        } else {
            "xmllint (install libxml2-utils)"
        },
        if have_tool || have_schemas {
            ""
        } else {
            " and "
        },
        if have_schemas {
            String::new()
        } else {
            format!(
                "the CIP4 schemas in {} (run `cargo xtask fetch-schemas`)",
                dir.display()
            )
        }
    );
    assert!(!required(), "SPORK_REQUIRE_XSD is set but {reason}");
    eprintln!("SKIPPED: {reason}");
    None
}

/// Validates `file` against `schema`; the error is the output of `xmllint`.
fn validate(schema: &Path, file: &Path) -> Result<(), String> {
    let out = Command::new("xmllint")
        .arg("--noout")
        .arg("--schema")
        .arg(schema)
        .arg(file)
        .output()
        .expect("run xmllint");
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

#[test]
fn reference_jobs_validate() {
    let Some(schemas) = setup() else { return };
    let dir = tempfile::tempdir().expect("tempdir");
    let mut failures = Vec::new();
    let mut checked = 0;
    for case in common::cases() {
        let input = case.input();
        let files = [
            (
                format!("{}.jdf", case.name),
                jdf::write(&input).bytes,
                schemas.join("jdf-1.7").join("JDF.xsd"),
            ),
            (
                format!("{}-2.1.xjdf", case.name),
                xjdf::write(&input, JdfVersion::Xjdf21).bytes,
                schemas.join("xjdf-2.1").join("xjdf.xsd"),
            ),
            (
                format!("{}-2.2.xjdf", case.name),
                xjdf::write(&input, JdfVersion::Xjdf22).bytes,
                schemas.join("xjdf-2.2").join("xjdf.xsd"),
            ),
        ];
        for (name, bytes, schema) in files {
            let path = dir.path().join(&name);
            std::fs::write(&path, bytes).expect("write");
            checked += 1;
            if let Err(stderr) = validate(&schema, &path) {
                failures.push(format!("{name}:\n{stderr}"));
            }
        }
    }
    assert_eq!(checked, 15);
    assert!(
        failures.is_empty(),
        "XSD validation failed:\n{}",
        failures.join("\n")
    );
}

/// The harness must reject invalid files, or the test above proves nothing.
#[test]
fn validation_rejects_a_broken_file() {
    let Some(schemas) = setup() else { return };
    let dir = tempfile::tempdir().expect("tempdir");
    let case = common::case("cards-cut");
    let input = case.input();

    let good = String::from_utf8(xjdf::write(&input, JdfVersion::Xjdf22).bytes).expect("utf-8");
    let bad = dir.path().join("bad.xjdf");
    std::fs::write(&bad, good.replace("Side=\"Front\"", "Side=\"Sideways\"")).expect("write");
    let schema = schemas.join("xjdf-2.2").join("xjdf.xsd");
    let err = validate(&schema, &bad).expect_err("must be rejected");
    assert!(err.contains("Sideways"), "{err}");

    let good = String::from_utf8(jdf::write(&input).bytes).expect("utf-8");
    let bad = dir.path().join("bad.jdf");
    std::fs::write(
        &bad,
        good.replace("Status=\"Waiting\"", "Status=\"Sleeping\""),
    )
    .expect("write");
    let schema = schemas.join("jdf-1.7").join("JDF.xsd");
    assert!(validate(&schema, &bad).is_err());
}
