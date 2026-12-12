// SPDX-License-Identifier: GPL-3.0-or-later

//! The tool bar (`docs/specs/ui/shell.md` 5) and the container for the options of the active
//! tool.

use std::fmt::Debug;

use egui::{Align, Layout, Ui, Vec2};
use spork_session::{Tool, Units};

use super::chrome::{Env, Out};
use super::widgets::{self, Look};
use crate::commands::condition::Facts;
use crate::commands::dispatch;
use crate::commands::invocation::Invocation;
use crate::commands::registry;
use crate::design::icons::Icon;
use crate::design::tokens::space;

/// Side of a tool button in points.
const BUTTON: f32 = 32.0;

/// One tool of the bar.
#[derive(Clone, Copy, Debug)]
pub struct ToolDef {
    /// The tool in the view state.
    pub tool: Tool,
    /// Its name in the commands and in the Fluent keys.
    pub name: &'static str,
    /// Its icon.
    pub icon: Icon,
}

/// The tools in the order of the bar.
pub const TOOLS: [ToolDef; 9] = [
    ToolDef {
        tool: Tool::Select,
        name: "select",
        icon: Icon::Select,
    },
    ToolDef {
        tool: Tool::Hand,
        name: "hand",
        icon: Icon::Hand,
    },
    ToolDef {
        tool: Tool::Zoom,
        name: "zoom",
        icon: Icon::Zoom,
    },
    ToolDef {
        tool: Tool::Assign,
        name: "assign",
        icon: Icon::Assign,
    },
    ToolDef {
        tool: Tool::Transform,
        name: "transform",
        icon: Icon::Transform,
    },
    ToolDef {
        tool: Tool::Mark,
        name: "mark",
        icon: Icon::Mark,
    },
    ToolDef {
        tool: Tool::Guide,
        name: "guide",
        icon: Icon::Guide,
    },
    ToolDef {
        tool: Tool::Measure,
        name: "measure",
        icon: Icon::Measure,
    },
    ToolDef {
        tool: Tool::Text,
        name: "text",
        icon: Icon::Text,
    },
];

impl ToolDef {
    /// The command that makes this the active tool.
    #[must_use]
    pub fn command(&self) -> String {
        format!("tool.{}", self.name)
    }
}

/// Whether `tool` can be used with these facts. Typing into a field does not take a tool away
/// (that only stops the single key).
#[must_use]
pub fn available(tool: Tool, facts: &Facts) -> bool {
    let facts = Facts {
        text_focus: false,
        ..facts.clone()
    };
    TOOLS
        .iter()
        .find(|d| d.tool == tool)
        .and_then(|d| registry::get(&d.command()))
        .is_some_and(|spec| dispatch::status(spec, &facts).is_ok())
}

/// What a tool shows in the row of the tool options. Each tool that has options brings its own
/// (`canvas.md` 6); the shell only gives it the row.
pub trait ToolOptions: Debug + Send {
    /// Draws the options. Anything that changes the job goes out as an [`Out`].
    fn ui(&mut self, ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>);
}

/// The options of the tools that have some, by tool.
#[derive(Debug, Default)]
pub struct OptionsHost {
    tools: Vec<(Tool, Box<dyn ToolOptions>)>,
}

impl OptionsHost {
    /// Sets the options of `tool`.
    pub fn set(&mut self, tool: Tool, options: Box<dyn ToolOptions>) {
        self.tools.retain(|(t, _)| *t != tool);
        self.tools.push((tool, options));
    }

    fn of(&mut self, tool: Tool) -> Option<&mut Box<dyn ToolOptions>> {
        self.tools
            .iter_mut()
            .find(|(t, _)| *t == tool)
            .map(|(_, options)| options)
    }
}

/// The active tool of the active document.
fn active_tool(env: &Env<'_>) -> Option<Tool> {
    let doc = env.active?;
    env.state.view(doc).map(|v| v.tool)
}

/// The tool bar: one toggle button per tool.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let label = env.texts.get("ui-toolbar");
    let active = active_tool(env);
    ui.scope_builder(
        egui::UiBuilder::new()
            .accessibility_role(egui::Role::Toolbar)
            .accessibility_label(label),
        |ui| {
            // A window too low for all tools scrolls the column; a focused tool scrolls into view.
            egui::ScrollArea::vertical()
                .id_salt("tool-column")
                .auto_shrink([true, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = space::S1;
                    for def in &TOOLS {
                        tool_button(ui, env, def, active, out);
                    }
                });
        },
    );
}

