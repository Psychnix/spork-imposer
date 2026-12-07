// SPDX-License-Identifier: GPL-3.0-or-later

//! Migration of stored files to the current format, and loading and saving.
//!
//! Each format has a chain of steps on the raw JSON. Step `k` turns version `k + 1` into
//! version `k + 2`, so the current version is the number of steps plus one. Files of a newer
//! version than this build knows are refused with a clear message instead of being guessed at.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::job::{Job, SCHEMA_VERSION};
use crate::library::{ASSET_SCHEMA_VERSION, AssetFile, JobTemplate};

/// One migration step on the raw JSON of a file.
pub type Step = fn(&mut Value) -> Result<(), String>;

/// Migration chain of one file format.
#[derive(Clone, Copy, Debug)]
pub struct Migrator {
    format: &'static str,
    steps: &'static [Step],
}

/// Migrations of job files (`*.spork`).
pub static JOB: Migrator = Migrator::new("job", &[]);

/// Migrations of library asset files.
pub static ASSET: Migrator = Migrator::new("asset", &[]);

/// Migrations of job templates (`*.spork-template`); the embedded job follows [`JOB`].
pub static TEMPLATE: Migrator = Migrator::new("template", &[]);

const _: () = assert!(JOB.current() == SCHEMA_VERSION);
const _: () = assert!(ASSET.current() == ASSET_SCHEMA_VERSION);
const _: () = assert!(TEMPLATE.current() == ASSET_SCHEMA_VERSION);

/// Result of a migration.
#[derive(Clone, Debug, PartialEq)]
pub struct Migrated {
    /// The migrated document.
    pub value: Value,
    /// Version of the input.
    pub from: u32,
}

impl Migrated {
    /// Whether the input was older than the current version.
    #[must_use]
    pub fn changed(&self, migrator: &Migrator) -> bool {
        self.from != migrator.current()
    }
}

/// Why a file could not be migrated.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MigrateError {
    /// The document is not a JSON object.
    #[error("the {format} file is not a JSON object")]
    NotAnObject {
        /// Format.
        format: &'static str,
    },
    /// `schema_version` is missing or not a positive integer.
    #[error("the {format} file has no valid schema_version")]
    MissingVersion {
        /// Format.
        format: &'static str,
    },
    /// The file was written by a newer version of the program.
    #[error(
        "the {format} file has format version {found}, this program reads up to version {supported}; \
         please update Spork Imposer"
    )]
    Newer {
        /// Format.
        format: &'static str,
        /// Version in the file.
        found: u32,
        /// Newest version this build reads.
        supported: u32,
    },
    /// A step failed.
    #[error("migrating the {format} file from version {from} failed: {message}")]
    Step {
        /// Format.
        format: &'static str,
        /// Version the failing step starts at.
        from: u32,
        /// What went wrong.
        message: String,
    },
}

impl Migrator {
    /// A chain of steps; the current version is `steps.len() + 1`.
    #[must_use]
    pub const fn new(format: &'static str, steps: &'static [Step]) -> Self {
        Self { format, steps }
    }

    /// The version this build writes.
    #[must_use]
    pub const fn current(&self) -> u32 {
        // A chain never has more than a few hundred steps.
        #[allow(clippy::cast_possible_truncation)]
        let steps = self.steps.len() as u32;
        steps + 1
    }

    /// Name of the format, for messages.
    #[must_use]
    pub const fn format(&self) -> &'static str {
        self.format
    }

    /// Reads `schema_version` of a document.
    ///
    /// # Errors
    /// When the document is not an object or the version is missing.
    pub fn version_of(&self, value: &Value) -> Result<u32, MigrateError> {
        let object = value.as_object().ok_or(MigrateError::NotAnObject {
            format: self.format,
        })?;
        object
            .get("schema_version")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .filter(|&v| v >= 1)
            .ok_or(MigrateError::MissingVersion {
                format: self.format,
            })
    }

    /// Brings a document to the current version. A current document is returned unchanged.
    ///
    /// # Errors
    /// When the version is missing or newer than [`Migrator::current`], or a step fails.
    pub fn migrate(&self, mut value: Value) -> Result<Migrated, MigrateError> {
        let from = self.version_of(&value)?;
        let current = self.current();
        if from > current {
            return Err(MigrateError::Newer {
                format: self.format,
                found: from,
                supported: current,
            });
        }
        for version in from..current {
            let step = self.steps[(version - 1) as usize];
            step(&mut value).map_err(|message| MigrateError::Step {
                format: self.format,
                from: version,
                message,
            })?;
            if let Some(object) = value.as_object_mut() {
                object.insert("schema_version".into(), Value::from(version + 1));
            }
        }
        Ok(Migrated { value, from })
    }
}

/// Why a file could not be loaded.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    /// Not valid JSON, or not matching the format.
    #[error("invalid {format} file: {source}")]
    Json {
        /// Format.
        format: &'static str,
        /// Parser error with line and column.
        source: serde_json::Error,
    },
    /// Migration failed.
    #[error(transparent)]
    Migrate(#[from] MigrateError),
}

/// A loaded document and the version it was stored in.
#[derive(Clone, Debug, PartialEq)]
pub struct Loaded<T> {
    /// The document.
    pub doc: T,
    /// Version in the file; older than current means the file was migrated.
    pub from: u32,
}

