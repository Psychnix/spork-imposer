// SPDX-License-Identifier: GPL-3.0-or-later

//! The windows of their own of the shell (`docs/specs/ui/shell.md` 3 and 10): which ones there
//! are, what they show, what closing one does.
//!
//! The application hands each window to the window system as a deferred viewport; the callback
//! of the viewport calls [`Shell::window_ui`] on the shell it shares with the main window.
//! Nothing here needs a window system, so the tests draw the windows directly.

use egui::{Context, Frame, Margin, Ui, ViewportBuilder, ViewportId};

use super::{Env, Out, Shell, tab_name};
use crate::canvas::Host;
use crate::design::{self, Tokens, space};
use crate::panels::PanelId;
use crate::shell::screens;
use crate::shell::titlebar;
use crate::shell::windows::{self, Key, Second};
use crate::workspaces::dock::{self, Action as DockAction};

/// A window to show in this frame.
#[derive(Debug)]
pub struct Plan {
    /// Which window.
    pub key: Key,
    /// What the window system opens it with.
    pub builder: ViewportBuilder,
}

/// What a window of its own shows in the work area where there is no sheet to draw.
fn no_canvas(_ui: &mut Ui, _t: &Tokens) {}

impl Shell {
    /// The windows to show now: the popouts of the workspace that is shown, and the further
    /// windows of the open documents. The application shows each as a viewport in every frame of
    /// the main window; a window that is not shown any more is closed by the window system.
    pub fn plans(&mut self) -> Vec<Plan> {
        let app = self.texts.get("ui-app-title");
        let mut wanted: Vec<(Key, [f32; 4], String)> = Vec::new();
        let shown = self.workspace().to_owned();
        if let Some(workspace) = self.workspaces.get(&shown) {
            for window in &workspace.windows {
                let Some(panel) = window.panels.first().copied() else {
                    continue;
                };
                let name = self.texts.get(&panel.title_key());
                let title = self
                    .texts
                    .fmt("ui-window-popout-title", &[("panel", &name), ("app", &app)]);
                let key = Key::Popout {
                    workspace: shown.clone(),
                    panel,
                };
                wanted.push((key, window.rect, title));
            }
        }
        for second in &self.second {
            let name = self
                .connection
                .state()
                .document(second.doc)
                .map_or_else(String::new, |info| tab_name(info, &self.texts));
            let title = self.texts.fmt(
                "ui-window-second-title",
                &[
                    ("name", &name),
                    ("n", &second.number.to_string()),
                    ("app", &app),
                ],
            );
            wanted.push((second.key(), second.geometry.opening(), title));
        }
        self.retire_unscheduled_gestures(&wanted);
        let plans = wanted
            .iter()
            .map(|(key, rect, title)| {
                // The place a window opened at stays what the window system is handed.
                let maximized = self
                    .second
                    .iter()
                    .any(|s| s.key() == *key && s.geometry.maximized);
                let (rect, maximized) =
                    *self.opened.entry(key.clone()).or_insert((*rect, maximized));
                let mut builder = windows::builder(title, rect);
                if maximized {
                    builder = builder.with_maximized(true);
                }
                // Under Wayland only the size is ours to choose.
                if matches!(key, Key::Second { .. }) && screens::wayland() {
                    builder.position = None;
                }
                Plan {
                    key: key.clone(),
                    builder,
                }
            })
            .collect();
        self.opened
            .retain(|key, _| wanted.iter().any(|(k, ..)| k == key));
        self.window_tab
            .retain(|key, _| wanted.iter().any(|(k, ..)| k == key));
        // A window that went away with its workspace takes nothing with it.
        self.overlay_follows_windows();
        plans
    }

