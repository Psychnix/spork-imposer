// SPDX-License-Identifier: GPL-3.0-or-later

//! What the Pages panel shows, made from the slices (spec `ui/panels-core.md` 3.2 and 3.3):
//! the pool and the parts, the groups with their pages in the order of the display, the facts a
//! tile shows (check state, badges) and the commands a reordering turns into (spec 3.5).

use std::collections::{HashMap, HashSet};

use spork_model::common::SourceId;
use spork_model::job::{BleedChoice, PageKind, ScaleMode};
use spork_model::{Issue, LogicalPage, PageId, PartId, Severity, SourceDoc};
use spork_session::{Command, Slice, SliceData};

use crate::canvas::pages::Pages;
use crate::canvas::scenes;
use crate::panels::sources::model::Findings;
use crate::session::SliceStore;

/// How the panel orders the pages (spec 3.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Grouping {
    /// The order of the pool.
    None,
    /// A section for each part, in the order of its pages, and the rest at the end.
    #[default]
    Part,
    /// A section for each source file.
    Source,
    /// A section for each trimmed size.
    Format,
}

/// The size of the trimmed page, in tenths of a point: two pages of one format are the same
/// within a tenth.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Format(pub i64, pub i64);

impl Format {
    /// The size in points.
    #[must_use]
    pub fn pt(self) -> (f64, f64) {
        (self.0 as f64 / 10.0, self.1 as f64 / 10.0)
    }
}

/// Which pages the panel shows (spec 3.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    /// All.
    #[default]
    All,
    /// Pages no layout places (`I_PAGE_UNUSED`).
    Unused,
    /// Pages with a finding.
    Findings,
    /// Pages of one source.
    Source(SourceId),
    /// Pages of one format.
    Format(Format),
}

/// What a group is called.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Title {
    /// A single group without a header.
    Plain,
    /// A part of the job.
    Part(PartId),
    /// The pages that no part holds.
    NoPart,
    /// A source file.
    Source(SourceId),
    /// Blank pages and placeholders: they belong to no file.
    NoFile,
    /// A trimmed size.
    Format(Format),
    /// Pages whose size is not known yet (no analysis).
    NoFormat,
}

/// A page in a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    /// The page, when it is known: always for a part, for the pool as far as it is loaded.
    pub id: Option<PageId>,
    /// Position in the pool, when the page is loaded.
    pub index: Option<usize>,
    /// The number in the reference range, from 1.
    pub number: u32,
}

/// A section of the panel.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// Its name.
    pub title: Title,
    /// The pages that pass the filter, in the order of the display.
    pub items: Vec<Item>,
    /// How many pages the group holds before the filter.
    pub size: usize,
}

/// A part with the ids of its pages.
#[derive(Clone, Debug, PartialEq)]
pub struct PartPages {
    /// The part.
    pub id: PartId,
    /// Its name.
    pub name: String,
    /// The pages in reading order.
    pub pages: Vec<PageId>,
}

/// What the slices say, the way the panel needs it.
pub struct Model<'a> {
    /// The number of pages in the pool.
    pub total: usize,
    /// The pages of the pool by position; `None` where the slice is not there yet.
    pub pool: Vec<Option<&'a LogicalPage>>,
    /// The parts of all products.
    pub parts: Vec<PartPages>,
    /// The files.
    pub pages: Pages<'a>,
    /// The sources, in the order of the job.
    pub sources: &'a [SourceDoc],
    findings: HashMap<PageId, Findings>,
    top: HashMap<PageId, &'a Issue>,
    unused: HashSet<PageId>,
    position: HashMap<PageId, usize>,
    /// Whether the pools (all slices of it) are loaded.
    pub complete: bool,
}

impl std::fmt::Debug for Model<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Model")
            .field("total", &self.total)
            .field("parts", &self.parts.len())
            .field("complete", &self.complete)
            .finish()
    }
}

impl<'a> Model<'a> {
    /// The model of the store. `None` while the pool is not there at all.
    #[must_use]
    pub fn of(store: &'a SliceStore) -> Option<Self> {
        let slices = crate::panels::sources::model::slices(store);
        let total = pool_total(store)?;
        let mut pool: Vec<Option<&LogicalPage>> = vec![None; total];
        let mut loaded = 0;
        for (slice, entry) in chunks(store, total) {
            if let (Slice::Pages { .. }, Some(SliceData::Pages { start, pages, .. })) =
                (&slice, entry.data.as_ref())
            {
                for (offset, page) in pages.iter().enumerate() {
                    if let Some(place) = pool.get_mut(*start as usize + offset) {
                        *place = Some(page);
                        loaded += 1;
                    }
                }
            }
        }
        let products = match store.get(&Slice::Products).and_then(|e| e.data.as_ref()) {
            Some(SliceData::Products { products }) => Some(products.as_slice()),
            _ => None,
        };
        let parts = match products {
            Some(products) => products
                .iter()
                .flat_map(|product| product.parts.iter())
                .map(|part| PartPages {
                    id: part.id,
                    name: part.name.clone(),
                    pages: part.pages.iter().copied().collect(),
                })
                .collect(),
            _ => Vec::new(),
        };
        let sources = match store.get(&Slice::Sources).and_then(|e| e.data.as_ref()) {
            Some(SliceData::Sources { sources }) => sources.as_slice(),
            _ => &[],
        };
        let mut findings: HashMap<PageId, Findings> = HashMap::new();
        let mut top: HashMap<PageId, &Issue> = HashMap::new();
        // A page no part takes is unused, as validation says (`I_PAGE_UNUSED`), but read from
        // the parts: the finding can be switched off and must not take the filter with it.
        let owned: HashSet<PageId> = parts.iter().flat_map(|p| p.pages.iter().copied()).collect();
        let unused: HashSet<PageId> = if products.is_some_and(|p| !p.is_empty()) {
            pool.iter()
                .flatten()
                .map(|page| page.id)
                .filter(|id| !owned.contains(id))
                .collect()
        } else {
            HashSet::new()
        };
        if let Some(SliceData::Issues { issues, .. }) =
            store.get(&Slice::Issues).and_then(|e| e.data.as_ref())
        {
            for issue in issues {
                let Some(id) = &crate::panels::frame::page_of_issue(&issue.location) else {
                    continue;
                };
                // The finding a tile names is the most serious one, the first of its kind.
                if top
                    .get(id)
                    .is_none_or(|seen| seen.severity < issue.severity)
                {
                    top.insert(*id, issue);
                }
                let entry = findings.entry(*id).or_default();
                match issue.severity {
                    Severity::Error => entry.errors += 1,
                    Severity::Warning => entry.warnings += 1,
                    Severity::Info => entry.infos += 1,
                }
            }
        }
        let position = pool
            .iter()
            .enumerate()
            .filter_map(|(index, page)| page.map(|p| (p.id, index)))
            .collect();
        Some(Self {
            total,
            pool,
            parts,
            pages: Pages::of(store, &slices),
            sources,
            findings,
            top,
            unused,
            position,
            complete: loaded == total,
        })
    }

