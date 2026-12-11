// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the settings page in the shell (`shell.md` 11, acceptance tests 9 and 10): every
//! change is sent with `set_settings` at once, and nothing else is sent for it.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use egui::{Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spork_i18n::Lang;
use spork_model::{AssetId, AssetKind, AssetRef};
use spork_session::{
    AssetInfo, Event, LibraryLayer, Message, MockSession, Request, RequestId, Response,
    SessionClient, Settings, Theme, Units,
};

use crate::commands::keymap::{Chord, Keymap, Os, Preset};

use super::tests::{booklet_recording, doc, harness, shell_on, wide, with_lists};
use super::*;

/// A session that notes what it was asked, keeps the settings and answers the requests for
/// them (as the real one does: the answer and `settings_changed`), a list of assets for
/// `list_assets`, and leaves the rest to a recording.
struct Tap {
    inner: MockSession,
    log: Arc<Mutex<Vec<Request>>>,
    settings: Arc<Mutex<Settings>>,
    queue: Mutex<VecDeque<Message>>,
    next: Mutex<u64>,
    /// While set, `set_settings` is noted but not answered.
    hold: Arc<AtomicBool>,
    held: Mutex<Vec<Settings>>,
    presses: Vec<AssetInfo>,
}

/// What a test keeps of the session after the shell took it.
struct Probe {
    log: Arc<Mutex<Vec<Request>>>,
    settings: Arc<Mutex<Settings>>,
    hold: Arc<AtomicBool>,
}

impl Probe {
    fn requests(&self) -> Vec<Request> {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// What was sent with `set_settings`, in order.
    fn sent(&self) -> Vec<Settings> {
        self.requests()
            .into_iter()
            .filter_map(|r| match r {
                Request::SetSettings { settings } => Some(*settings),
                _ => None,
            })
            .collect()
    }

    fn clear(&self) {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    fn last(&self) -> Settings {
        self.sent().pop().expect("a set_settings request")
    }

    fn stored(&self) -> Settings {
        self.settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn hold(&self, on: bool) {
        self.hold.store(on, Ordering::SeqCst);
    }
}

impl Tap {
    fn new(inner: MockSession, settings: Settings) -> (Self, Probe) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let settings = Arc::new(Mutex::new(settings));
        let hold = Arc::new(AtomicBool::new(false));
        let probe = Probe {
            log: Arc::clone(&log),
            settings: Arc::clone(&settings),
            hold: Arc::clone(&hold),
        };
        let presses = ["offset-a", "digital-b"]
            .into_iter()
            .map(|id| AssetInfo {
                reference: AssetRef::new(AssetKind::Press, AssetId::new(id).expect("id")),
                layer: LibraryLayer::Builtin,
                name: format!("Press {id}"),
                hidden: false,
                writable: false,
            })
            .collect();
        let tap = Self {
            inner,
            log,
            settings,
            queue: Mutex::new(VecDeque::new()),
            next: Mutex::new(1_000_000),
            hold,
            held: Mutex::new(Vec::new()),
            presses,
        };
        (tap, probe)
    }

    fn id(&self) -> RequestId {
        let mut next = self.next.lock().unwrap_or_else(PoisonError::into_inner);
        *next += 1;
        RequestId(*next)
    }

    fn push(&self, message: Message) {
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(message);
    }
}

impl SessionClient for Tap {
    fn request(&self, request: Request) -> RequestId {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request.clone());
        match request {
            Request::GetSettings => {
                let id = self.id();
                let settings = Box::new(self.settings.lock().unwrap().clone());
                self.push(Message::Response {
                    id,
                    result: Ok(Response::Settings { settings }),
                });
                id
            }
            Request::SetSettings { settings } => {
                let id = self.id();
                *self.settings.lock().unwrap_or_else(PoisonError::into_inner) = (*settings).clone();
                self.held
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push((*settings).clone());
                if !self.hold.load(Ordering::SeqCst) {
                    self.push(Message::Response {
                        id,
                        result: Ok(Response::Settings {
                            settings: settings.clone(),
                        }),
                    });
                    self.push(Message::Event {
                        event: Event::SettingsChanged { settings },
                    });
                }
                id
            }
            Request::ListAssets {
                kind: AssetKind::Press,
                ..
            } => {
                let id = self.id();
                self.push(Message::Response {
                    id,
                    result: Ok(Response::Assets {
                        items: self.presses.clone(),
                    }),
                });
                id
            }
            other => self.inner.request(other),
        }
    }

    fn try_recv(&self) -> Option<Message> {
        let own = self
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front();
        own.or_else(|| self.inner.try_recv())
    }
}

/// The shell of the booklet on a [`Tap`] with these settings, the window at the usual size.
fn rig(lang: Lang, settings: Settings, docs: bool) -> (Harness<'static, Shell>, Probe) {
    rig_in(lang, settings, docs, None)
}

/// The same with a configuration folder, where `keymap.json` is kept.
fn rig_in(
    lang: Lang,
    settings: Settings,
    docs: bool,
    config: Option<&Path>,
) -> (Harness<'static, Shell>, Probe) {
    let docs: Vec<_> = if docs {
        vec![doc(1, Some("/jobs/booklet.spork"), false, false)]
    } else {
        Vec::new()
    };
    let rec = with_lists(booklet_recording(), &docs);
    let (tap, probe) = Tap::new(MockSession::new(rec), settings);
    let shell = shell_on(Box::new(tap), lang, config);
    (harness(shell, wide()), probe)
}

/// Opens the page, as the menu "File > Settings" does.
fn open(h: &mut Harness<'static, Shell>) {
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, &Invocation::new("file.settings"));
    h.run_steps(6);
}

