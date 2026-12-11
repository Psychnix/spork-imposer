// SPDX-License-Identifier: GPL-3.0-or-later

//! Keymaps (spec `shell.md` 8 and `commands.md` 1): chords in the notation of the files, the
//! presets "Standard" and "Ohne Einzeltasten", overrides from `keymap.json`, conflicts, the
//! shortcuts the system keeps for itself, and the resolution of key presses to commands.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use egui::{Key, Modifiers};
use serde::Deserialize;
use serde_json::{Value, json};

use super::invocation::Invocation;
use super::registry;
use crate::texts::Texts;

/// The operating system, as far as shortcuts differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    /// Windows.
    Windows,
    /// macOS.
    Mac,
    /// Linux and the other systems.
    Linux,
}

impl Os {
    /// The system the program runs on.
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Os::Mac
        } else if cfg!(target_os = "windows") {
            Os::Windows
        } else {
            Os::Linux
        }
    }
}

/// A key with modifiers, as written in the keymap files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Chord {
    /// `Mod`: Ctrl on Windows and Linux, Cmd on macOS.
    pub primary: bool,
    /// `Ctrl`: the Control key of macOS; the same as `Mod` elsewhere.
    pub ctrl: bool,
    /// `Shift`.
    pub shift: bool,
    /// `Alt`.
    pub alt: bool,
    /// The key.
    pub key: Key,
}

impl Chord {
    /// Reads `Mod+Shift+K`, `F6`, `PageDown`, `Mod+,`. `None` for anything else.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (mods, key) = match text.rsplit_once('+') {
            // "Mod++" would be the plus key; it is written "Mod+Plus".
            Some((_, "")) => return None,
            Some((mods, key)) => (Some(mods), key),
            None => (None, text),
        };
        let mut chord = Chord {
            primary: false,
            ctrl: false,
            shift: false,
            alt: false,
            key: parse_key(key)?,
        };
        for word in mods.into_iter().flat_map(|m| m.split('+')) {
            let flag = match word {
                "Mod" => &mut chord.primary,
                "Ctrl" => &mut chord.ctrl,
                "Shift" => &mut chord.shift,
                "Alt" => &mut chord.alt,
                _ => return None,
            };
            if *flag {
                return None;
            }
            *flag = true;
        }
        Some(chord)
    }

    /// The chord of a key press. `None` when the notation of the files has no word for the key,
    /// so what comes back can always be written to a keymap file and read again.
    #[must_use]
    pub fn from_press(os: Os, modifiers: &Modifiers, key: Key) -> Option<Self> {
        let (primary, ctrl) = if os == Os::Mac {
            (modifiers.mac_cmd, modifiers.ctrl)
        } else {
            (modifiers.ctrl, false)
        };
        let chord = Chord {
            primary,
            ctrl,
            shift: modifiers.shift,
            alt: modifiers.alt,
            key,
        };
        (Chord::parse(&chord.to_text()) == Some(chord)).then_some(chord)
    }

    /// The notation of the files.
    #[must_use]
    pub fn to_text(self) -> String {
        let mut out = String::new();
        for (on, word) in [
            (self.primary, "Mod"),
            (self.ctrl, "Ctrl"),
            (self.shift, "Shift"),
            (self.alt, "Alt"),
        ] {
            if on {
                out.push_str(word);
                out.push('+');
            }
        }
        out.push_str(&key_text(self.key));
        out
    }

    /// The chord as the system sees it: where Control and Mod are one key, they are one flag.
    #[must_use]
    pub fn norm(self, os: Os) -> Self {
        if os == Os::Mac || !self.ctrl {
            self
        } else {
            Self {
                primary: true,
                ctrl: false,
                ..self
            }
        }
    }

    /// A character key without Mod, Ctrl or Alt: it types a character into a field that has the
    /// focus, so it only works elsewhere (`no_text_focus`). Shift does not count.
    #[must_use]
    pub fn is_single_key(self) -> bool {
        !self.primary && !self.ctrl && !self.alt && is_character_key(self.key)
    }

    /// Whether a key press with these modifiers is this chord.
    #[must_use]
    pub fn matches(self, os: Os, modifiers: &Modifiers, key: Key) -> bool {
        let chord = self.norm(os);
        let plus_pair = chord.key == Key::Plus && matches!(key, Key::Plus | Key::Equals);
        if key != chord.key && !plus_pair {
            return false;
        }
        // "+" needs Shift on many layouts: the shift state does not tell the two apart.
        let shift_ok = plus_pair || modifiers.shift == chord.shift;
        let (primary, ctrl) = if os == Os::Mac {
            (modifiers.mac_cmd, modifiers.ctrl)
        } else {
            (modifiers.ctrl, false)
        };
        shift_ok && modifiers.alt == chord.alt && primary == chord.primary && ctrl == chord.ctrl
    }

    /// Whether one key press can be both chords. This is `matches` seen from the chords: the
    /// plus key ignores Shift and also answers to the equals key, so `Mod+Plus` overlaps
    /// `Mod+Shift+Plus` and `Mod+Equals`, although the chords differ.
    #[must_use]
    pub fn overlaps(self, other: Self, os: Os) -> bool {
        let (a, b) = (self.norm(os), other.norm(os));
        let plus = a.key == Key::Plus || b.key == Key::Plus;
        let keys = a.key == b.key
            || (plus
                && matches!(
                    (a.key, b.key),
                    (Key::Plus | Key::Equals, Key::Plus | Key::Equals)
                ));
        keys && (plus || a.shift == b.shift)
            && (a.primary, a.ctrl, a.alt) == (b.primary, b.ctrl, b.alt)
    }

    /// The text shown: "Strg+Umschalt+K" (German), "Ctrl+Shift+K" (English), "⇧⌘K" (macOS).
    #[must_use]
    pub fn display(self, os: Os, texts: &Texts) -> String {
        let chord = self.norm(os);
        let key = key_label(chord.key, texts);
        if os == Os::Mac {
            let mut out = String::new();
            for (on, symbol) in [
                (chord.ctrl, '⌃'),
                (chord.alt, '⌥'),
                (chord.shift, '⇧'),
                (chord.primary, '⌘'),
            ] {
                if on {
                    out.push(symbol);
                }
            }
            out.push_str(&key);
            return out;
        }
        let mut parts = Vec::new();
        if chord.primary {
            parts.push(texts.get("key-ctrl"));
        }
        if chord.alt {
            parts.push(texts.get("key-alt"));
        }
        if chord.shift {
            parts.push(texts.get("key-shift"));
        }
        parts.push(key);
        parts.join("+")
    }
}

