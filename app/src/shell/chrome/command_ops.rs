// SPDX-License-Identifier: GPL-3.0-or-later

//! What the commands of the registry need the state of the app for (`docs/specs/ui/commands.md`
//! 3 to 11): the dialogs that lead to a task or a file, and the edits that have to read the job
//! first. The job is read from the session, not from what the panels happen to show, and an edit
//! made from it names the revision it was read at.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use egui::Context;
use spork_geom::Quadrant;
use spork_model::job::{Job, LogicalPage, PageKind, PartKind, SourceStatus};
use spork_model::{
    Asset, AssetKind, AssetRef, EntityPath, JobId, PageId, PartId, ProductId, PropertyPath,
    SourceId,
};
use spork_session::defaults;
use spork_session::{
    Command, DataExport, DocId, Label, Proof, Remember, Request, Response, SelectionItem, Slice,
    SliceData, TaskSpec, ViewState,
};

use super::Shell;
use crate::commands::condition::{Facts, Selection};
use crate::commands::dispatch::{Effect, PagesOp, SheetOp};
use crate::panels::PanelId;
use crate::panels::inspector;
use crate::panels::output::OutputOp;
use crate::session::State;
use crate::shell::files::{Ask, Kind, Purpose};
use crate::shell::toasts::Kind as ToastKind;
use crate::texts::Texts;

fn set_layout_property(
    layout: spork_model::LayoutId,
    pointer: &str,
    value: serde_json::Value,
) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target: EntityPath::Layout { id: layout },
            pointer: pointer.to_owned(),
        },
        value,
    }
}

fn dispatch(doc: DocId, command: Command, revision: Option<u64>) -> Request {
    Request::Dispatch {
        doc,
        command,
        if_revision: revision,
    }
}

/// `commands` as one step of the history with the text `label`.
fn step(doc: DocId, label: Label, commands: Vec<Command>, revision: u64) -> Vec<Request> {
    let mut chain = vec![Request::BeginTx {
        doc,
        label: Some(label),
        if_revision: Some(revision),
    }];
    chain.extend(commands.into_iter().map(|c| dispatch(doc, c, None)));
    chain.push(Request::CommitTx { doc });
    chain
}

/// The part that holds `page`.
fn part_holding(job: &Job, page: PageId) -> Option<PartId> {
    job.products
        .iter()
        .flat_map(|p| p.parts.iter())
        .find(|part| part.pages.iter().any(|p| *p == page))
        .map(|part| part.id)
}

fn part_pages(job: &Job, part: PartId) -> Vec<PageId> {
    job.products
        .iter()
        .flat_map(|p| p.parts.iter())
        .find(|p| p.id == part)
        .map(|p| p.pages.iter().copied().collect())
        .unwrap_or_default()
}

/// The part of the active layout, else the first part of the job.
fn active_part(job: &Job, layout: Option<spork_model::LayoutId>) -> Option<PartId> {
    layout
        .and_then(|id| job.layouts.iter().find(|l| l.id == id))
        .and_then(|l| l.parts.first().copied())
        .or_else(|| {
            job.products
                .iter()
                .flat_map(|p| p.parts.iter())
                .map(|p| p.id)
                .next()
        })
}

/// The selected page that stands furthest back in its part (the place new pages go behind is a
/// place in a part, and a part may have another order than the pool); among pages of no part the
/// last one of the pool.
fn last_of(job: &Job, pages: &[PageId]) -> Option<PageId> {
    job.products
        .iter()
        .flat_map(|p| p.parts.iter())
        .flat_map(|part| part.pages.iter().copied().enumerate())
        .filter(|(_, id)| pages.contains(id))
        .max_by_key(|(at, _)| *at)
        .map(|(_, id)| id)
        .or_else(|| {
            job.pages
                .iter()
                .rev()
                .map(|p| p.id)
                .find(|id| pages.contains(id))
        })
}

