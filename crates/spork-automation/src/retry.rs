// SPDX-License-Identifier: GPL-3.0-or-later

//! What happens after a failed attempt (spec `hotfolder` 5.4).

use std::time::Duration;

use crate::finding::codes;

/// How an attempt ended without success.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Exit code of the command line, not 0.
    Exit(i32),
    /// The process ended without an exit code.
    Crashed,
    /// Over `timeout_minutes`.
    Timeout,
    /// Over `memory_mb`.
    Memory,
    /// An input vanished or differs from the journal.
    InputChanged,
    /// The data source differs from the one the job was made with: the runtime waits until it
    /// is stable again and starts the attempt anew, without counting it.
    DataChanged,
    /// Stopped by the service or a person. A stop of the service is no failed attempt; the
    /// runtime does not ask for a decision then.
    Cancelled,
}

/// What to do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Start the next attempt after this time.
    Retry {
        /// Waiting time.
        after: Duration,
    },
    /// Go to the error path.
    Fail {
        /// Error code.
        code: &'static str,
    },
}

/// The code for exit 2: whether the input is encrypted and no password fits.
#[must_use]
pub fn input_code(encrypted: bool) -> &'static str {
    if encrypted {
        codes::ENCRYPTED
    } else {
        codes::INPUT
    }
}

/// The decision after attempt number `attempt` (from 1) ended with `outcome`. The attempts are
/// counted over all causes. Success (exit 0) is the caller's job and must not be passed here.
#[must_use]
pub fn decide(outcome: Outcome, attempt: u32) -> Decision {
    let fail = |code| Decision::Fail { code };
    let retry = |seconds| Decision::Retry {
        after: Duration::from_secs(seconds),
    };
    let once_more = |code| if attempt < 2 { retry(0) } else { fail(code) };
    match outcome {
        Outcome::Exit(1) => fail(codes::CHECK),
        Outcome::Exit(2) => fail(codes::INPUT),
        Outcome::Exit(3) => match attempt {
            0 | 1 => retry(30),
            2 => retry(120),
            _ => fail(codes::IO),
        },
        Outcome::Exit(_) | Outcome::Crashed => once_more(codes::INTERNAL),
        Outcome::Timeout => once_more(codes::TIMEOUT),
        Outcome::Memory => once_more(codes::MEMORY),
        Outcome::InputChanged => fail(codes::INPUT_CHANGED),
        Outcome::DataChanged => retry(0),
        Outcome::Cancelled => fail(codes::CANCELLED),
    }
}
