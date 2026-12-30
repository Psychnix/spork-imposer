// SPDX-License-Identifier: GPL-3.0-or-later

//! What the panels of the automation workspace show (spec `hotfolder.md` 12.1, 12.3, 12.4):
//! the folders of the configuration, the queue, the pages of the log with their filter, the
//! details of one job and the statistics. The link asks the client on threads of its own
//! ([`Ask`]) and puts the answers here; the notifications keep the queue and the log up to date
//! without asking again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use jiff::{SignedDuration, Timestamp};
use spork_automation::Finding;
use spork_automation::config;
use spork_automation::control::{
    AutomationClient, ConfigText, ControlError, JobDetail, JobQuery, JobSummary, MAX_LIST,
};
use spork_automation::journal::{Entry, JobState};

/// How many pages of one hot folder the statistics read at most (500 jobs each).
pub const STATS_PAGES: usize = 20;

/// What the panels ask the client for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The configuration, for the folders and the findings (`get_config`, `validate_config`).
    Config,
    /// The waiting and running jobs.
    Queue,
    /// The first page of the log with this filter.
    Log(Filter),
    /// The next page of the log.
    More,
    /// All lines and the log text of one job.
    Job {
        /// Name of the hot folder.
        hotfolder: String,
        /// Id of the job.
        job: String,
    },
    /// The statistics of the last 30 days.
    Stats,
    /// An action on a hot folder or a job.
    Act(Act),
    /// Check the draft of the rule editor (`validate_config`).
    Check(String),
    /// Save a configuration text over the file read as `base_hash` (`save_config`).
    Save {
        /// The text.
        toml: String,
        /// The hash of the file it was made from.
        base_hash: String,
        /// The hot folder this save deletes, if that is all it does.
        deleted: Option<String>,
    },
    /// How a hot folder would take a file (`test_file`).
    Test {
        /// Name of the hot folder.
        hotfolder: String,
        /// The file.
        path: PathBuf,
    },
}

/// An action of the panels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Stop looking at the input folder.
    Pause(String),
    /// Look at it again.
    Resume(String),
    /// End a waiting or running job on the error path.
    Cancel {
        /// Name of the hot folder.
        hotfolder: String,
        /// Id of the job.
        job: String,
    },
    /// Put the inputs of a failed job back.
    Retry {
        /// Name of the hot folder.
        hotfolder: String,
        /// Id of the job.
        job: String,
    },
    /// Run the failed actions of a job again.
    RetryActions {
        /// Name of the hot folder.
        hotfolder: String,
        /// Id of the job.
        job: String,
    },
}

impl Act {
    /// Carries the action out.
    ///
    /// # Errors
    /// What the client answers.
    pub fn run(&self, client: &dyn AutomationClient) -> Result<Option<String>, ControlError> {
        match self {
            Self::Pause(name) => client.pause(name).map(|()| None),
            Self::Resume(name) => client.resume(name).map(|()| None),
            Self::Cancel { hotfolder, job } => client.cancel(hotfolder, job).map(|()| None),
            Self::Retry { hotfolder, job } => client.retry(hotfolder, job).map(Some),
            Self::RetryActions { hotfolder, job } => {
                client.retry_actions(hotfolder, job).map(|()| None)
            }
        }
    }

    /// The Fluent key of the toast when it worked.
    #[must_use]
    pub fn done_key(&self) -> &'static str {
        match self {
            Self::Pause(_) => "ui-hotfolder-paused",
            Self::Resume(_) => "ui-hotfolder-resumed",
            Self::Cancel { .. } => "ui-hotfolder-cancelled",
            Self::Retry { .. } => "ui-hotfolder-retried",
            Self::RetryActions { .. } => "ui-hotfolder-actions-retried",
        }
    }
}

/// The time span of the log filter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Period {
    /// The last 24 hours.
    Day,
    /// The last 7 days.
    #[default]
    Week,
    /// The last 30 days.
    Month,
    /// Everything the journals hold.
    All,
}

impl Period {
    /// All of them, in the order of the filter.
    pub const ALL: [Self; 4] = [Self::Day, Self::Week, Self::Month, Self::All];

    /// The span, `None` for everything.
    #[must_use]
    pub fn span(self) -> Option<SignedDuration> {
        match self {
            Self::Day => Some(SignedDuration::from_hours(24)),
            Self::Week => Some(SignedDuration::from_hours(24 * 7)),
            Self::Month => Some(SignedDuration::from_hours(24 * 30)),
            Self::All => None,
        }
    }

    /// The first time inside the span, as the journals write it.
    #[must_use]
    pub fn since(self, now: Timestamp) -> Option<String> {
        self.span().map(|span| stamp(now - span))
    }

