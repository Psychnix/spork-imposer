// SPDX-License-Identifier: GPL-3.0-or-later

//! The tabs of jobs that did not open: "locked" (`files.md` 4) and "cannot be read" (2.1,
//! 14). Each is a page in place of the document, not a modal question.

use egui::{Align, Layout, RichText, Ui};
use spork_i18n::Lang;
use spork_session::LockInfo;

use super::chrome::{Env, Out};
use super::files::file_name;
use crate::design::tokens::space;

/// Why the job is not open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageKind {
    /// It is open elsewhere.
    Locked {
        /// Who holds the lock; `None` when the lock file cannot be read.
        holder: Option<LockInfo>,
        /// The lock was left behind by a program of this computer that has ended.
        ended: bool,
    },
    /// It cannot be read.
    Failed {
        /// The technical message, in English.
        message: String,
    },
}

/// A tab in place of a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenPage {
    /// Number of the tab.
    pub id: u64,
    /// The file.
    pub path: String,
    /// Why it is not open.
    pub kind: PageKind,
}

impl OpenPage {
    /// The title of its tab.
    #[must_use]
    pub fn title(&self, texts: &crate::texts::Texts) -> String {
        let name = file_name(&self.path);
        let key = match self.kind {
            PageKind::Locked { .. } => "ui-page-locked-tab",
            PageKind::Failed { .. } => "ui-page-failed-tab",
        };
        texts.fmt(key, &[("name", &name)])
    }
}

/// What the user does on a page or its tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageOp {
    /// Shows the page.
    Show(u64),
    /// Closes the tab.
    Close(u64),
    /// Opens the job read-only.
    ReadOnly(u64),
    /// Asks whether to take the lock over.
    TakeOver(u64),
    /// Tries to open the job again.
    Retry(u64),
}

fn since(seconds: i64, lang: Lang) -> String {
    crate::panels::recovery::time(seconds, lang)
}

/// Draws the page; `fresh` gives it the keyboard focus.
pub fn show(ui: &mut Ui, env: &Env<'_>, page: &OpenPage, fresh: bool, out: &mut Vec<Out>) {
    let texts = env.texts;
    ui.with_layout(Layout::top_down(Align::Center), |ui| {
        ui.add_space(space::S4 * 4.0);
        ui.set_max_width(560.0);
        ui.label(RichText::new(page.title(texts)).strong().size(17.0));
        ui.add_space(space::S3);
        match &page.kind {
            PageKind::Locked { holder, ended } => {
                match holder {
                    Some(info) => ui.label(texts.fmt(
                        "ui-page-locked-by",
                        &[
                            ("user", &info.user),
                            ("host", &info.host),
                            ("time", &since(info.since, texts.lang())),
                        ],
                    )),
                    None => ui.label(texts.get("ui-page-locked-unknown")),
                };
                if *ended {
                    ui.label(texts.get("ui-page-locked-ended"));
                }
                ui.add_space(space::S3);
                let id = page.id;
                let take = texts.get("ui-page-take-over");
                let take = if *ended {
                    // The lock is no one's: taking it over is the main button.
                    egui::Button::new(RichText::new(take).color(env.t.surface_0)).fill(env.t.accent)
                } else {
                    egui::Button::new(take)
                };
                if ui
                    .push_id("read-only", |ui| {
                        let button = egui::Button::new(texts.get("ui-page-read-only"));
                        let response = ui.add(button);
                        if fresh {
                            response.request_focus();
                        }
                        response.clicked()
                    })
                    .inner
                {
                    out.push(Out::Page(PageOp::ReadOnly(id)));
                }
                if ui.add(take).clicked() {
                    out.push(Out::Page(PageOp::TakeOver(id)));
                }
                if ui.button(texts.get("ui-file-cancel")).clicked() {
                    out.push(Out::Page(PageOp::Close(id)));
                }
            }
            PageKind::Failed { message } => {
                let name = file_name(&page.path);
                ui.label(texts.fmt("ui-page-failed", &[("name", &name)]));
                ui.add_space(space::S2);
                ui.colored_label(env.t.text_secondary, message);
                ui.add_space(space::S3);
                let retry = ui.button(texts.get("ui-page-retry"));
                if fresh {
                    retry.request_focus();
                }
                if retry.clicked() {
                    out.push(Out::Page(PageOp::Retry(page.id)));
                }
                if ui.button(texts.get("ui-page-close")).clicked() {
                    out.push(Out::Page(PageOp::Close(page.id)));
                }
            }
        }
    });
}
