// SPDX-License-Identifier: GPL-3.0-or-later

//! The files the command line and further instances name (`docs/specs/ui/files.md` 13, 13.1):
//! one queue, worked off once the window is there, the way files dropped on the window go.

use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};

use egui::{Context, ViewportCommand, ViewportId};
use spork_session::{LibraryLayer, Request, Response, RpcError};

use super::Shell;
use crate::canvas::drops::FileKind;
use crate::commands::dispatch::Effect;
use crate::instance::Wish;
use crate::panels::PanelId;
use crate::shell::files::Prompt;
use crate::shell::toasts::Kind;
use crate::workspaces;

/// A template file larger than this is not read.
const MAX_TEMPLATE: u64 = 16 * 1024 * 1024;

/// A step of taking a template file into the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Whether any layer of the library has the id already.
    Looked,
    /// The import into the user layer.
    Imported,
}

/// How a step of taking a template file into the library went, with the file.
type Imported = (String, Step, Result<Response, RpcError>);

/// What is waiting to be opened.
#[derive(Debug)]
pub(super) struct Opening {
    /// One entry per command line or message: the files that came together.
    queue: VecDeque<Vec<String>>,
    /// The messages of further instances.
    messages: Option<Receiver<Wish>>,
    /// A workspace to show once the window is there.
    workspace: Option<String>,
    /// The answers of the imports of templates.
    tx: Sender<Imported>,
    rx: Receiver<Imported>,
}

impl Default for Opening {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            queue: VecDeque::new(),
            messages: None,
            workspace: None,
            tx,
            rx,
        }
    }
}

impl Opening {
    pub(super) fn listen(&mut self, messages: Receiver<Wish>) {
        self.messages = Some(messages);
    }
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(
        || path.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn is_template(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("spork-template"))
}

/// The id a template file gives its template.
fn template_id(path: &str) -> Option<spork_model::AssetId> {
    let file = std::fs::File::open(path).ok()?;
    let mut text = String::new();
    file.take(MAX_TEMPLATE).read_to_string(&mut text).ok()?;
    spork_model::load_template(&text)
        .ok()
        .map(|loaded| loaded.doc.id)
}

impl Shell {
    /// Opens `paths` once the window is there.
    pub fn open_files(&mut self, paths: Vec<String>) {
        if !paths.is_empty() {
            self.opening.queue.push_back(paths);
        }
    }

    /// Shows workspace `id`, one that needs no job, once the window is there (the command line
    /// or the notification area of the hotfolder service asks for it).
    pub fn show_workspace(&mut self, id: String) {
        if workspaces::without_doc(&id) {
            self.opening.workspace = Some(id);
        }
    }

    /// Takes the messages of further instances from `messages`.
    #[must_use]
    pub fn with_instance(mut self, messages: Receiver<Wish>) -> Self {
        self.opening.listen(messages);
        self
    }

    /// Takes in what further instances sent and opens what is waiting. While a question or a
    /// dialog is open, the files wait.
    pub(super) fn follow_opening(&mut self, ctx: &Context) {
        while let Some(wish) = self
            .opening
            .messages
            .as_ref()
            .and_then(|messages| messages.try_recv().ok())
        {
            self.open_files(wish.files);
            if let Some(id) = wish.workspace {
                self.show_workspace(id);
            }
            for command in [ViewportCommand::Minimized(false), ViewportCommand::Focus] {
                ctx.send_viewport_cmd_to(ViewportId::ROOT, command);
            }
        }
        if let Some(id) = self.opening.workspace.take() {
            if id == workspaces::AUTOMATION {
                self.show_automation(ctx, PanelId::Hotfolders);
            } else {
                self.effect(ctx, Effect::Workspace(id));
            }
        }
        while let Ok((path, step, result)) = self.opening.rx.try_recv() {
            match step {
                Step::Looked => self.template_looked(ctx, &path, result),
                Step::Imported => self.template_imported(ctx, &path, result),
            }
        }
        // One batch at a time: what a batch asks or opens is answered before the next one.
        while !self.busy_with_files() && self.question.is_none() {
            let Some(batch) = self.opening.queue.pop_front() else {
                return;
            };
            self.open_batch(ctx, batch);
        }
    }

