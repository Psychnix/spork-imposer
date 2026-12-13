// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the panel "Page preview" in the shell (`docs/specs/ui/panels-core.md` 3.9): what it
//! shows for the selected page or slot, and the switches of the outlines.

use egui::{Color32, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spork_geom::{PageBoxes, Rect};
use spork_model::analysis::{PageMeta, PageObjects, SourceMeta};
use spork_model::job::PageKind;
use spork_session::{
    DocId, Exchange, Recording, Request, Response, SelectionItem, Slice, SliceData,
};

use super::core_panel_tests::on_pages;
use super::menu_tests::{select, slot_item};
use super::tests::{recording, recording_with_layout};
use super::*;

fn page_id(n: u128) -> spork_model::PageId {
    spork_model::PageId(uuid::Uuid::from_u128(999 + n))
}

/// The accessible names of the pictures in the panel.
fn pictures(h: &Harness<'static, Shell>) -> Vec<String> {
    h.query_all_by_role(Role::Image)
        .filter_map(|node| node.accesskit_node().label())
        .collect()
}

/// The booklet with the analysis of its source: 16 pages of A5 with a 3 mm bleed box and a trim
/// box, no crop box, and a content area that reaches into the bleed.
pub(super) fn analysed(mut rec: Recording) -> Recording {
    let source = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::Sources { sources },
                ..
            }) => sources.first().map(|s| s.id),
            _ => None,
        })
        .expect("a source");
    let (trim_w, trim_h, bleed) = (419.53, 595.28, 8.504);
    let mut boxes = PageBoxes::media_only(Rect::new(
        0.0,
        0.0,
        trim_w + 4.0 * bleed,
        trim_h + 4.0 * bleed,
    ));
    boxes.bleed = Some(Rect::new(
        bleed,
        bleed,
        trim_w + 3.0 * bleed,
        trim_h + 3.0 * bleed,
    ));
    boxes.trim = Some(Rect::new(
        2.0 * bleed,
        2.0 * bleed,
        trim_w + 2.0 * bleed,
        trim_h + 2.0 * bleed,
    ));
    let page = PageMeta {
        boxes,
        spot_colors: Vec::new(),
        objects: Some(PageObjects {
            content: Some(Rect::new(
                1.5 * bleed,
                1.5 * bleed,
                trim_w + 2.5 * bleed,
                trim_h + 2.5 * bleed,
            )),
            images: Vec::new(),
        }),
    };
    let revision = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice { revision, .. }) => Some(*revision),
            _ => None,
        })
        .unwrap_or(1);
    rec.exchanges.push(Exchange {
        request: Request::GetSlice {
            doc: DocId(1),
            slice: Slice::Analysis { source },
        },
        result: Ok(Response::Slice {
            revision,
            data: SliceData::Analysis {
                source,
                meta: Box::new(SourceMeta {
                    pdf_version: "1.7".into(),
                    pages: vec![page; 16],
                    spot_colors: Vec::new(),
                    spot_alternates: Vec::new(),
                    image: None,
                }),
                report: Box::default(),
            },
        }),
        events: Vec::new(),
    });
    rec
}

/// Selects the page and lets the panel ask for what it needs.
fn show_page(h: &mut Harness<'static, Shell>, probe: &Probe, n: u128) {
    select(h, probe, vec![SelectionItem::Page { id: page_id(n) }]);
    h.run_steps(6);
}

use super::settings_tests::Probe;

#[test]
fn without_a_selection_the_panel_says_what_to_do() {
    let (mut h, _probe) = on_pages(recording("booklet-saddle-16"));
    h.run_steps(6);
    h.get_by_label("Select a page to see it here.");
    assert!(pictures(&h).is_empty());
}

#[test]
fn a_selected_page_is_a_picture_named_by_its_number_and_trim_size() {
    let (mut h, probe) = on_pages(analysed(recording("booklet-saddle-16")));
    h.run_steps(6);
    show_page(&mut h, &probe, 3);
    // Only the picture of the preview has this role.
    assert_eq!(pictures(&h), ["Page 3, 148 × 210 mm"]);
    // The sizes are text: the boxes the file defines, in the unit of the settings.
    h.get_by_label_contains("MediaBox: ");
    h.get_by_label("BleedBox: 154 × 216 mm");
    h.get_by_label("TrimBox: 148 × 210 mm");
    h.get_by_label_contains("Content area: ");
    assert!(
        h.query_by_label_contains("CropBox: ").is_none(),
        "the file defines no crop box"
    );
}

#[test]
fn a_box_the_file_does_not_define_has_a_disabled_switch_and_the_others_toggle() {
    let (mut h, probe) = on_pages(analysed(recording("booklet-saddle-16")));
    h.run_steps(6);
    show_page(&mut h, &probe, 1);
    assert!(h.get_by_label("CropBox").accesskit_node().is_disabled());
    for name in ["MediaBox", "BleedBox", "TrimBox", "Content area"] {
        assert!(
            !h.get_by_label(name).accesskit_node().is_disabled(),
            "{name}"
        );
    }
    let toggled =
        |h: &Harness<'static, Shell>, name: &str| h.get_by_label(name).accesskit_node().toggled();
    assert_eq!(toggled(&h, "TrimBox"), Some(egui::accesskit::Toggled::True));
    h.get_by_label("TrimBox").click();
    h.run_steps(3);
    assert_eq!(
        toggled(&h, "TrimBox"),
        Some(egui::accesskit::Toggled::False)
    );
    // The others stay as they were.
    assert_eq!(
        toggled(&h, "BleedBox"),
        Some(egui::accesskit::Toggled::True)
    );
}

