// SPDX-License-Identifier: GPL-3.0-or-later

//! What the shell hands to the work area of a window: the canvas of the window, the document
//! and the state of the session. Where there is nothing to draw (no document, no slices yet),
//! the area stays what the caller makes of it.

use egui::Ui;
use spork_session::DocId;

use super::Canvas;
use super::colours::Colours;
use super::flags::Flags;
use super::header::{self, Asks};
use super::surface::{self, Commands, Env, Render, Status};
use crate::commands::Facts;
use crate::commands::keymap::Keymap;
use crate::design::Tokens;
use crate::session::State;
use crate::texts::Texts;

/// The canvas of one window for one frame.
#[allow(
    missing_debug_implementations,
    reason = "borrows the state of the shell"
)]
pub struct Host<'a> {
    /// The canvas of the window for the active document.
    pub canvas: Option<&'a mut Canvas>,
    /// The active document.
    pub doc: Option<DocId>,
    /// The state of the session.
    pub state: &'a State,
    /// Texts of the language.
    pub texts: &'a Texts,
    /// The tile service of the application.
    pub render: &'a Render,
    /// Colours of the overlays.
    pub colours: &'a Colours,
    /// The slots and marks of the active document that are hidden or locked.
    pub flags: &'a Flags,
    /// What decides which commands are available (the context menus show only those).
    pub facts: &'a Facts,
    /// The keys of the commands, shown in the context menus.
    pub keymap: &'a Keymap,
    /// What the surface told the status bar; set by [`Host::show`].
    pub status: Option<Status>,
    /// What the header line asks the shell to do; filled by [`Host::show`].
    pub asks: Asks,
}

impl Host<'_> {
    /// Draws the canvas into `ui`, or calls `fallback` when there is no document or its view is
    /// not known yet.
    pub fn show(&mut self, ui: &mut Ui, t: &Tokens, fallback: &mut dyn FnMut(&mut Ui, &Tokens)) {
        let (Some(canvas), Some(doc)) = (self.canvas.as_deref_mut(), self.doc) else {
            fallback(ui, t);
            return;
        };
        canvas.drawn = true;
        let (Some(store), Some(view)) = (self.state.store_of(doc), self.state.view(doc)) else {
            fallback(ui, t);
            return;
        };
        let env = Env {
            doc,
            texts: self.texts,
            tokens: t,
            store,
            view,
            settings: &self.state.settings,
            render: self.render,
            colours: self.colours,
            flags: self.flags,
            commands: Commands {
                facts: self.facts,
                keymap: self.keymap,
                state: self.state,
            },
        };
        let asks = header::show(ui, &env, canvas);
        self.asks.calls.extend(asks.calls);
        self.asks.requests.extend(asks.requests);
        self.status = Some(surface::show(ui, &env, canvas, &mut self.asks));
    }
}
