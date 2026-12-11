// SPDX-License-Identifier: GPL-3.0-or-later

//! Every component of the gallery in both languages and on both recordings: the cases draw
//! without a panic, have an accessible name for each input and stay inside the width they are
//! given, in the wide layout and in the narrow one (a dock narrower than 280 points).

use std::cell::Cell;
use std::rc::Rc;

use egui::Vec2;
use egui_kittest::Harness;
use spork_app::design::{self, Look};
use spork_app::gallery::{Component, Gallery, RECORDINGS};
use spork_i18n::Lang;

/// Draws the cases and returns how far past the right edge of the given width they reach.
fn overflow(lang: Lang, recording: usize, component: Component, width: f32) -> f32 {
    let mut gallery = Gallery::new(lang, recording, Look::Dark);
    gallery.component = component;
    let over = Rc::new(Cell::new(f32::NEG_INFINITY));
    let seen = Rc::clone(&over);
    let mut harness = Harness::builder()
        .with_size(Vec2::new(width, 600.0))
        .with_context_setup(design::fonts::install)
        .build_ui_state(
            move |ui, gallery: &mut Gallery| {
                let right = ui.max_rect().right();
                gallery.cases_ui(ui);
                seen.set(seen.get().max(ui.min_rect().right() - right));
            },
            gallery,
        );
    harness.run();
    over.get()
}

#[test]
fn the_cases_stay_inside_the_width_they_are_given() {
    let mut too_wide = Vec::new();
    for lang in [Lang::De, Lang::En] {
        for recording in 0..RECORDINGS.len() {
            for component in Component::ALL {
                for width in [280.0, 480.0] {
                    let over = overflow(lang, recording, component, width);
                    if over > 0.5 {
                        too_wide.push(format!(
                            "{lang:?}/{recording}/{}/{width}: {over:.1}",
                            component.slug()
                        ));
                    }
                }
            }
        }
    }
    assert!(too_wide.is_empty(), "too wide:\n{}", too_wide.join("\n"));
}

/// The labels of all nodes that look like a message id: a text that is missing shows its id.
fn missing_texts(harness: &Harness<'_, Gallery>) -> Vec<String> {
    use egui_kittest::kittest::NodeT as _;
    let mut found = Vec::new();
    for node in harness.root().children_recursive() {
        let node = node.accesskit_node();
        for text in [node.label(), node.value()].into_iter().flatten() {
            let looks_like_id = text.starts_with("gallery-")
                || text.starts_with("field-")
                || text.starts_with("ui-")
                || text.starts_with("inspector-");
            if looks_like_id && !text.contains(' ') {
                found.push(text);
            }
        }
    }
    found
}

#[test]
fn no_text_is_missing_in_either_language() {
    let mut missing = Vec::new();
    for lang in [Lang::De, Lang::En] {
        for component in Component::ALL {
            let mut gallery = Gallery::new(lang, 1, Look::Dark);
            gallery.component = component;
            let mut harness = Harness::builder()
                .with_size(Vec2::new(480.0, 2000.0))
                .with_context_setup(design::fonts::install)
                .build_ui_state(|ui, gallery: &mut Gallery| gallery.cases_ui(ui), gallery);
            harness.run();
            missing.extend(
                missing_texts(&harness)
                    .into_iter()
                    .map(|id| format!("{lang:?}/{}: {id}", component.slug())),
            );
        }
    }
    assert!(missing.is_empty(), "missing texts:\n{}", missing.join("\n"));
}

#[test]
fn the_window_lists_every_component_and_switches_the_language() {
    use egui_kittest::kittest::Queryable as _;
    let gallery = Gallery::new(Lang::De, 1, Look::Dark);
    let mut harness = Harness::builder()
        .with_size(Vec2::new(960.0, 720.0))
        .with_context_setup(design::fonts::install)
        .with_accessibility_check(false)
        .build_ui_state(|ui, gallery: &mut Gallery| gallery.ui(ui), gallery);
    harness.run();
    assert!(missing_texts(&harness).is_empty());
    for component in Component::ALL {
        let name = spork_app::texts::Texts::new(Lang::De).get(&component.name_key());
        assert!(
            harness.query_all_by_label(&name).next().is_some(),
            "{} is not in the list",
            component.slug()
        );
    }
    harness.get_by_label("Sprache").click();
    harness.run();
    harness.get_by_label("Englisch").click();
    harness.run();
    assert!(
        harness.query_all_by_label("Number field").next().is_some(),
        "the list did not switch to English"
    );
    assert!(missing_texts(&harness).is_empty());
}
