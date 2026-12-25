// SPDX-License-Identifier: GPL-3.0-or-later

//! Background tasks of all documents (spec `shell.md` 9.1): kind, document, progress, step and
//! result. Finished tasks stay until the program ends, at most [`KEEP_FINISHED`].

use serde_json::Value;
use spork_model::Issue;
use spork_session::{DocId, RpcError, TaskId, TaskInfo, TaskOutcome, TaskSpec};

/// Most finished tasks that stay in the list; the oldest go first.
pub const KEEP_FINISHED: usize = 50;

/// Where a task stands.
#[derive(Clone, Debug, PartialEq)]
pub enum TaskStatus {
    /// Running.
    Running,
    /// Finished.
    Done {
        /// Files written.
        files: Vec<String>,
        /// Findings.
        issues: Vec<Issue>,
        /// Result specific to the kind.
        result: Option<Value>,
    },
    /// Failed.
    Failed(RpcError),
    /// Cancelled.
    Cancelled,
}

/// One task.
#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    /// Number.
    pub id: TaskId,
    /// Kind as in JSON (`export`, `add_sources` …); empty until the start is known.
    pub kind: String,
    /// Document, if the task belongs to one.
    pub doc: Option<DocId>,
    /// Steps done.
    pub done: u64,
    /// Steps in all; 0 when not known.
    pub total: u64,
    /// Fluent id of the current step.
    pub step: String,
    /// Status.
    pub status: TaskStatus,
    /// What started it, for "Try again".
    pub spec: Option<TaskSpec>,
    /// Order of finishing, to sort finished tasks newest first.
    finished_at: u64,
}

impl Task {
    /// Whether the task still runs.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.status == TaskStatus::Running
    }

    /// The share done, 0 to 1; `None` while the total is not known.
    #[must_use]
    pub fn fraction(&self) -> Option<f32> {
        (self.total > 0).then(|| (self.done as f32 / self.total as f32).clamp(0.0, 1.0))
    }
}

/// All tasks the app knows of.
#[derive(Clone, Debug, Default)]
pub struct TaskStore {
    tasks: Vec<Task>,
    counter: u64,
}

