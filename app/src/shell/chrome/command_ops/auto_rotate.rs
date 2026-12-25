// SPDX-License-Identifier: GPL-3.0-or-later

//! `pages.rotate.auto` (`docs/specs/ui/commands.md` 6): a page whose trimmed size has another
//! orientation than its slot is turned a quarter to the right, the others are set upright. The
//! slot of a page is the first place `locate_pages` gives; a page without a place, a blank one
//! and one whose size is not known stay as they are. The places, their sheets and the analyses
//! of the sources are read one after the other, and everything goes out as one step made from
//! the job at the revision it was read at.

use std::collections::{BTreeMap, VecDeque};

use spork_canvas::align;
use spork_engine::page::PageFrame;
use spork_geom::{Quadrant, Side, Size};
use spork_model::analysis::SourceMeta;
use spork_model::imposed::{ImposedSheet, PathSeg, Placement};
use spork_model::job::{Job, PageAdjust, PageKind};
use spork_model::layout::Generator;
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

/// Within this of zero the cosine of twice the angle leaves the sides of a turned slot unknown:
/// close to 45° its bounding box is a square whatever its shape.
const NEAR_DIAGONAL: f64 = 0.1;

/// The trimmed slot as the page lies in it: with the head to a side its width is its height.
/// A freely turned slot is taken before its turn. `None` when that cannot be told.
fn slot_size(gather: &Gather, place: &PagePlace, placement: &Placement) -> Option<Size<f64>> {
    let size = unturned_size(gather, place, placement)?;
    Some(placement.head.inverse().rotate_size(size))
}

/// The cosine and sine, without sign, of the free turn of a placement: the first edge of its
/// clip is the lower edge of a rectangle, turned with the slot. `None` for a slot that is not
/// freely turned, whose clip lies along the sheet.
fn free_angle(placement: &Placement) -> Option<(f64, f64)> {
    let [PathSeg::MoveTo { to: from }, PathSeg::LineTo { to }, ..] = placement.clip.0.as_slice()
    else {
        return None;
    };
    let (x, y) = (to.x - from.x, to.y - from.y);
    let length = x.hypot(y);
    (y.abs() > SQUARE).then(|| (x.abs() / length, y.abs() / length))
}

/// The sides of the slot before a free turn. The sheet gives a freely turned slot the bounding
/// box of the turned trim: the definition of a free montage says the sides themselves, else
/// they follow from the box and the angle.
fn unturned_size(gather: &Gather, place: &PagePlace, placement: &Placement) -> Option<Size<f64>> {
    let on_sheet = placement.trim_rect.size();
    let Some((cos, sin)) = free_angle(placement) else {
        return Some(on_sheet);
    };
    if let Some(size) = defined_size(&gather.job, place) {
        return Some(size);
    }
    let twice = cos * cos - sin * sin;
    (twice.abs() >= NEAR_DIAGONAL).then(|| {
        Size::new(
            (on_sheet.w * cos - on_sheet.h * sin) / twice,
            (on_sheet.h * cos - on_sheet.w * sin) / twice,
        )
    })
}

/// The size a free montage defines for a slot of the front.
fn defined_size(job: &Job, place: &PagePlace) -> Option<Size<f64>> {
    let layout = job.layouts.iter().find(|l| l.id == place.layout)?;
    let Generator::Manual { slots } = &layout.generator else {
        return None;
    };
    if place.slot.side != Side::Front {
        return None;
    }
    let def = slots.get(usize::try_from(place.slot.index).ok()?)?;
    let over = layout.overrides.iter().find(|o| o.slot == place.slot);
    Some(align::shown_size(def, over))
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
            let slot = slot_size(gather, place, placement(gather, place)?)?;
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

#[cfg(test)]
mod tests {
    use spork_geom::{Point, Rect, Transform};
    use spork_model::imposed::Path;
    use spork_model::layout::{SlotDef, SlotKey};
    use spork_model::{JobId, SlotId};
    use spork_session::defaults::{LayoutDefaults, LayoutKind, layout};

    use super::*;

    /// A slot of `w` by `h` turned freely as the sheet shows it.
    fn turned(w: f64, h: f64, degrees: f64) -> Placement {
        let trim = Rect::new(100.0, 100.0, 100.0 + w, 100.0 + h);
        let c = trim.center();
        let about = Transform::translate(-c.x, -c.y)
            .then(Transform::rotate_cw(degrees))
            .then(Transform::translate(c.x, c.y));
        Placement {
            slot: SlotKey {
                side: Side::Front,
                index: 0,
            },
            logical_page: None,
            source: None,
            folio: None,
            trim_rect: about.apply_rect(trim),
            clip: Path::rect(trim).transformed(about),
            ctm: about,
            generated_bleed: None,
            creep_shift: Point::new(0.0, 0.0),
            is_override: true,
            head: Quadrant::R0,
            spine: None,
        }
    }

    fn gather(job: Job) -> Gather {
        Gather {
            doc: DocId(1),
            job,
            revision: 1,
            places: Vec::new(),
            wanted: VecDeque::new(),
            sheets: BTreeMap::new(),
            sources: BTreeMap::new(),
        }
    }

    fn size_of(job: Job, placement: &Placement) -> Option<(f64, f64)> {
        let layout = job.layouts.iter().next().map(|l| l.id);
        let place = PagePlace {
            layout: layout.unwrap_or(LayoutId(uuid::Uuid::from_u128(0))),
            sheet: 0,
            slot: placement.slot,
        };
        slot_size(&gather(job), &place, placement)
            .map(|s| ((s.w * 100.0).round() / 100.0, (s.h * 100.0).round() / 100.0))
    }

    fn empty() -> Job {
        Job::new(JobId(uuid::Uuid::from_u128(1)))
    }

    #[test]
    fn a_freely_turned_slot_has_the_sides_it_had_before_the_turn() {
        for degrees in [0.0, 90.0, 180.0, -90.0, 30.0, 120.0] {
            assert_eq!(
                size_of(empty(), &turned(40.0, 20.0, degrees)),
                Some((40.0, 20.0)),
                "{degrees}"
            );
        }
        // Close to the diagonal the box does not tell the sides.
        assert_eq!(size_of(empty(), &turned(40.0, 20.0, 45.0)), None);
        assert_eq!(size_of(empty(), &turned(40.0, 20.0, 44.0)), None);
    }

    #[test]
    fn the_definition_of_a_free_montage_tells_the_sides_at_any_angle() {
        let mut job = empty();
        let mut layout = layout(&LayoutDefaults {
            kind: LayoutKind::Manual,
            id: LayoutId(uuid::Uuid::from_u128(2)),
            part: None,
            job: &job,
            press: None,
            paper: None,
            trim: None,
            base_name: "Manual",
        });
        layout.generator = Generator::Manual {
            slots: vec![SlotDef {
                id: SlotId::from(uuid::Uuid::from_u128(3)),
                trim_rect: spork_model::common::LengthRect {
                    x0: spork_geom::Length::ZERO,
                    y0: spork_geom::Length::ZERO,
                    x1: spork_geom::Length::pt(40.0),
                    y1: spork_geom::Length::pt(20.0),
                },
                rotation: spork_geom::Rotation::Free(45.0),
                bleed: Default::default(),
                content: Default::default(),
                crop_marks: Default::default(),
                label: None,
            }],
        };
        job.layouts.push_back(layout);
        assert_eq!(size_of(job, &turned(40.0, 20.0, 45.0)), Some((40.0, 20.0)));
    }
}
