// SPDX-License-Identifier: GPL-3.0-or-later

//! The menus as data. [`items`] turns the static tree of [`super::menu`] into what a menu shows:
//! texts, shortcuts, availability with the reason, check marks and the expanded lists. The egui
//! menu bar of Windows and Linux draws these items, and so does the native menu bar of macOS
//! ([`native`]), so both always show the same entries in the same order (`shell.md` 2.3 and 14,
//! test 2).

use serde_json::Value;

use super::invocation::{Invocation, ListItem};
use super::keymap::Chord;
use super::menu::{APP_MENU_COMMANDS, MENU, MenuNode};
use super::registry::{self, Check, CommandSpec};
use crate::texts::Texts;

/// What a menu needs to know to build itself. The caller owns all state; the menu only reads it.
#[derive(Clone, Copy)]
pub struct MenuView<'a> {
    /// The texts of the user interface.
    pub texts: &'a Texts,
    /// Whether a command can run now: `Err` carries the Fluent key of the reason.
    pub status: &'a dyn Fn(&CommandSpec) -> Result<(), &'static str>,
    /// The shortcut of a command in the active keymap, as shown.
    pub shortcut: &'a dyn Fn(&CommandSpec) -> Option<String>,
    /// The shortcut as the native menu of macOS reads it (see [`accelerator`]); only the
    /// application menu has one.
    pub accelerator: &'a dyn Fn(&CommandSpec) -> Option<String>,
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

/// A command in a menu: a plain entry, or one item of a list command.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandItem {
    /// The command.
    pub id: &'static str,
    /// The arguments of the call: the item of a list command; `None` for a plain entry.
    pub args: Option<Value>,
    /// The text of the entry.
    pub text: String,
    /// The shortcut in the active keymap, as shown.
    pub shortcut: Option<String>,
    /// The shortcut as the native menu reads it. Only the items of the application menu have
    /// one: every other key goes through the keymap of the shell, which knows the rules of text
    /// fields.
    pub accelerator: Option<String>,
    /// Whether the command can run now.
    pub enabled: bool,
    /// Why it cannot, as text.
    pub reason: Option<String>,
    /// How the entry shows its state.
    pub check: Check,
    /// The state; `None` for entries without a check mark.
    pub checked: Option<bool>,
}

impl CommandItem {
    /// The call the entry makes.
    #[must_use]
    pub fn invocation(&self) -> Invocation {
        match &self.args {
            Some(args) => Invocation::with(self.id, args.clone()),
            None => Invocation::new(self.id),
        }
    }
}

/// One line of a menu.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A command.
    Command(CommandItem),
    /// What stands for a list without entries.
    Placeholder(String),
    /// A submenu.
    Submenu {
        /// Its title.
        title: String,
        /// Its lines.
        items: Vec<Item>,
    },
    /// A line between two groups.
    Separator,
}

/// A menu of the menu bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Top {
    /// The Fluent key of its title; it names the menu (`menu-window`, `menu-help`).
    pub key: &'static str,
    /// Its title.
    pub title: String,
    /// Its lines.
    pub items: Vec<Item>,
}

/// The menus of macOS: the application menu in front of the menus of the bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Native {
    /// The commands of the application menu: About, Settings and Quit. The system adds the
    /// others (Services, Hide, Hide Others, Show All).
    pub app: Vec<CommandItem>,
    /// The texts of the items the system fills in.
    pub system: SystemTexts,
    /// The menus File to Help.
    pub menus: Vec<Top>,
}

/// The texts of the items of the application menu that the system runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemTexts {
    /// The submenu of the services.
    pub services: String,
    /// Hides the application.
    pub hide: String,
    /// Hides the other applications.
    pub hide_others: String,
    /// Shows all applications again.
    pub show_all: String,
}

/// Whether anything of `nodes` is shown.
#[must_use]
pub fn has_visible(nodes: &[MenuNode], skip: &[&str]) -> bool {
    nodes.iter().any(|node| match node {
        MenuNode::Entry(id) => !skip.contains(id),
        MenuNode::List(_) => true,
        MenuNode::Submenu(_, inner) => has_visible(inner, skip),
        MenuNode::Separator => false,
    })
}

