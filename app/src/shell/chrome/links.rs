// SPDX-License-Identifier: GPL-3.0-or-later

//! The linked files of the sources (`files.md` 6) and the hint bars of a document: when the
//! files are checked, what the bars say, and what follows relinking and reloading.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use egui::{Context, ViewportId};
use spork_model::common::{EntityPath, SourceId};
use spork_model::job::PageKind;
use spork_model::job::SourceStatus;
use spork_model::{Job, LogicalPage, PageId, PropertyPath, SourceDoc};
use spork_session::{
    Command, DocId, Label, MatchKind, RelinkItem, Request, Response, Slice, SliceData,
    SourceCandidate, SourceCheck, TaskSpec,
};

use super::Shell;
use super::command_ops::{part_holding, part_pages, step};
use crate::panels::PanelId;
use crate::shell::files::{Ask, Kind, Purpose, file_name};
use crate::shell::hints::{Action, Bar, BarKey, HintOp, Holder, PageChoice, PageDecision};
use crate::shell::toasts;

/// The least time between two checks of a document that a window's focus starts.
const EVERY: Duration = Duration::from_secs(5);
/// The library is read again on focus at most this often.
const LIBRARY_RELOAD: Duration = Duration::from_secs(30);

enum Answer {
    Checked(DocId, Vec<SourceCheck>),
    Found(DocId, Vec<SourceCandidate>),
}

/// The files found by the folder search, waiting for the user's choice.
#[derive(Debug)]
pub(super) struct Search {
    doc: DocId,
    /// Per source its name and candidates, and which one is chosen.
    rows: Vec<(SourceId, String, Vec<SourceCandidate>, Option<usize>)>,
}

/// What the shell keeps about linked files and the bars.
pub(super) struct Links {
    checked: HashMap<DocId, Instant>,
    focus: HashMap<ViewportId, bool>,
    library_reloaded: Option<Instant>,
    results: HashMap<DocId, Vec<SourceCheck>>,
    reloaded: HashSet<(DocId, BarKey)>,
    pub(super) migrated: HashMap<DocId, u32>,
    pub(super) holders: HashMap<DocId, Holder>,
    pub(super) on_disk: HashSet<DocId>,
    dismissed: HashSet<(DocId, BarKey)>,
    pub(super) decisions: Vec<PageDecision>,
    pub(super) search: Option<Search>,
    tx: Sender<Answer>,
    rx: Receiver<Answer>,
}

impl std::fmt::Debug for Links {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Links")
            .field("decisions", &self.decisions)
            .field("search", &self.search)
            .finish_non_exhaustive()
    }
}

impl Links {
    pub(super) fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            checked: HashMap::new(),
            focus: HashMap::new(),
            library_reloaded: None,
            results: HashMap::new(),
            reloaded: HashSet::new(),
            migrated: HashMap::new(),
            holders: HashMap::new(),
            on_disk: HashSet::new(),
            dismissed: HashSet::new(),
            decisions: Vec::new(),
            search: None,
            tx,
            rx,
        }
    }
}

/// Whether a check is due: none yet, or the last one is old enough.
fn due(last: Option<Instant>, now: Instant) -> bool {
    due_after(last, now, EVERY)
}

fn due_after(last: Option<Instant>, now: Instant, every: Duration) -> bool {
    last.is_none_or(|at| now.saturating_duration_since(at) >= every)
}

impl Shell {
    fn sources_of(&self, doc: DocId) -> &[SourceDoc] {
        match self
            .connection
            .state()
            .store_of(doc)
            .and_then(|store| store.get(&Slice::Sources))
            .and_then(|entry| entry.data.as_ref())
        {
            Some(SliceData::Sources { sources }) => sources,
            _ => &[],
        }
    }

    fn source_name(&self, doc: DocId, source: SourceId) -> String {
        self.sources_of(doc)
            .iter()
            .find(|s| s.id == source)
            .map_or_else(String::new, |s| file_name(&s.path_abs))
    }

    /// The last check of a source.
    fn checked_source(&self, doc: DocId, source: SourceId) -> Option<&SourceCheck> {
        self.links
            .results
            .get(&doc)?
            .iter()
            .find(|c| c.id == source)
    }

