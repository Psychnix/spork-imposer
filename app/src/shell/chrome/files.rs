// SPDX-License-Identifier: GPL-3.0-or-later

//! The file commands of the shell (`docs/specs/ui/files.md` 2 to 4, `commands.md` 3): open,
//! save, save as, close, quit and export. The session does the work; this module asks for the
//! file or the folder with the system dialog, puts the questions of `files.rs` to the user, and
//! remembers where a longer chain (save every document that is left, then close it, then leave)
//! stands.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use egui::{Context, ViewportCommand, ViewportId};
use spork_session::{
    DocId, RECENT_FILES, Request, Response, RpcError, Settings, Slice, SliceData, TaskSpec,
    TeamLibrary,
};

use super::{Kind, Shell};
use crate::shell::files::{
    After, Answered, Ask, Picker, Prompt, Purpose, Reply, Unsaved, file_name, show_prompt,
};

/// How often the findings are asked for before an export while the job keeps changing.
const MAX_CHECKS: u8 = 3;

/// The answer of a request the file commands sent.
pub(super) struct Done {
    tag: Tag,
    result: Result<Response, RpcError>,
}

/// What a request was for.
enum Tag {
    /// Open `path`; `read_only` and `take_over` are what the request asked for.
    Open {
        path: String,
        read_only: bool,
        take_over: bool,
        recent: bool,
        /// The request named the folder a package goes to.
        unpacking: bool,
    },
    /// Save the document (`forced`: overwrite a file that changed).
    Save { doc: DocId, forced: bool },
    /// Save the document to `path`.
    SaveAs { doc: DocId, path: String },
    /// Close the document.
    Close { doc: DocId },
    /// The findings of the checks, asked for before an export.
    Checks { doc: DocId },
    /// The job, read fresh before an export to see whether it asks about files that exist.
    ExportJob { doc: DocId, dir: String },
    /// The file list of the folder of an export, asked for to see which files exist.
    OutputFiles {
        doc: DocId,
        dir: String,
        exports: bool,
    },
    /// The session refused the export of `doc` (the refusal is reported).
    ExportRefused { doc: DocId },
    /// The session accepted the export of `doc`; it writes `revision`.
    ExportStarted {
        doc: DocId,
        task: spork_session::TaskId,
        revision: u64,
    },
}

/// The findings of a job, asked for before an export.
#[derive(Clone, Copy, Debug)]
struct Check {
    doc: DocId,
    /// How often they were asked for in this export.
    asked: u8,
    /// The newest revision of the job the app knew when it asked.
    known: u64,
}

/// A chain of steps: save these documents, then close the documents, then maybe leave.
#[derive(Debug)]
struct Flow {
    then: After,
    save: VecDeque<DocId>,
    /// The jobs to let go once the saves are done, and whether their changes are given up. A
    /// saved job is closed without giving anything up: what came in after its save is asked
    /// about again.
    close: VecDeque<(DocId, bool)>,
    /// The job whose close was sent and is not answered yet. The jobs are closed one after the
    /// other, so that a close that fails or is refused stops the ones that follow.
    closing: Option<DocId>,
    /// Every job the question was about. A job that came in later was not asked about.
    handled: Vec<DocId>,
    /// The jobs whose close was refused because they have changes.
    refused: Vec<DocId>,
    /// A step is under way (a request or a dialog); the next one waits for its answer.
    waiting: bool,
}

/// What the file commands keep between two frames.
pub(super) struct FileState {
    picker: Box<dyn Picker>,
    pub(super) prompt: Option<Prompt>,
    /// Questions that came in while another one was open; they follow in turn.
    queued: VecDeque<Prompt>,
    /// The question is new in this frame (it takes the keyboard focus).
    prompt_fresh: bool,
    /// "Don't ask again" is ticked in the open question.
    dont_ask: bool,
    flow: Option<Flow>,
    /// The findings asked for before an export that are not answered yet.
    checking: Vec<Check>,
    /// The marks of the inspector whose image or PDF file the dialog is open for.
    mark_path: Option<Box<crate::panels::inspector::PathPick>>,
    /// The selected pages of an `AddSelected` dialog, and whether the new ones go behind them.
    pub(super) add_pick: Option<(Vec<spork_model::PageId>, bool)>,
    /// The window may close: the user answered the question or nothing is unsaved.
    pub(super) quit_confirmed: bool,
    tx: Sender<Done>,
    rx: Receiver<Done>,
    /// What a test feeds to the dialogs and reads from them.
    #[cfg(test)]
    pub(super) script: crate::shell::files::scripted::Handle,
}

impl std::fmt::Debug for FileState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileState")
            .field("prompt", &self.prompt)
            .field("flow", &self.flow)
            .field("quit_confirmed", &self.quit_confirmed)
            .finish_non_exhaustive()
    }
}

impl FileState {
    #[cfg(not(test))]
    pub(super) fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            picker: Box::new(crate::shell::files::SystemPicker::new()),
            prompt: None,
            queued: VecDeque::new(),
            prompt_fresh: false,
            dont_ask: false,
            flow: None,
            checking: Vec::new(),
            mark_path: None,
            add_pick: None,
            quit_confirmed: false,
            tx,
            rx,
        }
    }

    /// The tests never open a dialog of the system: their pickers answer from a script.
    #[cfg(test)]
    pub(super) fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let (picker, script) = crate::shell::files::scripted::Scripted::new();
        Self {
            picker: Box::new(picker),
            prompt: None,
            queued: VecDeque::new(),
            prompt_fresh: false,
            dont_ask: false,
            flow: None,
            checking: Vec::new(),
            mark_path: None,
            add_pick: None,
            quit_confirmed: false,
            tx,
            rx,
            script,
        }
    }

    /// A question is open or waits for its turn: nothing else runs meanwhile.
    pub(super) fn asking(&self) -> bool {
        self.prompt.is_some() || !self.queued.is_empty()
    }

    /// Nothing else runs: a question is open or waits, or a dialog of the system is open (it
    /// does not block the window, so the app does).
    pub(super) fn modal(&self) -> bool {
        self.asking() || self.picker.busy()
    }

    /// The window may close now: the user answered, or nothing was unsaved.
    pub(super) fn allow_close(&mut self) {
        self.quit_confirmed = true;
    }

    /// Puts another picker in place of the dialogs of the system.
    pub(super) fn set_picker(&mut self, picker: Box<dyn Picker>) {
        self.picker = picker;
    }
}

/// The name of a file for a job called `name`: no path separators, `.<extension>` at the end.
pub(super) fn file_for(name: &str, extension: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim();
    let clean = if clean.is_empty() { "job" } else { clean };
    format!("{clean}.{extension}")
}

