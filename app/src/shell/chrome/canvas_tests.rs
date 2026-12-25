// SPDX-License-Identifier: GPL-3.0-or-later

//! The header line of the canvas in the shell: what its controls ask of the session and what
//! they change in the window (spec `canvas.md` 1).

use egui::{Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spork_i18n::Lang;
use spork_session::{DocId, Request, Settings, ViewChange};

use super::settings_tests::{
    Probe, click, rig, rig_in_workspace, rig_in_workspace_without, rig_on,
};
use super::tests::{doc, harness, recording, recording_with_layout, shell_from, wide};
use super::*;

/// The shell of the booklet with a few frames behind it, so that the slices are there.
fn shown() -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig(Lang::En, Settings::default(), true);
    h.run_steps(6);
    probe.clear();
    (h, probe)
}

fn step(delta: i32) -> Request {
    Request::UpdateView {
        doc: DocId(1),
        change: ViewChange::StepSheet { delta },
    }
}

#[test]
fn the_header_names_the_place_of_the_sheet() {
    let (h, _) = shown();
    // "Sheet [1] / 2": the booklet has two sheets and the first one is shown.
    assert!(
        h.query_by_role_and_label(Role::TextInput, "Sheet")
            .is_some()
    );
    assert!(h.query_by_label("/ 2").is_some());
}

#[test]
fn the_arrows_run_the_commands_of_the_menu() {
    let (mut h, probe) = shown();
    click(&mut h, Role::Button, "›");
    assert!(
        probe.requests().contains(&step(1)),
        "{:?}",
        probe.requests()
    );
    // On the first sheet there is no way back.
    let back = h.get_by_role_and_label(Role::Button, "‹");
    assert!(back.accesskit_node().is_disabled());
}

#[test]
fn a_typed_sheet_number_shows_that_sheet() {
    let (mut h, probe) = shown();
    let field = h.get_by_role_and_label(Role::TextInput, "Sheet");
    field.click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_role_and_label(Role::TextInput, "Sheet")
        .type_text("2");
    h.key_press(Key::Enter);
    h.run_steps(4);
    let shown = probe.requests().into_iter().find_map(|r| match r {
        Request::UpdateView {
            change: ViewChange::Show { sheet, .. },
            ..
        } => Some(sheet),
        _ => None,
    });
    assert_eq!(shown, Some(1), "{:?}", probe.requests());
}

#[test]
fn the_view_mode_list_runs_the_mode_command() {
    let (mut h, _) = shown();
    // The window starts in sheet mode; choosing another one changes the window, not the session.
    click(&mut h, Role::ComboBox, "View mode");
    click(&mut h, Role::Button, "Overview");
    let canvas = h.state().canvases.get(&(None, DocId(1))).expect("a canvas");
    assert_eq!(canvas.view.mode, canvas::Mode::Overview);
}

#[test]
fn the_overlay_preset_list_takes_the_overlays_of_the_preset() {
    let (mut h, _) = shown();
    click(&mut h, Role::ComboBox, "Overlays");
    click(&mut h, Role::Button, "Minimal");
    let canvas = h.state().canvases.get(&(None, DocId(1))).expect("a canvas");
    assert_eq!(
        canvas.view.overlays,
        canvas::Overlays::preset(canvas::Preset::Minimal)
    );
}

#[test]
fn the_status_bar_says_when_page_images_cannot_be_shown() {
    // The tests have no render workers.
    let shell = shell_from(
        recording_with_layout("booklet-saddle-16"),
        &[doc(1, Some("/jobs/booklet.spork"), false, false)],
        Lang::En,
    );
    let h = harness(shell, wide());
    assert!(h.state().canvas.images_unavailable);
    assert!(
        h.query_all_by_label_contains("Page images unavailable")
            .next()
            .is_some()
    );
}