/// Keys that type a character.
fn is_character_key(key: Key) -> bool {
    !matches!(
        key,
        Key::ArrowDown
            | Key::ArrowLeft
            | Key::ArrowRight
            | Key::ArrowUp
            | Key::Escape
            | Key::Tab
            | Key::Backspace
            | Key::Enter
            | Key::Insert
            | Key::Delete
            | Key::Home
            | Key::End
            | Key::PageUp
            | Key::PageDown
            | Key::F1
            | Key::F2
            | Key::F3
            | Key::F4
            | Key::F5
            | Key::F6
            | Key::F7
            | Key::F8
            | Key::F9
            | Key::F10
            | Key::F11
            | Key::F12
            | Key::F13
            | Key::F14
            | Key::F15
            | Key::F16
            | Key::F17
            | Key::F18
            | Key::F19
            | Key::F20
    )
}

fn parse_key(text: &str) -> Option<Key> {
    // Letters are written in capitals, so that a file reads the same on every system.
    if text.len() == 1 && text.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    Key::from_name(text)
}

/// The notation of a key in the files.
fn key_text(key: Key) -> String {
    match key {
        Key::Plus => "Plus".to_owned(),
        Key::Minus => "Minus".to_owned(),
        _ => key.symbol_or_name().to_owned(),
    }
}

/// The name of a key on the screen.
fn key_label(key: Key, texts: &Texts) -> String {
    let id = match key {
        Key::Delete => "key-delete",
        Key::Space => "key-space",
        Key::Enter => "key-enter",
        Key::Escape => "key-escape",
        Key::Backspace => "key-backspace",
        Key::Tab => "key-tab",
        Key::PageUp => "key-page-up",
        Key::PageDown => "key-page-down",
        Key::Home => "key-home",
        Key::End => "key-end",
        Key::Plus => "key-plus",
        Key::Minus => "key-minus",
        _ => return key.symbol_or_name().to_owned(),
    };
    texts.get(id)
}

/// The two presets (`commands.md` 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    /// The standard keymap.
    Standard,
    /// No key without Mod, Alt or Cmd, except function, arrow and page keys.
    NoSingleKeys,
}

impl Preset {
    fn name(self) -> &'static str {
        match self {
            Preset::Standard => "standard",
            Preset::NoSingleKeys => "no_single_keys",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name {
            "standard" => Some(Preset::Standard),
            "no_single_keys" => Some(Preset::NoSingleKeys),
            _ => None,
        }
    }
}

/// Shortcuts of calls with arguments: the seven workspaces (`shell.md` 4.2).
const WORKSPACE_KEYS: [(&str, &str); 7] = [
    ("start", "Mod+Alt+1"),
    ("pages", "Mod+Alt+2"),
    ("impose", "Mod+Alt+3"),
    ("marks", "Mod+Alt+4"),
    ("folding", "Mod+Alt+5"),
    ("output", "Mod+Alt+6"),
    ("automation", "Mod+Alt+7"),
];