    /// A page of the pool by id, as far as it is loaded.
    #[must_use]
    pub fn page(&self, id: PageId) -> Option<&'a LogicalPage> {
        self.position.get(&id).and_then(|i| self.pool[*i])
    }

    /// The position of a page in the pool.
    #[must_use]
    pub fn index_of(&self, id: PageId) -> Option<usize> {
        self.position.get(&id).copied()
    }

    /// The part a page belongs to.
    #[must_use]
    pub fn part_of(&self, id: PageId) -> Option<&PartPages> {
        self.parts.iter().find(|part| part.pages.contains(&id))
    }

    /// What the check found on a page.
    #[must_use]
    pub fn findings(&self, id: PageId) -> Findings {
        self.findings.get(&id).copied().unwrap_or_default()
    }

    /// The most serious finding on a page.
    #[must_use]
    pub fn top_issue(&self, id: PageId) -> Option<&'a Issue> {
        self.top.get(&id).copied()
    }

    /// No layout places the page.
    #[must_use]
    pub fn is_unused(&self, id: PageId) -> bool {
        self.unused.contains(&id)
    }

    /// The trimmed size of a page as it is placed (the chosen trim box, the half of a split spread and
    /// the page's own turn applied); `None` for a blank page and while there is no analysis.
    #[must_use]
    pub fn format_of(&self, page: &LogicalPage) -> Option<Format> {
        match &page.kind {
            PageKind::Content { source, page_index } => {
                let meta = self.pages.page_meta(spork_model::imposed::SourcePage {
                    source: *source,
                    page_index: *page_index,
                })?;
                // The size the page has as it is placed: the box chosen as the trim, the half of
                // a spread, and the quarter turn, the way the engine frames it.
                let trim = spork_engine::page::PageFrame::of_source(&meta.boxes, &page.adjust).trim;
                Some(Format(
                    (trim.width() * 10.0).round() as i64,
                    (trim.height() * 10.0).round() as i64,
                ))
            }
            PageKind::Placeholder { size } => Some(Format(
                (size.w.to_pt() * 10.0).round() as i64,
                (size.h.to_pt() * 10.0).round() as i64,
            )),
            PageKind::Blank => None,
        }
    }

    /// The source a page comes from.
    #[must_use]
    pub fn source_of(page: &LogicalPage) -> Option<SourceId> {
        match &page.kind {
            PageKind::Content { source, .. } => Some(*source),
            _ => None,
        }
    }

    /// The badges of a page, in the order they are shown.
    #[must_use]
    pub fn badges(&self, page: &LogicalPage) -> Vec<Badge> {
        let adjust = &page.adjust;
        let mut badges = Vec::new();
        match &page.kind {
            PageKind::Blank => badges.push(Badge::Blank),
            PageKind::Placeholder { .. } => badges.push(Badge::Placeholder),
            PageKind::Content { source, page_index } => {
                if matches!(adjust.bleed_source, BleedChoice::None) {
                    badges.push(Badge::NoBleed);
                } else if matches!(adjust.bleed_source, BleedChoice::FromBleedBox)
                    && let Some(meta) = self.pages.page_meta(spork_model::imposed::SourcePage {
                        source: *source,
                        page_index: *page_index,
                    })
                    && meta.boxes.bleed.is_none()
                {
                    badges.push(Badge::NoBleed);
                }
            }
        }
        if matches!(adjust.bleed_source, BleedChoice::Generate { .. }) {
            badges.push(Badge::BleedGenerated);
        }
        if adjust.rotate != spork_geom::Quadrant::R0 {
            badges.push(Badge::Rotated);
        }
        if adjust.mirror {
            badges.push(Badge::Mirrored);
        }
        if !matches!(adjust.scale, ScaleMode::None) {
            badges.push(Badge::Scaled);
        }
        if adjust.spread_half.is_some() {
            badges.push(Badge::SpreadHalf);
        }
        if let Some(copies) = adjust.copies {
            badges.push(Badge::Copies(copies));
        }
        if adjust.skip_output {
            badges.push(Badge::NotOutput);
        }
        if self.is_unused(page.id) {
            badges.push(Badge::Unused);
        }
        badges
    }

    /// The pages of the part that holds `focus`, else of the first part: the numbers of a range
    /// expression count in it (spec 3.4).
    #[must_use]
    pub fn reference_part(&self, focus: Option<PageId>) -> Option<&PartPages> {
        focus
            .and_then(|id| self.part_of(id))
            .or_else(|| self.parts.first())
    }

    /// The groups of the display for `grouping`, with the pages that pass `filter`.
    #[must_use]
    pub fn groups(&self, grouping: Grouping, filter: Filter) -> Vec<Group> {
        let passes = |item: &Item| -> bool {
            let Some(id) = item.id else {
                return matches!(filter, Filter::All);
            };
            let page = self.page(id);
            match filter {
                Filter::All => true,
                Filter::Unused => self.is_unused(id),
                Filter::Findings => self.findings(id).total() > 0,
                Filter::Source(source) => page.and_then(Self::source_of) == Some(source),
                Filter::Format(format) => page.and_then(|p| self.format_of(p)) == Some(format),
            }
        };
        let finish = |title: Title, items: Vec<Item>| {
            let size = items.len();
            Group {
                title,
                items: items.into_iter().filter(|item| passes(item)).collect(),
                size,
            }
        };
        let pool_item = |index: usize| Item {
            id: self.pool[index].map(|p| p.id),
            index: Some(index),
            number: u32::try_from(index + 1).unwrap_or(u32::MAX),
        };
        match grouping {
            Grouping::None => vec![finish(
                Title::Plain,
                (0..self.total).map(pool_item).collect(),
            )],
            Grouping::Part => {
                let mut held: HashSet<PageId> = HashSet::new();
                let mut groups: Vec<Group> = self
                    .parts
                    .iter()
                    .map(|part| {
                        let items = part
                            .pages
                            .iter()
                            .enumerate()
                            .map(|(i, id)| {
                                held.insert(*id);
                                Item {
                                    id: Some(*id),
                                    index: self.index_of(*id),
                                    number: u32::try_from(i + 1).unwrap_or(u32::MAX),
                                }
                            })
                            .collect();
                        finish(Title::Part(part.id), items)
                    })
                    .collect();
                let rest: Vec<Item> = (0..self.total)
                    .filter(|&i| self.pool[i].is_some_and(|p| !held.contains(&p.id)))
                    .enumerate()
                    .map(|(n, i)| Item {
                        number: u32::try_from(n + 1).unwrap_or(u32::MAX),
                        ..pool_item(i)
                    })
                    .collect();
                if !rest.is_empty() {
                    groups.push(finish(Title::NoPart, rest));
                }
                groups
            }
            Grouping::Source => {
                let mut by_source: Vec<(Title, Vec<Item>)> = self
                    .sources
                    .iter()
                    .map(|source| (Title::Source(source.id), Vec::new()))
                    .collect();
                let mut none = Vec::new();
                for (index, entry) in self.pool.iter().enumerate() {
                    let item = pool_item(index);
                    let source = entry.and_then(Self::source_of);
                    match source
                        .and_then(|s| by_source.iter_mut().find(|(t, _)| *t == Title::Source(s)))
                    {
                        Some((_, items)) => items.push(item),
                        None => none.push(item),
                    }
                }
                let mut groups: Vec<Group> = by_source
                    .into_iter()
                    .filter(|(_, items)| !items.is_empty())
                    .map(|(title, items)| finish(title, items))
                    .collect();
                if !none.is_empty() {
                    groups.push(finish(Title::NoFile, none));
                }
                groups
            }
            Grouping::Format => {
                let mut by_format: Vec<(Title, Vec<Item>)> = Vec::new();
                for index in 0..self.total {
                    let title = match self.pool[index].and_then(|p| self.format_of(p)) {
                        Some(format) => Title::Format(format),
                        None => Title::NoFormat,
                    };
                    let item = pool_item(index);
                    match by_format.iter_mut().find(|(t, _)| *t == title) {
                        Some((_, items)) => items.push(item),
                        None => by_format.push((title, vec![item])),
                    }
                }
                by_format
                    .into_iter()
                    .map(|(title, items)| finish(title, items))
                    .collect()
            }
        }
    }

    /// The pages a range expression counts in (spec 3.4): the part with the focus when the pages
    /// are grouped by part, else the pool. A position whose page is not loaded is `None`.
    #[must_use]
    pub fn reference(&self, grouping: Grouping, focus: Option<PageId>) -> Vec<Option<PageId>> {
        if grouping == Grouping::Part
            && let Some(part) = self.reference_part(focus)
        {
            return part.pages.iter().copied().map(Some).collect();
        }
        self.pool.iter().map(|page| page.map(|p| p.id)).collect()
    }
}

