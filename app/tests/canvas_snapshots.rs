// SPDX-License-Identifier: GPL-3.0-or-later

//! Image snapshots of the canvas (`docs/specs/ui/canvas.md` 15, tests 1 and 5): the sheet of
//! `booklet-saddle-16` in all four side modes, and the overlays of each preset with the
//! recordings that show what only they have (`sig-creep` for the creep, `marks-custom` for
//! marks below and above the content). The canvas is drawn on its own, without the frame of the
//! shell, so the images stay as they are when the frame changes. It runs on recordings of the
//! session; nothing here talks to an engine or a worker, so the pages show their placeholders.
//!
//! The overlays of the standard preset are also compared in shades of grey: cut line, fold line
//! and gripper margin must tell apart on a black-and-white print.
//!
//! Policy via `SPORK_SNAPSHOTS`: see `common`.

mod common;

use std::time::Instant;

use common::{booklet_document, recording, snapshot};
use egui::Vec2;
use egui_kittest::Harness;
use spork_app::canvas::colours::Colours;
use spork_app::canvas::{self, Asks, Canvas, Change, Host, Mode, Pair, Preset, Render, Zoom};
use spork_app::commands::keymap::{Keymap, Os, Preset as KeyPreset};
use spork_app::commands::{Facts, WindowFacts};
use spork_app::design;
use spork_app::session::Connection;
use spork_app::texts::Texts;
use spork_geom::Length;
use spork_i18n::Lang;
use spork_session::{
    DocId, MockSession, Request, Response, SelectionItem, Settings, SliceData, Theme,
};

/// The size of the canvas, in points.
const SIZE: Vec2 = Vec2::new(1000.0, 700.0);

/// The canvas of one document and what it needs of the session.
struct Rig {
    connection: Connection,
    canvas: Canvas,
    texts: Texts,
    render: Render,
    colours: Colours,
    keymap: Keymap,
    /// What the header line asked for, over all frames.
    asked: Asks,
}

impl Rig {
    /// One frame: the answers of the session, the slices the canvas wants, the canvas.
    fn frame(&mut self, ui: &mut egui::Ui) {
        let doc = DocId(1);
        self.connection.pump(Instant::now());
        design::sync(ui.ctx(), &self.connection.state().settings);
        if let Some(view) = self.connection.state().view(doc).cloned() {
            let mode = self.canvas.view.mode;
            let mut wanted = canvas::scenes::slices_for(&view, mode);
            if matches!(mode, Mode::Overview | Mode::Reader) {
                wanted.extend(self.canvas.wanted_by_the_mode().iter().cloned());
            } else if mode == Mode::OutputPreview {
                // The session wrote the PDF of the sheet; no worker renders it here.
                let want = self
                    .connection
                    .state()
                    .store_of(doc)
                    .and_then(|store| canvas::preview::wanted(store, &view));
                if let Some(want) = want
                    && self.canvas.preview.output().is_none()
                {
                    self.canvas
                        .preview
                        .deliver(want, "/nowhere/preview.pdf", None);
                }
            } else if let Some(loaded) = self
                .connection
                .state()
                .store_of(doc)
                .and_then(|store| canvas::scenes::load(store, &view))
            {
                wanted.extend(canvas::pages::slices_for(&loaded));
            }
            for slice in wanted {
                self.connection.want(doc, &slice);
            }
        }
        let tokens = design::current(ui.ctx());
        let facts = Facts::from_state(self.connection.state(), Some(doc), WindowFacts::default());
        let mut host = Host {
            canvas: Some(&mut self.canvas),
            doc: Some(doc),
            state: self.connection.state(),
            texts: &self.texts,
            render: &self.render,
            colours: &self.colours,
            facts: &facts,
            keymap: &self.keymap,
            flags: canvas::flags::Flags::none(),
            status: None,
            asks: Asks::default(),
        };
        host.show(ui, &tokens, &mut |_, _| {});
        self.asked.calls.append(&mut host.asks.calls);
        self.asked.requests.append(&mut host.asks.requests);
    }
}