    /// Asks for the check of the files of `doc`; `announce` reports the result in a toast and
    /// failures (the check the user asked for).
    pub(super) fn send_check(&mut self, doc: DocId, announce: bool) {
        self.links.checked.insert(doc, Instant::now());
        let tx = self.links.tx.clone();
        let lang = self.texts.lang();
        self.connection.request(
            Request::CheckSources { doc },
            move |state, result| match result {
                Ok(Response::SourcesChecked { sources, .. }) => {
                    if announce {
                        let with = |status| sources.iter().filter(|s| s.status == status).count();
                        let missing = with(SourceStatus::Missing).to_string();
                        let changed = with(SourceStatus::Changed).to_string();
                        state.tell(crate::texts::Texts::new(lang).fmt(
                            "ui-sources-checked",
                            &[("missing", &missing), ("changed", &changed)],
                        ));
                    }
                    let _ = tx.send(Answer::Checked(doc, sources));
                }
                Ok(_) => {}
                // A check the app starts by itself fails quietly.
                Err(error) if announce => state.report(error),
                Err(error) => tracing::debug!("sources not checked: {}", error.message),
            },
        );
    }

    /// One frame: takes the answers and forgets the documents that are closed.
    pub(super) fn follow_links(&mut self) {
        while let Ok(answer) = self.links.rx.try_recv() {
            match answer {
                Answer::Checked(doc, sources) => self.on_checked(doc, sources),
                Answer::Found(doc, items) => self.on_found(doc, items),
            }
        }
        let docs: Vec<DocId> = self
            .connection
            .state()
            .documents
            .iter()
            .map(|d| d.doc)
            .collect();
        let links = &mut self.links;
        links.checked.retain(|d, _| docs.contains(d));
        links.results.retain(|d, _| docs.contains(d));
        links.migrated.retain(|d, _| docs.contains(d));
        links.holders.retain(|d, _| docs.contains(d));
        links.on_disk.retain(|d| docs.contains(d));
        links.decisions.retain(|d| docs.contains(&d.doc));
        if links
            .search
            .as_ref()
            .is_some_and(|s| !docs.contains(&s.doc))
        {
            links.search = None;
        }
    }

    /// A window got the focus: the files of each document are checked again, at most every
    /// five seconds.
    pub(super) fn follow_focus(&mut self, ctx: &Context, now: Instant) {
        let focused = ctx.input(|i| i.focused);
        let before = self.links.focus.insert(ctx.viewport_id(), focused);
        if !focused || before != Some(false) {
            return;
        }
        // Changes other members of the team made to the library arrive (`files.md` 12).
        if due_after(self.links.library_reloaded, now, LIBRARY_RELOAD) {
            self.links.library_reloaded = Some(now);
            self.refresh_library();
        }
        let docs: Vec<DocId> = self
            .connection
            .state()
            .documents
            .iter()
            .map(|d| d.doc)
            .collect();
        for doc in docs {
            if due(self.links.checked.get(&doc).copied(), now) {
                self.send_check(doc, false);
            }
        }
    }

    fn on_checked(&mut self, doc: DocId, sources: Vec<SourceCheck>) {
        self.links.results.insert(doc, sources.clone());
        let reload = self.connection.state().settings.reload_changed_sources;
        let state = self.connection.state();
        let writable = state.document(doc).is_some_and(|d| !d.read_only);
        // A gesture under way keeps the job as it is; the next check reloads.
        if !reload || !writable || state.in_transaction(doc) {
            return;
        }
        for check in sources {
            if check.status != SourceStatus::Changed {
                continue;
            }
            // Once for each change of the file: a file that cannot be read is not read over
            // and over.
            let key = BarKey::Changed(check.id, check.size, check.modified);
            if !self.links.reloaded.insert((doc, key)) {
                continue;
            }
            let name = file_name(&check.path);
            let text = self.texts.fmt("ui-links-reloading", &[("name", &name)]);
            self.toasts.push(toasts::Kind::Info, text, None);
            self.replace_source_with(doc, check.id, check.path);
        }
    }