/// What a tile says besides the picture (spec 3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    /// A blank page (Vakat).
    Blank,
    /// A placeholder.
    Placeholder,
    /// No bleed.
    NoBleed,
    /// The bleed is generated.
    BleedGenerated,
    /// Turned.
    Rotated,
    /// Mirrored.
    Mirrored,
    /// Scaled.
    Scaled,
    /// Half of a split spread.
    SpreadHalf,
    /// Copies in the pattern.
    Copies(u32),
    /// Left out of the output.
    NotOutput,
    /// No layout places it.
    Unused,
}

impl Badge {
    /// The Fluent id of the short text.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Blank => "panel-pages-badge-blank",
            Self::Placeholder => "panel-pages-badge-placeholder",
            Self::NoBleed => "panel-pages-badge-no-bleed",
            Self::BleedGenerated => "panel-pages-badge-bleed-generated",
            Self::Rotated => "panel-pages-badge-rotated",
            Self::Mirrored => "panel-pages-badge-mirrored",
            Self::Scaled => "panel-pages-badge-scaled",
            Self::SpreadHalf => "panel-pages-badge-spread-half",
            Self::Copies(_) => "panel-pages-badge-copies",
            Self::NotOutput => "panel-pages-badge-not-output",
            Self::Unused => "panel-pages-badge-unused",
        }
    }
}