fn tool_button(
    ui: &mut Ui,
    env: &Env<'_>,
    def: &ToolDef,
    active: Option<Tool>,
    out: &mut Vec<Out>,
) {
    let id = def.command();
    let usable = available(def.tool, env.facts);
    let name = env.texts.get(&format!("ui-tool-{}", def.name));
    let response = widgets::icon_button(
        ui,
        Vec2::splat(BUTTON),
        def.icon,
        &name,
        Look {
            enabled: usable,
            toggled: Some(active == Some(def.tool)),
            ..Look::default()
        },
    );
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    let response = if usable {
        let key = env.keymap.label(&id, env.texts).unwrap_or_default();
        response.on_hover_text(
            env.texts
                .fmt("ui-tool-tip", &[("name", &name), ("key", &key)]),
        )
    } else {
        let why = registry::get(&id)
            .and_then(|spec| {
                dispatch::status(
                    spec,
                    &Facts {
                        text_focus: false,
                        ..env.facts.clone()
                    },
                )
                .err()
            })
            .unwrap_or("ui-tool-unavailable");
        response.on_hover_text(format!("{name}\n{}", env.texts.get(why)))
    };
    if usable && response.clicked() {
        out.push(Out::Run(Invocation::new(&id)));
    }
}

/// The row of the tool options. It is empty (and stays there) without a document.
pub fn options(ui: &mut Ui, env: &Env<'_>, host: &mut OptionsHost, out: &mut Vec<Out>) {
    let label = env.texts.get("ui-tool-options");
    ui.scope_builder(
        egui::UiBuilder::new()
            .accessibility_role(egui::Role::Group)
            .accessibility_label(label),
        |ui| {
            if env.active.is_none() {
                ui.allocate_space(ui.available_size());
                return;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                units_menu(ui, env, out);
                // What does not fit next to the unit scrolls, so a narrow window or a large text
                // never runs the options into the menu. The bar floats over the row: one that
                // takes room would cut the controls.
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    if let Some(options) = active_tool(env).and_then(|t| host.of(t)) {
                        ui.spacing_mut().scroll = egui::style::ScrollStyle::floating();
                        egui::ScrollArea::horizontal()
                            .id_salt("tool-options")
                            .auto_shrink([true, false])
                            .show(ui, |ui| options.ui(ui, env, out));
                    }
                });
            });
        },
    );
}

/// The unit of lengths: a menu with the four units (`view.units.*`).
fn units_menu(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let current = match env.state.settings.units {
        Units::Mm => "mm",
        Units::Cm => "cm",
        Units::In => "in",
        Units::Pt => "pt",
    };
    let response = ui.menu_button(current, |ui| {
        for unit in ["mm", "cm", "in", "pt"] {
            let id = format!("view.units.{unit}");
            let button = egui::Button::new(unit).selected(unit == current);
            if ui.add_enabled(env.status(&id).is_ok(), button).clicked() {
                out.push(Out::Run(Invocation::new(&id)));
                ui.close();
            }
        }
    });
    response.response.on_hover_text(env.texts.get("ui-units"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::condition::{GenKind, Selection};

    fn facts(doc: bool, layout: bool, generator: Option<GenKind>) -> Facts {
        Facts {
            doc,
            layout,
            generator,
            selection: Selection::default(),
            ..Facts::default()
        }
    }

    #[test]
    fn the_tools_need_what_the_spec_says() {
        let none = facts(false, false, None);
        let doc = facts(true, false, None);
        let layout = facts(true, true, Some(GenKind::StepRepeat));
        let manual = facts(true, true, Some(GenKind::Manual));
        for tool in [Tool::Select, Tool::Hand, Tool::Zoom, Tool::Measure] {
            assert!(!available(tool, &none), "{tool:?}");
            assert!(available(tool, &doc), "{tool:?}");
        }
        for tool in [Tool::Assign, Tool::Mark, Tool::Guide, Tool::Text] {
            assert!(!available(tool, &doc), "{tool:?}");
            assert!(available(tool, &layout), "{tool:?}");
        }
        assert!(!available(Tool::Transform, &layout));
        assert!(available(Tool::Transform, &manual));
    }

    #[test]
    fn typing_in_a_field_does_not_take_a_tool_away() {
        let typing = Facts {
            text_focus: true,
            ..facts(true, true, Some(GenKind::Manual))
        };
        assert!(available(Tool::Select, &typing));
        assert!(available(Tool::Transform, &typing));
    }

    #[test]
    fn every_tool_has_a_command_and_a_text() {
        let texts = crate::texts::Texts::new(spork_i18n::Lang::En);
        for def in &TOOLS {
            assert!(registry::get(&def.command()).is_some(), "{}", def.name);
            assert!(texts.has(&format!("ui-tool-{}", def.name)), "{}", def.name);
        }
    }
}