/// `path` ending in `.<extension>` (`.spork`, `.sporkpack`): a name that ends in another extension keeps it (`job.txt` becomes
/// `job.txt.spork`, as the save dialog of macOS does), so that the open dialog offers the file.
pub(super) fn with_extension(path: &Path, extension: &str) -> PathBuf {
    if path
        .extension()
        .is_some_and(|own| own.eq_ignore_ascii_case(extension))
    {
        path.to_path_buf()
    } else {
        let mut name = path.as_os_str().to_owned();
        name.push(".");
        name.push(extension);
        PathBuf::from(name)
    }
}

/// The file as the system names it, for comparing; the text itself when it cannot be resolved.
pub(super) fn canonical(path: &str) -> String {
    std::fs::canonicalize(path).map_or_else(
        |_| path.to_owned(),
        |resolved| resolved.to_string_lossy().into_owned(),
    )
}

impl Shell {
    /// Puts the dialogs in place of the ones of the system (the tests do).
    #[must_use]
    pub fn with_picker(mut self, picker: Box<dyn Picker>) -> Self {
        self.files.set_picker(picker);
        self
    }

    /// The folder a dialog starts in: the one of the file of the document, else the one of the
    /// file opened last.
    pub(super) fn start_dir(&self, doc: Option<DocId>) -> Option<PathBuf> {
        let state = self.connection.state();
        let own = doc
            .and_then(|d| state.documents.iter().find(|i| i.doc == d))
            .and_then(|i| i.path.clone());
        let from = own.or_else(|| state.settings.recent_files.first().cloned())?;
        Path::new(&from).parent().map(Path::to_path_buf)
    }

    pub(super) fn ask_dialog(&mut self, ctx: &Context, ask: Ask) {
        if self.files.picker.busy() {
            return;
        }
        self.files.picker.ask(ctx, ask);
    }

    /// The answers of the dialogs, the answers of the session to the file requests, and the
    /// question that is open. Called once per frame.
    pub(super) fn follow_files(&mut self, ctx: &Context, t: &crate::design::Tokens) {
        for answer in self.files.picker.poll() {
            self.on_picked(ctx, answer);
        }
        while let Ok(done) = self.files.rx.try_recv() {
            self.on_done(ctx, done);
        }
        self.guard_window_close(ctx);
        if self.files.prompt.is_none()
            && let Some(next) = self.files.queued.pop_front()
        {
            self.open_prompt(next);
        }
        if let Some(mut prompt) = self.files.prompt.take() {
            if let Some(reply) = self.remembered_reply(&prompt) {
                self.on_reply(ctx, prompt, reply);
                // The answer may have asked the next question.
                ctx.request_repaint();
                return;
            }
            let fresh = std::mem::take(&mut self.files.prompt_fresh);
            let dont_ask = &mut self.files.dont_ask;
            match show_prompt(ctx, &self.texts, t, &mut prompt, fresh, dont_ask) {
                Some(reply) => {
                    if self.files.dont_ask
                        && let Some(word) = prompt.kept_word(reply)
                    {
                        self.confirmations.remember(prompt.question(), word);
                    }
                    self.on_reply(ctx, prompt, reply);
                    if !self.files.queued.is_empty() || self.files.prompt.is_some() {
                        ctx.request_repaint();
                    }
                }
                None => self.files.prompt = Some(prompt),
            }
        }
    }

    /// The answer the user asked to keep for this question, if there is one that fits it.
    fn remembered_reply(&mut self, prompt: &Prompt) -> Option<Reply> {
        let word = self.confirmations.get(prompt.question())?;
        let reply = prompt.kept_reply(word)?;
        // A preset that comes back after its kept answer was applied is asked about.
        if matches!(prompt, Prompt::PresetTaken { .. }) && !self.packs.use_kept_answer() {
            return None;
        }
        Some(reply)
    }

    /// The close button of the window asks the same as `file.quit`.
    fn guard_window_close(&mut self, ctx: &Context) {
        if ctx.viewport_id() != ViewportId::ROOT
            || self.files.quit_confirmed
            || !ctx.input(|i| i.viewport().close_requested())
        {
            return;
        }
        // The list of jobs with changes may lag behind an edit that was just made, so the
        // window closes without a question only when no job is open at all and the rules of
        // the hot folders have nothing unsaved.
        if self.connection.state().documents.is_empty() && !self.unsaved_rules() {
            return;
        }
        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        self.quit_request(ctx);
    }

    /// The rule editor holds changes that are not in the configuration file yet.
    fn unsaved_rules(&self) -> bool {
        self.automation
            .link
            .rules()
            .is_some_and(|r| r.dirty() || r.saving)
    }

    /// The documents with unsaved changes, in tab order.
    fn unsaved(&self) -> Vec<Unsaved> {
        self.connection
            .state()
            .documents
            .iter()
            .filter(|d| d.dirty)
            .map(|d| Unsaved {
                doc: d.doc,
                name: d.name.clone(),
                save: true,
            })
            .collect()
    }

    /// Puts a question to the user. One that comes in while another is open waits for its turn,
    /// so that none is lost (several jobs dropped at once can each be in use).
    pub(super) fn open_prompt(&mut self, prompt: Prompt) {
        if let Some(open) = self.files.prompt.as_ref() {
            let twice = |other: &Prompt| match (other, &prompt) {
                (Prompt::TakeOver { path: a, .. }, Prompt::TakeOver { path: b, .. }) => a == b,
                _ => false,
            };
            if !twice(open) && !self.files.queued.iter().any(twice) {
                self.files.queued.push_back(prompt);
            }
            return;
        }
        self.files.prompt = Some(prompt);
        self.files.prompt_fresh = true;
        self.files.dont_ask = false;
    }

    pub(super) fn busy_with_files(&self) -> bool {
        self.files.flow.is_some() || self.files.modal()
    }

    // --- open -----------------------------------------------------------------------------

    /// "Choose a file" of the quick start: a PDF or an image for `doc`, or, with no document,
    /// for a new one.
    pub(super) fn pick_sources(&mut self, ctx: &Context, doc: Option<DocId>) {
        if self.busy_with_files() {
            return;
        }
        let ask = Ask {
            purpose: Purpose::AddSources(doc),
            kind: crate::shell::files::Kind::Source,
            title: self.texts.get("ui-file-dialog-sources"),
            dir: self.start_dir(doc),
            name: None,
        };
        self.ask_dialog(ctx, ask);
    }