/// Shortcuts the system keeps for itself; the program does not offer them (`shell.md` 8.2).
#[must_use]
pub fn reserved(os: Os) -> Vec<Chord> {
    let texts: &[&str] = match os {
        Os::Mac => &["Mod+Q", "Mod+H", "Mod+Alt+H", "Mod+M", "Mod+Tab"],
        Os::Windows => &["Alt+F4", "Alt+Tab"],
        Os::Linux => &["Alt+Tab"],
    };
    texts.iter().filter_map(|t| Chord::parse(t)).collect()
}

/// What reading a keymap file left aside.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// Entries with a notation that is invalid or a chord the system keeps: `id: text`.
    pub skipped: Vec<String>,
    /// Ids that no command has. They stay in the keymap, marked unknown.
    pub unknown: Vec<String>,
}

/// A keymap: the chords of every command, by the text of the call (`id` or `id?{json}`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keymap {
    os: Os,
    base: Preset,
    map: BTreeMap<String, Vec<Chord>>,
}

/// Two or more commands on one chord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// The chord, as the system sees it.
    pub chord: Chord,
    /// The calls that use it.
    pub calls: Vec<String>,
}

impl Keymap {
    /// A preset.
    #[must_use]
    pub fn preset(preset: Preset, os: Os) -> Self {
        let mut map: BTreeMap<String, Vec<Chord>> = BTreeMap::new();
        for spec in registry::all() {
            let chords: Vec<Chord> = spec
                .default_keys(os == Os::Mac)
                .iter()
                .map(|text| Chord::parse(text).unwrap_or_else(|| panic!("{}: key {text}", spec.id)))
                .map(|chord| match preset {
                    Preset::Standard => chord,
                    Preset::NoSingleKeys => without_single_key(chord),
                })
                .collect();
            if !chords.is_empty() {
                map.insert(spec.id.to_owned(), chords);
            }
        }
        for (workspace, keys) in WORKSPACE_KEYS {
            let call = Invocation::with("window.workspace", json!({ "id": workspace }));
            let chord = Chord::parse(keys).expect("workspace key");
            map.insert(call.to_text(), vec![chord]);
        }
        Self {
            os,
            base: preset,
            map,
        }
    }

    /// The system this keymap is for.
    #[must_use]
    pub fn os(&self) -> Os {
        self.os
    }

    /// The preset it started from.
    #[must_use]
    pub fn base(&self) -> Preset {
        self.base
    }

    /// The chords of a call, in order of preference.
    #[must_use]
    pub fn chords(&self, call: &str) -> &[Chord] {
        self.map.get(call).map_or(&[], Vec::as_slice)
    }

    /// The first chord of a call, as shown next to the entry of a menu.
    #[must_use]
    pub fn label(&self, call: &str, texts: &Texts) -> Option<String> {
        self.chords(call).first().map(|c| c.display(self.os, texts))
    }

    /// Every call with chords.
    pub fn calls(&self) -> impl Iterator<Item = (&str, &[Chord])> {
        self.map.iter().map(|(k, v)| (k.as_str(), v.as_slice()))
    }

    /// Replaces the chords of a call. A chord the system keeps is refused and nothing changes.
    ///
    /// # Errors
    /// The refused chord.
    pub fn set(&mut self, call: &str, chords: Vec<Chord>) -> Result<(), Chord> {
        let reserved = reserved(self.os);
        if let Some(bad) = chords.iter().find(|c| reserved.contains(&c.norm(self.os))) {
            return Err(*bad);
        }
        if chords.is_empty() {
            self.map.remove(call);
        } else {
            self.map.insert(call.to_owned(), chords);
        }
        Ok(())
    }

    /// Back to the chords of the preset, for one call.
    pub fn reset(&mut self, call: &str) {
        let base = Self::preset(self.base, self.os);
        match base.map.get(call) {
            Some(chords) => {
                self.map.insert(call.to_owned(), chords.clone());
            }
            None => {
                self.map.remove(call);
            }
        }
    }

    /// Back to the preset, for all calls. Calls of unknown commands stay.
    pub fn reset_all(&mut self) {
        let unknown: Vec<_> = self
            .map
            .iter()
            .filter(|(call, _)| !is_known(call))
            .map(|(call, chords)| (call.clone(), chords.clone()))
            .collect();
        *self = Self::preset(self.base, self.os);
        self.map.extend(unknown);
    }

    /// The call that already uses `chord`, other than `except`.
    #[must_use]
    pub fn conflict(&self, chord: Chord, except: &str) -> Option<&str> {
        self.map
            .iter()
            .filter(|(call, _)| call.as_str() != except)
            .find(|(_, chords)| chords.iter().any(|c| c.overlaps(chord, self.os)))
            .map(|(call, _)| call.as_str())
    }

