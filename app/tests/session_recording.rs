// SPDX-License-Identifier: GPL-3.0-or-later

//! The connection against a recording of the real session (`fixtures/mock-session/`): the same
//! messages the program sees, without engine and workers.

use std::path::Path;
use std::time::Instant;

use spork_app::session::{Connection, SliceState};
use spork_session::{DocId, MockSession, Request, Slice, SliceData};

const DOC: DocId = DocId(1);

fn recording_text() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures/mock-session/booklet-saddle-16.json");
    std::fs::read_to_string(path).expect("recording")
}

fn booklet() -> Connection {
    let mock = MockSession::from_json(&recording_text()).expect("valid recording");
    Connection::new(Box::new(mock), Instant::now())
}

#[test]
fn the_base_slices_of_a_job_arrive_fresh_and_are_requested_once() {
    let mut conn = booklet();
    let t0 = Instant::now();
    let pages = Slice::Pages {
        start: 0,
        count: 1000,
    };
    let slices = [
        Slice::Meta,
        Slice::Sources,
        pages.clone(),
        Slice::Products,
        Slice::Issues,
        Slice::Imposed { layout: None },
        Slice::Stats,
        Slice::SignaturePlan,
        Slice::History,
    ];
    for slice in &slices {
        conn.want(DOC, slice);
    }
    conn.pump(t0);
    for slice in &slices {
        let entry = conn.want(DOC, slice).expect("entry");
        assert_eq!(entry.state, SliceState::Fresh, "{slice:?}");
        assert_eq!(entry.revision, 1, "{slice:?}");
    }
    let entry = conn.want(DOC, &pages).expect("pages");
    let Some(SliceData::Pages { total, pages, .. }) = &entry.data else {
        panic!("pages data");
    };
    assert_eq!((*total, pages.len()), (16, 16));
}

#[test]
fn a_command_of_the_recording_makes_the_touched_slices_stale() {
    let recorded = MockSession::from_json(&recording_text()).expect("valid recording");
    let mut conn = booklet();
    let t0 = Instant::now();
    let meta = Slice::Meta;
    let sources = Slice::Sources;
    conn.want(DOC, &meta);
    conn.want(DOC, &sources);
    conn.pump(t0);

    // The recorded `set_property /meta/name` with its events `job_changed` and `imposed_changed`.
    let rename = recorded
        .recording()
        .exchanges
        .iter()
        .find(|e| matches!(e.request, Request::Dispatch { .. }))
        .expect("a dispatch in the recording")
        .request
        .clone();
    conn.send(rename);
    conn.pump(t0);

    let state = conn.state();
    let store = state.store_of(DOC).expect("store");
    assert_eq!(
        store.get(&meta).map(|e| e.state.clone()),
        Some(SliceState::Stale),
        "the name is part of the meta slice"
    );
    assert_eq!(
        store.get(&sources).map(|e| e.state.clone()),
        Some(SliceState::Fresh),
        "the sources did not change"
    );
    assert!(store.highest_revision() >= 2);
    assert!(state.sheets.get(&DOC).copied().unwrap_or(0) > 0);
}