    /// The Fluent key of its name.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Day => "ui-hotfolder-period-day",
            Self::Week => "ui-hotfolder-period-week",
            Self::Month => "ui-hotfolder-period-month",
            Self::All => "ui-hotfolder-period-all",
        }
    }
}

/// A time as the journals write it: UTC to the second, `2026-12-28T14:00:00Z`.
#[must_use]
pub fn stamp(at: Timestamp) -> String {
    at.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// The filter of the log (spec 12.4). The hot folder, the state and the time span go to
/// `list_jobs`; the text is looked for in the names of the inputs of the jobs loaded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// Only this hot folder.
    pub hotfolder: Option<String>,
    /// Only jobs whose last state is this one.
    pub state: Option<JobState>,
    /// Only jobs whose last line is in this span.
    pub period: Period,
    /// Only jobs with an input whose name contains this text (case ignored).
    pub text: String,
}

impl Filter {
    /// The query of the first page at `now`.
    #[must_use]
    pub fn query(&self, now: Timestamp) -> JobQuery {
        JobQuery {
            hotfolder: self.hotfolder.clone(),
            states: self.state.into_iter().collect(),
            since: self.period.since(now),
            before_seq: None,
            limit: MAX_LIST,
        }
    }

    /// Whether a job with this last line in `hotfolder` belongs to the filter, apart from the
    /// text; `since` is the start of the span the page was loaded with.
    #[must_use]
    pub fn admits(&self, hotfolder: &str, entry: &Entry, since: Option<&str>) -> bool {
        self.hotfolder.as_deref().is_none_or(|h| h == hotfolder)
            && self.state.is_none_or(|s| s == entry.state)
            && since.is_none_or(|s| entry.at.as_str() >= s)
    }

    /// Whether the inputs of `entry` contain the text.
    #[must_use]
    pub fn finds(&self, entry: &Entry) -> bool {
        let text = self.text.trim().to_lowercase();
        text.is_empty()
            || entry
                .inputs
                .iter()
                .any(|i| i.name.to_lowercase().contains(&text))
    }
}

/// The newest first: by time, then by hot folder, then by the running number.
fn newest_first(a: &JobSummary, b: &JobSummary) -> std::cmp::Ordering {
    b.entry
        .at
        .cmp(&a.entry.at)
        .then_with(|| a.hotfolder.cmp(&b.hotfolder))
        .then_with(|| b.entry.seq.cmp(&a.entry.seq))
}

/// Takes a new line of a job into `rows`: it replaces the job's row and stays when `keep`
/// says so, at its place in the order. A line older than the row shown (a lower running number
/// of the same journal) changes nothing: it was read before the list.
fn take_line(rows: &mut Vec<JobSummary>, hotfolder: &str, entry: &Entry, keep: bool) {
    if rows
        .iter()
        .any(|r| r.hotfolder == hotfolder && r.entry.job == entry.job && r.entry.seq > entry.seq)
    {
        return;
    }
    rows.retain(|r| !(r.hotfolder == hotfolder && r.entry.job == entry.job));
    if keep {
        let row = JobSummary {
            hotfolder: hotfolder.to_owned(),
            entry: entry.clone(),
        };
        let at = rows
            .binary_search_by(|r| newest_first(r, &row))
            .unwrap_or_else(|i| i);
        rows.insert(at, row);
    }
}

/// All waiting and running jobs, page by page (at most [`QUEUE_PAGES`] pages), newest first;
/// `true` when there were still more.
///
/// # Errors
/// What the client answers.
pub fn read_queue(
    client: &dyn AutomationClient,
    names: &[String],
) -> Result<(Vec<JobSummary>, bool), ControlError> {
    let query = JobQuery {
        states: vec![JobState::Waiting, JobState::Running],
        limit: MAX_LIST,
        ..JobQuery::default()
    };
    let mut jobs: Vec<JobSummary> = Vec::new();
    for _ in 0..QUEUE_PAGES {
        let (page, more) = next_page(client, &query, &jobs, names)?;
        jobs.extend(page);
        if !more {
            jobs.sort_by(newest_first);
            return Ok((jobs, false));
        }
    }
    jobs.sort_by(newest_first);
    Ok((jobs, true))
}

/// The most pages of the queue read at once.
pub const QUEUE_PAGES: usize = 20;

