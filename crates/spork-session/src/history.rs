// SPDX-License-Identifier: GPL-3.0-or-later

//! Linear undo history of job snapshots (plan 4.9).
//!
//! Every step keeps the job as it is after the step. Lists in the job are persistent vectors,
//! so unchanged parts are shared between snapshots and a step costs little memory.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use spork_model::Job;

use crate::command::{Command, Label};

/// Limits of a history.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HistoryLimits {
    /// Estimated memory of all steps in bytes (default 256 MB).
    pub max_bytes: usize,
    /// Most steps; `None` for no limit besides memory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_steps: Option<usize>,
}

impl Default for HistoryLimits {
    fn default() -> Self {
        Self {
            max_bytes: 256 * 1024 * 1024,
            max_steps: None,
        }
    }
}

/// Fixed estimate of the memory of one step besides its commands: the copied path through the
/// persistent lists and the bookkeeping.
const STEP_OVERHEAD: usize = 16 * 1024;

#[derive(Clone, Debug)]
struct Entry {
    label: Label,
    commands: Vec<Command>,
    after: Arc<Job>,
    cost: usize,
}

/// One step as shown in the history panel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HistoryItem {
    /// Text.
    pub label: Label,
    /// Commands of the step, for the "values of the last step" fields.
    pub commands: Vec<Command>,
}

/// The history of one document.
#[derive(Clone, Debug)]
pub struct History {
    base: Arc<Job>,
    entries: Vec<Entry>,
    cursor: usize,
    limits: HistoryLimits,
    cost: usize,
    dropped: usize,
}

impl History {
    /// A history starting at `job`.
    #[must_use]
    pub fn new(job: Arc<Job>, limits: HistoryLimits) -> Self {
        Self {
            base: job,
            entries: Vec::new(),
            cursor: 0,
            limits,
            cost: 0,
            dropped: 0,
        }
    }

    /// The job at the current position.
    #[must_use]
    pub fn current(&self) -> &Arc<Job> {
        self.at(self.cursor)
    }

    /// Replaces the job at the current position without a new step, for changes that are
    /// not undone (presets embedded by saving). The memory estimate stays as it is.
    pub(crate) fn set_current(&mut self, job: Arc<Job>) {
        match self.cursor.checked_sub(1) {
            None => self.base = job,
            Some(i) => self.entries[i].after = job,
        }
    }

    fn at(&self, position: usize) -> &Arc<Job> {
        if position == 0 {
            &self.base
        } else {
            &self.entries[position - 1].after
        }
    }

    /// Current position: 0 is the state before the first kept step.
    #[must_use]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Number of kept steps.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there are no steps.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Steps removed because of the limits.
    #[must_use]
    pub fn dropped(&self) -> usize {
        self.dropped
    }

    /// Estimated memory of the kept steps.
    #[must_use]
    pub fn estimated_bytes(&self) -> usize {
        self.cost
    }

    /// The kept steps, oldest first.
    #[must_use]
    pub fn items(&self) -> Vec<HistoryItem> {
        self.entries
            .iter()
            .map(|e| HistoryItem {
                label: e.label.clone(),
                commands: e.commands.clone(),
            })
            .collect()
    }

    /// Records a step after the current position; later steps are discarded.
    pub fn push(&mut self, label: Label, commands: Vec<Command>, after: Arc<Job>) {
        for e in self.entries.drain(self.cursor..) {
            self.cost -= e.cost;
        }
        let cost = STEP_OVERHEAD + serde_json::to_vec(&commands).map_or(0, |v| v.len());
        self.cost += cost;
        self.entries.push(Entry {
            label,
            commands,
            after,
            cost,
        });
        self.cursor = self.entries.len();
        self.trim();
    }

    /// Replaces the newest step, which must be the current one, by `commands` giving `after`.
    /// Returns `false` when there is no such step.
    pub fn replace_last(&mut self, label: Label, commands: Vec<Command>, after: Arc<Job>) -> bool {
        if self.entries.is_empty() || self.cursor != self.entries.len() {
            return false;
        }
        if let Some(old) = self.entries.pop() {
            self.cost -= old.cost;
        }
        self.cursor -= 1;
        self.push(label, commands, after);
        true
    }

    /// The job before the newest step, if it is the current one.
    #[must_use]
    pub fn before_last(&self) -> Option<&Arc<Job>> {
        (!self.entries.is_empty() && self.cursor == self.entries.len())
            .then(|| self.at(self.cursor - 1))
    }

    fn trim(&mut self) {
        let too_many = |h: &Self| h.limits.max_steps.is_some_and(|m| h.entries.len() > m);
        while self.entries.len() > 1 && (self.cost > self.limits.max_bytes || too_many(self)) {
            let first = self.entries.remove(0);
            self.cost -= first.cost;
            self.base = first.after;
            self.cursor -= 1;
            self.dropped += 1;
        }
    }

    /// Goes one step back. Returns `false` at the start.
    pub fn undo(&mut self) -> bool {
        self.goto(self.cursor.wrapping_sub(1))
    }

    /// Goes one step forward. Returns `false` at the end.
    pub fn redo(&mut self) -> bool {
        self.goto(self.cursor + 1)
    }

    /// Jumps to a position (0 to [`History::len`]). Returns `false` if out of range or already
    /// there.
    pub fn goto(&mut self, position: usize) -> bool {
        if position > self.entries.len() || position == self.cursor {
            return false;
        }
        self.cursor = position;
        true
    }
}