    /// `marks.add.image` and `marks.add.pdf`: the system dialog for the file of the mark; a
    /// cancelled dialog adds nothing (`panels-domain.md` 2.4.1).
    pub(super) fn pick_mark_file(&mut self, ctx: &Context, art: spork_session::defaults::FileArt) {
        if self.busy_with_files() {
            return;
        }
        let Some(doc) = self.active else {
            return;
        };
        let Some(layout) = self
            .connection
            .state()
            .view(doc)
            .and_then(|view| view.active_layout)
        else {
            return;
        };
        let (kind, title) = match art {
            spork_session::defaults::FileArt::Image => (
                crate::shell::files::Kind::MarkImage,
                "ui-file-dialog-mark-image",
            ),
            spork_session::defaults::FileArt::Pdf => (
                crate::shell::files::Kind::MarkPdf,
                "ui-file-dialog-mark-pdf",
            ),
        };
        let ask = Ask {
            purpose: Purpose::MarkFile { doc, layout, art },
            kind,
            title: self.texts.get(title),
            dir: self.start_dir(Some(doc)),
            name: None,
        };
        self.ask_dialog(ctx, ask);
    }

    /// The inspector asks for the image or the PDF file of its marks; a cancelled dialog writes
    /// nothing (`panels-domain.md` 2.3.3).
    pub(super) fn pick_mark_path(
        &mut self,
        ctx: &Context,
        pick: Box<crate::panels::inspector::PathPick>,
    ) {
        if self.busy_with_files() {
            return;
        }
        let doc = pick.doc;
        let pdf = pick.pdf;
        let (kind, title) = if pdf {
            (
                crate::shell::files::Kind::MarkPdf,
                "ui-file-dialog-mark-pdf",
            )
        } else {
            (
                crate::shell::files::Kind::MarkImage,
                "ui-file-dialog-mark-image",
            )
        };
        self.files.mark_path = Some(pick);
        let ask = Ask {
            purpose: Purpose::MarkPath { doc },
            kind,
            title: self.texts.get(title),
            dir: self.start_dir(Some(doc)),
            name: None,
        };
        self.ask_dialog(ctx, ask);
    }

    /// "Wählen…" of the target folder in the panel Ausgabe (`panels-domain.md` 11.2): the
    /// system dialog for a folder; a cancelled dialog changes nothing.
    pub(super) fn pick_output_dir(&mut self, ctx: &Context, doc: DocId) {
        if self.busy_with_files() {
            return;
        }
        let dir = self
            .view_states
            .output_dir(Some(doc))
            .map(PathBuf::from)
            .or_else(|| self.start_dir(Some(doc)));
        let ask = Ask {
            purpose: Purpose::OutputDir(doc),
            kind: crate::shell::files::Kind::Folder,
            title: self.texts.get("ui-file-dialog-export-folder"),
            dir,
            name: None,
        };
        self.ask_dialog(ctx, ask);
    }

    /// "Ordner hinzufügen…" of the team folders on the settings page.
    pub(super) fn pick_team_folder(&mut self, ctx: &Context) {
        if self.busy_with_files() {
            return;
        }
        let ask = Ask {
            purpose: Purpose::TeamFolder,
            kind: crate::shell::files::Kind::Folder,
            title: self.texts.get("ui-file-dialog-team-folder"),
            dir: None,
            name: None,
        };
        self.ask_dialog(ctx, ask);
    }

    /// A folder chosen as a team folder joins the list once.
    fn add_team_folder(&mut self, folder: &Path) {
        let mut settings = self.connection.state().settings.clone();
        let canonical = |path: &Path| std::fs::canonicalize(path).unwrap_or(path.to_path_buf());
        let chosen = canonical(folder);
        if settings
            .team_libraries
            .iter()
            .any(|dir| canonical(Path::new(&dir.path)) == chosen)
        {
            let text = self.texts.get("ui-library-team-duplicate");
            self.toasts.push(Kind::Info, text, None);
            return;
        }
        settings.team_libraries.push(TeamLibrary {
            path: folder.display().to_string(),
            read_only: false,
        });
        self.connection.send(Request::SetSettings {
            settings: Box::new(settings),
        });
    }

    /// "Nach Export öffnen mit" in the panel Ausgabe (PD11): the system dialog for a program;
    /// the answer is written to the settings.
    pub(super) fn pick_open_after_export(&mut self, ctx: &Context) {
        if self.busy_with_files() {
            return;
        }
        let ask = Ask {
            purpose: Purpose::OpenAfterExport,
            kind: crate::shell::files::Kind::Program,
            title: self.texts.get("ui-file-dialog-program"),
            dir: None,
            name: None,
        };
        self.ask_dialog(ctx, ask);
    }

    /// `job.data.source`: the system dialog for the table of the variable data; a cancelled
    /// dialog changes nothing.
    pub(super) fn pick_data_file(&mut self, ctx: &Context, doc: DocId) {
        if self.busy_with_files() {
            return;
        }
        let ask = Ask {
            purpose: Purpose::DataFile { doc },
            kind: crate::shell::files::Kind::DataFile,
            title: self.texts.get("ui-file-dialog-data"),
            dir: self.start_dir(Some(doc)),
            name: None,
        };
        self.ask_dialog(ctx, ask);
    }

    /// `file.open` and `file.open_recent`.
    pub(super) fn open_job(&mut self, ctx: &Context, path: Option<String>) {
        if self.busy_with_files() {
            return;
        }
        match path {
            Some(path) => self.open_path(&path, false, false, true),
            None => {
                let ask = Ask {
                    purpose: Purpose::Open,
                    kind: crate::shell::files::Kind::OpenJob,
                    title: self.texts.get("ui-file-dialog-open"),
                    dir: self.start_dir(None),
                    name: None,
                };
                self.ask_dialog(ctx, ask);
            }
        }
    }

    /// Opens `path`; a file that is open already only brings its tab forward.
    pub(super) fn open_path(&mut self, path: &str, read_only: bool, take_over: bool, recent: bool) {
        self.open_into(path, read_only, take_over, recent, None);
    }

    /// [`Self::open_path`], for a package into the folder `unpack_to`.
    pub(super) fn open_into(
        &mut self,
        path: &str,
        read_only: bool,
        take_over: bool,
        recent: bool,
        unpack_to: Option<String>,
    ) {
        let wanted = canonical(path);
        let open = self
            .connection
            .state()
            .documents
            .iter()
            .find(|d| d.path.as_deref().is_some_and(|p| canonical(p) == wanted))
            .map(|d| d.doc);
        if let Some(doc) = open {
            if self.tab_order.contains(&doc) {
                self.active = Some(doc);
                self.page = None;
            }
            return;
        }
        let tx = self.files.tx.clone();
        let tag = Tag::Open {
            path: path.to_owned(),
            read_only,
            take_over,
            recent,
            unpacking: unpack_to.is_some(),
        };
        self.connection.request(
            Request::Open {
                path: path.to_owned(),
                read_only,
                take_over_lock: take_over,
                unpack_to,
            },
            move |_, result| {
                let _ = tx.send(Done { tag, result });
            },
        );
    }

