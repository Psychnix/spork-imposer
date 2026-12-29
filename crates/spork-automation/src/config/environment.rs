// SPDX-License-Identifier: GPL-3.0-or-later

//! What the checks need to know about the machine.

use std::fmt;
use std::path::{Path, PathBuf};

/// The part of a template parameter that the checks use.
#[derive(Clone, Debug, PartialEq)]
pub struct TemplateParam {
    /// Name, as in `params`.
    pub name: String,
    /// Kind of value.
    pub kind: TemplateParamKind,
    /// Smallest allowed value of a number, whole number or length (lengths in pt), as the
    /// template's `min`.
    pub min: Option<f64>,
    /// Largest allowed value, as `min`.
    pub max: Option<f64>,
}

/// Kind of a template parameter (mirrors the kinds of the model).
#[derive(Clone, Debug, PartialEq)]
pub enum TemplateParamKind {
    /// Text; also used for library asset ids, which the command line checks.
    Text,
    /// A number.
    Number,
    /// A whole number.
    Integer,
    /// A length with unit.
    Length,
    /// One of the given values.
    Choice {
        /// Allowed values as text.
        values: Vec<String>,
        /// The values that are sizes, as width and height in pt: they also match a format
        /// name or `W x H` of the same size, as the templates read them.
        sizes: Vec<[f64; 2]>,
    },
    /// True or false.
    Bool,
}

/// What the checks use of a template.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TemplateInfo {
    /// Parameters of the template.
    pub parameters: Vec<TemplateParam>,
}

/// The machine as the checks see it; a trait so that they can be tested without one.
pub trait Environment {
    /// Whether the path is an existing folder.
    fn is_dir(&self, path: &Path) -> bool;
    /// The path with links and `..` resolved; `None` if it does not exist.
    fn canonical(&self, path: &Path) -> Option<PathBuf>;
    /// Whether the path lies on a network file system.
    fn is_network(&self, path: &Path) -> bool;
    /// Whether the path starts with a drive letter of a mapped network drive.
    fn is_mapped_drive(&self, path: &Path) -> bool;
    /// Whether the configuration is meant for the service.
    fn as_service(&self) -> bool;
    /// Whether the machine runs Windows.
    fn windows(&self) -> bool;
    /// The template for an asset id or a path; `None` if there is none.
    fn template(&self, id_or_path: &str) -> Option<TemplateInfo>;
}

/// Looks up a template by asset id or path.
type TemplateLookup<'a> = dyn Fn(&str) -> Option<TemplateInfo> + 'a;

/// The real file system. The templates come from a lookup given by the caller, because this
/// crate does not read the library itself.
///
/// Network file systems are recognised from `/proc/mounts` on Linux and by the UNC form of a
/// path on Windows. Mapped drives are not detected here (that needs a Windows call); the
/// service adds it through [`RealEnvironment::with_mapped_drives`].
pub struct RealEnvironment<'a> {
    as_service: bool,
    templates: Box<TemplateLookup<'a>>,
    mapped: Box<dyn Fn(&Path) -> bool + 'a>,
}

impl fmt::Debug for RealEnvironment<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RealEnvironment")
            .field("as_service", &self.as_service)
            .finish_non_exhaustive()
    }
}

impl<'a> RealEnvironment<'a> {
    /// The file system with a template lookup.
    pub fn new(as_service: bool, templates: impl Fn(&str) -> Option<TemplateInfo> + 'a) -> Self {
        Self {
            as_service,
            templates: Box::new(templates),
            mapped: Box::new(|_| false),
        }
    }

    /// Sets how mapped network drives are recognised.
    #[must_use]
    pub fn with_mapped_drives(mut self, mapped: impl Fn(&Path) -> bool + 'a) -> Self {
        self.mapped = Box::new(mapped);
        self
    }
}

impl Environment for RealEnvironment<'_> {
    fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }

    fn canonical(&self, path: &Path) -> Option<PathBuf> {
        std::fs::canonicalize(path).ok()
    }

    fn is_network(&self, path: &Path) -> bool {
        if cfg!(windows) {
            let text = path.to_string_lossy();
            return text.starts_with(r"\\") && !text.starts_with(r"\\?\");
        }
        std::fs::read_to_string("/proc/mounts").is_ok_and(|mounts| {
            let resolved = self.canonical(path).unwrap_or_else(|| path.to_path_buf());
            network_mount(&mounts, &resolved)
        })
    }

    fn is_mapped_drive(&self, path: &Path) -> bool {
        (self.mapped)(path)
    }

    fn as_service(&self) -> bool {
        self.as_service
    }

    fn windows(&self) -> bool {
        cfg!(windows)
    }

    fn template(&self, id_or_path: &str) -> Option<TemplateInfo> {
        (self.templates)(id_or_path)
    }
}

/// Whether the longest mount point above `path` has a network file system (`/proc/mounts`).
fn network_mount(mounts: &str, path: &Path) -> bool {
    const NETWORK: [&str; 10] = [
        "nfs",
        "nfs4",
        "cifs",
        "smb3",
        "smbfs",
        "fuse.sshfs",
        "9p",
        "afs",
        "ceph",
        "glusterfs",
    ];
    let mut best: Option<(usize, bool)> = None;
    for line in mounts.lines() {
        let mut fields = line.split_whitespace().skip(1);
        let (Some(point), Some(kind)) = (fields.next(), fields.next()) else {
            continue;
        };
        let point = point.replace("\\040", " ");
        // A later line with the same mount point hides an earlier one.
        if path.starts_with(&point) && best.is_none_or(|(len, _)| point.len() >= len) {
            best = Some((point.len(), NETWORK.contains(&kind)));
        }
    }
    best.is_some_and(|(_, network)| network)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_longest_mount_point_decides() {
        let mounts = "rootfs / ext4 rw 0 0\nsrv:/x /mnt/print nfs4 rw 0 0\n\
                      /dev/sdb /mnt/print/local ext4 rw 0 0\n";
        assert!(network_mount(mounts, Path::new("/mnt/print/in")));
        assert!(!network_mount(mounts, Path::new("/mnt/print/local/in")));
        assert!(!network_mount(mounts, Path::new("/home/in")));
    }
}
