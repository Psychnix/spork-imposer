// SPDX-License-Identifier: GPL-3.0-or-later

//! Proofs: reader spreads, imposition scheme and folding dummy (spec section 7).
//!
//! * [`reader_sheets`] builds one sheet per spread of the finished pages; the composition runs
//!   on them unchanged.
//! * [`scheme_drawing`] draws every sheet side as a scheme with page numbers.
//! * [`dummy_drawing`] draws front and back of every sheet on two consecutive printer pages so
//!   that duplex printing puts the back exactly behind the front.

pub(crate) mod draw;

use std::collections::BTreeMap;

use serde::Deserialize;
use serde::de::value::{Error as ValueError, StrDeserializer};
use spork_geom::{Point, Quadrant, Rect, Side, Size, Transform};
use spork_i18n::{I18n, Lang};
use spork_model::common::{LayoutId, PageId, PartId};
use spork_model::drawing::{DrawItem, DrawPage, Drawing, TextAnchor};
use spork_model::imposed::{Path, Placement, SheetKey, Surface};
use spork_model::job::{ProductKind, ReadingDirection};
use spork_model::layout::WorkStyle;
use spork_model::{ImposedJob, ImposedSheet, Job};

use crate::ExportInput;
use crate::names::{sheet_label, signature_name};
use crate::num::fixed;
use draw::{SideStyle, fit_text, group, side_items, text};

// ---------------------------------------------------------------------------------------------
// Reader copy

/// One finished page made upright: its placement with the new `ctm`, not yet moved to a spread.
struct Face {
    part: PartId,
    placement: Placement,
    /// Source page space to a sheet space in which the page is upright.
    ctm: Transform,
    /// The upright trim box in that space.
    rect: Rect,
}

/// The layout id of the synthetic sheets of the reader copy: all zeros.
fn nil_layout() -> LayoutId {
    LayoutId::deserialize(StrDeserializer::<ValueError>::new(
        "00000000-0000-0000-0000-000000000000",
    ))
    .expect("the nil UUID parses")
}

/// Makes the page of `entries[0]` upright. `entries` are all placements that carry the page,
/// front before back and sheets in order. A page that several placements show in parts (the
/// tiles of a poster) gets the trim box of the union of the parts.
fn face(part: PartId, entries: &[(&Placement, &Surface)]) -> Face {
    let (first, surface) = entries[0];
    // `Quadrant` is the direction the head of the page points to, clockwise from up, so the
    // turn that makes the page upright is its inverse.
    let turn = Transform::quadrant(draw::head_of(first, surface).inverse());
    let ctm = first.ctm.then(turn);
    let mut trim = first.trim_rect;
    if let Some(inverse) = first.ctm.inverse() {
        let first_in_page = inverse.apply_rect(first.trim_rect);
        for (other, _) in &entries[1..] {
            let Some(other_inverse) = other.ctm.inverse() else {
                continue;
            };
            let in_page = other_inverse.apply_rect(other.trim_rect);
            if !in_page.approx_eq(first_in_page) {
                trim = trim.union(first.ctm.apply_rect(in_page));
            }
        }
    }
    Face {
        part,
        placement: first.clone(),
        ctm,
        rect: turn.apply_rect(trim),
    }
}

/// Spreads of the finished pages in reading order, one sheet each (spec 7, reader copy).
///
/// Per product, in job order, the pages of its parts form one reading sequence: the first page
/// alone on the right, then the pairs (2, 3), (4, 5) …, a last page of an even count alone. For a
/// product that reads right to left everything is mirrored. Flat products and products with a
/// single page give one page per sheet. Each page is taken from the first placement that
/// carries it and is turned upright and clipped to its trim box; there are no marks, cut or
/// fold lines and no generated bleed. The sheets are synthetic: layout id all zeros, index =
/// number of the spread, simplex.
#[must_use]
pub fn reader_sheets(job: &Job, imposed: &ImposedJob) -> Vec<ImposedSheet> {
    let mut by_page: BTreeMap<PageId, Vec<(&Placement, &Surface)>> = BTreeMap::new();
    for sheet in &imposed.sheets {
        for surface in std::iter::once(&sheet.front).chain(sheet.back.as_ref()) {
            for placement in &surface.placements {
                if let Some(page) = placement.logical_page {
                    by_page.entry(page).or_default().push((placement, surface));
                }
            }
        }
    }
    let mut out = Vec::new();
    for product in &job.products {
        let faces: Vec<Face> = product
            .parts
            .iter()
            .flat_map(|part| part.pages.iter().map(move |page| (part.id, *page)))
            .filter_map(|(part, page)| by_page.get(&page).map(|entries| face(part, entries)))
            .collect();
        let single = matches!(product.kind, ProductKind::Flat) || faces.len() <= 1;
        let mut groups: Vec<Vec<usize>> = Vec::new();
        if single {
            groups.extend((0..faces.len()).map(|i| vec![i]));
        } else {
            groups.push(vec![0]);
            let mut i = 1;
            while i < faces.len() {
                let mut pair: Vec<usize> = (i..faces.len().min(i + 2)).collect();
                if product.reading_direction == ReadingDirection::Rtl {
                    pair.reverse();
                }
                groups.push(pair);
                i += 2;
            }
        }
        for indices in groups {
            let n = u32::try_from(out.len()).unwrap_or(u32::MAX);
            out.push(spread(&faces, &indices, n));
        }
    }
    out
}

