// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the Pages panel in the shell (`docs/specs/ui/panels-core.md` 3.10): what the tiles
//! say, how the range field selects, and which commands reordering sends.

use egui::{Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spork_i18n::Lang;
use spork_model::PageId;
use spork_model::job::{LogicalPage, PageAdjust, PageKind, SpreadHalf};
use spork_session::{
    Command, DocId, Exchange, Recording, Request, Response, SelectMode, SelectionItem, Settings,
    Slice, SliceData, ViewChange,
};

use super::core_panel_tests::{on_pages, open_pages, source};
use super::menu_tests::select;
use super::settings_tests::{Probe, rig_on};
use super::tests::recording;
use super::*;

pub(super) fn page_id(n: u128) -> PageId {
    PageId(uuid::Uuid::from_u128(n))
}

/// The accessible names of all tiles in view.
fn tiles(h: &Harness<'static, Shell>) -> Vec<String> {
    h.query_all_by_role(Role::GridCell)
        .filter_map(|node| node.accesskit_node().label())
        .collect()
}

/// The recording of the large job with the two chunks of the pool the panel asks for: the
/// fixture holds only windows of 60 pages.
pub(super) fn large() -> Recording {
    large_with(&[0, 1000])
}

/// The large job with only the chunks of the pool that start at `starts`; the session answers
/// a request for any other with an error, so that chunk never comes.
pub(super) fn large_with(starts: &[u32]) -> Recording {
    let mut rec = recording("large-500-sheets");
    for &start in starts {
        rec.exchanges.push(Exchange {
            request: Request::GetSlice {
                doc: DocId(1),
                slice: Slice::Pages { start, count: 1000 },
            },
            result: Ok(Response::Slice {
                revision: 1,
                data: SliceData::Pages {
                    total: 2000,
                    start,
                    pages: (start..start + 1000)
                        .map(|index| LogicalPage {
                            id: page_id(u128::from(1000 + index)),
                            kind: PageKind::Content {
                                source: source(1),
                                page_index: index,
                            },
                            label: None,
                            adjust: PageAdjust::default(),
                        })
                        .collect(),
                },
            }),
            events: Vec::new(),
        });
    }
    rec
}

fn selects(probe: &Probe) -> Vec<(Vec<PageId>, SelectMode)> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::UpdateView {
                change: ViewChange::Select { items, mode },
                ..
            } => Some((
                items
                    .into_iter()
                    .filter_map(|item| match item {
                        SelectionItem::Page { id } => Some(id),
                        _ => None,
                    })
                    .collect(),
                mode,
            )),
            _ => None,
        })
        .collect()
}

fn dispatched(probe: &Probe) -> Vec<Command> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::Dispatch { command, .. } => Some(command),
            _ => None,
        })
        .collect()
}

#[test]
fn the_booklet_shows_its_16_pages_in_the_part_with_the_source_and_a_tick() {
    let (mut h, _probe) = on_pages(recording("booklet-saddle-16"));
    h.run_steps(6);
    let names = tiles(&h);
    assert!(
        names.contains(&"Page 1 in the job, source page 1 from source.pdf".to_owned()),
        "{names:?}"
    );
    h.get_by_role_and_label(Role::Heading, "Inhalt · 16 pages");
}

/// The id of page `n` (from 1) of the recordings: their pages count up from 1,000.
fn nth(n: u128) -> PageId {
    page_id(999 + n)
}

/// Replaces the text of the range field.
fn set_range(h: &mut Harness<'static, Shell>, text: &str) {
    h.get_by_label("Range").focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.key_press(Key::Backspace);
    h.run_steps(2);
    h.get_by_label("Range").type_text(text);
    h.run_steps(3);
}