    /// All chords that more than one call answers to, also when the chords differ but one key
    /// press fits both (`Chord::overlaps`). Every shortcut is one global area for now; panel and
    /// canvas scopes come with their milestones.
    #[must_use]
    pub fn conflicts(&self) -> Vec<Conflict> {
        let all: BTreeSet<Chord> = self
            .map
            .values()
            .flatten()
            .map(|chord| chord.norm(self.os))
            .collect();
        let mut seen: BTreeSet<BTreeSet<&str>> = BTreeSet::new();
        let mut out = Vec::new();
        for chord in all {
            let calls: BTreeSet<&str> = self
                .map
                .iter()
                .filter(|(_, chords)| chords.iter().any(|c| c.overlaps(chord, self.os)))
                .map(|(call, _)| call.as_str())
                .collect();
            // One collision of the same calls is reported once, under its first chord.
            if calls.len() > 1 && seen.insert(calls.clone()) {
                out.push(Conflict {
                    chord,
                    calls: calls.into_iter().map(str::to_owned).collect(),
                });
            }
        }
        out
    }

    /// The call of a key press. `text_focus`: a field has the keyboard, which keeps the keys it
    /// types and edits with (`shell.md` 8.3). Availability is the caller's to check.
    #[must_use]
    pub fn resolve(&self, modifiers: &Modifiers, key: Key, text_focus: bool) -> Option<Invocation> {
        // Two calls on one chord are a conflict that `conflicts` reports; the first in the order
        // of the ids runs.
        let (call, _) = self.map.iter().find(|(_, chords)| {
            chords.iter().any(|c| {
                c.matches(self.os, modifiers, key) && !(text_focus && field_keeps(c.norm(self.os)))
            })
        })?;
        Invocation::parse(call)
    }

    /// Takes the first key press of this frame that is a shortcut, so no widget sees it.
    pub fn poll(&self, ctx: &egui::Context, text_focus: bool) -> Option<Invocation> {
        self.poll_except(ctx, text_focus, &[])
    }

    /// Like [`Self::poll`], but a key in `claimed` is left to the widget that handles it itself.
    pub fn poll_except(
        &self,
        ctx: &egui::Context,
        text_focus: bool,
        claimed: &[Key],
    ) -> Option<Invocation> {
        ctx.input_mut(|input| {
            let at = input.events.iter().position(|event| {
                matches!(event, egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. }
                    if !claimed.contains(key) && self.resolve(modifiers, *key, text_focus).is_some())
            })?;
            let egui::Event::Key { key, modifiers, .. } = input.events.remove(at) else {
                return None;
            };
            self.resolve(&modifiers, key, text_focus)
        })
    }

    /// Reads `keymap.json` (spec 8.2).
    ///
    /// # Errors
    /// The text is no keymap file of version 1.
    pub fn from_file(text: &str, os: Os) -> Result<(Self, ImportReport), String> {
        let file: File = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if file.spork_keymap != 1 {
            return Err(format!("unsupported keymap version {}", file.spork_keymap));
        }
        let base = match &file.base {
            None => Preset::Standard,
            Some(name) => Preset::from_name(name).ok_or_else(|| format!("unknown base {name}"))?,
        };
        let mut keymap = Self::preset(base, os);
        let mut report = ImportReport::default();
        let reserved = reserved(os);
        for (call, chords) in file.bindings {
            let mut parsed = Vec::new();
            for text in chords {
                match Chord::parse(&text) {
                    Some(chord) if !reserved.contains(&chord.norm(os)) => parsed.push(chord),
                    _ => report.skipped.push(format!("{call}: {text}")),
                }
            }
            if !is_known(&call) {
                report.unknown.push(call.clone());
            }
            if parsed.is_empty() {
                keymap.map.remove(&call);
            } else {
                keymap.map.insert(call, parsed);
            }
        }
        Ok((keymap, report))
    }

    /// The file for this keymap: only what differs from the preset (spec 8.2).
    #[must_use]
    pub fn to_file(&self) -> String {
        let base = Self::preset(self.base, self.os);
        let mut bindings = serde_json::Map::new();
        for (call, chords) in &self.map {
            if base.map.get(call) != Some(chords) {
                bindings.insert(call.clone(), chords_json(chords));
            }
        }
        for call in base.map.keys().filter(|call| !self.map.contains_key(*call)) {
            bindings.insert(call.clone(), Value::Array(Vec::new()));
        }
        let file = json!({
            "spork_keymap": 1,
            "base": self.base.name(),
            "bindings": Value::Object(bindings),
        });
        serde_json::to_string_pretty(&file).expect("a keymap file is plain JSON") + "\n"
    }

    /// The keymap the settings name. A file that cannot be read gives the standard keymap and a
    /// message for the status line.
    #[must_use]
    pub fn from_settings(
        setting: &spork_session::Keymap,
        config_dir: &Path,
        os: Os,
    ) -> (Self, Option<String>) {
        match setting {
            spork_session::Keymap::Standard => (Self::preset(Preset::Standard, os), None),
            spork_session::Keymap::NoSingleKeys => (Self::preset(Preset::NoSingleKeys, os), None),
            spork_session::Keymap::File(name) => {
                let path = config_dir.join(name);
                let loaded = std::fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|text| Self::from_file(&text, os));
                match loaded {
                    Ok((keymap, _)) => (keymap, None),
                    Err(e) => (
                        Self::preset(Preset::Standard, os),
                        Some(format!("{name}: {e}")),
                    ),
                }
            }
        }
    }
}

