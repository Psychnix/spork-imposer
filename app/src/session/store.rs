// SPDX-License-Identifier: GPL-3.0-or-later

//! The slice store of one document (spec `shell.md` 13, `README.md` 3.1).
//!
//! Panels say every frame which slices they show ([`SliceStore::want`]); the store answers from
//! its memory and tells the caller to fetch a slice exactly once, also when several panels show
//! it. A slice that a change made out of date keeps its old data until the new one arrives.

use std::time::{Duration, Instant};

use spork_model::LayoutId;
use spork_session::{Changes, RpcError, Slice, SliceData};

/// How long a slice that no panel wants stays in memory.
pub const KEEP: Duration = Duration::from_secs(10);

/// State of one slice.
#[derive(Clone, Debug, PartialEq)]
pub enum SliceState {
    /// The first request is under way; there is no data yet.
    Loading,
    /// The data is the newest the session has sent.
    Fresh,
    /// A change made the data out of date; a new request is under way or due.
    Stale,
    /// The request failed.
    Error(RpcError),
}

/// A slice with its data and state.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Which slice.
    pub slice: Slice,
    /// Revision of the data; 0 while there is none.
    pub revision: u64,
    /// The data, the old one while `state` is [`SliceState::Stale`].
    pub data: Option<SliceData>,
    /// State.
    pub state: SliceState,
    /// A request for this slice is under way.
    in_flight: bool,
    /// Last time a panel wanted it.
    last_wanted: Instant,
}

impl Entry {
    /// A request for this slice is under way.
    #[must_use]
    pub fn in_flight(&self) -> bool {
        self.in_flight
    }
}

/// What the caller has to do after [`SliceStore::want`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// Nothing; the slice is there or already requested.
    Nothing,
    /// Send `get_slice` for it.
    Fetch,
}

/// Slices of one document.
#[derive(Clone, Debug, Default)]
pub struct SliceStore {
    entries: Vec<Entry>,
    /// Highest revision seen in an event or an answer.
    highest: u64,
    /// How often a `job_changed` named the settings (output, mark sets, data, exports, presets).
    settings_epoch: u64,
}

impl SliceStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The highest revision seen so far.
    #[must_use]
    pub fn highest_revision(&self) -> u64 {
        self.highest
    }

    /// How often the settings of the job changed since the store was made. The output of the
    /// job follows them without the layouts changing (orientation, turn of the back, media), so
    /// what is made from the whole job, a preview, asks for this number as well as for the
    /// revision of its sheet.
    #[must_use]
    pub fn settings_epoch(&self) -> u64 {
        self.settings_epoch
    }

    /// A panel wants `slice` in this frame. Returns whether to fetch it.
    pub fn want(&mut self, slice: &Slice, now: Instant) -> Need {
        if let Some(entry) = self.entries.iter_mut().find(|e| &e.slice == slice) {
            entry.last_wanted = now;
            return match (&entry.state, entry.in_flight) {
                (SliceState::Stale, false) => {
                    entry.in_flight = true;
                    Need::Fetch
                }
                _ => Need::Nothing,
            };
        }
        self.entries.push(Entry {
            slice: slice.clone(),
            revision: 0,
            data: None,
            state: SliceState::Loading,
            in_flight: true,
            last_wanted: now,
        });
        Need::Fetch
    }

    /// The entry of `slice`, if the store has one.
    #[must_use]
    pub fn get(&self, slice: &Slice) -> Option<&Entry> {
        self.entries.iter().find(|e| &e.slice == slice)
    }

    /// All entries.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The answer to a fetch of `slice`. An answer older than the highest revision seen is
    /// dropped (the slice stays out of date and is asked for again).
    pub fn apply(&mut self, slice: &Slice, result: Result<(u64, SliceData), RpcError>) {
        let Some(entry) = self.entries.iter_mut().find(|e| &e.slice == slice) else {
            return;
        };
        entry.in_flight = false;
        match result {
            Ok((revision, data)) => {
                if revision < self.highest {
                    // A newer revision was announced while this request ran.
                    entry.state = SliceState::Stale;
                    return;
                }
                self.highest = revision;
                entry.revision = revision;
                entry.data = Some(data);
                entry.state = SliceState::Fresh;
            }
            Err(error) => entry.state = SliceState::Error(error),
        }
    }

    /// `job_changed`: slices the change touches become out of date.
    pub fn job_changed(&mut self, revision: u64, changes: &Changes) {
        self.highest = self.highest.max(revision);
        if changes.settings {
            self.settings_epoch += 1;
        }
        for entry in &mut self.entries {
            if changes.affects(&entry.slice) {
                entry.mark_stale();
            }
        }
    }

    /// `imposed_changed`: the output of the engine for `revision` is ready. Slices of a layout
    /// follow only if that layout is named; the others follow every time.
    pub fn imposed_changed(&mut self, revision: u64, layouts: &[LayoutId]) {
        self.highest = self.highest.max(revision);
        for entry in &mut self.entries {
            let hit = match &entry.slice {
                Slice::Imposed {
                    layout: Some(layout),
                }
                | Slice::Sheet { layout, .. } => layouts.contains(layout),
                Slice::Imposed { layout: None }
                | Slice::Issues
                | Slice::Stats
                | Slice::SignaturePlan
                | Slice::CutPlans
                | Slice::GangPlans => true,
                _ => false,
            };
            if hit {
                entry.mark_stale();
            }
        }
    }

    /// Forgets slices no panel has wanted for [`KEEP`]. Returns how many went.
    pub fn evict(&mut self, now: Instant) -> usize {
        let before = self.entries.len();
        self.entries
            .retain(|e| e.in_flight || now.saturating_duration_since(e.last_wanted) < KEEP);
        before - self.entries.len()
    }
}