/// One sheet with the faces `indices` side by side, bottom aligned.
fn spread(faces: &[Face], indices: &[usize], number: u32) -> ImposedSheet {
    let width: f64 = indices.iter().map(|&i| faces[i].rect.width()).sum();
    let height = indices
        .iter()
        .map(|&i| faces[i].rect.height())
        .fold(0.0, f64::max);
    let mut x = 0.0;
    let mut placements = Vec::new();
    for &i in indices {
        let f = &faces[i];
        let move_by = Transform::translate(x - f.rect.x0, -f.rect.y0);
        let trim = move_by.apply_rect(f.rect);
        let mut placement = f.placement.clone();
        placement.trim_rect = trim;
        placement.clip = Path::rect(trim);
        placement.ctm = f.ctm.then(move_by);
        placement.generated_bleed = None;
        placement.creep_shift = Point::default();
        placement.is_override = false;
        placements.push(placement);
        x += f.rect.width();
    }
    let paper = Rect::new(0.0, 0.0, width, height);
    let part = match indices {
        [first, rest @ ..] if rest.iter().all(|&i| faces[i].part == faces[*first].part) => {
            Some(faces[*first].part)
        }
        _ => None,
    };
    ImposedSheet {
        id: SheetKey {
            layout: nil_layout(),
            index: number,
        },
        part,
        index_in_part: number,
        copies: 1,
        work_style: WorkStyle::Simplex,
        paper_rect: paper,
        plate_rect: None,
        printable_rect: paper,
        front: Surface {
            placements,
            ..Surface::default()
        },
        back: None,
        yield_per_sheet: 1,
        run_length: 1,
    }
}

// ---------------------------------------------------------------------------------------------
// Texts

/// A4 landscape in points.
const A4_LANDSCAPE: Size = Size { w: 842.0, h: 595.0 };
/// Margin of the scheme pages in points.
const SCHEME_MARGIN: f64 = 20.0;
/// Margin of the folding dummy pages in points.
const DUMMY_MARGIN: f64 = 28.0;
/// Size of the header text in points.
const HEADER_SIZE: f64 = 9.0;

/// Name of the layout of a sheet, or `L<n>` when the job does not know it.
fn layout_name(job: &Job, key: &SheetKey) -> String {
    job.layouts.iter().find(|l| l.id == key.layout).map_or_else(
        || signature_name(job, key.layout),
        |l| {
            if l.name.is_empty() {
                signature_name(job, key.layout)
            } else {
                l.name.clone()
            }
        },
    )
}

fn side_text(i18n: &I18n, lang: Lang, side: Side) -> String {
    let id = match side {
        Side::Front => "proof-side-front",
        Side::Back => "proof-side-back",
    };
    i18n.message(lang, id, &[])
}

/// The scale as written in the header: `1:2.4`, or `1:1`.
fn scale_text(scale: f64) -> String {
    if scale >= 1.0 {
        "1:1".to_owned()
    } else {
        format!("1:{}", fixed(1.0 / scale, 1))
    }
}

/// Language and messages.
#[derive(Clone, Copy)]
struct Words<'a> {
    lang: Lang,
    i18n: &'a I18n,
}

