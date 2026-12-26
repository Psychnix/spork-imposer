// SPDX-License-Identifier: GPL-3.0-or-later

//! What the Bibliothek panel asks of the library (`docs/specs/ui/panels-core.md` 7.6): an asset
//! for the details, the editor and the application; saving a copy or an edit; deleting. A save or
//! a delete that went through is told in a toast, and the lists are asked for again.

use spork_model::{Asset, AssetKind};
use spork_session::{Request, Response};

use super::{LibraryOp, Shell};
use crate::session::{LibraryFolders, State};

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
                    let state = self.connection.state_mut();
                    state.library_saves.remove(&ticket);
                    state.library_save_errors.remove(&ticket);
                }
                self.connection.request(
                    Request::SaveAsset { asset, layer },
                    move |state, result| {
                        let ok = result.is_ok();
                        if let Some(ticket) = ticket {
                            state.library_saves.insert(ticket, ok);
                            if let Err(error) = &result {
                                state.library_save_errors.insert(ticket, error.code.clone());
                            }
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
            LibraryOp::Reload => self.reload_library(),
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

    /// Asks for the folders of the library, unless they are known or on their way.
    pub(super) fn ask_library_folders(&mut self, again: bool) {
        if !self.connection.state_mut().want_library_folders(again) {
            return;
        }
        self.connection
            .request(Request::LibraryStatus, |state, result| {
                take_folders(state, result);
            });
    }

    /// `reload_library`: the lists are asked for again when the content changed (the session
    /// says so) and in any case when the user asked to discard a change.
    pub(super) fn reload_library(&mut self) {
        self.connection
            .request(Request::ReloadLibrary, |state, result| {
                state.forget_library();
                take_folders(state, result);
            });
    }

    /// The same for a window that gained the focus: silent, and the lists stay unless the
    /// session says they changed.
    pub(super) fn refresh_library(&mut self) {
        self.connection
            .request(Request::ReloadLibrary, |state, result| {
                take_folders(state, result);
            });
    }
}

fn take_folders(state: &mut State, result: Result<Response, spork_session::RpcError>) {
    match result {
        Ok(Response::LibraryStatus {
            user,
            teams,
            problems,
        }) => state.set_library_folders(Some(LibraryFolders {
            user,
            teams,
            problems,
        })),
        Ok(_) => state.set_library_folders(None),
        Err(error) => {
            state.set_library_folders(None);
            state.report(error);
        }
    }
}
