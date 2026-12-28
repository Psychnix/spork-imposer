// SPDX-License-Identifier: GPL-3.0-or-later

//! Sidecar files `<name>.spork.json` (spec `hotfolder` 4.4).
//!
//! A sidecar comes from whoever drops a file into the input folder. It can set values but no
//! actions, programs, passwords or targets outside the output folder.

use std::collections::BTreeMap;
use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::finding::{Finding, codes};

/// Largest sidecar file.
pub const MAX_SIDECAR_BYTES: usize = 64 * 1024;

/// Version of the sidecar format.
pub const SIDECAR_SCHEMA_VERSION: u32 = 1;

/// Content of a sidecar file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sidecar {
    /// Version of the format, 1.
    pub schema_version: u32,
    /// Another template: an asset id of the library, not a path.
    #[serde(default)]
    pub template: Option<String>,
    /// Parameter values by name.
    #[serde(default)]
    pub params: BTreeMap<String, ParamValue>,
    /// Output profile (asset id).
    #[serde(default)]
    pub profile: Option<String>,
    /// Page selection (range expression) by input file name.
    #[serde(default)]
    pub pages: BTreeMap<String, String>,
    /// Subfolder below the output folder.
    #[serde(default)]
    pub output_subdir: Option<String>,
}

/// A parameter value in a sidecar: text, a number or true/false.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ParamValue {
    /// True or false.
    Bool(bool),
    /// A number.
    Number(serde_json::Number),
    /// Text.
    Text(String),
}

impl fmt::Display for ParamValue {
    /// The value as `--set` takes it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(b) => write!(f, "{b}"),
            Self::Number(n) => write!(f, "{n}"),
            Self::Text(t) => f.write_str(t),
        }
    }
}

fn invalid(problem: &str, detail: &str) -> Finding {
    Finding::new(codes::SIDECAR_INVALID)
        .arg("problem", problem)
        .arg("detail", detail)
}

fn is_path(text: &str) -> bool {
    text.contains(['/', '\\'])
}

/// Whether the name is a valid template parameter name (`^[a-z][a-z0-9_]*$`). A name such as
/// `/output/…` would otherwise reach `--set` as a pointer into the job.
fn is_param_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Whether the text is one or more folder names below another folder: no `..` or `.`, no
/// drive, no leading or trailing separator and no empty component.
pub(crate) fn is_safe_subdir(text: &str) -> bool {
    text.split(['/', '\\'])
        .all(|part| !part.is_empty() && part != "." && part != ".." && !part.contains([':', '\0']))
}

/// Reads a sidecar file.
///
/// # Errors
/// `E_HF_SIDECAR_INVALID` for more than [`MAX_SIDECAR_BYTES`], unreadable JSON, unknown
/// fields, a template or profile given as a path, parameter names that are none, file names
/// with folders in `pages` and an `output_subdir` that leaves the output folder.
pub fn parse_sidecar(bytes: &[u8]) -> Result<Sidecar, Finding> {
    if bytes.len() > MAX_SIDECAR_BYTES {
        return Err(invalid("size", &bytes.len().to_string()));
    }
    let sidecar: Sidecar =
        serde_json::from_slice(bytes).map_err(|e| invalid("json", &e.to_string()))?;
    if sidecar.schema_version != SIDECAR_SCHEMA_VERSION {
        return Err(invalid("version", &sidecar.schema_version.to_string()));
    }
    if let Some(template) = &sidecar.template
        && (is_path(template) || template.to_ascii_lowercase().ends_with(".spork-template"))
    {
        return Err(invalid("template", template).field("template"));
    }
    if let Some(profile) = &sidecar.profile
        && is_path(profile)
    {
        return Err(invalid("profile", profile).field("profile"));
    }
    if let Some(name) = sidecar.params.keys().find(|n| !is_param_name(n)) {
        return Err(invalid("param", name).field("params"));
    }
    if let Some(name) = sidecar.pages.keys().find(|n| is_path(n) || *n == "..") {
        return Err(invalid("pages", name).field("pages"));
    }
    if let Some(subdir) = &sidecar.output_subdir
        && !is_safe_subdir(subdir)
    {
        return Err(invalid("subdir", subdir).field("output_subdir"));
    }
    Ok(sidecar)
}
