// SPDX-License-Identifier: GPL-3.0-or-later

//! Findings of the configuration and sidecar checks (spec `hotfolder` 3.3) and the error codes
//! of the runtime.
//!
//! The text of a finding is the message `hotfolder-finding-<code>` in
//! `resources/i18n/<lang>/hotfolder.ftl`, filled with [`Finding::args`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Codes of the findings.
pub mod codes {
    /// The TOML cannot be read, has an unknown key or a wrong type.
    pub const CONFIG_SYNTAX: &str = "E_HF_CONFIG_SYNTAX";
    /// Two hotfolders have the same name.
    pub const DUPLICATE_NAME: &str = "E_HF_DUPLICATE_NAME";
    /// A folder is missing or is not a folder.
    pub const DIR_MISSING: &str = "E_HF_DIR_MISSING";
    /// An output, done or error folder lies in an input folder, or two hotfolders share one.
    pub const DIR_OVERLAP: &str = "E_HF_DIR_OVERLAP";
    /// The template or one of its parameters does not fit.
    pub const TEMPLATE: &str = "E_HF_TEMPLATE";
    /// A regular expression or file pattern cannot be used.
    pub const REGEX: &str = "E_HF_REGEX";
    /// The hotfolders feed each other in a circle.
    pub const CYCLE: &str = "E_HF_CYCLE";
    /// A post action is incomplete.
    pub const ACTION: &str = "E_HF_ACTION";
    /// A path lies on a mapped network drive.
    pub const MAPPED_DRIVE: &str = "E_HF_MAPPED_DRIVE";
    /// A webhook without encryption to another computer.
    pub const HTTP: &str = "W_HF_HTTP";
    /// An input folder on a network drive without polling only.
    pub const NETWORK_EVENTS: &str = "W_HF_NETWORK_EVENTS";
    /// No error action, and the error folder lies next to the input folder.
    pub const NO_ERROR_ACTION: &str = "W_HF_NO_ERROR_ACTION";
    /// A name pattern uses an unknown variable or is not well formed.
    pub const PATTERN: &str = "E_HF_PATTERN";
    /// A sidecar file is not valid.
    pub const SIDECAR_INVALID: &str = "E_HF_SIDECAR_INVALID";
    /// Two different sidecar files in one group. Arguments `first`, `second`.
    pub const SIDECAR_CONFLICT: &str = "E_HF_SIDECAR_CONFLICT";
    /// Another program owns the state folder. Argument `owner`.
    pub const OWNED: &str = "E_HF_OWNED";
    /// An input is larger than `max_file_mb`.
    pub const TOO_LARGE: &str = "E_HF_TOO_LARGE";
    /// An input did not become stable in time.
    pub const UNSTABLE: &str = "E_HF_UNSTABLE";
    /// The data source of an input did not appear in time.
    pub const DATA_MISSING: &str = "E_HF_DATA_MISSING";
    /// The inputs of one batch name different data sources.
    pub const DATA_CONFLICT: &str = "E_HF_DATA_CONFLICT";
    /// The command line found errors (exit 1).
    pub const CHECK: &str = "E_HF_CHECK";
    /// An input cannot be used (exit 2).
    pub const INPUT: &str = "E_HF_INPUT";
    /// An input is encrypted and no password fits.
    pub const ENCRYPTED: &str = "E_HF_ENCRYPTED";
    /// Reading or writing failed.
    pub const IO: &str = "E_HF_IO";
    /// The command line failed or crashed.
    pub const INTERNAL: &str = "E_HF_INTERNAL";
    /// The job took longer than allowed.
    pub const TIMEOUT: &str = "E_HF_TIMEOUT";
    /// The job needed more memory than allowed.
    pub const MEMORY: &str = "E_HF_MEMORY";
    /// An input vanished or changed after it became stable.
    pub const INPUT_CHANGED: &str = "E_HF_INPUT_CHANGED";
    /// The job was cancelled.
    pub const CANCELLED: &str = "E_HF_CANCELLED";

    /// All codes.
    pub const ALL: [&str; 29] = [
        CONFIG_SYNTAX,
        DUPLICATE_NAME,
        DIR_MISSING,
        DIR_OVERLAP,
        TEMPLATE,
        REGEX,
        CYCLE,
        ACTION,
        MAPPED_DRIVE,
        HTTP,
        NETWORK_EVENTS,
        NO_ERROR_ACTION,
        PATTERN,
        SIDECAR_INVALID,
        SIDECAR_CONFLICT,
        OWNED,
        TOO_LARGE,
        UNSTABLE,
        DATA_MISSING,
        DATA_CONFLICT,
        CHECK,
        INPUT,
        ENCRYPTED,
        IO,
        INTERNAL,
        TIMEOUT,
        MEMORY,
        INPUT_CHANGED,
        CANCELLED,
    ];
}

/// How serious a finding is. Errors stop the configuration from loading, warnings do not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Must be fixed.
    Error,
    /// Worth a look.
    Warning,
}

/// One finding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// Code such as `E_HF_CYCLE`, see [`codes`].
    pub code: String,
    /// Error or warning.
    pub severity: Severity,
    /// Name of the hotfolder, if the finding belongs to one.
    pub hotfolder: Option<String>,
    /// Field, such as `input_dir`, `post_actions[0]` or `params.bleed`.
    pub field: Option<String>,
    /// Values for the message text.
    pub args: BTreeMap<String, String>,
}

impl Finding {
    /// A finding of the severity that the code name says (`W_…` is a warning).
    #[must_use]
    pub fn new(code: &str) -> Self {
        Self {
            code: code.to_owned(),
            severity: if code.starts_with("W_") {
                Severity::Warning
            } else {
                Severity::Error
            },
            hotfolder: None,
            field: None,
            args: BTreeMap::new(),
        }
    }

    /// Sets the hotfolder.
    #[must_use]
    pub fn hotfolder(mut self, name: &str) -> Self {
        self.hotfolder = Some(name.to_owned());
        self
    }

    /// Sets the field.
    #[must_use]
    pub fn field(mut self, field: impl Into<String>) -> Self {
        self.field = Some(field.into());
        self
    }

    /// Adds a value for the message text.
    #[must_use]
    pub fn arg(mut self, name: &str, value: impl Into<String>) -> Self {
        self.args.insert(name.to_owned(), value.into());
        self
    }

    /// Overrides the severity.
    #[must_use]
    pub fn severity(mut self, severity: Severity) -> Self {
        self.severity = severity;
        self
    }

    /// The Fluent message id of the finding, e.g. `hotfolder-finding-e-hf-cycle`.
    #[must_use]
    pub fn message_id(&self) -> String {
        message_id(&self.code)
    }
}

/// The Fluent message id of a code.
#[must_use]
pub fn message_id(code: &str) -> String {
    format!(
        "hotfolder-finding-{}",
        code.to_ascii_lowercase().replace('_', "-")
    )
}
