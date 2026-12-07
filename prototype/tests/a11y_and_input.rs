// SPDX-License-Identifier: GPL-3.0-or-later

//! Accessibility tree, fields, expressions, palette, keyboard regions and flows through
//! `egui_kittest`.

mod common;

use egui::{Key, Modifiers};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use spork_prototype::model::{Ctx, Prov, Region, Workspace};
use spork_prototype::panels::PanelId;
use spork_prototype::state::Cmd;
use spork_prototype::tokens::Theme;

use common::{default_harness, dump_tree, harness};
use egui::accesskit::Role;

type H = egui_kittest::Harness<'static, spork_prototype::app::App>;

fn field<'a>(h: &'a H, name: &'a str) -> egui_kittest::Node<'a> {
    h.get_by_role_and_label(Role::TextInput, name)
}

fn set_text(h: &mut H, name: &str, text: &str) {
    field(h, name).focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run();
    field(h, name).type_text(text);
    h.run();
    h.key_press(Key::Enter);
    h.run();
}

fn open_palette_and_choose(h: &mut H, query: &str) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Befehl suchen")
        .type_text(query);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(4);
}

fn dump(h: &H) -> String {
    let tree = dump_tree(h.root());
    if let Ok(path) = std::env::var("SPORK_A11Y_DUMP") {
        std::fs::write(path, &tree).unwrap();
    }
    tree
}

#[test]
fn panels_have_their_titles_as_accessible_names() {
    let cases: [(Workspace, &[&str]); 4] = [
        (
            Workspace::Impose,
            &["Seiten", "Canvas", "Inspector", "Prüfungen", "Bogenleiste"],
        ),
        (
            Workspace::Pages,
            &[
                "Quellen",
                "Seiten",
                "Inspector",
                "Prüfungen",
                "Seitenvorschau",
            ],
        ),
        (
            Workspace::Output,
            &["Ausgabevorschau", "Ausgabe", "Aufgaben"],
        ),
        (
            Workspace::Start,
            &["Zuletzt geöffnet", "Datei ablegen", "Schnellstart"],
        ),
    ];
    for (ws, names) in cases {
        let mut h = harness(1440.0, 900.0, ws, Theme::Dark);
        h.run();
        let tree = dump(&h);
        for name in names {
            let group = h.get_by_role_and_label(Role::Group, name);
            assert_eq!(
                group.accesskit_node().label().as_deref(),
                Some(*name),
                "{ws:?}:\n{tree}"
            );
        }
    }
}

#[test]
fn fields_have_names_and_values() {
    let h = default_harness();
    for (name, value) in [
        ("Bogenformat", "700 × 500 mm"),
        ("Greiferrand", "10 mm"),
        ("Kopfsteg", "12 mm"),
        ("Seitensteg", "6 mm"),
        ("Bundsteg", "0 mm"),
        ("Anschnitt", "3 mm"),
    ] {
        assert_eq!(field(&h, name).value().as_deref(), Some(value), "{name}");
    }
    let combo = h.get_by_role_and_label(Role::ComboBox, "Druckart");
    assert_eq!(combo.value().as_deref(), Some("Schön- und Widerdruck"));
}

#[test]
fn provenance_symbols_have_text() {
    let mut h = default_harness();
    // The sheet context shows computed, manual, preset and inherited fields.
    for name in [
        "berechnet",
        "manuell überschrieben",
        "aus Vorlage/Preset",
        "geerbt",
    ] {
        let label = format!("Herkunft: {name}");
        assert!(
            h.query_all_by_label(&label).count() > 0,
            "no symbol {label}:\n{}",
            dump(&h)
        );
    }
    // The warning symbol appears on sheet 2 (usage under 90 %).
    h.state_mut().st.cmds.push(Cmd::SelectSheet(1));
    h.run();
    h.run();
    let label = "Herkunft: erzeugt Prüfmeldung";
    assert!(h.query_all_by_label(label).count() > 0, "{}", dump(&h));
    // The legend names all five.
    for name in [
        "berechnet",
        "manuell überschrieben",
        "aus Vorlage/Preset",
        "geerbt",
        "erzeugt Prüfmeldung",
    ] {
        assert!(h.query_all_by_label(&format!("Legende: {name}")).count() == 1);
    }
}