fn chords_json(chords: &[Chord]) -> Value {
    Value::Array(chords.iter().map(|c| Value::String(c.to_text())).collect())
}

fn is_known(call: &str) -> bool {
    let id = call.split_once('?').map_or(call, |(id, _)| id);
    registry::get(id).is_some()
}

/// Preset "Ohne Einzeltasten": a character key gets Alt; Shift+Space gets Mod.
fn without_single_key(chord: Chord) -> Chord {
    if !chord.is_single_key() {
        chord
    } else if chord.key == Key::Space {
        Chord {
            primary: true,
            ..chord
        }
    } else {
        Chord { alt: true, ..chord }
    }
}

/// Keys and chords a field with the keyboard keeps for typing and editing.
fn field_keeps(chord: Chord) -> bool {
    if chord.is_single_key() {
        return true;
    }
    let plain = !chord.primary && !chord.ctrl && !chord.alt;
    let editing = matches!(
        chord.key,
        Key::Delete
            | Key::Backspace
            | Key::Home
            | Key::End
            | Key::ArrowDown
            | Key::ArrowLeft
            | Key::ArrowRight
            | Key::ArrowUp
            | Key::Enter
    );
    let text_chord = chord.primary
        && !chord.alt
        && !chord.ctrl
        && matches!(
            chord.key,
            Key::Z | Key::Y | Key::X | Key::C | Key::V | Key::A
        );
    (plain && editing) || text_chord
}

#[derive(Deserialize)]
struct File {
    spork_keymap: u32,
    #[serde(default)]
    base: Option<String>,
    #[serde(default)]
    bindings: BTreeMap<String, Vec<String>>,
}

#[cfg(test)]
mod tests {
    use spork_i18n::Lang;

    use super::*;

    const SYSTEMS: [Os; 3] = [Os::Windows, Os::Mac, Os::Linux];
    const PRESETS: [Preset; 2] = [Preset::Standard, Preset::NoSingleKeys];

    fn chord(text: &str) -> Chord {
        Chord::parse(text).unwrap_or_else(|| panic!("{text}"))
    }

    fn mods(text: &str, os: Os) -> Modifiers {
        let c = chord(text);
        Modifiers {
            alt: c.alt,
            ctrl: c.ctrl || (c.primary && os != Os::Mac),
            shift: c.shift,
            mac_cmd: c.primary && os == Os::Mac,
            command: c.primary,
        }
    }