/// Where new pages of files go: the part of the selected page, else the first part of the job;
/// with `behind` right behind the last selected page (`pages.add`).
fn target_of_sources(job: &Job, pages: &[PageId], behind: bool) -> (Option<PartId>, Option<u32>) {
    let last = last_of(job, pages);
    let part = last
        .and_then(|page| part_holding(job, page))
        .or_else(|| active_part(job, None));
    let at = last
        .filter(|_| behind)
        .zip(part)
        .and_then(|(page, part)| part_pages(job, part).iter().position(|p| *p == page))
        .and_then(|at| u32::try_from(at + 1).ok());
    (part, at)
}

fn new_page_id() -> PageId {
    PageId::from(uuid::Uuid::now_v7())
}

/// `pages.assign_part.new`: the selected pages leave their parts and form a new part of the kind
/// `custom` (an arbitrary selection is not necessarily a body), in the order of the pool. It goes to the product of the first of them, else to the only one; a
/// job without a product gets one first. `None` with several products and no page in one.
fn new_part_requests(
    doc: DocId,
    job: &Job,
    revision: u64,
    selected: &[PageId],
    name: &str,
) -> Option<Vec<Request>> {
    let moved: Vec<PageId> = job
        .pages
        .iter()
        .map(|p| p.id)
        .filter(|id| selected.contains(id))
        .collect();
    if moved.is_empty() {
        return Some(Vec::new());
    }
    let mut part = defaults::part(PartKind::Custom, PartId::from(uuid::Uuid::now_v7()), name);
    part.pages = moved.iter().copied().collect();
    let held = moved.iter().find_map(|page| part_holding(job, *page));
    let product = job
        .products
        .iter()
        .find(|p| p.parts.iter().any(|part| Some(part.id) == held))
        .or_else(|| (job.products.len() == 1).then(|| job.products.iter().next())?)
        .map(|p| p.id);
    let mut commands: Vec<Command> = job
        .products
        .iter()
        .flat_map(|p| p.parts.iter())
        .filter_map(|part| {
            let kept: Vec<PageId> = part
                .pages
                .iter()
                .copied()
                .filter(|p| !moved.contains(p))
                .collect();
            (kept.len() != part.pages.len()).then_some(Command::SetPartPages {
                part: part.id,
                pages: kept,
            })
        })
        .collect();
    let product = match product {
        Some(id) => id,
        None if job.products.is_empty() => {
            let mut named = Job::new(JobId(uuid::Uuid::now_v7()));
            named.meta = job.meta.clone();
            let new = defaults::product(
                PartKind::Custom,
                ProductId::from(uuid::Uuid::now_v7()),
                &named,
            );
            let id = new.id;
            commands.push(Command::AddProduct { product: new });
            id
        }
        None => return None,
    };
    commands.push(Command::AddPart { product, part });
    Some(step(
        doc,
        Label::new("history-assign-part"),
        commands,
        revision,
    ))
}

