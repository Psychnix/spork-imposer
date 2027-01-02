// SPDX-License-Identifier: GPL-3.0-or-later

//! What the commands of the registry need the state of the app for (`docs/specs/ui/commands.md`
//! 3 to 11): the dialogs that lead to a task or a file, and the edits that have to read the job
//! first. The job is read from the session, not from what the panels happen to show, and an edit
//! made from it names the revision it was read at.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use egui::Context;
use spork_geom::Quadrant;
use spork_geom::Side;
use spork_model::job::{Job, LogicalPage, PageKind, PartKind};
use spork_model::{
    Asset, AssetKind, AssetRef, EntityPath, JobId, PageId, PartId, ProductId, PropertyPath,
    SourceId,
};
use spork_session::defaults;
use spork_session::{
    Command, DataExport, DocId, Label, Proof, Remember, Request, Response, SelectMode,
    SelectionItem, SheetSummary, Slice, SliceData, TaskSpec, ViewChange,
};

use super::Shell;

mod align;
mod auto_rotate;
use crate::commands::dispatch::{self, Effect, PagesOp, SheetOp};
use crate::panels::PanelId;
use crate::panels::frame;
use crate::panels::inspector::{
    self,
    model::{self, Input, Objects},
};
use crate::panels::output::OutputOp;
use crate::session::State;
use crate::shell::files::{Ask, Kind, Purpose};
use crate::shell::toasts::Kind as ToastKind;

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
pub(super) fn step(
    doc: DocId,
    label: Label,
    commands: Vec<Command>,
    revision: u64,
) -> Vec<Request> {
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
pub(super) fn part_holding(job: &Job, page: PageId) -> Option<PartId> {
    job.products
        .iter()
        .flat_map(|p| p.parts.iter())
        .find(|part| part.pages.iter().any(|p| *p == page))
        .map(|part| part.id)
}

pub(super) fn part_pages(job: &Job, part: PartId) -> Vec<PageId> {
    job.products
        .iter()
        .flat_map(|p| p.parts.iter())
        .find(|p| p.id == part)
        .map(|p| p.pages.iter().copied().collect())
        .unwrap_or_default()
}

/// The part of the active layout, else the first part of the job.
fn layout_part(job: &Job, layout: Option<spork_model::LayoutId>) -> Option<PartId> {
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

/// What the commands find their product and part from: the selection, with the pages of
/// selected slots, and the shown sheet, as the inspector does (`inspector::model::resolve`).
struct Chosen {
    selection: Vec<SelectionItem>,
    layout: Option<spork_model::LayoutId>,
    sheet: u32,
    side: Side,
    sheets: Vec<SheetSummary>,
}

impl Chosen {
    /// Whether something selected leads to a product (a source or a mark does not).
    fn names_an_object(&self) -> bool {
        self.selection.iter().any(|item| {
            !matches!(
                item,
                SelectionItem::Source { .. } | SelectionItem::Mark { .. }
            )
        })
    }

    fn objects(&self, job: &Job) -> Objects {
        let products: Vec<_> = job.products.iter().cloned().collect();
        model::resolve(&Input {
            selection: &self.selection,
            active_layout: self.layout,
            active_sheet: self.sheet,
            active_side: self.side,
            products: &products,
            sheets: &self.sheets,
        })
    }

    /// The "active part": that of the selected parts or pages, else of the shown sheet, within
    /// the selected product if there is one; else that of the shown layout.
    fn part(&self, job: &Job) -> Option<PartId> {
        let found = self.objects(job).parts.first().copied();
        let product = self.selection.iter().find_map(|item| match item {
            SelectionItem::Product { id } => job.products.iter().find(|p| p.id == *id),
            _ => None,
        });
        let narrowed = self.selection.iter().any(|item| {
            matches!(
                item,
                SelectionItem::Part { .. } | SelectionItem::Page { .. }
            )
        });
        match product {
            Some(product) if !narrowed => found
                .filter(|id| product.parts.iter().any(|p| p.id == *id))
                .or_else(|| product.parts.iter().map(|p| p.id).next()),
            _ => found.or_else(|| layout_part(job, self.layout)),
        }
    }

    /// The product of the selection as the inspector shows it, else the only one.
    fn product(&self, job: &Job) -> Option<ProductId> {
        if self.names_an_object() {
            self.objects(job).product
        } else {
            (job.products.len() == 1)
                .then(|| job.products.iter().next().map(|p| p.id))
                .flatten()
        }
    }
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
/// with `behind` right behind the last selected page (`pages.add`): in its part, and in the
/// pool, which is the only order of a page of no part.
fn target_of_sources(
    job: &Job,
    pages: &[PageId],
    behind: bool,
) -> (Option<PartId>, Option<u32>, Option<PageId>) {
    let last = last_of(job, pages);
    let part = last
        .and_then(|page| part_holding(job, page))
        .or_else(|| layout_part(job, None));
    let at = last
        .filter(|_| behind)
        .zip(part)
        .and_then(|(page, part)| part_pages(job, part).iter().position(|p| *p == page))
        .and_then(|at| u32::try_from(at + 1).ok());
    (part, at, last.filter(|_| behind))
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
    chosen: &Chosen,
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
    let product = chosen.product(job);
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

/// The moves that reverse the selected pages of no part among the places they hold in the pool
/// (their only order); the other pages stay where they are.
fn reverse_loose(job: &Job, selected: &[PageId]) -> Vec<Command> {
    let mut pool: Vec<PageId> = job.pages.iter().map(|p| p.id).collect();
    let places: Vec<usize> = (0..pool.len())
        .filter(|&i| selected.contains(&pool[i]) && part_holding(job, pool[i]).is_none())
        .collect();
    let (Some(&first), Some(&last)) = (places.first(), places.last()) else {
        return Vec::new();
    };
    let mut wanted = pool.clone();
    for (&at, &from) in places.iter().zip(places.iter().rev()) {
        wanted[at] = pool[from];
    }
    // One page after the other to its place, from the front: `move_pages` takes single pages.
    let mut moves = Vec::new();
    for at in first..=last {
        if pool[at] == wanted[at] {
            continue;
        }
        let page = wanted[at];
        pool.retain(|p| *p != page);
        pool.insert(at, page);
        moves.push(Command::MovePages {
            pages: vec![page],
            to: u32::try_from(at).unwrap_or(u32::MAX),
        });
    }
    moves
}

/// One command is one command, several are one step, as for the scale of pages.
fn one_or_step(doc: DocId, mut commands: Vec<Command>, revision: u64) -> Vec<Request> {
    match commands.len() {
        0 => Vec::new(),
        1 => vec![dispatch(doc, commands.remove(0), Some(revision))],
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

/// The requests of a command of `pages.*` on the job at `revision`.
fn pages_requests(
    doc: DocId,
    job: &Job,
    revision: u64,
    chosen: &Chosen,
    op: PagesOp,
    selected: &[PageId],
) -> Vec<Request> {
    match op {
        PagesOp::InsertBlank => {
            let last = last_of(job, selected);
            let held = last.and_then(|page| part_holding(job, page));
            let part = match last {
                Some(_) => held,
                None => chosen.part(job),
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
            let id = page.id;
            let add = Command::AddPages {
                pages: vec![page],
                part,
                at,
            };
            // `add_pages` puts `at` into the part only; the pool, which the pages panel shows
            // without grouping and which is all a page of no part has, gets its new page at
            // the end. So it moves behind the selected one, as a copy does.
            let behind = last.and_then(|last| {
                let at = job.pages.iter().position(|p| p.id == last)?;
                (at + 1 < job.pages.len()).then(|| u32::try_from(at + 1).unwrap_or(u32::MAX))
            });
            match behind {
                Some(to) => {
                    let to = Command::MovePages {
                        pages: vec![id],
                        to,
                    };
                    let label = Label::new("history-add-pages").arg("count", 1);
                    step(doc, label, vec![add, to], revision)
                }
                None => vec![dispatch(doc, add, Some(revision))],
            }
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
            let active = chosen.part(job);
            let mut commands: Vec<Command> = job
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
            commands.extend(reverse_loose(job, selected));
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
            one_or_step(doc, commands, revision)
        }
    }
}

/// The requests of `job.add_part.<kind>`: the part goes to the product of the selection (a
/// product, part, page, slot or layout, as the inspector finds it), else to the only one; a job
/// without a product gets one first, in the same step. `None` with several products and none
/// chosen.
fn part_requests(
    doc: DocId,
    job: &Job,
    revision: u64,
    chosen: &Chosen,
    kind: PartKind,
    name: &str,
) -> Option<Vec<Request>> {
    let part = defaults::part(kind, PartId::from(uuid::Uuid::now_v7()), name);
    if let Some(product) = chosen.product(job) {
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

/// Who writes the output and in which language, as the export of the session passes it to the
/// program (`spork_session::ProcessWorkers`): the same values give the same bytes (plan 8.2).
struct Writer<'a> {
    user: &'a str,
    host: &'a str,
    lang: Option<&'a str>,
}

/// The command line that writes the output of this job (`automation.copy_cli`). With
/// `SOURCE_DATE_EPOCH` set to the time of an export of the app, it writes the same bytes
/// (`crates/spork-cli/tests/gui_cli.rs`).
fn cli_line(job: &str, dir: &str, writer: &Writer<'_>, windows: bool) -> String {
    let quoted = |text: &str| crate::automation::cli::quote(text, windows);
    let mut line = format!("spork impose {} -o {}", quoted(job), quoted(dir));
    if let Some(lang) = writer.lang {
        line.push_str(&format!(" --lang {lang}"));
    }
    if !writer.user.is_empty() {
        line.push_str(&format!(" --user {}", quoted(writer.user)));
    }
    if !writer.host.is_empty() {
        line.push_str(&format!(" --host {}", quoted(writer.host)));
    }
    line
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

/// Whether an export can give more than one file, by what `spork export-data` makes of it
/// (`crates/spork-cli/src/exports.rs`): CIP3 writes one PPF per sheet (`ppf::files`) and the SVG
/// cut data one file per sheet side (`cut::svg`); every other export is one file. The program
/// takes `-o` as the file only when exactly one file results, else as a folder, so these two
/// ask for a folder.
fn several_files(format: DataExport) -> bool {
    matches!(format, DataExport::Ppf | DataExport::CutSvg)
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
                // The tab of a page needs a selected page: from a slot (`pages.edit_boxes`)
                // the selection goes to the page in it.
                if tab == model::Tab::Page {
                    self.select_pages_of_slots(doc, &selection);
                }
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
            Effect::ReplaceSource(source) => self.pick_replacement(ctx, doc, source),
            Effect::CheckSources(doc) => {
                self.send_check(doc, true);
                self.show_panel(ctx, PanelId::Sources);
            }
            Effect::Pages { op, pages } => {
                let Some(pages) = self.pages_or_those_of_slots(doc, pages) else {
                    return;
                };
                let chosen = self.chosen(doc);
                let name = self.texts.get(defaults::part_name_key(PartKind::Custom));
                let pick = self.texts.get("panel-inspector-part-add-pick");
                self.with_job(doc, move |state, job, revision| {
                    if op == PagesOp::AssignNew {
                        match new_part_requests(doc, job, revision, &chosen, &pages, &name) {
                            Some(requests) => send_step(state, requests),
                            None => state.tell(pick),
                        }
                        return;
                    }
                    let requests = pages_requests(doc, job, revision, &chosen, op, &pages);
                    send_step(state, requests);
                });
            }
            Effect::AddPart(kind) => {
                let name = self.texts.get(defaults::part_name_key(kind));
                let chosen = self.chosen(doc);
                let pick = self.texts.get("panel-inspector-part-add-pick");
                self.with_job(doc, move |state, job, revision| {
                    match part_requests(doc, job, revision, &chosen, kind, &name) {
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
            Effect::ExportData(format) if several_files(format) => self.pick_for(
                ctx,
                Purpose::ExportData(doc, format),
                Kind::Folder,
                "ui-file-dialog-export-folder",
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
            Effect::RotateAuto { pages } => {
                let Some(pages) = self.pages_or_those_of_slots(doc, pages) else {
                    return;
                };
                self.with_job(doc, move |state, job, revision| {
                    auto_rotate::start(state, doc, job.clone(), revision, &pages);
                });
            }
            Effect::SplitSpreads { pages } => {
                let Some(pages) = self.pages_or_those_of_slots(doc, pages) else {
                    return;
                };
                self.open_split(ctx, doc, pages);
            }
            Effect::Align(op) => self.align_slots(doc, op),
            _ => {}
        }
    }

    fn select_pages_of_slots(&mut self, doc: DocId, selection: &[SelectionItem]) {
        if selection
            .iter()
            .any(|item| matches!(item, SelectionItem::Page { .. }))
        {
            return;
        }
        let pages = self
            .pages_or_those_of_slots(doc, Vec::new())
            .unwrap_or_default();
        if !pages.is_empty() {
            self.connection.send(Request::UpdateView {
                doc,
                change: ViewChange::Select {
                    items: pages
                        .into_iter()
                        .map(|id| SelectionItem::Page { id })
                        .collect(),
                    mode: SelectMode::Replace,
                },
            });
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

    fn chosen(&self, doc: DocId) -> Chosen {
        let state = self.connection.state();
        let view = state.view(doc).cloned().unwrap_or_default();
        let mut selection = view.selection;
        let of_slots = self.pages_or_those_of_slots(doc, Vec::new());
        selection.extend(
            of_slots
                .into_iter()
                .flatten()
                .map(|id| SelectionItem::Page { id }),
        );
        Chosen {
            selection,
            layout: view.active_layout,
            sheet: view.active_sheet,
            side: view.active_side,
            sheets: state
                .store_of(doc)
                .and_then(frame::sheets_of)
                .map(<[SheetSummary]>::to_vec)
                .unwrap_or_default(),
        }
    }

    fn selection_of(&self, doc: DocId) -> Vec<SelectionItem> {
        self.connection
            .state()
            .view(doc)
            .map(|v| v.selection.clone())
            .unwrap_or_default()
    }

    /// `pages`, or those of the selected slots, see [`dispatch::pages_or_those_of_slots`].
    fn pages_or_those_of_slots(&self, doc: DocId, pages: Vec<PageId>) -> Option<Vec<PageId>> {
        dispatch::pages_or_those_of_slots(self.connection.state(), doc, pages)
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
    pub(super) fn with_job(
        &mut self,
        doc: DocId,
        then: impl FnOnce(&mut State, &Job, u64) + Send + 'static,
    ) {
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
            let (part, at, after) = target_of_sources(job, &pages, behind);
            state.queued_tasks.push(TaskSpec::AddSources {
                doc,
                files,
                part,
                at,
                after,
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

    /// The file or folder the dialog of `file.export_data.*` gave.
    pub(super) fn export_data_to(&mut self, doc: DocId, format: DataExport, path: &Path) {
        let target = if several_files(format) {
            path.to_path_buf()
        } else {
            with_default_extension(path, extension(format))
        };
        self.connection.start_task(TaskSpec::ExportData {
            doc,
            formats: vec![format],
            dir: target.to_string_lossy().into_owned(),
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
        // The identity and the language the session gives its exports (`shell::connect`).
        let (user, host) = (crate::platform::user_name(), crate::platform::host_name());
        let lang = self
            .connection
            .state()
            .settings
            .language
            .map(|language| match language {
                spork_session::Language::De => "de",
                spork_session::Language::En => "en",
            });
        let writer = Writer {
            user: &user,
            host: &host,
            lang,
        };
        ctx.copy_text(cli_line(&path, &dir, &writer, cfg!(windows)));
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
        let nobody = Writer {
            user: "",
            host: "",
            lang: None,
        };
        assert_eq!(
            cli_line("/a b/$x.spork", "/out", &nobody, false),
            r#"spork impose "/a b/\$x.spork" -o "/out""#
        );
        assert_eq!(
            cli_line(r"C:\a b\x.spork", r"C:\out", &nobody, true),
            r#"spork impose "C:\a b\x.spork" -o "C:\out""#
        );
    }

    #[test]
    fn the_command_line_carries_user_host_and_language_of_the_export() {
        let writer = Writer {
            user: "Setzerei",
            host: "vorstufe 1",
            lang: Some("de"),
        };
        assert_eq!(
            cli_line("/j.spork", "/out", &writer, false),
            r#"spork impose "/j.spork" -o "/out" --lang de --user "Setzerei" --host "vorstufe 1""#
        );
    }

    #[test]
    fn a_folder_that_ends_in_a_backslash_keeps_its_closing_quote() {
        assert_eq!(
            cli_line(
                r"C:\x.spork",
                "C:\\",
                &Writer {
                    user: "",
                    host: "",
                    lang: None
                },
                true
            ),
            r#"spork impose "C:\x.spork" -o "C:\\""#
        );
        assert_eq!(
            cli_line(
                "/x.spork",
                "/",
                &Writer {
                    user: "",
                    host: "",
                    lang: None
                },
                false
            ),
            r#"spork impose "/x.spork" -o "/""#
        );
    }

    /// A job without products: every page is one of no part.
    fn loose(pages: u128) -> Job {
        let mut job = Job::new(JobId(uuid::Uuid::from_u128(1)));
        for n in 0..pages {
            job.pages.push_back(LogicalPage {
                id: PageId(uuid::Uuid::from_u128(n)),
                kind: PageKind::Blank,
                label: None,
                adjust: Default::default(),
            });
        }
        job
    }

    #[test]
    fn pages_of_no_part_are_reversed_in_their_places_of_the_pool() {
        for (selected, expected) in [
            (vec![0, 2, 4], vec![4, 1, 2, 3, 0]),
            (vec![1, 4], vec![0, 4, 2, 3, 1]),
            (vec![0, 1, 2, 3, 4], vec![4, 3, 2, 1, 0]),
            (vec![3], vec![0, 1, 2, 3, 4]),
        ] {
            let mut job = loose(5);
            let ids: Vec<PageId> = selected
                .iter()
                .map(|&n| PageId(uuid::Uuid::from_u128(n)))
                .collect();
            for command in reverse_loose(&job.clone(), &ids) {
                command.apply(&mut job).expect("applies");
            }
            let order: Vec<u128> = job.pages.iter().map(|p| p.id.0.as_u128()).collect();
            assert_eq!(order, expected, "{selected:?}");
        }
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
