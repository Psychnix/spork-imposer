// SPDX-License-Identifier: GPL-3.0-or-later

//! The `hotfolders.toml` (spec `hotfolder` 3.2): types, parsing and checks.
//!
//! Unknown keys are errors. [`parse`] reads the text, [`validate`] checks the meaning against an
//! [`Environment`].

mod edit;
mod environment;
mod validate;

use std::collections::BTreeMap;
use std::path::PathBuf;

use schemars::JsonSchema;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};

pub use edit::{Edited, write_hotfolders, write_service};
pub use environment::{
    Environment, RealEnvironment, TemplateInfo, TemplateParam, TemplateParamKind,
};
pub use validate::validate;

use crate::finding::{Finding, codes};

/// Version of the configuration format.
pub const CONFIG_SCHEMA_VERSION: u32 = 1;

/// The whole configuration file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Version of the format, 1.
    pub schema_version: u32,
    /// Settings of the service.
    #[serde(default)]
    pub service: ServiceConfig,
    /// The hotfolders (`[[hotfolder]]`).
    #[serde(default, rename = "hotfolder")]
    pub hotfolders: Vec<HotfolderConfig>,
}

/// Language of the logs and of the command line calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// German.
    #[default]
    De,
    /// English.
    En,
}

/// The `[service]` table.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ServiceConfig {
    /// Journal, logs and lock. Empty: the default location of the operating mode.
    pub state_dir: PathBuf,
    /// Jobs at the same time over all hotfolders; default `min(cores / 2, 4)`, at least 1.
    /// Read it through [`ServiceConfig::effective_max_parallel`].
    pub max_parallel: Option<u32>,
    /// Polling interval in seconds, also the fallback next to file system events.
    #[serde(deserialize_with = "positive")]
    pub poll_seconds: f64,
    /// Days that done, error, logs and journal are kept; 0 switches deleting off.
    pub retention_days: u32,
    /// Language of the logs and of the command line.
    pub language: Language,
    /// Path of the `spork` program; empty: next to the service program.
    pub cli: PathBuf,
    /// Team folders of the library.
    pub library_dirs: Vec<PathBuf>,
    /// Passwords of encrypted PDFs, in the format of `--password-file`; empty: none.
    pub password_file: PathBuf,
}

impl Default for ServiceConfig {
    fn default() -> Self {
        Self {
            state_dir: PathBuf::new(),
            max_parallel: None,
            poll_seconds: 5.0,
            retention_days: 30,
            language: Language::De,
            cli: PathBuf::new(),
            library_dirs: Vec::new(),
            password_file: PathBuf::new(),
        }
    }
}

impl ServiceConfig {
    /// The number of jobs that may run at once on a machine with `cores` processor cores.
    #[must_use]
    pub fn effective_max_parallel(&self, cores: usize) -> u32 {
        self.max_parallel
            .unwrap_or_else(|| u32::try_from((cores / 2).min(4)).unwrap_or(4))
            .max(1)
    }
}

/// One `[[hotfolder]]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HotfolderConfig {
    /// Unique name, `[a-z0-9_-]{1,40}`.
    pub name: String,
    /// Whether the hotfolder is watched.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Watched folder (without subfolders).
    pub input_dir: PathBuf,
    /// Template: library asset id or path of a `*.spork-template`.
    pub template: String,
    /// Parameter values as text; lengths with unit, such as `"3mm"`.
    #[serde(default)]
    pub params: BTreeMap<String, String>,
    /// Output profile (asset id); empty: the one of the template.
    #[serde(default)]
    pub profile: String,
    /// Folder for the results.
    pub output_dir: PathBuf,
    /// File name pattern of the results; empty: the one of the template.
    #[serde(default)]
    pub output_pattern: String,
    /// What happens to the inputs of a finished job.
    pub done: Done,
    /// Folder for the inputs of failed jobs.
    pub error_dir: PathBuf,
    /// One job per file, or per group of files.
    #[serde(default)]
    pub mode: Mode,
    /// When a file counts as completely written.
    #[serde(default)]
    pub stability: Stability,
    /// Which files are candidates.
    #[serde(default)]
    pub filter: Filter,
    /// Regular expression whose named groups set parameters; empty: none.
    #[serde(default)]
    pub filename_vars: String,
    /// Whether `<name>.spork.json` files are read.
    #[serde(default = "yes")]
    pub sidecar: bool,
    /// Variable data next to the input.
    #[serde(default)]
    pub data: Option<DataRule>,
    /// Jobs of this hotfolder at the same time.
    #[serde(default = "one")]
    pub concurrency: u32,
    /// Time limit per job in minutes.
    #[serde(default = "ten_minutes", deserialize_with = "positive")]
    pub timeout_minutes: f64,
    /// Memory limit per job in MB.
    #[serde(default = "default_memory_mb")]
    pub memory_mb: u64,
    /// Largest input file in MB.
    #[serde(default = "default_max_file_mb")]
    pub max_file_mb: u64,
    /// Only polling, for network drives without reliable events.
    #[serde(default)]
    pub polling_only: bool,
    /// Actions after a finished job.
    #[serde(default)]
    pub post_actions: Vec<Action>,
    /// Actions after a failed job.
    #[serde(default)]
    pub on_error: Vec<Action>,
}

