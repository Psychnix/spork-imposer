// SPDX-License-Identifier: GPL-3.0-or-later

//! What the panel "Layout suggestions" decides, without drawing (`docs/specs/ui/panels-core.md`
//! 10): which part is planned, when a computation starts, is cancelled or is outdated, and how
//! the answer of the task is read.

use serde_json::Value;
use spork_model::suggest::{SuggestRequest, Suggestion, Suggestions};
use spork_model::{AssetId, LayoutId, PartId};
use spork_session::{DocId, Request, SelectionItem, Settings, Slice, SliceData, TaskId, TaskSpec};

use crate::session::{SliceStore, TaskStatus};

/// How long the inputs stay as they are before a new computation starts (spec 10.3).
pub const DEBOUNCE: f64 = 0.5;

/// What the answer of a computation depends on: when one of these changes, the cards are
/// outdated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// The part that is planned.
    pub part: PartId,
    /// The newest revision of the document the app knows (the pages, the product, the
    /// sources).
    pub revision: u64,
    /// How often the library changed: a press, paper, sheet format or fold scheme that was
    /// saved or deleted changes the answer without changing the job.
    pub library: u64,
    /// The press the suggestions are limited to.
    pub press: Option<AssetId>,
    /// The paper used when the part names none.
    pub paper: Option<AssetId>,
}

impl Key {
    /// The key for `part` of the document at `revision` with the library as it is at the
    /// `library` change; press and paper come from the settings.
    #[must_use]
    pub fn of(part: PartId, revision: u64, library: u64, settings: &Settings) -> Self {
        Self {
            part,
            revision,
            library,
            press: settings.default_press.clone(),
            paper: settings.default_paper.clone(),
        }
    }

    /// The request for a computation under this key; `layout` is the id of the suggested
    /// layouts, new for each request.
    #[must_use]
    pub fn request(&self, layout: LayoutId) -> SuggestRequest {
        let mut request = SuggestRequest::new(self.part, layout);
        request.presses = self.press.iter().cloned().collect();
        request.paper.clone_from(&self.paper);
        request
    }
}

/// The part that is planned: the part of the selection, else the first part of the job.
#[must_use]
pub fn part_of(store: &SliceStore, selection: &[SelectionItem]) -> Option<PartId> {
    let SliceData::Products { products } = store.get(&Slice::Products)?.data.as_ref()? else {
        return None;
    };
    let known = |id: PartId| {
        products
            .iter()
            .flat_map(|p| p.parts.iter())
            .any(|part| part.id == id)
    };
    selection
        .iter()
        .find_map(|item| match item {
            SelectionItem::Part { id } if known(*id) => Some(*id),
            _ => None,
        })
        .or_else(|| {
            products
                .iter()
                .flat_map(|p| p.parts.iter())
                .map(|part| part.id)
                .next()
        })
}

/// What the task of the current computation does.
#[derive(Clone, Debug, PartialEq)]
pub enum Seen {
    /// Started, but the session has not answered yet (or the start failed).
    Pending,
    /// Running.
    Running(TaskId),
    /// Finished with a result.
    Done(Box<Suggestions>),
    /// Finished without a readable result, or failed.
    Failed,
    /// Cancelled.
    Cancelled,
}

/// The task of the request with `layout`, as far as the task list knows it.
#[must_use]
pub fn seen(tasks: &crate::session::TaskStore, doc: DocId, layout: LayoutId) -> Seen {
    let found = tasks.ordered().into_iter().find(|task| match &task.spec {
        Some(TaskSpec::Suggest { doc: d, request }) => *d == doc && request.layout == layout,
        _ => false,
    });
    let Some(task) = found else {
        return Seen::Pending;
    };
    match &task.status {
        TaskStatus::Running => Seen::Running(task.id),
        TaskStatus::Cancelled => Seen::Cancelled,
        TaskStatus::Failed(_) => Seen::Failed,
        TaskStatus::Done { result, .. } => match result.as_ref().and_then(read) {
            Some(suggestions) => Seen::Done(Box::new(suggestions)),
            None => Seen::Failed,
        },
    }
}

/// The result of a `suggest` task.
#[must_use]
pub fn read(result: &Value) -> Option<Suggestions> {
    serde_json::from_value(result.clone()).ok()
}

/// One computation: what it was asked for and with which layout ids.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// What it was started for.
    pub key: Key,
    /// The id of the suggested layouts of its request.
    pub layout: LayoutId,
    /// The cancellation was sent.
    pub cancelled: bool,
    /// How the computation ended, as soon as the task list said so: the list can forget a
    /// finished task (it is cleared, or the oldest ones are dropped).
    pub finished: Option<Seen>,
}

