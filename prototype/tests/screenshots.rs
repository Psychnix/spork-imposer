// SPDX-License-Identifier: GPL-3.0-or-later

//! Writes screenshots of typical states into `$SPORK_SHOTS_DIR` (does nothing when unset).

mod common;

use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable as _;
use spork_prototype::model::Workspace;
use spork_prototype::panels::PanelId;
use spork_prototype::state::Cmd;
use spork_prototype::tokens::Theme;

use common::harness;
use egui::accesskit::Role;

fn save(harness: &mut egui_kittest::Harness<'_, impl Sized>, dir: &str, name: &str) {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| harness.render())) {
        Ok(Ok(image)) => image.save(format!("{dir}/{name}.png")).unwrap(),
        _ => println!("SKIPPED: {name}, kein Renderer"),
    }
}

#[test]
fn write_screenshots() {
    let Ok(dir) = std::env::var("SPORK_SHOTS_DIR") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();

    for theme in [Theme::Dark, Theme::Light] {
        for ws in [
            Workspace::Start,
            Workspace::Pages,
            Workspace::Impose,
            Workspace::Output,
            Workspace::Marks,
        ] {
            let mut h = harness(1440.0, 900.0, ws, theme);
            h.run();
            h.run();
            save(&mut h, &dir, &format!("{ws:?}-{}", theme.slug()));
        }
    }

    // Selection, both sides, palette.
    let mut h = harness(1440.0, 900.0, Workspace::Impose, Theme::Dark);
    h.run();
    h.state_mut()
        .st
        .cmds
        .push(Cmd::ShowPanel(PanelId::Structure));
    h.run();
    h.run();
    h.get_by_role_and_label(Role::TreeItem, "Nutzen 5 · Seiten 4/3")
        .click();
    h.run();
    h.run();
    save(&mut h, &dir, "impose-selected");
    h.get_by_role_and_label(Role::RadioButton, "Seite Beide")
        .click();
    h.run();
    h.run();
    save(&mut h, &dir, "impose-both");
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Befehl suchen")
        .type_text("bund");
    h.run();
    save(&mut h, &dir, "palette");
}