#[test]
fn the_imposition_pattern_reads_the_pages_and_asks_for_no_images() {
    // The workspace "Marks" has the canvas but not the Pages panel, which would ask for the pool
    // of pages by itself. Its Inspector reads the pages as well, so the test leaves it out.
    let (mut h, probe) = rig_in_workspace_without(
        recording_with_layout("booklet-saddle-16"),
        "marks",
        &[PanelId::Inspector],
    );
    h.run_steps(6);
    probe.clear();
    // In sheet mode the tests have no workers, so the status bar says no images can be shown.
    assert!(h.state().canvas.images_unavailable);
    h.state_mut()
        .canvases
        .get_mut(&(None, DocId(1)))
        .expect("a canvas")
        .view
        .mode = canvas::Mode::Scheme;
    h.run_steps(6);
    // The pattern is drawn from the sheet and the pages alone: nothing of it needs images.
    assert!(!h.state().canvas.images_unavailable);
    let pool = Request::GetSlice {
        doc: DocId(1),
        slice: canvas::scenes::pool(),
    };
    assert!(probe.requests().contains(&pool), "{:?}", probe.requests());
}

/// The window of the first document, to look at or to change.
fn window<'a>(h: &'a mut Harness<'static, Shell>) -> &'a mut Canvas {
    h.state_mut()
        .canvases
        .get_mut(&(None, DocId(1)))
        .expect("a canvas")
}

/// The numbers of the sheets that were asked for, with their layout.
fn sheets_asked(probe: &Probe) -> Vec<u32> {
    let mut asked: Vec<u32> = probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::GetSlice {
                slice: Slice::Sheet { index, .. },
                ..
            } => Some(index),
            _ => None,
        })
        .collect();
    asked.sort_unstable();
    asked.dedup();
    asked
}

/// A click of the primary button at `at`; with `twice` two clicks in a row, which egui counts as
/// a double click (or, after an earlier click, as a triple one). The harness takes a quarter of a
/// second for each frame and a press and a release never share one, so the time that makes two
/// clicks a double click is widened.
fn click_at(h: &mut Harness<'static, Shell>, at: egui::Pos2, twice: bool) {
    h.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 2.0);
    h.event(egui::Event::PointerMoved(at));
    h.run_steps(2);
    for _ in 0..if twice { 2 } else { 1 } {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
    }
    h.run_steps(4);
}

#[test]
fn the_overview_asks_only_for_the_sheets_on_the_screen() {
    let (mut h, probe) = rig_on(recording("large-500-sheets"), Lang::En, Settings::default());
    h.run_steps(6);
    window(&mut h).view.mode = canvas::Mode::Overview;
    h.run_steps(8);
    // The first rows of 500 sheets: a few sheets, nowhere near all of them. The sheet strip of
    // the workspace asks for the first sheets too, so the log is not cleared before this.
    let asked = sheets_asked(&probe);
    assert!(
        (1..=canvas::overview::MAX_CELLS).contains(&asked.len()),
        "{asked:?}"
    );
    assert!(asked.iter().all(|index| *index < 64), "{asked:?}");
    assert!(
        window(&mut h).overview.wanted.len() <= canvas::overview::MAX_CELLS + 8,
        "sheets and the analyses of their sources"
    );

    // Scrolled to the end, the last sheets are asked for, still a few at a time.
    probe.clear();
    if let Some(viewport) = window(&mut h).overview.viewport_mut() {
        viewport.pan_by(0.0, -1.0e9);
    }
    h.run_steps(8);
    let asked = sheets_asked(&probe);
    assert!(asked.contains(&499), "{asked:?}");
    assert!(asked.len() <= canvas::overview::MAX_CELLS, "{asked:?}");
    assert!(asked.iter().all(|index| *index > 400), "{asked:?}");
}