fn click(h: &mut Harness<'static, Shell>, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).click();
    h.run_steps(4);
}

/// Chooses a group: in the list beside the fields, or, when the page is too narrow for that, in
/// the list that opens (`menu` is its label).
fn group(h: &mut Harness<'static, Shell>, menu: &str, name: &str) {
    if h.query_by_role_and_label(Role::ComboBox, menu).is_some() {
        click(h, Role::ComboBox, menu);
    }
    click(h, Role::Button, name);
}

#[test]
fn the_command_opens_the_page_with_all_groups() {
    let (mut h, _) = rig(Lang::En, Settings::default(), false);
    open(&mut h);
    assert!(h.state().open_panels().contains(&PanelId::Settings));
    for key in [
        "General",
        "Appearance",
        "Keyboard shortcuts",
        "Checks",
        "History and memory",
        "Workspaces",
        "Updates",
        "Backup",
    ] {
        h.get_by_role_and_label(Role::Button, key);
    }
}

#[test]
fn a_change_is_sent_at_once_with_all_settings() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    open(&mut h);
    assert!(probe.sent().is_empty(), "opening the page sends nothing");
    click(&mut h, Role::RadioButton, "pt");
    let sent = probe.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].units, Units::Pt);
    // Nothing else of the settings changed.
    assert_eq!(
        Settings {
            units: Units::Mm,
            ..sent[0].clone()
        },
        Settings::default()
    );
    // The answer came back: the state has the settings, and the page shows them.
    assert_eq!(h.state().connection.state().settings.units, Units::Pt);
    assert!(h.state().connection.state().settings_generation >= 2);
    let selected = h
        .get_by_role_and_label(Role::RadioButton, "pt")
        .accesskit_node()
        .toggled();
    assert_eq!(selected, Some(egui::accesskit::Toggled::True));
}

#[test]
fn two_changes_before_the_answer_both_arrive() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    open(&mut h);
    probe.hold(true);
    click(&mut h, Role::RadioButton, "pt");
    click(&mut h, Role::Switch, "Check before export");
    let last = probe.last();
    assert_eq!(probe.sent().len(), 2);
    assert_eq!(last.units, Units::Pt, "the first change is still in it");
    assert_ne!(
        last.check_before_export,
        Settings::default().check_before_export
    );
    // The page shows what it sent although the session did not answer.
    let selected = h
        .get_by_role_and_label(Role::RadioButton, "pt")
        .accesskit_node()
        .toggled();
    assert_eq!(selected, Some(egui::accesskit::Toggled::True));
    probe.hold(false);
}