    /// The bars of `doc`, most important first.
    pub(super) fn bars(&self, doc: DocId) -> Vec<Bar> {
        let Some(info) = self.connection.state().document(doc) else {
            return Vec::new();
        };
        let text = |key: &str| self.texts.get(key);
        let action = |label: &'static str, op: HintOp| Action { label, op };
        let mut bars = Vec::new();
        if let Some(version) = self.links.migrated.get(&doc) {
            bars.push(Bar {
                key: BarKey::Migrated,
                text: self
                    .texts
                    .fmt("ui-file-migrated", &[("version", &version.to_string())]),
                actions: Vec::new(),
            });
        }
        let read_only = info.read_only;
        if read_only {
            let message = match self.links.holders.get(&doc) {
                Some(holder) if !holder.user.is_empty() => self.texts.fmt(
                    "ui-hint-read-only-holder",
                    &[("user", &holder.user), ("host", &holder.host)],
                ),
                _ => text("ui-hint-read-only"),
            };
            bars.push(Bar {
                key: BarKey::ReadOnly,
                text: message,
                actions: vec![action("ui-hint-save-as", HintOp::SaveAs)],
            });
        }
        if self.links.on_disk.contains(&doc) {
            bars.push(Bar {
                key: BarKey::ChangedOnDisk,
                text: text("ui-hint-on-disk"),
                actions: vec![
                    action("ui-hint-save-as", HintOp::SaveAs),
                    action("ui-hint-overwrite", HintOp::Overwrite),
                    action("ui-file-cancel", HintOp::LeaveOnDisk),
                ],
            });
        }
        bars.extend(self.pack_bar(doc));
        // A read-only job keeps the states it was saved with; the last check tells the truth.
        let status = |source: &SourceDoc| {
            if read_only {
                self.checked_source(doc, source.id)
                    .map_or(source.status, |c| c.status)
            } else {
                source.status
            }
        };
        let sources = self.sources_of(doc);
        let missing: Vec<SourceId> = sources
            .iter()
            .filter(|s| status(s) == SourceStatus::Missing)
            .map(|s| s.id)
            .collect();
        if !missing.is_empty() {
            let count = missing.len().to_string();
            let key = if missing.len() == 1 {
                "ui-hint-missing-one"
            } else {
                "ui-hint-missing-other"
            };
            let mut actions = Vec::new();
            if !read_only {
                if let [only] = missing.as_slice() {
                    actions.push(action("ui-hint-relink", HintOp::Relink(*only)));
                }
                actions.push(action("ui-hint-search", HintOp::Search));
            }
            bars.push(Bar {
                key: BarKey::Missing(missing.clone()),
                text: self.texts.fmt(key, &[("count", &count)]),
                actions,
            });
        }
        for source in sources {
            if status(source) != SourceStatus::Changed {
                continue;
            }
            let check = self.checked_source(doc, source.id);
            let key = BarKey::Changed(
                source.id,
                check.and_then(|c| c.size),
                check.and_then(|c| c.modified),
            );
            let name = file_name(&source.path_abs);
            let mut actions = Vec::new();
            if !read_only {
                actions.push(action("ui-hint-reload", HintOp::Reload(source.id)));
                actions.push(action("ui-hint-ignore", HintOp::Close(key.clone())));
            }
            bars.push(Bar {
                key,
                text: self.texts.fmt("ui-hint-changed", &[("name", &name)]),
                actions,
            });
        }
        bars.retain(|bar| !self.links.dismissed.contains(&(doc, bar.key.clone())));
        bars
    }

    /// The decisions about pages that are still open for `doc`: undoing the change of the
    /// source takes its question along.
    pub(super) fn open_decisions(&self, doc: DocId) -> Vec<PageDecision> {
        let sources = self.sources_of(doc);
        self.links
            .decisions
            .iter()
            .filter(|d| d.doc == doc)
            .filter(|d| {
                sources
                    .iter()
                    .find(|s| s.id == d.source)
                    .is_some_and(|s| s.page_count == d.new)
            })
            .cloned()
            .collect()
    }

    /// Whether the user closed the bar `key` of `doc`.
    pub(super) fn dismissed(&self, doc: DocId, key: &BarKey) -> bool {
        self.links.dismissed.contains(&(doc, key.clone()))
    }