/// The canvas on the recording `name`. `patch` changes the recording first.
fn harness(
    name: &str,
    patch: impl FnOnce(&mut spork_session::Recording),
    light: bool,
) -> Harness<'static, Rig> {
    let mut rec = recording(name, &[booklet_document()]);
    patch(&mut rec);
    let mut connection = Connection::new(Box::new(MockSession::new(rec)), Instant::now());
    connection.bootstrap();
    // The answer to `GetSettings` is still on its way and would replace the look chosen here.
    connection.pump(Instant::now());
    connection.state_mut().settings = Settings {
        theme: if light { Theme::Light } else { Theme::Dark },
        ..Settings::default()
    };
    let rig = Rig {
        connection,
        canvas: Canvas::new(),
        texts: Texts::new(Lang::De),
        // No workers: the pages show their placeholders, which is what the images hold still.
        render: Render {
            backend: None,
            cache_dir: std::env::temp_dir().join("spork-imposer-canvas-snapshots"),
        },
        colours: Colours::default(),
        keymap: Keymap::preset(KeyPreset::Standard, Os::Linux),
        asked: Asks::default(),
    };
    let mut h = Harness::builder()
        .with_size(SIZE)
        .with_theme(if light {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        })
        .with_context_setup(design::fonts::install)
        .build_ui_state(|ui, rig: &mut Rig| rig.frame(ui), rig);
    h.run_steps(12);
    h
}

/// Shows the back of the active sheet, as if the user had switched to it.
fn on_the_back(rec: &mut spork_session::Recording) {
    for exchange in &mut rec.exchanges {
        if let (Request::GetView { .. }, Ok(Response::View { view })) =
            (&exchange.request, &mut exchange.result)
        {
            view.active_side = spork_geom::Side::Back;
        }
    }
}

fn nothing(_: &mut spork_session::Recording) {}

/// Gives the sheet a gripper margin of 12 mm, which none of the recordings has: the margin is
/// hatched and the side lay gets its arrow.
fn with_gripper(rec: &mut spork_session::Recording) {
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Layout { layout },
            ..
        }) = &mut exchange.result
        {
            layout.sheet.gripper = Length::mm(12.0);
        }
    }
}

/// Takes the picture; without a renderer the test says so and ends (or fails with `require`).
fn check(h: &mut Harness<'static, Rig>, name: &str, grey: bool) {
    if let Err(reason) = snapshot(h, &format!("canvas-{name}"), true, grey) {
        assert!(
            !common::require(),
            "no renderer for the image snapshot: {reason}"
        );
        println!("SKIPPED: {reason}");
    }
}

/// Runs a `view.*` change of the window and lets the frames follow.
fn change(h: &mut Harness<'static, Rig>, change: Change) {
    h.state_mut().canvas.apply(change);
    h.run_steps(6);
}

#[test]
fn the_sheet_in_all_four_side_modes() {
    // Front: the active side of the session.
    let mut h = harness("booklet-saddle-16", nothing, true);
    assert!(h.state().canvas.scenes.has_back(), "the booklet has a back");
    check(&mut h, "sheet-front", false);

    // Back: the session shows the other side.
    let mut h = harness("booklet-saddle-16", on_the_back, true);
    check(&mut h, "sheet-back", false);

    // Front and back next to each other, at the same scale.
    let mut h = harness("booklet-saddle-16", nothing, true);
    change(&mut h, Change::Pair(Pair::SideBySide));
    check(&mut h, "sheet-side-by-side", false);

    // The back faintly behind the front.
    let mut h = harness("booklet-saddle-16", nothing, true);
    change(&mut h, Change::Pair(Pair::SeeThrough));
    check(&mut h, "sheet-see-through", false);

    // Nothing of this asks the session for anything: the pictures come from the window state.
    assert_eq!(h.state().asked, Asks::default());
}

#[test]
fn the_overlays_of_each_preset() {
    for (preset, name) in [
        (Preset::Minimal, "minimal"),
        (Preset::Standard, "standard"),
        (Preset::All, "all"),
    ] {
        let mut h = harness("booklet-saddle-16", nothing, true);
        change(&mut h, Change::Preset(preset));
        check(&mut h, &format!("overlays-{name}"), false);
    }
}

