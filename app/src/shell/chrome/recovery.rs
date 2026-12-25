// SPDX-License-Identifier: GPL-3.0-or-later

//! Autosave (`files.md` 3.2) and recovery (3.4): the clock of each document, the requests to
//! the session and the entries of the card. System time is used here; ADR-0016 is about model
//! and engine.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use egui::Context;
use spork_session::{DocId, RecoveryItem, Request, Response, RpcError};

use super::Shell;
use crate::platform;
use crate::shell::files::Prompt;
use crate::shell::recovery::{Card, Entry, KEEP_DAYS, Op, Options};
use crate::shell::toasts::Kind;

/// The answers of the session.
enum Answer {
    Listed(Result<Response, RpcError>),
    Written(DocId, u64, Result<Response, RpcError>),
    Restored(String, Result<Response, RpcError>),
}

/// The autosave clock of one document.
#[derive(Debug)]
struct Clock {
    /// When it was last written, or first seen.
    since: Instant,
    /// The revision that was written.
    revision: Option<u64>,
    writing: bool,
}

/// What the shell keeps for autosave and recovery.
pub(super) struct Recovery {
    options: Options,
    listed: bool,
    pub(super) card: Card,
    clocks: HashMap<DocId, Clock>,
    /// The documents whose failed write was told already.
    told: HashSet<DocId>,
    tx: Sender<Answer>,
    rx: Receiver<Answer>,
}

impl std::fmt::Debug for Recovery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Recovery")
            .field("card", &self.card)
            .field("clocks", &self.clocks)
            .finish_non_exhaustive()
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Whether the file of the entry was written after the entry itself.
fn file_is_newer(item: &RecoveryItem) -> Option<bool> {
    let changed = std::fs::metadata(item.meta.path.as_deref()?)
        .and_then(|m| m.modified())
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some(i64::try_from(changed).is_ok_and(|changed| changed > item.meta.written))
}

impl Shell {
    /// Turns autosave and the recovery card on.
    #[must_use]
    pub fn with_recovery(mut self, options: Options) -> Self {
        self.host.clone_from(&options.host);
        let (tx, rx) = mpsc::channel();
        self.recovery = Some(Recovery {
            card: Card {
                entries: Vec::new(),
                unexpected_end: options.unexpected_end,
            },
            options,
            listed: false,
            clocks: HashMap::new(),
            told: HashSet::new(),
            tx,
            rx,
        });
        self
    }

    /// One frame of autosave and recovery: takes the answers, lists the entries at the start
    /// and writes the documents whose time has come.
    pub(super) fn follow_recovery(&mut self, ctx: &Context, now: Instant) {
        let Some(recovery) = &mut self.recovery else {
            return;
        };
        let answers: Vec<Answer> = recovery.rx.try_iter().collect();
        if !std::mem::replace(&mut recovery.listed, true) {
            let tx = recovery.tx.clone();
            self.connection
                .request(Request::ListRecovery, move |_, result| {
                    let _ = tx.send(Answer::Listed(result));
                });
        }
        for answer in answers {
            match answer {
                Answer::Listed(result) => self.recovery_listed(result),
                Answer::Written(doc, revision, result) => self.written(doc, revision, now, result),
                Answer::Restored(entry, result) => self.restored(&entry, result),
            }
        }
        self.autosave(ctx, now);
    }

    /// Writes every document with changes that have not been written, once its interval has
    /// passed and no gesture is under way.
    fn autosave(&mut self, ctx: &Context, now: Instant) {
        let seconds = self.connection.state().settings.autosave_seconds;
        let Some(recovery) = &mut self.recovery else {
            return;
        };
        let documents = &self.connection.state().documents;
        recovery
            .clocks
            .retain(|doc, _| documents.iter().any(|d| d.doc == *doc));
        if seconds == 0 {
            return;
        }
        let interval = recovery
            .options
            .interval
            .unwrap_or(Duration::from_secs(u64::from(seconds)));
        let mut due = Vec::new();
        for d in documents {
            let clock = recovery.clocks.entry(d.doc).or_insert(Clock {
                since: now,
                revision: None,
                writing: false,
            });
            if !d.dirty || clock.writing || clock.revision == Some(d.revision) {
                continue;
            }
            let passed = now.saturating_duration_since(clock.since);
            if passed < interval {
                ctx.request_repaint_after(interval - passed);
            } else if !self.connection.state().in_transaction(d.doc) {
                clock.writing = true;
                due.push((d.doc, d.revision));
            }
        }
        let tx = recovery.tx.clone();
        let written_at = i64::try_from(unix_now()).unwrap_or(i64::MAX);
        for (doc, revision) in due {
            let tx = tx.clone();
            let request = Request::WriteRecovery {
                doc,
                now: written_at,
            };
            self.connection.request(request, move |_, result| {
                let _ = tx.send(Answer::Written(doc, revision, result));
            });
        }
    }