/// The titles of the menus of the bar that show anything, with the nodes of each.
pub fn tops<'a>(
    skip: &'a [&str],
) -> impl Iterator<Item = (&'static str, &'static [MenuNode])> + 'a {
    MENU.iter().filter_map(move |node| match node {
        MenuNode::Submenu(title, nodes) if has_visible(nodes, skip) => Some((*title, *nodes)),
        _ => None,
    })
}

/// The lines of `nodes`. A separator stands only between two lines that are shown.
#[must_use]
pub fn items(nodes: &[MenuNode], view: &MenuView<'_>) -> Vec<Item> {
    let mut out = Vec::new();
    let mut shown = false;
    let mut separator = false;
    for node in nodes {
        match node {
            MenuNode::Separator => separator = shown,
            MenuNode::Entry(id) if view.skip.contains(id) => {}
            MenuNode::Submenu(_, inner) if !has_visible(inner, view.skip) => {}
            _ => {
                if separator {
                    out.push(Item::Separator);
                    separator = false;
                }
                shown = true;
                match node {
                    MenuNode::Entry(id) => out.extend(entry(id, view).map(Item::Command)),
                    MenuNode::List(id) => out.extend(list(id, view)),
                    MenuNode::Submenu(title, inner) => out.push(Item::Submenu {
                        title: view.texts.get(title),
                        items: items(inner, view),
                    }),
                    MenuNode::Separator => {}
                }
            }
        }
    }
    out
}

/// The menus of macOS: Spork Imposer holds About, Settings and Quit; File and Help do not repeat
/// them.
#[must_use]
pub fn native(view: &MenuView<'_>) -> Native {
    let view = MenuView {
        skip: &APP_MENU_COMMANDS,
        ..*view
    };
    Native {
        app: APP_MENU_COMMANDS
            .iter()
            .filter_map(|id| {
                let mut item = entry(id, &view)?;
                item.accelerator = registry::get(id).and_then(|spec| (view.accelerator)(spec));
                Some(item)
            })
            .collect(),
        system: SystemTexts {
            services: view.texts.get("menu-app-services"),
            hide: view.texts.get("menu-app-hide"),
            hide_others: view.texts.get("menu-app-hide-others"),
            show_all: view.texts.get("menu-app-show-all"),
        },
        menus: tops(view.skip)
            .map(|(title, nodes)| Top {
                key: title,
                title: view.texts.get(title),
                items: items(nodes, &view),
            })
            .collect(),
    }
}

/// The chord of a macOS keymap as the native menu reads a shortcut: `Cmd+Q`, `Cmd+Shift+,`.
/// What the menu cannot read it leaves out when it builds the item.
#[must_use]
pub fn accelerator(chord: Chord) -> String {
    let text = chord.to_text();
    let (mods, key) = text
        .rsplit_once('+')
        .map_or(("", text.as_str()), |(mods, key)| (mods, key));
    let key = match key {
        "Plus" => "+",
        "Minus" => "-",
        other => other,
    };
    let mut out = String::new();
    for word in mods.split('+').filter(|w| !w.is_empty()) {
        out.push_str(if word == "Mod" { "Cmd" } else { word });
        out.push('+');
    }
    out.push_str(key);
    out
}

/// The commands of `items` in the order they are shown; the items of a list count with the
/// command of the list.
pub fn command_ids(items: &[Item], out: &mut Vec<&'static str>) {
    for item in items {
        match item {
            Item::Command(c) => out.push(c.id),
            Item::Submenu { items, .. } => command_ids(items, out),
            Item::Placeholder(_) | Item::Separator => {}
        }
    }
}

pub(crate) fn entry(id: &str, view: &MenuView<'_>) -> Option<CommandItem> {
    let spec = registry::get(id)?;
    let status = (view.status)(spec);
    Some(CommandItem {
        id: spec.id,
        args: None,
        text: view.texts.get(&spec.title_key()),
        shortcut: (view.shortcut)(spec),
        accelerator: None,
        enabled: status.is_ok(),
        reason: status.err().map(|why| view.texts.get(why)),
        check: spec.check,
        checked: (view.checked)(spec),
    })
}

