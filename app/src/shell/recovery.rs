// SPDX-License-Identifier: GPL-3.0-or-later

//! Autosave and the recovery card: what they are given and what the card shows
//! (`files.md` 3.2 and 3.4). The work itself is in `chrome/recovery.rs`.

use std::time::Duration;

use spork_session::RecoveryItem;

/// Entries older than this are removed at the start without asking.
pub const KEEP_DAYS: u64 = 30;

/// Turns autosave and recovery on (the program does; tests that do not ask for it run without).
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Name of this computer: entries of other computers are not offered.
    pub host: String,
    /// The run before ended unexpectedly (`files.md` 3.3).
    pub unexpected_end: bool,
    /// The interval of autosave instead of the one of the settings, for tests; a setting of 0
    /// still turns autosave off.
    pub interval: Option<Duration>,
}

/// What the card "Wiederherstellung" shows.
#[derive(Debug, Default)]
pub struct Card {
    /// The entries that are offered, the newest first.
    pub entries: Vec<Entry>,
    /// The run before ended unexpectedly.
    pub unexpected_end: bool,
}

/// One entry of the card.
#[derive(Debug)]
pub struct Entry {
    /// What the session knows about it.
    pub item: RecoveryItem,
    /// Whether the file of the job was changed after the entry was written; `None` without a
    /// file.
    pub file_is_newer: Option<bool>,
    /// Why restoring it failed.
    pub error: Option<String>,
    /// It is being restored.
    pub busy: bool,
}

/// What the user does on the card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// Opens these entries.
    Restore(Vec<String>),
    /// Asks, then removes these entries.
    Discard(Vec<String>),
}
