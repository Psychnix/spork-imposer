// SPDX-License-Identifier: GPL-3.0-or-later

//! `pages.rotate.auto` (`docs/specs/ui/commands.md` 6): a page whose trimmed size has another
//! orientation than its slot is turned a quarter to the right, the others are set upright. The
//! slot of a page is the first place `locate_pages` gives; a page without a place, a blank one
//! and one whose size is not known stay as they are. The places, their sheets and the analyses
//! of the sources are read one after the other, and everything goes out as one step made from
//! the job at the revision it was read at.

use std::collections::{BTreeMap, VecDeque};

use spork_engine::page::PageFrame;
use spork_geom::{Quadrant, Size};
use spork_model::analysis::SourceMeta;
use spork_model::imposed::{ImposedSheet, Placement};
use spork_model::job::{Job, PageAdjust, PageKind};
use spork_model::{EntityPath, LayoutId, PageId, PropertyPath, SourceId};
use spork_session::{Command, DocId, PagePlace, Request, Response, Slice, SliceData};

use super::{one_or_step, send_step};
use crate::session::State;

/// Sizes whose sides differ by no more than this (in points) have no orientation.
const SQUARE: f64 = 0.01;

/// What has been read so far.
struct Gather {
    doc: DocId,
    job: Job,
    revision: u64,
    /// The page and its first place, in the order of the pool.
    places: Vec<(PageId, PagePlace)>,
    wanted: VecDeque<Slice>,
    sheets: BTreeMap<(LayoutId, u32), ImposedSheet>,
    sources: BTreeMap<SourceId, SourceMeta>,
}

/// Turns the pages of `selected` as their slots ask for.
pub(super) fn start(state: &mut State, doc: DocId, job: Job, revision: u64, selected: &[PageId]) {
    let pages: Vec<PageId> = job
        .pages
        .iter()
        .map(|p| p.id)
        .filter(|id| selected.contains(id))
        .collect();
    if pages.is_empty() {
        return;
    }
    state.follow_then(
        Request::LocatePages { doc, pages },
        move |state, result| match result {
            Ok(Response::PageLocations { pages, .. }) => {
                let places: Vec<(PageId, PagePlace)> = pages
                    .iter()
                    .filter_map(|p| p.places.first().map(|place| (p.page, *place)))
                    .collect();
                let mut wanted = VecDeque::new();
                for (page, place) in &places {
                    let sheet = Slice::Sheet {
                        layout: place.layout,
                        index: place.sheet,
                    };
                    let analysis =
                        job.pages
                            .iter()
                            .find(|p| p.id == *page)
                            .and_then(|p| match p.kind {
                                PageKind::Content { source, .. } => {
                                    Some(Slice::Analysis { source })
                                }
                                _ => None,
                            });
                    for slice in std::iter::once(sheet).chain(analysis) {
                        if !wanted.contains(&slice) {
                            wanted.push_back(slice);
                        }
                    }
                }
                next(
                    state,
                    Gather {
                        doc,
                        job,
                        revision,
                        places,
                        wanted,
                        sheets: BTreeMap::new(),
                        sources: BTreeMap::new(),
                    },
                );
            }
            Ok(_) => {}
            Err(error) => state.report(error),
        },
    );
}

/// Reads the next slice, or turns the pages when nothing is left to read.
fn next(state: &mut State, mut gather: Gather) {
    let Some(slice) = gather.wanted.pop_front() else {
        let commands = commands(&gather);
        send_step(state, one_or_step(gather.doc, commands, gather.revision));
        return;
    };
    let request = Request::GetSlice {
        doc: gather.doc,
        slice: slice.clone(),
    };
    state.follow_then(request, move |state, result| {
        match result {
            Ok(Response::Slice { data, .. }) => match (slice, data) {
                (Slice::Sheet { layout, index }, SliceData::Sheet { sheet, .. }) => {
                    gather.sheets.insert((layout, index), *sheet);
                }
                (Slice::Analysis { source }, SliceData::Analysis { meta, .. }) => {
                    gather.sources.insert(source, *meta);
                }
                _ => {}
            },
            Ok(_) => {}
            // A source that cannot be read leaves its pages as they are.
            Err(_) if matches!(slice, Slice::Analysis { .. }) => {}
            Err(error) => return state.report(error),
        }
        next(state, gather);
    });
}

/// Whether a size is wider than high; `None` for a square one.
fn landscape(size: Size<f64>) -> Option<bool> {
    let over = size.w - size.h;
    (over.abs() > SQUARE).then_some(over > 0.0)
}

/// The trimmed size of the page as it is without any turn of its own.
fn page_size(gather: &Gather, kind: &PageKind, adjust: &PageAdjust) -> Option<Size<f64>> {
    match kind {
        PageKind::Content { source, page_index } => {
            let meta = gather.sources.get(source)?;
            let boxes = &meta.pages.get(usize::try_from(*page_index).ok()?)?.boxes;
            let unturned = PageAdjust {
                rotate: Quadrant::R0,
                mirror: false,
                ..adjust.clone()
            };
            Some(PageFrame::of_source(boxes, &unturned).trim.size())
        }
        PageKind::Placeholder { size } => Some(size.to_pt()),
        PageKind::Blank => None,
    }
}

/// The slot as the page lies in it: with the head to a side its width is its height.
fn slot_size(placement: &Placement) -> Size<f64> {
    placement
        .head
        .inverse()
        .rotate_size(placement.trim_rect.size())
}

fn placement<'a>(gather: &'a Gather, place: &PagePlace) -> Option<&'a Placement> {
    let sheet = gather.sheets.get(&(place.layout, place.sheet))?;
    std::iter::once(&sheet.front)
        .chain(sheet.back.as_ref())
        .flat_map(|surface| surface.placements.iter())
        .find(|p| p.slot == place.slot)
}

fn commands(gather: &Gather) -> Vec<Command> {
    gather
        .places
        .iter()
        .filter_map(|(id, place)| {
            let page = gather.job.pages.iter().find(|p| p.id == *id)?;
            let size = page_size(gather, &page.kind, &page.adjust)?;
            let slot = slot_size(placement(gather, place)?);
            let differ = matches!(
                (landscape(size), landscape(slot)),
                (Some(a), Some(b)) if a != b
            );
            let turn = if differ { Quadrant::R90 } else { Quadrant::R0 };
            if turn == page.adjust.rotate {
                return None;
            }
            Some(Command::SetProperty {
                path: PropertyPath {
                    target: EntityPath::Page { id: *id },
                    pointer: "/adjust/rotate".to_owned(),
                },
                value: serde_json::to_value(turn).ok()?,
            })
        })
        .collect()
}