fn list(id: &str, view: &MenuView<'_>) -> Vec<Item> {
    let Some(spec) = registry::get(id) else {
        return Vec::new();
    };
    let status = (view.status)(spec);
    let items = (view.items)(spec);
    if items.is_empty() {
        return vec![Item::Placeholder(view.texts.get("ui-menu-list-empty"))];
    }
    items
        .into_iter()
        .map(|item| {
            Item::Command(CommandItem {
                id: spec.id,
                args: Some(item.args),
                text: item.label,
                shortcut: None,
                accelerator: None,
                enabled: status.is_ok(),
                reason: status.err().map(|why| view.texts.get(why)),
                check: Check::Radio(""),
                checked: Some(item.checked),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use spork_i18n::Lang;

    use super::*;
    use crate::commands::menu::walk;

    fn with_view<R>(
        status: &dyn Fn(&CommandSpec) -> Result<(), &'static str>,
        lists: &dyn Fn(&CommandSpec) -> Vec<ListItem>,
        run: impl FnOnce(&MenuView<'_>) -> R,
    ) -> R {
        let texts = Texts::new(Lang::En);
        let shortcut = |c: &CommandSpec| c.default_keys(false).first().map(|k| (*k).to_owned());
        let checked = |c: &CommandSpec| (c.id == "view.theme.dark").then_some(true);
        let accelerator = |c: &CommandSpec| (c.id == "file.quit").then(|| "Cmd+Q".to_owned());
        run(&MenuView {
            texts: &texts,
            status,
            shortcut: &shortcut,
            accelerator: &accelerator,
            checked: &checked,
            items: lists,
            skip: &[],
        })
    }

    fn ids(items: &[Item]) -> Vec<&'static str> {
        let mut out = Vec::new();
        command_ids(items, &mut out);
        out
    }

    fn all_ids(tops: &[Top]) -> Vec<&'static str> {
        tops.iter().flat_map(|t| ids(&t.items)).collect()
    }

    /// The commands of the tree in menu order, whatever the lists hold.
    fn tree_ids() -> Vec<&'static str> {
        let mut out: Vec<_> = walk().into_iter().map(|(_, spec)| spec.id).collect();
        out.dedup();
        out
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

    /// `shell.md` 14, test 2: the native menu of macOS holds the same commands in the same order
    /// as the egui menu bar of the other systems; the application menu takes the three commands
    /// that File and Help do not repeat.
    #[test]
    fn the_native_tree_has_the_commands_of_the_egui_tree_in_the_same_order() {
        let ok = |_: &CommandSpec| Ok(());
        // Every list holds one item, so that each list command is in the tree.
        let one = |_: &CommandSpec| {
            vec![ListItem {
                label: "item".into(),
                args: json!({}),
                checked: false,
            }]
        };
        with_view(&ok, &one, |view| {
            let egui_ids: Vec<_> = tops(view.skip)
                .flat_map(|(_, nodes)| ids(&items(nodes, view)))
                .collect();
            assert_eq!(egui_ids, tree_ids(), "the egui bar shows the whole tree");

            let native = native(view);
            let app: Vec<_> = native.app.iter().map(|c| c.id).collect();
            assert_eq!(app, APP_MENU_COMMANDS, "the application menu");
            let rest: Vec<_> = egui_ids
                .iter()
                .copied()
                .filter(|id| !APP_MENU_COMMANDS.contains(id))
                .collect();
            assert_eq!(all_ids(&native.menus), rest);
            let titles: Vec<_> = native.menus.iter().map(|t| t.title.as_str()).collect();
            let egui_titles: Vec<_> = tops(view.skip)
                .map(|(title, _)| view.texts.get(title))
                .collect();
            assert_eq!(titles, egui_titles, "the same menus");
        });
    }

    #[test]
    fn the_native_tree_has_the_same_lines_as_the_egui_tree_but_the_three_commands() {
        let ok = |_: &CommandSpec| Ok(());
        let none = |_: &CommandSpec| Vec::new();
        with_view(&ok, &none, |view| {
            let native = native(view);
            let skipping = MenuView {
                skip: &APP_MENU_COMMANDS,
                ..*view
            };
            for (top, (_, nodes)) in native.menus.iter().zip(tops(&APP_MENU_COMMANDS)) {
                assert_eq!(top.items, items(nodes, &skipping), "{}", top.title);
            }
        });
    }

    #[test]
    fn a_separator_stands_only_between_two_lines() {
        let ok = |_: &CommandSpec| Ok(());
        let none = |_: &CommandSpec| Vec::new();
        with_view(&ok, &none, |view| {
            for top in native(view).menus {
                let first = top.items.first();
                let last = top.items.last();
                assert_ne!(first, Some(&Item::Separator), "{}", top.title);
                assert_ne!(last, Some(&Item::Separator), "{}", top.title);
                assert!(
                    top.items
                        .windows(2)
                        .all(|w| w != [Item::Separator, Item::Separator]),
                    "{}",
                    top.title
                );
            }
        });
    }

    #[test]
    fn a_command_that_cannot_run_says_why() {
        let status = |c: &CommandSpec| {
            if c.id == "file.save" {
                Err("cmd-why-writable")
            } else {
                Ok(())
            }
        };
        let none = |_: &CommandSpec| Vec::new();
        with_view(&status, &none, |view| {
            let native = native(view);
            let file = &native.menus[0];
            let save = file
                .items
                .iter()
                .find_map(|i| match i {
                    Item::Command(c) if c.id == "file.save" => Some(c),
                    _ => None,
                })
                .expect("Save in File");
            assert!(!save.enabled);
            assert_eq!(save.reason, Some(view.texts.get("cmd-why-writable")));
            assert_eq!(save.invocation(), Invocation::new("file.save"));
        });
    }

    #[test]
    fn the_items_of_a_list_carry_their_arguments_and_an_empty_list_a_placeholder() {
        let ok = |_: &CommandSpec| Ok(());
        let lists = |c: &CommandSpec| {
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
        with_view(&ok, &lists, |view| {
            let native = native(view);
            let recent = native.menus[0]
                .items
                .iter()
                .find_map(|i| match i {
                    Item::Submenu { items, .. }
                        if matches!(items.first(), Some(Item::Command(c)) if c.id == "file.open_recent") =>
                    {
                        Some(items)
                    }
                    _ => None,
                })
                .expect("the recent files");
            let Item::Command(first) = &recent[0] else {
                panic!("an item");
            };
            assert_eq!(
                first.invocation(),
                Invocation::with("file.open_recent", json!({"path": "/a/Katalog.sporkjob"}))
            );
            let empty = native.menus[0]
                .items
                .iter()
                .filter_map(|i| match i {
                    Item::Submenu { items, .. } => Some(items),
                    _ => None,
                })
                .any(|items| matches!(items.first(), Some(Item::Placeholder(_))));
            assert!(empty, "a list without entries shows a placeholder");
        });
    }
    #[test]
    fn the_application_menu_carries_its_accelerators_and_the_texts_of_the_system_items() {
        let ok = |_: &CommandSpec| Ok(());
        let none = |_: &CommandSpec| Vec::new();
        with_view(&ok, &none, |view| {
            let native = native(view);
            let quit = native.app.iter().find(|c| c.id == "file.quit").unwrap();
            assert_eq!(quit.accelerator.as_deref(), Some("Cmd+Q"));
            let about = native.app.iter().find(|c| c.id == "help.about").unwrap();
            assert_eq!(about.accelerator, None);
            for text in [
                &native.system.services,
                &native.system.hide,
                &native.system.hide_others,
                &native.system.show_all,
            ] {
                assert!(!text.is_empty() && !text.starts_with("menu-app-"), "{text}");
            }
            for top in &native.menus {
                let mut items = Vec::new();
                collect(&top.items, &mut items);
                assert!(items.iter().all(|c| c.accelerator.is_none()));
            }
        });
    }

    fn collect<'a>(items: &'a [Item], out: &mut Vec<&'a CommandItem>) {
        for item in items {
            match item {
                Item::Command(c) => out.push(c),
                Item::Submenu { items, .. } => collect(items, out),
                Item::Placeholder(_) | Item::Separator => {}
            }
        }
    }

    #[test]
    fn a_chord_reads_as_an_accelerator_of_the_native_menu() {
        let text = |chord: &str| accelerator(Chord::parse(chord).unwrap());
        assert_eq!(text("Mod+Q"), "Cmd+Q");
        assert_eq!(text("Mod+,"), "Cmd+,");
        assert_eq!(text("Mod+Shift+K"), "Cmd+Shift+K");
        assert_eq!(text("Ctrl+Alt+F6"), "Ctrl+Alt+F6");
        assert_eq!(text("F6"), "F6");
        assert_eq!(text("Mod+Plus"), "Cmd++");
        assert_eq!(text("Mod+Minus"), "Cmd+-");
    }
}
