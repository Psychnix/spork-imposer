// SPDX-License-Identifier: GPL-3.0-or-later

//! The tabs of jobs that did not open (`files.md` 2.1, 4 and 14): which there are, which is
//! shown and what follows from their buttons.

use std::path::Path;

use egui::{Context, Key};
use spork_session::LockInfo;

use super::Shell;
use crate::platform;
use crate::shell::files::Prompt;
use crate::shell::hints::Holder;
use crate::shell::open_pages::{OpenPage, PageKind, PageOp};

/// Whether two paths name the same file.
fn same_file(a: &str, b: &str) -> bool {
    let resolved = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| Path::new(p).to_owned());
    a == b || resolved(a) == resolved(b)
}

impl Shell {
    /// The job is open elsewhere.
    pub(super) fn show_locked(&mut self, path: String, holder: Option<LockInfo>) {
        // In doubt the program still runs.
        let ended = holder
            .as_ref()
            .is_some_and(|h| h.host == self.host && !platform::is_running(h.pid));
        self.put_page(path, PageKind::Locked { holder, ended });
    }

    /// The job cannot be read.
    pub(super) fn show_failed(&mut self, path: String, message: String) {
        self.put_page(path, PageKind::Failed { message });
    }

    fn put_page(&mut self, path: String, kind: PageKind) {
        let id = if let Some(page) = self.pages.iter_mut().find(|p| same_file(&p.path, &path)) {
            page.kind = kind;
            page.id
        } else {
            self.next_page += 1;
            let id = self.next_page;
            self.pages.push(OpenPage { id, path, kind });
            id
        };
        self.activate_page(id);
    }

    fn activate_page(&mut self, id: u64) {
        if self.page.is_none() {
            self.page_return = self.active;
        }
        self.active = None;
        self.page = Some(id);
        self.page_fresh = true;
    }

    fn close_page(&mut self, id: u64) {
        self.pages.retain(|p| p.id != id);
        if self.page == Some(id) {
            self.page = None;
            self.active = self
                .page_return
                .filter(|d| self.tab_order.contains(d))
                .or_else(|| self.tab_order.first().copied());
        }
    }

    /// The job opened: its page goes. Returns who held the lock, for the read-only bar.
    pub(super) fn close_pages_of(&mut self, path: &str) -> Option<Holder> {
        let at = self.pages.iter().position(|p| same_file(&p.path, path))?;
        let page = self.pages.remove(at);
        if self.page == Some(page.id) {
            self.page = None;
        }
        match page.kind {
            PageKind::Locked {
                holder: Some(info), ..
            } => Some(Holder::from(&info)),
            _ => None,
        }
    }

    fn page_path(&self, id: u64) -> Option<String> {
        self.pages
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.path.clone())
    }

    pub(super) fn page_op(&mut self, op: &PageOp) {
        match *op {
            PageOp::Show(id) => {
                if self.pages.iter().any(|p| p.id == id) {
                    self.activate_page(id);
                }
            }
            PageOp::Close(id) => self.close_page(id),
            PageOp::ReadOnly(id) => {
                if let Some(path) = self.page_path(id) {
                    self.open_path(&path, true, false, false);
                }
            }
            PageOp::Retry(id) => {
                if let Some(path) = self.page_path(id) {
                    self.open_path(&path, false, false, false);
                }
            }
            PageOp::TakeOver(id) => {
                let found = self.pages.iter().find(|p| p.id == id);
                if let Some(OpenPage {
                    path,
                    kind: PageKind::Locked { holder, .. },
                    ..
                }) = found
                {
                    let prompt = Prompt::TakeOver {
                        path: path.clone(),
                        user: holder.as_ref().map(|h| h.user.clone()),
                    };
                    self.open_prompt(prompt);
                }
            }
        }
    }

    /// `Esc` closes the page that is shown (`files.md` 4), unless a question, a menu or the
    /// palette took it.
    pub(super) fn page_escape(&mut self, ctx: &Context, taken: bool) {
        let Some(id) = self.page else {
            return;
        };
        if taken || egui::Popup::is_any_open(ctx) {
            return;
        }
        // A field being typed into keeps its key.
        if !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.close_page(id);
        }
    }
}
