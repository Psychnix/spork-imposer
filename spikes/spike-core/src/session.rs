// SPDX-License-Identifier: GPL-3.0-or-later

//! Shared session state for several windows (3.3, 7.1 principle 15).
//!
//! The real app keeps the session on its own thread behind channels (ADR-0015, ADR-0017).
//! For the spike a mutex is enough: every window reads the same state and is told to
//! repaint when another window changed it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::units::PT_PER_MM;

/// Number of placements (Nutzen) on the spike sheet: 8 × 8.
pub const PLACEMENTS: usize = 64;

/// Colour theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    /// Dark theme (default).
    Dark,
    /// Light theme.
    Light,
}

/// What all windows show. View details such as pan and zoom stay per window.
#[derive(Debug, Clone, PartialEq)]
pub struct State {
    /// Increased on every change.
    pub revision: u64,
    /// Selected placement, `0..PLACEMENTS`.
    pub selected: Option<usize>,
    /// Gutter between placements in points.
    pub gutter_pt: f64,
    /// Theme of all windows.
    pub theme: Theme,
    /// UI scale in percent (100–200).
    pub ui_scale: u16,
}

impl Default for State {
    fn default() -> Self {
        Self {
            revision: 0,
            selected: None,
            gutter_pt: 5.0 * PT_PER_MM,
            theme: Theme::Dark,
            ui_scale: 100,
        }
    }
}

type Listener = Box<dyn Fn() + Send>;

struct Inner {
    state: State,
    listeners: Vec<Listener>,
}

/// Handle on the shared state; cheap to clone, one per window.
#[derive(Clone)]
pub struct Session {
    inner: Arc<Mutex<Inner>>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("state", &self.snapshot())
            .finish_non_exhaustive()
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    /// A session with default state.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                state: State::default(),
                listeners: Vec::new(),
            })),
        }
    }

    /// A copy of the current state.
    #[must_use]
    pub fn snapshot(&self) -> State {
        self.lock().state.clone()
    }

    /// Changes the state. If anything changed, the revision goes up and every listener is
    /// called (outside the lock), e.g. to request a repaint of each window.
    pub fn update(&self, change: impl FnOnce(&mut State)) {
        let changed = {
            let mut inner = self.lock();
            let before = inner.state.clone();
            change(&mut inner.state);
            inner.state.revision = before.revision;
            let changed = inner.state != before;
            if changed {
                inner.state.revision += 1;
            }
            changed
        };
        if changed {
            let inner = self.lock();
            for listener in &inner.listeners {
                listener();
            }
        }
    }

    /// Registers a function called after every change.
    pub fn subscribe(&self, listener: impl Fn() + Send + 'static) {
        self.lock().listeners.push(Box::new(listener));
    }

    /// Selects the next (`step = 1`) or previous (`step = -1`) placement, wrapping around.
    pub fn select_step(&self, step: isize) {
        self.update(|s| {
            let n = PLACEMENTS.cast_signed();
            let current = s
                .selected
                .map_or(if step > 0 { -1 } else { 0 }, usize::cast_signed);
            s.selected = Some((current + step).rem_euclid(n).cast_unsigned());
        });
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn changes_notify_and_bump_revision() {
        let session = Session::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        session.subscribe(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        let other_window = session.clone();
        other_window.update(|s| s.selected = Some(3));
        assert_eq!(session.snapshot().selected, Some(3));
        assert_eq!(session.snapshot().revision, 1);
        session.update(|s| s.selected = Some(3));
        assert_eq!(session.snapshot().revision, 1, "no change, no new revision");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn selection_wraps() {
        let session = Session::new();
        session.select_step(-1);
        assert_eq!(session.snapshot().selected, Some(PLACEMENTS - 1));
        session.select_step(1);
        assert_eq!(session.snapshot().selected, Some(0));
    }
}
