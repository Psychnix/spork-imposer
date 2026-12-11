// SPDX-License-Identifier: GPL-3.0-or-later

//! Page references and the preset header in a window.

use egui::{Key, Role, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spork_i18n::Lang;

use super::choice::AssetItem;
use super::group::How;
use super::number::DragPhase;
use super::refs::{PageDrag, PageRefEvent, PageRefField, PresetEvent, PresetHeader};
use super::row::{Ctx, Row};
use crate::texts::Texts;

// ---- PageRefField ----------------------------------------------------------------------------

struct PageState {
    sources: Vec<&'static str>,
    source: Option<usize>,
    page: Option<u32>,
    log: Vec<PageRefEvent>,
}

fn page_ref(sources: &[&'static str]) -> Harness<'static, PageState> {
    let mut h = Harness::builder()
        .with_size(vec2(420.0, 320.0))
        .with_context_setup(crate::design::fonts::install)
        .build_ui_state(
            |ui, s: &mut PageState| {
                let texts = Texts::new(Lang::De);
                let ctx = Ctx::new(&texts);
                let row = Row {
                    label: "Vorderseite",
                    ..Row::default()
                };
                if let Some(event) =
                    PageRefField::new("page", &s.sources, s.source, s.page, Some(16))
                        .show(ui, &ctx, &row)
                {
                    match event {
                        PageRefEvent::Source(i) => s.source = Some(i),
                        PageRefEvent::Page { page, .. } => s.page = Some(page),
                        PageRefEvent::Dropped(d) => {
                            s.source = Some(d.source);
                            s.page = Some(d.page);
                        }
                    }
                    s.log.push(event);
                }
            },
            PageState {
                sources: sources.to_vec(),
                source: Some(0),
                page: Some(3),
                log: Vec::new(),
            },
        );
    h.run();
    h
}

#[test]
fn a_source_and_a_page_number_are_picked() {
    let mut h = page_ref(&["Inhalt.pdf", "Umschlag.pdf"]);
    h.get_by_role_and_label(Role::ComboBox, "Quelle").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Umschlag.pdf")
        .click();
    h.run_steps(2);
    assert_eq!(h.state().log, [PageRefEvent::Source(1)]);
    h.get_by_role_and_label(Role::TextInput, "Seite").focus();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Seite")
        .type_text("7");
    h.run();
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(
        h.state().log[1],
        PageRefEvent::Page {
            page: 7,
            how: How::Commit
        }
    );
}

#[test]
fn an_arrow_key_steps_the_page_and_reports_it() {
    let mut h = page_ref(&["Inhalt.pdf"]);
    h.get_by_role_and_label(Role::TextInput, "Seite").focus();
    h.run();
    h.key_press(Key::ArrowUp);
    h.run();
    h.key_press(Key::ArrowUp);
    h.run();
    assert_eq!(
        h.state().log,
        [
            PageRefEvent::Page {
                page: 4,
                how: How::Step {
                    replace_last: false
                }
            },
            PageRefEvent::Page {
                page: 5,
                how: How::Step { replace_last: true }
            },
        ]
    );
    // Enter afterwards does not take the page back to the old value.
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().page, Some(5));
}

#[test]
fn dragging_the_label_of_the_page_reports_the_pages() {
    let mut h = page_ref(&["Inhalt.pdf"]);
    let from = h
        .get_by_role_and_label(Role::Label, "Seite")
        .rect()
        .center();
    h.drag_at(from);
    h.run();
    h.hover_at(from + vec2(30.0, 0.0));
    h.run();
    h.drop_at(from + vec2(30.0, 0.0));
    h.run();
    let log = &h.state().log;
    assert!(
        matches!(
            log.last(),
            Some(PageRefEvent::Page {
                how: How::Drag(DragPhase::End),
                ..
            })
        ),
        "{log:?}"
    );
    assert!(
        log.iter().any(|e| matches!(
            e,
            PageRefEvent::Page {
                how: How::Drag(DragPhase::Move),
                ..
            }
        )),
        "{log:?}"
    );
    assert_ne!(h.state().page, Some(3), "the page moved with the drag");
}

#[test]
fn a_page_beyond_the_source_is_refused() {
    let mut h = page_ref(&["Inhalt.pdf"]);
    h.get_by_role_and_label(Role::TextInput, "Seite").focus();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Seite")
        .type_text("17");
    h.run();
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.state().log.is_empty());
    h.get_by_label("Wert außerhalb des erlaubten Bereichs");
}

#[test]
fn a_page_of_the_job_has_no_source_list_but_a_thumbnail() {
    let h = page_ref(&[]);
    assert!(h.query_by_role(Role::ComboBox).is_none());
    h.get_by_role_and_label(Role::Image, "Seite 3");
    h.get_by_role_and_label(Role::TextInput, "Vorderseite");
}

#[test]
fn a_page_dropped_on_the_field_sets_source_and_page() {
    let mut h = page_ref(&["Inhalt.pdf", "Umschlag.pdf"]);
    egui::DragAndDrop::set_payload(&h.ctx, PageDrag { source: 1, page: 5 });
    let target = pos2(100.0, 30.0);
    h.hover_at(target);
    h.run();
    h.drop_at(target);
    h.run_steps(2);
    assert_eq!(
        h.state().log,
        [PageRefEvent::Dropped(PageDrag { source: 1, page: 5 })]
    );
}

// ---- PresetHeader ----------------------------------------------------------------------------

struct PresetState {
    name: Option<&'static str>,
    changed: bool,
    writable: bool,
    read_only: bool,
    log: Vec<PresetEvent>,
}

fn header(
    name: Option<&'static str>,
    changed: bool,
    writable: bool,
) -> Harness<'static, PresetState> {
    let mut h = Harness::builder()
        .with_size(vec2(420.0, 320.0))
        .with_context_setup(crate::design::fonts::install)
        .build_ui_state(
            |ui, s: &mut PresetState| {
                let texts = Texts::new(Lang::De);
                let ctx = Ctx::new(&texts);
                let presets = [
                    AssetItem {
                        id: "p1".to_owned(),
                        name: "Broschüre".to_owned(),
                        favourite: false,
                    },
                    AssetItem {
                        id: "p2".to_owned(),
                        name: "Flyer".to_owned(),
                        favourite: true,
                    },
                ];
                if let Some(event) = PresetHeader::new("preset", s.name, s.changed, &presets)
                    .writable(s.writable)
                    .read_only(s.read_only)
                    .show(ui, &ctx)
                {
                    s.log.push(event);
                }
            },
            PresetState {
                name,
                changed,
                writable,
                read_only: false,
                log: Vec::new(),
            },
        );
    h.run();
    h
}

