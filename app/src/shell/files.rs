// SPDX-License-Identifier: GPL-3.0-or-later

//! What the file commands need besides the session (`docs/specs/ui/files.md` 2 to 4): the system
//! dialogs that ask for a file or a folder, and the questions the app puts to the user before it
//! throws something away (unsaved changes, a job that is open elsewhere, a file that changed on
//! disk).
//!
//! A dialog is started on the thread of the window, where the system wants it; a thread of its
//! own only waits for the answer and passes it on through a channel, so the frame is never
//! blocked and the tests can put a script in their place ([`scripted`]).

use std::future::Future;
use std::path::PathBuf;
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use egui::{Align2, Area, Color32, Frame, Key, Margin, Order, Sense, Stroke, Ui, Vec2};
use spork_session::DocId;

use crate::design::Tokens;
use crate::design::tokens::{radius, space};
use crate::shell::confirmations::Question;
use crate::texts::Texts;

/// What an answer of a dialog is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// A job to open.
    Open,
    /// The file a document is saved to.
    SaveAs(DocId),
    /// The package a document is written to.
    Pack(DocId),
    /// The folder a package is unpacked into, asked for when the one next to it cannot be
    /// written.
    UnpackTo,
    /// The PDF the registration test sheet of a layout is written to.
    RegistrationSheet(DocId, spork_model::LayoutId),
    /// The folder an export is written to.
    Export(DocId),
    /// The target folder of the output of a document, kept in its workspace state.
    OutputDir(DocId),
    /// The program that opens the written files (setting `open_after_export`).
    OpenAfterExport,
    /// A PDF or an image added to a document, or, with no document, to a new one (the quick
    /// start).
    AddSources(Option<DocId>),
    /// Files added by `file.add_sources` or `pages.add` to the part of the selection.
    AddSelected(DocId),
    /// The file that takes the place of a source.
    ReplaceSource(DocId, spork_model::common::SourceId),
    /// The folder missing files of a document are looked for in.
    SearchSources(DocId),
    /// The file a proof is written to.
    Proof(DocId, spork_session::Proof),
    /// The file a data export is written to.
    ExportData(DocId, spork_session::DataExport),
    /// The file the job schema is written to.
    JobSchema,
    /// The image or PDF of a mark of the layout of a document.
    MarkFile {
        /// The document.
        doc: DocId,
        /// The layout the mark goes to.
        layout: spork_model::LayoutId,
        /// Image or PDF.
        art: spork_session::defaults::FileArt,
    },
    /// The image or PDF file of the marks the inspector shows (their pick waits in the chrome).
    MarkPath {
        /// The document.
        doc: DocId,
    },
    /// A keymap file to take over (the page of the first start).
    ImportKeymap,
    /// The diagnostics package is written.
    SaveDiagnostics,
    /// The settings backup is written.
    SaveBackup,
    /// A settings backup to restore.
    OpenBackup,
    /// A further team folder of the library (settings page).
    TeamFolder,
    /// The file of the data source of a document (variable data).
    DataFile {
        /// The document.
        doc: DocId,
    },
    /// The file the rule editor tests with the chosen hot folder.
    TestFile,
    /// A folder of the hot folder chosen in the rule editor.
    RuleDir(crate::automation::rules::Dir),
    /// An input file of the command line generator.
    CliInput,
    /// The output folder of the command line generator.
    CliOutput,
}

/// The kind of dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Choose a job file to read.
    OpenJob,
    /// Choose a job file to write.
    SaveJob,
    /// Choose a package to write.
    SavePack,
    /// Choose a PDF file to write.
    SavePdf,
    /// Choose a file with this extension to write (data exports, the job schema).
    SaveData(&'static str),
    /// Choose a folder.
    Folder,
    /// Choose a PDF or an image to read.
    Source,
    /// Choose an image for a mark.
    MarkImage,
    /// Choose a PDF for a mark.
    MarkPdf,
    /// Choose a table (CSV, TSV or XLSX) for the variable data.
    DataFile,
    /// Choose a keymap file (`keymap.json`).
    KeymapFile,
    /// Choose a settings backup (`*.spork-settings`).
    Backup,
    /// Choose a program (any file).
    Program,
}

