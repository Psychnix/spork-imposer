// SPDX-License-Identifier: GPL-3.0-or-later

//! Helpers of the canvas tests: a slice store filled from a recording of the session.

use std::path::Path;
use std::time::Instant;

use spork_session::{Recording, Request, Response, Slice, SliceData, ViewState};

use crate::session::{Entry, SliceStore};

/// A recording of `fixtures/mock-session`.
pub(crate) fn recording(name: &str) -> Recording {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures/mock-session")
        .join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).expect("a recording");
    serde_json::from_str(&text).expect("a recording")
}

/// The slices of a recording in a store, and the view that shows its first sheet. The recordings
/// hold no `layout` slice; it is taken from the job slice, the way the session answers it.
pub(crate) fn store_of(name: &str) -> (SliceStore, ViewState) {
    let mut store = SliceStore::new();
    let mut view = ViewState::default();
    let now = Instant::now();
    for exchange in recording(name).exchanges {
        match (&exchange.request, &exchange.result) {
            (Request::GetSlice { slice, .. }, Ok(Response::Slice { revision, data })) => {
                store.want(slice, now);
                store.apply(slice, Ok((*revision, data.clone())));
            }
            (Request::GetView { .. }, Ok(Response::View { view: shown })) => {
                view = shown.clone();
            }
            _ => {}
        }
    }
    let job = match store.get(&Slice::Job) {
        Some(Entry {
            data: Some(SliceData::Job { job }),
            ..
        }) => Some((**job).clone()),
        _ => None,
    };
    if let Some(job) = job {
        // An answer older than the highest revision seen is dropped, so the layouts come with it.
        let revision = store.highest_revision();
        for layout in &job.layouts {
            let slice = Slice::Layout { id: layout.id };
            store.want(&slice, now);
            store.apply(
                &slice,
                Ok((
                    revision,
                    SliceData::Layout {
                        layout: Box::new(layout.clone()),
                    },
                )),
            );
        }
    }
    (store, view)
}