/// The requests of a command of `pages.*` on the job at `revision`.
fn pages_requests(
    doc: DocId,
    job: &Job,
    revision: u64,
    layout: Option<spork_model::LayoutId>,
    op: PagesOp,
    selected: &[PageId],
) -> Vec<Request> {
    match op {
        PagesOp::InsertBlank => {
            let last = last_of(job, selected);
            let held = last.and_then(|page| part_holding(job, page));
            let part = match last {
                Some(_) => held,
                None => active_part(job, layout),
            };
            let at = last
                .zip(held)
                .and_then(|(page, part)| part_pages(job, part).iter().position(|p| *p == page))
                .and_then(|at| u32::try_from(at + 1).ok());
            let page = LogicalPage {
                id: new_page_id(),
                kind: PageKind::Blank,
                label: None,
                adjust: Default::default(),
            };
            let command = Command::AddPages {
                pages: vec![page],
                part,
                at,
            };
            vec![dispatch(doc, command, Some(revision))]
        }
        PagesOp::Duplicate => {
            // The pool and the parts as they will be, so that each copy lands behind its
            // original whatever was put in before it.
            let mut pool: Vec<PageId> = job.pages.iter().map(|p| p.id).collect();
            let mut parts: BTreeMap<PartId, Vec<PageId>> = BTreeMap::new();
            let mut commands = Vec::new();
            for page in job.pages.iter().filter(|p| selected.contains(&p.id)) {
                let mut copy = page.clone();
                copy.id = new_page_id();
                let part = part_holding(job, page.id);
                let at = part.map(|part| {
                    let list = parts.entry(part).or_insert_with(|| part_pages(job, part));
                    let at = list
                        .iter()
                        .position(|p| *p == page.id)
                        .map_or(list.len(), |i| i + 1);
                    list.insert(at, copy.id);
                    u32::try_from(at).unwrap_or(u32::MAX)
                });
                let to = pool
                    .iter()
                    .position(|p| *p == page.id)
                    .map_or(pool.len(), |i| i + 1);
                pool.insert(to, copy.id);
                let id = copy.id;
                commands.push(Command::AddPages {
                    pages: vec![copy],
                    part,
                    at,
                });
                commands.push(Command::MovePages {
                    pages: vec![id],
                    to: u32::try_from(to).unwrap_or(u32::MAX),
                });
            }
            if commands.is_empty() {
                return Vec::new();
            }
            step(
                doc,
                Label::new("history-duplicate-pages"),
                commands,
                revision,
            )
        }
        PagesOp::Reverse => {
            let active = active_part(job, layout);
            let commands: Vec<Command> = job
                .products
                .iter()
                .flat_map(|p| p.parts.iter())
                .filter_map(|part| {
                    let mut pages: Vec<PageId> = part.pages.iter().copied().collect();
                    // Without a selection the whole active part, else the selected pages among
                    // the places they hold.
                    let places: Vec<usize> = (0..pages.len())
                        .filter(|&i| {
                            if selected.is_empty() {
                                Some(part.id) == active
                            } else {
                                selected.contains(&pages[i])
                            }
                        })
                        .collect();
                    if places.len() < 2 {
                        return None;
                    }
                    let reversed: Vec<PageId> = places.iter().rev().map(|&i| pages[i]).collect();
                    for (&at, page) in places.iter().zip(reversed) {
                        pages[at] = page;
                    }
                    Some(Command::SetPartPages {
                        part: part.id,
                        pages,
                    })
                })
                .collect();
            if commands.is_empty() {
                return Vec::new();
            }
            step(doc, Label::new("history-reverse-pages"), commands, revision)
        }
        PagesOp::Assign(target) => {
            let moved: Vec<PageId> = job
                .pages
                .iter()
                .map(|p| p.id)
                .filter(|id| selected.contains(id))
                .collect();
            let mut commands = Vec::new();
            let mut goal = None;
            for part in job.products.iter().flat_map(|p| p.parts.iter()) {
                let kept: Vec<PageId> = part
                    .pages
                    .iter()
                    .copied()
                    .filter(|p| !moved.contains(p))
                    .collect();
                if part.id == target {
                    goal = Some((part.pages.iter().copied().collect::<Vec<_>>(), kept));
                } else if kept.len() != part.pages.len() {
                    commands.push(Command::SetPartPages {
                        part: part.id,
                        pages: kept,
                    });
                }
            }
            let Some((before, mut pages)) = goal else {
                return Vec::new();
            };
            pages.extend(moved);
            if pages != before {
                commands.push(Command::SetPartPages {
                    part: target,
                    pages,
                });
            }
            if commands.is_empty() {
                return Vec::new();
            }
            step(doc, Label::new("history-assign-part"), commands, revision)
        }
        // Needs the name of the new part: `new_part_requests`.
        PagesOp::AssignNew => Vec::new(),
        PagesOp::Rotate(turns) => {
            let commands: Vec<Command> = job
                .pages
                .iter()
                .filter(|p| selected.contains(&p.id))
                .filter_map(|page| {
                    let quarters = (page.adjust.rotate.turns() + turns) % 4;
                    let turned = Quadrant::ALL[usize::from(quarters)];
                    Some(Command::SetProperty {
                        path: PropertyPath {
                            target: EntityPath::Page { id: page.id },
                            pointer: "/adjust/rotate".to_owned(),
                        },
                        value: serde_json::to_value(turned).ok()?,
                    })
                })
                .collect();
            // One page is one command, several are one step, as for the scale of pages.
            match commands.len() {
                0 => Vec::new(),
                1 => commands
                    .into_iter()
                    .map(|c| dispatch(doc, c, Some(revision)))
                    .collect(),
                _ => {
                    let mut chain = vec![Request::BeginTx {
                        doc,
                        label: None,
                        if_revision: Some(revision),
                    }];
                    chain.extend(commands.into_iter().map(|c| dispatch(doc, c, None)));
                    chain.push(Request::CommitTx { doc });
                    chain
                }
            }
        }
    }
}

