// SPDX-License-Identifier: GPL-3.0-or-later

//! The options of the tools (spec `canvas.md` 6): what the row under the header of the window
//! shows for the tool in use. The values belong to the window ([`super::WindowView`]); a change
//! goes out as [`Out::Window`], what changes the job as a command or a request of the canvas.

use egui::{Response, Ui};
use spork_canvas::place::Reference;
use spork_canvas::ruler::Measure;
use spork_geom::{DecimalStyle, Unit};
use spork_i18n::Lang;
use spork_model::layout::GuideOrientation;
use spork_session::defaults::Art;
use spork_session::{SelectionItem, Tool, Units};

use super::window::{AlignTo, Edit, TOLERANCE};
use crate::commands::condition::GenKind;
use crate::commands::invocation::Invocation;
use crate::inspector::units::parse_length;
use crate::shell::chrome::{Env, Out};
use crate::shell::toolbar::{OptionsHost, ToolOptions};

/// Puts the options of all tools that have some into `host`.
pub fn install(host: &mut OptionsHost) {
    host.set(Tool::Select, Box::new(Selecting));
    host.set(Tool::Transform, Box::new(Selecting));
    host.set(Tool::Hand, Box::new(Note("canvas-options-hand")));
    host.set(Tool::Zoom, Box::new(Zooming));
    host.set(Tool::Assign, Box::new(Assigning));
    host.set(Tool::Mark, Box::new(Marking));
    host.set(Tool::Guide, Box::new(Guiding::default()));
    host.set(Tool::Measure, Box::new(Measuring));
    host.set(Tool::Text, Box::new(Texting));
}

/// The word of a unit for the unit list and the readings.
#[must_use]
pub fn unit_label(units: Units) -> &'static str {
    match units {
        Units::Mm => "mm",
        Units::Cm => "cm",
        Units::In => "in",
        Units::Pt => "pt",
    }
}

fn style_of(env: &Env<'_>) -> DecimalStyle {
    if env.texts.lang() == Lang::De {
        DecimalStyle::Comma
    } else {
        DecimalStyle::Point
    }
}

/// A label with its control, and the control named by the label for the screen reader.
fn labelled(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> Response) {
    let label = ui.label(label);
    add(ui).labelled_by(label.id);
}

/// A button that runs a command.
fn command_button(ui: &mut Ui, env: &Env<'_>, id: &str, text: &str, out: &mut Vec<Out>) {
    let usable = env.status(id).is_ok();
    if ui.add_enabled(usable, egui::Button::new(text)).clicked() {
        out.push(Out::Run(Invocation::new(id)));
    }
}

/// The list of the box a mark hangs on (6.5, 6.8).
fn reference_list(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let current = env.canvas.view.tools.reference;
    let name = |r: Reference| env.texts.get(&format!("canvas-reference-{}", r.name()));
    labelled(ui, &env.texts.get("canvas-reference"), |ui| {
        egui::ComboBox::from_id_salt("canvas-reference")
            .selected_text(name(current))
            .show_ui(ui, |ui| {
                for reference in Reference::ALL {
                    if ui
                        .selectable_label(reference == current, name(reference))
                        .clicked()
                    {
                        out.push(Out::Window(Edit::Reference(reference)));
                    }
                }
            })
            .response
    });
}

/// The list of what aligning and distributing refers to (6.1).
fn align_list(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let current = env.canvas.view.tools.align;
    let name = |to: AlignTo| env.texts.get(to.text_key());
    labelled(ui, &env.texts.get("canvas-align-to"), |ui| {
        egui::ComboBox::from_id_salt("canvas-align-to")
            .selected_text(name(current))
            .show_ui(ui, |ui| {
                for to in AlignTo::ALL {
                    if ui.selectable_label(to == current, name(to)).clicked() {
                        out.push(Out::Window(Edit::Align(to)));
                    }
                }
            })
            .response
    });
}