#[test]
fn the_group_button_puts_the_group_back_to_its_defaults() {
    let own = Settings {
        units: Units::In,
        check_before_export: !Settings::default().check_before_export,
        ui_scale: 1.5,
        ..Settings::default()
    };
    let (mut h, probe) = rig(Lang::En, own, false);
    open(&mut h);
    click(&mut h, Role::Button, "Reset to default");
    let sent = probe.last();
    assert_eq!(sent.units, Units::Mm);
    assert_eq!(
        sent.check_before_export,
        Settings::default().check_before_export
    );
    // Another group is left alone.
    assert!((sent.ui_scale - 1.5).abs() < f64::EPSILON);
    assert_eq!(probe.sent().len(), 1);
}

#[test]
fn a_search_shows_the_fields_of_all_groups_that_fit() {
    let (mut h, _) = rig(Lang::En, Settings::default(), false);
    open(&mut h);
    h.get_by_role_and_label(Role::TextInput, "Search settings")
        .focus();
    h.get_by_role_and_label(Role::TextInput, "Search settings")
        .type_text("cache");
    h.run_steps(4);
    // The tile caches are in "History and memory"; the units are not found.
    h.get_by_label("Tile cache in memory");
    h.get_by_label("Tile cache on disk");
    assert!(h.query_by_label("Unit").is_none());
    assert!(h.query_by_label("Reset to default").is_none());
}

#[test]
fn a_search_without_a_hit_says_so() {
    let (mut h, _) = rig(Lang::En, Settings::default(), false);
    open(&mut h);
    h.get_by_role_and_label(Role::TextInput, "Search settings")
        .focus();
    h.get_by_role_and_label(Role::TextInput, "Search settings")
        .type_text("zzzz");
    h.run_steps(4);
    h.get_by_label("No setting found.");
}

#[test]
fn language_theme_scale_and_unit_take_effect_with_nothing_but_set_settings() {
    // Acceptance test 9: a job is open; the changes only send `set_settings`.
    let (mut h, probe) = rig(Lang::De, Settings::default(), true);
    open(&mut h);
    h.run_steps(12);
    let view_before = h.state().connection.state().views.clone();
    assert!(!view_before.is_empty(), "the view of the job is known");
    probe.clear();

    // The unit.
    click(&mut h, Role::RadioButton, "pt");
    // The theme and the scale are in another group (the page is German, so are the labels).
    group(&mut h, "Gruppen", "Darstellung");
    click(&mut h, Role::RadioButton, "Hell");
    click(&mut h, Role::ComboBox, "Skalierung");
    click(&mut h, Role::Button, "150 %");
    // The language: German texts go on until the setting is there.
    assert_eq!(h.state().texts().lang(), Lang::De);
    group(&mut h, "Gruppen", "Allgemein");
    click(&mut h, Role::ComboBox, "Sprache");
    click(&mut h, Role::Button, "English");
    h.run_steps(6);

    let requests = probe.requests();
    assert!(!requests.is_empty());
    assert!(
        requests
            .iter()
            .all(|r| matches!(r, Request::SetSettings { .. })),
        "only set_settings was sent: {requests:?}"
    );
    let end = probe.stored();
    assert_eq!(end.units, Units::Pt);
    assert_eq!(end.theme, Theme::Light);
    assert!((end.ui_scale - 1.5).abs() < 1e-9);
    assert_eq!(end.language, Some(spork_session::Language::En));
    // The texts of the shell follow in the next frame.
    assert_eq!(h.state().texts().lang(), Lang::En);
    assert!(h.query_all_by_label("Settings").next().is_some());
    // The job stays as it was: still open, the same view (selection, sheet, tool).
    assert_eq!(h.state().connection.state().documents.len(), 1);
    assert_eq!(h.state().connection.state().views, view_before);
}

#[test]
fn a_language_on_the_command_line_stays_whatever_the_settings_say() {
    let (tap, probe) = Tap::new(
        MockSession::new(with_lists(booklet_recording(), &[])),
        Settings::default(),
    );
    let shell = shell_on(Box::new(tap), Lang::De, None).with_forced_language(true);
    let mut h = harness(shell, wide());
    open(&mut h);
    click(&mut h, Role::ComboBox, "Sprache");
    click(&mut h, Role::Button, "English");
    assert_eq!(probe.stored().language, Some(spork_session::Language::En));
    assert_eq!(h.state().texts().lang(), Lang::De);
}