/// Header of a sheet side: job, layout, sheet and side on the left, the scale on the right.
fn header(
    input: &ExportInput,
    sheet: &ImposedSheet,
    side: Side,
    scale: f64,
    (page, margin): (Size, f64),
    words: Words,
) -> Vec<DrawItem> {
    let Words { lang, i18n } = words;
    let job = input.job;
    let line = i18n.message(
        lang,
        "proof-header",
        &[
            ("job", job.meta.name.as_str()),
            ("layout", layout_name(job, &sheet.id).as_str()),
            ("sheet", sheet_label(job, &sheet.id).as_str()),
            ("side", side_text(i18n, lang, side).as_str()),
        ],
    );
    let scale_line = i18n.message(
        lang,
        "proof-scale",
        &[("scale", scale_text(scale).as_str())],
    );
    let y = page.h - margin + 6.0;
    let scale_width = draw::text_width(&scale_line, HEADER_SIZE);
    let room = (page.w - 2.0 * margin - scale_width - 12.0).max(0.0);
    vec![
        text(
            fit_text(&line, HEADER_SIZE, room),
            Point::new(margin, y),
            HEADER_SIZE,
            TextAnchor::Start,
            true,
        ),
        text(
            scale_line,
            Point::new(page.w - margin, y),
            HEADER_SIZE,
            TextAnchor::End,
            false,
        ),
    ]
}

/// The sides of a sheet that are drawn: the front, and the back if the sheet has one.
fn sides(sheet: &ImposedSheet) -> impl Iterator<Item = (Side, &Surface)> {
    std::iter::once((Side::Front, &sheet.front)).chain(sheet.back.as_ref().map(|b| (Side::Back, b)))
}

// ---------------------------------------------------------------------------------------------
// Imposition scheme

/// The imposition scheme: one page per sheet side, in the size of the paper, scaled down to fit
/// A4 landscape if larger. Each page shows the paper, the trims with their page number reading
/// like the page, cut lines solid and fold lines dashed, and a header with job, layout, sheet,
/// side and scale. The pages have a margin of 20 points around the paper.
///
/// The drawing of a side is a single group; its transform maps sheet space onto the page.
#[must_use]
pub fn scheme_drawing(input: &ExportInput, lang: Lang, i18n: &I18n) -> Drawing {
    let mut pages = Vec::new();
    for sheet in &input.imposed.sheets {
        let paper = sheet.paper_rect;
        let (w, h) = (paper.width().max(1.0), paper.height().max(1.0));
        let room = Size::new(
            A4_LANDSCAPE.w - 2.0 * SCHEME_MARGIN,
            A4_LANDSCAPE.h - 2.0 * SCHEME_MARGIN,
        );
        let scale = (room.w / w).min(room.h / h).min(1.0);
        let page_size = if scale < 1.0 {
            A4_LANDSCAPE
        } else {
            Size::new(w + 2.0 * SCHEME_MARGIN, h + 2.0 * SCHEME_MARGIN)
        };
        let map = Transform::translate(-paper.x0, -paper.y0)
            .then(Transform::scale(scale, scale))
            .then(Transform::translate(
                (page_size.w - w * scale) / 2.0,
                (page_size.h - h * scale) / 2.0,
            ));
        for (side, surface) in sides(sheet) {
            let mut items = header(
                input,
                sheet,
                side,
                scale,
                (page_size, SCHEME_MARGIN),
                Words { lang, i18n },
            );
            let style = SideStyle {
                unit: 1.0 / scale,
                fold_numbers: false,
                max_label: 16.0,
            };
            items.push(group(map, side_items(surface, paper, style)));
            pages.push(DrawPage {
                size: page_size,
                items,
            });
        }
    }
    Drawing {
        title: i18n.message(
            lang,
            "proof-scheme-title",
            &[("job", input.job.meta.name.as_str())],
        ),
        pages,
    }
}

// ---------------------------------------------------------------------------------------------
// Folding dummy

/// Where the front and the back of a sheet go on the printer pages.
#[derive(Clone, Copy, Debug)]
struct DummyMaps {
    /// Sheet space of the front to the page.
    front: Transform,
    /// Sheet space of the back (seen facing the viewer) to the page.
    back: Transform,
    /// Scale of the drawing.
    scale: f64,
}