    /// Opens files that came together.
    fn open_batch(&mut self, ctx: &Context, batch: Vec<String>) {
        let mut sources = Vec::new();
        for path in batch {
            match FileKind::of(&path) {
                FileKind::Source => sources.push(path),
                // Not `open_job`, which would drop the job when a file before it asks something.
                FileKind::Document => self.open_path(&path, false, false, true),
                FileKind::Other if is_template(&path) => self.open_template(ctx, path),
                FileKind::Other => {
                    let text = self
                        .texts
                        .fmt("ui-open-unsupported", &[("name", &file_name(&path))]);
                    self.toasts.push(Kind::Warning, text, None);
                }
            }
        }
        // PDFs and images that came together are one new document with its quick start.
        if !sources.is_empty() {
            self.new_document(sources);
        }
    }

    /// The gallery with the template of the file, and the question whether to take the file
    /// into the library.
    fn open_template(&mut self, ctx: &Context, path: String) {
        let name = file_name(&path);
        let Some(id) = template_id(&path) else {
            let text = self.texts.fmt("ui-template-unreadable", &[("name", &name)]);
            self.toasts.push(Kind::Error, text, None);
            return;
        };
        crate::panels::library::show_template(ctx, &id);
        self.show_panel(ctx, PanelId::Library);
        self.open_prompt(Prompt::ImportTemplate { path, name });
    }

    /// The answer "add" to that question. A template of that id in any layer of the library
    /// stays and is shown: the import only checks the user layer, and a copy there would hide
    /// a built-in or team template.
    pub(super) fn import_template(&mut self, path: &str) {
        if template_id(path).is_none() {
            let text = self
                .texts
                .fmt("ui-template-unreadable", &[("name", &file_name(path))]);
            self.toasts.push(Kind::Error, text, None);
            return;
        }
        let tx = self.opening.tx.clone();
        let file = path.to_owned();
        self.connection
            .request(Request::ListTemplates, move |_, result| {
                let _ = tx.send((file, Step::Looked, result));
            });
    }

    fn template_looked(&mut self, ctx: &Context, path: &str, result: Result<Response, RpcError>) {
        let Some(id) = template_id(path) else {
            return;
        };
        match result {
            // The list holds the templates of every layer of the library.
            Ok(Response::Templates { items }) if items.iter().any(|t| t.id == id) => {
                crate::panels::library::show_template(ctx, &id);
                let text = self.texts.get("ui-template-taken");
                self.toasts.push(Kind::Info, text, None);
            }
            Ok(_) => self.add_template(path),
            Err(error) => self.failed_command(&error, Some(path)),
        }
    }

    fn add_template(&mut self, path: &str) {
        let tx = self.opening.tx.clone();
        let file = path.to_owned();
        self.connection.request(
            Request::ImportAsset {
                file: path.to_owned(),
                layer: LibraryLayer::User,
                id: None,
                replace: false,
            },
            move |_, result| {
                let _ = tx.send((file, Step::Imported, result));
            },
        );
    }

    fn template_imported(&mut self, ctx: &Context, path: &str, result: Result<Response, RpcError>) {
        match result {
            // The list of templates is asked anew; the gallery, which dropped the choice of a
            // template the library did not have, gets it again.
            Ok(_) => {
                self.connection.state_mut().forget_library();
                if let Some(id) = template_id(path) {
                    crate::panels::library::show_template(ctx, &id);
                }
            }
            Err(error) if error.code == "name-taken" => {
                let text = self.texts.get("ui-template-taken");
                self.toasts.push(Kind::Info, text, None);
            }
            Err(error) => self.failed_command(&error, Some(path)),
        }
    }
}