    pub(super) fn hint(&mut self, ctx: &Context, doc: DocId, op: HintOp) {
        match op {
            HintOp::Relink(source) => self.pick_replacement(ctx, doc, source),
            HintOp::Search => self.pick_search_folder(ctx, doc),
            HintOp::Reload(source) => {
                let file = self.checked_source(doc, source).map(|c| c.path.clone());
                let file = file.or_else(|| {
                    self.sources_of(doc)
                        .iter()
                        .find(|s| s.id == source)
                        .map(|s| s.path_abs.clone())
                });
                if let Some(file) = file {
                    self.replace_source_with(doc, source, file);
                }
            }
            HintOp::Close(key) => {
                if key == BarKey::ChangedOnDisk {
                    self.links.on_disk.remove(&doc);
                } else {
                    self.links.dismissed.insert((doc, key));
                }
            }
            HintOp::SaveAs => self.save_file_as(ctx, doc),
            HintOp::Overwrite => self.ask_overwrite(doc),
            HintOp::LeaveOnDisk => {
                self.links.on_disk.remove(&doc);
            }
            HintOp::ImportPresets => self.import_presets(doc),
            HintOp::Pages(source, choice) => self.take_pages(doc, source, choice),
        }
    }

    /// The system dialog for the new file of a source, with the old name filled in.
    pub(super) fn pick_replacement(&mut self, ctx: &Context, doc: DocId, source: SourceId) {
        if self.busy_with_files() {
            return;
        }
        let path = self
            .sources_of(doc)
            .iter()
            .find(|s| s.id == source)
            .map(|s| s.path_abs.clone());
        let dir = path
            .as_deref()
            .and_then(|p| Path::new(p).parent())
            .filter(|d| d.is_dir())
            .map(Path::to_path_buf)
            .or_else(|| self.start_dir(Some(doc)));
        let ask = Ask {
            purpose: Purpose::ReplaceSource(doc, source),
            kind: Kind::Source,
            title: self.texts.get("ui-file-dialog-replace-source"),
            dir,
            name: path.as_deref().map(file_name),
        };
        self.ask_dialog(ctx, ask);
    }

    fn pick_search_folder(&mut self, ctx: &Context, doc: DocId) {
        if self.busy_with_files() {
            return;
        }
        let ask = Ask {
            purpose: Purpose::SearchSources(doc),
            kind: Kind::Folder,
            title: self.texts.get("ui-file-dialog-search"),
            dir: self.start_dir(Some(doc)),
            name: None,
        };
        self.ask_dialog(ctx, ask);
    }

    /// The folder of the search was chosen.
    pub(super) fn search_in(&mut self, doc: DocId, dir: String) {
        let tx = self.links.tx.clone();
        self.connection.request(
            Request::FindSources { doc, dir },
            move |state, result| match result {
                Ok(Response::SourceCandidates { items }) => {
                    let _ = tx.send(Answer::Found(doc, items));
                }
                Ok(_) => {}
                Err(error) => state.report(error),
            },
        );
    }

    fn on_found(&mut self, doc: DocId, items: Vec<SourceCandidate>) {
        if items.is_empty() {
            let text = self.texts.get("ui-links-nothing");
            self.toasts.push(toasts::Kind::Info, text, None);
            return;
        }
        let mut rows: Vec<(SourceId, String, Vec<SourceCandidate>, Option<usize>)> = Vec::new();
        for item in items {
            match rows.last_mut() {
                Some(row) if row.0 == item.source => row.2.push(item),
                _ => {
                    let name = self.source_name(doc, item.source);
                    rows.push((item.source, name, vec![item], None));
                }
            }
        }
        // A file with the same content is chosen in advance, one with the same name is not.
        for row in &mut rows {
            row.3 = row.2.iter().position(|c| c.matched == MatchKind::SameHash);
        }
        self.links.search = Some(Search { doc, rows });
    }