    // --- save -----------------------------------------------------------------------------

    /// Whether the job can be written to its own file: it has one and may change it. A job that
    /// was opened read-only (the lock is held elsewhere) only goes to a file of its own.
    fn saves_in_place(&self, doc: DocId) -> bool {
        self.connection
            .state()
            .documents
            .iter()
            .any(|d| d.doc == doc && d.path.is_some() && !d.read_only)
    }

    /// `file.save`: a document without a file, or one that is read-only, goes to "save as".
    pub(super) fn save_file(&mut self, ctx: &Context, doc: DocId) {
        if self.busy_with_files() {
            return;
        }
        if self.saves_in_place(doc) {
            self.send_save(doc, false);
        } else {
            self.save_file_as(ctx, doc);
        }
    }

    fn send_save(&mut self, doc: DocId, forced: bool) {
        let tx = self.files.tx.clone();
        self.connection
            .request(Request::Save { doc, force: forced }, move |_, result| {
                let _ = tx.send(Done {
                    tag: Tag::Save { doc, forced },
                    result,
                });
            });
    }

    /// `file.save_as`.
    pub(super) fn save_file_as(&mut self, ctx: &Context, doc: DocId) {
        if self.files.picker.busy() {
            return;
        }
        let name = self
            .connection
            .state()
            .documents
            .iter()
            .find(|d| d.doc == doc)
            .map_or_else(String::new, |d| d.name.clone());
        let ask = Ask {
            purpose: Purpose::SaveAs(doc),
            kind: crate::shell::files::Kind::SaveJob,
            title: self.texts.get("ui-file-dialog-save-as"),
            dir: self.start_dir(Some(doc)),
            name: Some(file_for(&name, "spork")),
        };
        self.ask_dialog(ctx, ask);
    }

    /// Asks for the name again, with the one that would have been written: the dialog then asks
    /// about overwriting that file.
    fn ask_save_as_again(&mut self, ctx: &Context, doc: DocId, named: &Path) {
        let ask = Ask {
            purpose: Purpose::SaveAs(doc),
            kind: crate::shell::files::Kind::SaveJob,
            title: self.texts.get("ui-file-dialog-save-as"),
            dir: named.parent().map(Path::to_path_buf),
            name: named
                .file_name()
                .map(|name| name.to_string_lossy().into_owned()),
        };
        self.files.picker.ask(ctx, ask);
    }

    fn send_save_as(&mut self, doc: DocId, path: &Path) {
        let path = with_extension(path, "spork").to_string_lossy().into_owned();
        let tx = self.files.tx.clone();
        let tag = Tag::SaveAs {
            doc,
            path: path.clone(),
        };
        self.connection
            .request(Request::SaveAs { doc, path }, move |_, result| {
                let _ = tx.send(Done { tag, result });
            });
    }

    // --- close and quit -------------------------------------------------------------------

    /// `file.close`: with unsaved changes the app asks first.
    pub(super) fn close_file(&mut self, doc: DocId) {
        if self.busy_with_files() {
            return;
        }
        let item = self.unsaved().into_iter().find(|u| u.doc == doc);
        match item {
            Some(item) => self.open_prompt(Prompt::Unsaved {
                items: vec![item],
                then: After::Close,
            }),
            None => self.send_close(doc, false),
        }
    }

    /// Closes `doc`. A saved job gets its thumbnail first (the session answers in order).
    fn send_close(&mut self, doc: DocId, discard: bool) {
        let saved = !discard
            && self
                .connection
                .state()
                .document(doc)
                .is_some_and(|d| !d.dirty);
        if saved && self.capture_thumbnail(doc, true, None) {
            return;
        }
        self.close_with(doc, discard);
    }

    /// Closes a saved document whose thumbnail is drawn.
    pub(super) fn close_now(&mut self, doc: DocId) {
        self.close_with(doc, false);
    }

    fn close_with(&mut self, doc: DocId, discard: bool) {
        let tx = self.files.tx.clone();
        self.connection
            .request(Request::Close { doc, discard }, move |_, result| {
                let _ = tx.send(Done {
                    tag: Tag::Close { doc },
                    result,
                });
            });
    }

    /// `file.quit` and the close button of the window.
    pub(super) fn quit_request(&mut self, ctx: &Context) {
        if self.busy_with_files() {
            return;
        }
        if self.unsaved_rules() {
            self.open_prompt(Prompt::UnsavedRules);
            return;
        }
        self.quit_jobs(ctx);
    }

    /// The part of quitting that asks about the jobs.
    fn quit_jobs(&mut self, ctx: &Context) {
        let items = self.unsaved();
        if !items.is_empty() {
            self.open_prompt(Prompt::Unsaved {
                items,
                then: After::Quit,
            });
            return;
        }
        // The list of jobs may not know of an edit made a moment ago. The session does: it
        // refuses to close a job with changes, and that job is asked about.
        let close: Vec<(DocId, bool)> = self
            .connection
            .state()
            .documents
            .iter()
            .map(|d| (d.doc, false))
            .collect();
        if close.is_empty() {
            self.quit = true;
        } else {
            self.start_flow(ctx, After::Quit, Vec::new(), close);
        }
    }

    /// Starts the chain of a question that was answered with "save" or "don't save".
    fn start_flow(
        &mut self,
        ctx: &Context,
        then: After,
        save: Vec<DocId>,
        close: Vec<(DocId, bool)>,
    ) {
        self.files.flow = Some(Flow {
            then,
            save: save.into(),
            handled: close.iter().map(|(doc, _)| *doc).collect(),
            close: close.into(),
            closing: None,
            refused: Vec::new(),
            waiting: false,
        });
        self.advance(ctx);
    }