/// Maps front and back of a sheet onto pages of size `page` at one common scale.
///
/// The scale is the largest that fits the sheet in the page minus the margin; the sheet is
/// turned by 90° if that gives a larger one, and never enlarged. The back is mapped so that it
/// lies exactly behind the front when the page is printed duplex over the long edge: a point of
/// the back, seen facing the viewer, is first taken to the front point behind it (the front
/// mirrored in the way the work style turns the sheet), then to the page like a front point,
/// then over the long edge of the page (`x' = width - x` for a portrait page, `y' = height - y`
/// for a landscape page).
fn dummy_maps(sheet: &ImposedSheet, page: Size, margin: f64) -> DummyMaps {
    let paper = sheet.paper_rect;
    let (w, h) = (paper.width().max(1.0), paper.height().max(1.0));
    let room = Size::new(
        (page.w - 2.0 * margin).max(1.0),
        (page.h - 2.0 * margin).max(1.0),
    );
    let upright = (room.w / w).min(room.h / h);
    let turned = (room.w / h).min(room.h / w);
    let rotate = turned > upright;
    let scale = if rotate { turned } else { upright }.min(1.0);
    let to_origin = Transform::translate(-paper.x0, -paper.y0);
    let (fitted, drawn) = if rotate {
        (
            to_origin.then(Transform::quadrant_in_place(Quadrant::R90, Size::new(w, h))),
            Size::new(h, w),
        )
    } else {
        (to_origin, Size::new(w, h))
    };
    let front = fitted
        .then(Transform::scale(scale, scale))
        .then(Transform::translate(
            (page.w - drawn.w * scale) / 2.0,
            (page.h - drawn.h * scale) / 2.0,
        ));
    // The front point behind a point of the back.
    let behind = match sheet.work_style {
        WorkStyle::Perfecting | WorkStyle::WorkAndTumble => {
            Transform::mirror_y(paper.y0 + paper.y1)
        }
        _ => Transform::mirror_x(paper.x0 + paper.x1),
    };
    let long_edge = if page.h >= page.w {
        Transform::mirror_x(page.w)
    } else {
        Transform::mirror_y(page.h)
    };
    DummyMaps {
        front,
        back: behind.then(front).then(long_edge),
        scale,
    }
}

/// The folding dummy: for every sheet, the front and then the back on two consecutive pages of
/// `printer` size (A4 portrait is the usual choice) at one scale, registered for duplex
/// printing over the long edge. Fold lines are dashed and carry the number of their fold; the
/// header shows job, layout, sheet, side and the scale. A sheet without a back of its own (one
/// form for both sides) gets only the front page.
///
/// The drawing of a side is a single group; its transform maps sheet space onto the page.
#[must_use]
pub fn dummy_drawing(input: &ExportInput, printer: Size, lang: Lang, i18n: &I18n) -> Drawing {
    let mut pages = Vec::new();
    for sheet in &input.imposed.sheets {
        let maps = dummy_maps(sheet, printer, DUMMY_MARGIN);
        for (side, surface) in sides(sheet) {
            let mut items = header(
                input,
                sheet,
                side,
                maps.scale,
                (printer, DUMMY_MARGIN),
                Words { lang, i18n },
            );
            let style = SideStyle {
                unit: 1.0 / maps.scale,
                fold_numbers: true,
                max_label: 16.0,
            };
            let map = match side {
                Side::Front => maps.front,
                Side::Back => maps.back,
            };
            items.push(group(map, side_items(surface, sheet.paper_rect, style)));
            pages.push(DrawPage {
                size: printer,
                items,
            });
        }
    }
    Drawing {
        title: i18n.message(
            lang,
            "proof-dummy-title",
            &[("job", input.job.meta.name.as_str())],
        ),
        pages,
    }
}

/// A small picture of one sheet side without header, fitted into `bounds`, for the job report.
/// The page has the size of the scaled paper; its single item is the group that scales sheet
/// space.
#[must_use]
pub(crate) fn small_scheme(surface: &Surface, paper: Rect, bounds: Size) -> DrawPage {
    let (w, h) = (paper.width().max(1.0), paper.height().max(1.0));
    let scale = (bounds.w / w).min(bounds.h / h);
    let map = Transform::translate(-paper.x0, -paper.y0).then(Transform::scale(scale, scale));
    let style = SideStyle {
        unit: 1.0 / scale,
        fold_numbers: false,
        max_label: 9.0,
    };
    DrawPage {
        size: Size::new(w * scale, h * scale),
        items: vec![group(map, side_items(surface, paper, style))],
    }
}