/// The number of pages in the pool, from the first slice of it.
pub(crate) fn pool_total(store: &SliceStore) -> Option<usize> {
    match store.get(&scenes::pool())?.data.as_ref()? {
        SliceData::Pages { total, .. } => Some(*total as usize),
        _ => None,
    }
}

/// The slices of the pool that are in the store: the first part and the others.
fn chunks(
    store: &SliceStore,
    total: usize,
) -> impl Iterator<Item = (Slice, &crate::session::Entry)> {
    let count = total.div_ceil(scenes::POOL_CHUNK as usize).max(1);
    (0..count).filter_map(move |chunk| {
        let slice = Slice::Pages {
            start: u32::try_from(chunk).unwrap_or(0) * scenes::POOL_CHUNK,
            count: scenes::POOL_CHUNK,
        };
        store.get(&slice).map(|entry| (slice, entry))
    })
}

/// Where a page of the pool is.
#[derive(Clone, Copy, Debug)]
pub enum Lookup<'a> {
    /// The page, with its position in the pool.
    Found {
        /// Position in the pool, from 0.
        index: usize,
        /// The page.
        page: &'a LogicalPage,
    },
    /// Not in the chunks that are loaded; the pool has `total` pages (0 while that is not known).
    Loading {
        /// The size of the pool.
        total: usize,
    },
    /// The whole pool is loaded and the page is not in it.
    Gone,
}

/// Looks `id` up in the chunks of the pool the store holds, without the model of the whole
/// pool: one pass over the pages, no maps.
#[must_use]
pub fn find_page(store: &SliceStore, id: PageId) -> Lookup<'_> {
    let Some(total) = pool_total(store) else {
        return Lookup::Loading { total: 0 };
    };
    let mut loaded = 0;
    for (slice, entry) in chunks(store, total) {
        if let (Slice::Pages { .. }, Some(SliceData::Pages { start, pages, .. })) =
            (&slice, entry.data.as_ref())
        {
            loaded += pages.len();
            if let Some(offset) = pages.iter().position(|page| page.id == id) {
                return Lookup::Found {
                    index: *start as usize + offset,
                    page: &pages[offset],
                };
            }
        }
    }
    if loaded >= total {
        Lookup::Gone
    } else {
        Lookup::Loading { total }
    }
}

/// The chunks of the pool that cover the positions `first..=last`, as slices to ask for. The
/// chunks are aligned to [`scenes::POOL_CHUNK`], so no request holds more than the spec allows.
#[must_use]
pub fn chunk_slices(first: usize, last: usize, total: usize) -> Vec<Slice> {
    if total == 0 {
        return Vec::new();
    }
    let chunk = scenes::POOL_CHUNK as usize;
    let last = last.min(total - 1);
    (first / chunk..=last / chunk)
        .map(|c| Slice::Pages {
            start: u32::try_from(c * chunk).unwrap_or(u32::MAX),
            count: scenes::POOL_CHUNK,
        })
        .collect()
}

/// The slices of the pool the panel asks for. A grouping, a filter, a range expression and
/// "Move to …" need every page (`everything`); the plain pool only the chunks around the
/// positions in view. Both always hold the first chunk, which says how many pages there are:
/// pages added to an empty pool show up at once.
#[must_use]
pub fn wanted_chunks(
    total: usize,
    everything: bool,
    visible: (usize, usize),
    lookahead: usize,
) -> Vec<Slice> {
    let mut slices = if everything {
        chunk_slices(0, total.saturating_sub(1), total)
    } else {
        let (first, last) = visible;
        chunk_slices(first.saturating_sub(lookahead), last + lookahead, total)
    };
    let head = scenes::pool();
    if !slices.contains(&head) {
        slices.insert(0, head);
    }
    slices
}

/// What a span of the display holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Span {
    /// The pages from one end to the other, in the order of the display.
    Pages(Vec<PageId>),
    /// Some of the positions are not loaded: the range to ask for. A span never leaves them out.
    Loading {
        /// The first position of the span.
        first: usize,
        /// The last position of the span.
        last: usize,
    },
}

/// The span between the positions `from` and `to` (in either order) of the display, whose
/// pages are `slots`: `None` where a page is not loaded.
#[must_use]
pub fn span_between(slots: &[Option<PageId>], from: usize, to: usize) -> Span {
    let Some(end) = slots.len().checked_sub(1) else {
        return Span::Pages(Vec::new());
    };
    let (first, last) = (from.min(to).min(end), from.max(to).min(end));
    let range = &slots[first..=last];
    if range.iter().any(Option::is_none) {
        return Span::Loading { first, last };
    }
    Span::Pages(range.iter().flatten().copied().collect())
}

/// Where dragged pages are dropped: in a group, before a page or at its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target<'a> {
    /// The group.
    pub title: &'a Title,
    /// The page the moved pages go before; `None` for the end of the group.
    pub before: Option<PageId>,
}