    /// Takes the next step of the chain.
    fn advance(&mut self, ctx: &Context) {
        let Some(flow) = self.files.flow.as_mut() else {
            return;
        };
        if flow.waiting {
            return;
        }
        if let Some(&doc) = flow.save.front() {
            flow.waiting = true;
            if self.saves_in_place(doc) {
                self.send_save(doc, false);
            } else {
                // Without a file of its own the document goes to "save as"; the dialog answers
                // later.
                self.save_file_as_in_flow(ctx, doc);
            }
            return;
        }
        // The saves are done: let the jobs go, one after the other. The program leaves only when
        // the session has answered every close, so that nothing is lost to a change that came in
        // meanwhile; a close that is refused or fails stops the ones that follow.
        if let Some((doc, discard)) = flow.close.pop_front() {
            flow.waiting = true;
            flow.closing = Some(doc);
            self.send_close(doc, discard);
            return;
        }
        self.finish_closing();
    }

    /// Ends the chain: the program leaves, unless a job still had changes; those are asked
    /// about again.
    fn finish_closing(&mut self) {
        let Some(flow) = self.files.flow.take() else {
            return;
        };
        // What is still to be asked: the jobs that kept changes, and, when the program is about
        // to leave, jobs that came in or changed after the question and were not part of it.
        let mut items: Vec<Unsaved> = flow
            .refused
            .iter()
            .map(|doc| Unsaved {
                doc: *doc,
                name: self
                    .connection
                    .state()
                    .documents
                    .iter()
                    .find(|d| d.doc == *doc)
                    .map_or_else(String::new, |d| d.name.clone()),
                save: true,
            })
            .collect();
        if flow.then == After::Quit {
            items.extend(
                self.unsaved()
                    .into_iter()
                    .filter(|u| !flow.handled.contains(&u.doc)),
            );
        }
        if items.is_empty() {
            if flow.then == After::Quit {
                self.quit = true;
            }
            return;
        }
        self.open_prompt(Prompt::Unsaved {
            items,
            then: flow.then,
        });
    }

    fn save_file_as_in_flow(&mut self, ctx: &Context, doc: DocId) {
        let name = self
            .connection
            .state()
            .documents
            .iter()
            .find(|d| d.doc == doc)
            .map_or_else(String::new, |d| d.name.clone());
        let ask = Ask {
            purpose: Purpose::SaveAs(doc),
            kind: crate::shell::files::Kind::SaveJob,
            title: self.texts.get("ui-file-dialog-save-as"),
            dir: self.start_dir(Some(doc)),
            name: Some(file_for(&name, "spork")),
        };
        self.files.picker.ask(ctx, ask);
    }

    /// Gives the chain up: nothing is closed, the program stays.
    fn abort_flow(&mut self) {
        self.files.flow = None;
    }

    // --- export ---------------------------------------------------------------------------

    /// `file.export`: nothing is written while the checks name errors. The session is asked for
    /// them, so that an edit made a moment ago is part of the answer (the findings the app holds
    /// may be old or not there yet, and the session answers in the order of the requests).
    pub(super) fn export_file(&mut self, doc: DocId) {
        let exporting = self.exports.starting.contains(&doc)
            || matches!(
                self.exports.lines.get(&doc),
                Some(crate::panels::output::model::ExportLine::Running { .. })
            );
        if exporting || self.busy_with_files() || self.files.checking.iter().any(|c| c.doc == doc) {
            return;
        }
        self.ask_checks(doc, 1);
    }

    /// The newest revision of `doc` that the app has heard of.
    pub(super) fn known_revision(&self, doc: DocId) -> u64 {
        self.connection
            .state()
            .store_of(doc)
            .map_or(0, crate::session::SliceStore::highest_revision)
    }

    /// Asks the session for the findings of `doc`; `asked` counts the asks of this export.
    fn ask_checks(&mut self, doc: DocId, asked: u8) {
        let known = self.known_revision(doc);
        self.files.checking.push(Check { doc, asked, known });
        let tx = self.files.tx.clone();
        self.connection.request(
            Request::GetSlice {
                doc,
                slice: Slice::Issues,
            },
            move |_, result| {
                let _ = tx.send(Done {
                    tag: Tag::Checks { doc },
                    result,
                });
            },
        );
    }

    /// The findings are in: the export starts unless they name errors; the files go next to the
    /// job file, a job without a file asks for the folder.
    fn export_checked(&mut self, ctx: &Context, doc: DocId, result: Result<Response, RpcError>) {
        let check = self.files.checking.iter().find(|c| c.doc == doc).copied();
        self.files.checking.retain(|c| c.doc != doc);
        let (asked, known_then) = check.map_or((1, 0), |c| (c.asked, c.known));
        let (revision, issues) = match result {
            Ok(Response::Slice {
                revision,
                data: SliceData::Issues { issues, .. },
            }) => (revision, issues),
            Ok(_) => return,
            Err(error) => {
                self.connection.state_mut().report(error);
                return;
            }
        };
        if self.busy_with_files() || self.connection.state().document(doc).is_none() {
            return;
        }
        // The job changed while the findings were on their way: they are of an older revision.
        // The session answers in the order of the requests, so the next answer has the change.
        let known = self.known_revision(doc);
        if known > known_then && revision < known {
            if asked < MAX_CHECKS {
                self.ask_checks(doc, asked + 1);
            } else {
                let text = self.texts.get("ui-file-export-changed");
                self.toasts.push(Kind::Info, text, None);
            }
            return;
        }
        self.export_with_findings(ctx, doc, &issues);
    }

    /// A job without a file and without a target folder: the folder is asked for.
    pub(super) fn ask_export_folder(&mut self, ctx: &Context, doc: DocId) {
        let ask = Ask {
            purpose: Purpose::Export(doc),
            kind: crate::shell::files::Kind::Folder,
            title: self.texts.get("ui-file-dialog-export-folder"),
            dir: self.start_dir(None),
            name: None,
        };
        self.ask_dialog(ctx, ask);
    }

    /// Asks the session which files of the export of `doc` exist in `dir`.
    pub(super) fn ask_export_job(&mut self, doc: DocId, dir: String) {
        let tx = self.files.tx.clone();
        self.connection.request(
            Request::GetSlice {
                doc,
                slice: Slice::Job,
            },
            move |_, result| {
                let _ = tx.send(Done {
                    tag: Tag::ExportJob { doc, dir },
                    result,
                });
            },
        );
    }

    /// Asks the session for the file list of `dir`, answered as [`Tag::OutputFiles`].
    pub(super) fn ask_output_files(&mut self, doc: DocId, dir: String, exports: bool) {
        let tx = self.files.tx.clone();
        let tag_dir = dir.clone();
        self.connection.request(
            Request::GetSlice {
                doc,
                slice: Slice::OutputFiles { dir: Some(dir) },
            },
            move |_, result| {
                let _ = tx.send(Done {
                    tag: Tag::OutputFiles {
                        doc,
                        dir: tag_dir,
                        exports,
                    },
                    result,
                });
            },
        );
    }

