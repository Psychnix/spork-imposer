// SPDX-License-Identifier: GPL-3.0-or-later

//! The diagnostics package and the bug report (`docs/specs/ui/files.md` 9). Both are built by
//! the app alone. Nothing here reads environment variables or program arguments, and nothing is
//! sent: the package is written to the file the user chose, the report opens in the browser on a
//! click.

pub mod issue;
pub mod package;
pub mod redact;

#[cfg(test)]
mod tests {
    /// The package and the report never read what the environment or the command line hold.
    /// (`std::env::consts`, the names of the platform the program was built for, is fine.)
    #[test]
    fn no_module_here_reads_the_environment() {
        let sources = [
            include_str!("issue.rs"),
            include_str!("package.rs"),
            include_str!("redact.rs"),
        ];
        for text in sources {
            for word in ["env::var", "env::args", "env::vars"] {
                assert!(!text.contains(word), "{word}");
            }
        }
    }
}
