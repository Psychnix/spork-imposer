// SPDX-License-Identifier: GPL-3.0-or-later

//! The egui menu bar of Windows and Linux (`shell.md` 2.3), built from the tree in
//! [`super::menu`]. Next to each entry stands the shortcut of the active keymap; an entry that is
//! not available is greyed and says why in its tooltip.

use serde_json::Value;

use super::invocation::{Invocation, ListItem};
use super::menu::{MENU, MenuNode};
use super::registry::{self, Check, CommandSpec};
use crate::texts::Texts;

/// What the bar needs to know to draw itself. The caller owns all state; the bar only reads it
/// and returns the command the user chose.
pub struct MenuView<'a> {
    /// The texts of the user interface.
    pub texts: &'a Texts,
    /// Whether a command can run now: `Err` carries the Fluent key of the reason.
    pub status: &'a dyn Fn(&CommandSpec) -> Result<(), &'static str>,
    /// The shortcut of a command in the active keymap, as shown.
    pub shortcut: &'a dyn Fn(&CommandSpec) -> Option<String>,
    /// The state of a check mark, `None` for commands without one.
    pub checked: &'a dyn Fn(&CommandSpec) -> Option<bool>,
    /// The items of a list command.
    pub items: &'a dyn Fn(&CommandSpec) -> Vec<ListItem>,
    /// Commands left out (the application menu of macOS holds them).
    pub skip: &'a [&'static str],
}

impl std::fmt::Debug for MenuView<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MenuView").finish_non_exhaustive()
    }
}

/// Draws the menu bar. Returns the command chosen in this frame.
pub fn show(ui: &mut egui::Ui, view: &MenuView<'_>) -> Option<Invocation> {
    let mut chosen = None;
    egui::MenuBar::new().ui(ui, |ui| {
        for node in MENU {
            if let MenuNode::Submenu(title, nodes) = node
                && has_visible(nodes, view.skip)
            {
                ui.menu_button(view.texts.get(title), |ui| {
                    draw(ui, nodes, view, &mut chosen);
                });
            }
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
            for node in MENU {
                if let MenuNode::Submenu(name, nodes) = node
                    && has_visible(nodes, view.skip)
                {
                    ui.menu_button(view.texts.get(name), |ui| {
                        draw(ui, nodes, view, &mut chosen);
                    });
                }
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
    for node in MENU {
        if let MenuNode::Submenu(title, nodes) = node
            && has_visible(nodes, view.skip)
        {
            let galley = ui.painter().layout_no_wrap(
                view.texts.get(title),
                font.clone(),
                egui::Color32::PLACEHOLDER,
            );
            total += galley.size().x + 2.0 * spacing.button_padding.x + spacing.item_spacing.x;
        }
    }
    total
}

/// Whether anything of `nodes` is drawn.
fn has_visible(nodes: &[MenuNode], skip: &[&str]) -> bool {
    nodes.iter().any(|node| match node {
        MenuNode::Entry(id) => !skip.contains(id),
        MenuNode::List(_) => true,
        MenuNode::Submenu(_, inner) => has_visible(inner, skip),
        MenuNode::Separator => false,
    })
}

fn draw(
    ui: &mut egui::Ui,
    nodes: &[MenuNode],
    view: &MenuView<'_>,
    chosen: &mut Option<Invocation>,
) {
    // A separator is drawn only between two things that are drawn.
    let mut drawn = false;
    let mut separator = false;
    for node in nodes {
        match node {
            MenuNode::Separator => separator = drawn,
            MenuNode::Entry(id) if view.skip.contains(id) => {}
            MenuNode::Submenu(_, inner) if !has_visible(inner, view.skip) => {}
            _ => {
                if separator {
                    ui.separator();
                    separator = false;
                }
                drawn = true;
                match node {
                    MenuNode::Entry(id) => entry(ui, id, view, chosen),
                    MenuNode::List(id) => list(ui, id, view, chosen),
                    MenuNode::Submenu(title, inner) => {
                        ui.menu_button(view.texts.get(title), |ui| draw(ui, inner, view, chosen));
                    }
                    MenuNode::Separator => {}
                }
            }
        }
    }
}

fn entry(ui: &mut egui::Ui, id: &str, view: &MenuView<'_>, chosen: &mut Option<Invocation>) {
    let Some(spec) = registry::get(id) else {
        return;
    };
    let status = (view.status)(spec);
    let checked = (view.checked)(spec);
    let mut button = egui::Button::new(label(
        &view.texts.get(&spec.title_key()),
        spec.check,
        checked,
    ));
    if let Some(shortcut) = (view.shortcut)(spec) {
        button = button.shortcut_text(shortcut);
    }
    if let Some(on) = checked {
        button = button.selected(on);
    }
    let response = ui.add_enabled(status.is_ok(), button);
    match status {
        Err(why) => {
            response.on_disabled_hover_text(view.texts.get(why));
        }
        Ok(()) if response.clicked() => {
            *chosen = Some(Invocation::new(spec.id));
            ui.close();
        }
        Ok(()) => {}
    }
}

fn list(ui: &mut egui::Ui, id: &str, view: &MenuView<'_>, chosen: &mut Option<Invocation>) {
    let Some(spec) = registry::get(id) else {
        return;
    };
    let status = (view.status)(spec);
    let items = (view.items)(spec);
    if items.is_empty() {
        ui.add_enabled(
            false,
            egui::Button::new(view.texts.get("ui-menu-list-empty")),
        );
        return;
    }
    for item in items {
        let button = egui::Button::new(label(&item.label, Check::Radio(""), Some(item.checked)))
            .selected(item.checked);
        let response = ui.add_enabled(status.is_ok(), button);
        match status {
            Err(why) => {
                response.on_disabled_hover_text(view.texts.get(why));
            }
            Ok(()) if response.clicked() => {
                let args: Value = item.args;
                *chosen = Some(Invocation::with(spec.id, args));
                ui.close();
            }
            Ok(()) => {}
        }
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
                let view = MenuView {
                    texts: &fixture.texts,
                    status,
                    shortcut: &shortcut,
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

    #[test]
    fn skipped_commands_and_their_separators_disappear() {
        let nodes = [
            MenuNode::Separator,
            MenuNode::Entry("file.settings"),
            MenuNode::Separator,
            MenuNode::Entry("file.quit"),
        ];
        assert!(!has_visible(&nodes, &["file.settings", "file.quit"]));
        assert!(has_visible(&nodes, &["file.settings"]));
    }
}
