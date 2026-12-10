// SPDX-License-Identifier: GPL-3.0-or-later

//! The command registry (spec `commands.md` 1): one entry per command with its id, default
//! shortcuts and availability. Menu, command palette, shortcuts and buttons all go through it.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::condition::{Cond, Condition, Facts, first_failing};
use super::table::COMMANDS;

/// The menu (or group) a command belongs to. The group names the path of a hit in the command
/// palette (`menu-<group>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    /// File.
    File,
    /// Edit.
    Edit,
    /// Job.
    Job,
    /// Pages.
    Pages,
    /// Sheet.
    Sheet,
    /// Marks.
    Marks,
    /// View.
    View,
    /// Window.
    Window,
    /// Automation.
    Automation,
    /// Help.
    Help,
    /// Tools of the canvas; commands without a menu entry.
    Tool,
    /// Commands of the canvas context menus; without a menu entry.
    Canvas,
}

impl Group {
    /// Fluent key of the name.
    #[must_use]
    pub const fn title_key(self) -> &'static str {
        match self {
            Group::File => "menu-file",
            Group::Edit => "menu-edit",
            Group::Job => "menu-job",
            Group::Pages => "menu-pages",
            Group::Sheet => "menu-sheet",
            Group::Marks => "menu-marks",
            Group::View => "menu-view",
            Group::Window => "menu-window",
            Group::Automation => "menu-automation",
            Group::Help => "menu-help",
            Group::Tool => "menu-tool",
            Group::Canvas => "menu-canvas",
        }
    }
}

/// How a menu shows the state of a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// No check mark.
    None,
    /// A switch: check mark when on.
    Toggle,
    /// One of a group of which exactly one is on.
    Radio(&'static str),
}

/// What a parameter holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamKind {
    /// A number with a unit.
    Number {
        /// Smallest value.
        min: f64,
        /// Largest value.
        max: f64,
        /// Value offered first.
        default: f64,
        /// Unit shown after the number.
        unit: &'static str,
    },
}

/// A value a command needs (spec 1, parameter schema). The palette asks for missing values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamSpec {
    /// Name in the JSON of a pinned command and in the session request.
    pub name: &'static str,
    /// Fluent key of the label.
    pub label: &'static str,
    /// Kind of value.
    pub kind: ParamKind,
}

/// Scale of pages in percent.
pub const P_PERCENT: ParamSpec = ParamSpec {
    name: "percent",
    label: "cmd-param-percent",
    kind: ParamKind::Number {
        min: 1.0,
        max: 1000.0,
        default: 100.0,
        unit: "%",
    },
};

/// Rotation of slots in degrees.
pub const P_DEGREES: ParamSpec = ParamSpec {
    name: "degrees",
    label: "cmd-param-degrees",
    kind: ParamKind::Number {
        min: -360.0,
        max: 360.0,
        default: 90.0,
        unit: "°",
    },
};

/// One command.
#[derive(Clone, Copy, Debug)]
pub struct CommandSpec {
    /// Stable id `<area>.<action>`; it appears in keymaps, pinned commands and tests.
    pub id: &'static str,
    /// Menu or group.
    pub group: Group,
    /// Default shortcuts of the preset "Standard", in the notation of `shell.md` 8.1.
    pub keys: &'static [&'static str],
    /// Shortcuts on macOS when they differ.
    pub mac_keys: &'static [&'static str],
    /// Conditions of availability; all must hold.
    pub when: Cond,
    /// The command changes the job: it is also only available for a writable document and
    /// while no transaction is open (spec 2).
    pub edits: bool,
    /// The command has no entry in the menus (tools, canvas, tab switching).
    pub hidden: bool,
    /// Check mark in menus.
    pub check: Check,
    /// The command takes a list of items (recent files, formats …); each item is a hit of its
    /// own in the palette.
    pub list: bool,
    /// Values the command needs.
    pub params: &'static [ParamSpec],
    /// The command runs the action of another one, with its own menu place, title and shortcut.
    pub alias_of: Option<&'static str>,
}

/// Starts the entry of a command.
#[must_use]
pub const fn cmd(
    id: &'static str,
    group: Group,
    keys: &'static [&'static str],
    when: Cond,
) -> CommandSpec {
    CommandSpec {
        id,
        group,
        keys,
        mac_keys: &[],
        when,
        edits: false,
        hidden: false,
        check: Check::None,
        list: false,
        params: &[],
        alias_of: None,
    }
}

impl CommandSpec {
    /// The command changes the job.
    #[must_use]
    pub const fn edits(mut self) -> Self {
        self.edits = true;
        self
    }

    /// The command has no menu entry.
    #[must_use]
    pub const fn hidden(mut self) -> Self {
        self.hidden = true;
        self
    }