#[test]
fn range_expressions_count_the_pages_and_enter_selects_them_in_the_order_of_the_text() {
    let (mut h, probe) = on_pages(recording("booklet-saddle-16"));
    h.run_steps(6);
    for (text, count) in [
        ("1-8, 13", 9),
        ("even", 8),
        ("1-n/2", 8),
        ("1, n", 2),
        ("1-n:4", 4),
        ("(n-1)-n", 2),
    ] {
        set_range(&mut h, text);
        h.get_by_label(&format!("{count} pages"));
    }
    set_range(&mut h, "13, 2-3, 1");
    probe.clear();
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(
        selects(&probe),
        vec![(vec![nth(13), nth(2), nth(3), nth(1)], SelectMode::Replace)]
    );
    // `Shift+Enter` adds to the selection.
    probe.clear();
    set_range(&mut h, "1, n");
    probe.clear();
    h.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    h.run_steps(3);
    assert_eq!(
        selects(&probe),
        vec![(vec![nth(1), nth(16)], SelectMode::Add)]
    );
}

#[test]
fn an_open_range_shows_the_place_of_the_error_and_leaves_the_selection_alone() {
    let (mut h, probe) = on_pages(recording("booklet-saddle-16"));
    h.run_steps(6);
    set_range(&mut h, "1-");
    h.get_by_label_contains("At ");
    probe.clear();
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(selects(&probe).is_empty(), "{:?}", probe.requests());
}

#[test]
fn a_page_with_a_finding_names_it_after_the_source_page() {
    let (mut h, _probe) = on_pages(recording("issues"));
    h.run_steps(6);
    let names = tiles(&h);
    assert!(
        names
            .iter()
            .any(|name| name
                .starts_with("Page 1 in the job, source page 1 from source.pdf, warning: ")),
        "{names:?}"
    );
}

#[test]
fn split_spreads_carry_the_badge_of_their_half() {
    // The recording holds the pages after the split but without the halves: the two halves of
    // the first spread are marked here.
    let mut rec = recording("spreads-split");
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Pages { pages, .. },
            ..
        }) = &mut exchange.result
        {
            for (page, half) in pages.iter_mut().zip([SpreadHalf::Left, SpreadHalf::Right]) {
                page.adjust.spread_half = Some(half);
            }
        }
    }
    let (mut h, _probe) = on_pages(rec);
    h.run_steps(6);
    let names = tiles(&h);
    let halves: Vec<_> = names
        .iter()
        .filter(|name| name.contains("spread half"))
        .collect();
    assert_eq!(halves.len(), 2, "{names:?}");
    assert!(names[0].contains("spread half"), "{names:?}");
    assert!(!names[2].contains("spread half"), "{names:?}");
}

#[test]
fn move_to_sends_one_change_and_focuses_the_moved_page() {
    let (mut h, probe) = rig_on(large(), Lang::En, Settings::default());
    small_tiles(&h);
    open_pages(&mut h);
    probe.clear();
    h.run_steps(8);
    h.get_by_label_contains("Page 11 in the job").click();
    h.run_steps(3);
    // The session says the page is selected; the menu works on the selection.
    select(&mut h, &probe, vec![SelectionItem::Page { id: nth(11) }]);
    h.get_by_label_contains("Page 11 in the job")
        .click_secondary();
    h.run_steps(3);
    h.get_by_label("Move to …").click();
    h.run_steps(3);
    probe.clear();
    h.get_by_label("Target position").focus();
    h.run_steps(2);
    h.get_by_label("Target position").type_text("5");
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(4);
    let changes = dispatched(&probe);
    assert_eq!(changes.len(), 1, "{changes:?}");
    let Command::SetPartPages { pages, .. } = &changes[0] else {
        panic!("{:?}", changes[0]);
    };
    assert_eq!(pages[4], nth(11));
    assert_eq!(pages[5], nth(5));
    assert_eq!(pages.len(), 2000);
    assert!(
        h.get_by_label_contains("Page 11 in the job")
            .accesskit_node()
            .is_focused()
    );
}

/// The windows of the pool that were asked for, as (start, count).
fn pool_requests(probe: &Probe) -> Vec<(u32, u32)> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::GetSlice {
                slice: Slice::Pages { start, count },
                ..
            } => Some((start, count)),
            _ => None,
        })
        .collect()
}

/// Shows the pool in the order of the job, without sections.
fn ungrouped(h: &mut Harness<'static, Shell>) {
    h.get_by_label("Group by").click();
    h.run_steps(3);
    h.get_by_label("None").click();
    h.run_steps(4);
}