fn open_menu(h: &mut Harness<'static, PresetState>) {
    h.get_by_label("Preset").click();
    h.run_steps(2);
}

#[test]
fn the_header_names_the_preset_and_marks_a_change() {
    let h = header(Some("Flyer"), true, true);
    h.get_by_label("Flyer");
    h.get_by_label("(geändert)");
    let h = header(Some("Flyer"), false, true);
    assert!(h.query_by_label("(geändert)").is_none());
    let h = header(None, false, true);
    h.get_by_label("Kein Preset");
}

#[test]
fn a_preset_is_chosen_from_the_menu() {
    let mut h = header(Some("Flyer"), false, true);
    open_menu(&mut h);
    h.get_by_role_and_label(Role::Button, "Broschüre").click();
    h.run_steps(2);
    assert_eq!(h.state().log, [PresetEvent::Choose("p1".to_owned())]);
}

#[test]
fn save_reset_and_update_follow_the_state() {
    let mut h = header(Some("Flyer"), true, true);
    open_menu(&mut h);
    h.get_by_role_and_label(Role::Button, "Auf Preset zurücksetzen")
        .click();
    h.run_steps(2);
    assert_eq!(h.state().log, [PresetEvent::Reset]);
    open_menu(&mut h);
    h.get_by_role_and_label(Role::Button, "Preset aktualisieren")
        .click();
    h.run_steps(2);
    assert_eq!(h.state().log[1], PresetEvent::Update);
    open_menu(&mut h);
    h.get_by_role_and_label(Role::Button, "Als Preset speichern …")
        .click();
    h.run_steps(2);
    assert_eq!(h.state().log[2], PresetEvent::SaveAs);
}

#[test]
fn reset_and_update_are_off_without_a_change_or_a_writable_layer() {
    let mut h = header(Some("Flyer"), false, false);
    open_menu(&mut h);
    let reset = h.get_by_role_and_label(Role::Button, "Auf Preset zurücksetzen");
    assert!(reset.accesskit_node().is_disabled());
    let update = h.get_by_role_and_label(Role::Button, "Preset aktualisieren");
    assert!(update.accesskit_node().is_disabled());
    let _ = (reset, update);
    let mut h = header(Some("Flyer"), true, false);
    open_menu(&mut h);
    assert!(
        h.get_by_role_and_label(Role::Button, "Preset aktualisieren")
            .accesskit_node()
            .is_disabled(),
        "a preset of a read-only layer cannot be updated"
    );
    assert!(
        !h.get_by_role_and_label(Role::Button, "Auf Preset zurücksetzen")
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn a_read_only_document_only_shows_the_menu() {
    let mut h = header(Some("Flyer"), true, true);
    h.state_mut().read_only = true;
    h.run();
    open_menu(&mut h);
    assert!(
        h.get_by_role_and_label(Role::Button, "Als Preset speichern …")
            .accesskit_node()
            .is_disabled()
    );
}