/// The requests of `job.add_part.<kind>`: the part goes to the product of the selection, else to
/// the only one; a job without a product gets one first, in the same step. `None` with several
/// products and none selected.
fn part_requests(
    doc: DocId,
    job: &Job,
    revision: u64,
    selection: &[SelectionItem],
    kind: PartKind,
    name: &str,
) -> Option<Vec<Request>> {
    let part = defaults::part(kind, PartId::from(uuid::Uuid::now_v7()), name);
    let chosen = selection.iter().find_map(|item| match item {
        SelectionItem::Product { id } => Some(*id),
        SelectionItem::Part { id } => job
            .products
            .iter()
            .find(|p| p.parts.iter().any(|part| part.id == *id))
            .map(|p| p.id),
        _ => None,
    });
    let chosen = chosen.or_else(|| {
        (job.products.len() == 1)
            .then(|| job.products.iter().next().map(|p| p.id))
            .flatten()
    });
    if let Some(product) = chosen {
        let command = Command::AddPart { product, part };
        return Some(vec![dispatch(doc, command, Some(revision))]);
    }
    if !job.products.is_empty() {
        return None;
    }
    // The new product is named after the job: only its name is read.
    let mut named = Job::new(JobId(uuid::Uuid::now_v7()));
    named.meta = job.meta.clone();
    let product = defaults::product(kind, ProductId::from(uuid::Uuid::now_v7()), &named);
    let label = Label::new("history-add-part").arg("name", &part.name);
    let add = Command::AddPart {
        product: product.id,
        part,
    };
    Some(step(
        doc,
        label,
        vec![Command::AddProduct { product }, add],
        revision,
    ))
}

/// The command line that writes the output of this job (`automation.copy_cli`).
fn cli_line(job: &str, dir: &str, windows: bool) -> String {
    let quoted = |path: &str| {
        if windows {
            // A backslash before the closing quote would escape it (`C:\`): double them.
            let trailing = path.len() - path.trim_end_matches('\\').len();
            format!("\"{path}{}\"", "\\".repeat(trailing))
        } else {
            let mut out = String::from("\"");
            for c in path.chars() {
                if matches!(c, '"' | '\\' | '$' | '`') {
                    out.push('\\');
                }
                out.push(c);
            }
            out.push('"');
            out
        }
    };
    format!("spork impose {} -o {}", quoted(job), quoted(dir))
}

/// The extension of the file of a data export.
fn extension(format: DataExport) -> &'static str {
    match format {
        DataExport::Jdf => "jdf",
        DataExport::Xjdf => "xjdf",
        DataExport::XjdfZip => "zip",
        DataExport::Ppf => "ppf",
        DataExport::CutCsv => "csv",
        DataExport::CutDxf => "dxf",
        DataExport::CutSvg => "svg",
        DataExport::CutPlan | DataExport::Report => "pdf",
        DataExport::ReportHtml => "html",
    }
}

/// `path` with `.extension` when the user typed a name without one.
fn with_default_extension(path: &Path, extension: &str) -> PathBuf {
    if path.extension().is_some() {
        return path.to_path_buf();
    }
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(extension);
    PathBuf::from(name)
}