#[test]
fn nothing_asks_for_more_than_a_thousand_pages_and_the_end_of_the_pool_is_loaded_when_it_is_reached()
 {
    let (mut h, probe) = rig_on(large(), Lang::En, Settings::default());
    open_pages(&mut h);
    h.run_steps(8);
    ungrouped(&mut h);
    h.get_by_label_contains("Page 1 in the job").click();
    h.run_steps(2);
    h.key_press(Key::End);
    h.run_steps(8);
    let names = tiles(&h);
    assert!(
        names
            .iter()
            .any(|name| name.starts_with("Page 2000 in the job, source page 2000 from")),
        "{names:?}"
    );
    let asked = pool_requests(&probe);
    assert!(!asked.is_empty());
    assert!(asked.iter().all(|(_, count)| *count <= 1000), "{asked:?}");
    assert!(asked.iter().any(|(start, _)| *start == 1000), "{asked:?}");
}

#[test]
fn pages_dragged_before_the_first_page_move_to_position_0() {
    let (mut h, probe) = on_pages(recording("booklet-saddle-16"));
    h.run_steps(6);
    ungrouped(&mut h);
    let third = h.get_by_label_contains("Page 3 in the job").rect();
    let first = h.get_by_label_contains("Page 1 in the job").rect();
    probe.clear();
    h.hover_at(third.center());
    h.run_steps(2);
    h.drag_at(third.center());
    h.run_steps(2);
    // The pointer leaves the tile: the drag starts.
    h.hover_at(first.center());
    h.run_steps(2);
    h.hover_at(first.left_center() + egui::vec2(6.0, 0.0));
    h.run_steps(2);
    h.drop_at(first.left_center() + egui::vec2(6.0, 0.0));
    h.run_steps(4);
    assert_eq!(
        dispatched(&probe),
        vec![Command::MovePages {
            pages: vec![nth(3)],
            to: 0
        }]
    );
}

/// The requests of a transaction that were sent, as a word each.
fn transaction(probe: &Probe) -> Vec<&'static str> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::BeginTx { .. } => Some("begin"),
            Request::Dispatch { .. } => Some("dispatch"),
            Request::CommitTx { .. } => Some("commit"),
            _ => None,
        })
        .collect()
}

/// Two moves that belong together, the way a move into another part is sent.
fn two_moves() -> Vec<Request> {
    let doc = DocId(1);
    let mut chain = vec![Request::BeginTx {
        doc,
        label: None,
        if_revision: None,
    }];
    for to in [0, 1] {
        chain.push(Request::Dispatch {
            doc,
            command: Command::MovePages {
                pages: vec![nth(3)],
                to,
            },
            if_revision: None,
        });
    }
    chain.push(Request::CommitTx { doc });
    chain
}

#[test]
fn a_chain_of_requests_goes_out_in_order_once_the_session_accepted_its_begin() {
    let (mut h, probe) = on_pages(recording("booklet-saddle-16"));
    h.run_steps(4);
    probe.clear();
    let ctx = h.ctx.clone();
    h.state_mut()
        .apply(&ctx, Out::Chain(two_moves()), &Facts::default());
    h.run_steps(4);
    assert_eq!(
        transaction(&probe),
        ["begin", "dispatch", "dispatch", "commit"]
    );
}

#[test]
fn a_chain_whose_begin_is_refused_changes_nothing_and_the_refusal_is_reported() {
    let (mut h, probe) = on_pages(recording("booklet-saddle-16"));
    h.run_steps(4);
    probe.clear();
    probe.refuse_begin_tx();
    let ctx = h.ctx.clone();
    h.state_mut()
        .apply(&ctx, Out::Chain(two_moves()), &Facts::default());
    h.run_steps(4);
    assert_eq!(
        transaction(&probe),
        ["begin"],
        "nothing goes out behind a begin the session refused"
    );
    assert!(
        h.query_by_label_contains("The job has changed in the meantime")
            .is_some(),
        "the refusal is shown to the user"
    );
}

/// Page 11 and a page of the second chunk of the pool, which the plain pool does not load: what
/// "select all" holds in a job of 2,000 pages while only the first chunk is in view.
fn far_selection() -> Vec<SelectionItem> {
    vec![
        SelectionItem::Page { id: nth(11) },
        SelectionItem::Page { id: nth(1500) },
    ]
}