    #[test]
    fn the_notation_is_read_and_written_the_same_way() {
        for text in [
            "Mod+Shift+K",
            "F6",
            "PageDown",
            "Mod+,",
            "Mod+/",
            "Mod+Alt+Plus",
            "Mod+Minus",
            "Shift+Space",
            "Ctrl+Tab",
            "Delete",
            "1",
            "Mod+Alt+1",
        ] {
            assert_eq!(chord(text).to_text(), text, "{text}");
        }
        for bad in [
            "",
            "mod+a",
            "Mod+a",
            "Win+K",
            "Mod+Mod+K",
            "Mod+",
            "Mod+Shift",
            "+",
            "Hyper+K",
        ] {
            assert_eq!(Chord::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn every_default_key_of_every_command_is_valid_on_every_system() {
        for os in SYSTEMS {
            for preset in PRESETS {
                let keymap = Keymap::preset(preset, os);
                let with_keys = registry::all()
                    .iter()
                    .filter(|c| !c.default_keys(os == Os::Mac).is_empty())
                    .count();
                assert!(with_keys > 60, "{with_keys} commands have shortcuts");
                assert_eq!(
                    keymap.calls().count(),
                    with_keys + WORKSPACE_KEYS.len(),
                    "{os:?} {preset:?}"
                );
            }
        }
    }

    #[test]
    fn shortcuts_are_shown_by_system_and_language() {
        let de = Texts::new(Lang::De);
        let en = Texts::new(Lang::En);
        assert_eq!(
            chord("Mod+Shift+K").display(Os::Windows, &de),
            "Strg+Umschalt+K"
        );
        assert_eq!(chord("Mod+Shift+K").display(Os::Linux, &en), "Ctrl+Shift+K");
        assert_eq!(chord("Mod+Shift+K").display(Os::Mac, &en), "⇧⌘K");
        assert_eq!(chord("PageDown").display(Os::Linux, &de), "Bild↓");
        assert_eq!(chord("Mod+,").display(Os::Windows, &de), "Strg+,");
        assert_eq!(
            chord("Mod+Alt+Plus").display(Os::Windows, &en),
            "Ctrl+Alt+Plus"
        );
        assert_eq!(chord("Ctrl+Tab").display(Os::Windows, &en), "Ctrl+Tab");
        assert_eq!(chord("Ctrl+Tab").display(Os::Mac, &en), "⌃Tab");
        assert_eq!(chord("1").display(Os::Linux, &en), "1");
    }

    /// Spec `commands.md` 15 no. 3.
    #[test]
    fn no_single_keys_preset() {
        for os in SYSTEMS {
            let keymap = Keymap::preset(Preset::NoSingleKeys, os);
            for (call, chords) in keymap.calls() {
                for c in chords {
                    assert!(
                        !c.is_single_key(),
                        "{os:?}: {call} has the single key {}",
                        c.to_text()
                    );
                }
            }
            let key = |call: &str| keymap.chords(call).first().map(|c| c.to_text());
            assert_eq!(key("sheet.flip").as_deref(), Some("Alt+F"));
            assert_eq!(key("view.mode.sheet").as_deref(), Some("Alt+1"));
            assert_eq!(key("tool.select").as_deref(), Some("Alt+V"));
            assert_eq!(key("view.focus_mode").as_deref(), Some("Mod+Shift+Space"));
            // Keys that are no characters stay.
            assert_eq!(key("sheet.next").as_deref(), Some("PageDown"));
            assert_eq!(key("edit.delete").as_deref(), Some("Delete"));
            assert_eq!(key("help.context").as_deref(), Some("F1"));
        }
        let standard = Keymap::preset(Preset::Standard, Os::Linux);
        assert!(
            standard
                .calls()
                .flat_map(|(_, c)| c)
                .any(|c| c.is_single_key()),
            "the standard keymap has single keys"
        );
    }

    /// Spec `commands.md` 15 no. 4.
    #[test]
    fn no_conflicts() {
        for os in SYSTEMS {
            for preset in PRESETS {
                let conflicts = Keymap::preset(preset, os).conflicts();
                assert!(conflicts.is_empty(), "{os:?} {preset:?}: {conflicts:?}");
            }
        }
    }

    #[test]
    fn the_standard_keymap_matches_the_spec_for_the_well_known_commands() {
        let keymap = Keymap::preset(Preset::Standard, Os::Windows);
        let key = |call: &str| {
            keymap
                .chords(call)
                .iter()
                .map(|c| c.to_text())
                .collect::<Vec<_>>()
        };
        assert_eq!(key("file.save"), ["Mod+S"]);
        assert_eq!(key("file.settings"), ["Mod+,"]);
        assert_eq!(key("edit.redo"), ["Mod+Shift+Z", "Mod+Y"]);
        assert_eq!(key("edit.command_palette"), ["Mod+K"]);
        assert_eq!(key("help.shortcuts"), ["Mod+/"]);
        assert_eq!(key("view.fullscreen"), ["F11"]);
        let mac = Keymap::preset(Preset::Standard, Os::Mac);
        assert_eq!(mac.chords("view.fullscreen")[0].to_text(), "Mod+Ctrl+F");
        let workspace = r#"window.workspace?{"id":"impose"}"#;
        assert_eq!(keymap.chords(workspace)[0].to_text(), "Mod+Alt+3");
    }

    #[test]
    fn mod_and_ctrl_are_one_key_outside_macos() {
        let linux = Keymap::preset(Preset::Standard, Os::Linux);
        let next = linux.chords("doc.next_tab")[0];
        assert!(next.matches(Os::Linux, &mods("Mod+Tab", Os::Linux), Key::Tab));
        let mac = Keymap::preset(Preset::Standard, Os::Mac);
        let next = mac.chords("doc.next_tab")[0];
        assert!(next.matches(Os::Mac, &mods("Ctrl+Tab", Os::Mac), Key::Tab));
        assert!(!next.matches(Os::Mac, &mods("Mod+Tab", Os::Mac), Key::Tab));
    }

    #[test]
    fn system_shortcuts_cannot_be_assigned() {
        let mut keymap = Keymap::preset(Preset::Standard, Os::Mac);
        assert_eq!(
            keymap.set("file.save", vec![chord("Mod+H")]),
            Err(chord("Mod+H"))
        );
        assert_eq!(
            keymap.chords("file.save"),
            [chord("Mod+S")],
            "nothing changed"
        );
        let mut keymap = Keymap::preset(Preset::Standard, Os::Windows);
        assert!(keymap.set("file.save", vec![chord("Alt+F4")]).is_err());
        assert!(
            keymap.set("file.save", vec![chord("Mod+H")]).is_ok(),
            "Mod+H is free on Windows"
        );
    }

    #[test]
    fn a_taken_chord_is_reported_as_a_conflict() {
        let mut keymap = Keymap::preset(Preset::Standard, Os::Linux);
        assert_eq!(
            keymap.conflict(chord("Mod+S"), "file.export"),
            Some("file.save")
        );
        assert_eq!(keymap.conflict(chord("Mod+S"), "file.save"), None);
        keymap.set("file.export", vec![chord("Mod+S")]).unwrap();
        let conflicts = keymap.conflicts();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].calls, ["file.export", "file.save"]);
    }

    #[test]
    fn a_file_holds_only_the_differences_and_round_trips() {
        let pristine = Keymap::preset(Preset::Standard, Os::Linux);
        let text = pristine.to_file();
        assert!(text.contains("\"bindings\": {}"), "{text}");

        let mut keymap = pristine.clone();
        keymap
            .set("file.export", vec![chord("Mod+Shift+E")])
            .unwrap();
        keymap.set("view.focus_mode", vec![]).unwrap();
        let text = keymap.to_file();
        assert!(text.contains("\"file.export\""));
        assert!(!text.contains("\"file.save\""));
        let (read, report) = Keymap::from_file(&text, Os::Linux).unwrap();
        assert_eq!(read, keymap);
        assert_eq!(report, ImportReport::default());
        assert!(read.chords("view.focus_mode").is_empty());
    }

    #[test]
    fn a_file_with_unknown_commands_and_bad_chords_is_read_with_a_report() {
        let text = r#"{ "spork_keymap": 1, "base": "no_single_keys",
            "bindings": { "future.thing": ["Mod+J"], "file.save": ["Mod+S", "hyper+x"], "file.open": ["Alt+F4"] } }"#;
        let (keymap, report) = Keymap::from_file(text, Os::Windows).unwrap();
        assert_eq!(report.unknown, ["future.thing"]);
        assert_eq!(report.skipped, ["file.open: Alt+F4", "file.save: hyper+x"]);
        assert_eq!(keymap.base(), Preset::NoSingleKeys);
        assert_eq!(keymap.chords("future.thing"), [chord("Mod+J")]);
        assert_eq!(keymap.chords("file.save"), [chord("Mod+S")]);
        // The unknown command is written back.
        assert!(keymap.to_file().contains("future.thing"));
        // `reset_all` keeps it, too.
        let mut keymap = keymap;
        keymap.reset_all();
        assert_eq!(keymap.chords("future.thing"), [chord("Mod+J")]);
        assert_eq!(keymap.chords("file.save"), [chord("Mod+S")]);
    }