#[test]
fn a_click_on_a_cell_shows_its_sheet_and_a_double_click_also_opens_sheet_mode() {
    let (mut h, probe) = rig_on(recording("large-500-sheets"), Lang::En, Settings::default());
    h.run_steps(6);
    window(&mut h).view.mode = canvas::Mode::Overview;
    h.run_steps(8);
    let shows = |probe: &Probe, wanted: u32| {
        probe.requests().iter().any(|r| {
            matches!(
                r,
                Request::UpdateView {
                    doc: DocId(1),
                    change: ViewChange::Show {
                        sheet,
                        side: spork_geom::Side::Front,
                        ..
                    },
                } if *sheet == wanted
            )
        })
    };

    // One click: the sheet is shown, the window stays an overview.
    let cell = window(&mut h).overview.cell_rect(1).expect("a cell");
    probe.clear();
    click_at(&mut h, cell.center(), false);
    assert!(shows(&probe, 1), "{:?}", probe.requests());
    assert_eq!(window(&mut h).view.mode, canvas::Mode::Overview);

    // A double click does the same and goes to sheet mode.
    let cell = window(&mut h).overview.cell_rect(2).expect("a cell");
    probe.clear();
    click_at(&mut h, cell.center(), true);
    assert!(shows(&probe, 2), "{:?}", probe.requests());
    assert_eq!(window(&mut h).view.mode, canvas::Mode::Sheet);

    // The gap between two cells is not a cell.
    window(&mut h).view.mode = canvas::Mode::Overview;
    h.run_steps(6);
    let (a, b) = (
        window(&mut h).overview.cell_rect(0).expect("a cell"),
        window(&mut h).overview.cell_rect(1).expect("a cell"),
    );
    probe.clear();
    click_at(
        &mut h,
        egui::pos2(f32::midpoint(a.max.x, b.min.x), a.center().y),
        false,
    );
    assert!(
        !probe
            .requests()
            .iter()
            .any(|r| matches!(r, Request::UpdateView { .. })),
        "{:?}",
        probe.requests()
    );
}

/// The booklet with an answer to `locate_pages` for its first page: it sits on the back of the
/// second sheet. Returns the recording, that page and the layout.
fn booklet_that_locates_its_first_page() -> (spork_session::Recording, spork_model::PageId) {
    use spork_geom::Side;
    use spork_model::layout::SlotKey;
    use spork_session::{Exchange, PageLocations, PagePlace, SliceData};

    let mut rec = recording("booklet-saddle-16");
    let page = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::Pages { pages, .. },
                ..
            }) => pages.first().map(|p| p.id),
            _ => None,
        })
        .expect("the pages of the booklet");
    let layout = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::View { view }) => view.active_layout,
            _ => None,
        })
        .expect("the view of the booklet");
    rec.exchanges.push(Exchange {
        request: Request::LocatePages {
            doc: DocId(1),
            pages: vec![page],
        },
        result: Ok(Response::PageLocations {
            revision: 1,
            pages: vec![PageLocations {
                page,
                places: vec![PagePlace {
                    layout,
                    sheet: 1,
                    slot: SlotKey {
                        side: Side::Back,
                        index: 2,
                    },
                }],
            }],
        }),
        events: Vec::new(),
    });
    (rec, page)
}

#[test]
fn a_click_on_a_page_of_the_reader_selects_it_and_a_double_click_shows_its_sheet() {
    let (rec, page) = booklet_that_locates_its_first_page();
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    h.run_steps(6);
    window(&mut h).view.mode = canvas::Mode::Reader;
    h.run_steps(8);
    let at = window(&mut h)
        .reader
        .page_rect(page)
        .expect("page 1 is on the screen")
        .center();

    // One click selects the page and nothing else happens.
    probe.clear();
    click_at(&mut h, at, false);
    let selects = Request::UpdateView {
        doc: DocId(1),
        change: ViewChange::Select {
            items: vec![spork_session::SelectionItem::Page { id: page }],
            mode: spork_session::SelectMode::Replace,
        },
    };
    assert!(
        probe.requests().contains(&selects),
        "{:?}",
        probe.requests()
    );
    assert_eq!(window(&mut h).view.mode, canvas::Mode::Reader);

    // A double click asks where the page is and shows that sheet, in sheet mode.
    probe.clear();
    click_at(&mut h, at, true);
    let locates = Request::LocatePages {
        doc: DocId(1),
        pages: vec![page],
    };
    assert!(
        probe.requests().contains(&locates),
        "{:?}",
        probe.requests()
    );
    let shows = probe.requests().into_iter().any(|r| {
        matches!(
            r,
            Request::UpdateView {
                change: ViewChange::Show {
                    sheet: 1,
                    side: spork_geom::Side::Back,
                    ..
                },
                ..
            }
        )
    });
    assert!(shows, "{:?}", probe.requests());
    assert_eq!(window(&mut h).view.mode, canvas::Mode::Sheet);
}

