// SPDX-License-Identifier: GPL-3.0-or-later

//! The session: open documents (tabs), each with its own history (plan 4.9).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use spork_library::Library;
use spork_model::{IdGen, Job, validate};
use uuid::Uuid;

use crate::changes::Changes;
use crate::document::{DocId, Document, OpenMode, SessionError};
use crate::history::HistoryLimits;
use crate::lock::{LockError, LockInfo};
use crate::rpc::{DocumentInfo, Event, Request, Response, RpcError, Slice, SliceData};

/// Ids for interactive work: UUID v7 (time-ordered, random). Templates and the command line
/// use [`spork_model::SeededIdGen`] instead, so their output is reproducible.
#[derive(Clone, Copy, Debug, Default)]
pub struct InteractiveIdGen;

impl IdGen for InteractiveIdGen {
    fn next_uuid(&mut self) -> Uuid {
        Uuid::now_v7()
    }
}

/// Who works in this session; written into lock files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    /// User name.
    pub user: String,
    /// Computer name.
    pub host: String,
}

/// All open documents of the program.
pub struct Session {
    library: Arc<Library>,
    identity: Identity,
    limits: HistoryLimits,
    ids: Box<dyn IdGen + Send>,
    docs: BTreeMap<DocId, Document>,
    next_doc: u64,
    events: Vec<Event>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("identity", &self.identity)
            .field("docs", &self.docs.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl Session {
    /// A session without documents.
    #[must_use]
    pub fn new(library: Arc<Library>, identity: Identity) -> Self {
        Self {
            library,
            identity,
            limits: HistoryLimits::default(),
            ids: Box::new(InteractiveIdGen),
            docs: BTreeMap::new(),
            next_doc: 1,
            events: Vec::new(),
        }
    }

    /// Uses another id generator, e.g. a seeded one in tests.
    #[must_use]
    pub fn with_id_gen(mut self, ids: impl IdGen + Send + 'static) -> Self {
        self.ids = Box::new(ids);
        self
    }

    /// Sets the history limits for documents opened from now on.
    #[must_use]
    pub fn with_limits(mut self, limits: HistoryLimits) -> Self {
        self.limits = limits;
        self
    }

    /// The library.
    #[must_use]
    pub fn library(&self) -> &Arc<Library> {
        &self.library
    }

    /// Replaces the library, e.g. after a change in the preset manager.
    pub fn set_library(&mut self, library: Arc<Library>) {
        self.library = library;
    }

    /// The next id for a new entity.
    pub fn next_id<T: From<Uuid>>(&mut self) -> T {
        T::from(self.ids.next_uuid())
    }

    /// An open document.
    ///
    /// # Errors
    /// When there is no such document.
    pub fn document(&self, doc: DocId) -> Result<&Document, SessionError> {
        self.docs.get(&doc).ok_or(SessionError::NoSuchDocument(doc))
    }

    fn document_mut(&mut self, doc: DocId) -> Result<&mut Document, SessionError> {
        self.docs
            .get_mut(&doc)
            .ok_or(SessionError::NoSuchDocument(doc))
    }

    /// Events since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    fn lock_info(&self) -> LockInfo {
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
        LockInfo {
            user: self.identity.user.clone(),
            host: self.identity.host.clone(),
            pid: std::process::id(),
            since,
        }
    }

    fn add(&mut self, document: impl FnOnce(DocId) -> Document) -> DocId {
        let id = DocId(self.next_doc);
        self.next_doc += 1;
        self.docs.insert(id, document(id));
        self.events.push(Event::DocumentOpened { doc: id });
        id
    }

    fn changed(&mut self, doc: DocId, changes: Option<Changes>) -> Result<u64, SessionError> {
        let document = self.document(doc)?;
        let revision = document.revision();
        if let Some(changes) = changes {
            self.events.push(Event::JobChanged {
                doc,
                job_id: document.job().id,
                revision,
                changes,
            });
        }
        Ok(revision)
    }

    /// Handles a request.
    ///
    /// # Errors
    /// When the request fails; nothing changes then.
    pub fn handle(&mut self, request: Request) -> Result<Response, RpcError> {
        self.handle_inner(request).map_err(|e| RpcError {
            code: e.code().to_owned(),
            message: e.to_string(),
            holder: match e {
                SessionError::Lock(LockError::Locked(holder)) => holder,
                _ => None,
            },
        })
    }

    #[allow(clippy::too_many_lines)]
    fn handle_inner(&mut self, request: Request) -> Result<Response, SessionError> {
        Ok(match request {
            Request::ListDocuments => Response::Documents {
                documents: self
                    .docs
                    .values()
                    .map(|d| DocumentInfo {
                        doc: d.id(),
                        job_id: d.job().id,
                        name: d.job().meta.name.clone(),
                        path: d.path().map(|p| p.display().to_string()),
                        dirty: d.is_dirty(),
                        read_only: d.read_only(),
                        revision: d.revision(),
                    })
                    .collect(),
            },
            Request::New { name } => {
                let mut job = Job::new(self.ids.next_uuid().into());
                job.meta.name = name;
                let limits = self.limits;
                let doc = self.add(|id| Document::new(id, job, limits));
                let document = self.document(doc)?;
                Response::Opened {
                    doc,
                    revision: document.revision(),
                    migrated_from: None,
                    read_only: false,
                    issues: Vec::new(),
                }
            }
            Request::Open {
                path,
                read_only,
                take_over_lock,
            } => {
                let mode = match (read_only, take_over_lock) {
                    (true, _) => OpenMode::ReadOnly,
                    (false, true) => OpenMode::TakeOver,
                    (false, false) => OpenMode::Exclusive,
                };
                let id = DocId(self.next_doc);
                let opened =
                    Document::open(id, Path::new(&path), mode, &self.lock_info(), self.limits)?;
                let (migrated_from, issues) = (opened.migrated_from, opened.issues);
                let doc = self.add(|_| opened.document);
                let document = self.document(doc)?;
                Response::Opened {
                    doc,
                    revision: document.revision(),
                    migrated_from,
                    read_only: document.read_only(),
                    issues,
                }
            }
            Request::Save { doc, force } => {
                let library = self.library.clone();
                let document = self.document_mut(doc)?;
                let saved = document.save(&library, force)?;
                let path = document
                    .path()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                self.changed(doc, saved.changes)?;
                let issues = saved.issues;
                self.events.push(Event::DocumentSaved {
                    doc,
                    path: path.clone(),
                });
                Response::Saved { path, issues }
            }
            Request::SaveAs { doc, path } => {
                let library = self.library.clone();
                let lock = self.lock_info();
                let saved = self
                    .document_mut(doc)?
                    .save_as(Path::new(&path), &library, &lock)?;
                self.changed(doc, saved.changes)?;
                let issues = saved.issues;
                self.events.push(Event::DocumentSaved {
                    doc,
                    path: path.clone(),
                });
                Response::Saved { path, issues }
            }
            Request::Close { doc, discard } => {
                if self.document(doc)?.is_dirty() && !discard {
                    return Err(SessionError::Unsaved);
                }
                self.docs.remove(&doc);
                self.events.push(Event::DocumentClosed { doc });
                Response::Closed
            }
            Request::Dispatch { doc, command } => {
                let changes = self.document_mut(doc)?.dispatch(command)?;
                Response::Done {
                    revision: self.changed(doc, Some(changes))?,
                }
            }
            Request::BeginTx { doc, label } => {
                self.document_mut(doc)?.begin_tx(label)?;
                Response::Done {
                    revision: self.changed(doc, None)?,
                }
            }
            Request::CommitTx { doc } => {
                self.document_mut(doc)?.commit_tx()?;
                Response::Done {
                    revision: self.changed(doc, None)?,
                }
            }
            Request::CancelTx { doc } => {
                let changes = self.document_mut(doc)?.cancel_tx()?;
                Response::Done {
                    revision: self.changed(doc, Some(changes))?,
                }
            }
            Request::ReplaceLast { doc, commands } => {
                let changes = self.document_mut(doc)?.replace_last(commands)?;
                Response::Done {
                    revision: self.changed(doc, Some(changes))?,
                }
            }
            Request::Undo { doc } => {
                let changes = self.document_mut(doc)?.undo()?;
                Response::Done {
                    revision: self.changed(doc, changes)?,
                }
            }
            Request::Redo { doc } => {
                let changes = self.document_mut(doc)?.redo()?;
                Response::Done {
                    revision: self.changed(doc, changes)?,
                }
            }
            Request::GotoHistory { doc, position } => {
                let changes = self.document_mut(doc)?.goto(position)?;
                Response::Done {
                    revision: self.changed(doc, changes)?,
                }
            }
            Request::GetHistory { doc } => {
                let history = self.document(doc)?.history();
                Response::History {
                    items: history.items(),
                    cursor: history.cursor(),
                    dropped: history.dropped(),
                }
            }
            Request::GetSlice { doc, slice } => {
                let document = self.document(doc)?;
                Response::Slice {
                    revision: document.revision(),
                    data: slice_data(document.job(), &slice)?,
                }
            }
            Request::Validate { doc } => {
                let document = self.document(doc)?;
                Response::Issues {
                    revision: document.revision(),
                    issues: validate(document.job()),
                }
            }
            Request::GetView { doc } => Response::View {
                view: self.document(doc)?.view().clone(),
            },
            Request::SetView { doc, view } => {
                let document = self.document_mut(doc)?;
                document.set_view(view);
                let view = document.view().clone();
                self.events.push(Event::ViewChanged {
                    doc,
                    view: view.clone(),
                });
                Response::View { view }
            }
        })
    }
}

fn slice_data(job: &Job, slice: &Slice) -> Result<SliceData, SessionError> {
    Ok(match slice {
        Slice::Job => SliceData::Job {
            job: Box::new(job.clone()),
        },
        Slice::Meta => SliceData::Meta {
            meta: job.meta.clone(),
        },
        Slice::Sources => SliceData::Sources {
            sources: job.sources.iter().cloned().collect(),
        },
        Slice::Pages { start, count } => SliceData::Pages {
            total: u32::try_from(job.pages.len()).unwrap_or(u32::MAX),
            start: *start,
            pages: job
                .pages
                .iter()
                .skip(*start as usize)
                .take(*count as usize)
                .cloned()
                .collect(),
        },
        Slice::Products => SliceData::Products {
            products: job.products.iter().cloned().collect(),
        },
        Slice::Layout { id } => SliceData::Layout {
            layout: Box::new(
                job.layouts
                    .iter()
                    .find(|l| l.id == *id)
                    .cloned()
                    .ok_or_else(|| {
                        crate::command::CommandError::NotFound(format!("layout {id}"))
                    })?,
            ),
        },
    })
}