/// What a reordering turns into.
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    /// Nothing changes.
    Nothing,
    /// The commands, in one history step when there are several.
    Commands(Vec<Command>),
    /// The grouping does not allow reordering (spec 3.5: locked, with a hint).
    Locked,
    /// The pages needed are not loaded yet.
    Loading,
}

/// The commands that move `moved` to `target` (spec 3.5).
///
/// * "none": `move_pages` with the position in the pool before the target page, counted without
///   the moved pages;
/// * "by part": `set_part_pages` for each part that changes; several parts make one step;
/// * the other groupings do not reorder.
#[must_use]
pub fn plan_move(
    model: &Model<'_>,
    grouping: Grouping,
    moved: &[PageId],
    target: Target<'_>,
) -> Plan {
    if moved.is_empty() {
        return Plan::Nothing;
    }
    match grouping {
        Grouping::Source | Grouping::Format => Plan::Locked,
        Grouping::None => {
            let mut indexes = Vec::with_capacity(moved.len());
            for id in moved {
                match model.index_of(*id) {
                    Some(i) => indexes.push(i),
                    None => return Plan::Loading,
                }
            }
            let before = match target.before {
                Some(id) => match model.index_of(id) {
                    Some(i) => i,
                    None => return Plan::Loading,
                },
                None => model.total,
            };
            let ahead = indexes.iter().filter(|i| **i < before).count();
            let to = before - ahead;
            // Moving the pages to where they are changes nothing.
            let mut sorted = indexes.clone();
            sorted.sort_unstable();
            let contiguous = sorted.windows(2).all(|w| w[1] == w[0] + 1);
            if contiguous && sorted[0] == to {
                return Plan::Nothing;
            }
            // The moved pages keep the order of the pool, as the command does.
            let mut ordered: Vec<(usize, PageId)> =
                indexes.into_iter().zip(moved.iter().copied()).collect();
            ordered.sort_unstable_by_key(|(i, _)| *i);
            Plan::Commands(vec![Command::MovePages {
                pages: ordered.into_iter().map(|(_, id)| id).collect(),
                to: u32::try_from(to).unwrap_or(u32::MAX),
            }])
        }
        Grouping::Part => {
            let Title::Part(target_part) = target.title else {
                return plan_unassign(model, moved);
            };
            let Some(destination) = model.parts.iter().find(|p| p.id == *target_part) else {
                return Plan::Nothing;
            };
            // The moved pages keep the order they have in their parts, the pages of the target
            // part first and then those of the other parts in the order of the parts.
            let moving: HashSet<PageId> = moved.iter().copied().collect();
            let mut inserted: Vec<PageId> = Vec::new();
            for part in &model.parts {
                inserted.extend(part.pages.iter().copied().filter(|id| moving.contains(id)));
            }
            // Pages that no part holds follow in the order they were given.
            for id in moved {
                if !inserted.contains(id) {
                    inserted.push(*id);
                }
            }
            let mut commands = Vec::new();
            let mut changed = false;
            for part in &model.parts {
                if part.id == destination.id {
                    let mut rest: Vec<PageId> = part
                        .pages
                        .iter()
                        .copied()
                        .filter(|id| !moving.contains(id))
                        .collect();
                    let at = match target.before {
                        Some(before) if !moving.contains(&before) => rest
                            .iter()
                            .position(|id| *id == before)
                            .unwrap_or(rest.len()),
                        // Dropped before one of the moved pages: they stay where they were.
                        Some(before) => part
                            .pages
                            .iter()
                            .take_while(|id| **id != before)
                            .filter(|id| !moving.contains(id))
                            .count(),
                        None => rest.len(),
                    };
                    for (offset, id) in inserted.iter().enumerate() {
                        rest.insert(at + offset, *id);
                    }
                    if rest != part.pages {
                        changed = true;
                        commands.push(Command::SetPartPages {
                            part: part.id,
                            pages: rest,
                        });
                    }
                } else if part.pages.iter().any(|id| moving.contains(id)) {
                    changed = true;
                    commands.push(Command::SetPartPages {
                        part: part.id,
                        pages: part
                            .pages
                            .iter()
                            .copied()
                            .filter(|id| !moving.contains(id))
                            .collect(),
                    });
                }
            }
            if changed {
                Plan::Commands(commands)
            } else {
                Plan::Nothing
            }
        }
    }
}

/// Pages dropped on "no part": they leave the parts that hold them.
fn plan_unassign(model: &Model<'_>, moved: &[PageId]) -> Plan {
    let moving: HashSet<PageId> = moved.iter().copied().collect();
    let commands: Vec<Command> = model
        .parts
        .iter()
        .filter(|part| part.pages.iter().any(|id| moving.contains(id)))
        .map(|part| Command::SetPartPages {
            part: part.id,
            pages: part
                .pages
                .iter()
                .copied()
                .filter(|id| !moving.contains(id))
                .collect(),
        })
        .collect();
    if commands.is_empty() {
        Plan::Nothing
    } else {
        Plan::Commands(commands)
    }
}