    /// `start_task export` with the job's own settings (they carry its profile and what was
    /// changed since), into `dir`. An export of `doc` that runs already is left alone.
    pub(super) fn start_export(
        &mut self,
        doc: DocId,
        dir: String,
        on_conflict: Option<spork_model::output::FileConflict>,
    ) {
        let running = self
            .connection
            .state()
            .tasks
            .ordered()
            .into_iter()
            .any(|t| t.is_running() && t.doc == Some(doc) && t.kind == "export");
        // One export per document: also while its start is on the way.
        if running || self.exports.starting.contains(&doc) {
            return;
        }
        self.exports.starting.insert(doc);
        let tx = self.files.tx.clone();
        self.connection.start_task_seen(
            doc,
            TaskSpec::Export {
                doc,
                profile: None,
                dir: Some(dir),
                on_conflict,
            },
            move |started| {
                let done = match started {
                    Some((task, revision)) => Done {
                        tag: Tag::ExportStarted {
                            doc,
                            task,
                            revision,
                        },
                        result: Ok(Response::TaskStarted { task }),
                    },
                    None => Done {
                        tag: Tag::ExportRefused { doc },
                        result: Ok(Response::Closed),
                    },
                };
                let _ = tx.send(done);
            },
        );
    }

    /// The bar "changed on disk": overwriting is asked about first.
    pub(super) fn ask_overwrite(&mut self, doc: DocId) {
        if self.busy_with_files() {
            return;
        }
        let name = self.document_name(doc);
        self.open_prompt(Prompt::Overwrite { doc, name });
    }

    // --- answers --------------------------------------------------------------------------

    fn on_picked(&mut self, ctx: &Context, answer: Answered) {
        match (answer.purpose, answer.path) {
            (Purpose::ImportKeymap, Some(path)) => self.import_keymap(&path),
            (Purpose::SaveDiagnostics, Some(path)) => self.picked_diagnostics(&path),
            (Purpose::SaveBackup, Some(path)) => self.picked_save_backup(&path),
            (Purpose::OpenBackup, Some(path)) => self.picked_restore(&path),
            (Purpose::TeamFolder, Some(folder)) => self.add_team_folder(&folder),
            (Purpose::TestFile, Some(path)) => self.test_rule_file(ctx, path),
            (Purpose::RuleDir(dir), Some(path)) => {
                if let Some(rules) = self.automation.link.rules_mut() {
                    rules.set_dir(dir, path, std::time::Instant::now());
                }
            }
            (Purpose::CliInput, Some(path)) => {
                let cli = &mut self.automation.link.cli;
                cli.inputs.retain(|i| !i.trim().is_empty());
                cli.inputs.push(path.display().to_string());
            }
            (Purpose::CliOutput, Some(path)) => {
                self.automation.link.cli.output = path.display().to_string();
            }
            (Purpose::Open, Some(path)) => {
                self.open_path(&path.to_string_lossy(), false, false, false);
            }
            (Purpose::SaveAs(doc), Some(path)) => {
                // The dialog asked about overwriting the file it was given; with `.spork` added
                // another file may be meant. Then the dialog is asked again with that name.
                let named = with_extension(&path, "spork");
                if named != path && named.exists() {
                    self.ask_save_as_again(ctx, doc, &named);
                } else {
                    self.send_save_as(doc, &path);
                }
            }
            (Purpose::Pack(doc), Some(path)) => self.picked_pack(ctx, doc, &path),
            (Purpose::UnpackTo, folder) => self.picked_unpack_folder(folder),
            (Purpose::RegistrationSheet(doc, layout), Some(path)) => {
                // The document may have been closed while the dialog was open.
                if self.tab_order.contains(&doc) {
                    self.export_registration_sheet(ctx, doc, layout, &path);
                }
            }
            (Purpose::Export(doc), Some(dir)) => {
                // The document may have been closed while the dialog was open.
                if self.tab_order.contains(&doc) {
                    self.export_to(doc, dir.to_string_lossy().into_owned());
                }
            }
            (Purpose::AddSources(doc), Some(path)) => {
                let files = vec![path.to_string_lossy().into_owned()];
                match doc {
                    Some(doc) if self.tab_order.contains(&doc) => {
                        self.connection.start_task(TaskSpec::AddSources {
                            doc,
                            files,
                            part: None,
                            at: None,
                            after: None,
                            passwords: std::collections::BTreeMap::new(),
                            remember: spork_session::Remember::Session,
                        });
                    }
                    // The document was closed while the dialog was open: nothing to add to.
                    Some(_) => {}
                    None => self.new_document(files),
                }
            }
            (Purpose::AddSelected(doc), Some(path)) => {
                if self.tab_order.contains(&doc) {
                    let files = vec![path.to_string_lossy().into_owned()];
                    self.add_selected_sources(doc, files);
                }
            }
            (Purpose::ReplaceSource(doc, source), Some(path)) => {
                if self.tab_order.contains(&doc) {
                    let file = path.to_string_lossy().into_owned();
                    self.replace_source_with(doc, source, file);
                }
            }
            (Purpose::SearchSources(doc), Some(dir)) => {
                if self.tab_order.contains(&doc) {
                    self.search_in(doc, dir.to_string_lossy().into_owned());
                }
            }
            (Purpose::Proof(doc, proof), Some(path)) => {
                if self.tab_order.contains(&doc) {
                    self.export_proof_to(doc, proof, &path);
                }
            }
            (Purpose::ExportData(doc, format), Some(path)) => {
                if self.tab_order.contains(&doc) {
                    self.export_data_to(doc, format, &path);
                }
            }
            (Purpose::JobSchema, Some(path)) => self.write_job_schema(&path),
            (Purpose::AddSelected(_), None) => self.files.add_pick = None,
            (
                Purpose::ReplaceSource(..)
                | Purpose::SearchSources(_)
                | Purpose::Proof(..)
                | Purpose::ExportData(..)
                | Purpose::JobSchema,
                None,
            ) => {}
            (Purpose::MarkFile { doc, layout, art }, Some(path)) => {
                // The document may have been closed while the dialog was open.
                if self.tab_order.contains(&doc) {
                    let def = spork_session::defaults::file_mark(art, &path.to_string_lossy());
                    let requests = crate::panels::marks::model::add(doc, layout, vec![def]);
                    self.send_requests(requests);
                }
            }
            (Purpose::MarkPath { doc }, Some(path)) => {
                let pick = self.files.mark_path.take();
                // The document may have been closed while the dialog was open.
                if let Some(pick) = pick.filter(|pick| pick.doc == doc)
                    && self.tab_order.contains(&doc)
                {
                    self.send_requests(pick.requests(&path.to_string_lossy()));
                }
            }
            (Purpose::MarkPath { .. }, None) => self.files.mark_path = None,
            (
                Purpose::RegistrationSheet(..)
                | Purpose::TeamFolder
                | Purpose::TestFile
                | Purpose::RuleDir(_)
                | Purpose::CliInput
                | Purpose::CliOutput,
                None,
            ) => {}
            (Purpose::OpenAfterExport, Some(path)) => {
                let mut settings = self.connection.state().settings.clone();
                settings.open_after_export = Some(path.to_string_lossy().into_owned());
                self.connection.send(Request::SetSettings {
                    settings: Box::new(settings),
                });
            }
            (Purpose::OutputDir(doc), Some(dir)) => {
                if self.tab_order.contains(&doc) {
                    self.view_states
                        .set_output_dir(doc, Some(dir.to_string_lossy().into_owned()));
                }
            }
            (Purpose::DataFile { doc }, Some(path)) => {
                // The document may have been closed while the dialog was open.
                if self.tab_order.contains(&doc) {
                    self.set_data(
                        doc,
                        crate::panels::variable_data::model::set_job(
                            doc,
                            "/data",
                            crate::panels::variable_data::model::source_value(
                                &path.to_string_lossy(),
                            ),
                        ),
                    );
                }
            }
            // A cancelled dialog ends what asked for it.
            (Purpose::SaveAs(_), None) => self.abort_flow(),
            (
                Purpose::Open
                | Purpose::Export(_)
                | Purpose::AddSources(_)
                | Purpose::MarkFile { .. }
                | Purpose::DataFile { .. }
                | Purpose::Pack(_)
                | Purpose::OutputDir(_)
                | Purpose::OpenAfterExport
                | Purpose::ImportKeymap
                | Purpose::SaveDiagnostics
                | Purpose::SaveBackup
                | Purpose::OpenBackup,
                None,
            ) => {}
        }
    }

