// SPDX-License-Identifier: GPL-3.0-or-later

//! What the pages for diagnostics, bug reports and backups show and ask for
//! (`docs/specs/ui/files.md` 9 and 11). The panels read [`Support`] and return a [`Op`]; the
//! shell does the work.

use crate::backup::{Content, Parts};
use crate::diagnostics::package::Entry;

/// What a page asks the shell to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// The diagnostics page appeared, or "Aktualisieren": build the package again.
    DiagnosticsRefresh,
    /// A file of the package is taken or left.
    DiagnosticsCheck(usize, bool),
    /// Show the text of a file.
    DiagnosticsSelect(usize),
    /// "Speichern unter…".
    DiagnosticsSave,
    /// The report page appeared: fill in the details.
    ReportShown,
    /// "Was ist passiert?" was changed.
    ReportWhat(String),
    /// The details were changed.
    ReportDetails(String),
    /// "Im Browser öffnen".
    ReportOpen,
    /// The parts of a backup.
    BackupParts(Parts),
    /// "Sichern…".
    BackupSave,
    /// "Wiederherstellen…".
    RestorePick,
    /// The parts to restore.
    RestoreParts(Parts),
    /// "Rechnerbezogene Werte übernehmen".
    RestoreMachine(bool),
    /// What happens to an asset that is there already.
    RestoreChoice(usize, Choice),
    /// "Übernehmen".
    RestoreApply,
    /// "Abbrechen".
    RestoreCancel,
}

/// What happens to an asset of the backup whose kind and id the library has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Choice {
    /// Leave the one that is there.
    #[default]
    Skip,
    /// Overwrite it.
    Replace,
    /// Save under a new id.
    Copy,
}

/// The files of the diagnostics package.
#[derive(Debug, Default)]
pub struct Diagnostics {
    /// The files, and whether each is taken.
    pub files: Vec<(Entry, bool)>,
    /// The file whose text is shown.
    pub selected: Option<usize>,
    /// The package is being built.
    pub building: bool,
}

/// The bug report as it is written.
#[derive(Debug, Default)]
pub struct Report {
    /// "Was ist passiert?".
    pub what: String,
    /// The details; `None` while they are the ones the app filled in.
    pub details: Option<String>,
    /// The details the app fills in.
    pub filled: String,
    /// Name of the user, to be removed.
    pub user: String,
    /// Name of the computer, to be removed.
    pub host: String,
}

impl Report {
    /// The details as they are.
    #[must_use]
    pub fn details(&self) -> &str {
        self.details.as_deref().unwrap_or(&self.filled)
    }
}

/// An asset of the backup that the library has already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// Its place in the content.
    pub item: usize,
    /// What happens.
    pub choice: Choice,
}

/// Where the restore stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    /// The parts are chosen.
    #[default]
    Choose,
    /// Assets that exist wait for a choice.
    Conflicts,
    /// It is being done.
    Working,
}

/// A backup that was read and not yet restored.
#[derive(Debug)]
pub struct Restore {
    /// What it holds.
    pub content: Content,
    /// The parts to take.
    pub chosen: Parts,
    /// Take the values of this computer too.
    pub machine: bool,
    /// The assets that exist, once known.
    pub conflicts: Vec<Conflict>,
    /// Where it stands.
    pub stage: Stage,
}

/// The pages of diagnostics, report and backup.
#[derive(Debug, Default)]
pub struct Support {
    /// The diagnostics page.
    pub diagnostics: Diagnostics,
    /// The report page.
    pub report: Report,
    /// The parts to back up.
    pub backup: Parts,
    /// The backup that is being restored.
    pub restore: Option<Restore>,
}
