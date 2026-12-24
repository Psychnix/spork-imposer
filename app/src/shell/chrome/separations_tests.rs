// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the placeholder "Separationen" (`docs/specs/ui/panels-domain.md` 14).

use egui::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use spork_i18n::Lang;
use spork_session::Settings;

use super::settings_tests::rig_on;
use super::tests::recording;
use super::*;
use crate::commands::{dispatch, registry};

#[test]
fn separations_disabled_without_worker() {
    let (mut h, _) = rig_on(recording("empty"), Lang::En, Settings::default());
    let ctx = h.ctx.clone();
    h.state_mut().run(
        &ctx,
        &Invocation::with("window.workspace", json!({ "id": "impose" })),
    );
    h.run_steps(6);

    // The view mode is greyed with the reason.
    let facts = h.state().facts(&ctx);
    assert!(!facts.sep_worker, "the app knows no separations worker");
    let spec = registry::get("view.mode.separations").expect("the view mode is registered");
    assert_eq!(dispatch::status(spec, &facts), Err("cmd-why-sep-worker"));

    // The panel cannot be added to a dock.
    h.get_all_by_label("Add panel")
        .next()
        .expect("a dock has a button to add a panel")
        .click_accesskit();
    h.run_steps(4);
    let entry = h.get_by_role_and_label(Role::Button, "Separations");
    assert!(entry.accesskit_node().is_disabled(), "the entry is greyed");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);

    // The panels menu and the palette refuse it with the same reason.
    let call = Invocation::with("window.panel", json!({ "panel": "separations" }));
    let ctx_free = Ctx {
        doc: None,
        view: None,
        settings: &Settings::default(),
        focus: Focus::Canvas,
        workspaces: &[],
    };
    let refused = dispatch::run(&call, &ctx_free, &facts);
    assert!(
        matches!(
            refused,
            Err(dispatch::Refusal::Unavailable("cmd-why-sep-worker"))
        ),
        "{refused:?}"
    );
    h.state_mut().run(&ctx, &call);
    h.run_steps(6);
    assert!(
        h.query_by_label_contains("Separations need").is_none(),
        "the panel stays closed"
    );

    // Shown anyway (for example from a saved workspace), it says why it is empty and links to
    // the help on installing the worker.
    h.state_mut().show_panel(&ctx, PanelId::Separations);
    h.run_steps(6);
    h.get_by_label_contains("Separations need the optional separations worker");
    h.get_by_label("Help on installing the worker");
}