#[test]
fn warning_symbol_on_the_cell_with_page_17() {
    let mut h = default_harness();
    {
        let st = &mut h.state_mut().st;
        // Page 17 is at the top of sheet 2, third column.
        st.select_cell(1, 2);
    }
    h.run();
    h.run();
    assert!(
        h.query_all_by_label("Herkunft: erzeugt Prüfmeldung")
            .count()
            > 0,
        "{}",
        dump(&h)
    );
    assert_eq!(
        field(&h, "Vorderseite").value().as_deref(),
        Some("Seite 17")
    );
}

#[test]
fn expression_in_a_number_field_is_evaluated() {
    let mut h = default_harness();
    set_text(&mut h, "Bundsteg", "10mm + 2pt");
    assert_eq!(field(&h, "Bundsteg").value().as_deref(), Some("10,706 mm"));
    assert_eq!(
        h.state().st.fields.get((Ctx::Sheet, "Bundsteg")).prov,
        Prov::Manual
    );
    // The canvas follows: the spine gap changed the geometry.
    let g = h.state().st.geometry();
    assert!((g.cells[1].min.x - g.cells[0].max.x - 10.706).abs() < 0.01);
}

#[test]
fn invalid_expression_shows_the_error_and_escape_reverts() {
    let mut h = default_harness();
    set_text(&mut h, "Bundsteg", "2 furlong");
    assert_eq!(field(&h, "Bundsteg").value().as_deref(), Some("2 furlong"));
    let tree = dump(&h);
    assert!(tree.contains("⚠"), "error text missing:\n{tree}");
    assert!(
        field(&h, "Bundsteg")
            .accesskit_node()
            .data()
            .invalid()
            .is_some(),
        "field not marked invalid"
    );
    assert_eq!(
        h.state().st.fields.get((Ctx::Sheet, "Bundsteg")).committed,
        "0 mm"
    );
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(field(&h, "Bundsteg").value().as_deref(), Some("0 mm"));
    assert!(!dump(&h).contains("Unerwartetes"));
    // Out of range.
    set_text(&mut h, "Bundsteg", "500 mm");
    assert!(dump(&h).contains("muss zwischen 0 und 100 mm liegen"));
}

#[test]
fn clicking_the_pencil_resets_and_undo_restores() {
    let mut h = default_harness();
    assert_eq!(field(&h, "Kopfsteg").value().as_deref(), Some("12 mm"));
    h.get_by_label("Herkunft: manuell überschrieben").click();
    h.run();
    assert_eq!(field(&h, "Kopfsteg").value().as_deref(), Some("10 mm"));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    h.run();
    assert_eq!(field(&h, "Kopfsteg").value().as_deref(), Some("12 mm"));
    // Ctrl+Shift+Z redoes (and must not be taken for a second undo).
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    h.run();
    h.run();
    assert_eq!(field(&h, "Kopfsteg").value().as_deref(), Some("10 mm"));
}

#[test]
fn undo_in_a_focused_field_stays_in_the_field() {
    let mut h = default_harness();
    // A document change that a document-level undo would revert.
    h.get_by_label("Herkunft: manuell überschrieben").click();
    h.run();
    assert_eq!(field(&h, "Kopfsteg").value().as_deref(), Some("10 mm"));
    // Edit another field without committing, then undo inside the field.
    field(&h, "Seitensteg").focus();
    h.run();
    field(&h, "Seitensteg").type_text("5");
    h.run();
    assert_ne!(field(&h, "Seitensteg").value().as_deref(), Some("6 mm"));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    h.run();
    assert_eq!(field(&h, "Seitensteg").value().as_deref(), Some("6 mm"));
    assert_eq!(
        field(&h, "Kopfsteg").value().as_deref(),
        Some("10 mm"),
        "the document was not undone"
    );
}