/// A line of text for tools that only have something to say.
#[derive(Debug)]
struct Note(&'static str);

impl ToolOptions for Note {
    fn ui(&mut self, ui: &mut Ui, env: &Env<'_>, _out: &mut Vec<Out>) {
        ui.label(env.texts.get(self.0));
    }
}

/// 6.1: the snap switches, the tolerance, pushing neighbours and what is selected.
#[derive(Debug)]
struct Selecting;

impl ToolOptions for Selecting {
    fn ui(&mut self, ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
        let view = &env.canvas.view;
        for (id, on, key) in [
            ("view.snap.guides", view.snap.guides, "canvas-snap-guides"),
            ("view.snap.slots", view.snap.slots, "canvas-snap-slots"),
            ("view.snap.paper", view.snap.paper, "canvas-snap-paper"),
            (
                "view.snap.centres",
                view.snap.centres,
                "canvas-snap-centres",
            ),
            (
                "view.snap.printable",
                view.snap.printable,
                "canvas-snap-printable",
            ),
        ] {
            let button = egui::Button::new(env.texts.get(key)).selected(on);
            if ui.add_enabled(env.status(id).is_ok(), button).clicked() {
                out.push(Out::Run(Invocation::new(id)));
            }
        }
        let mut tolerance = view.snap.tolerance_px;
        labelled(ui, &env.texts.get("canvas-snap-tolerance"), |ui| {
            ui.add(
                egui::DragValue::new(&mut tolerance)
                    .range(TOLERANCE.0..=TOLERANCE.1)
                    .speed(0.2)
                    .max_decimals(0),
            )
        });
        if (tolerance - view.snap.tolerance_px).abs() > f64::EPSILON {
            out.push(Out::Window(Edit::Tolerance(tolerance)));
        }
        if env.facts.generator == Some(GenKind::Manual) {
            let mut push = view.push_neighbours;
            if ui
                .checkbox(&mut push, env.texts.get("canvas-push-neighbours"))
                .changed()
            {
                out.push(Out::Window(Edit::PushNeighbours(push)));
            }
            align_list(ui, env, out);
        }
        let count = env
            .active
            .and_then(|doc| env.state.view(doc))
            .map_or(0, |view| {
                view.selection
                    .iter()
                    .filter(|item| matches!(item, SelectionItem::Slot { .. }))
                    .count()
            });
        if count > 0 {
            ui.label(
                env.texts
                    .fmt("canvas-selection-count", &[("count", &count.to_string())]),
            );
        }
    }
}

/// 6.3: the zoom buttons.
#[derive(Debug)]
struct Zooming;

impl ToolOptions for Zooming {
    fn ui(&mut self, ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
        for (id, key) in [
            ("view.zoom_fit", "canvas-zoom-fit"),
            ("view.zoom_100", "canvas-zoom-actual"),
            ("view.zoom_selection", "canvas-zoom-selection"),
        ] {
            command_button(ui, env, id, &env.texts.get(key), out);
        }
    }
}

/// 6.4: a hint, or why nothing can be assigned in this layout.
#[derive(Debug)]
struct Assigning;

impl ToolOptions for Assigning {
    fn ui(&mut self, ui: &mut Ui, env: &Env<'_>, _out: &mut Vec<Out>) {
        let key = match env.facts.generator {
            Some(GenKind::Gang | GenKind::Tiling) => "canvas-hint-assign-impossible",
            _ => "canvas-options-assign",
        };
        ui.label(env.texts.get(key));
    }
}

/// 6.5: the kind of mark and the box it hangs on.
#[derive(Debug)]
struct Marking;

impl ToolOptions for Marking {
    fn ui(&mut self, ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
        let current = env.canvas.view.tools.mark;
        let name = |art: Art| env.texts.get(&format!("mark-kind-{}", art.id()));
        labelled(ui, &env.texts.get("canvas-mark-kind"), |ui| {
            egui::ComboBox::from_id_salt("canvas-mark-kind")
                .selected_text(name(current))
                .show_ui(ui, |ui| {
                    // The kinds that hang on something else than a box of the sheet (the
                    // corners of a slot, a fold line, the spine of a signature) are added from
                    // the panel: a click on the sheet cannot give them their anchor.
                    for art in Art::ALL.into_iter().filter(|art| art.on_a_box()) {
                        if ui.selectable_label(art == current, name(art)).clicked() {
                            out.push(Out::Window(Edit::Mark(art)));
                        }
                    }
                })
                .response
        });
        reference_list(ui, env, out);
    }
}

/// 6.8: the text of the mark, its size and the box it hangs on.
#[derive(Debug)]
struct Texting;

impl ToolOptions for Texting {
    fn ui(&mut self, ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
        let tools = &env.canvas.view.tools;
        let mut text = tools.text.clone();
        labelled(ui, &env.texts.get("canvas-text"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut text).desired_width(220.0))
        });
        if text != tools.text {
            out.push(Out::Window(Edit::Text(text)));
        }
        let mut size = tools.text_size;
        labelled(ui, &env.texts.get("canvas-text-size"), |ui| {
            ui.add(
                egui::DragValue::new(&mut size)
                    .range(1.0..=200.0)
                    .speed(0.1)
                    .max_decimals(1),
            )
        });
        if (size - tools.text_size).abs() > f64::EPSILON {
            out.push(Out::Window(Edit::TextSize(size)));
        }
        reference_list(ui, env, out);
    }
}

