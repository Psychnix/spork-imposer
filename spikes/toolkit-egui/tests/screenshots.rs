// SPDX-License-Identifier: GPL-3.0-or-later

//! Writes screenshots of the typical states into `$SPORK_SHOTS_DIR` (does nothing when unset).

mod common;

use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable as _;
use spike_core::session::Theme;

use common::{main_harness, second_harness, shell, upload_all};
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

    let (shell, session) = shell();
    let shared = shell.shared().clone();
    session.update(|s| s.selected = Some(11));
    let mut main = main_harness(shell, 1600.0, 1000.0);
    upload_all(&main.ctx, &shared);
    main.run();
    save(&mut main, &dir, "main-dark");

    // Palette open.
    main.key_press_modifiers(Modifiers::COMMAND, Key::K);
    main.run();
    main.get_by_role_and_label(Role::TextInput, "Befehl suchen")
        .type_text("bund");
    main.run();
    save(&mut main, &dir, "palette");
    main.key_press(Key::Escape);
    main.run();

    // Error state.
    main.get_by_role_and_label(Role::TextInput, "Bundsteg")
        .focus();
    main.run();
    main.key_press_modifiers(Modifiers::COMMAND, Key::A);
    main.run();
    main.get_by_role_and_label(Role::TextInput, "Bundsteg")
        .type_text("2 furlong");
    main.run();
    main.key_press(Key::Enter);
    main.run();
    save(&mut main, &dir, "error");
    main.key_press(Key::Escape);
    main.run();

    // Second window content.
    let mut second = second_harness(shared.clone());
    second.run();
    save(&mut second, &dir, "second-window");

    // Light theme.
    session.update(|s| s.theme = Theme::Light);
    main.run();
    main.run();
    save(&mut main, &dir, "main-light");
    session.update(|s| s.theme = Theme::Dark);

    // 200 %.
    session.update(|s| s.ui_scale = 200);
    main.run();
    main.run();
    save(&mut main, &dir, "main-200");
}
