// SPDX-License-Identifier: GPL-3.0-or-later

//! When to look into an input folder again (spec `hotfolder` 4.1): file system events and,
//! always, polling.

use std::path::Path;
use std::sync::mpsc::{Receiver, sync_channel};
use std::time::Duration;

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};

/// Watches one input folder. It only says that something may have changed; the caller reads
/// the folder.
#[derive(Debug)]
pub struct Watcher {
    events: Option<(RecommendedWatcher, Receiver<()>)>,
    poll: Duration,
    last_poll: Option<Duration>,
}

/// Events on the folder itself, without subfolders. `None` if the system gives none; polling
/// covers that.
fn subscribe(input_dir: &Path) -> Option<(RecommendedWatcher, Receiver<()>)> {
    // One pending signal is enough.
    let (sender, receiver) = sync_channel(1);
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
        // Reading a file, as the stability check does, is no change.
        if event.is_ok_and(|e| !matches!(e.kind, EventKind::Access(_))) {
            let _ = sender.try_send(());
        }
    })
    .ok()?;
    watcher.watch(input_dir, RecursiveMode::NonRecursive).ok()?;
    Some((watcher, receiver))
}

impl Watcher {
    /// A watcher that polls every `poll`; `events` is false for `polling_only`.
    #[must_use]
    pub fn new(input_dir: &Path, poll: Duration, events: bool) -> Self {
        Self {
            events: events.then(|| subscribe(input_dir)).flatten(),
            poll,
            last_poll: None,
        }
    }

    /// Whether the poll at the monotonic time `at` is due; if so, it counts as done. The first
    /// call is always due.
    pub fn due_poll(&mut self, at: Duration) -> bool {
        let due = self
            .last_poll
            .is_none_or(|last| at.saturating_sub(last) >= self.poll);
        if due {
            self.last_poll = Some(at);
        }
        due
    }

    /// Whether the system gives events for the folder; without them only polling finds files.
    #[must_use]
    pub fn uses_events(&self) -> bool {
        self.events.is_some()
    }

    /// Whether an event came since the last call.
    #[must_use]
    pub fn take_dirty(&self) -> bool {
        self.events
            .as_ref()
            .is_some_and(|(_, receiver)| receiver.try_iter().count() > 0)
    }
}
