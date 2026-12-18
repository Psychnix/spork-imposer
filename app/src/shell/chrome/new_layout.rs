// SPDX-License-Identifier: GPL-3.0-or-later

//! A new layout of a kind (`job.new_layout.<kind>`, the menu of the section Layouts): it starts
//! from the defaults of the spec (`panels-core.md` 5.5), which read the entries of the default
//! press and paper of the settings (sheet size, work style, plate, grain) and the finished size
//! of the first page. The app holds the ids only, so the entries are fetched first.

use std::sync::{Arc, Mutex, PoisonError};

use spork_model::job::Job;
use spork_model::library::{Paper, Press};
use spork_model::{Asset, AssetId, AssetKind, AssetRef, PartId};
use spork_session::defaults::LayoutKind;
use spork_session::{DocId, Request, Response, Slice, SliceData};

use super::Shell;
use crate::panels::inspector::layouts::{self, Assets};
use crate::session::{SliceStore, State};

/// What the answers for a new layout bring in; the last one to arrive adds the layout.
#[derive(Default)]
struct Gather {
    job: Option<Job>,
    press: Option<Press>,
    paper: Option<Paper>,
    /// How many answers are still due.
    left: usize,
}

/// Adds the layout to `doc` with what arrived: its requests are a transaction, which goes out
/// after the answer that completed the gathering and goes on only if the session accepts its
/// beginning (another gesture may hold the transaction).
fn finish(
    state: &mut State,
    doc: DocId,
    kind: LayoutKind,
    chosen: Option<PartId>,
    base_name: &str,
    gathered: &Gather,
) {
    // Without the job (its failure is reported) there is nothing to add the layout to.
    let Some(job) = gathered.job.as_ref() else {
        return;
    };
    let assets = Assets {
        press: gathered.press.as_ref(),
        paper: gathered.paper.as_ref(),
    };
    let empty = SliceStore::default();
    let store = state.store_of(doc).unwrap_or(&empty);
    let chain = layouts::new_layout(doc, kind, chosen, job, store, assets, base_name);
    state.chain_with(chain);
}

impl Shell {
    /// Adds a layout of `kind` to the active document, taking its pages from `chosen`, else from
    /// the only part of the job. The job is read from the session, not from what the panels
    /// happen to show.
    pub(super) fn new_layout(&mut self, kind: LayoutKind, chosen: Option<PartId>) {
        let Some(doc) = self.active else {
            return;
        };
        let base_name = self.texts.get(kind.name_key());
        let settings = &self.connection.state().settings;
        let wanted: Vec<(AssetKind, AssetId)> = settings
            .default_press
            .iter()
            .map(|id| (AssetKind::Press, id.clone()))
            .chain(
                settings
                    .default_paper
                    .iter()
                    .map(|id| (AssetKind::Paper, id.clone())),
            )
            .collect();
        // The job, the press and the paper come in any order; whichever answers last adds the
        // layout. A library entry that is gone leaves the layout with the defaults it has
        // without one.
        let gather = Arc::new(Mutex::new(Gather {
            left: 1 + wanted.len(),
            ..Gather::default()
        }));
        let arrived = {
            let gather = Arc::clone(&gather);
            let base_name = base_name.clone();
            move |state: &mut State| {
                let mut gathered = gather.lock().unwrap_or_else(PoisonError::into_inner);
                gathered.left -= 1;
                if gathered.left == 0 {
                    finish(state, doc, kind, chosen, &base_name, &gathered);
                }
            }
        };
        let job_gather = Arc::clone(&gather);
        let job_arrived = arrived.clone();
        self.connection.request(
            Request::GetSlice {
                doc,
                slice: Slice::Job,
            },
            move |state, result| {
                match result {
                    Ok(Response::Slice {
                        data: SliceData::Job { job },
                        ..
                    }) => {
                        job_gather
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .job = Some(*job);
                    }
                    Ok(_) => {}
                    Err(error) => state.report(error),
                }
                job_arrived(state);
            },
        );
        for (asset_kind, id) in wanted {
            let gather = Arc::clone(&gather);
            let arrived = arrived.clone();
            self.connection.request(
                Request::GetAsset {
                    reference: AssetRef::new(asset_kind, id),
                },
                move |state, result| {
                    match result {
                        Ok(Response::Asset { asset, .. }) => {
                            let mut gathered =
                                gather.lock().unwrap_or_else(PoisonError::into_inner);
                            match *asset {
                                Asset::Press(press) => gathered.press = Some(press),
                                Asset::Paper(paper) => gathered.paper = Some(paper),
                                _ => {}
                            }
                        }
                        Ok(_) => {}
                        Err(error) => state.report(error),
                    }
                    arrived(state);
                },
            );
        }
    }
}