/// The large job as the plain list of its pages: without products there are no parts, so the
/// panel shows the pool as it is and loads only what is in view. `starts` are the chunks of the
/// pool the session can deliver.
fn plain_pool(starts: &[u32]) -> Recording {
    let mut rec = large_with(starts);
    rec.exchanges.retain(|exchange| {
        !matches!(
            exchange.request,
            Request::GetSlice {
                slice: Slice::Products,
                ..
            }
        )
    });
    rec
}

/// The plain pool with the far selection made, the first chunk only in view.
/// Tiles of 112 points in the workspace "Seiten" (it starts with 160), so that page 11 is in view.
fn small_tiles(h: &Harness<'static, Shell>) {
    crate::panels::pages::seed_tiles(&h.ctx, DocId(1), "pages", 112.0);
}

fn far_selected(rec: Recording) -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    small_tiles(&h);
    open_pages(&mut h);
    h.run_steps(8);
    assert!(
        !pool_requests(&probe)
            .iter()
            .any(|(start, _)| *start == 1000),
        "the second chunk is not wanted before the selection reaches it: {:?}",
        pool_requests(&probe)
    );
    h.get_by_label_contains("Page 11 in the job").click();
    h.run_steps(2);
    select(&mut h, &probe, far_selection());
    h.run_steps(6);
    (h, probe)
}

#[test]
fn a_selection_that_reaches_pages_not_loaded_loads_them_and_the_keys_move_all_of_it() {
    let (mut h, probe) = far_selected(plain_pool(&[0, 1000]));
    assert!(
        pool_requests(&probe)
            .iter()
            .any(|(start, _)| *start == 1000),
        "{:?}",
        pool_requests(&probe)
    );
    probe.clear();
    h.key_press_modifiers(Modifiers::ALT, Key::ArrowDown);
    h.run_steps(4);
    // Page 11 one place on, the far page after it: both moved, in the order of the display. (The
    // key also gets to the move: `Alt` held does not make it the plain arrow of the walk.)
    assert_eq!(
        dispatched(&probe),
        vec![Command::MovePages {
            pages: vec![nth(11), nth(1500)],
            to: 11
        }]
    );
}

#[test]
fn a_drag_of_the_selection_carries_the_pages_that_were_not_loaded_when_it_was_made() {
    let (mut h, probe) = far_selected(plain_pool(&[0, 1000]));
    let third = h.get_by_label_contains("Page 11 in the job").rect();
    let first = h.get_by_label_contains("Page 1 in the job").rect();
    probe.clear();
    h.hover_at(third.center());
    h.run_steps(2);
    h.drag_at(third.center());
    h.run_steps(2);
    h.hover_at(first.center());
    h.run_steps(2);
    h.hover_at(first.left_center() + egui::vec2(6.0, 0.0));
    h.run_steps(2);
    h.drop_at(first.left_center() + egui::vec2(6.0, 0.0));
    h.run_steps(4);
    assert_eq!(
        dispatched(&probe),
        vec![Command::MovePages {
            pages: vec![nth(11), nth(1500)],
            to: 0
        }]
    );
}

#[test]
fn while_pages_of_the_selection_are_not_loaded_nothing_moves_and_the_panel_says_so() {
    // The second chunk never comes: the selection stays incomplete.
    let (mut h, probe) = far_selected(plain_pool(&[0]));
    probe.clear();
    h.key_press_modifiers(Modifiers::ALT, Key::ArrowDown);
    h.run_steps(4);
    assert_eq!(dispatched(&probe), Vec::new());
    h.get_by_label_contains("not fully loaded yet");
    // A drag does not start either: it would carry only the pages that are there.
    let third = h.get_by_label_contains("Page 11 in the job").rect();
    let first = h.get_by_label_contains("Page 1 in the job").rect();
    h.hover_at(third.center());
    h.run_steps(2);
    h.drag_at(third.center());
    h.run_steps(2);
    h.hover_at(first.center());
    h.run_steps(2);
    h.hover_at(first.left_center() + egui::vec2(6.0, 0.0));
    h.run_steps(2);
    h.drop_at(first.left_center() + egui::vec2(6.0, 0.0));
    h.run_steps(4);
    assert_eq!(dispatched(&probe), Vec::new());
}