/// The next page of the log after `shown` (spec 12.4: pages of [`MAX_LIST`] jobs). With a hot
/// folder in the filter its journal is read from below the smallest running number shown. For
/// all hot folders each journal is read below its own smallest number (from its newest job when
/// none of its jobs is shown: they are all older than the oldest shown), and the newest
/// [`MAX_LIST`] of all of them make the page.
///
/// # Errors
/// What the client answers.
pub fn next_page(
    client: &dyn AutomationClient,
    first: &JobQuery,
    shown: &[JobSummary],
    names: &[String],
) -> Result<(Vec<JobSummary>, bool), ControlError> {
    let below = |name: &str| {
        shown
            .iter()
            .filter(|r| r.hotfolder == name)
            .map(|r| r.entry.seq)
            .min()
    };
    let folders: Vec<String> = match &first.hotfolder {
        Some(name) => vec![name.clone()],
        None => names.to_vec(),
    };
    let mut rows = Vec::new();
    let mut more = false;
    for name in folders {
        let query = JobQuery {
            hotfolder: Some(name.clone()),
            before_seq: below(&name),
            ..first.clone()
        };
        let list = client.list_jobs(&query)?;
        more |= list.more;
        rows.extend(list.jobs);
    }
    rows.sort_by(newest_first);
    if rows.len() > first.limit {
        rows.truncate(first.limit);
        more = true;
    }
    Ok((rows, more))
}

/// The folders of the configuration and what its check found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folders {
    /// The folders of each hot folder by its name.
    pub dirs: BTreeMap<String, Dirs>,
    /// The findings of `validate_config` (or the syntax error of the file).
    pub findings: Vec<Finding>,
}

impl Folders {
    /// Reads the folders out of the configuration text.
    #[must_use]
    pub fn read(text: &ConfigText, findings: Vec<Finding>) -> Self {
        // The service resolves relative folders against its own working folder, not the app's.
        let place = |dir: PathBuf| match &text.base_dir {
            Some(base) if dir.is_relative() => base.join(dir),
            _ => dir,
        };
        match config::parse(&text.toml) {
            Ok(config) => Self {
                dirs: config
                    .hotfolders
                    .into_iter()
                    .map(|h| {
                        (
                            h.name,
                            Dirs {
                                input: place(h.input_dir),
                                output: place(h.output_dir),
                                error: place(h.error_dir),
                            },
                        )
                    })
                    .collect(),
                findings,
            },
            Err(finding) => Self {
                dirs: BTreeMap::new(),
                findings: vec![finding],
            },
        }
    }

    /// The configuration has errors: the list is read-only (spec 12.1).
    #[must_use]
    pub fn broken(&self) -> bool {
        self.findings
            .iter()
            .any(|f| f.severity == spork_automation::finding::Severity::Error)
    }
}

/// The folders of one hot folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dirs {
    /// Watched folder.
    pub input: PathBuf,
    /// Folder of the results.
    pub output: PathBuf,
    /// Folder of the inputs of failed jobs.
    pub error: PathBuf,
}

/// The pages of the log that are loaded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Log {
    /// The filter they were loaded with.
    pub filter: Filter,
    /// The start of the span at the time of loading.
    pub since: Option<String>,
    /// The jobs, the newest first.
    pub jobs: Vec<JobSummary>,
    /// More jobs match.
    pub more: bool,
    /// A page has arrived.
    pub loaded: bool,
    /// The filter asked for last, while its page has not arrived (or failed to).
    pub asked: Option<Filter>,
}

impl Log {
    /// The filter the controls show and further changes build on: the one asked for last, with
    /// the text of the shown one.
    #[must_use]
    pub fn wanted(&self) -> Filter {
        self.asked.clone().map_or_else(
            || self.filter.clone(),
            |asked| Filter {
                text: self.filter.text.clone(),
                ..asked
            },
        )
    }

    /// The jobs the filter text finds.
    pub fn found(&self) -> impl Iterator<Item = &JobSummary> {
        self.jobs.iter().filter(|r| self.filter.finds(&r.entry))
    }
}

/// The numbers of one hot folder (spec 12.4, Statistik).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FolderStats {
    /// Name of the hot folder.
    pub name: String,
    /// Finished jobs in the last 24 hours, 7 and 30 days.
    pub done: [u32; 3],
    /// Failed jobs in the same spans.
    pub errors: [u32; 3],
    /// Mean duration of the attempts with a duration in 30 days, in milliseconds.
    pub mean_ms: Option<u64>,
    /// The most frequent error codes in 30 days with their number, at most three.
    pub codes: Vec<(String, u32)>,
}