/// A question to the system dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// What the answer is for; it comes back with the answer.
    pub purpose: Purpose,
    /// File or folder.
    pub kind: Kind,
    /// The title of the dialog.
    pub title: String,
    /// The folder the dialog starts in.
    pub dir: Option<PathBuf>,
    /// The suggested file name (save dialogs).
    pub name: Option<String>,
}

/// The answer of a dialog; `path` is `None` when the user cancelled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    /// What it was asked for.
    pub purpose: Purpose,
    /// The file or folder.
    pub path: Option<PathBuf>,
}

/// Something that shows the system dialogs.
pub trait Picker: Send {
    /// Starts a dialog. `ctx` is woken when the answer is there. Called on the thread of the
    /// window: the dialogs of some systems have to be made there.
    fn ask(&mut self, ctx: &egui::Context, ask: Ask);
    /// The answers that came in since the last call.
    fn poll(&mut self) -> Vec<Answered>;
    /// Whether a dialog is open: a second one is not started then.
    fn busy(&self) -> bool;
}

/// The dialogs of the operating system.
pub struct SystemPicker {
    tx: Sender<Answered>,
    rx: Receiver<Answered>,
    open: usize,
}

impl std::fmt::Debug for SystemPicker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemPicker")
            .field("open", &self.open)
            .finish_non_exhaustive()
    }
}

impl Default for SystemPicker {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { tx, rx, open: 0 }
    }
}

impl SystemPicker {
    /// A picker with no dialog open.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

struct Unpark(Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Runs a future to its end on this thread.
fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

/// The answer of a dialog that is open.
type Pending = Pin<Box<dyn Future<Output = Option<PathBuf>> + Send>>;

/// Opens the dialog. This runs on the calling thread, which has to be the one of the window:
/// the dialog of some systems must be made there. Only waiting for its answer is left to the
/// returned future, which another thread can do.
fn start(ask: Ask) -> Pending {
    let mut dialog = rfd::AsyncFileDialog::new().set_title(ask.title);
    if let Some(dir) = ask.dir {
        dialog = dialog.set_directory(dir);
    }
    if ask.kind == Kind::OpenJob {
        dialog = dialog.add_filter("Spork Imposer", &["spork", "sporkpack"]);
    }
    if ask.kind == Kind::SaveJob {
        dialog = dialog.add_filter("Spork Imposer", &["spork"]);
    }
    if ask.kind == Kind::SavePack {
        dialog = dialog.add_filter("Spork Imposer", &["sporkpack"]);
    }
    if ask.kind == Kind::SavePdf {
        dialog = dialog.add_filter("PDF", &["pdf"]);
    }
    if let Kind::SaveData(extension) = ask.kind {
        dialog = dialog.add_filter(extension.to_uppercase(), &[extension]);
    }
    if ask.kind == Kind::Source {
        dialog = dialog.add_filter(
            "PDF, JPEG, PNG, TIFF",
            &["pdf", "jpg", "jpeg", "png", "tif", "tiff"],
        );
    }
    if ask.kind == Kind::MarkImage {
        dialog = dialog.add_filter("JPEG, PNG, TIFF", &["jpg", "jpeg", "png", "tif", "tiff"]);
    }
    if ask.kind == Kind::MarkPdf {
        dialog = dialog.add_filter("PDF", &["pdf"]);
    }
    if ask.kind == Kind::KeymapFile {
        dialog = dialog.add_filter("JSON", &["json"]);
    }
    if ask.kind == Kind::Backup {
        dialog = dialog.add_filter("Spork Imposer", &["spork-settings"]);
    }
    if ask.kind == Kind::DataFile {
        dialog = dialog.add_filter("CSV, TSV, XLSX", &["csv", "tsv", "txt", "xlsx"]);
    }
    if let Some(name) = ask.name {
        dialog = dialog.set_file_name(name);
    }
    let picked: Pin<Box<dyn Future<Output = Option<rfd::FileHandle>> + Send>> = match ask.kind {
        Kind::OpenJob
        | Kind::Source
        | Kind::MarkImage
        | Kind::MarkPdf
        | Kind::DataFile
        | Kind::KeymapFile
        | Kind::Backup
        | Kind::Program => Box::pin(dialog.pick_file()),
        Kind::SaveJob | Kind::SavePack | Kind::SavePdf | Kind::SaveData(_) => {
            Box::pin(dialog.save_file())
        }
        Kind::Folder => Box::pin(dialog.pick_folder()),
    };
    Box::pin(async move { picked.await.map(|file| file.path().to_path_buf()) })
}

impl Picker for SystemPicker {
    fn ask(&mut self, ctx: &egui::Context, ask: Ask) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.open += 1;
        let purpose = ask.purpose;
        let pending = start(ask);
        let started = thread::Builder::new()
            .name("system-dialog".to_owned())
            .spawn(move || {
                let path = block_on(pending);
                // The shell may be gone by now; nobody is left to answer.
                let _ = tx.send(Answered { purpose, path });
                ctx.request_repaint();
            });
        if started.is_err() {
            // No thread, no dialog: the same as a cancel.
            self.open -= 1;
            let _ = self.tx.send(Answered {
                purpose,
                path: None,
            });
        }
    }

    fn poll(&mut self) -> Vec<Answered> {
        let answers: Vec<Answered> = self.rx.try_iter().collect();
        self.open = self.open.saturating_sub(answers.len());
        answers
    }

    fn busy(&self) -> bool {
        self.open > 0
    }
}

/// A picker that answers from a script, for the tests.
#[cfg(test)]
pub mod scripted {
    use std::collections::VecDeque;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};