#[test]
fn a_page_of_another_shape_keeps_its_shape_in_the_reader() {
    use spork_geom::{Length, Size};
    use spork_model::job::PageKind;
    use spork_session::SliceData;

    // The first page of the booklet is a wide placeholder and the second a tall one (the sizes
    // of the other pages are not known in the test), so the place every page has, the one of
    // the largest, is as tall as it is wide and the wide page is shorter than its place.
    let mut rec = recording("booklet-saddle-16");
    let mut wide = None;
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Pages { pages, .. },
            ..
        }) = &mut exchange.result
        {
            for (page, (w, h)) in pages.iter_mut().zip([(600.0, 300.0), (300.0, 600.0)]) {
                page.kind = PageKind::Placeholder {
                    size: Size::new(Length::pt(w), Length::pt(h)),
                };
                wide.get_or_insert(page.id);
            }
        }
    }
    let wide = wide.expect("the pages of the booklet");
    let (mut h, _) = rig_on(rec, Lang::En, Settings::default());
    h.run_steps(6);
    window(&mut h).view.mode = canvas::Mode::Reader;
    h.run_steps(8);
    let rect = window(&mut h)
        .reader
        .page_rect(wide)
        .expect("page 1 is on the screen");
    let shape = rect.width() / rect.height();
    assert!(
        (shape - 2.0).abs() < 0.02,
        "the wide page is {shape:.2} times as wide as tall: {rect:?}"
    );
}

#[test]
fn the_reader_asks_for_no_sheet_and_the_sources_of_the_pages_on_the_screen() {
    let (mut h, probe) = rig_on(
        recording("booklet-saddle-16"),
        Lang::En,
        Settings::default(),
    );
    h.run_steps(6);
    probe.clear();
    window(&mut h).view.mode = canvas::Mode::Reader;
    h.run_steps(8);
    assert!(sheets_asked(&probe).is_empty(), "{:?}", probe.requests());
    let wanted = &window(&mut h).reader.wanted;
    assert!(wanted.contains(&Slice::Sources), "{wanted:?}");
    assert!(
        wanted.iter().any(|s| matches!(s, Slice::Analysis { .. })),
        "{wanted:?}"
    );
}

/// The booklet with the answers to one `preview_sheet` of its first sheet: the task starts as
/// number 9 and finishes with a PDF that does not exist (no worker renders it in a test).
fn booklet_with_a_preview() -> (spork_session::Recording, spork_model::LayoutId) {
    use spork_session::{Event, Exchange, Response, TaskId, TaskOutcome, TaskSpec};

    let mut rec = recording_with_layout("booklet-saddle-16");
    let layout = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::View { view }) => view.active_layout,
            _ => None,
        })
        .expect("the view of the booklet");
    rec.exchanges.push(Exchange {
        request: Request::StartTask {
            task: Box::new(TaskSpec::PreviewSheet {
                doc: DocId(1),
                layout,
                sheet: 0,
            }),
        },
        result: Ok(Response::TaskStarted { task: TaskId(9) }),
        events: vec![Event::TaskFinished {
            task: TaskId(9),
            outcome: TaskOutcome::Done {
                files: vec!["/nowhere/spork-preview-test/1/booklet.pdf".to_owned()],
                issues: Vec::new(),
                // The size of the pages of the file, as the session says it.
                result: Some(serde_json::json!({"media": {"w": 2000.0, "h": 1500.0}})),
            },
        }],
    });
    (rec, layout)
}