impl Shell {
    /// The effects of the commands that this module runs.
    pub(super) fn command_op(&mut self, ctx: &Context, effect: Effect) {
        let Some(doc) = self.active else {
            if matches!(effect, Effect::ExportSchema) {
                self.pick_schema_file(ctx);
            }
            return;
        };
        match effect {
            Effect::Inspector { tab, section } => {
                let selection = self.selection_of(doc);
                inspector::reveal_over(ctx, doc, tab, Some(section), &selection);
                self.show_panel(ctx, PanelId::Inspector);
            }
            Effect::AddSources { pages, behind } => {
                self.pick_for(
                    ctx,
                    Purpose::AddSelected(doc),
                    Kind::Source,
                    "ui-file-dialog-sources",
                    None,
                );
                // Slots that show no page leave the files at the end of the part.
                let pages = self.pages_or_those_of_slots(doc, pages).unwrap_or_default();
                self.files.add_pick = Some((pages, behind));
            }
            Effect::ReplaceSource(source) => self.pick_for(
                ctx,
                Purpose::ReplaceSource(doc, source),
                Kind::Source,
                "ui-file-dialog-replace-source",
                None,
            ),
            Effect::CheckSources(doc) => {
                self.check_sources(doc);
                self.show_panel(ctx, PanelId::Sources);
            }
            Effect::Pages { op, pages } => {
                let Some(pages) = self.pages_or_those_of_slots(doc, pages) else {
                    return;
                };
                let layout = self.active_layout_of(doc);
                let name = self.texts.get(defaults::part_name_key(PartKind::Custom));
                let pick = self.texts.get("panel-inspector-part-add-pick");
                self.with_job(doc, move |state, job, revision| {
                    if op == PagesOp::AssignNew {
                        match new_part_requests(doc, job, revision, &pages, &name) {
                            Some(requests) => send_step(state, requests),
                            None => state.tell(pick),
                        }
                        return;
                    }
                    let requests = pages_requests(doc, job, revision, layout, op, &pages);
                    send_step(state, requests);
                });
            }
            Effect::AddPart(kind) => {
                let name = self.texts.get(defaults::part_name_key(kind));
                let selection = self.selection_of(doc);
                let pick = self.texts.get("panel-inspector-part-add-pick");
                self.with_job(doc, move |state, job, revision| {
                    match part_requests(doc, job, revision, &selection, kind, &name) {
                        Some(requests) => send_step(state, requests),
                        None => state.tell(pick),
                    }
                });
            }
            Effect::Sheet(op) => self.sheet_op(doc, op),
            Effect::ExportProof(proof) => self.pick_for(
                ctx,
                Purpose::Proof(doc, proof),
                Kind::SavePdf,
                "ui-file-dialog-proof",
                None,
            ),
            Effect::ExportData(format) => {
                let name = self.data_file_name(doc, format);
                self.pick_for(
                    ctx,
                    Purpose::ExportData(doc, format),
                    Kind::SaveData(extension(format)),
                    "ui-file-dialog-data-export",
                    Some(name),
                );
            }
            Effect::CopyCli(doc) => self.copy_cli(ctx, doc),
            Effect::ExportSchema => self.pick_schema_file(ctx),
            Effect::Gang(op) => {
                crate::panels::gang::request(ctx, doc, op);
                self.show_panel(ctx, PanelId::Gang);
            }
            Effect::CutPlan(op) => {
                crate::panels::cut_plan::request(ctx, doc, op);
                self.show_panel(ctx, PanelId::CutPlan);
            }
            Effect::Output(op) => self.output_op(ctx, doc, op),
            _ => {}
        }
    }

    fn output_op(&mut self, ctx: &Context, doc: DocId, op: OutputOp) {
        self.show_panel(ctx, PanelId::Output);
        match op {
            OutputOp::ChooseDir => self.pick_output_dir(ctx, doc),
            OutputOp::Reveal => match self.target_dir(doc) {
                Some(dir) => self.open_file(&dir, false),
                None => {
                    let text = self.texts.get("ui-reveal-no-dir");
                    self.toasts.push(ToastKind::Info, text, None);
                }
            },
            _ => crate::panels::output::request(ctx, doc, op),
        }
    }