    use super::{Answered, Ask, Picker};

    /// What the test sees and feeds.
    #[derive(Clone, Debug, Default)]
    pub struct Handle {
        asked: Arc<Mutex<Vec<Ask>>>,
        answers: Arc<Mutex<VecDeque<Option<PathBuf>>>>,
        held: Arc<AtomicBool>,
    }

    impl Handle {
        /// The next dialog answers with `path` (`None`: the user cancels).
        pub fn answer(&self, path: Option<&str>) {
            self.answers
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push_back(path.map(PathBuf::from));
        }

        /// From now on a dialog stays open once started: it is busy and gives no answer until
        /// [`Handle::release`].
        pub fn hold(&self) {
            self.held.store(true, Ordering::SeqCst);
        }

        /// The dialogs that are open answer.
        pub fn release(&self) {
            self.held.store(false, Ordering::SeqCst);
        }

        /// The dialogs that were started.
        #[must_use]
        pub fn asked(&self) -> Vec<Ask> {
            self.asked
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }
    }

    /// The picker the shell holds.
    #[derive(Debug)]
    pub struct Scripted {
        handle: Handle,
        ready: Vec<Answered>,
    }

    impl Scripted {
        /// A picker and the handle of the test.
        #[must_use]
        pub fn new() -> (Self, Handle) {
            let handle = Handle::default();
            (
                Self {
                    handle: handle.clone(),
                    ready: Vec::new(),
                },
                handle,
            )
        }
    }

    impl Picker for Scripted {
        fn ask(&mut self, ctx: &egui::Context, ask: Ask) {
            let path = self
                .handle
                .answers
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop_front()
                .flatten();
            self.ready.push(Answered {
                purpose: ask.purpose,
                path,
            });
            self.handle
                .asked
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(ask);
            ctx.request_repaint();
        }

        fn poll(&mut self) -> Vec<Answered> {
            if self.handle.held.load(Ordering::SeqCst) {
                return Vec::new();
            }
            std::mem::take(&mut self.ready)
        }