    /// The window with the files found; not modal.
    pub(super) fn search_window(&mut self, ctx: &Context) {
        let Some(mut search) = self.links.search.take() else {
            return;
        };
        let texts = &self.texts;
        let mut apply = false;
        let mut cancel = false;
        egui::Window::new(texts.get("ui-links-found-title"))
            .id(egui::Id::unique("ui-links-found"))
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .show(ui, |ui| {
                        for (source, name, candidates, chosen) in &mut search.rows {
                            ui.push_id(*source, |ui| {
                                ui.strong(name.as_str());
                                ui.radio_value(chosen, None, texts.get("ui-links-none-chosen"));
                                for (index, c) in candidates.iter().enumerate() {
                                    let how = texts.get(match c.matched {
                                        MatchKind::SameHash => "ui-links-same-hash",
                                        MatchKind::SameName => "ui-links-same-name",
                                    });
                                    let label = format!("{} ({how})", c.path);
                                    ui.radio_value(chosen, Some(index), label);
                                }
                            });
                        }
                    });
                ui.horizontal(|ui| {
                    let any = search.rows.iter().any(|row| row.3.is_some());
                    let link = egui::Button::new(texts.get("ui-links-apply"));
                    apply = ui.add_enabled(any, link).clicked();
                    cancel = ui.button(texts.get("ui-file-cancel")).clicked();
                });
            });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            cancel = true;
        }
        if apply {
            let items: Vec<RelinkItem> = search
                .rows
                .iter()
                .filter_map(|row| {
                    Some(RelinkItem {
                        source: row.0,
                        file: row.2.get(row.3?)?.path.clone(),
                    })
                })
                .collect();
            self.connection.start_task(TaskSpec::RelinkSources {
                doc: search.doc,
                items,
            });
        } else if !cancel {
            self.links.search = Some(search);
        }
    }

    /// A task that replaced or relinked sources is done: warn about other content and ask
    /// about another number of pages (`files.md` 6.2).
    pub(super) fn sources_replaced(
        &mut self,
        ctx: &Context,
        doc: DocId,
        result: &serde_json::Value,
    ) {
        let entries: Vec<&serde_json::Value> = match result.get("sources") {
            Some(serde_json::Value::Array(list)) => list.iter().collect(),
            _ => vec![result],
        };
        let mut asked = false;
        for entry in entries {
            let Some((source, pages, sha, old_pages, old_sha)) = replaced(entry) else {
                continue;
            };
            self.links
                .decisions
                .retain(|d| d.doc != doc || d.source != source);
            let name = self.source_name(doc, source);
            if sha != old_sha {
                let text = self.texts.fmt(
                    "ui-links-differs",
                    &[
                        ("name", &name),
                        ("old", &old_pages.to_string()),
                        ("new", &pages.to_string()),
                    ],
                );
                self.toasts.push(toasts::Kind::Warning, text, None);
            }
            if pages != old_pages {
                asked = true;
                self.links.decisions.push(PageDecision {
                    doc,
                    source,
                    name,
                    old: old_pages,
                    new: pages,
                });
            }
        }
        // The question stands in the sources panel; it comes to the front.
        if asked && self.active == Some(doc) {
            self.show_panel(ctx, PanelId::Sources);
        }
    }

    /// One transaction that takes over a changed number of pages.
    fn take_pages(&mut self, doc: DocId, source: SourceId, choice: PageChoice) {
        let Some(at) = self
            .links
            .decisions
            .iter()
            .position(|d| d.doc == doc && d.source == source)
        else {
            return;
        };
        let decision = self.links.decisions.remove(at);
        if choice == PageChoice::Keep {
            return;
        }
        self.with_job(doc, move |state, job, revision| {
            let commands = page_commands(job, source, decision.old..decision.new, choice);
            if commands.is_empty() {
                return;
            }
            let label = Label::new("history-source-pages");
            state.chain_with(step(doc, label, commands, revision));
        });
    }
}

/// `(source, pages, sha256, previous pages, previous sha256)` of one replaced source.
fn replaced(entry: &serde_json::Value) -> Option<(SourceId, u32, &str, u32, &str)> {
    let source = serde_json::from_value(entry.get("source")?.clone()).ok()?;
    let previous = entry.get("previous")?;
    let pages = |v: &serde_json::Value| v.get("pages")?.as_u64()?.try_into().ok();
    Some((
        source,
        pages(entry)?,
        entry.get("sha256")?.as_str()?,
        pages(previous)?,
        previous.get("sha256")?.as_str()?,
    ))
}

