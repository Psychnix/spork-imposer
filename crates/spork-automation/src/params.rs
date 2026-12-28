// SPDX-License-Identifier: GPL-3.0-or-later

//! Parameter values of a job and its sidecar file (spec `hotfolder` 4.4).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use regex::Regex;

use crate::config::HotfolderConfig;
use crate::finding::{Finding, codes};
use crate::names::filename_params;
use crate::scan::plain_file;
use crate::sidecar::{MAX_SIDECAR_BYTES, Sidecar, parse_sidecar};

/// Where a parameter value comes from. Defaults of the template are filled in by the command
/// line and do not appear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The sidecar file.
    Sidecar,
    /// `filename_vars`.
    FileName,
    /// `params` of the hotfolder.
    Hotfolder,
}

/// The values by name: sidecar before file name before hotfolder. `first_name` is the file
/// name, without folder, of the first input.
#[must_use]
pub fn resolve(
    hotfolder: &HotfolderConfig,
    first_name: &str,
    sidecar: Option<&Sidecar>,
) -> BTreeMap<String, (String, Origin)> {
    let mut out: BTreeMap<String, (String, Origin)> = hotfolder
        .params
        .iter()
        .map(|(k, v)| (k.clone(), (v.clone(), Origin::Hotfolder)))
        .collect();
    if !hotfolder.filename_vars.is_empty()
        && let Ok(regex) = Regex::new(&hotfolder.filename_vars)
    {
        for (name, value) in filename_params(&regex, first_name) {
            out.insert(name, (value, Origin::FileName));
        }
    }
    if let Some(sidecar) = sidecar {
        for (name, value) in &sidecar.params {
            out.insert(name.clone(), (value.to_string(), Origin::Sidecar));
        }
    }
    out
}

/// The sidecar that belongs to an input: `<name>.spork.json` in the same folder, where
/// `<name>` is the file name without its last extension, as `{name}` (spec 6.3):
/// `flyer.pdf` has `flyer.spork.json`.
#[must_use]
pub fn sidecar_path(input: &Path) -> PathBuf {
    let mut name = input.file_stem().unwrap_or_default().to_os_string();
    name.push(".spork.json");
    input.with_file_name(name)
}

fn unreadable(problem: &str, detail: &str) -> Finding {
    Finding::new(codes::SIDECAR_INVALID)
        .arg("problem", problem)
        .arg("detail", detail)
}

/// Reads at most one byte more than a sidecar may have. `None` if there is no file.
fn read_sidecar(path: &Path) -> Result<Option<Sidecar>, Finding> {
    let failed = |e: io::Error| unreadable("json", &e.to_string());
    let metadata = match plain_file(path) {
        Ok(Some(metadata)) => metadata,
        Ok(None) => return Err(unreadable("json", "not a regular file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(failed(e)),
    };
    let limit = MAX_SIDECAR_BYTES as u64;
    if metadata.len() > limit {
        return Err(unreadable("size", &metadata.len().to_string()));
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(failed)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    parse_sidecar(&bytes).map(Some)
}

/// The sidecar of a job with these inputs, with its path.
///
/// # Errors
/// `E_HF_SIDECAR_CONFLICT` (`first`, `second`: file names) if there are two different sidecar
/// files; `E_HF_SIDECAR_INVALID` if one cannot be read or is not valid.
pub fn load_sidecar(inputs: &[PathBuf]) -> Result<Option<(PathBuf, Sidecar)>, Finding> {
    let mut found: Option<(PathBuf, Sidecar)> = None;
    for input in inputs {
        let path = sidecar_path(input);
        if found.as_ref().is_some_and(|(first, _)| *first == path) {
            continue;
        }
        let Some(sidecar) = read_sidecar(&path)? else {
            continue;
        };
        if let Some((first, _)) = &found {
            let name = |p: &Path| {
                p.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            };
            return Err(Finding::new(codes::SIDECAR_CONFLICT)
                .arg("first", name(first))
                .arg("second", name(&path)));
        }
        found = Some((path, sidecar));
    }
    Ok(found)
}
