// SPDX-License-Identifier: GPL-3.0-or-later

//! Test helpers: the prototype in a harness without a window.

#![allow(dead_code)]

use std::fmt::Write as _;

use egui::Vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::NodeT as _;
use spork_prototype::app::App;
use spork_prototype::model::Workspace;
use spork_prototype::tokens::Theme;

/// A harness of the given size around a fresh app.
pub fn harness(
    width: f32,
    height: f32,
    workspace: Workspace,
    theme: Theme,
) -> Harness<'static, App> {
    Harness::builder()
        .with_size(Vec2::new(width, height))
        .with_theme(match theme {
            Theme::Dark => egui::Theme::Dark,
            Theme::Light => egui::Theme::Light,
        })
        .with_context_setup(spork_prototype::fonts::install)
        // egui_dock's splitters have no accessible name; the check would fail on them.
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, app: &mut App| {
                app.logic(&ui.ctx().clone());
                app.ui(ui);
            },
            App::with(workspace, theme),
        )
}

/// A harness with an explicit accent colour.
pub fn harness_accent(
    width: f32,
    height: f32,
    workspace: Workspace,
    theme: Theme,
    accent: spork_prototype::tokens::Accent,
) -> Harness<'static, App> {
    Harness::builder()
        .with_size(Vec2::new(width, height))
        .with_theme(match theme {
            Theme::Dark => egui::Theme::Dark,
            Theme::Light => egui::Theme::Light,
        })
        .with_context_setup(spork_prototype::fonts::install)
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, app: &mut App| {
                app.logic(&ui.ctx().clone());
                app.ui(ui);
            },
            App::with_accent(workspace, theme, accent),
        )
}

/// The default harness: 1440 × 1100 (tall, so that the inspector fields are in view), imposition
/// workspace, dark.
pub fn default_harness() -> Harness<'static, App> {
    let mut h = harness(1440.0, 1100.0, Workspace::Impose, Theme::Dark);
    h.run();
    h
}

/// Dumps the accessibility tree as indented text.
pub fn dump_tree(root: egui_kittest::Node<'_>) -> String {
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
    if ak.is_focused() {
        out.push_str(" [focused]");
    }
    out.push('\n');
    for child in node.children() {
        dump(&child, depth + 1, out);
    }
}