    /// The command is a switch.
    #[must_use]
    pub const fn toggle(mut self) -> Self {
        self.check = Check::Toggle;
        self
    }

    /// The command is one of a radio group.
    #[must_use]
    pub const fn radio(mut self, group: &'static str) -> Self {
        self.check = Check::Radio(group);
        self
    }

    /// The command takes a list of items.
    #[must_use]
    pub const fn list(mut self) -> Self {
        self.list = true;
        self
    }

    /// The command is an alias.
    #[must_use]
    pub const fn alias(mut self, target: &'static str) -> Self {
        self.alias_of = Some(target);
        self
    }

    /// Shortcuts on macOS.
    #[must_use]
    pub const fn mac(mut self, keys: &'static [&'static str]) -> Self {
        self.mac_keys = keys;
        self
    }

    /// A parameter; the command asks for it.
    #[must_use]
    pub const fn param(mut self, param: &'static [ParamSpec]) -> Self {
        self.params = param;
        self
    }

    /// Fluent key of the title.
    #[must_use]
    pub fn title_key(&self) -> String {
        key_of(self.id, "")
    }

    /// Fluent key of the search words.
    #[must_use]
    pub fn keywords_key(&self) -> String {
        key_of(self.id, "-keywords")
    }

    /// Fluent key of the text of a list item (`{ $item }`).
    #[must_use]
    pub fn item_key(&self) -> String {
        key_of(self.id, "-item")
    }

    /// Default shortcuts on the given system.
    #[must_use]
    pub fn default_keys(&self, mac: bool) -> &'static [&'static str] {
        if mac && !self.mac_keys.is_empty() {
            self.mac_keys
        } else {
            self.keys
        }
    }

    /// The conditions with the implicit ones of a command that edits the job.
    pub fn conditions(&self) -> impl Iterator<Item = Condition> + '_ {
        let implicit: &[Condition] = if self.edits {
            &[Condition::Writable, Condition::NoTx]
        } else {
            &[]
        };
        implicit.iter().chain(self.when.iter()).copied()
    }

    /// `Ok` when the command is available; else the condition that fails first.
    pub fn availability(&self, facts: &Facts) -> Result<(), Condition> {
        let all: Vec<Condition> = self.conditions().collect();
        match first_failing(&all, facts) {
            Some(failing) => Err(failing),
            None => Ok(()),
        }
    }

    /// The command whose action this one runs: itself, or its alias target.
    #[must_use]
    pub fn target(&self) -> &'static str {
        self.alias_of.unwrap_or(self.id)
    }
}

/// Fluent key `cmd-<id>` with `.` and `_` written as `-`.
fn key_of(id: &str, suffix: &str) -> String {
    let mut key = String::with_capacity(id.len() + suffix.len() + 4);
    key.push_str("cmd-");
    key.extend(
        id.chars()
            .map(|c| if c == '.' || c == '_' { '-' } else { c }),
    );
    key.push_str(suffix);
    key
}

/// All commands, in menu order.
#[must_use]
pub fn all() -> &'static [CommandSpec] {
    COMMANDS
}