#[test]
fn a_blank_page_and_a_placeholder_are_rectangles_with_a_name() {
    let mut rec = recording("booklet-saddle-16");
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Pages { pages, .. },
            ..
        }) = &mut exchange.result
        {
            pages[1].kind = PageKind::Blank;
            pages[2].kind = PageKind::Placeholder {
                size: spork_geom::Size::new(
                    spork_geom::Length::mm(100.0),
                    spork_geom::Length::mm(150.0),
                ),
            };
        }
    }
    let (mut h, probe) = on_pages(rec);
    h.run_steps(6);
    show_page(&mut h, &probe, 2);
    assert_eq!(pictures(&h), ["Blank page 2"]);
    show_page(&mut h, &probe, 3);
    assert_eq!(pictures(&h), ["Placeholder page 3, 100 × 150 mm"]);
    h.get_by_label("100 × 150 mm");
}

#[test]
fn the_page_in_a_selected_slot_is_shown() {
    let (mut h, probe) = on_pages(analysed(recording_with_layout("booklet-saddle-16")));
    h.run_steps(6);
    // The page that the sheet places in front slot 0.
    let slot = slot_item(&h, 0);
    let expected = {
        let state = h.state().connection.state();
        let store = state.store_of(DocId(1)).expect("a store");
        let SelectionItem::Slot { layout, .. } = &slot else {
            unreachable!()
        };
        let entry = store
            .get(&Slice::Sheet {
                layout: *layout,
                index: 0,
            })
            .expect("the sheet is there");
        let Some(SliceData::Sheet { sheet, .. }) = &entry.data else {
            panic!("a sheet");
        };
        sheet.front.placements[0]
            .logical_page
            .expect("a page in slot 0")
    };
    select(&mut h, &probe, vec![slot]);
    h.run_steps(6);
    let number = expected.0.as_u128() - 999;
    assert_eq!(
        pictures(&h),
        [format!("Page {number}, 148 × 210 mm")],
        "{:?}",
        probe.requests()
    );
}

/// The booklet whose front slot 0 holds a blank page: the page of the slot is blank, and the
/// slot is `trim` wide and high on the sheet with its head to `head`.
fn blank_in_slot_zero(trim: (f64, f64), head: spork_geom::Quadrant) -> Recording {
    let mut rec = analysed(recording_with_layout("booklet-saddle-16"));
    let mut blank = None;
    for exchange in &mut rec.exchanges {
        let Request::GetSlice {
            slice: Slice::Sheet { index: 0, .. },
            ..
        } = &exchange.request
        else {
            continue;
        };
        if let Ok(Response::Slice {
            data: SliceData::Sheet { sheet, .. },
            ..
        }) = &mut exchange.result
        {
            let placement = &mut sheet.front.placements[0];
            placement.trim_rect = Rect::new(0.0, 0.0, trim.0, trim.1);
            placement.head = head;
            blank = placement.logical_page;
        }
    }
    let blank = blank.expect("a page in slot 0");
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Pages { pages, .. },
            ..
        }) = &mut exchange.result
        {
            for page in pages.iter_mut().filter(|p| p.id == blank) {
                page.kind = PageKind::Blank;
            }
        }
    }
    rec
}

/// The sizes of the white rectangles drawn: the sheet of paper of a blank page is one.
fn white_rects(h: &Harness<'static, Shell>) -> Vec<(f32, f32)> {
    fn collect(shape: &egui::Shape, out: &mut Vec<(f32, f32)>) {
        match shape {
            egui::Shape::Rect(r) if r.fill == Color32::WHITE => {
                out.push((r.rect.width(), r.rect.height()));
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        collect(&clipped.shape, &mut out);
    }
    out
}

/// The shape of the page the panel draws for the page or slot picked: the width over the height
/// of the one white rectangle that has `aspect`, within a hair; `None` when there is none.
fn drawn_with_aspect(h: &Harness<'static, Shell>, aspect: f32) -> Option<(f32, f32)> {
    white_rects(h)
        .into_iter()
        .find(|(w, h)| (w / h - aspect).abs() < 0.01)
}

#[test]
fn a_blank_page_in_a_slot_is_as_large_as_the_slot() {
    // A slot of 300 × 100 pt: the blank page is drawn three times as wide as high, not in the
    // shape of an A4 sheet, which a blank page picked from the pool has.
    let (mut h, probe) = on_pages(blank_in_slot_zero((300.0, 100.0), spork_geom::Quadrant::R0));
    h.run_steps(6);
    let slot = slot_item(&h, 0);
    select(&mut h, &probe, vec![slot]);
    h.run_steps(8);
    assert!(
        pictures(&h)[0].starts_with("Blank page"),
        "{:?}",
        pictures(&h)
    );
    assert!(
        drawn_with_aspect(&h, 3.0).is_some(),
        "{:?}",
        white_rects(&h)
    );
}

#[test]
fn a_blank_page_whose_head_points_sideways_stands_on_its_side_in_the_slot() {
    // The slot is 300 pt wide and 100 pt high on the sheet, and the page in it lies on its side:
    // the page itself is 100 pt wide and 300 pt high.
    let (mut h, probe) = on_pages(blank_in_slot_zero(
        (300.0, 100.0),
        spork_geom::Quadrant::R90,
    ));
    h.run_steps(6);
    let slot = slot_item(&h, 0);
    select(&mut h, &probe, vec![slot]);
    h.run_steps(8);
    assert!(
        drawn_with_aspect(&h, 1.0 / 3.0).is_some(),
        "{:?}",
        white_rects(&h)
    );
    assert!(
        drawn_with_aspect(&h, 3.0).is_none(),
        "{:?}",
        white_rects(&h)
    );
}