    fn on_done(&mut self, ctx: &Context, done: Done) {
        match (done.tag, done.result) {
            (
                Tag::Open {
                    path,
                    read_only,
                    take_over,
                    recent,
                    unpacking,
                },
                Err(error),
            ) => {
                // The folder next to a package cannot be written: ask for another one.
                if error.code == "io" && !unpacking && self.ask_unpack_folder(ctx, &path) {
                    return;
                }
                if error.code == "locked" && !read_only && !take_over {
                    self.show_locked(path, error.holder);
                } else if error.code == "load-failed" {
                    self.show_failed(path, error.message);
                } else {
                    if recent && error.code == "io" {
                        self.forget_recent(&path);
                    }
                    self.failed_command(&error, Some(&path));
                }
            }
            (
                Tag::Open { path, .. },
                Ok(Response::Opened {
                    doc,
                    migrated_from,
                    issues,
                    pack,
                    ..
                }),
            ) => {
                // A package is opened once; the list keeps the job that came out of it.
                let job = pack.as_ref().map(|p| Path::new(&p.dir).join("job.spork"));
                match &job {
                    Some(job) => self.remember_recent(&job.to_string_lossy()),
                    None => self.remember_recent(&path),
                }
                // A fresh copy of an example was never analysed on this computer.
                if self.is_example(&path) {
                    self.connection.start_task(TaskSpec::AnalyzeSources { doc });
                }
                if let Some(pack) = pack {
                    self.unpacked(doc, pack);
                }
                if let Some(holder) = self.close_pages_of(&path) {
                    self.links.holders.insert(doc, holder);
                }
                // The structural check does not keep the job from opening; its findings are
                // told until the checks panel shows them.
                if !issues.is_empty() {
                    let text = self.texts.fmt(
                        "ui-file-open-issues",
                        &[
                            ("name", &file_name(&path)),
                            ("count", &issues.len().to_string()),
                        ],
                    );
                    self.toasts.push(Kind::Warning, text, None);
                }
                if let Some(version) = migrated_from {
                    self.links.migrated.insert(doc, version);
                }
            }
            (Tag::Save { doc, forced }, Err(error)) => {
                if error.code == "changed-on-disk" && !forced {
                    if self.files.flow.is_some() {
                        // In the middle of saving jobs before they go, the question stays in
                        // the way; on its own the document gets a bar.
                        let name = self.document_name(doc);
                        self.open_prompt(Prompt::Changed { doc, name });
                    } else {
                        self.links.on_disk.insert(doc);
                    }
                } else {
                    self.abort_flow();
                    let path = self
                        .connection
                        .state()
                        .document(doc)
                        .and_then(|d| d.path.clone());
                    self.failed_command(&error, path.as_deref());
                }
            }
            (Tag::Save { doc, .. }, Ok(response)) => {
                self.links.on_disk.remove(&doc);
                self.warn_about_presets(&response);
                self.capture_thumbnail(doc, false, None);
                self.saved(ctx, doc);
            }
            (Tag::SaveAs { doc, path }, Ok(response)) => {
                self.links.on_disk.remove(&doc);
                self.links.holders.remove(&doc);
                self.warn_about_presets(&response);
                self.remember_recent(&path);
                self.capture_thumbnail(doc, false, Some(&path));
                self.saved(ctx, doc);
            }
            (Tag::SaveAs { path, .. }, Err(error)) => {
                self.abort_flow();
                self.failed_command(&error, Some(&path));
            }
            (Tag::Close { doc }, result) => self.on_closed(ctx, doc, result),
            (Tag::Checks { doc }, result) => self.export_checked(ctx, doc, result),
            (Tag::ExportJob { doc, dir }, result) => self.export_job_known(doc, dir, result),
            (Tag::OutputFiles { doc, dir, exports }, result) => {
                self.export_files_known(doc, dir, exports, result);
            }
            (
                Tag::ExportStarted {
                    doc,
                    task,
                    revision,
                },
                _,
            ) => self.export_started(doc, task, revision),
            (Tag::ExportRefused { doc }, _) => {
                self.exports.starting.remove(&doc);
            }
            (Tag::Open { .. }, Ok(_)) => {}
        }
    }

