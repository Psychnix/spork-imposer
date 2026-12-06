// SPDX-License-Identifier: GPL-3.0-or-later

//! Test helpers: a harness around the shell without window and without thumbnail loader.

#![allow(dead_code)]

use std::fmt::Write as _;

use egui::{Context, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::NodeT as _;
use spike_core::session::Session;
use spork_render::Image;
use toolkit_egui::app::{Options, Shared, Shell, second_window_ui};

/// What eframe does at startup: system fonts are the only fonts (no bundled font).
fn install_system_fonts(ctx: &Context) {
    ctx.add_font_provider(std::sync::Arc::new(
        egui_system_font_provider::SystemFontProvider::new(),
    ));
}

/// A shell with a fresh session.
pub fn shell() -> (Shell, Session) {
    let session = Session::new();
    let shared = Shared::new(session.clone());
    let shell = Shell::new(
        shared,
        None,
        "test (kein Fenster)".to_owned(),
        1.0,
        Options::default(),
    );
    (shell, session)
}

/// The main window in a harness of the given size.
pub fn main_harness(shell: Shell, width: f32, height: f32) -> Harness<'static, Shell> {
    Harness::builder()
        .with_size(Vec2::new(width, height))
        .with_theme(egui::Theme::Dark)
        .with_context_setup(install_system_fonts)
        // egui_dock's splitters have no accessible name; the check would fail on them.
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, shell: &mut Shell| {
                shell.logic(&ui.ctx().clone());
                shell.ui(ui);
            },
            shell,
        )
}

/// The second window's content in its own harness, on the same shared state.
pub fn second_harness(shared: Shared) -> Harness<'static, Shared> {
    Harness::builder()
        .with_size(Vec2::new(900.0, 700.0))
        .with_theme(egui::Theme::Dark)
        .with_context_setup(install_system_fonts)
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, shared: &mut Shared| second_window_ui(ui, shared),
            shared,
        )
}

/// A synthetic thumbnail: a gradient whose hue depends on the slot.
pub fn synthetic_image(slot: usize) -> Image {
    let (w, h) = (74_u32, 105_u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let hue = (slot * 4) as u32 % 256;
            rgba.extend_from_slice(&[
                (hue + x * 2).min(255) as u8,
                (255 - y * 2).min(255) as u8,
                (60 + (slot as u32 * 3) % 150) as u8,
                255,
            ]);
        }
    }
    Image {
        width: w,
        height: h,
        rgba,
    }
}

/// Uploads synthetic thumbnails for all slots.
pub fn upload_all(ctx: &Context, shared: &Shared) {
    let mut textures = shared.textures.lock();
    for slot in 0..textures.capacity() {
        assert!(textures.upload(ctx, slot, &synthetic_image(slot)));
    }
}

/// Dumps the accessibility tree as indented text: role, name, value, toggled/focused state.
pub fn dump_tree<'t>(root: egui_kittest::Node<'t>) -> String {
    let mut out = String::new();
    dump(&root, 0, &mut out);
    out
}

fn dump(node: &egui_kittest::Node<'_>, depth: usize, out: &mut String) {
    let ak = node.accesskit_node();
    let _ = write!(out, "{}{:?}", "  ".repeat(depth), ak.role());
    if let Some(label) = ak.label() {
        let _ = write!(out, " name={label:?}");
    }
    if let Some(value) = ak.value() {
        let _ = write!(out, " value={value:?}");
    }
    if let Some(toggled) = ak.toggled() {
        let _ = write!(out, " toggled={toggled:?}");
    }
    if ak.is_focused() {
        out.push_str(" [focused]");
    }
    out.push('\n');
    for child in node.children() {
        dump(&child, depth + 1, out);
    }
}