    /// The target folder: the one chosen, else the folder of the job file.
    fn target_dir(&self, doc: DocId) -> Option<String> {
        if let Some(dir) = self.view_states.output_dir(Some(doc)) {
            return Some(dir.to_owned());
        }
        let path = self.connection.state().document(doc)?.path.as_deref()?;
        Path::new(path)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .filter(|p| !p.is_empty())
    }

    fn selection_of(&self, doc: DocId) -> Vec<SelectionItem> {
        self.connection
            .state()
            .view(doc)
            .map(|v| v.selection.clone())
            .unwrap_or_default()
    }

    /// For `pages.{scale,bleed,rotate}.*` with slots selected and no page: the view and the facts
    /// with the pages of those slots selected instead (`commands.md` 6). `None` for everything
    /// else, and when no page is known, so that the command stays refused.
    pub(super) fn slot_pages_as_selection(
        &self,
        id: &str,
        facts: &Facts,
    ) -> Option<(ViewState, Facts)> {
        let on_pages = ["pages.scale.", "pages.bleed.", "pages.rotate."];
        if !on_pages.iter().any(|prefix| id.starts_with(prefix)) {
            return None;
        }
        let doc = self.active?;
        let view = self.connection.state().view(doc)?;
        if view
            .selection
            .iter()
            .any(|item| matches!(item, SelectionItem::Page { .. }))
        {
            return None;
        }
        let pages = self.pages_or_those_of_slots(doc, Vec::new())?;
        if pages.is_empty() {
            return None;
        }
        let view = ViewState {
            selection: pages
                .into_iter()
                .map(|id| SelectionItem::Page { id })
                .collect(),
            ..view.clone()
        };
        let facts = Facts {
            selection: Selection::of(&view),
            ..facts.clone()
        };
        Some((view, facts))
    }

    /// `pages`, or without selected pages those of the selected slots (`commands.md` 6). Empty
    /// without slots. `None` when slots are selected and their pages are not known: they show
    /// none, or their sheet has not arrived.
    fn pages_or_those_of_slots(&self, doc: DocId, pages: Vec<PageId>) -> Option<Vec<PageId>> {
        if !pages.is_empty() {
            return Some(pages);
        }
        let store = self.connection.state().store_of(doc);
        let mut found = Vec::new();
        let mut slots = false;
        for item in self.selection_of(doc) {
            let SelectionItem::Slot {
                layout,
                sheet,
                slot,
            } = item
            else {
                continue;
            };
            slots = true;
            let entry = store?.get(&Slice::Sheet {
                layout,
                index: sheet,
            })?;
            let Some(SliceData::Sheet { sheet, .. }) = &entry.data else {
                return None;
            };
            let page = sheet
                .front
                .placements
                .iter()
                .chain(sheet.back.iter().flat_map(|back| back.placements.iter()))
                .find(|p| p.slot == slot)
                .and_then(|p| p.logical_page);
            if let Some(page) = page
                && !found.contains(&page)
            {
                found.push(page);
            }
        }
        (!slots || !found.is_empty()).then_some(found)
    }

    fn active_layout_of(&self, doc: DocId) -> Option<spork_model::LayoutId> {
        self.connection.state().view(doc)?.active_layout
    }

    fn pick_for(
        &mut self,
        ctx: &Context,
        purpose: Purpose,
        kind: Kind,
        title: &str,
        name: Option<String>,
    ) {
        if self.busy_with_files() {
            return;
        }
        let ask = Ask {
            purpose,
            kind,
            title: self.texts.get(title),
            dir: self.start_dir(self.active),
            name,
        };
        self.ask_dialog(ctx, ask);
    }