    #[test]
    fn a_file_of_another_version_or_with_nonsense_is_refused() {
        assert!(Keymap::from_file(r#"{"spork_keymap": 2}"#, Os::Linux).is_err());
        assert!(Keymap::from_file(r#"{"spork_keymap": 1, "base": "x"}"#, Os::Linux).is_err());
        assert!(Keymap::from_file("not json", Os::Linux).is_err());
    }

    #[test]
    fn reset_brings_back_the_preset() {
        let mut keymap = Keymap::preset(Preset::Standard, Os::Linux);
        keymap.set("file.save", vec![chord("Mod+Shift+Q")]).unwrap();
        keymap.reset("file.save");
        assert_eq!(keymap.chords("file.save"), [chord("Mod+S")]);
        keymap.set("file.save", vec![]).unwrap();
        keymap
            .set("file.export", vec![chord("Mod+Shift+Q")])
            .unwrap();
        keymap.reset_all();
        assert_eq!(keymap, Keymap::preset(Preset::Standard, Os::Linux));
    }

    #[test]
    fn a_key_press_runs_its_command_unless_a_field_keeps_the_key() {
        let keymap = Keymap::preset(Preset::Standard, Os::Linux);
        let run = |text: &str, key: Key, focus: bool| {
            keymap
                .resolve(&mods(text, Os::Linux), key, focus)
                .map(|inv| inv.to_text())
        };
        assert_eq!(run("Mod+S", Key::S, false).as_deref(), Some("file.save"));
        assert_eq!(run("Mod+S", Key::S, true).as_deref(), Some("file.save"));
        assert_eq!(run("Mod+Z", Key::Z, false).as_deref(), Some("edit.undo"));
        assert_eq!(run("Mod+Z", Key::Z, true), None, "undo in the field");
        assert_eq!(
            run("Delete", Key::Delete, false).as_deref(),
            Some("edit.delete")
        );
        assert_eq!(run("Delete", Key::Delete, true), None);
        assert_eq!(run("V", Key::V, false).as_deref(), Some("tool.select"));
        assert_eq!(run("V", Key::V, true), None, "a single key types");
        assert_eq!(run("1", Key::Num1, true), None);
        assert_eq!(
            run("PageDown", Key::PageDown, true).as_deref(),
            Some("sheet.next")
        );
        assert_eq!(
            run("F6", Key::F6, true).as_deref(),
            Some("panel.focus_next")
        );
        assert_eq!(run("Mod+Shift+K", Key::K, false), None, "unbound");
        assert_eq!(
            run("Mod+Alt+3", Key::Num3, false).unwrap(),
            r#"window.workspace?{"id":"impose"}"#
        );
    }

    /// What `resolve` treats as one key press is one conflict, not two chords.
    #[test]
    fn chords_that_one_key_press_fits_are_a_conflict() {
        let mut keymap = Keymap::preset(Preset::Standard, Os::Linux);
        keymap.set("view.zoom_in", vec![chord("Mod+Plus")]).unwrap();
        keymap
            .set("view.zoom_out", vec![chord("Mod+Shift+Plus")])
            .unwrap();
        assert_eq!(
            keymap.conflict(chord("Mod+Shift+Plus"), "view.zoom_in"),
            Some("view.zoom_out")
        );
        let conflicts = keymap.conflicts();
        assert_eq!(conflicts.len(), 1, "{conflicts:?}");
        assert_eq!(conflicts[0].calls, ["view.zoom_in", "view.zoom_out"]);

        keymap
            .set("view.zoom_out", vec![chord("Mod+Equals")])
            .unwrap();
        assert_eq!(keymap.conflicts().len(), 1, "plus against equals");
        keymap
            .set("view.zoom_out", vec![chord("Mod+Shift+Equals")])
            .unwrap();
        assert_eq!(keymap.conflicts().len(), 1, "plus against shifted equals");
        keymap
            .set("view.zoom_out", vec![chord("Mod+Minus")])
            .unwrap();
        assert!(keymap.conflicts().is_empty(), "{:?}", keymap.conflicts());
    }

    #[test]
    fn chords_of_other_keys_do_not_overlap() {
        let os = Os::Linux;
        assert!(!chord("Mod+Equals").overlaps(chord("Mod+Shift+Equals"), os));
        assert!(!chord("Mod+Plus").overlaps(chord("Mod+Alt+Plus"), os));
        assert!(!chord("Mod+Plus").overlaps(chord("Mod+K"), os));
        assert!(chord("Mod+Plus").overlaps(chord("Mod+Plus"), os));
    }

    #[test]
    fn the_plus_key_matches_with_or_without_shift_and_as_equals() {
        let keymap = Keymap::preset(Preset::Standard, Os::Linux);
        let zoom = |key: Key, shift: bool| {
            let mut m = mods("Mod+Plus", Os::Linux);
            m.shift = shift;
            keymap.resolve(&m, key, false).map(|i| i.id)
        };
        assert_eq!(zoom(Key::Plus, false).as_deref(), Some("view.zoom_in"));
        assert_eq!(zoom(Key::Equals, false).as_deref(), Some("view.zoom_in"));
        assert_eq!(zoom(Key::Plus, true).as_deref(), Some("view.zoom_in"));
    }

    #[test]
    fn poll_takes_the_key_press_from_the_events() {
        let keymap = Keymap::preset(Preset::Standard, Os::current());
        let ctx = egui::Context::default();
        let m = mods("Mod+S", Os::current());
        let press = egui::Event::Key {
            key: Key::S,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: m,
        };
        let mut found = None;
        let mut left = usize::MAX;
        let raw = egui::RawInput {
            events: vec![press],
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            found = keymap.poll(ui.ctx(), false);
            left = ui.ctx().input(|i| i.events.len());
        });
        output.textures_delta.clear();
        assert_eq!(found, Some(Invocation::new("file.save")));
        assert_eq!(left, 0, "the key press is taken");
    }

    #[test]
    fn the_settings_name_the_keymap() {
        let dir = std::env::temp_dir().join(format!("spork-keymap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut custom = Keymap::preset(Preset::Standard, Os::Linux);
        custom
            .set("file.export", vec![chord("Mod+Shift+E")])
            .unwrap();
        std::fs::write(dir.join("keymap.json"), custom.to_file()).unwrap();

        let from =
            |setting: &spork_session::Keymap| Keymap::from_settings(setting, &dir, Os::Linux);
        let (k, problem) = from(&spork_session::Keymap::File("keymap.json".into()));
        assert_eq!((k, problem), (custom, None));
        let (k, problem) = from(&spork_session::Keymap::File("missing.json".into()));
        assert_eq!(k, Keymap::preset(Preset::Standard, Os::Linux));
        assert!(problem.unwrap().starts_with("missing.json"));
        let (k, _) = from(&spork_session::Keymap::NoSingleKeys);
        assert_eq!(k.base(), Preset::NoSingleKeys);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