    /// The answer to a close. A job that still has changes is asked about again; for a job of a
    /// chain that happens once the chain has stopped there. A close of a chain that fails for
    /// another reason ends the chain: the jobs that were not closed yet stay open, and so does
    /// the program. A job the session does not have any more is as good as closed.
    fn on_closed(&mut self, ctx: &Context, doc: DocId, result: Result<Response, RpcError>) {
        let in_chain = self
            .files
            .flow
            .as_ref()
            .is_some_and(|flow| flow.closing == Some(doc));
        let code = result.as_ref().err().map(|e| e.code.clone());
        let refused = code.as_deref() == Some("unsaved");
        let gone = code.as_deref() == Some("no-such-document");
        if let Err(error) = result
            && !refused
            && !(in_chain && gone)
        {
            self.connection.state_mut().report(error);
        }
        if in_chain {
            if code.is_some() && !refused && !gone {
                self.abort_flow();
                return;
            }
            if let Some(flow) = self.files.flow.as_mut() {
                flow.closing = None;
                flow.waiting = false;
                if refused {
                    flow.refused.push(doc);
                    // The jobs after this one stay as they are until the question is answered.
                    flow.close.clear();
                }
            }
            self.advance(ctx);
        } else if refused {
            // The session knows the job has changes, whatever the list of jobs says yet.
            let item = self
                .connection
                .state()
                .documents
                .iter()
                .find(|d| d.doc == doc)
                .map(|d| Unsaved {
                    doc: d.doc,
                    name: d.name.clone(),
                    save: true,
                });
            if let Some(item) = item {
                self.open_prompt(Prompt::Unsaved {
                    items: vec![item],
                    then: After::Close,
                });
            }
        }
    }

    /// A document of the chain is saved: the next one follows.
    fn saved(&mut self, ctx: &Context, doc: DocId) {
        if let Some(flow) = self.files.flow.as_mut()
            && flow.save.front() == Some(&doc)
        {
            flow.save.pop_front();
            flow.waiting = false;
            self.advance(ctx);
        }
    }

    /// The presets the file could not hold are told once, with the check that names them.
    fn warn_about_presets(&mut self, response: &Response) {
        let Response::Saved { issues, .. } = response else {
            return;
        };
        if issues.is_empty() {
            return;
        }
        let count = issues.len().to_string();
        let text = self.texts.fmt("ui-file-save-issues", &[("count", &count)]);
        self.toasts.push(Kind::Warning, text, None);
    }

    fn on_reply(&mut self, ctx: &Context, prompt: Prompt, reply: Reply) {
        match (prompt, reply) {
            (Prompt::Unsaved { items, then }, Reply::Save) => {
                let save = items.iter().filter(|i| i.save).map(|i| i.doc).collect();
                let close = self.close_list(then, &items, false);
                self.start_flow(ctx, then, save, close);
            }
            (Prompt::Unsaved { items, then }, Reply::Discard) => {
                let close = self.close_list(then, &items, true);
                self.start_flow(ctx, then, Vec::new(), close);
            }
            (Prompt::DiscardRecovery { entries, .. }, Reply::Discard) => {
                self.discard_recovery(entries);
            }
            (Prompt::TakeOver { path, .. }, Reply::TakeOver) => {
                self.open_path(&path, false, true, false);
            }
            (Prompt::Conflict { doc, dir, .. }, Reply::Overwrite) => {
                if let Some(dir) = dir.filter(|_| self.tab_order.contains(&doc)) {
                    self.start_export(doc, dir, Some(spork_model::output::FileConflict::Overwrite));
                }
            }
            (Prompt::Conflict { doc, dir, .. }, Reply::Number) => {
                if let Some(dir) = dir.filter(|_| self.tab_order.contains(&doc)) {
                    self.start_export(doc, dir, Some(spork_model::output::FileConflict::Number));
                }
            }
            (Prompt::Changed { doc, .. } | Prompt::Overwrite { doc, .. }, Reply::Overwrite) => {
                self.send_save(doc, true);
            }
            (Prompt::Changed { doc, .. }, Reply::SaveAs) => self.save_file_as_in_flow(ctx, doc),
            (Prompt::ResetExample { name, .. }, Reply::Overwrite) => self.reset_example(name),
            (Prompt::ResetExample { name, .. }, Reply::Open) => self.open_old_example(name),
            (Prompt::ResetExample { .. }, _) => {}
            (Prompt::UnsavedRules, Reply::Discard) => {
                self.automation.link.discard_rules(ctx);
                self.quit_jobs(ctx);
            }
            (Prompt::UnsavedRules, _) => {}
            (Prompt::RestoreFiles { .. }, reply) => self.answered_restore_files(ctx, reply),
            (Prompt::ReplaceAssets { .. }, reply) => self.answered_replace_assets(reply),
            (Prompt::PresetTaken { id }, reply) => self.preset_taken(&id, reply),
            (Prompt::ImportTemplate { path, .. }, Reply::Import) => self.import_template(&path),
            (Prompt::ImportTemplate { .. }, _) => {}
            (Prompt::ReplacePreset { id }, reply) => self.replace_preset(&id, reply),
            // Everything else ends the question: nothing is thrown away.
            (_, _) => self.abort_flow(),
        }
    }

    /// The documents a closed question lets go, and whether their changes are given up: those
    /// of the question, or every document when the program is left. Changes are given up only
    /// for a job the user chose not to save (all of them with "don't save"); a job that was
    /// saved or had nothing to save is closed as it is.
    fn close_list(&self, then: After, items: &[Unsaved], discard_all: bool) -> Vec<(DocId, bool)> {
        let mut list: Vec<(DocId, bool)> = items
            .iter()
            .map(|item| (item.doc, discard_all || !item.save))
            .collect();
        if then == After::Quit {
            for d in &self.connection.state().documents {
                if !list.iter().any(|(doc, _)| *doc == d.doc) {
                    list.push((d.doc, false));
                }
            }
        }
        list
    }

    // --- recent files ---------------------------------------------------------------------

    fn remember_recent(&mut self, path: &str) {
        let path = canonical(path);
        let mut settings = self.connection.state().settings.clone();
        settings.recent_files.retain(|p| *p != path);
        settings.recent_files.insert(0, path);
        settings.recent_files.truncate(RECENT_FILES);
        self.send_recent(settings);
    }

    /// Sends the settings with the new list and takes the list over at once, so that a second
    /// change in the same frame builds on it and not on the settings from before.
    fn send_recent(&mut self, settings: Settings) {
        self.connection.state_mut().settings.recent_files = settings.recent_files.clone();
        self.connection.send(Request::SetSettings {
            settings: Box::new(settings),
        });
    }

    fn forget_recent(&mut self, path: &str) {
        let mut settings = self.connection.state().settings.clone();
        let before = settings.recent_files.len();
        settings.recent_files.retain(|p| p != path);
        if settings.recent_files.len() != before {
            self.send_recent(settings);
        }
    }
}