impl Run {
    fn new(key: &Key, layout: LayoutId) -> Self {
        Self {
            key: key.clone(),
            layout,
            cancelled: false,
            finished: None,
        }
    }
}

/// What the panel remembers of the computations of a document.
#[derive(Clone, Debug, Default)]
pub struct Watch {
    /// The newest computation, if one was started.
    pub run: Option<Run>,
    /// When the inputs left the key of the run, in seconds of the frame clock.
    pub changed: Option<f64>,
    /// The card that is chosen.
    pub selected: usize,
}

/// What the panel has to send after a look at the inputs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Todo {
    /// Cancel this task: its answer is outdated.
    pub cancel: Option<TaskId>,
    /// Start a computation for this key with this layout id.
    pub start: Option<(Key, LayoutId)>,
}

impl Watch {
    /// The cards are outdated: the inputs are no longer those of the computation.
    #[must_use]
    pub fn outdated(&self, key: &Key) -> bool {
        self.run.as_ref().is_some_and(|run| run.key != *key)
    }

    /// Looks at the inputs `key` at time `now` while the newest computation is `state`.
    ///
    /// The first call starts a computation at once. A change of the inputs cancels a running
    /// computation (once) and starts a new one when the inputs have stood still for
    /// [`DEBOUNCE`] seconds.
    pub fn drive(&mut self, now: f64, key: &Key, state: Option<&Seen>, fresh: LayoutId) -> Todo {
        let mut todo = Todo::default();
        let Some(run) = self.run.as_mut() else {
            self.run = Some(Run::new(key, fresh));
            todo.start = Some((key.clone(), fresh));
            return todo;
        };
        if run.key == *key {
            self.changed = None;
            if run.cancelled {
                // The inputs went away and came back before the pause was over: the
                // computation was cancelled on the way out, so it starts again.
                *run = Run::new(key, fresh);
                self.selected = 0;
                todo.start = Some((key.clone(), fresh));
            }
            return todo;
        }
        let since = *self.changed.get_or_insert(now);
        if let Some(Seen::Running(id)) = state
            && !run.cancelled
        {
            run.cancelled = true;
            todo.cancel = Some(*id);
        }
        if now - since >= DEBOUNCE {
            self.run = Some(Run::new(key, fresh));
            self.changed = None;
            self.selected = 0;
            todo.start = Some((key.clone(), fresh));
        }
        todo
    }

    /// What the newest computation did, from what the task list says (`listed`) and what the
    /// panel remembered: an outcome stays known when the list forgets the finished task.
    pub fn resolve(&mut self, listed: Seen) -> Seen {
        let Some(run) = self.run.as_mut() else {
            return listed;
        };
        match listed {
            Seen::Pending => run.finished.clone().unwrap_or(Seen::Pending),
            Seen::Running(_) => listed,
            ended => {
                if run.finished.is_none() {
                    run.finished = Some(ended.clone());
                }
                ended
            }
        }
    }

    /// Starts again with the same inputs ("Recompute").
    pub fn restart(&mut self, key: &Key, fresh: LayoutId) -> Todo {
        self.run = Some(Run::new(key, fresh));
        self.changed = None;
        self.selected = 0;
        Todo {
            cancel: None,
            start: Some((key.clone(), fresh)),
        }
    }
}

/// The task to start for a computation.
#[must_use]
pub fn spec(doc: DocId, key: &Key, layout: LayoutId) -> TaskSpec {
    TaskSpec::Suggest {
        doc,
        request: Box::new(key.request(layout)),
    }
}

/// The newest revision of the document that the app knows: the one of the list of documents, or
/// a later one that an event or an answer of the slice store already named. A change of the job
/// is announced before the list of documents is asked again.
#[must_use]
pub fn known_revision(listed: u64, store: &SliceStore) -> u64 {
    listed.max(store.highest_revision())
}

/// The requests that take a suggestion over and show its first sheet (spec 10.4). The command
/// names `revision`, the one the suggestion was planned for: the session refuses it when the job
/// changed since.
#[must_use]
pub fn apply(doc: DocId, suggestion: &Suggestion, revision: u64) -> Vec<Request> {
    vec![
        Request::Dispatch {
            doc,
            command: spork_session::Command::ApplySuggestion {
                suggestion: Box::new(suggestion.clone()),
            },
            if_revision: Some(revision),
        },
        Request::UpdateView {
            doc,
            change: spork_session::ViewChange::Show {
                layout: suggestion.layout.id,
                sheet: 0,
                side: spork_geom::Side::Front,
            },
        },
    ]
}

#[cfg(test)]
mod tests;