/// The commands for `choice` when the file of `source` went from `pages.start` to `pages.end`
/// pages.
fn page_commands(
    job: &Job,
    source: SourceId,
    pages: Range<u32>,
    choice: PageChoice,
) -> Vec<Command> {
    let of_source = |page: &LogicalPage| match page.kind {
        PageKind::Content {
            source: s,
            page_index,
        } if s == source => Some(page_index),
        _ => None,
    };
    let beyond: Vec<PageId> = job
        .pages
        .iter()
        .filter(|p| of_source(p).is_some_and(|i| i >= pages.end))
        .map(|p| p.id)
        .collect();
    match choice {
        PageChoice::Blank => beyond
            .into_iter()
            .map(|id| Command::SetProperty {
                path: PropertyPath {
                    target: EntityPath::Page { id },
                    pointer: "/kind".to_owned(),
                },
                value: serde_json::to_value(PageKind::Blank).unwrap_or_default(),
            })
            .collect(),
        PageChoice::Remove if !beyond.is_empty() => {
            vec![Command::RemovePages { ids: beyond }]
        }
        PageChoice::Append => {
            // Pages of the source that the job still has (kept when the file had fewer) are
            // not added a second time.
            let present: std::collections::BTreeSet<u32> =
                job.pages.iter().filter_map(of_source).collect();
            let new: Vec<LogicalPage> = pages
                .filter(|page_index| !present.contains(page_index))
                .map(|page_index| LogicalPage {
                    id: PageId::from(uuid::Uuid::now_v7()),
                    kind: PageKind::Content { source, page_index },
                    label: None,
                    adjust: Default::default(),
                })
                .collect();
            if new.is_empty() {
                return Vec::new();
            }
            // Behind the last page of the source, in its part.
            let last = job.pages.iter().rposition(|p| of_source(p).is_some());
            let part = last
                .and_then(|i| job.pages.iter().nth(i))
                .and_then(|p| part_holding(job, p.id));
            let at = part.zip(last).and_then(|(part, i)| {
                let id = job.pages.iter().nth(i)?.id;
                let held = part_pages(job, part);
                let at = held.iter().position(|p| *p == id)?;
                u32::try_from(at + 1).ok()
            });
            let ids: Vec<PageId> = new.iter().map(|p| p.id).collect();
            let mut commands = vec![Command::AddPages {
                pages: new,
                part,
                at,
            }];
            if let Some(last) = last
                && last + 1 < job.pages.len()
            {
                commands.push(Command::MovePages {
                    pages: ids,
                    to: u32::try_from(last + 1).unwrap_or(u32::MAX),
                });
            }
            commands
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_by_focus_waits_five_seconds() {
        let at = Instant::now();
        assert!(due(None, at));
        assert!(!due(Some(at), at + Duration::from_secs(4)));
        assert!(due(Some(at), at + Duration::from_secs(5)));
    }

    #[test]
    fn a_result_names_the_old_and_the_new_pages() {
        let entry = serde_json::json!({
            "source": uuid::Uuid::from_u128(1),
            "pages": 2,
            "sha256": "b",
            "previous": {"pages": 3, "sha256": "a"},
        });
        let id = SourceId(uuid::Uuid::from_u128(1));
        assert_eq!(replaced(&entry), Some((id, 2, "b", 3, "a")));
    }

    #[test]
    fn appending_skips_pages_the_job_kept() {
        // The file went from 3 to 1 page and the user left the pages; now it has 4.
        let source = SourceId(uuid::Uuid::from_u128(1));
        let mut job = Job::new(spork_model::common::JobId(uuid::Uuid::from_u128(2)));
        for page_index in 0..3 {
            job.pages.push_back(LogicalPage {
                id: PageId::from(uuid::Uuid::from_u128(10 + u128::from(page_index))),
                kind: PageKind::Content { source, page_index },
                label: None,
                adjust: Default::default(),
            });
        }
        let commands = page_commands(&job, source, 1..4, PageChoice::Append);
        let added: Vec<u32> = commands
            .iter()
            .filter_map(|c| match c {
                Command::AddPages { pages, .. } => Some(pages),
                _ => None,
            })
            .flatten()
            .filter_map(|p| match p.kind {
                PageKind::Content { page_index, .. } => Some(page_index),
                _ => None,
            })
            .collect();
        assert_eq!(added, [3]);
    }
}
