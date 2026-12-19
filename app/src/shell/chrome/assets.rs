// SPDX-License-Identifier: GPL-3.0-or-later

//! An asset of the library dropped on the sheet (spec `ui/canvas` 11): what it changes depends on
//! its kind, and three of the kinds need something from the session first (the job for the list
//! of mark sets, the asset itself for the size of a sheet format and the settings of an output
//! profile).

use serde_json::{Value, json};
use spork_model::{Asset, AssetId, AssetKind, EntityPath, PropertyPath};
use spork_session::{Command, DocId, Request, Response, Slice, SliceData};

use super::Shell;
use crate::canvas::header::AssetDrop;
use crate::panels::library::model::{self as library, Plan, Target};

/// `SetProperty` on `pointer` of `target`. A value that stands for itself (a press, a paper, a
/// size) holds no revision: the drop acts on what the job is when it arrives. One that was made
/// from what the job held (a list with an addition) names the revision it read, so that a change
/// in between is refused as stale and cannot be lost under the copy.
fn set(
    doc: DocId,
    target: EntityPath,
    pointer: &str,
    value: Value,
    if_revision: Option<u64>,
) -> Request {
    Request::Dispatch {
        doc,
        command: Command::SetProperty {
            path: PropertyPath {
                target,
                pointer: pointer.to_owned(),
            },
            value,
        },
        if_revision,
    }
}

fn id_value(id: &AssetId) -> Value {
    serde_json::to_value(id).unwrap_or(Value::Null)
}

/// The request that puts the press or the paper of the asset in place; the other kinds need more
/// than the id.
fn direct(drop: &AssetDrop) -> Option<Request> {
    let id = id_value(&drop.asset.id);
    let layout = EntityPath::Layout { id: drop.layout };
    match drop.asset.kind {
        AssetKind::Press => Some(set(drop.doc, layout, "/sheet/press", id, None)),
        AssetKind::Paper => Some(set(drop.doc, layout, "/sheet/paper", id, None)),
        AssetKind::OutputProfile
        | AssetKind::SheetFormat
        | AssetKind::MarkSet
        | AssetKind::MarkDef
        | AssetKind::FoldScheme => None,
    }
}

/// What `/sheet/sheet_size` becomes for a sheet format: the format as a fixed size.
fn fixed_size(size: &impl serde::Serialize) -> Value {
    json!({ "kind": "fixed", "size": size })
}

impl Shell {
    /// Applies an asset dropped on the sheet of `drop.layout`: a press or a paper is put in place
    /// at once; a sheet format and an output profile are asked for first, because the size and
    /// the settings are not in the list (a profile brings its output and exports in one
    /// transaction, as the library panel applies it); a mark set is appended to those of the job unless the job has it, and the list that
    /// goes out names the revision it was read at.
    pub(super) fn apply_asset(&mut self, drop: AssetDrop) {
        if let Some(request) = direct(&drop) {
            self.connection.send(request);
            return;
        }
        let AssetDrop { doc, layout, asset } = drop;
        match asset.kind {
            AssetKind::MarkSet => {
                let id = asset.id;
                self.connection.request(
                    Request::GetSlice {
                        doc,
                        slice: Slice::Job,
                    },
                    move |state, result| match result {
                        Ok(Response::Slice {
                            revision,
                            data: SliceData::Job { job },
                        }) => {
                            if job.mark_sets.contains(&id) {
                                return;
                            }
                            let mut sets = job.mark_sets.clone();
                            sets.push(id);
                            let sets = serde_json::to_value(&sets).unwrap_or(Value::Null);
                            state.follow_with(set(
                                doc,
                                EntityPath::Job,
                                "/mark_sets",
                                sets,
                                Some(revision),
                            ));
                        }
                        Ok(_) => {}
                        Err(error) => state.report(error),
                    },
                );
            }
            AssetKind::SheetFormat => {
                self.connection.request(
                    Request::GetAsset { reference: asset },
                    move |state, result| match result {
                        Ok(Response::Asset { asset, .. }) => {
                            if let Asset::SheetFormat(format) = *asset {
                                state.follow_with(set(
                                    doc,
                                    EntityPath::Layout { id: layout },
                                    "/sheet/sheet_size",
                                    fixed_size(&format.size),
                                    None,
                                ));
                            }
                        }
                        Ok(_) => {}
                        Err(error) => state.report(error),
                    },
                );
            }
            AssetKind::OutputProfile => {
                self.connection.request(
                    Request::GetAsset { reference: asset },
                    move |state, result| match result {
                        Ok(Response::Asset { asset, .. }) => {
                            if let Asset::OutputProfile(_) = *asset
                                && let Plan::Commands(commands) =
                                    library::plan(&asset, &Target::default())
                            {
                                state.chain_with(library::chain(doc, asset.name(), commands));
                            }
                        }
                        Ok(_) => {}
                        Err(error) => state.report(error),
                    },
                );
            }
            // A mark definition is placed by the canvas itself; a fold scheme is not accepted.
            _ => {}
        }
    }
}
