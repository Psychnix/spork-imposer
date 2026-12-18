// SPDX-License-Identifier: GPL-3.0-or-later

//! A new layout of a kind (`job.new_layout.<kind>`, the menu of the section Layouts): it starts
//! from the defaults of the spec (`panels-core.md` 5.5), which read the entries of the default
//! press and paper of the settings (sheet size, work style, plate, grain) and the finished size
//! of the first page. The app holds the ids only, so the entries are fetched first.

use std::sync::{Arc, Mutex, PoisonError};

use spork_model::library::{Paper, Press};
use spork_model::{Asset, AssetId, AssetKind, AssetRef, PartId};
use spork_session::defaults::LayoutKind;
use spork_session::{DocId, Response};

use super::{Kind, Shell};
use crate::panels::inspector::layouts::{self, Assets};
use crate::session::State;

/// What the answers for a new layout bring in; the last one to arrive adds the layout.
#[derive(Default)]
struct Gather {
    press: Option<Press>,
    paper: Option<Paper>,
    /// How many answers are still due.
    left: usize,
}

/// Adds the layout to `doc` with the entries that arrived: its requests follow the answer that
/// completed them.
fn finish(
    state: &mut State,
    doc: DocId,
    kind: LayoutKind,
    chosen: Option<PartId>,
    base_name: &str,
    gathered: &Gather,
) {
    let assets = Assets {
        press: gathered.press.as_ref(),
        paper: gathered.paper.as_ref(),
    };
    // A job that was closed in the meantime has nothing to add the layout to.
    let Some(store) = state.store_of(doc) else {
        return;
    };
    let Some(chain) = layouts::new_layout(doc, kind, chosen, store, assets, base_name) else {
        return;
    };
    for request in chain {
        state.follow_with(request);
    }
}

impl Shell {
    /// Adds a layout of `kind` to the active document, taking its pages from `chosen`, else from
    /// the only part of the job.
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
        if wanted.is_empty() {
            let state = self.connection.state();
            let chain = state.store_of(doc).and_then(|store| {
                layouts::new_layout(doc, kind, chosen, store, Assets::default(), &base_name)
            });
            match chain {
                Some(requests) => self.send_chain(requests),
                None => {
                    let text = self.texts.get("cmd-why-not-yet");
                    self.toasts.push(Kind::Info, text, None);
                }
            }
            return;
        }
        // The press and the paper come in any order; whichever answers last adds the layout. A
        // library entry that is gone leaves the layout with the defaults it has without one.
        let gather = Arc::new(Mutex::new(Gather {
            left: wanted.len(),
            ..Gather::default()
        }));
        for (asset_kind, id) in wanted {
            let gather = Arc::clone(&gather);
            let base_name = base_name.clone();
            self.connection.request(
                spork_session::Request::GetAsset {
                    reference: AssetRef::new(asset_kind, id),
                },
                move |state, result| {
                    let mut gathered = gather.lock().unwrap_or_else(PoisonError::into_inner);
                    match result {
                        Ok(Response::Asset { asset, .. }) => match *asset {
                            Asset::Press(press) => gathered.press = Some(press),
                            Asset::Paper(paper) => gathered.paper = Some(paper),
                            _ => {}
                        },
                        Ok(_) => {}
                        Err(error) => state.report(error),
                    }
                    gathered.left -= 1;
                    if gathered.left == 0 {
                        finish(state, doc, kind, chosen, &base_name, &gathered);
                    }
                },
            );
        }
    }
}