        fn busy(&self) -> bool {
            self.handle.held.load(Ordering::SeqCst) && !self.ready.is_empty()
        }
    }
}

/// What happens to the documents once they are saved or given up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    /// Close them.
    Close,
    /// Close them and leave the program.
    Quit,
}

/// A document with unsaved changes, and whether to save it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsaved {
    /// The document.
    pub doc: DocId,
    /// Its name.
    pub name: String,
    /// Whether the changes are saved first.
    pub save: bool,
}

/// A question to the user. It is modal (`docs/plan/07-ui-ux.md`: unsaved changes and destructive
/// actions are the exceptions to the rule that nothing is).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prompt {
    /// Documents with unsaved changes are about to go.
    Unsaved {
        /// The documents.
        items: Vec<Unsaved>,
        /// What follows.
        then: After,
    },
    /// The file was changed by another program since it was read.
    Changed {
        /// The document.
        doc: DocId,
        /// Its name.
        name: String,
    },
    /// Files of an export exist in its folder and the job asks what to do (`on_conflict: ask`,
    /// `panels-domain.md` 11.4 Nr. 4).
    Conflict {
        /// The document.
        doc: DocId,
        /// The folder of the export; `None` for the folder of the job file.
        dir: Option<String>,
        /// The names of the files that exist.
        files: Vec<String>,
        /// The job writes data exports as well: the answer counts for their files too, which
        /// the list does not name.
        exports: bool,
    },
    /// Overwriting a file that changed on disk throws the other changes away.
    Overwrite {
        /// The document.
        doc: DocId,
        /// Its name.
        name: String,
    },
    /// Taking a lock over can cost the other user their changes: the user must say yes.
    TakeOver {
        /// The file.
        path: String,
        /// The one who holds the lock, for the text; `None` when the lock file cannot be read.
        user: Option<String>,
    },
    /// Restoring a backup replaces the keymap and the workspaces of this configuration folder.
    RestoreFiles {
        /// The folder.
        config: String,
        /// The keymap is among them.
        keymap: bool,
        /// The workspaces are among them.
        workspaces: bool,
    },
    /// Restoring a backup overwrites assets of the library.
    ReplaceAssets {
        /// How many.
        count: usize,
    },
    /// The library already has a preset of a package (`files.md` 5.3).
    PresetTaken {
        /// Its id.
        id: String,
    },
    /// Replacing a preset of the library throws the one there away.
    ReplacePreset {
        /// Its id.
        id: String,
    },
    /// Recovery files are about to be removed for good (`files.md` 3.4).
    DiscardRecovery {
        /// The entries.
        entries: Vec<String>,
        /// The name of the job, when it is one.
        name: Option<String>,
    },
    /// A template file is opened: take it into the library before a job is made from it
    /// (`files.md` 13)?
    ImportTemplate {
        /// The file.
        path: String,
        /// Its name, for the question.
        name: String,
    },
    /// The program ends while the rules of the hot folders have unsaved changes (spec
    /// `hotfolder.md` 12.2).
    UnsavedRules,
    /// A copy of an example job is there already: write a fresh one or open it as it is.
    ResetExample {
        /// The folder name of the example.
        name: &'static str,
        /// Its name in the interface.
        title: String,
    },
}

/// What the user chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// Save, then go on.
    Save,
    /// Go on without saving.
    Discard,
    /// Do nothing.
    Cancel,
    /// Take the lock over.
    TakeOver,
    /// Overwrite the file that changed.
    Overwrite,
    /// Save to another file.
    SaveAs,
    /// Write the files under new names (`name-2.pdf`).
    Number,
    /// Open what is there.
    Open,
    /// Take the file into the library.
    Import,
    /// Leave this one out and go on.
    Skip,
}

