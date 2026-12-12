// SPDX-License-Identifier: GPL-3.0-or-later

//! The egui menu bar of Windows and Linux (`shell.md` 2.3), drawn from the lines of
//! [`super::menu_model`], which are built from the tree in [`super::menu`]. Next to each entry
//! stands the shortcut of the active keymap; an entry that is not available is greyed and says
//! why in its tooltip.

use super::invocation::Invocation;
pub use super::menu_model::MenuView;
use super::menu_model::{CommandItem, Item, items, tops};
use super::registry::Check;

/// Draws the menu bar. Returns the command chosen in this frame.
pub fn show(ui: &mut egui::Ui, view: &MenuView<'_>) -> Option<Invocation> {
    let mut chosen = None;
    egui::MenuBar::new().ui(ui, |ui| {
        for (title, nodes) in tops(view.skip) {
            ui.menu_button(view.texts.get(title), |ui| {
                draw(ui, &items(nodes, view), &mut chosen);
            });
        }
    });
    chosen
}

/// Draws the whole menu under one button named `title`. The title bar uses it when the bar does
/// not fit next to the window buttons.
pub fn show_collapsed(ui: &mut egui::Ui, view: &MenuView<'_>, title: &str) -> Option<Invocation> {
    let mut chosen = None;
    egui::MenuBar::new().ui(ui, |ui| {
        ui.menu_button(title, |ui| {
            for (name, nodes) in tops(view.skip) {
                ui.menu_button(view.texts.get(name), |ui| {
                    draw(ui, &items(nodes, view), &mut chosen);
                });
            }
        });
    });
    chosen
}

/// The width the bar of [`show`] needs, without drawing it.
#[must_use]
pub fn width(ui: &egui::Ui, view: &MenuView<'_>) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let spacing = ui.spacing();
    let mut total = 0.0;
    for (title, _) in tops(view.skip) {
        let galley = ui.painter().layout_no_wrap(
            view.texts.get(title),
            font.clone(),
            egui::Color32::PLACEHOLDER,
        );
        total += galley.size().x + 2.0 * spacing.button_padding.x + spacing.item_spacing.x;
    }
    total
}

pub(crate) fn draw(ui: &mut egui::Ui, lines: &[Item], chosen: &mut Option<Invocation>) {
    for line in lines {
        match line {
            Item::Separator => {
                ui.separator();
            }
            Item::Placeholder(text) => {
                ui.add_enabled(false, egui::Button::new(text.as_str()));
            }
            Item::Submenu { title, items } => {
                ui.menu_button(title.as_str(), |ui| draw(ui, items, chosen));
            }
            Item::Command(command) => entry(ui, command, chosen),
        }
    }
}

fn entry(ui: &mut egui::Ui, command: &CommandItem, chosen: &mut Option<Invocation>) {
    let mut button = egui::Button::new(label(&command.text, command.check, command.checked));
    if let Some(shortcut) = &command.shortcut {
        button = button.shortcut_text(shortcut.as_str());
    }
    if let Some(on) = command.checked {
        button = button.selected(on);
    }
    let response = ui.add_enabled(command.enabled, button);
    match &command.reason {
        Some(why) if !command.enabled => {
            response.on_disabled_hover_text(why.as_str());
        }
        _ if response.clicked() => {
            *chosen = Some(command.invocation());
            ui.close();
        }
        _ => {}
    }
}