impl Entry {
    fn mark_stale(&mut self) {
        match self.state {
            SliceState::Fresh | SliceState::Error(_) => self.state = SliceState::Stale,
            SliceState::Stale | SliceState::Loading => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spork_model::LayoutId;
    use uuid::Uuid;

    fn meta() -> SliceData {
        SliceData::Meta {
            meta: spork_model::job::JobMeta::default(),
        }
    }

    fn layout(n: u128) -> LayoutId {
        LayoutId(Uuid::from_u128(n))
    }

    #[test]
    fn a_slice_is_fetched_once_however_often_it_is_wanted() {
        let t0 = Instant::now();
        let mut store = SliceStore::new();
        assert_eq!(store.want(&Slice::Meta, t0), Need::Fetch);
        assert_eq!(store.want(&Slice::Meta, t0), Need::Nothing);
        assert_eq!(store.want(&Slice::Meta, t0), Need::Nothing);
        assert_eq!(store.get(&Slice::Meta).unwrap().state, SliceState::Loading);
        store.apply(&Slice::Meta, Ok((3, meta())));
        let entry = store.get(&Slice::Meta).unwrap();
        assert_eq!(entry.state, SliceState::Fresh);
        assert_eq!(entry.revision, 3);
        assert_eq!(store.want(&Slice::Meta, t0), Need::Nothing);
    }

    #[test]
    fn a_change_keeps_the_old_data_and_asks_again_once() {
        let t0 = Instant::now();
        let mut store = SliceStore::new();
        store.want(&Slice::Meta, t0);
        store.apply(&Slice::Meta, Ok((1, meta())));
        let changes = Changes {
            meta: true,
            ..Changes::default()
        };
        store.job_changed(2, &changes);
        let entry = store.get(&Slice::Meta).unwrap();
        assert_eq!(entry.state, SliceState::Stale);
        assert!(entry.data.is_some(), "old data stays while it is stale");
        assert_eq!(store.want(&Slice::Meta, t0), Need::Fetch);
        assert_eq!(store.want(&Slice::Meta, t0), Need::Nothing);
        store.apply(&Slice::Meta, Ok((2, meta())));
        assert_eq!(store.get(&Slice::Meta).unwrap().state, SliceState::Fresh);
    }

    #[test]
    fn a_change_that_does_not_touch_a_slice_leaves_it_fresh() {
        let t0 = Instant::now();
        let mut store = SliceStore::new();
        store.want(&Slice::Sources, t0);
        store.apply(
            &Slice::Sources,
            Ok((
                1,
                SliceData::Sources {
                    sources: Vec::new(),
                },
            )),
        );
        let changes = Changes {
            meta: true,
            ..Changes::default()
        };
        store.job_changed(2, &changes);
        assert_eq!(store.get(&Slice::Sources).unwrap().state, SliceState::Fresh);
    }

    #[test]
    fn an_answer_older_than_the_highest_revision_is_dropped() {
        let t0 = Instant::now();
        let mut store = SliceStore::new();
        store.want(&Slice::Meta, t0);
        // The change event for revision 5 arrives before the answer for revision 4.
        store.job_changed(
            5,
            &Changes {
                meta: true,
                ..Changes::default()
            },
        );
        store.apply(&Slice::Meta, Ok((4, meta())));
        let entry = store.get(&Slice::Meta).unwrap();
        assert!(entry.data.is_none(), "the late answer must not be shown");
        assert_eq!(store.want(&Slice::Meta, t0), Need::Fetch, "asks again");
        store.apply(&Slice::Meta, Ok((5, meta())));
        assert_eq!(store.get(&Slice::Meta).unwrap().revision, 5);
    }

    #[test]
    fn a_change_of_the_settings_is_counted_and_other_changes_are_not() {
        let mut store = SliceStore::new();
        assert_eq!(store.settings_epoch(), 0);
        store.job_changed(
            2,
            &Changes {
                meta: true,
                products: true,
                ..Changes::default()
            },
        );
        assert_eq!(store.settings_epoch(), 0);
        let settings = Changes {
            settings: true,
            ..Changes::default()
        };
        store.job_changed(3, &settings);
        assert_eq!(store.settings_epoch(), 1);
        store.job_changed(4, &settings);
        assert_eq!(store.settings_epoch(), 2);
    }

    #[test]
    fn engine_slices_follow_imposed_changed_only() {
        let t0 = Instant::now();
        let mut store = SliceStore::new();
        for slice in [Slice::Stats, Slice::Issues, Slice::Meta] {
            store.want(&slice, t0);
        }
        store.apply(
            &Slice::Stats,
            Ok((
                1,
                SliceData::Stats {
                    stats: Default::default(),
                },
            )),
        );
        store.apply(
            &Slice::Issues,
            Ok((1, SliceData::Issues { issues: Vec::new() })),
        );
        store.apply(&Slice::Meta, Ok((1, meta())));
        // The job changed: engine output keeps its old value until the engine is done.
        store.job_changed(
            2,
            &Changes {
                meta: true,
                settings: true,
                ..Changes::default()
            },
        );
        assert_eq!(store.get(&Slice::Stats).unwrap().state, SliceState::Fresh);
        assert_eq!(store.get(&Slice::Issues).unwrap().state, SliceState::Fresh);
        assert_eq!(store.get(&Slice::Meta).unwrap().state, SliceState::Stale);
        store.imposed_changed(2, &[]);
        assert_eq!(store.get(&Slice::Stats).unwrap().state, SliceState::Stale);
        assert_eq!(store.get(&Slice::Issues).unwrap().state, SliceState::Stale);
    }

    #[test]
    fn imposed_changed_names_the_layouts_whose_sheets_may_differ() {
        let t0 = Instant::now();
        let mut store = SliceStore::new();
        let (a, b) = (layout(1), layout(2));
        let sheet_a = Slice::Sheet {
            layout: a,
            index: 0,
        };
        let sheet_b = Slice::Sheet {
            layout: b,
            index: 0,
        };
        for slice in [&sheet_a, &sheet_b] {
            store.want(slice, t0);
            store
                .entries
                .iter_mut()
                .find(|e| &e.slice == slice)
                .unwrap()
                .state = SliceState::Fresh;
            store
                .entries
                .iter_mut()
                .find(|e| &e.slice == slice)
                .unwrap()
                .in_flight = false;
        }
        store.imposed_changed(2, &[b]);
        assert_eq!(store.get(&sheet_a).unwrap().state, SliceState::Fresh);
        assert_eq!(store.get(&sheet_b).unwrap().state, SliceState::Stale);
    }

    #[test]
    fn a_failed_request_shows_the_error_and_can_be_retried_by_a_change() {
        let t0 = Instant::now();
        let mut store = SliceStore::new();
        store.want(&Slice::Meta, t0);
        let error = RpcError {
            code: "no-such-doc".into(),
            message: "gone".into(),
            holder: None,
        };
        store.apply(&Slice::Meta, Err(error.clone()));
        assert_eq!(
            store.get(&Slice::Meta).unwrap().state,
            SliceState::Error(error)
        );
        assert_eq!(
            store.want(&Slice::Meta, t0),
            Need::Nothing,
            "no request storm"
        );
        store.job_changed(
            2,
            &Changes {
                meta: true,
                ..Changes::default()
            },
        );
        assert_eq!(store.want(&Slice::Meta, t0), Need::Fetch);
    }

    #[test]
    fn slices_nobody_wants_are_dropped_after_ten_seconds() {
        let t0 = Instant::now();
        let mut store = SliceStore::new();
        store.want(&Slice::Meta, t0);
        store.apply(&Slice::Meta, Ok((1, meta())));
        store.want(&Slice::Sources, t0 + Duration::from_secs(8));
        assert_eq!(store.evict(t0 + Duration::from_secs(9)), 0);
        assert_eq!(store.evict(t0 + Duration::from_secs(11)), 1);
        assert!(store.get(&Slice::Meta).is_none());
        assert!(store.get(&Slice::Sources).is_some(), "still in flight");
    }
}