/// The answers "Don't ask again" can keep, with the word stored in `confirmations.json`.
/// "Cancel" is never kept.
const KEPT: &[(Question, Reply, &str)] = &[
    (Question::DiscardRecovery, Reply::Discard, "discard"),
    (Question::ResetExample, Reply::Overwrite, "fresh"),
    (Question::ResetExample, Reply::Open, "open"),
    (Question::RestoreFiles, Reply::Overwrite, "replace"),
    (Question::ReplaceAssets, Reply::Overwrite, "replace"),
    (Question::ReplacePreset, Reply::Overwrite, "replace"),
    (Question::PresetTaken, Reply::Overwrite, "replace"),
    (Question::PresetTaken, Reply::Number, "copy"),
    (Question::PresetTaken, Reply::Skip, "skip"),
    (Question::Conflict, Reply::Overwrite, "overwrite"),
    (Question::Conflict, Reply::Number, "number"),
    (Question::ImportTemplate, Reply::Import, "import"),
];

impl Prompt {
    /// Which of the modal questions of the app this is.
    #[must_use]
    pub const fn question(&self) -> Question {
        match self {
            Prompt::Unsaved { .. } => Question::Unsaved,
            Prompt::Changed { .. } => Question::Changed,
            Prompt::Conflict { .. } => Question::Conflict,
            Prompt::Overwrite { .. } => Question::Overwrite,
            Prompt::TakeOver { .. } => Question::TakeOver,
            Prompt::RestoreFiles { .. } => Question::RestoreFiles,
            Prompt::ReplaceAssets { .. } => Question::ReplaceAssets,
            Prompt::PresetTaken { .. } => Question::PresetTaken,
            Prompt::ReplacePreset { .. } => Question::ReplacePreset,
            Prompt::DiscardRecovery { .. } => Question::DiscardRecovery,
            Prompt::ImportTemplate { .. } => Question::ImportTemplate,
            Prompt::ResetExample { .. } => Question::ResetExample,
            Prompt::UnsavedRules => Question::UnsavedRules,
        }
    }

    /// The word under which `reply` is kept; `None` for an answer that is not.
    #[must_use]
    pub fn kept_word(&self, reply: Reply) -> Option<&'static str> {
        let question = self.question();
        KEPT.iter()
            .find(|(q, r, _)| *q == question && *r == reply)
            .map(|(_, _, word)| *word)
    }

    /// The answer a kept word stands for; `None` for a word this question does not know.
    #[must_use]
    pub fn kept_reply(&self, word: &str) -> Option<Reply> {
        let question = self.question();
        KEPT.iter()
            .find(|(q, _, w)| *q == question && *w == word)
            .map(|(_, reply, _)| *reply)
    }
}

/// How many names of existing files the question lists before "und n weitere".
const CONFLICT_NAMES: usize = 8;

/// Shows the question in the middle of the window and returns what the user chose in this frame.
/// `Esc` cancels; the first button has the keyboard focus when the question appears. A question
/// whose answer can be kept has the box "Don't ask again", ticked state in `dont_ask`.
pub fn show_prompt(
    ctx: &egui::Context,
    texts: &Texts,
    t: &Tokens,
    prompt: &mut Prompt,
    fresh: bool,
    dont_ask: &mut bool,
) -> Option<Reply> {
    // A veil that takes the clicks, so nothing behind the question is operated.
    Area::new(egui::Id::unique("ui-file-prompt-veil"))
        .order(Order::Middle)
        .fixed_pos(egui::Pos2::ZERO)
        .show(ctx, |ui| {
            let rect = ctx.content_rect();
            ui.allocate_rect(rect, Sense::click_and_drag());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_black_alpha(110));
        });
    let mut reply = None;
    Area::new(egui::Id::unique("ui-file-prompt"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            Frame::new()
                .fill(t.surface_2)
                .stroke(Stroke::new(1.0, t.border_strong))
                .corner_radius(radius::CARD)
                .inner_margin(Margin::same(space::S4 as i8))
                .show(ui, |ui| {
                    ui.set_width(380.0);
                    reply = content(ui, texts, prompt, fresh);
                    if prompt.question().key().is_some() {
                        ui.add_space(space::S2);
                        ui.checkbox(dont_ask, texts.get("ui-confirm-dont-ask"));
                    }
                });
        });
    if reply.is_none() && ctx.input(|i| i.key_pressed(Key::Escape)) {
        reply = Some(Reply::Cancel);
    }
    reply
}