fn load<T: DeserializeOwned>(
    migrator: &Migrator,
    text: &str,
    inner: impl FnOnce(&mut Value) -> Result<(), MigrateError>,
) -> Result<Loaded<T>, LoadError> {
    let json = |source| LoadError::Json {
        format: migrator.format,
        source,
    };
    let value: Value = serde_json::from_str(text).map_err(json)?;
    let Migrated { mut value, from } = migrator.migrate(value)?;
    inner(&mut value)?;
    let doc = serde_json::from_value(value).map_err(json)?;
    Ok(Loaded { doc, from })
}

/// Loads a job file, migrating older versions.
///
/// # Errors
/// When the text is not a valid job of a known version.
pub fn load_job(text: &str) -> Result<Loaded<Job>, LoadError> {
    load(&JOB, text, |_| Ok(()))
}

/// Loads a library asset file, migrating older versions.
///
/// # Errors
/// When the text is not a valid asset of a known version.
pub fn load_asset(text: &str) -> Result<Loaded<AssetFile>, LoadError> {
    load(&ASSET, text, |_| Ok(()))
}

/// Loads a job template, migrating the template and its embedded job.
///
/// # Errors
/// When the text is not a valid template of a known version.
pub fn load_template(text: &str) -> Result<Loaded<JobTemplate>, LoadError> {
    load(&TEMPLATE, text, |value| {
        if let Some(job) = value.get_mut("job") {
            *job = JOB.migrate(job.take())?.value;
        }
        Ok(())
    })
}

/// Writes a document as stored on disk: UTF-8 JSON, fields in declaration order, maps sorted
/// by key, two-space indentation, final newline (plan 4.10).
#[must_use]
pub fn to_file_string<T: Serialize>(doc: &T) -> String {
    // The model only holds JSON-compatible data; maps are keyed by strings.
    let mut text =
        serde_json::to_string_pretty(doc).unwrap_or_else(|e| unreachable!("model serializes: {e}"));
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use serde_json::json;

    use super::*;

    fn rename_a_to_b(v: &mut Value) -> Result<(), String> {
        let o = v.as_object_mut().ok_or("no object")?;
        if let Some(a) = o.remove("a") {
            o.insert("b".into(), a);
        }
        Ok(())
    }

    fn add_c(v: &mut Value) -> Result<(), String> {
        let o = v.as_object_mut().ok_or("no object")?;
        o.entry("c").or_insert(json!(0));
        Ok(())
    }

    fn double_c(v: &mut Value) -> Result<(), String> {
        let c = v.get("c").and_then(Value::as_i64).ok_or("c missing")?;
        v["c"] = json!(c * 2);
        Ok(())
    }

    static SYNTH: Migrator = Migrator::new("test", &[rename_a_to_b, add_c, double_c]);

    #[test]
    fn baseline_chains_are_empty() {
        assert_eq!(JOB.current(), 1);
        let v = json!({"schema_version": 1, "x": 2});
        let m = JOB.migrate(v.clone()).unwrap();
        assert_eq!(m.value, v);
        assert!(!m.changed(&JOB));
    }

    #[test]
    fn steps_run_in_order_and_set_the_version() {
        let m = SYNTH.migrate(json!({"schema_version": 1, "a": 5})).unwrap();
        assert_eq!(m.value, json!({"schema_version": 4, "b": 5, "c": 0}));
        assert_eq!(m.from, 1);
        let m = SYNTH.migrate(json!({"schema_version": 3, "c": 4})).unwrap();
        assert_eq!(m.value, json!({"schema_version": 4, "c": 8}));
    }

    #[test]
    fn bad_versions_are_refused() {
        assert_eq!(
            SYNTH.migrate(json!({"schema_version": 5})),
            Err(MigrateError::Newer {
                format: "test",
                found: 5,
                supported: 4
            })
        );
        for v in [
            json!({}),
            json!({"schema_version": 0}),
            json!({"schema_version": "1"}),
        ] {
            assert_eq!(
                SYNTH.migrate(v),
                Err(MigrateError::MissingVersion { format: "test" })
            );
        }
        assert_eq!(
            SYNTH.migrate(json!([1])),
            Err(MigrateError::NotAnObject { format: "test" })
        );
        let err = SYNTH.migrate(json!({"schema_version": 3})).unwrap_err();
        assert_eq!(
            err.to_string(),
            "migrating the test file from version 3 failed: c missing"
        );
        let err = JOB.migrate(json!({"schema_version": 2})).unwrap_err();
        assert!(err.to_string().contains("please update"));
    }

    proptest! {
        #[test]
        fn migration_is_idempotent_and_reaches_current(
            start in 1u32..=4,
            a in any::<i32>(),
            c in -1000i64..1000,
            extra in "[d-z]{1,8}",
        ) {
            let mut doc = json!({"schema_version": start, "c": c});
            doc[extra.as_str()] = json!(true);
            if start == 1 {
                doc["a"] = json!(a);
            }
            let once = SYNTH.migrate(doc).unwrap();
            prop_assert_eq!(SYNTH.version_of(&once.value).unwrap(), SYNTH.current());
            prop_assert_eq!(once.from, start);
            let twice = SYNTH.migrate(once.value.clone()).unwrap();
            prop_assert_eq!(&twice.value, &once.value);
            prop_assert_eq!(&twice.value[extra.as_str()], &json!(true));
        }
    }
}
