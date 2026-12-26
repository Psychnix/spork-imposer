// SPDX-License-Identifier: GPL-3.0-or-later

//! The folder of the installed resources (`docs/specs/ui/files.md` 8.1): the manual in `help/`
//! and the example jobs in `examples/`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The variable that names another folder, for tests and developers. Its value is never logged.
pub const VARIABLE: &str = "SPORK_RESOURCES";

/// Where the resources are, if anywhere.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resources {
    root: Option<PathBuf>,
}

impl Resources {
    /// The resources in `root`.
    #[must_use]
    pub fn at(root: PathBuf) -> Self {
        Self { root: Some(root) }
    }

    /// The first folder that exists: the one of the variable, `resources/` next to the program,
    /// the resources of a macOS bundle, and in a development build the folder of the repository.
    #[must_use]
    pub fn find(
        named: Option<OsString>,
        program: Option<&Path>,
        repository: Option<&Path>,
    ) -> Self {
        let beside = program.and_then(Path::parent);
        let candidates = [
            named.map(PathBuf::from),
            beside.map(|dir| dir.join("resources")),
            // `Contents/MacOS/<program>` and `Contents/Resources/`; only on macOS, so that an
            // unrelated `Resources` folder above a program elsewhere is never taken.
            beside
                .filter(|_| cfg!(target_os = "macos"))
                .and_then(Path::parent)
                .map(|contents| contents.join("Resources")),
            repository.map(Path::to_path_buf),
        ];
        Self {
            root: candidates.into_iter().flatten().find(|dir| dir.is_dir()),
        }
    }

    /// [`Self::find`] with the variable and the program of this process.
    #[must_use]
    pub fn discover() -> Self {
        let repository = cfg!(debug_assertions)
            .then(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../resources"));
        let program = std::env::current_exe().ok();
        Self::find(
            std::env::var_os(VARIABLE),
            program.as_deref(),
            repository.as_deref(),
        )
    }

    fn part(&self, name: &str) -> Option<PathBuf> {
        let dir = self.root.as_ref()?.join(name);
        dir.is_dir().then_some(dir)
    }

    /// The manual, when it is installed.
    #[must_use]
    pub fn help(&self) -> Option<PathBuf> {
        self.part("help")
    }

    /// The example jobs, when they are installed.
    #[must_use]
    pub fn examples(&self) -> Option<PathBuf> {
        self.part("examples")
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn the_first_folder_that_exists_wins() {
        let dir = tempfile::tempdir().expect("a folder");
        let program = dir.path().join("MacOS").join("spork-app");
        let beside = dir.path().join("MacOS").join("resources");
        let bundle = dir.path().join("Resources");
        let repository = dir.path().join("repo");
        let named = dir.path().join("named");
        let find = |named: Option<&Path>| {
            Resources::find(
                named.map(|p| p.as_os_str().to_owned()),
                Some(&program),
                Some(&repository),
            )
        };
        assert_eq!(find(None), Resources::default());
        fs::create_dir_all(&repository).expect("made");
        assert_eq!(find(None), Resources::at(repository.clone()));
        fs::create_dir_all(&bundle).expect("made");
        if cfg!(target_os = "macos") {
            assert_eq!(find(None), Resources::at(bundle));
        } else {
            assert_eq!(find(None), Resources::at(repository.clone()));
        }
        fs::create_dir_all(&beside).expect("made");
        assert_eq!(find(None), Resources::at(beside.clone()));
        // A named folder that is not there is skipped.
        assert_eq!(find(Some(&named)), Resources::at(beside));
        fs::create_dir_all(named.join("help")).expect("made");
        let found = find(Some(&named));
        assert_eq!(found.help(), Some(named.join("help")));
        assert_eq!(found.examples(), None);
    }
}