#[test]
fn the_default_press_is_asked_for_once_and_picked_from_the_list() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    open(&mut h);
    let asked = |p: &Probe| {
        p.requests()
            .iter()
            .filter(|r| {
                matches!(
                    r,
                    Request::ListAssets {
                        kind: AssetKind::Press,
                        ..
                    }
                )
            })
            .count()
    };
    assert_eq!(asked(&probe), 1);
    h.run_steps(6);
    assert_eq!(asked(&probe), 1, "once, not every frame");
    click(&mut h, Role::ComboBox, "Default press");
    click(&mut h, Role::Button, "Press digital-b");
    let sent = probe.last();
    assert_eq!(
        sent.default_press.as_ref().map(AssetId::as_str),
        Some("digital-b")
    );
}

// The section "Keyboard shortcuts" (`shell.md` 8.4; acceptance test 8).

fn chord(text: &str) -> Chord {
    Chord::parse(text).expect("a chord")
}

fn ctrl_shift() -> Modifiers {
    Modifiers {
        ctrl: true,
        command: true,
        shift: true,
        ..Modifiers::NONE
    }
}

fn ctrl() -> Modifiers {
    Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    }
}

/// The page on the group of the shortcuts, narrowed to the commands that fit `search`.
fn shortcuts(h: &mut Harness<'static, Shell>, search: &str) {
    open(h);
    group(h, "Groups", "Keyboard shortcuts");
    h.get_by_role_and_label(Role::TextInput, "Search commands")
        .focus();
    h.get_by_role_and_label(Role::TextInput, "Search commands")
        .type_text(search);
    h.run_steps(4);
}

#[test]
fn a_recorded_shortcut_is_written_to_keymap_json_and_named_in_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, probe) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    probe.clear();
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    // The cell asks for the key combination.
    h.get_by_role_and_label(Role::Button, "Focus mode: Press a key combination …");
    h.key_press_modifiers(ctrl_shift(), egui::Key::J);
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Focus mode: Ctrl+Shift+J");

    let want = chord("Mod+Shift+J");
    assert_eq!(h.state().keymap().chords("view.focus_mode"), [want]);
    // The file is in the folder, in the format of the spec, and has what differs from the preset.
    let text = std::fs::read_to_string(dir.path().join("keymap.json")).expect("the file");
    let (from_file, _) = Keymap::from_file(&text, Os::Linux).expect("a keymap file");
    assert_eq!(&from_file, h.state().keymap());
    assert!(text.contains("\"view.focus_mode\""));
    // The settings name the file; nothing else was sent for it.
    assert_eq!(
        probe.last().keymap,
        spork_session::Keymap::File("keymap.json".into())
    );
    assert!(
        probe
            .requests()
            .iter()
            .all(|r| matches!(r, Request::SetSettings { .. }))
    );
    // And the new shortcut works: it turns the focus mode on.
    assert!(!h.state().focus_mode());
    h.key_press_modifiers(ctrl_shift(), egui::Key::J);
    h.run_steps(4);
    assert!(h.state().focus_mode());
}

#[test]
fn while_a_shortcut_is_recorded_no_command_runs() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, probe) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    probe.clear();
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    let toasts = h.state().toasts().items().len();
    // `Ctrl+S` is the shortcut of "Save"; recording it must not save.
    h.key_press_modifiers(ctrl(), egui::Key::S);
    h.run_steps(4);
    assert!(
        probe.requests().is_empty(),
        "nothing was sent: {:?}",
        probe.requests()
    );
    assert_eq!(
        h.state().toasts().items().len(),
        toasts,
        "and nothing was said"
    );
    // It is taken by "Save": the row says so, with the two buttons.
    h.get_by_label("Already used by “Save”.");
    h.get_by_role_and_label(Role::Button, "Replace");
    h.get_by_role_and_label(Role::Button, "Cancel");
    // Nothing changed yet.
    assert_eq!(
        h.state().keymap().chords("view.focus_mode"),
        [chord("Shift+Space")]
    );
}