/// The plan of "move to position `to`" (1-based, in the reference range) for the selected
/// pages, as the same drop a drag makes: before the page that is at the position after the
/// move, counted without the moved pages. `part` is the part the reference range is, when the
/// pages are grouped by part.
#[must_use]
pub fn plan_move_to(
    model: &Model<'_>,
    grouping: Grouping,
    moved: &[PageId],
    reference: &[Option<PageId>],
    part: Option<PartId>,
    to: usize,
) -> Plan {
    // The other groupings do not reorder, here as little as with a drag (spec 3.5).
    if matches!(grouping, Grouping::Source | Grouping::Format) {
        return Plan::Locked;
    }
    let moving: HashSet<PageId> = moved.iter().copied().collect();
    let rest: Vec<Option<PageId>> = reference
        .iter()
        .copied()
        .filter(|id| id.is_none_or(|id| !moving.contains(&id)))
        .collect();
    let at = to.saturating_sub(1).min(rest.len());
    let before = rest.get(at).copied().flatten();
    if rest.get(at).is_some() && before.is_none() {
        return Plan::Loading;
    }
    let title = match (grouping, part) {
        (Grouping::Part, Some(part)) => Title::Part(part),
        _ => Title::Plain,
    };
    // Where the display is not by part, the reference range is the pool.
    let grouping = if grouping == Grouping::Part {
        grouping
    } else {
        Grouping::None
    };
    plan_move(
        model,
        grouping,
        moved,
        Target {
            title: &title,
            before,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use spork_model::IssueCode;
    use spork_model::job::PageAdjust;

    fn id(n: u128) -> PageId {
        PageId(uuid::Uuid::from_u128(n))
    }

    fn page(n: u128) -> LogicalPage {
        LogicalPage {
            id: id(n),
            kind: PageKind::Blank,
            label: None,
            adjust: PageAdjust::default(),
        }
    }

    /// A pool of `count` pages with the ids 1 to `count` and the parts given as ranges.
    fn rig(
        count: u128,
        parts: &[(u128, &[u128])],
    ) -> (SliceStore, Vec<LogicalPage>, Vec<PartPages>) {
        let pages = (1..=count).map(page).collect();
        let parts = parts
            .iter()
            .map(|(part, ids)| PartPages {
                id: PartId(uuid::Uuid::from_u128(*part)),
                name: format!("part {part}"),
                pages: ids.iter().map(|n| id(*n)).collect(),
            })
            .collect();
        (SliceStore::default(), pages, parts)
    }

    fn model<'a>(
        store: &'a SliceStore,
        pages: &'a [LogicalPage],
        parts: Vec<PartPages>,
    ) -> Model<'a> {
        Model {
            total: pages.len(),
            pool: pages.iter().map(Some).collect(),
            parts,
            pages: Pages::of(store, &[]),
            sources: &[],
            findings: HashMap::new(),
            top: HashMap::new(),
            unused: HashSet::new(),
            position: pages.iter().enumerate().map(|(i, p)| (p.id, i)).collect(),
            complete: true,
        }
    }

    fn moves(plan: &Plan) -> Vec<(Vec<u128>, u32)> {
        match plan {
            Plan::Commands(commands) => commands
                .iter()
                .filter_map(|c| match c {
                    Command::MovePages { pages, to } => {
                        Some((pages.iter().map(|p| p.0.as_u128()).collect(), *to))
                    }
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn pages_dragged_before_the_first_page_go_to_position_0_and_behind_page_8_to_position_6() {
        let (store, pages, parts) = rig(16, &[]);
        let model = model(&store, &pages, parts);
        let title = Title::Plain;
        let up = plan_move(
            &model,
            Grouping::None,
            &[id(3), id(4)],
            Target {
                title: &title,
                before: Some(id(1)),
            },
        );
        assert_eq!(moves(&up), vec![(vec![3, 4], 0)]);
        // Behind page 8 is before page 9; the two moved pages stood before it.
        let on = plan_move(
            &model,
            Grouping::None,
            &[id(3), id(4)],
            Target {
                title: &title,
                before: Some(id(9)),
            },
        );
        assert_eq!(moves(&on), vec![(vec![3, 4], 6)]);
        // At the end of the pool.
        let end = plan_move(
            &model,
            Grouping::None,
            &[id(3), id(4)],
            Target {
                title: &title,
                before: None,
            },
        );
        assert_eq!(moves(&end), vec![(vec![3, 4], 14)]);
    }

    #[test]
    fn pages_dropped_where_they_already_stand_change_nothing() {
        let (store, pages, parts) = rig(16, &[]);
        let model = model(&store, &pages, parts);
        let title = Title::Plain;
        for before in [Some(id(3)), Some(id(5))] {
            let plan = plan_move(
                &model,
                Grouping::None,
                &[id(3), id(4)],
                Target {
                    title: &title,
                    before,
                },
            );
            assert_eq!(plan, Plan::Nothing, "{before:?}");
        }
    }

    #[test]
    fn the_moved_pages_keep_the_order_of_the_pool_not_the_order_they_were_given() {
        let (store, pages, parts) = rig(16, &[]);
        let model = model(&store, &pages, parts);
        let title = Title::Plain;
        let plan = plan_move(
            &model,
            Grouping::None,
            &[id(5), id(2)],
            Target {
                title: &title,
                before: Some(id(10)),
            },
        );
        assert_eq!(moves(&plan), vec![(vec![2, 5], 7)]);
    }

    #[test]
    fn a_move_inside_one_part_is_one_set_part_pages_and_into_another_part_it_is_two() {
        let (store, pages, parts) = rig(6, &[(100, &[1, 2, 3]), (200, &[4, 5, 6])]);
        let model = model(&store, &pages, parts);
        let first = Title::Part(PartId(uuid::Uuid::from_u128(100)));
        let second = Title::Part(PartId(uuid::Uuid::from_u128(200)));
        let within = plan_move(
            &model,
            Grouping::Part,
            &[id(3)],
            Target {
                title: &first,
                before: Some(id(1)),
            },
        );
        let Plan::Commands(commands) = &within else {
            panic!("{within:?}")
        };
        assert_eq!(
            commands,
            &vec![Command::SetPartPages {
                part: PartId(uuid::Uuid::from_u128(100)),
                pages: vec![id(3), id(1), id(2)],
            }]
        );
        let across = plan_move(
            &model,
            Grouping::Part,
            &[id(2)],
            Target {
                title: &second,
                before: Some(id(6)),
            },
        );
        let Plan::Commands(commands) = &across else {
            panic!("{across:?}")
        };
        assert_eq!(
            commands,
            &vec![
                Command::SetPartPages {
                    part: PartId(uuid::Uuid::from_u128(100)),
                    pages: vec![id(1), id(3)],
                },
                Command::SetPartPages {
                    part: PartId(uuid::Uuid::from_u128(200)),
                    pages: vec![id(4), id(5), id(2), id(6)],
                },
            ]
        );
    }

    #[test]
    fn groupings_by_source_and_by_format_do_not_reorder() {
        let (store, pages, parts) = rig(4, &[]);
        let model = model(&store, &pages, parts);
        let title = Title::NoFile;
        for grouping in [Grouping::Source, Grouping::Format] {
            let plan = plan_move(
                &model,
                grouping,
                &[id(1)],
                Target {
                    title: &title,
                    before: None,
                },
            );
            assert_eq!(plan, Plan::Locked);
        }
    }

    #[test]
    fn move_to_a_position_puts_the_page_there_counted_without_the_moved_ones() {
        let (store, pages, parts) = rig(20, &[]);
        let model = model(&store, &pages, parts);
        let reference: Vec<Option<PageId>> = (1..=20).map(|n| Some(id(n))).collect();
        // Page 17 to position 5: the page now at 5 is the one it goes before.
        let plan = plan_move_to(&model, Grouping::None, &[id(17)], &reference, None, 5);
        assert_eq!(moves(&plan), vec![(vec![17], 4)]);
        // The last position puts it at the end.
        let end = plan_move_to(&model, Grouping::None, &[id(3)], &reference, None, 20);
        assert_eq!(moves(&end), vec![(vec![3], 19)]);
    }

    #[test]
    fn a_move_to_a_position_is_locked_where_a_drag_is_locked() {
        let (store, pages, parts) = rig(20, &[]);
        let model = model(&store, &pages, parts);
        let reference: Vec<Option<PageId>> = (1..=20).map(|n| Some(id(n))).collect();
        for grouping in [Grouping::Source, Grouping::Format] {
            let plan = plan_move_to(&model, grouping, &[id(17)], &reference, None, 5);
            assert_eq!(plan, Plan::Locked, "{grouping:?}");
        }
    }

    #[test]
    fn an_empty_pool_still_asks_for_its_first_chunk() {
        // Whatever the display needs, the panel keeps the header of the pool in view: pages
        // that are added to an empty pool show up at once.
        for everything in [false, true] {
            assert_eq!(
                wanted_chunks(0, everything, (0, 0), 0),
                vec![scenes::pool()],
                "everything: {everything}"
            );
        }
    }

    #[test]
    fn a_span_holds_the_pages_between_two_positions_in_either_direction() {
        let slots: Vec<Option<PageId>> = (1..=6).map(|n| Some(id(n))).collect();
        let pages = |first: usize, last: usize| {
            (first..=last)
                .map(|n| id(n as u128 + 1))
                .collect::<Vec<_>>()
        };
        assert_eq!(span_between(&slots, 1, 3), Span::Pages(pages(1, 3)));
        assert_eq!(span_between(&slots, 4, 2), Span::Pages(pages(2, 4)));
        assert_eq!(span_between(&slots, 5, 5), Span::Pages(pages(5, 5)));
        assert_eq!(span_between(&[], 0, 0), Span::Pages(Vec::new()));
    }

    #[test]
    fn a_span_over_pages_that_are_not_loaded_waits_for_them_instead_of_leaving_them_out() {
        let mut slots: Vec<Option<PageId>> = (1..=6).map(|n| Some(id(n))).collect();
        slots[2] = None;
        slots[3] = None;
        // From the first page to the last, either way round: the gap in the middle is named.
        for (from, to) in [(0, 5), (5, 0)] {
            assert_eq!(
                span_between(&slots, from, to),
                Span::Loading { first: 0, last: 5 }
            );
        }
        // A span that stays on the loaded side is complete.
        assert_eq!(span_between(&slots, 0, 1), Span::Pages(vec![id(1), id(2)]));
    }

    #[test]
    fn groups_by_part_number_the_pages_in_the_part_and_keep_the_rest_for_no_part() {
        let (store, pages, parts) = rig(6, &[(100, &[3, 1])]);
        let model = model(&store, &pages, parts);
        let groups = model.groups(Grouping::Part, Filter::All);
        assert_eq!(groups.len(), 2);
        let numbers: Vec<(u128, u32)> = groups[0]
            .items
            .iter()
            .map(|item| (item.id.map_or(0, |p| p.0.as_u128()), item.number))
            .collect();
        assert_eq!(numbers, vec![(3, 1), (1, 2)]);
        assert_eq!(groups[1].title, Title::NoPart);
        assert_eq!(groups[1].items.len(), 4);
        assert_eq!(groups[1].items[0].number, 1);
    }

    #[test]
    fn the_plain_pool_asks_for_the_chunks_in_view_and_everything_else_for_all_of_them() {
        // Far down a pool of 2,000: the second chunk and, for the size, the first.
        let near_end = wanted_chunks(2_000, false, (1_900, 1_990), 400);
        assert!(near_end.contains(&Slice::Pages {
            start: 1000,
            count: 1000
        }));
        assert!(near_end.contains(&scenes::pool()));
        // At the top: the first chunk only, the second one is not in reach.
        assert_eq!(
            wanted_chunks(2_000, false, (0, 30), 400),
            vec![Slice::Pages {
                start: 0,
                count: 1000
            }]
        );
        assert_eq!(wanted_chunks(2_000, true, (0, 30), 400).len(), 2);
        for slice in wanted_chunks(5_500, true, (0, 0), 0) {
            let Slice::Pages { count, .. } = slice else {
                panic!("{slice:?}")
            };
            assert!(count <= 1000);
        }
    }

    #[test]
    fn chunks_for_a_window_are_aligned_and_never_longer_than_a_thousand() {
        let slices = chunk_slices(900, 2_100, 3_000);
        assert_eq!(
            slices,
            vec![
                Slice::Pages {
                    start: 0,
                    count: 1000
                },
                Slice::Pages {
                    start: 1000,
                    count: 1000
                },
                Slice::Pages {
                    start: 2000,
                    count: 1000
                },
            ]
        );
        assert_eq!(
            chunk_slices(1_000, 1_001, 2_000),
            vec![Slice::Pages {
                start: 1000,
                count: 1000
            }]
        );
        assert!(chunk_slices(0, 10, 0).is_empty());
    }

    /// A store that holds the pool of `pages` and these issues.
    fn store_with(pages: Vec<LogicalPage>, issues: Vec<Issue>) -> SliceStore {
        let now = std::time::Instant::now();
        let mut store = SliceStore::default();
        let pool = scenes::pool();
        store.want(&pool, now);
        store.apply(
            &pool,
            Ok((
                1,
                SliceData::Pages {
                    total: u32::try_from(pages.len()).unwrap_or(u32::MAX),
                    start: 0,
                    pages,
                },
            )),
        );
        store.want(&Slice::Issues, now);
        store.apply(
            &Slice::Issues,
            Ok((1, SliceData::Issues { issues, hidden: 0 })),
        );
        store
    }

    /// Adds one product whose only part takes `pages`.
    fn with_products(store: &mut SliceStore, pages: &[PageId]) {
        use spork_model::job::{PartKind, Product, ProductKind, ProductPart};
        let mut part = ProductPart::new(PartId(uuid::Uuid::from_u128(20)), "Body", PartKind::Body);
        part.pages = pages.iter().copied().collect();
        let mut product = Product::new(
            spork_model::ProductId(uuid::Uuid::from_u128(10)),
            "Product",
            ProductKind::Flat,
        );
        product.parts.push_back(part);
        store.want(&Slice::Products, std::time::Instant::now());
        store.apply(
            &Slice::Products,
            Ok((
                1,
                SliceData::Products {
                    products: vec![product],
                },
            )),
        );
    }

    #[test]
    fn a_page_no_part_takes_is_unused_also_when_its_finding_is_switched_off() {
        // `I_PAGE_UNUSED` set to "off": the session sends no finding, the page is still unused.
        let mut store = store_with(vec![page(1), page(2)], Vec::new());
        assert!(
            !Model::of(&store).expect("a model").is_unused(id(1)),
            "without products nothing is unused"
        );
        with_products(&mut store, &[id(2)]);
        let model = Model::of(&store).expect("a model");
        assert!(model.is_unused(id(1)));
        assert!(!model.is_unused(id(2)));
        let shown: Vec<_> = model
            .groups(Grouping::None, Filter::Unused)
            .iter()
            .flat_map(|group| group.items.iter().filter_map(|item| item.id))
            .collect();
        assert_eq!(shown, vec![id(1)]);
    }

    #[test]
    fn an_error_about_a_property_of_a_page_counts_as_a_finding_of_the_page() {
        use spork_model::IssueLoc;
        use spork_model::common::{EntityPath, PropertyPath};
        // What validation says about an invalid scale: located at the field of the page.
        let at_field = Issue::new(
            IssueCode::InvalidValue,
            IssueLoc::Field {
                path: PropertyPath {
                    target: EntityPath::Page { id: id(2) },
                    pointer: "/adjust/scale/x".into(),
                },
            },
        );
        let at_page = Issue::new(IssueCode::PageUnused, IssueLoc::Page { id: id(1) });
        // A field of something else is not a finding of a page.
        let elsewhere = Issue::new(
            IssueCode::InvalidValue,
            IssueLoc::Field {
                path: PropertyPath {
                    target: EntityPath::Job,
                    pointer: "/output/split/sheets/count".into(),
                },
            },
        );
        let mut store = store_with(vec![page(1), page(2)], vec![at_field, at_page, elsewhere]);
        with_products(&mut store, &[id(2)]);
        let model = Model::of(&store).expect("a model");
        assert_eq!(model.findings(id(2)).errors, 1);
        assert_eq!(model.findings(id(2)).total(), 1);
        assert!(model.top_issue(id(2)).is_some());
        assert_eq!(model.findings(id(1)).total(), 1);
        assert!(model.is_unused(id(1)));
        // The filter "with findings" keeps both pages.
        let shown: Vec<_> = model
            .groups(Grouping::None, Filter::Findings)
            .iter()
            .flat_map(|group| group.items.iter().filter_map(|item| item.id))
            .collect();
        assert_eq!(shown, vec![id(1), id(2)]);
    }
}