fn previews_started(probe: &Probe) -> usize {
    probe
        .requests()
        .iter()
        .filter(|r| {
            matches!(
                r,
                Request::StartTask { task }
                    if matches!(**task, TaskSpec::PreviewSheet { .. })
            )
        })
        .count()
}

#[test]
fn the_output_preview_starts_one_task_for_the_sheet_and_keeps_its_result() {
    let (rec, layout) = booklet_with_a_preview();
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    h.run_steps(6);
    // Sheet mode asks for no preview.
    assert_eq!(previews_started(&probe), 0, "{:?}", probe.requests());
    probe.clear();

    window(&mut h).view.mode = canvas::Mode::OutputPreview;
    h.run_steps(10);
    assert_eq!(previews_started(&probe), 1, "{:?}", probe.requests());
    let preview = &window(&mut h).preview;
    let output = preview.output().expect("the task has finished");
    assert_eq!((output.want.layout, output.want.sheet), (layout, 0));
    assert!(output.path.ends_with("booklet.pdf"));
    assert_eq!(output.media, Some((2000.0, 1500.0)));
    assert!(!preview.is_refreshing() && !preview.has_failed());

    // Leaving the mode and coming back asks for nothing again: the sheet has not changed.
    window(&mut h).view.mode = canvas::Mode::Sheet;
    h.run_steps(4);
    window(&mut h).view.mode = canvas::Mode::OutputPreview;
    h.run_steps(6);
    assert_eq!(previews_started(&probe), 1, "{:?}", probe.requests());
    // The pages of the sources are of no use here: the preview asks for no analysis.
    assert!(
        !probe.requests().iter().any(|r| matches!(
            r,
            Request::GetSlice {
                slice: Slice::Analysis { .. },
                ..
            }
        )),
        "{:?}",
        probe.requests()
    );
}

#[test]
fn a_preview_that_finishes_while_another_document_is_shown_is_taken_in() {
    let (rec, layout) = booklet_with_a_preview();
    let docs = [
        doc(1, Some("/jobs/booklet.spork"), false, false),
        doc(2, Some("/jobs/other.spork"), false, false),
    ];
    let mut h = harness(shell_from(rec, &docs, Lang::En), wide());
    h.run_steps(6);
    window(&mut h).view.mode = canvas::Mode::OutputPreview;
    // The frame starts the preview of the first document ...
    h.step();
    assert!(window(&mut h).preview.is_running());
    // ... and the second one is shown before it has finished.
    h.state_mut().active = Some(DocId(2));
    h.run_steps(6);
    assert!(
        h.state().connection.state().tasks.running() == 0
            && h.state().connection.state().tasks.ordered().len() == 1,
        "the task has finished"
    );
    // The list of the tasks is cleared, as the tasks panel does.
    h.state_mut().connection.state_mut().tasks.clear_finished();
    h.state_mut().active = Some(DocId(1));
    h.run_steps(6);
    // The preview of the first document did not wait for the task that is gone.
    let preview = &window(&mut h).preview;
    let output = preview.output().expect("the preview has been taken in");
    assert_eq!((output.want.layout, output.want.sheet), (layout, 0));
    assert!(!preview.is_refreshing() && !preview.is_running());
}