fn heading(ui: &mut Ui, text: String) {
    ui.label(egui::RichText::new(text).strong().size(15.0));
    ui.add_space(space::S2);
}

/// A button of the question; the first one of the row takes the keyboard focus when `fresh`.
fn button(ui: &mut Ui, label: String, first: bool, fresh: bool) -> bool {
    let response = ui.button(label);
    if first && fresh {
        response.request_focus();
    }
    response.clicked()
}

fn content(ui: &mut Ui, texts: &Texts, prompt: &mut Prompt, fresh: bool) -> Option<Reply> {
    let mut reply = None;
    match prompt {
        Prompt::Unsaved { items, .. } => {
            heading(ui, texts.get("ui-file-unsaved-title"));
            if let [only] = items.as_slice() {
                ui.label(texts.fmt("ui-file-unsaved-one", &[("name", &only.name)]));
            } else {
                ui.label(texts.get("ui-file-unsaved-many"));
                ui.add_space(space::S1);
                for item in items.iter_mut() {
                    ui.checkbox(&mut item.save, item.name.clone());
                }
            }
            ui.add_space(space::S3);
            ui.horizontal(|ui| {
                let save = texts.get("ui-file-unsaved-save");
                if button(ui, save, true, fresh) {
                    reply = Some(Reply::Save);
                }
                if button(ui, texts.get("ui-file-unsaved-discard"), false, fresh) {
                    reply = Some(Reply::Discard);
                }
                if button(ui, texts.get("ui-file-cancel"), false, fresh) {
                    reply = Some(Reply::Cancel);
                }
            });
        }
        Prompt::TakeOver { user, .. } => {
            heading(ui, texts.get("ui-file-take-over-title"));
            let warning = match user.as_deref() {
                Some(user) => texts.fmt("ui-file-take-over-warning", &[("user", user)]),
                None => texts.get("ui-file-take-over-warning-unknown"),
            };
            ui.label(warning);
            ui.add_space(space::S3);
            ui.horizontal(|ui| {
                // The safe answer has the focus.
                if button(ui, texts.get("ui-file-cancel"), true, fresh) {
                    reply = Some(Reply::Cancel);
                }
                if button(ui, texts.get("ui-page-take-over"), false, fresh) {
                    reply = Some(Reply::TakeOver);
                }
            });
        }
        Prompt::Conflict { files, exports, .. } => {
            heading(ui, texts.get("ui-file-conflict-title"));
            let count = files.len().to_string();
            ui.label(texts.fmt("ui-file-conflict-text", &[("count", &count)]));
            ui.add_space(space::S1);
            for name in files.iter().take(CONFLICT_NAMES) {
                ui.label(format!("• {name}"));
            }
            if files.len() > CONFLICT_NAMES {
                let more = (files.len() - CONFLICT_NAMES).to_string();
                ui.label(texts.fmt("ui-file-conflict-more", &[("count", &more)]));
            }
            if *exports {
                ui.add_space(space::S1);
                ui.label(texts.get("ui-file-conflict-exports"));
            }
            ui.add_space(space::S3);
            ui.horizontal(|ui| {
                if button(ui, texts.get("ui-file-conflict-overwrite"), false, fresh) {
                    reply = Some(Reply::Overwrite);
                }
                // The answer that keeps every file has the focus.
                if button(ui, texts.get("ui-file-conflict-number"), true, fresh) {
                    reply = Some(Reply::Number);
                }
                if button(ui, texts.get("ui-file-cancel"), false, fresh) {
                    reply = Some(Reply::Cancel);
                }
            });
        }
        Prompt::DiscardRecovery { entries, name } => {
            heading(ui, texts.get("ui-recovery-discard-title"));
            match name {
                Some(name) => ui.label(texts.fmt("ui-recovery-discard-one", &[("name", name)])),
                None => {
                    let count = entries.len().to_string();
                    ui.label(texts.fmt("ui-recovery-discard-many", &[("count", &count)]))
                }
            };
            ui.add_space(space::S3);
            ui.horizontal(|ui| {
                // The safe answer has the focus.
                if button(ui, texts.get("ui-file-cancel"), true, fresh) {
                    reply = Some(Reply::Cancel);
                }
                if button(ui, texts.get("ui-recovery-discard"), false, fresh) {
                    reply = Some(Reply::Discard);
                }
            });
        }
        Prompt::ImportTemplate { name, .. } => {
            heading(ui, texts.get("ui-template-import-title"));
            ui.label(texts.fmt("ui-template-import-text", &[("name", name)]));
            ui.add_space(space::S3);
            ui.horizontal(|ui| {
                // The answer that writes nothing has the focus.
                if button(ui, texts.get("ui-file-cancel"), true, fresh) {
                    reply = Some(Reply::Cancel);
                }
                if button(ui, texts.get("ui-template-import"), false, fresh) {
                    reply = Some(Reply::Import);
                }
            });
        }
        Prompt::Overwrite { name, .. } => {
            heading(ui, texts.get("ui-overwrite-title"));
            ui.label(texts.fmt("ui-overwrite-text", &[("name", name)]));
            ui.add_space(space::S3);
            ui.horizontal(|ui| {
                // The safe answer has the focus.
                if button(ui, texts.get("ui-file-cancel"), true, fresh) {
                    reply = Some(Reply::Cancel);
                }
                if button(ui, texts.get("ui-file-changed-overwrite"), false, fresh) {
                    reply = Some(Reply::Overwrite);
                }
            });
        }
        Prompt::RestoreFiles {
            config,
            keymap,
            workspaces,
        } => {
            heading(ui, texts.get("ui-restore-files-title"));
            let key = match (*keymap, *workspaces) {
                (true, true) => "ui-restore-files-both",
                (true, false) => "ui-restore-files-keymap",
                _ => "ui-restore-files-workspaces",
            };
            ui.label(texts.fmt(key, &[("folder", config)]));
            ui.add_space(space::S3);
            ui.horizontal(|ui| {
                // The safe answer has the focus.
                if button(ui, texts.get("ui-file-cancel"), true, fresh) {
                    reply = Some(Reply::Cancel);
                }
                if button(ui, texts.get("ui-restore-replace"), false, fresh) {
                    reply = Some(Reply::Overwrite);
                }
            });
        }
        Prompt::ReplaceAssets { count } => {
            heading(ui, texts.get("ui-restore-assets-title"));
            ui.label(texts.fmt("ui-restore-assets-text", &[("count", &count.to_string())]));
            ui.add_space(space::S3);
            ui.horizontal(|ui| {
                // The safe answer has the focus.
                if button(ui, texts.get("ui-file-cancel"), true, fresh) {
                    reply = Some(Reply::Cancel);
                }
                if button(ui, texts.get("ui-restore-replace"), false, fresh) {
                    reply = Some(Reply::Overwrite);
                }
            });
        }
        Prompt::PresetTaken { id } => {
            heading(ui, texts.get("ui-pack-taken-title"));
            ui.label(texts.fmt("ui-pack-taken-text", &[("id", id)]));
            ui.add_space(space::S3);
            ui.horizontal(|ui| {
                if button(ui, texts.get("ui-pack-skip"), true, fresh) {
                    reply = Some(Reply::Skip);
                }
                if button(ui, texts.get("ui-pack-replace"), false, fresh) {
                    reply = Some(Reply::Overwrite);
                }
                if button(ui, texts.get("ui-pack-copy"), false, fresh) {
                    reply = Some(Reply::Number);
                }
            });
        }
        Prompt::ReplacePreset { id } => {
            heading(ui, texts.get("ui-pack-replace-title"));
            ui.label(texts.fmt("ui-pack-replace-text", &[("id", id)]));
            ui.add_space(space::S3);
            ui.horizontal(|ui| {
                if button(ui, texts.get("ui-file-cancel"), true, fresh) {
                    reply = Some(Reply::Cancel);
                }
                if button(ui, texts.get("ui-pack-replace"), false, fresh) {
                    reply = Some(Reply::Overwrite);
                }
            });
        }
        Prompt::UnsavedRules => {
            heading(ui, texts.get("ui-rules-quit-title"));
            ui.label(texts.get("ui-rules-quit-text"));
            ui.add_space(space::S3);
            ui.horizontal(|ui| {
                // The answer that keeps the changes has the focus.
                if button(ui, texts.get("ui-file-cancel"), true, fresh) {
                    reply = Some(Reply::Cancel);
                }
                if button(ui, texts.get("ui-rules-quit-discard"), false, fresh) {
                    reply = Some(Reply::Discard);
                }
            });
        }
        Prompt::ResetExample { title, .. } => {
            heading(ui, texts.get("ui-example-reset-title"));
            ui.label(texts.fmt("ui-example-reset-text", &[("name", title)]));
            ui.add_space(space::S3);
            ui.horizontal(|ui| {
                // The answer that keeps the changes has the focus.
                if button(ui, texts.get("ui-example-reset"), false, fresh) {
                    reply = Some(Reply::Overwrite);
                }
                if button(ui, texts.get("ui-example-keep"), true, fresh) {
                    reply = Some(Reply::Open);
                }
                if button(ui, texts.get("ui-file-cancel"), false, fresh) {
                    reply = Some(Reply::Cancel);
                }
            });
        }
        Prompt::Changed { name, .. } => {
            heading(ui, texts.get("ui-file-changed-title"));
            ui.label(texts.fmt("ui-file-changed-text", &[("name", name)]));
            ui.add_space(space::S3);
            ui.horizontal(|ui| {
                if button(ui, texts.get("ui-file-changed-save-as"), true, fresh) {
                    reply = Some(Reply::SaveAs);
                }
                if button(ui, texts.get("ui-file-changed-overwrite"), false, fresh) {
                    reply = Some(Reply::Overwrite);
                }
                if button(ui, texts.get("ui-file-cancel"), false, fresh) {
                    reply = Some(Reply::Cancel);
                }
            });
        }
    }
    reply
}

/// The last component of `path`, for the texts.
#[must_use]
pub fn file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_future_that_is_ready_at_once_comes_back() {
        assert_eq!(block_on(async { 7 }), 7);
    }

    #[test]
    fn a_future_that_waits_for_another_thread_comes_back() {
        let (tx, rx) = mpsc::channel();
        let sender = thread::spawn(move || {
            thread::sleep(std::time::Duration::from_millis(20));
            tx.send(5).expect("the receiver is there");
        });
        // Poll a channel through a future that wakes itself: the loop must park and wake.
        struct Ready(Receiver<i32>);
        impl Future for Ready {
            type Output = i32;
            fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<i32> {
                match self.0.try_recv() {
                    Ok(value) => Poll::Ready(value),
                    Err(_) => {
                        cx.waker().wake_by_ref();
                        Poll::Pending
                    }
                }
            }
        }
        assert_eq!(block_on(Ready(rx)), 5);
        sender.join().expect("the sender ends");
    }

    #[test]
    fn the_name_of_a_file_is_its_last_component() {
        assert_eq!(file_name("/a/b/job.spork"), "job.spork");
        assert_eq!(file_name("job.spork"), "job.spork");
    }
}