#[test]
fn the_two_halves_of_a_split_spread_show_their_own_half_of_the_source_image() {
    use crate::panels::pages::model::Model;
    use crate::panels::pages::shown_part;
    use crate::render::service::Region;
    let mut rec = preview_panel_tests::analysed(recording("spreads-split"));
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Pages { pages, .. },
            ..
        }) = &mut exchange.result
        {
            for (page, half) in pages.iter_mut().zip([SpreadHalf::Left, SpreadHalf::Right]) {
                page.adjust.spread_half = Some(half);
            }
        }
    }
    let (mut h, _probe) = on_pages(rec);
    h.run_steps(6);
    let store = h
        .state()
        .connection
        .state()
        .store_of(DocId(1))
        .expect("the store of the job");
    let model = Model::of(store).expect("the pool is there");
    let part_of = |n: u128| {
        let page = model.page(nth(n)).expect("the page is loaded");
        shown_part(&model, page).expect("the analysis of the source is there")
    };
    let (left, right) = (part_of(1), part_of(2));
    let near = |a: Region, b: [f64; 4]| {
        [(a.x0, b[0]), (a.y0, b[1]), (a.x1, b[2]), (a.y1, b[3])]
            .iter()
            .all(|(x, y)| (x - y).abs() < 1e-9)
    };
    assert!(near(left.of, [0.0, 0.0, 0.5, 1.0]), "{:?}", left.of);
    assert!(near(right.of, [0.5, 0.0, 1.0, 1.0]), "{:?}", right.of);
    // The halves are half as wide as the page and as high; asking for the picture of a half
    // takes the edge the whole image would need to make the half as long as the tile wants.
    assert!((left.size.0 - right.size.0).abs() < 1e-6 && (left.size.1 - right.size.1).abs() < 1e-6);
    let whole = part_of(3);
    assert_eq!(whole.of, Region::WHOLE);
    assert!(
        (left.size.0 * 2.0 - whole.size.0).abs() < 1e-6,
        "{left:?} {whole:?}"
    );
    assert!((left.size.1 - whole.size.1).abs() < 1e-6);
    assert!(
        (left.widen * left.size.0.max(left.size.1) - whole.size.0.max(whole.size.1)).abs() < 1e-6,
        "{left:?} {whole:?}"
    );
}

#[test]
fn the_format_of_a_page_is_the_size_of_the_page_as_it_is_placed() {
    use crate::panels::pages::model::{Format, Model};
    use spork_geom::Quadrant;
    use spork_model::job::BoxChoice;
    let mut rec = preview_panel_tests::analysed(recording("spreads-split"));
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Pages { pages, .. },
            ..
        }) = &mut exchange.result
        {
            // 1: as it is; 2: cut at the media box; 3: turned; 4: the left half of a spread.
            pages[1].adjust.trim_source = BoxChoice::Media;
            pages[2].adjust.rotate = Quadrant::R90;
            pages[3].adjust.spread_half = Some(SpreadHalf::Left);
        }
    }
    let (mut h, _probe) = on_pages(rec);
    h.run_steps(6);
    let store = h
        .state()
        .connection
        .state()
        .store_of(DocId(1))
        .expect("the store of the job");
    let model = Model::of(store).expect("the pool is there");
    let format = |n: u128| {
        let page = model.page(nth(n)).expect("the page is loaded");
        model
            .format_of(page)
            .expect("the analysis of the source is there")
    };
    // The analysed source: a trim box of 419.53 × 595.28 pt inside a media box that reaches
    // 17.008 pt further on every side (453.546 × 629.296 pt).
    assert_eq!(format(1), Format(4195, 5953));
    assert_eq!(format(2), Format(4535, 6293), "the media box is the trim");
    assert_eq!(
        format(3),
        Format(5953, 4195),
        "a page turned by a quarter is turned"
    );
    assert_eq!(
        format(4),
        Format(2098, 5953),
        "a half of the spread is half as wide"
    );
}