    fn written(
        &mut self,
        doc: DocId,
        revision: u64,
        now: Instant,
        result: Result<Response, RpcError>,
    ) {
        let Some(recovery) = &mut self.recovery else {
            return;
        };
        let Some(clock) = recovery.clocks.get_mut(&doc) else {
            return;
        };
        clock.writing = false;
        match result {
            Ok(_) => {
                clock.revision = Some(revision);
                clock.since = now;
                recovery.told.remove(&doc);
            }
            // A transaction began meanwhile: the write follows its end.
            Err(error) if error.code == "tx-open" => {}
            Err(error) => {
                // Tried again after the next interval.
                clock.since = now;
                if recovery.told.insert(doc) {
                    tracing::warn!("recovery file not written: {}", error.message);
                    let name = self.document_name(doc);
                    let text = self
                        .texts
                        .fmt("ui-recovery-write-failed", &[("name", &name)]);
                    self.toasts.push(Kind::Error, text, None);
                }
            }
        }
    }

    pub(super) fn document_name(&self, doc: DocId) -> String {
        self.connection
            .state()
            .documents
            .iter()
            .find(|d| d.doc == doc)
            .map_or_else(String::new, |d| d.name.clone())
    }

    /// The entries the card offers: those of this computer whose process is gone. Old ones are
    /// removed.
    fn recovery_listed(&mut self, result: Result<Response, RpcError>) {
        let Some(recovery) = &mut self.recovery else {
            return;
        };
        let items = match result {
            Ok(Response::Recovery { items }) => items,
            Ok(_) => return,
            Err(error) => {
                tracing::warn!("recovery files not listed: {}", error.message);
                return;
            }
        };
        let oldest = unix_now().saturating_sub(KEEP_DAYS * 24 * 60 * 60);
        let oldest = i64::try_from(oldest).unwrap_or(i64::MAX);
        let mut old = Vec::new();
        for item in items {
            let here = item.meta.host == recovery.options.host;
            if here && platform::is_running(item.meta.pid) {
                continue;
            }
            if item.meta.written < oldest {
                old.push(item.entry);
            } else if here {
                recovery.card.entries.push(Entry {
                    file_is_newer: file_is_newer(&item),
                    item,
                    error: None,
                    busy: false,
                });
            }
        }
        for entry in old {
            self.connection.send(Request::DiscardRecovery { entry });
        }
    }

    pub(super) fn recovery_op(&mut self, op: Op) {
        let Some(recovery) = &mut self.recovery else {
            return;
        };
        match op {
            Op::Restore(entries) => {
                for entry in &mut recovery.card.entries {
                    if entry.busy || !entries.contains(&entry.item.entry) {
                        continue;
                    }
                    entry.busy = true;
                    entry.error = None;
                    let name = entry.item.entry.clone();
                    let tx = recovery.tx.clone();
                    self.connection.request(
                        Request::OpenRecovery {
                            entry: name.clone(),
                        },
                        move |_, result| {
                            let _ = tx.send(Answer::Restored(name, result));
                        },
                    );
                }
            }
            Op::Discard(entries) => {
                let name = match entries.as_slice() {
                    [one] => recovery
                        .card
                        .entries
                        .iter()
                        .find(|e| e.item.entry == *one)
                        .map(|e| e.item.meta.name.clone()),
                    _ => None,
                };
                self.open_prompt(Prompt::DiscardRecovery { entries, name });
            }
        }
    }

    /// The user confirmed: the entries go.
    pub(super) fn discard_recovery(&mut self, entries: Vec<String>) {
        if let Some(recovery) = &mut self.recovery {
            recovery
                .card
                .entries
                .retain(|e| !entries.contains(&e.item.entry));
        }
        for entry in entries {
            self.connection.send(Request::DiscardRecovery { entry });
        }
    }

    fn restored(&mut self, entry: &str, result: Result<Response, RpcError>) {
        let Some(recovery) = &mut self.recovery else {
            return;
        };
        let Some(at) = recovery
            .card
            .entries
            .iter()
            .position(|e| e.item.entry == entry)
        else {
            return;
        };
        match result {
            Ok(response) => {
                let restored = recovery.card.entries.remove(at);
                if let Response::Opened {
                    doc,
                    migrated_from: Some(version),
                    ..
                } = response
                {
                    self.links.migrated.insert(doc, version);
                }
                if let Response::Opened {
                    lock_holder: Some(holder),
                    ..
                } = &response
                {
                    let name = &restored.item.meta.name;
                    let text = if holder.user.is_empty() && holder.host.is_empty() {
                        self.texts
                            .fmt("ui-recovery-locked-unknown", &[("name", name)])
                    } else {
                        self.texts.fmt(
                            "ui-recovery-locked",
                            &[
                                ("name", name),
                                ("user", &holder.user),
                                ("host", &holder.host),
                            ],
                        )
                    };
                    self.toasts.push(Kind::Warning, text, None);
                }
            }
            Err(error) => {
                let text = super::error_text(&self.texts, &error);
                let card = &mut recovery.card.entries[at];
                card.busy = false;
                card.error = Some(text);
            }
        }
    }
}