/// The statistics of the jobs of the last 30 days at `now`, for the hot folders `names` in
/// their order. Jobs with a time the app cannot read are left out.
#[must_use]
pub fn stats(jobs: &[JobSummary], names: &[String], now: Timestamp) -> Vec<FolderStats> {
    let limits = [Period::Day, Period::Week, Period::Month].map(|p| p.since(now));
    names
        .iter()
        .map(|name| {
            let mut out = FolderStats {
                name: name.clone(),
                ..FolderStats::default()
            };
            let mut codes: BTreeMap<&str, u32> = BTreeMap::new();
            let (mut total, mut timed) = (0u64, 0u64);
            for row in jobs.iter().filter(|r| &r.hotfolder == name) {
                let at = row.entry.at.as_str();
                let inside = limits
                    .each_ref()
                    .map(|l| l.as_deref().is_none_or(|l| at >= l));
                if !inside[2] {
                    continue;
                }
                let counts = match row.entry.state {
                    JobState::Done => &mut out.done,
                    JobState::Error => &mut out.errors,
                    JobState::Waiting | JobState::Running => continue,
                };
                for (count, inside) in counts.iter_mut().zip(inside) {
                    *count += u32::from(inside);
                }
                if let Some(ms) = row.entry.duration_ms {
                    total += ms;
                    timed += 1;
                }
                if let Some(error) = &row.entry.error {
                    *codes.entry(error.code.as_str()).or_default() += 1;
                }
            }
            out.mean_ms = total.checked_div(timed);
            let mut codes: Vec<(String, u32)> =
                codes.into_iter().map(|(c, n)| (c.to_owned(), n)).collect();
            codes.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            codes.truncate(3);
            out.codes = codes;
            out
        })
        .collect()
}

/// Reads the jobs of the last 30 days of every hot folder, at most [`STATS_PAGES`] pages each;
/// `true` when a hot folder had more (the statistics are then of its newest jobs only).
///
/// # Errors
/// What the client answers.
pub fn read_month(
    client: &dyn AutomationClient,
    names: &[String],
    now: Timestamp,
) -> Result<(Vec<JobSummary>, bool), ControlError> {
    let since = Period::Month.since(now);
    let mut jobs = Vec::new();
    let mut partial = false;
    for name in names {
        let mut before = None;
        for page in 0..STATS_PAGES {
            let list = client.list_jobs(&JobQuery {
                hotfolder: Some(name.clone()),
                states: vec![JobState::Done, JobState::Error],
                since: since.clone(),
                before_seq: before,
                limit: MAX_LIST,
            })?;
            before = list.jobs.iter().map(|r| r.entry.seq).min();
            let more = list.more && before.is_some();
            jobs.extend(list.jobs);
            if !more {
                break;
            }
            partial |= page + 1 == STATS_PAGES;
        }
    }
    Ok((jobs, partial))
}

/// Where the outputs of `entry` are now: after a `move` post action at the place the journal
/// records (`action_files`, one for each output), otherwise in `output_dir`.
#[must_use]
pub fn output_paths(entry: &Entry, output_dir: &Path) -> Vec<PathBuf> {
    let moved = entry.state == JobState::Done && entry.action_files.len() == entry.outputs.len();
    entry
        .outputs
        .iter()
        .enumerate()
        .map(|(i, output)| {
            if moved {
                PathBuf::from(&entry.action_files[i])
            } else {
                output_dir.join(output)
            }
        })
        .collect()
}

/// What the panels show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Desk {
    /// The folders of the configuration, once read.
    pub folders: Option<Folders>,
    /// The waiting and running jobs, once read; the newest first.
    pub queue: Option<Vec<JobSummary>>,
    /// The queue holds more jobs than were read ([`QUEUE_PAGES`] pages).
    pub queue_more: bool,
    /// The pages of the log.
    pub log: Log,
    /// A page of the log is on its way.
    pub log_busy: bool,
    /// The details of the job asked for last.
    pub detail: Option<JobDetail>,
    /// The statistics, once computed, with the time they were computed at.
    pub stats: Option<(Vec<FolderStats>, String)>,
    /// The statistics are being computed.
    pub stats_busy: bool,
    /// The statistics are of the newest jobs only: a hot folder had more than [`STATS_PAGES`]
    /// pages in the month.
    pub stats_partial: bool,
    /// Why the last question failed, for the panel that asked.
    pub failed: Option<String>,
}

impl Desk {
    /// Takes a journal line that a notification brought.
    pub fn take(&mut self, hotfolder: &str, entry: &Entry) {
        self.take_queue(hotfolder, entry);
        self.take_log(hotfolder, entry);
    }

    /// [`Desk::take`] for the queue only.
    pub fn take_queue(&mut self, hotfolder: &str, entry: &Entry) {
        if let Some(queue) = &mut self.queue {
            let keep = matches!(entry.state, JobState::Waiting | JobState::Running);
            take_line(queue, hotfolder, entry, keep);
        }
    }

    /// [`Desk::take`] for the log only.
    pub fn take_log(&mut self, hotfolder: &str, entry: &Entry) {
        if self.log.loaded {
            let keep = self
                .log
                .filter
                .admits(hotfolder, entry, self.log.since.as_deref());
            take_line(&mut self.log.jobs, hotfolder, entry, keep);
        }
    }

    /// The job whose details are shown, when a notification is about it.
    #[must_use]
    pub fn shows(&self, hotfolder: &str, job: &str) -> bool {
        self.detail
            .as_ref()
            .is_some_and(|d| d.hotfolder == hotfolder && d.job == job)
    }
}

#[cfg(test)]
#[path = "desk_tests.rs"]
mod tests;
