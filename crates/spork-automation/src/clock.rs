// SPDX-License-Identifier: GPL-3.0-or-later

//! The only source of time of the hotfolder runtime.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Wall clock and monotonic time.
pub trait Clock: Send + Sync {
    /// Seconds since 1970-01-01 UTC.
    fn now_unix(&self) -> i64;
    /// Time since an arbitrary start; never goes back.
    fn monotonic(&self) -> Duration;
}

/// The clock of the system.
#[derive(Clone, Copy, Debug)]
pub struct SystemClock {
    start: Instant,
}

impl SystemClock {
    /// A clock whose monotonic time starts now.
    #[must_use]
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now_unix(&self) -> i64 {
        let seconds = |d: Duration| i64::try_from(d.as_secs()).unwrap_or(i64::MAX);
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or_else(|e| -seconds(e.duration()), seconds)
    }

    fn monotonic(&self) -> Duration {
        self.start.elapsed()
    }
}

/// A clock that only moves when told to. Clones share the same time.
#[derive(Clone, Debug, Default)]
pub struct FakeClock {
    state: Arc<Mutex<(i64, Duration)>>,
}

impl FakeClock {
    /// A clock at `unix` seconds with monotonic time zero.
    #[must_use]
    pub fn new(unix: i64) -> Self {
        Self {
            state: Arc::new(Mutex::new((unix, Duration::ZERO))),
        }
    }

    fn state(&self) -> MutexGuard<'_, (i64, Duration)> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Moves both times forward; the wall clock by the whole seconds.
    pub fn advance(&self, by: Duration) {
        let mut state = self.state();
        let before = state.1.as_secs();
        state.1 += by;
        let seconds = state.1.as_secs() - before;
        state.0 = state
            .0
            .saturating_add(i64::try_from(seconds).unwrap_or(i64::MAX));
    }

    /// Sets the wall clock; monotonic time stays.
    pub fn set_unix(&self, unix: i64) {
        self.state().0 = unix;
    }
}

impl Clock for FakeClock {
    fn now_unix(&self) -> i64 {
        self.state().0
    }

    fn monotonic(&self) -> Duration {
        self.state().1
    }
}