impl HotfolderConfig {
    /// A hot folder with the defaults of spec 3.2 and empty folders and template, which the
    /// check reports until they are filled in (the rule editor's "Neu", spec 12.1).
    #[must_use]
    pub fn blank(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            enabled: true,
            input_dir: PathBuf::new(),
            template: String::new(),
            params: BTreeMap::new(),
            profile: String::new(),
            output_dir: PathBuf::new(),
            output_pattern: String::new(),
            done: Done::Dir(PathBuf::new()),
            error_dir: PathBuf::new(),
            mode: Mode::default(),
            stability: Stability::default(),
            filter: Filter::default(),
            filename_vars: String::new(),
            sidecar: yes(),
            data: None,
            concurrency: one(),
            timeout_minutes: ten_minutes(),
            memory_mb: default_memory_mb(),
            max_file_mb: default_max_file_mb(),
            polling_only: false,
            post_actions: Vec::new(),
            on_error: Vec::new(),
        }
    }
}

/// Grouping of the inputs into jobs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Mode {
    /// Every stable file is a job.
    #[default]
    PerFile,
    /// Stable files are collected into a group.
    Batch {
        /// Seconds without a new file after which the group becomes a job.
        #[serde(deserialize_with = "positive")]
        quiet_seconds: f64,
        /// Regular expression with the group `group`; without it all files are one group.
        #[serde(default)]
        group: Option<String>,
    },
}

/// What happens to the inputs of a finished job: `"delete"` or `{ dir = "…" }`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Done {
    /// Delete them.
    Delete,
    /// Move them into this folder.
    Dir(PathBuf),
}

/// When a file counts as completely written.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Stability {
    /// Seconds between two checks.
    #[serde(deserialize_with = "positive")]
    pub interval_seconds: f64,
    /// Checks in a row with the same size and time.
    pub checks: u32,
    /// Minutes after which a file that never becomes stable fails.
    #[serde(deserialize_with = "positive")]
    pub max_wait_minutes: f64,
}

impl Default for Stability {
    fn default() -> Self {
        Self {
            interval_seconds: 2.0,
            checks: 3,
            max_wait_minutes: 60.0,
        }
    }
}

/// Which files in the input folder are candidates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Filter {
    /// File name patterns; a candidate matches one of them. Default `*.pdf` and `*.PDF`.
    pub glob: Vec<String>,
    /// Regular expression the name must also match; empty: none.
    pub regex: String,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            glob: vec!["*.pdf".to_owned(), "*.PDF".to_owned()],
            regex: String::new(),
        }
    }
}

/// Variable data: which data source belongs to an input.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DataRule {
    /// File name of the data source in the input folder, such as `"{name}.csv"`.
    pub pattern: String,
}

/// A post action or error action (spec `hotfolder` 7.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    /// Copy the files into a folder.
    Copy {
        /// Target folder.
        to: PathBuf,
        /// Subfolder below it.
        #[serde(default)]
        subdir: Option<String>,
    },
    /// Move the files into a folder.
    Move {
        /// Target folder.
        to: PathBuf,
    },
    /// Start a program without a shell.
    Run {
        /// Absolute path of the program.
        program: PathBuf,
        /// Arguments, with the variables of spec 6.3 and `{output}`, `{outputs_dir}`.
        #[serde(default)]
        args: Vec<String>,
        /// Time limit in seconds.
        #[serde(default = "run_timeout")]
        timeout_seconds: u64,
    },
    /// Send a `POST` with the job as JSON.
    Webhook {
        /// `http` or `https` address.
        url: String,
        /// Name of an extra header.
        #[serde(default)]
        header: Option<String>,
        /// Name of the environment variable of the service that holds the header value.
        #[serde(default)]
        header_env: Option<String>,
        /// Time limit in seconds.
        #[serde(default = "webhook_timeout")]
        timeout_seconds: u64,
    },
    /// Put the files into the input folder of another hotfolder.
    Chain {
        /// Name of that hotfolder.
        hotfolder: String,
    },
}

fn yes() -> bool {
    true
}

fn one() -> u32 {
    1
}

fn ten_minutes() -> f64 {
    10.0
}

fn default_memory_mb() -> u64 {
    4096
}

fn default_max_file_mb() -> u64 {
    2048
}

/// The time limit of a `run` action without `timeout_seconds`.
pub const RUN_TIMEOUT_SECONDS: u64 = 60;

/// The time limit of a `webhook` action without `timeout_seconds`.
pub const WEBHOOK_TIMEOUT_SECONDS: u64 = 10;

fn run_timeout() -> u64 {
    RUN_TIMEOUT_SECONDS
}

fn webhook_timeout() -> u64 {
    WEBHOOK_TIMEOUT_SECONDS
}

/// A finite number above zero.
fn positive<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    let value = f64::deserialize(deserializer)?;
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(D::Error::custom("must be a number above zero"))
    }
}

/// Reads a configuration.
///
/// # Errors
/// `E_HF_CONFIG_SYNTAX` with `line` and `column` (0 if unknown) for unreadable TOML, unknown
/// keys, wrong types and an unsupported `schema_version`.
pub fn parse(text: &str) -> Result<Config, Finding> {
    let config: Config = toml::from_str(text).map_err(|e| {
        let (line, column) = e.span().map_or((0, 0), |span| position(text, span.start));
        syntax(e.message(), line, column)
    })?;
    if config.schema_version != CONFIG_SCHEMA_VERSION {
        return Err(syntax(
            &format!(
                "unsupported schema_version {}, expected {CONFIG_SCHEMA_VERSION}",
                config.schema_version
            ),
            0,
            0,
        )
        .field("schema_version"));
    }
    Ok(config)
}

fn syntax(message: &str, line: usize, column: usize) -> Finding {
    Finding::new(codes::CONFIG_SYNTAX)
        .arg("message", message)
        .arg("line", line.to_string())
        .arg("column", column.to_string())
}

/// Line and column (from 1, in characters) of a byte offset.
fn position(text: &str, offset: usize) -> (usize, usize) {
    let mut end = offset.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let before = &text[..end];
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    (line, column)
}