    /// One frame of a window of its own.
    pub fn window_ui(&mut self, ui: &mut Ui, key: &Key) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested()) {
            // A question of a panel in it goes with the window.
            if self.question == Some(ctx.viewport_id()) {
                self.question = None;
            }
            self.close_window(key);
            // The main window takes the change over (a docked panel, the layout to save).
            ctx.request_repaint_of(ViewportId::ROOT);
            return;
        }
        self.remember_place(&ctx, key);
        let before = self.enter_window(&ctx, key);
        self.retire_hidden_gestures();
        self.sync_canvas_view();
        let facts = self.facts(&ctx);
        let mut out = Vec::new();
        self.settle_question(&ctx);
        self.shortcut(&ctx, &facts, &mut out);
        if ctx.input(|i| i.focused) {
            self.native.focus = Some(key.clone());
        }
        if self.native.focus.as_ref() == Some(key) {
            out.extend(self.native.calls.drain(..).map(Out::Run));
        }
        match key {
            Key::Popout { workspace, panel } => {
                self.popout_ui(ui, key, workspace, *panel, &facts, &mut out);
            }
            Key::Second { doc, number } => {
                self.second_ui(ui, *doc, *number, &facts, &mut out);
            }
        }
        let t = design::current(&ctx);
        self.overlays_ui(&ctx, &t, &facts, &mut out);
        crate::help::end_frame(&ctx, self.palette.is_open());
        self.split_popover(&ctx, &t);
        self.focus_pending(&ctx);
        let asked = !out.is_empty();
        for item in out {
            self.apply(&ctx, item, &facts);
        }
        self.leave_window(key, before);
        if asked {
            // The main window takes over what a command changed (a new window, a quit, a toast, a
            // workspace): it is not woken by anything in this window.
            ctx.request_repaint_of(ViewportId::ROOT);
        }
    }

    /// What is run in a further window of a document is run on that document, and what a command
    /// changes in "the window" is changed in this one. Returns the document to go back to.
    fn enter_window(&mut self, ctx: &Context, key: &Key) -> Option<spork_session::DocId> {
        self.scope = Some(key.clone());
        let before = self.active;
        if let Key::Second { doc, .. } = key {
            self.active = Some(*doc);
            // The main window asks for the slices of its own document only: this one needs the
            // history and the layout of its document to tell what Undo and Redo can do.
            self.want_slices(ctx);
        }
        before
    }

    fn leave_window(&mut self, key: &Key, before: Option<spork_session::DocId>) {
        self.scope = None;
        // A command that chose another document (the tab of the main window) stays chosen.
        if let Key::Second { doc, .. } = key
            && self.active == Some(*doc)
        {
            self.active = before;
        }
    }

    /// Runs a command as if it had been chosen in the window `key`.
    #[cfg(test)]
    pub(super) fn run_in(
        &mut self,
        ctx: &Context,
        key: &Key,
        call: &crate::commands::invocation::Invocation,
    ) {
        let before = self.enter_window(ctx, key);
        self.run(ctx, call);
        self.leave_window(key, before);
    }

    fn popout_ui(
        &mut self,
        ui: &mut Ui,
        key: &Key,
        workspace: &str,
        panel: PanelId,
        facts: &crate::commands::condition::Facts,
        out: &mut Vec<Out>,
    ) {
        let panels: Vec<PanelId> = self
            .workspaces
            .get(workspace)
            .and_then(|w| w.windows.iter().find(|p| p.panels.first() == Some(&panel)))
            .map(|window| window.panels.clone())
            .unwrap_or_default();
        if panels.is_empty() {
            return;
        }
        let at = self
            .window_tab
            .get(key)
            .copied()
            .unwrap_or(0)
            .min(panels.len() - 1);
        let t = design::current(ui.ctx());
        self.follow_focus(ui.ctx(), std::time::Instant::now());
        let entries = self.workspaces.entries(&self.texts);
        let managed = self.workspaces.listed(&self.texts);
        let open = self.open_panels();
        let decisions = self
            .active
            .map_or_else(Vec::new, |doc| self.open_decisions(doc));
        let mut chosen = at;
        let mut menus_changed = false;
        {
            let doc = self.active;
            let canvas = doc.map(|doc| {
                self.view_states
                    .canvas(&mut self.canvases, &self.scope, doc)
            });
            let mut host = Host {
                canvas,
                doc,
                state: self.connection.state(),
                texts: &self.texts,
                render: &self.render,
                colours: &self.colours,
                facts,
                keymap: &self.keymap,
                flags: self.view_states.flags(doc),
                status: None,
                asks: crate::canvas::Asks::default(),
            };
            let env = Env {
                first_run: false,
                resources: &self.onboarding.resources,
                cache_dir: self.cache.as_deref(),
                cache_sizes: self.caches.sizes,
                support: &self.support,
                texts: &self.texts,
                t: &t,
                state: self.connection.state(),
                facts,
                keymap: &self.keymap,
                active: self.active,
                workspace,
                workspaces: &entries,
                managed: &managed,
                confirmations: &self.confirmations,
                panels: &open,
                focus_mode: false,
                canvas: &self.canvas,
                os: self.os,
                custom_title: false,
                native_menu: false,
                link: &self.automation.link,
                render: &self.render,
                thumbs: &self.thumbs,
                flags: self.view_states.flags(doc),
                parameters: self.view_states.parameters(doc),
                output_dir: self.view_states.output_dir(doc),
                export_line: doc.and_then(|d| self.exports.lines.get(&d)),
                recovery: None,
                bars: &[],
                pages: &[],
                page: None,
                page_fresh: false,
                decisions: &decisions,
                last_step: doc.and_then(|d| self.last_steps.get(&d)),
            };
            if self.native.on && self.native.focus.as_ref() == Some(key) {
                menus_changed = self.native.publish(titlebar::native_menus(&env));
            }
            egui::CentralPanel::default()
                .frame(
                    Frame::new()
                        .fill(t.surface_1)
                        .inner_margin(Margin::same(space::S2 as i8)),
                )
                .show(ui, |ui| {
                    if panels.len() > 1 {
                        ui.horizontal(|ui| {
                            for (i, other) in panels.iter().enumerate() {
                                let title = env.texts.get(&other.title_key());
                                if ui.selectable_label(i == at, title).clicked() {
                                    chosen = i;
                                }
                            }
                        });
                        ui.separator();
                    }
                    dock::body(
                        ui,
                        &env,
                        panels[at],
                        &mut |ui, t| host.show(ui, t, &mut no_canvas),
                        out,
                    );
                });
            super::asked(std::mem::take(&mut host.asks), out);
        }
        if chosen != at {
            self.window_tab.insert(key.clone(), chosen);
        }
        if menus_changed {
            // The main window hands the menus to the bar of the system.
            ui.ctx().request_repaint_of(ViewportId::ROOT);
        }
    }

    fn second_ui(
        &mut self,
        ui: &mut Ui,
        doc: spork_session::DocId,
        number: u32,
        facts: &crate::commands::condition::Facts,
        out: &mut Vec<Out>,
    ) {
        let key = Key::Second { doc, number };
        let Some(at) = self.second.iter().position(|s| s.key() == key) else {
            return;
        };
        // The layout is worked on as a copy and put back: the environment of the frame reads
        // the shell while the dock changes the layout.
        let mut layout = self.second[at].layout.clone();
        let focus_mode = self.second[at].focus_mode;
        let t = design::current(ui.ctx());
        self.follow_focus(ui.ctx(), std::time::Instant::now());
        let decisions = self.open_decisions(doc);
        let entries = self.workspaces.entries(&self.texts);
        let managed = self.workspaces.listed(&self.texts);
        let open = layout.open_panels();
        let id = layout.id.clone();
        let mut menus_changed = false;
        let actions = {
            let canvas = self
                .view_states
                .canvas(&mut self.canvases, &self.scope, doc);
            let mut host = Host {
                canvas: Some(canvas),
                doc: Some(doc),
                state: self.connection.state(),
                texts: &self.texts,
                render: &self.render,
                colours: &self.colours,
                facts,
                keymap: &self.keymap,
                flags: self.view_states.flags(Some(doc)),
                status: None,
                asks: crate::canvas::Asks::default(),
            };
            let env = Env {
                first_run: false,
                resources: &self.onboarding.resources,
                cache_dir: self.cache.as_deref(),
                cache_sizes: self.caches.sizes,
                support: &self.support,
                texts: &self.texts,
                t: &t,
                state: self.connection.state(),
                facts,
                keymap: &self.keymap,
                active: Some(doc),
                workspace: &id,
                workspaces: &entries,
                managed: &managed,
                confirmations: &self.confirmations,
                panels: &open,
                focus_mode,
                canvas: &self.canvas,
                os: self.os,
                custom_title: false,
                native_menu: false,
                link: &self.automation.link,
                render: &self.render,
                thumbs: &self.thumbs,
                flags: self.view_states.flags(Some(doc)),
                parameters: self.view_states.parameters(Some(doc)),
                output_dir: self.view_states.output_dir(Some(doc)),
                export_line: self.exports.lines.get(&doc),
                recovery: None,
                bars: &[],
                pages: &[],
                page: None,
                page_fresh: false,
                decisions: &decisions,
                last_step: self.last_steps.get(&doc),
            };
            if self.native.on && self.native.focus.as_ref() == Some(&key) {
                menus_changed = self.native.publish(titlebar::native_menus(&env));
            }
            let mut actions = Vec::new();
            egui::CentralPanel::default()
                .frame(Frame::new().fill(t.surface_0))
                .show(ui, |ui| {
                    if focus_mode {
                        // The canvas alone, as in the main window.
                        dock::body(
                            ui,
                            &env,
                            layout.main,
                            &mut |ui, t| host.show(ui, t, &mut no_canvas),
                            out,
                        );
                    } else {
                        actions = dock::show(
                            ui,
                            &mut layout,
                            &env,
                            false,
                            &mut |ui, t| host.show(ui, t, &mut no_canvas),
                            out,
                        )
                        .actions;
                    }
                });
            super::asked(std::mem::take(&mut host.asks), out);
            actions
        };
        for action in actions {
            if let DockAction::Help(panel) = action {
                self.help_panel(panel);
            } else {
                dock::apply(&mut layout, action);
            }
        }
        if let Some(slot) = self.second.get_mut(at) {
            slot.layout = layout;
        }
        if menus_changed {
            // The main window hands the menus to the bar of the system.
            ui.ctx().request_repaint_of(ViewportId::ROOT);
        }
    }

    /// Closing a popout docks its panels back at the side they came from; closing a further
    /// window of a document forgets it (`shell.md` 3.4 and 10).
    pub fn close_window(&mut self, key: &Key) {
        match key {
            Key::Popout { workspace, panel } => {
                if let Some(workspace) = self.workspaces.get_mut(workspace)
                    && let Some(at) = workspace
                        .windows
                        .iter()
                        .position(|w| w.panels.first() == Some(panel))
                {
                    dock::dock_back(workspace, at);
                }
            }
            Key::Second { doc, number } => {
                self.second.retain(|s| s.key() != *key);
                // A window that was closed does not come back with its document.
                self.view_states.forget(*doc, *number);
            }
        }
        self.opened.remove(key);
        self.window_tab.remove(key);
        self.prune_canvases();
        self.overlay_follows_windows();
    }

    /// Ends the gesture of a canvas that is not drawn any more (its window closed, its document
    /// not the shown one): its transaction would stay open for the session, which blocks save
    /// and undo, and what it holds back would wait for a frame that does not come. The gesture is
    /// abandoned and its cancel sent; one that still waits for the answer to its begin is kept in
    /// `retired` until the answer is in.
    pub(super) fn retire_gestures(&mut self, key: &(Option<Key>, spork_session::DocId)) {
        let Some(canvas) = self.canvases.get_mut(key) else {
            return;
        };
        let mut asks = crate::canvas::Asks::default();
        canvas.gestures.abandon(key.1, &mut asks);
        if !canvas.gestures.is_settled() {
            self.retired.push(std::mem::take(&mut canvas.gestures));
        }
        self.send_asks(asks);
    }

    /// A window that the plans do not schedule runs no frame, so its own frame cannot take in the
    /// answers its gesture waits for or end the transaction it holds open: the popout of a
    /// workspace that is not shown any more is such a window. Its canvas stays (the workspace
    /// still has the window), its gesture ends here.
    fn retire_unscheduled_gestures(&mut self, scheduled: &[(Key, [f32; 4], String)]) {
        let hidden: Vec<_> = self
            .canvases
            .iter()
            .filter(|((scope, _), canvas)| {
                scope
                    .as_ref()
                    .is_some_and(|key| !scheduled.iter().any(|(k, ..)| k == key))
                    && !canvas.gestures.is_quiet()
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in hidden {
            self.retire_gestures(&key);
        }
    }

    /// What the canvases of the window in scope were doing ends when nothing draws them any more.
    /// Only a drawn canvas takes in the answers its gesture waits for, so the gesture of one that
    /// the last frame of the window did not draw (another workspace without the canvas panel,
    /// another tab of a pop-out, a closed panel), or that belongs to a document the main window
    /// does not show, is abandoned and settled where it can still be (`retire_gestures`).
    pub(super) fn retire_hidden_gestures(&mut self) {
        let scope = self.scope.clone();
        let hidden: Vec<_> = self
            .canvases
            .iter()
            .filter(|((canvas_scope, doc), canvas)| {
                *canvas_scope == scope
                    && (!canvas.drawn || (scope.is_none() && Some(*doc) != self.active))
                    && !canvas.gestures.is_quiet()
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in hidden {
            self.retire_gestures(&key);
        }
        // The frame that follows says again which of them it draws.
        for ((canvas_scope, _), canvas) in &mut self.canvases {
            if *canvas_scope == scope {
                // A canvas no panel drew gets back the mode the output preview fixed, so no
                // preview runs for a workspace without a canvas.
                if !canvas.drawn
                    && let Some(mode) = canvas.forced_from.take()
                {
                    canvas.view.mode = mode;
                }
                canvas.drawn = false;
            }
        }
    }

    /// Forgets the canvases of windows and documents that are gone. A canvas holds the tile
    /// service of its window (worker processes, cached textures), which lives as long as the
    /// canvas does.
    pub(super) fn prune_canvases(&mut self) {
        let docs: Vec<spork_session::DocId> = self
            .connection
            .state()
            .documents
            .iter()
            .map(|d| d.doc)
            .collect();
        let exists = |shell: &Self, key: &Key| match key {
            Key::Popout { workspace, panel } => shell.workspaces.get(workspace).is_some_and(|w| {
                w.windows
                    .iter()
                    .any(|window| window.panels.first() == Some(panel))
            }),
            Key::Second { .. } => shell.second.iter().any(|s| s.key() == *key),
        };
        let kept: Vec<(Option<Key>, spork_session::DocId)> = self
            .canvases
            .keys()
            .filter(|(scope, doc)| {
                docs.contains(doc) && scope.as_ref().is_none_or(|key| exists(self, key))
            })
            .cloned()
            .collect();
        let gone: Vec<_> = self
            .canvases
            .keys()
            .filter(|key| !kept.contains(key))
            .cloned()
            .collect();
        for key in gone {
            // A document that is gone took its transactions with it.
            let open = docs.contains(&key.1);
            if open {
                self.retire_gestures(&key);
            }
            self.canvases.remove(&key);
        }
    }

    /// The palette and the popover go back to the main window when the window they were shown in
    /// is gone, so they are never open without being drawn.
    fn overlay_follows_windows(&mut self) {
        // The menu bar of the system goes back to the main window as well.
        if let Some(key) = &self.native.focus
            && !self.wanted_keys().contains(key)
        {
            self.native.focus = None;
        }
        if self.overlay != ViewportId::ROOT
            && !self
                .wanted_keys()
                .iter()
                .any(|key| key.viewport() == self.overlay)
        {
            self.overlay = ViewportId::ROOT;
        }
        let wanted = self.wanted_keys();
        if let Some(ask) = &mut self.split
            && ask.window.as_ref().is_some_and(|key| !wanted.contains(key))
        {
            ask.window = None;
        }
    }

    /// The windows of their own that are to be shown: the popouts of the workspace that is shown
    /// and the further windows of the documents.
    fn wanted_keys(&self) -> Vec<Key> {
        let shown = self.workspace();
        let popouts = self
            .workspaces
            .get(shown)
            .into_iter()
            .flat_map(|w| &w.windows)
            .filter_map(|window| window.panels.first())
            .map(|panel| Key::Popout {
                workspace: shown.to_owned(),
                panel: *panel,
            });
        popouts.chain(self.second.iter().map(Second::key)).collect()
    }

    /// Keeps where a window is: a popout for the next start, a further window of a document
    /// for the next time the document opens.
    fn remember_place(&mut self, ctx: &Context, key: &Key) {
        let Key::Popout { workspace, panel } = key else {
            let info = ctx.input(|i| i.viewport().clone());
            let zoom = ctx.zoom_factor();
            if let Some(second) = self.second.iter_mut().find(|s| s.key() == *key) {
                second.geometry.update(&info, zoom);
                // Wayland tells no position, so the size comes from what is drawn.
                if screens::wayland() && !second.geometry.maximized {
                    let size = ctx.content_rect().size() * zoom;
                    if size.x >= windows::MIN_SIZE[0] && size.y >= windows::MIN_SIZE[1] {
                        second.geometry.inner = [size.x, size.y];
                        second.geometry.rect[2] = size.x;
                        second.geometry.rect[3] = size.y;
                    }
                }
            }
            return;
        };
        let Some(rect) =
            windows::read_rect(&ctx.input(|i| i.viewport().clone()), ctx.zoom_factor())
        else {
            return;
        };
        if let Some(window) = self.workspaces.get_mut(workspace).and_then(|w| {
            w.windows
                .iter_mut()
                .find(|p| p.panels.first() == Some(panel))
        }) && !windows::same_place(window.rect, rect)
        {
            window.rect = rect;
            ctx.request_repaint_of(ViewportId::ROOT);
        }
    }

    /// The further windows of the documents, for the tests and the status of the shell.
    #[must_use]
    pub fn second_windows(&self) -> &[Second] {
        &self.second
    }
}
