// SPDX-License-Identifier: GPL-3.0-or-later

//! Which job runs next (spec `hotfolder` 6.1).

use std::collections::{BTreeMap, VecDeque};

use crate::config::ServiceConfig;

/// Jobs at the same time without a setting: `min(cores / 2, 4)`, at least 1.
#[must_use]
pub fn default_max_parallel(cores: usize) -> usize {
    ServiceConfig::default().effective_max_parallel(cores) as usize
}

#[derive(Debug)]
struct Queue {
    waiting: VecDeque<(i64, String)>,
    running: usize,
    concurrency: usize,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            waiting: VecDeque::new(),
            running: 0,
            concurrency: 1,
        }
    }
}

/// The queues of all hotfolders: first in, first out per hotfolder, the hotfolders in turn.
#[derive(Debug)]
pub struct Scheduler {
    max_parallel: usize,
    queues: BTreeMap<String, Queue>,
    /// The hotfolder that got the last slot.
    last: Option<String>,
}

impl Scheduler {
    /// A scheduler for at most `max_parallel` jobs at once (at least 1).
    #[must_use]
    pub fn new(max_parallel: usize) -> Self {
        Self {
            max_parallel: max_parallel.max(1),
            queues: BTreeMap::new(),
            last: None,
        }
    }

    /// Sets how many jobs of a hotfolder may run at once (at least 1; default 1).
    pub fn set_concurrency(&mut self, hotfolder: &str, concurrency: usize) {
        self.queues
            .entry(hotfolder.to_owned())
            .or_default()
            .concurrency = concurrency.max(1);
    }

    /// Queues a job by the time it became stable; equal times keep the order of the calls.
    pub fn push(&mut self, hotfolder: &str, job: &str, stable_at_unix: i64) {
        let waiting = &mut self.queues.entry(hotfolder.to_owned()).or_default().waiting;
        let at = waiting.partition_point(|(time, _)| *time <= stable_at_unix);
        waiting.insert(at, (stable_at_unix, job.to_owned()));
    }

    /// The next job that may start, as `(hotfolder, job)`; it counts as running from now on.
    // Not an iterator: it may give a job again after `None`.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<(String, String)> {
        if self.queues.values().map(|q| q.running).sum::<usize>() >= self.max_parallel {
            return None;
        }
        let ready = |(_, q): &(&String, &Queue)| q.running < q.concurrency && !q.waiting.is_empty();
        let last = self.last.as_deref();
        let name = self
            .queues
            .iter()
            .filter(|(name, _)| last.is_some_and(|last| name.as_str() > last))
            .find(ready)
            .or_else(|| self.queues.iter().find(ready))
            .map(|(name, _)| name.clone())?;
        let queue = self.queues.get_mut(&name)?;
        let (_, job) = queue.waiting.pop_front()?;
        queue.running += 1;
        self.last = Some(name.clone());
        Some((name, job))
    }

    /// A running job of the hotfolder ended.
    pub fn finish(&mut self, hotfolder: &str) {
        if let Some(queue) = self.queues.get_mut(hotfolder) {
            queue.running = queue.running.saturating_sub(1);
        }
    }

    /// Takes a waiting job out; `false` if it does not wait.
    pub fn remove(&mut self, hotfolder: &str, job: &str) -> bool {
        let Some(queue) = self.queues.get_mut(hotfolder) else {
            return false;
        };
        let before = queue.waiting.len();
        queue.waiting.retain(|(_, j)| j != job);
        queue.waiting.len() < before
    }

    /// Number of waiting jobs of a hotfolder.
    #[must_use]
    pub fn waiting(&self, hotfolder: &str) -> usize {
        self.queues.get(hotfolder).map_or(0, |q| q.waiting.len())
    }

    /// Number of running jobs of a hotfolder.
    #[must_use]
    pub fn running(&self, hotfolder: &str) -> usize {
        self.queues.get(hotfolder).map_or(0, |q| q.running)
    }
}