    /// Reads the job of `doc` and hands it to `then` with its revision.
    fn with_job(&mut self, doc: DocId, then: impl FnOnce(&mut State, &Job, u64) + Send + 'static) {
        self.connection.request(
            Request::GetSlice {
                doc,
                slice: Slice::Job,
            },
            move |state, result| match result {
                Ok(Response::Slice {
                    revision,
                    data: SliceData::Job { job },
                }) => then(state, &job, revision),
                Ok(_) => {}
                Err(error) => state.report(error),
            },
        );
    }

    /// The files the dialog of `file.add_sources` or `pages.add` gave.
    pub(super) fn add_selected_sources(&mut self, doc: DocId, files: Vec<String>) {
        let Some((pages, behind)) = self.files.add_pick.take() else {
            return;
        };
        self.with_job(doc, move |state, job, _| {
            let (part, at) = target_of_sources(job, &pages, behind);
            state.queued_tasks.push(TaskSpec::AddSources {
                doc,
                files,
                part,
                at,
                passwords: BTreeMap::new(),
                remember: Remember::Session,
            });
        });
    }

    /// The file the dialog of `file.replace_source` gave.
    pub(super) fn replace_source_with(&mut self, doc: DocId, source: SourceId, file: String) {
        self.connection.start_task(TaskSpec::ReplaceSource {
            doc,
            source,
            file,
            password: None,
            remember: Remember::Session,
        });
    }

    /// The file the dialog of `file.export_proof.*` gave.
    pub(super) fn export_proof_to(&mut self, doc: DocId, proof: Proof, path: &Path) {
        let file = with_default_extension(path, "pdf")
            .to_string_lossy()
            .into_owned();
        self.connection
            .start_task(TaskSpec::ExportProof { doc, proof, file });
    }

    /// The file the dialog of `file.export_data.*` gave.
    pub(super) fn export_data_to(&mut self, doc: DocId, format: DataExport, path: &Path) {
        let file = with_default_extension(path, extension(format))
            .to_string_lossy()
            .into_owned();
        self.connection.start_task(TaskSpec::ExportData {
            doc,
            formats: vec![format],
            dir: file,
        });
    }

    fn data_file_name(&self, doc: DocId, format: DataExport) -> String {
        let name = self
            .connection
            .state()
            .document(doc)
            .map_or_else(String::new, |d| d.name.clone());
        let stem = Path::new(&name)
            .file_stem()
            .map_or_else(|| "job".to_owned(), |s| s.to_string_lossy().into_owned());
        format!("{stem}.{}", extension(format))
    }

    /// `file.check_links`: the toast follows the answer.
    fn check_sources(&mut self, doc: DocId) {
        let lang = self.texts.lang();
        self.connection.request(
            Request::CheckSources { doc },
            move |state, result| match result {
                Ok(Response::SourcesChecked { sources, .. }) => {
                    let with = |status| sources.iter().filter(|s| s.status == status).count();
                    let missing = with(SourceStatus::Missing).to_string();
                    let changed = with(SourceStatus::Changed).to_string();
                    state.tell(Texts::new(lang).fmt(
                        "ui-sources-checked",
                        &[("missing", &missing), ("changed", &changed)],
                    ));
                }
                Ok(_) => {}
                Err(error) => state.report(error),
            },
        );
    }