#[test]
fn a_preview_the_session_refuses_to_start_shows_as_failed_and_not_as_updating() {
    use spork_session::{Exchange, RpcError};

    let mut rec = recording_with_layout("booklet-saddle-16");
    let layout = rec
        .exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::View { view }) => view.active_layout,
            _ => None,
        })
        .expect("the view of the booklet");
    // The session has no workers: it refuses the task before it has a number.
    rec.exchanges.push(Exchange {
        request: Request::StartTask {
            task: Box::new(TaskSpec::PreviewSheet {
                doc: DocId(1),
                layout,
                sheet: 0,
            }),
        },
        result: Err(RpcError {
            code: "no-workers".into(),
            message: String::new(),
            holder: None,
            missing: None,
        }),
        events: Vec::new(),
    });
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    h.run_steps(6);
    probe.clear();
    window(&mut h).view.mode = canvas::Mode::OutputPreview;
    h.run_steps(10);
    assert_eq!(previews_started(&probe), 1, "{:?}", probe.requests());
    let preview = &window(&mut h).preview;
    assert!(preview.has_failed());
    assert!(!preview.is_refreshing() && !preview.is_running());
    // It is not tried again every frame: the wish has not changed.
    h.run_steps(6);
    assert_eq!(previews_started(&probe), 1, "{:?}", probe.requests());
}

#[test]
fn the_keys_of_the_modes_switch_the_window_and_wait_for_text_fields() {
    use canvas::Mode;
    let (mut h, _) = shown();
    // Without a field in focus, 2 is the overview and 5 the output preview.
    h.key_press(Key::Num2);
    h.run_steps(3);
    assert_eq!(window(&mut h).view.mode, Mode::Overview);
    h.key_press(Key::Num5);
    h.run_steps(3);
    assert_eq!(window(&mut h).view.mode, Mode::OutputPreview);

    // With the sheet number field in focus the digits belong to the field.
    window(&mut h).view.mode = Mode::Sheet;
    h.run_steps(3);
    h.get_by_role_and_label(Role::TextInput, "Sheet").click();
    h.run_steps(3);
    for key in [Key::Num2, Key::Num3, Key::Num5, Key::Num7] {
        h.key_press(key);
        h.run_steps(2);
    }
    assert_eq!(window(&mut h).view.mode, Mode::Sheet);
}

#[test]
fn key_7_opens_the_3d_panel_and_leaves_the_canvas_as_it_is() {
    use crate::panels::PanelId;
    let (mut h, _) = shown();
    assert!(!h.state().open_panels().contains(&PanelId::Fold3d));
    h.key_press(Key::Num7);
    h.run_steps(4);
    assert_eq!(window(&mut h).view.mode, canvas::Mode::Sheet);
    assert!(
        h.state().open_panels().contains(&PanelId::Fold3d),
        "{:?}",
        h.state().open_panels()
    );
}

#[test]
fn key_6_is_refused_while_there_is_no_separations_worker() {
    let (mut h, _) = shown();
    h.key_press(Key::Num6);
    h.run_steps(4);
    assert_eq!(window(&mut h).view.mode, canvas::Mode::Sheet);
}

#[test]
fn the_reader_and_the_pattern_ask_for_the_rest_of_a_large_pool_of_pages() {
    let mut rec = recording_with_layout("booklet-saddle-16");
    // The job has 2500 pages; the recording answers the first thousand of them.
    for exchange in &mut rec.exchanges {
        if exchange.request
            == (Request::GetSlice {
                doc: DocId(1),
                slice: canvas::scenes::pool(),
            })
            && let Ok(Response::Slice {
                data: SliceData::Pages { total, .. },
                ..
            }) = &mut exchange.result
        {
            *total = 2_500;
        }
    }
    let rest = |start| Request::GetSlice {
        doc: DocId(1),
        slice: Slice::Pages {
            start,
            count: canvas::scenes::POOL_CHUNK,
        },
    };
    for mode in [canvas::Mode::Reader, canvas::Mode::Scheme] {
        let (mut h, probe) = rig_in_workspace(rec.clone(), "marks");
        h.run_steps(6);
        // Sheet mode reads no pool at all.
        assert!(!probe.requests().contains(&rest(1_000)));
        window(&mut h).view.mode = mode;
        h.run_steps(8);
        let asked = probe.requests();
        assert!(asked.contains(&rest(1_000)), "{mode:?}: {asked:?}");
        assert!(asked.contains(&rest(2_000)), "{mode:?}");
        assert!(!asked.contains(&rest(3_000)), "{mode:?}");
    }
}