#[test]
fn the_overlays_that_only_some_jobs_have() {
    // The creep of a signature: arrows and values where pages are shifted. The standard preset
    // leaves them out.
    let mut h = harness("sig-creep", nothing, true);
    change(&mut h, Change::Preset(Preset::All));
    check(&mut h, "overlays-creep", false);
    // Marks below and above the content.
    let mut h = harness("marks-custom", nothing, true);
    check(&mut h, "overlays-marks", false);
    // The gripper margin with the arrow of the side lay.
    let mut h = harness("booklet-saddle-16", with_gripper, true);
    check(&mut h, "overlays-gripper", false);
}

#[test]
fn cut_fold_and_gripper_tell_apart_in_shades_of_grey() {
    let mut h = harness("booklet-saddle-16", with_gripper, true);
    change(&mut h, Change::Preset(Preset::Standard));
    check(&mut h, "overlays-standard-grey", true);
}

/// The rectangles drawn, in the order they were added, with their fill.
fn filled_rects(h: &Harness<'static, Rig>) -> Vec<(egui::Rect, egui::Color32)> {
    fn walk(shape: &egui::Shape, out: &mut Vec<(egui::Rect, egui::Color32)>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
            egui::Shape::Rect(r) => out.push((r.rect, r.fill)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        walk(&clipped.shape, &mut out);
    }
    out
}

#[test]
fn the_navigator_is_drawn_over_the_sheet() {
    let mut h = harness("booklet-saddle-16", nothing, true);
    // Zoomed in, the sheet reaches the corner where the navigator sits.
    for _ in 0..3 {
        change(&mut h, Change::Zoom(Zoom::In));
    }
    let tokens = design::current(&h.ctx);
    let rects = filled_rects(&h);
    let navigator = rects
        .iter()
        .rposition(|(rect, fill)| {
            rect.size() == canvas::navigator::SIZE && *fill == tokens.surface_1.gamma_multiply(0.85)
        })
        .expect("the navigator is shown when the sheet is zoomed in");
    let corner = rects[navigator].0.center();
    let paper = rects
        .iter()
        .rposition(|(rect, fill)| *fill == tokens.paper && rect.contains(corner))
        .expect("the sheet lies under the navigator");
    assert!(
        navigator > paper,
        "the navigator ({navigator}) is painted after the paper ({paper})"
    );
}

#[test]
fn the_dark_look_draws_the_same_sheet() {
    let mut h = harness("booklet-saddle-16", nothing, false);
    if let Err(reason) = snapshot(&mut h, "canvas-sheet-front-dark", false, false) {
        assert!(!common::require(), "no renderer: {reason}");
        println!("SKIPPED: {reason}");
    }
}

#[test]
fn the_imposition_pattern_of_a_template_and_of_a_job() {
    // A template holds placeholders only: the pattern counts the pages open, "n" for the last.
    let mut h = harness("template-booklet-16", nothing, true);
    change(&mut h, Change::Mode(Mode::Scheme));
    check(&mut h, "mode-scheme-template", false);
    // A job with files: the numbers of the pages, in the same wireframe.
    let mut h = harness("booklet-saddle-16", nothing, true);
    change(&mut h, Change::Mode(Mode::Scheme));
    check(&mut h, "mode-scheme-job", false);
}

#[test]
fn the_overview_shows_every_sheet_with_its_number() {
    let mut h = harness("booklet-saddle-16", nothing, true);
    change(&mut h, Change::Mode(Mode::Overview));
    check(&mut h, "mode-overview", false);
    // Only the sheets that are on the screen were asked for: all of the two.
    let wanted = &h.state().canvas.overview.wanted;
    assert!(
        wanted
            .iter()
            .filter(|s| matches!(s, spork_session::Slice::Sheet { .. }))
            .count()
            <= canvas::overview::MAX_CELLS
    );
}

#[test]
fn the_reader_shows_the_pages_as_spreads() {
    let mut h = harness("booklet-saddle-16", nothing, true);
    change(&mut h, Change::Mode(Mode::Reader));
    check(&mut h, "mode-reader", false);
    // Zoomed out, the spreads follow each other: 1 | 2 3 | 4 5 …
    change(&mut h, Change::Zoom(Zoom::Out));
    change(&mut h, Change::Zoom(Zoom::Out));
    check(&mut h, "mode-reader-zoomed-out", false);
}

#[test]
fn the_output_preview_shows_the_pages_of_the_file_and_the_notice() {
    // The pages as the output file holds them, with the fixed notice at the top left. No worker
    // renders the PDF here, so the pages show their placeholders.
    let mut h = harness("booklet-saddle-16", nothing, true);
    change(&mut h, Change::Mode(Mode::OutputPreview));
    check(&mut h, "mode-output-preview", false);

    // Both sides next to each other, and the note that a newer preview is on its way: the old
    // image stays under it.
    change(&mut h, Change::Pair(Pair::SideBySide));
    let output = h
        .state()
        .canvas
        .preview
        .output()
        .expect("a preview")
        .clone();
    let newer = canvas::preview::Want {
        revision: output.want.revision + 1,
        ..output.want
    };
    let todo = h.state_mut().canvas.preview.drive(Some(newer), |_| None);
    assert!(todo.start.is_some());
    h.run_steps(4);
    check(&mut h, "mode-output-preview-refreshing", false);
}

#[test]
fn the_separations_mode_says_what_it_needs() {
    // Until the optional worker exists (M14) the surface holds only the note.
    let mut h = harness("booklet-saddle-16", nothing, true);
    change(&mut h, Change::Mode(Mode::Separations));
    check(&mut h, "mode-separations", false);
    assert_eq!(h.state().asked, Asks::default());
}

/// Selects the first two slots of the front, as the session would after a click.
fn with_two_slots_selected(rec: &mut spork_session::Recording) {
    for exchange in &mut rec.exchanges {
        if let (Request::GetView { .. }, Ok(Response::View { view })) =
            (&exchange.request, &mut exchange.result)
        {
            let layout = view.active_layout.expect("a layout");
            let sheet = view.active_sheet;
            view.selection = (0..2)
                .map(|index| SelectionItem::Slot {
                    layout,
                    sheet,
                    slot: spork_model::layout::SlotKey {
                        side: spork_geom::Side::Front,
                        index,
                    },
                })
                .collect();
        }
    }
}

/// Where a point of the front of the sheet lies on the screen.
fn screen(h: &Harness<'static, Rig>, p: spork_geom::Point) -> egui::Pos2 {
    let canvas = &h.state().canvas;
    let area = canvas.area.expect("the surface was drawn");
    let s = canvas.viewport.expect("a viewport").to_screen(p);
    egui::Pos2::new(area.min.x + s.x as f32, area.min.y + s.y as f32)
}

fn pointer(h: &mut Harness<'static, Rig>, pos: egui::Pos2, down: Option<bool>) {
    h.event(egui::Event::PointerMoved(pos));
    h.step();
    if let Some(pressed) = down {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

#[test]
fn the_grips_of_the_selected_slots_and_of_the_block() {
    // Free montage: handles on the corners and edges of the selected slots, and the one to turn.
    let mut h = harness("manual-free", with_two_slots_selected, true);
    check(&mut h, "grips-slots", false);
    // A grid: a grip on the right and one on the upper edge of the block add columns and rows.
    let mut h = harness("cards-step-repeat", nothing, true);
    check(&mut h, "grips-block", false);
}

#[test]
fn what_a_running_gesture_draws_over_the_sheet() {
    use spork_geom::Point;
    // A rubber band over the free part of the sheet.
    let mut h = harness("manual-free", nothing, true);
    let paper = h
        .state()
        .canvas
        .scenes
        .scene(spork_geom::Side::Front)
        .expect("front")
        .paper;
    let from = screen(&h, Point::new(paper.x0 + 10.0, paper.y1 - 10.0));
    let to = screen(&h, Point::new(paper.x0 + 250.0, paper.y1 - 220.0));
    pointer(&mut h, from, Some(true));
    for k in 1..=3 {
        pointer(&mut h, from + (to - from) * (k as f32 / 3.0), None);
    }
    check(&mut h, "gesture-rubber-band", false);
    pointer(&mut h, to, Some(false));

    // A slot on its way: the alignment lines to its neighbours and the distances.
    let mut h = harness("manual-free", nothing, true);
    let slot = h
        .state()
        .canvas
        .scenes
        .scene(spork_geom::Side::Front)
        .expect("front")
        .slots[0]
        .trim
        .center();
    let from = screen(&h, slot);
    pointer(&mut h, from, Some(true));
    for k in 1..=3 {
        pointer(
            &mut h,
            from + egui::vec2(14.0 * k as f32, 6.0 * k as f32),
            None,
        );
    }
    check(&mut h, "gesture-slot-drag", false);
}

/// The label of the first dimension that `want` accepts, as it lies on the screen.
fn label_where(
    h: &Harness<'static, Rig>,
    want: impl Fn(&canvas::dimensions::Label) -> bool,
) -> canvas::dimensions::Label {
    h.state()
        .canvas
        .dimensions
        .labels()
        .iter()
        .find(|l| want(l))
        .cloned()
        .expect("such a dimension")
}

#[test]
fn a_dimension_under_the_pointer_and_the_field_that_opens_on_it() {
    use egui_kittest::kittest::Queryable;
    use spork_canvas::dimension::{Edge, Kind};
    let mut h = harness("cards-step-repeat", nothing, true);
    // Over the label of an editable margin: the pencil.
    let margin = label_where(&h, |l| l.dimension.kind == Kind::Margin(Edge::Left));
    pointer(&mut h, margin.rect.center(), None);
    h.run_steps(2);
    check(&mut h, "dimension-pencil", false);
    // A double click opens the field with the value selected.
    for pressed in [true, false, true, false] {
        h.event(egui::Event::PointerButton {
            pos: margin.rect.center(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(4);
    assert!(h.state().canvas.dimensions.is_editing());
    check(&mut h, "dimension-editor", false);
    // A value that cannot be used stays, with its reason under the field.
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Rand links")
        .type_text("-4");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    check(&mut h, "dimension-editor-invalid", false);
}

#[test]
fn the_card_over_a_slot_and_over_a_mark() {
    use spork_geom::Side;
    // A slot of the booklet: its page, file, scale, bleed and rotation after half a second.
    let mut h = harness("booklet-saddle-16", nothing, true);
    let slot = h
        .state()
        .canvas
        .scenes
        .scene(Side::Front)
        .expect("the front")
        .slots[1]
        .trim
        .center();
    let at = screen(&h, slot);
    pointer(&mut h, at, None);
    h.run_steps(2);
    assert!(h.state().canvas.card.is_shown());
    // A new area is measured in its first frame and shows in the next.
    h.run_steps(2);
    use egui_kittest::kittest::{NodeT, Queryable};
    // (The node of the slot in the accessibility tree is named "Nutzen 2, …".)
    assert!(h.query_by_label_contains("Nutzen 2 \u{b7}").is_some());
    check(&mut h, "card-slot", false);
    // A mark has a short card: what it is and what it hangs on.
    let mut h = harness("marks-custom", nothing, true);
    let zoom = h.state().canvas.viewport.expect("a viewport").zoom;
    let at = {
        let scene = h
            .state()
            .canvas
            .scenes
            .scene(Side::Front)
            .expect("the front");
        scene
            .marks
            .iter()
            .filter_map(|m| {
                let centre = m.bounds.center();
                let opts = spork_canvas::hit::HitOptions::at_zoom(zoom);
                (spork_canvas::hit::hit(scene, centre, &opts)
                    == Some(spork_canvas::hit::ItemId::Mark(m.index)))
                .then(|| screen(&h, centre))
            })
            .find(|p| !h.state().canvas.dimensions.covers(*p))
            .expect("a mark that the pointer can reach")
    };
    pointer(&mut h, at, None);
    h.run_steps(2);
    assert!(h.state().canvas.card.is_shown());
    h.run_steps(2);
    let first = h.state().canvas.card.lines()[0].text.clone();
    // The mark has a node in the accessibility tree that may be named alike: the card is the
    // one that is a text.
    assert!(
        h.query_all_by_label(&first)
            .any(|node| node.accesskit_node().role() == egui::accesskit::Role::Label),
        "{first}"
    );
    check(&mut h, "card-mark", false);
}