#[test]
fn a_conflict_is_replaced_or_cancelled_in_the_row() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, probe) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    h.key_press_modifiers(ctrl(), egui::Key::S);
    h.run_steps(4);
    click(&mut h, Role::Button, "Cancel");
    assert!(h.query_by_label("Already used by “Save”.").is_none());
    assert!(probe.sent().is_empty());
    assert_eq!(
        h.state().keymap().chords("file.save"),
        [chord("Mod+S")],
        "cancelled: nothing changed"
    );

    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    h.key_press_modifiers(ctrl(), egui::Key::S);
    h.run_steps(4);
    click(&mut h, Role::Button, "Replace");
    assert_eq!(
        h.state().keymap().chords("view.focus_mode"),
        [chord("Mod+S")]
    );
    assert!(h.state().keymap().chords("file.save").is_empty());
    assert_eq!(probe.sent().len(), 1);
    // No chord is left on two commands.
    assert!(h.state().keymap().conflicts().is_empty());
}

#[test]
fn escape_stops_recording_and_backspace_removes_the_shortcut() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, probe) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Focus mode: Shift+Space");
    assert!(probe.sent().is_empty());

    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    h.key_press(egui::Key::Backspace);
    h.run_steps(4);
    assert!(h.state().keymap().chords("view.focus_mode").is_empty());
    h.get_by_role_and_label(Role::Button, "Focus mode: –");
    assert_eq!(probe.sent().len(), 1);
}

#[test]
fn a_shortcut_the_system_keeps_cannot_be_assigned() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, probe) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    let alt = Modifiers {
        alt: true,
        ..Modifiers::NONE
    };
    h.key_press_modifiers(alt, egui::Key::Tab);
    h.run_steps(4);
    h.get_by_label("Alt+Tab belongs to the operating system and cannot be assigned.");
    assert!(probe.sent().is_empty());
    assert_eq!(
        h.state().keymap().chords("view.focus_mode"),
        [chord("Shift+Space")]
    );
}

#[test]
fn resetting_one_command_and_all_goes_back_to_the_preset() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, probe) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    h.key_press_modifiers(ctrl_shift(), egui::Key::J);
    h.run_steps(4);
    assert_eq!(
        probe.last().keymap,
        spork_session::Keymap::File("keymap.json".into())
    );
    // "Reset" of the command: the keymap is the preset again, so the settings name the preset.
    click(&mut h, Role::Button, "Reset shortcut: Focus mode");
    assert_eq!(
        h.state().keymap().chords("view.focus_mode"),
        [chord("Shift+Space")]
    );
    assert_eq!(probe.last().keymap, spork_session::Keymap::Standard);
    // Another change, then "Reset all".
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    h.key_press_modifiers(ctrl_shift(), egui::Key::J);
    h.run_steps(4);
    click(&mut h, Role::Button, "Reset all");
    assert_eq!(
        h.state().keymap(),
        &Keymap::preset(Preset::Standard, Os::Linux)
    );
    assert_eq!(probe.last().keymap, spork_session::Keymap::Standard);
}

#[test]
fn the_preset_without_single_keys_replaces_the_keymap() {
    let (mut h, probe) = rig(Lang::En, Settings::default(), false);
    shortcuts(&mut h, "focus mode");
    click(&mut h, Role::RadioButton, "No single keys");
    assert_eq!(probe.last().keymap, spork_session::Keymap::NoSingleKeys);
    assert_eq!(h.state().keymap().base(), Preset::NoSingleKeys);
    // "Shift+Space" has become "Mod+Shift+Space"; no character key is alone.
    assert_eq!(
        h.state().keymap().chords("view.focus_mode"),
        [chord("Mod+Shift+Space")]
    );
}