impl TaskStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn slot(&mut self, id: TaskId) -> &mut Task {
        if let Some(i) = self.tasks.iter().position(|t| t.id == id) {
            return &mut self.tasks[i];
        }
        self.tasks.push(Task {
            id,
            kind: String::new(),
            doc: None,
            done: 0,
            total: 0,
            step: String::new(),
            status: TaskStatus::Running,
            spec: None,
            finished_at: 0,
        });
        self.tasks.last_mut().expect("just pushed")
    }

    /// The answer to `start_task`: the task exists now and `spec` started it.
    pub fn started(&mut self, id: TaskId, spec: TaskSpec) {
        let task = self.slot(id);
        task.kind = spec.kind().to_owned();
        task.doc = spec.doc();
        task.spec = Some(spec);
    }

    /// Takes over the tasks the session reports (`list_tasks`), without touching those known.
    pub fn listed(&mut self, items: &[TaskInfo]) {
        for info in items {
            let task = self.slot(info.task);
            if task.kind.is_empty() {
                task.kind.clone_from(&info.kind);
            }
            task.doc = task.doc.or(info.doc);
            if task.is_running() {
                task.done = info.done;
                task.total = info.total;
                task.step.clone_from(&info.step);
            }
        }
    }

    /// `task_progress`.
    pub fn progress(&mut self, id: TaskId, done: u64, total: u64, step: &str) {
        let task = self.slot(id);
        if task.is_running() {
            task.done = done;
            task.total = total;
            step.clone_into(&mut task.step);
        }
    }

    /// `task_finished`, exactly once per task. Drops the oldest finished tasks beyond the limit.
    pub fn finished(&mut self, id: TaskId, outcome: TaskOutcome) {
        self.counter += 1;
        let counter = self.counter;
        let task = self.slot(id);
        task.finished_at = counter;
        task.status = match outcome {
            TaskOutcome::Done {
                files,
                issues,
                result,
            } => {
                if task.total > 0 {
                    task.done = task.total;
                }
                TaskStatus::Done {
                    files,
                    issues,
                    result,
                }
            }
            TaskOutcome::Failed { error } => TaskStatus::Failed(error),
            TaskOutcome::Cancelled => TaskStatus::Cancelled,
        };
        let finished = self.tasks.iter().filter(|t| !t.is_running()).count();
        if finished > KEEP_FINISHED {
            let oldest = self
                .tasks
                .iter()
                .filter(|t| !t.is_running())
                .min_by_key(|t| t.finished_at)
                .map(|t| t.id);
            if let Some(oldest) = oldest {
                self.tasks.retain(|t| t.id != oldest);
            }
        }
    }

    /// Display order: running tasks first (oldest start first), then finished ones, newest first.
    #[must_use]
    pub fn ordered(&self) -> Vec<&Task> {
        let mut running: Vec<&Task> = self.tasks.iter().filter(|t| t.is_running()).collect();
        running.sort_by_key(|t| t.id);
        let mut finished: Vec<&Task> = self.tasks.iter().filter(|t| !t.is_running()).collect();
        finished.sort_by_key(|t| std::cmp::Reverse(t.finished_at));
        running.extend(finished);
        running
    }

    /// One task.
    #[must_use]
    pub fn get(&self, id: TaskId) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }

    /// How many tasks run.
    #[must_use]
    pub fn running(&self) -> usize {
        self.tasks.iter().filter(|t| t.is_running()).count()
    }

    /// Removes the finished tasks from the list (display only; the session keeps nothing of
    /// them).
    pub fn clear_finished(&mut self) {
        self.tasks.retain(Task::is_running);
    }

    /// The status bar text source: the single running task, or only the count.
    #[must_use]
    pub fn single_running(&self) -> Option<&Task> {
        let mut running = self.tasks.iter().filter(|t| t.is_running());
        match (running.next(), running.next()) {
            (Some(only), None) => Some(only),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn export_spec() -> TaskSpec {
        TaskSpec::Export {
            doc: DocId(1),
            profile: None,
            dir: None,
            on_conflict: None,
        }
    }

    fn done() -> TaskOutcome {
        TaskOutcome::Done {
            files: vec!["a.pdf".into()],
            issues: Vec::new(),
            result: None,
        }
    }

    #[test]
    fn a_task_goes_from_started_through_progress_to_done() {
        let mut store = TaskStore::new();
        store.started(TaskId(1), export_spec());
        let task = store.get(TaskId(1)).unwrap();
        assert_eq!(task.kind, "export");
        assert_eq!(task.doc, Some(DocId(1)));
        assert_eq!(task.fraction(), None, "total not known yet");
        store.progress(TaskId(1), 45, 100, "task-step-compose");
        let task = store.get(TaskId(1)).unwrap();
        assert_eq!(task.fraction(), Some(0.45));
        assert_eq!(task.step, "task-step-compose");
        store.finished(TaskId(1), done());
        let task = store.get(TaskId(1)).unwrap();
        assert!(!task.is_running());
        assert_eq!(task.fraction(), Some(1.0));
        assert_eq!(store.running(), 0);
    }

    #[test]
    fn progress_before_the_start_answer_is_not_lost() {
        let mut store = TaskStore::new();
        store.progress(TaskId(7), 1, 4, "task-step-analyse");
        store.started(TaskId(7), export_spec());
        let task = store.get(TaskId(7)).unwrap();
        assert_eq!((task.done, task.total), (1, 4));
        assert_eq!(task.kind, "export");
    }

    #[test]
    fn failed_and_cancelled_tasks_keep_their_spec_for_try_again() {
        let mut store = TaskStore::new();
        store.started(TaskId(1), export_spec());
        let error = RpcError {
            code: "worker-crashed".into(),
            message: "boom".into(),
            holder: None,
            missing: None,
        };
        store.finished(
            TaskId(1),
            TaskOutcome::Failed {
                error: error.clone(),
            },
        );
        let task = store.get(TaskId(1)).unwrap();
        assert_eq!(task.status, TaskStatus::Failed(error));
        assert_eq!(task.spec, Some(export_spec()));
        store.started(TaskId(2), export_spec());
        store.finished(TaskId(2), TaskOutcome::Cancelled);
        assert_eq!(store.get(TaskId(2)).unwrap().status, TaskStatus::Cancelled);
    }

    #[test]
    fn running_tasks_come_first_then_finished_ones_newest_first() {
        let mut store = TaskStore::new();
        for n in 1..=4 {
            store.started(TaskId(n), export_spec());
        }
        store.finished(TaskId(2), done());
        store.finished(TaskId(1), done());
        let order: Vec<u64> = store.ordered().iter().map(|t| t.id.0).collect();
        assert_eq!(order, vec![3, 4, 1, 2]);
        assert_eq!(store.running(), 2);
        assert!(store.single_running().is_none());
        store.finished(TaskId(4), done());
        assert_eq!(store.single_running().map(|t| t.id), Some(TaskId(3)));
    }

    #[test]
    fn at_most_fifty_finished_tasks_stay() {
        let mut store = TaskStore::new();
        for n in 1..=60 {
            store.started(TaskId(n), export_spec());
            store.finished(TaskId(n), done());
        }
        let ordered = store.ordered();
        assert_eq!(ordered.len(), KEEP_FINISHED);
        assert_eq!(ordered[0].id, TaskId(60), "newest first");
        assert!(store.get(TaskId(10)).is_none(), "the oldest went");
        assert!(store.get(TaskId(11)).is_some());
    }

    #[test]
    fn listing_adds_unknown_tasks_without_overwriting_finished_ones() {
        let mut store = TaskStore::new();
        store.started(TaskId(1), export_spec());
        store.finished(TaskId(1), done());
        store.listed(&[
            TaskInfo {
                task: TaskId(1),
                kind: "export".into(),
                doc: Some(DocId(1)),
                done: 1,
                total: 9,
                step: "x".into(),
            },
            TaskInfo {
                task: TaskId(2),
                kind: "add_sources".into(),
                doc: None,
                done: 3,
                total: 6,
                step: "task-step-analyse".into(),
            },
        ]);
        assert!(!store.get(TaskId(1)).unwrap().is_running());
        let two = store.get(TaskId(2)).unwrap();
        assert!(two.is_running());
        assert_eq!(two.kind, "add_sources");
        assert_eq!(two.fraction(), Some(0.5));
    }

    #[test]
    fn clearing_finished_tasks_keeps_the_running_ones() {
        let mut store = TaskStore::new();
        store.started(TaskId(1), export_spec());
        store.started(TaskId(2), export_spec());
        store.finished(TaskId(1), done());
        store.clear_finished();
        assert!(store.get(TaskId(1)).is_none());
        assert!(store.get(TaskId(2)).is_some());
    }
}
