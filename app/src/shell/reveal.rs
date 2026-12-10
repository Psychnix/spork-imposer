// SPDX-License-Identifier: GPL-3.0-or-later

//! Opening a file and showing it in its folder, with the programs of the operating system
//! (`docs/specs/ui/shell.md` 9.1, the buttons of a finished task). Only the user's click starts
//! this, and only for paths the session reported.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::commands::keymap::Os;

/// The program and its arguments that open `path`, or show it in its folder.
#[must_use]
pub fn command(os: Os, path: &Path, reveal: bool) -> (&'static str, Vec<String>) {
    let text = path.display().to_string();
    let folder = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| ".".to_owned(), |p| p.display().to_string());
    match os {
        Os::Mac => (
            "open",
            if reveal {
                vec!["-R".into(), text]
            } else {
                vec![text]
            },
        ),
        Os::Windows => (
            "explorer",
            if reveal {
                vec![format!("/select,{text}")]
            } else {
                vec![text]
            },
        ),
        Os::Linux => ("xdg-open", vec![if reveal { folder } else { text }]),
    }
}

/// Starts the program and does not wait for it.
pub fn start(os: Os, path: &Path, reveal: bool) -> io::Result<()> {
    let (program, args) = command(os, path, reveal);
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_system_uses_its_own_program() {
        let path = Path::new("/jobs/out/booklet.pdf");
        assert_eq!(
            command(Os::Linux, path, false),
            ("xdg-open", vec!["/jobs/out/booklet.pdf".to_owned()])
        );
        assert_eq!(
            command(Os::Linux, path, true),
            ("xdg-open", vec!["/jobs/out".to_owned()])
        );
        assert_eq!(
            command(Os::Mac, path, true),
            (
                "open",
                vec!["-R".to_owned(), "/jobs/out/booklet.pdf".to_owned()]
            )
        );
        assert_eq!(command(Os::Windows, path, false).0, "explorer");
        assert!(command(Os::Windows, path, true).1[0].starts_with("/select,"));
    }

    #[test]
    fn a_bare_file_name_has_the_current_folder() {
        assert_eq!(
            command(Os::Linux, Path::new("x.pdf"), true).1,
            vec![".".to_owned()]
        );
    }
}