#[test]
fn a_keymap_exported_is_the_same_after_the_import_into_a_fresh_configuration() {
    let source = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    let place = tempfile::tempdir().unwrap();
    let file = place.path().join("mine.json");
    let (mut h, _) = rig_in(Lang::En, Settings::default(), true, Some(source.path()));
    shortcuts(&mut h, "focus mode");
    click(&mut h, Role::Button, "Focus mode: Shift+Space");
    h.key_press_modifiers(ctrl_shift(), egui::Key::J);
    h.run_steps(4);
    let own = h.state().keymap().clone();
    h.get_by_role_and_label(Role::TextInput, "File").focus();
    h.get_by_role_and_label(Role::TextInput, "File")
        .type_text(file.to_str().expect("a path"));
    h.run_steps(3);
    click(&mut h, Role::Button, "Export keymap");
    h.get_by_label(&format!("Keymap written to {}.", file.display()));
    assert!(file.exists());

    // A fresh configuration: nothing of the other one is there.
    let (mut fresh, probe) = rig_in(Lang::En, Settings::default(), true, Some(target.path()));
    shortcuts(&mut fresh, "focus mode");
    assert_ne!(fresh.state().keymap(), &own);
    fresh.get_by_role_and_label(Role::TextInput, "File").focus();
    fresh
        .get_by_role_and_label(Role::TextInput, "File")
        .type_text(file.to_str().expect("a path"));
    fresh.run_steps(3);
    click(&mut fresh, Role::Button, "Import keymap");
    assert_eq!(fresh.state().keymap(), &own);
    assert_eq!(
        probe.last().keymap,
        spork_session::Keymap::File("keymap.json".into())
    );
    // The file of the fresh configuration has the same bindings.
    let text = std::fs::read_to_string(target.path().join("keymap.json")).expect("the file");
    assert_eq!(Keymap::from_file(&text, Os::Linux).unwrap().0, own);
}

#[test]
fn an_import_names_what_it_left_aside_and_keeps_unknown_commands() {
    let dir = tempfile::tempdir().unwrap();
    let place = tempfile::tempdir().unwrap();
    let file = place.path().join("odd.json");
    std::fs::write(
        &file,
        r#"{ "spork_keymap": 1, "base": "standard",
             "bindings": { "view.focus_mode": ["Mod+Nonsense"], "future.thing": ["Mod+F12"],
                           "file.export": ["Alt+Tab"] } }"#,
    )
    .unwrap();
    let (mut h, _) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    h.get_by_role_and_label(Role::TextInput, "File").focus();
    h.get_by_role_and_label(Role::TextInput, "File")
        .type_text(file.to_str().expect("a path"));
    h.run_steps(3);
    click(&mut h, Role::Button, "Import keymap");
    // What was left aside is named; the unknown command stays in the keymap.
    h.get_by_label("× view.focus_mode: Mod+Nonsense");
    h.get_by_label("× file.export: Alt+Tab");
    h.get_by_label("? future.thing");
    assert_eq!(
        h.state().keymap().chords("future.thing"),
        [chord("Mod+F12")]
    );
}

#[test]
fn a_file_that_is_no_keymap_changes_nothing_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let place = tempfile::tempdir().unwrap();
    let file = place.path().join("no.json");
    std::fs::write(&file, "{ \"hello\": 1 }").unwrap();
    let (mut h, probe) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    h.get_by_role_and_label(Role::TextInput, "File").focus();
    h.get_by_role_and_label(Role::TextInput, "File")
        .type_text(file.to_str().expect("a path"));
    h.run_steps(3);
    click(&mut h, Role::Button, "Import keymap");
    assert!(
        h.query_all_by_label_contains("The keymap could not be read")
            .next()
            .is_some()
    );
    assert!(probe.sent().is_empty());
}

#[test]
fn a_shortcut_two_commands_share_is_named_in_both_rows() {
    let dir = tempfile::tempdir().unwrap();
    let place = tempfile::tempdir().unwrap();
    let file = place.path().join("twice.json");
    std::fs::write(
        &file,
        r#"{ "spork_keymap": 1, "base": "standard", "bindings": { "view.focus_mode": ["Mod+S"] } }"#,
    )
    .unwrap();
    let (mut h, _) = rig_in(Lang::En, Settings::default(), true, Some(dir.path()));
    shortcuts(&mut h, "focus mode");
    h.get_by_role_and_label(Role::TextInput, "File").focus();
    h.get_by_role_and_label(Role::TextInput, "File")
        .type_text(file.to_str().expect("a path"));
    h.run_steps(3);
    click(&mut h, Role::Button, "Import keymap");
    h.get_by_label("This shortcut is also used by: Save.");
}
