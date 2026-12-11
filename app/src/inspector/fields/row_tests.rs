// SPDX-License-Identifier: GPL-3.0-or-later

//! The row around every field: the inputs of all rows start at the same place and no row is
//! wider than the space it is given, with and without a unit, in the wide and the narrow layout.

use std::cell::RefCell;
use std::rc::Rc;

use egui::{Rect, TextEdit, vec2};
use egui_kittest::Harness;
use spork_i18n::Lang;

use super::row::{Ctx, Origin, Row, row};
use crate::texts::Texts;

/// Where the input and the whole row of each case ended up.
#[derive(Default)]
struct Placed {
    inputs: Vec<Rect>,
    rows: Vec<Rect>,
    limit: f32,
}

const CASES: [(&str, Option<&str>, Origin); 4] = [
    ("Breite", Some("mm"), Origin::Manual),
    ("Beschnittzugabe", Some("mm"), Origin::None),
    ("Anzahl", None, Origin::Computed),
    ("Skalierung", Some("%"), Origin::Preset),
];

fn placed(width: f32) -> Placed {
    let placed = Rc::new(RefCell::new(Placed::default()));
    let sink = Rc::clone(&placed);
    let mut h = Harness::builder()
        .with_size(vec2(width, 300.0))
        .with_context_setup(crate::design::fonts::install)
        .build_ui(move |ui| {
            let texts = Texts::new(Lang::De);
            let ctx = Ctx::new(&texts);
            let mut placed = sink.borrow_mut();
            placed.inputs.clear();
            placed.rows.clear();
            placed.limit = ui.max_rect().right();
            for (label, unit, origin) in CASES {
                let spec = Row {
                    label,
                    unit,
                    origin,
                    ..Row::default()
                };
                let top = ui.cursor().top();
                let mut text = String::new();
                let out = row(ui, &ctx, &spec, |ui, label| {
                    ui.add(TextEdit::singleline(&mut text).desired_width(f32::INFINITY))
                        .labelled_by(label.id)
                });
                placed.inputs.push(out.inner.rect);
                placed
                    .rows
                    .push(Rect::from_min_max(egui::pos2(0.0, top), ui.min_rect().max));
            }
        });
    h.run();
    drop(h);
    Rc::try_unwrap(placed)
        .ok()
        .expect("the harness is gone")
        .into_inner()
}

#[test]
fn the_inputs_start_in_the_same_column() {
    let placed = placed(480.0);
    let first = placed.inputs[0].left();
    for (rect, (label, ..)) in placed.inputs.iter().zip(CASES) {
        assert!(
            (rect.left() - first).abs() < 0.5,
            "{label}: the input starts at {} and not at {first}",
            rect.left()
        );
    }
}

#[test]
fn a_row_is_not_wider_than_its_space() {
    for width in [480.0, 300.0, 240.0] {
        let placed = placed(width);
        let right = placed.rows.iter().map(Rect::right).fold(0.0, f32::max);
        assert!(
            right <= placed.limit + 0.5,
            "at {width}: the rows reach {right}, the space ends at {}",
            placed.limit
        );
    }
}

#[test]
fn the_unit_sits_behind_the_input_in_a_column_of_its_own() {
    let placed = placed(480.0);
    // Rows with a unit end their input together whatever the unit is ("mm" or "%") ...
    assert!((placed.inputs[0].right() - placed.inputs[1].right()).abs() < 0.5);
    assert!((placed.inputs[0].right() - placed.inputs[3].right()).abs() < 0.5);
    // ... and the row without one gives its input the space.
    assert!(placed.inputs[2].right() > placed.inputs[0].right() + 8.0);
}