#[test]
fn palette_bundsteg_focuses_the_field_in_the_sheet_context() {
    let mut h = default_harness();
    // Start from another context and workspace.
    h.state_mut().st.set_ctx(Ctx::Job);
    h.state_mut().st.workspace = Workspace::Output;
    h.run();
    open_palette_and_choose(&mut h, "Bundsteg");
    assert_eq!(h.state().st.selection.ctx, Ctx::Sheet);
    assert_eq!(h.state().st.workspace, Workspace::Impose);
    assert!(
        field(&h, "Bundsteg").is_focused(),
        "Bundsteg not focused:\n{}",
        dump(&h)
    );
}

#[test]
fn palette_examples_work() {
    let mut h = default_harness();
    open_palette_and_choose(&mut h, "Bogen 2");
    assert_eq!(h.state().st.selection.sheet, 1);

    open_palette_and_choose(&mut h, "Ausgabe");
    assert_eq!(h.state().st.workspace, Workspace::Output);

    open_palette_and_choose(&mut h, "Thema");
    assert_eq!(h.state().st.theme, Theme::Light);
    open_palette_and_choose(&mut h, "Thema");
    assert_eq!(h.state().st.theme, Theme::Dark);

    open_palette_and_choose(&mut h, "Prüfungen");
    assert_eq!(h.state().st.workspace, Workspace::Impose);
    h.get_by_role_and_label(Role::Group, "Prüfungen");

    open_palette_and_choose(&mut h, "Exportieren");
    assert_eq!(h.state().st.tasks.len(), 1);

    // Esc closes without a command (a task keeps repainting, so no `run`).
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.state().st.palette.is_open());
}

#[test]
fn palette_pins_entries_to_the_top() {
    let mut h = default_harness();
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Befehl suchen")
        .type_text("Zoom");
    h.run();
    h.get_by_label("„Zoom einpassen“ anheften").click();
    h.run();
    assert_eq!(h.state().st.pinned.len(), 1);
}

#[test]
fn f6_cycles_through_the_regions() {
    let mut h = default_harness();
    let expected = [
        Region::Header,
        Region::Toolbar,
        Region::LeftDock,
        Region::Canvas,
        Region::RightDock,
        Region::BottomDock,
        Region::Status,
        Region::Header,
    ];
    for region in expected {
        h.key_press(Key::F6);
        h.run();
        h.run();
        assert_eq!(h.state().st.f6_region, Some(region));
    }
    // Shift+F6 goes back.
    h.key_press_modifiers(Modifiers::SHIFT, Key::F6);
    h.run();
    h.run();
    assert_eq!(h.state().st.f6_region, Some(Region::Status));
    let tree = dump(&h);
    assert!(tree.contains("[focused]"), "{tree}");
}

#[test]
fn structure_panel_reaches_the_canvas_selection() {
    let mut h = default_harness();
    h.state_mut()
        .st
        .cmds
        .push(Cmd::ShowPanel(PanelId::Structure));
    h.run();
    h.run();
    h.get_by_role_and_label(Role::TreeItem, "Nutzen 3 · Seiten 25/26")
        .click();
    h.run();
    h.run();
    let canvas = h.get_by_role_and_label(Role::Canvas, "Canvas");
    assert_eq!(
        canvas.value().as_deref(),
        Some("Bogen 1, Nutzen 3 ausgewählt, Vorderseite Seite 25, Rückseite Seite 26")
    );
    assert_eq!(h.state().st.selection.ctx, Ctx::Cell);
    assert_eq!(h.state().st.selection.cell, Some(2));
    // The path bar names the selection.
    assert!(dump(&h).contains("Pfad Nutzen 3"));
}