/// The command with this id.
#[must_use]
pub fn get(id: &str) -> Option<&'static CommandSpec> {
    static INDEX: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    let index = INDEX.get_or_init(|| {
        COMMANDS
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id, i))
            .collect()
    });
    index.get(id).map(|&i| &COMMANDS[i])
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use spork_i18n::Lang;

    use super::*;
    use crate::commands::condition::{Condition, Kind, Selection};
    use crate::texts::Texts;

    fn facts_with_doc() -> Facts {
        Facts {
            doc: true,
            layout: true,
            ..Facts::default()
        }
    }

    #[test]
    fn ids_and_message_keys_are_unique() {
        let mut ids = HashSet::new();
        let mut keys = HashSet::new();
        for c in all() {
            assert!(ids.insert(c.id), "{} twice", c.id);
            assert!(keys.insert(c.title_key()), "key of {} twice", c.id);
            assert!(c.id.contains('.'), "{} has no area", c.id);
            assert!(
                c.id.chars().all(|ch| ch.is_ascii_lowercase()
                    || ch.is_ascii_digit()
                    || ch == '.'
                    || ch == '_'),
                "{} is not snake_case",
                c.id
            );
        }
        assert!(all().len() > 250, "{} commands", all().len());
    }

    #[test]
    fn every_command_has_texts_in_both_languages() {
        for lang in Lang::ALL {
            let texts = Texts::new(lang);
            for c in all() {
                assert!(texts.has(&c.title_key()), "{lang}: {}", c.title_key());
                let keywords = c.keywords_key();
                assert!(texts.has(&keywords), "{lang}: {keywords}");
                assert!(
                    !texts.get(&keywords).trim().is_empty(),
                    "{lang}: {keywords} is empty"
                );
                assert!(texts.has(c.group.title_key()), "{lang}: group of {}", c.id);
                if c.list {
                    assert!(texts.has(&c.item_key()), "{lang}: {}", c.item_key());
                }
                for p in c.params {
                    assert!(texts.has(p.label), "{lang}: {}", p.label);
                }
            }
        }
    }

    #[test]
    fn aliases_point_to_commands_that_are_not_aliases() {
        let aliases: Vec<_> = all().iter().filter(|c| c.alias_of.is_some()).collect();
        let ids: Vec<_> = aliases.iter().map(|c| c.id).collect();
        assert_eq!(ids, ["marks.toggle_all", "view.guides.show"]);
        for c in aliases {
            let target =
                get(c.alias_of.unwrap()).unwrap_or_else(|| panic!("{} has no target", c.id));
            assert!(target.alias_of.is_none(), "{} points to an alias", c.id);
            assert_eq!(c.target(), target.id);
            assert_eq!(c.check, target.check, "{} shows another check", c.id);
        }
    }

    #[test]
    fn a_command_that_edits_needs_a_writable_document_and_no_transaction() {
        let rotate = get("pages.rotate.cw").unwrap();
        assert!(rotate.edits);
        let mut facts = facts_with_doc();
        facts.selection = Selection::with(&[(Kind::Page, 2)]);
        assert_eq!(rotate.availability(&facts), Ok(()));

        facts.read_only = true;
        assert_eq!(rotate.availability(&facts), Err(Condition::Writable));
        facts.read_only = false;
        facts.tx_open = true;
        assert_eq!(rotate.availability(&facts), Err(Condition::NoTx));
        facts.tx_open = false;
        facts.selection = Selection::default();
        assert_eq!(rotate.availability(&facts), Err(Condition::Sel(Kind::Page)));
    }

    #[test]
    fn conditions_follow_the_table_of_the_spec() {
        let mut facts = Facts::default();
        let any_of = |id: &str, facts: &Facts| get(id).unwrap().availability(facts).is_ok();
        assert!(any_of("file.new", &facts));
        assert!(!any_of("file.save_as", &facts), "no document");

        facts.doc = true;
        assert!(any_of("file.save_as", &facts));
        assert!(any_of("file.save", &facts));
        assert!(!any_of("automation.copy_cli", &facts), "not saved");
        facts.saved = true;
        assert!(any_of("automation.copy_cli", &facts));
        facts.read_only = true;
        assert!(!any_of("file.save", &facts), "read-only");

        // Cut and copy: slots of the free montage or marks.
        let mut facts = facts_with_doc();
        facts.selection = Selection::with(&[(Kind::Slot, 1)]);
        assert!(!any_of("edit.copy", &facts), "slot of a generated layout");
        facts.generator = Some(crate::commands::GenKind::Manual);
        assert!(any_of("edit.copy", &facts));
        facts.generator = Some(crate::commands::GenKind::StepRepeat);
        facts.selection = Selection::with(&[(Kind::Mark, 1)]);
        assert!(any_of("edit.copy", &facts), "marks work in every layout");

        // Align needs two slots, distribute three.
        let mut facts = facts_with_doc();
        facts.generator = Some(crate::commands::GenKind::Manual);
        facts.selection = Selection::with(&[(Kind::Slot, 2)]);
        assert!(any_of("sheet.align.left", &facts));
        assert!(!any_of("sheet.align.distribute_h", &facts));
        facts.selection = Selection::with(&[(Kind::Slot, 3)]);
        assert!(any_of("sheet.align.distribute_h", &facts));
        assert!(!any_of("sheet.slots.swap", &facts), "exactly two");

        // Single keys wait while a field has the focus.
        let mut facts = facts_with_doc();
        assert!(any_of("sheet.flip", &facts));
        facts.text_focus = true;
        assert!(!any_of("sheet.flip", &facts));
        assert!(
            any_of("sheet.next", &facts),
            "Page Down is not a single key"
        );
    }

    #[test]
    fn every_reason_has_a_text_in_both_languages() {
        let mut conditions: Vec<Condition> = Vec::new();
        for c in all() {
            conditions.extend(c.conditions());
        }
        for kind in Kind::ALL {
            conditions.push(Condition::Sel(kind));
            conditions.push(Condition::Sel1(kind));
        }
        for lang in Lang::ALL {
            let texts = Texts::new(lang);
            for condition in &conditions {
                if matches!(condition, Condition::Always) {
                    continue;
                }
                assert!(
                    texts.has(condition.why()),
                    "{lang}: {} for {condition:?}",
                    condition.why()
                );
            }
            assert!(texts.has("cmd-why-not-yet"));
        }
    }
}
