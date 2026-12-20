// SPDX-License-Identifier: GPL-3.0-or-later

//! What the Bibliothek panel asks of the library (`docs/specs/ui/panels-core.md` 7.6): an asset
//! for the details, the editor and the application; saving a copy or an edit; deleting. A save or
//! a delete that went through is told in a toast, and the lists are asked for again.

use spork_model::{Asset, AssetKind};
use spork_session::{Request, Response};

use super::{LibraryOp, Shell};

impl Shell {
    /// Sends what the panel asked for.
    pub(super) fn library_op(&mut self, op: LibraryOp) {
        match op {
            LibraryOp::Load(reference) => {
                if !self.connection.state_mut().want_asset(&reference) {
                    return;
                }
                let key = reference.clone();
                self.connection
                    .request(
                        Request::GetAsset { reference },
                        move |state, result| match result {
                            Ok(Response::Asset { asset, layer }) => {
                                let asset: Asset = *asset;
                                state.set_asset(key, Some((asset, layer)));
                            }
                            Ok(_) => state.set_asset(key, None),
                            Err(error) => {
                                // A mark or mark set that is gone is shown in the marks list
                                // itself, not as a message.
                                let quiet = error.code == "no-such-asset"
                                    && matches!(key.kind, AssetKind::MarkDef | AssetKind::MarkSet);
                                state.set_asset(key, None);
                                if !quiet {
                                    state.report(error);
                                }
                            }
                        },
                    );
            }
            LibraryOp::Save {
                asset,
                layer,
                done,
                ticket,
            } => {
                if let Some(ticket) = ticket {
                    self.connection.state_mut().library_saves.remove(&ticket);
                }
                self.connection.request(
                    Request::SaveAsset { asset, layer },
                    move |state, result| {
                        let ok = result.is_ok();
                        if let Some(ticket) = ticket {
                            state.library_saves.insert(ticket, ok);
                        }
                        match result {
                            Ok(_) => {
                                state.forget_library();
                                state.tell(done);
                            }
                            Err(error) => state.report(error),
                        }
                    },
                );
            }
            LibraryOp::Delete {
                reference,
                layer,
                done,
            } => {
                self.connection.request(
                    Request::DeleteAsset { reference, layer },
                    move |state, result| match result {
                        Ok(_) => {
                            state.forget_library();
                            state.tell(done);
                        }
                        Err(error) => state.report(error),
                    },
                );
            }
        }
    }
}