#[test]
fn clicking_a_check_jumps_to_the_place() {
    let mut h = default_harness();
    h.get_by_label("Warnung: Seite 17: Anschnitt fehlt (Quelle ohne BleedBox)")
        .click();
    h.run();
    h.run();
    let sel = h.state().st.selection;
    assert_eq!((sel.ctx, sel.sheet, sel.cell), (Ctx::Cell, 1, Some(2)));
}

#[test]
fn dimension_chain_is_edited_inline() {
    let mut h = default_harness();
    let name = "Maßkette Seitensteg: 6 mm, Doppelklick oder Eingabetaste zum Bearbeiten";
    h.get_by_label(name).focus();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    set_text(&mut h, "Seitensteg bearbeiten", "8 mm");
    assert_eq!(
        h.state()
            .st
            .fields
            .get((Ctx::Sheet, "Seitensteg"))
            .committed,
        "8 mm"
    );
}

#[test]
fn quick_start_leads_to_the_sample_job() {
    let mut h = harness(1440.0, 900.0, Workspace::Start, Theme::Dark);
    h.run();
    h.get_by_label("Beispiel-PDF verwenden").click();
    for _ in 0..90 {
        h.step();
    }
    assert!(dump(&h).contains("Broschuere_A5_innen.pdf · 32 Seiten"));
    h.get_by_label("Weiter ▸").click();
    h.run();
    assert!(dump(&h).contains("aus Seitenzahl und Format vorgeschlagen"));
    // The button may sit below the fold of the scroll area: use the keyboard.
    h.get_by_label("Weiter ▸").focus();
    h.run();
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().st.quick.step, 2);
    h.get_by_label("Übernehmen").click();
    h.run();
    h.run();
    assert_eq!(h.state().st.workspace, Workspace::Impose);
}

#[test]
fn export_runs_as_a_task_with_progress() {
    let mut h = harness(1440.0, 900.0, Workspace::Output, Theme::Dark);
    h.run();
    h.get_by_label("Exportieren").click();
    h.step();
    h.step();
    assert_eq!(h.state().st.tasks.len(), 1);
    h.get_by_role_and_label(Role::ProgressIndicator, "Export: 4 Dateien schreiben");
    for _ in 0..240 {
        h.step();
    }
    assert!(h.state().st.tasks.is_empty());
    assert_eq!(h.state().st.done_tasks, 1);
}

#[test]
fn output_pattern_lists_the_files_live() {
    let mut h = harness(1440.0, 900.0, Workspace::Output, Theme::Dark);
    h.run();
    assert!(dump(&h).contains("Es werden 4 Dateien geschrieben:"));
    set_text(&mut h, "Dateinamen-Muster", "{auftrag}_{bogen:02}.pdf");
    assert!(
        dump(&h).contains("Es werden 2 Dateien geschrieben:"),
        "{}",
        dump(&h)
    );
}

#[test]
fn empty_workspaces_say_so() {
    for ws in [Workspace::Marks, Workspace::Folds, Workspace::Automation] {
        let mut h = harness(1440.0, 900.0, ws, Theme::Dark);
        h.run();
        assert!(dump(&h).contains("Im Prototyp nicht enthalten"));
    }
}

#[test]
fn page_cards_select_the_page_and_show_its_check() {
    let mut h = harness(1440.0, 900.0, Workspace::Pages, Theme::Dark);
    h.run();
    h.run();
    h.get_by_role_and_label(Role::ListBoxOption, "Seite 17, Anschnitt fehlt")
        .click();
    h.run();
    h.run();
    assert_eq!(h.state().st.selection.page, 17);
    assert_eq!(field(&h, "Anschnitt").value().as_deref(), Some("0 mm"));
    assert!(
        h.query_all_by_label("Herkunft: erzeugt Prüfmeldung")
            .count()
            > 0
    );
}