/// 6.6: the direction, a guide by number, and all guides at once.
#[derive(Debug, Default)]
struct Guiding {
    /// What is typed into the position field.
    position: String,
    /// What is wrong with it.
    invalid: bool,
}

impl ToolOptions for Guiding {
    fn ui(&mut self, ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
        let current = env.canvas.view.tools.guide;
        labelled(ui, &env.texts.get("canvas-guide-direction"), |ui| {
            ui.horizontal(|ui| {
                for (orientation, key) in [
                    (GuideOrientation::Vertical, "canvas-guide-vertical"),
                    (GuideOrientation::Horizontal, "canvas-guide-horizontal"),
                ] {
                    if ui
                        .selectable_label(orientation == current, env.texts.get(key))
                        .clicked()
                    {
                        out.push(Out::Window(Edit::Guide(orientation)));
                    }
                }
            })
            .response
        });
        let units = env.state.settings.units;
        let unit = unit_label(units);
        let mut entered = false;
        labelled(
            ui,
            &env.texts.fmt("canvas-guide-position", &[("unit", unit)]),
            |ui| {
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.position)
                        .desired_width(80.0)
                        .hint_text(unit),
                );
                entered = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                response
            },
        );
        let add = ui.button(env.texts.get("canvas-guide-add"));
        if add.clicked() || entered {
            let unit = match units {
                Units::Mm => Unit::Mm,
                Units::Cm => Unit::Cm,
                Units::In => Unit::In,
                Units::Pt => Unit::Pt,
            };
            match parse_length(&self.position, style_of(env), unit) {
                Ok(position) => {
                    self.invalid = false;
                    self.position.clear();
                    out.push(Out::Window(Edit::AddGuide(position)));
                }
                Err(_) => self.invalid = true,
            }
        }
        if self.invalid {
            ui.colored_label(env.t.danger, env.texts.get("canvas-guide-invalid"));
        }
        command_button(
            ui,
            env,
            "view.guides.lock",
            &env.texts.get("canvas-guide-lock"),
            out,
        );
        command_button(
            ui,
            env,
            "view.guides.clear",
            &env.texts.get("canvas-guide-clear"),
            out,
        );
    }
}

/// 6.7: the unit and the last measurement.
#[derive(Debug)]
struct Measuring;

/// The last measurement as one line.
#[must_use]
pub fn reading(env: &Env<'_>, measure: &Measure, unit: Units) -> String {
    // The measurement was taken in the unit of the tool at that time; the unit shown now may be
    // another one, and the distance has to stay the same.
    let measure = &measure.in_unit(spork_canvas::ruler::unit_of(unit));
    let style = style_of(env);
    let number = |v: f64| crate::inspector::units::display_number(v, 2, style);
    env.texts.fmt(
        "canvas-measure-reading",
        &[
            ("dx", &number(measure.dx)),
            ("dy", &number(measure.dy)),
            ("length", &number(measure.length)),
            (
                "angle",
                &crate::inspector::units::display_number(measure.angle, 1, style),
            ),
            ("unit", unit_label(unit)),
        ],
    )
}

impl ToolOptions for Measuring {
    fn ui(&mut self, ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
        let tools = &env.canvas.view.tools;
        let unit = tools.measure_unit.unwrap_or(env.state.settings.units);
        labelled(ui, &env.texts.get("canvas-measure-unit"), |ui| {
            egui::ComboBox::from_id_salt("canvas-measure-unit")
                .selected_text(unit_label(unit))
                .show_ui(ui, |ui| {
                    for choice in [Units::Mm, Units::Cm, Units::In, Units::Pt] {
                        if ui
                            .selectable_label(choice == unit, unit_label(choice))
                            .clicked()
                        {
                            out.push(Out::Window(Edit::MeasureUnit(Some(choice))));
                        }
                    }
                })
                .response
        });
        match &env.canvas.measure {
            Some(measure) => {
                let text = reading(env, measure, unit);
                ui.label(&text);
                if ui.button(env.texts.get("canvas-measure-copy")).clicked() {
                    ui.ctx().copy_text(text);
                }
            }
            None => {
                ui.label(env.texts.get("canvas-measure-none"));
            }
        }
    }
}