/// The text of an entry; a check mark in front of the entries that are on (colour is never the
/// only sign).
fn label(title: &str, check: Check, checked: Option<bool>) -> String {
    match (check, checked) {
        (Check::None, _) | (_, None) => title.to_owned(),
        (_, Some(true)) => format!("✓ {title}"),
        (_, Some(false)) => format!("    {title}"),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use serde_json::json;
    use spork_i18n::Lang;

    use super::*;
    use crate::commands::invocation::ListItem;
    use crate::commands::registry::CommandSpec;
    use crate::texts::Texts;

    struct Fixture {
        texts: Texts,
        chosen: RefCell<Option<Invocation>>,
    }

    fn harness<'a>(
        fixture: &'a Fixture,
        status: &'a dyn Fn(&CommandSpec) -> Result<(), &'static str>,
        items: &'a dyn Fn(&CommandSpec) -> Vec<ListItem>,
    ) -> Harness<'a> {
        Harness::builder()
            .with_size(egui::vec2(900.0, 700.0))
            .with_context_setup(crate::design::fonts::install)
            .build_ui(move |ui| {
                let shortcut =
                    |c: &CommandSpec| c.default_keys(false).first().map(|k| (*k).to_owned());
                let checked = |c: &CommandSpec| (c.id == "view.theme.dark").then_some(true);
                let no_accelerator = |_: &CommandSpec| None;
                let view = MenuView {
                    texts: &fixture.texts,
                    status,
                    shortcut: &shortcut,
                    accelerator: &no_accelerator,
                    checked: &checked,
                    items,
                    skip: &[],
                };
                if let Some(inv) = show(ui, &view) {
                    *fixture.chosen.borrow_mut() = Some(inv);
                }
            })
    }

    fn fixture(lang: Lang) -> Fixture {
        Fixture {
            texts: Texts::new(lang),
            chosen: RefCell::new(None),
        }
    }

    #[test]
    fn a_command_of_a_menu_is_chosen_with_a_click() {
        let fx = fixture(Lang::De);
        let ok = |_: &CommandSpec| Ok(());
        let none = |_: &CommandSpec| Vec::new();
        let mut h = harness(&fx, &ok, &none);
        h.run();
        h.get_by_label("Datei").click();
        h.run();
        h.get_by_label_contains("Speichern unter").click();
        h.run();
        assert_eq!(
            fx.chosen.borrow().clone(),
            Some(Invocation::new("file.save_as"))
        );
    }

    #[test]
    fn an_unavailable_command_is_greyed_and_cannot_be_chosen() {
        let fx = fixture(Lang::En);
        let status = |c: &CommandSpec| {
            if c.id == "file.save" {
                Err("cmd-why-writable")
            } else {
                Ok(())
            }
        };
        let none = |_: &CommandSpec| Vec::new();
        let mut h = harness(&fx, &status, &none);
        h.run();
        h.get_by_label("File").click();
        h.run();
        let save = h.get_by_label("Save Mod+S");
        assert!(save.accesskit_node().is_disabled());
        save.click();
        h.run();
        assert_eq!(*fx.chosen.borrow(), None);
    }

    #[test]
    fn list_items_are_chosen_with_their_arguments() {
        let fx = fixture(Lang::De);
        let ok = |_: &CommandSpec| Ok(());
        let items = |c: &CommandSpec| {
            if c.id == "file.open_recent" {
                vec![ListItem {
                    label: "Katalog.sporkjob".into(),
                    args: json!({"path": "/a/Katalog.sporkjob"}),
                    checked: false,
                }]
            } else {
                Vec::new()
            }
        };
        let mut h = harness(&fx, &ok, &items);
        h.run();
        h.get_by_label("Datei").click();
        h.run();
        h.get_by_label_contains("Zuletzt geöffnet").click();
        h.run();
        h.get_by_label_contains("Katalog.sporkjob").click();
        h.run();
        assert_eq!(
            fx.chosen.borrow().clone(),
            Some(Invocation::with(
                "file.open_recent",
                json!({"path": "/a/Katalog.sporkjob"})
            ))
        );
    }

    #[test]
    fn a_checked_entry_shows_a_check_mark_the_fonts_have() {
        let fx = fixture(Lang::En);
        let ok = |_: &CommandSpec| Ok(());
        let none = |_: &CommandSpec| Vec::new();
        let mut h = harness(&fx, &ok, &none);
        h.run();
        h.get_by_label("View").click();
        h.run();
        h.get_by_label_contains("Theme").click();
        h.run();
        h.get_by_label_contains("✓ Theme: dark");
        h.get_by_label_contains("Theme: light");
    }

    #[test]
    fn an_empty_list_shows_a_greyed_placeholder() {
        let fx = fixture(Lang::En);
        let ok = |_: &CommandSpec| Ok(());
        let none = |_: &CommandSpec| Vec::new();
        let mut h = harness(&fx, &ok, &none);
        h.run();
        h.get_by_label("File").click();
        h.run();
        h.get_by_label_contains("Open recent").click();
        h.run();
        assert!(
            h.get_by_label("(no entries)")
                .accesskit_node()
                .is_disabled()
        );
    }
}