    fn sheet_op(&mut self, doc: DocId, op: SheetOp) {
        let Some(layout) = self.active_layout_of(doc) else {
            return;
        };
        if let SheetOp::Format(id) = op {
            let reference = AssetRef::new(AssetKind::SheetFormat, id);
            self.connection
                .request(
                    Request::GetAsset { reference },
                    move |state, result| match result {
                        Ok(Response::Asset { asset, .. }) => {
                            let Asset::SheetFormat(format) = *asset else {
                                return;
                            };
                            let value = serde_json::json!({ "kind": "fixed", "size": format.size });
                            let command = set_layout_property(layout, "/sheet/sheet_size", value);
                            state.follow_with(dispatch(doc, command, None));
                        }
                        Ok(_) => {}
                        Err(error) => state.report(error),
                    },
                );
            return;
        }
        self.with_job(doc, move |state, job, revision| {
            let Some(found) = job.layouts.iter().find(|l| l.id == layout) else {
                return;
            };
            let (pointer, value) = if op == SheetOp::Orientation {
                let next = match found.sheet.orientation {
                    spork_model::common::Orientation::Portrait => {
                        spork_model::common::Orientation::Landscape
                    }
                    spork_model::common::Orientation::Landscape => {
                        spork_model::common::Orientation::Portrait
                    }
                };
                ("/sheet/orientation", serde_json::to_value(next))
            } else {
                // A sheet that follows the layout already keeps its margins.
                if matches!(
                    found.sheet.sheet_size,
                    spork_model::layout::SheetSizeSpec::FromLayout { .. }
                ) {
                    return;
                }
                (
                    "/sheet/sheet_size",
                    serde_json::to_value(spork_model::layout::SheetSizeSpec::default()),
                )
            };
            if let Ok(value) = value {
                let command = set_layout_property(layout, pointer, value);
                state.follow_with(dispatch(doc, command, Some(revision)));
            }
        });
    }

    fn copy_cli(&mut self, ctx: &Context, doc: DocId) {
        let path = self
            .connection
            .state()
            .document(doc)
            .and_then(|d| d.path.clone());
        let (Some(path), Some(dir)) = (path, self.target_dir(doc)) else {
            return;
        };
        ctx.copy_text(cli_line(&path, &dir, cfg!(windows)));
        let text = self.texts.get("ui-cli-copied");
        self.toasts.push(ToastKind::Success, text, None);
    }

    fn pick_schema_file(&mut self, ctx: &Context) {
        self.pick_for(
            ctx,
            Purpose::JobSchema,
            Kind::SaveData("json"),
            "ui-file-dialog-schema",
            Some("job.schema.json".to_owned()),
        );
    }

    /// Writes the built-in schema of a job, the same text as `spork schema job`.
    pub(super) fn write_job_schema(&mut self, path: &Path) {
        let path = with_default_extension(path, "json");
        let schema = spork_model::schema::SchemaKind::Job.text();
        let text = format!("{}\n", schema.trim_end_matches('\n'));
        let file = path.display().to_string();
        match std::fs::write(&path, text) {
            Ok(()) => {
                let text = self.texts.fmt("ui-schema-written", &[("file", &file)]);
                self.toasts.push(ToastKind::Success, text, None);
            }
            Err(error) => {
                let text = self
                    .texts
                    .fmt("ui-schema-failed", &[("error", &error.to_string())]);
                self.toasts.push(ToastKind::Error, text, None);
            }
        }
    }
}

/// Sends the requests of a step: one alone, a transaction as a chain.
fn send_step(state: &mut State, mut requests: Vec<Request>) {
    match requests.len() {
        0 => {}
        1 => state.follow_with(requests.remove(0)),
        _ => state.chain_with(requests),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_quotes_the_paths_for_the_system() {
        assert_eq!(
            cli_line("/a b/$x.spork", "/out", false),
            r#"spork impose "/a b/\$x.spork" -o "/out""#
        );
        assert_eq!(
            cli_line(r"C:\a b\x.spork", r"C:\out", true),
            r#"spork impose "C:\a b\x.spork" -o "C:\out""#
        );
    }

    #[test]
    fn a_folder_that_ends_in_a_backslash_keeps_its_closing_quote() {
        assert_eq!(
            cli_line(r"C:\x.spork", "C:\\", true),
            r#"spork impose "C:\x.spork" -o "C:\\""#
        );
        assert_eq!(
            cli_line("/x.spork", "/", false),
            r#"spork impose "/x.spork" -o "/""#
        );
    }

    #[test]
    fn a_name_without_extension_gets_the_one_of_the_export() {
        assert_eq!(
            with_default_extension(Path::new("/o/job"), "jdf"),
            PathBuf::from("/o/job.jdf")
        );
        assert_eq!(
            with_default_extension(Path::new("/o/job.xml"), "jdf"),
            PathBuf::from("/o/job.xml")
        );
    }
}
