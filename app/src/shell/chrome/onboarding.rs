// SPDX-License-Identifier: GPL-3.0-or-later

//! Onboarding and help in the shell (`docs/specs/ui/files.md` 2.3, 7 and 8): the page of the
//! first start, the tour, the example jobs, the thumbnails of the recent files and `F1`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::SystemTime;

use egui::Context;
use spork_model::analysis::SourceMeta;
use spork_model::{ImposedSheet, Job, SourceId};
use spork_session::{DocId, Request, Response, RpcError, Settings, Slice, SliceData};

use super::{KEYMAP_FILE, Shell};
use crate::commands::keymap::{Keymap, Preset};
use crate::help::{self, Opener, SystemOpener, Target};
use crate::panels::PanelId;
use crate::shell::examples;
use crate::shell::files::{Ask, Kind as Dialog, Prompt, Purpose};
use crate::shell::recent;
use crate::shell::resources::Resources;
use crate::shell::toasts::Kind;
use crate::shell::tour::Tour;

/// What the first start, the examples and the tour ask for.
#[derive(Clone, Debug, PartialEq)]
pub enum Onboarding {
    /// The choices of the first start page.
    Choose(Box<Settings>),
    /// The first start is over.
    Done,
    /// Start the tour.
    Tour,
    /// Open a copy of an example job.
    Example(&'static str),
    /// Choose a keymap file.
    ImportKeymap,
}

/// The thumbnail of one job while the session answers.
#[derive(Debug)]
struct Capture {
    ticket: u64,
    doc: DocId,
    path: String,
    /// The document is closed once the thumbnail is drawn.
    close: bool,
    waiting: usize,
    job: Option<Box<Job>>,
    sheet: Option<Box<ImposedSheet>>,
    metas: HashMap<SourceId, SourceMeta>,
}

type Answer = (u64, Option<SourceId>, Result<Response, RpcError>);

/// The state of onboarding and help in the shell.
pub(super) struct State {
    pub(super) resources: Resources,
    pub(super) opener: Box<dyn Opener>,
    /// The page of the first start replaces the start workspace.
    pub(super) first_run: bool,
    pub(super) tour: Option<Tour>,
    /// The list of recent files whose thumbnails are kept.
    recent: Vec<String>,
    pruned: bool,
    captures: Vec<Capture>,
    next_ticket: u64,
    tx: Sender<Answer>,
    rx: Receiver<Answer>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("onboarding::State")
            .field("first_run", &self.first_run)
            .field("tour", &self.tour)
            .finish_non_exhaustive()
    }
}

impl State {
    pub(super) fn new(os: crate::commands::keymap::Os) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            resources: Resources::default(),
            opener: Box::new(SystemOpener(os)),
            first_run: false,
            tour: None,
            recent: Vec::new(),
            pruned: false,
            captures: Vec::new(),
            next_ticket: 0,
            tx,
            rx,
        }
    }
}

impl Shell {
    /// Where the manual and the example jobs are installed.
    #[must_use]
    pub fn with_resources(mut self, resources: Resources) -> Self {
        self.onboarding.resources = resources;
        self
    }

    /// Puts the browser in place of the one of the system (the tests do).
    #[must_use]
    pub fn with_opener(mut self, opener: Box<dyn Opener>) -> Self {
        self.onboarding.opener = opener;
        self
    }

    /// Shows the page of the first start while the settings say there was none.
    #[must_use]
    pub fn with_first_run(mut self) -> Self {
        self.onboarding.first_run = true;
        self
    }

    /// The step of the running tour, from 0.
    #[must_use]
    pub fn tour_step(&self) -> Option<usize> {
        self.onboarding.tour.map(|t| t.step)
    }

    /// Whether the page of the first start is what the start workspace shows.
    pub(super) fn shows_first_run(&self) -> bool {
        let state = self.connection.state();
        self.onboarding.first_run && state.settings_generation > 0 && !state.settings.first_run_done
    }

    /// Sends the settings and takes them over at once.
    fn choose(&mut self, settings: Settings) {
        self.connection.state_mut().settings = settings.clone();
        self.connection.send(Request::SetSettings {
            settings: Box::new(settings),
        });
        self.follow_language();
    }

    fn first_run_over(&mut self) {
        if !self.connection.state().settings.first_run_done {
            let mut settings = self.connection.state().settings.clone();
            settings.first_run_done = true;
            self.choose(settings);
        }
    }

    pub(super) fn onboarding_op(&mut self, ctx: &Context, op: Onboarding) {
        match op {
            Onboarding::Choose(settings) => self.choose(*settings),
            Onboarding::Done => self.first_run_over(),
            Onboarding::Tour => self.start_tour(ctx),
            Onboarding::Example(name) => self.open_example(name, true),
            Onboarding::ImportKeymap => {
                let ask = Ask {
                    purpose: Purpose::ImportKeymap,
                    kind: Dialog::KeymapFile,
                    title: self.texts.get("ui-first-run-keymap-import"),
                    dir: None,
                    name: None,
                };
                self.ask_dialog(ctx, ask);
            }
        }
    }

    /// Takes the keymap of the file at `path`.
    pub(super) fn import_keymap(&mut self, path: &Path) {
        let read = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|text| Keymap::from_file(&text, self.os));
        let (keymap, _) = match read {
            Ok(read) => read,
            Err(error) => {
                let text = self
                    .texts
                    .fmt("settings-shortcut-import-failed", &[("error", &error)]);
                self.toasts.push(Kind::Error, text, None);
                return;
            }
        };
        let base = keymap.base();
        let plain = keymap == Keymap::preset(base, self.os);
        let mut settings = self.connection.state().settings.clone();
        settings.keymap = match (plain, base) {
            (true, Preset::Standard) => spork_session::Keymap::Standard,
            (true, Preset::NoSingleKeys) => spork_session::Keymap::NoSingleKeys,
            (false, _) => spork_session::Keymap::File(KEYMAP_FILE.to_owned()),
        };
        self.set_keymap(keymap, !plain);
        self.choose(settings);
    }

    pub(super) fn start_tour(&mut self, ctx: &Context) {
        self.first_run_over();
        self.onboarding.tour = Some(Tour::default());
        if self.active.is_none() {
            // The example as it is: the tour changes nothing and asks nothing.
            self.open_example(examples::TOUR, false);
        }
        ctx.request_repaint();
    }

    /// Copies the example `name` to the data folder and opens it. With `ask`, a copy that is
    /// there is only replaced after a question.
    pub(super) fn open_example(&mut self, name: &'static str, ask: bool) {
        let installed = self
            .onboarding
            .resources
            .examples()
            .filter(|dir| examples::installed(dir, name));
        let (Some(_), Some(data)) = (installed, self.data_dir.clone()) else {
            let text = self.texts.get("ui-examples-missing");
            self.toasts.push(Kind::Warning, text, None);
            return;
        };
        let job = examples::copy_dir(&data, name).join(examples::JOB);
        if !job.is_file() {
            self.reset_example(name);
            return;
        }
        let path = job.to_string_lossy().into_owned();
        let wanted = super::files::canonical(&path);
        let open = self.connection.state().documents.iter().any(|d| {
            d.path
                .as_deref()
                .is_some_and(|p| super::files::canonical(p) == wanted)
        });
        if !ask || open {
            self.open_path(&path, false, false, true);
            return;
        }
        let title = self.texts.get(&format!("ui-example-{name}"));
        self.open_prompt(Prompt::ResetExample { name, title });
    }

    /// Writes a fresh copy of the example and opens it.
    pub(super) fn reset_example(&mut self, name: &str) {
        let (Some(from), Some(data)) =
            (self.onboarding.resources.examples(), self.data_dir.clone())
        else {
            return;
        };
        match examples::copy(&from, &data, name) {
            Ok(dir) => {
                let job = dir.join(examples::JOB).to_string_lossy().into_owned();
                self.open_path(&job, false, false, true);
            }
            Err(error) if error.kind() == std::io::ErrorKind::ResourceBusy => {
                let text = self.texts.get("ui-examples-open-elsewhere");
                self.toasts.push(Kind::Warning, text, None);
            }
            Err(error) => {
                tracing::warn!("example {name}: {error}");
                let text = self
                    .texts
                    .fmt("ui-examples-copy-failed", &[("error", &error.to_string())]);
                self.toasts.push(Kind::Error, text, None);
            }
        }
    }

    /// Opens the copy of the example as it is.
    pub(super) fn open_old_example(&mut self, name: &str) {
        if let Some(data) = &self.data_dir {
            let job = examples::copy_dir(data, name).join(examples::JOB);
            let path = job.to_string_lossy().into_owned();
            self.open_path(&path, false, false, true);
        }
    }

    /// Whether the job at `path` is the copy of an example.
    pub(super) fn is_example(&self, path: &str) -> bool {
        self.data_dir.as_deref().is_some_and(|data| {
            let copies = super::files::canonical(&data.join("examples").to_string_lossy());
            Path::new(&super::files::canonical(path)).starts_with(copies)
        })
    }

    /// The page of the manual for `target` in the browser (`F1`).
    pub(super) fn help(&mut self, target: &Target) {
        let lang = self.texts.lang();
        let page = self
            .onboarding
            .resources
            .help()
            .and_then(|dir| help::resolve(&dir, lang, target));
        let Some((path, anchor)) = page else {
            let text = self.texts.get("ui-help-missing");
            self.toasts.push(Kind::Warning, text, None);
            return;
        };
        let url = help::file_url(&path, anchor.as_deref());
        if let Err(error) = self.onboarding.opener.open(&url) {
            tracing::warn!("help: {error}");
            let text = self
                .texts
                .fmt("ui-open-failed", &[("path", &path.display().to_string())]);
            self.toasts.push(Kind::Error, text, None);
        }
    }

    pub(super) fn help_panel(&mut self, panel: PanelId) {
        self.help(&Target {
            panel: Some(panel.as_str().to_owned()),
            item: None,
        });
    }

    /// The thumbnails follow the list of recent files: a file that left it takes its thumbnail
    /// with it, an emptied list all of them; old ones go at the start (`cache_max_age_days`).
    pub(super) fn follow_thumbnails(&mut self) {
        let Some(cache) = self.cache.clone() else {
            return;
        };
        let state = self.connection.state();
        if state.settings_generation == 0 {
            return;
        }
        let settings = &state.settings;
        if !self.onboarding.pruned {
            self.onboarding.pruned = true;
            recent::prune(&cache, settings.cache_max_age_days, SystemTime::now());
        }
        if self.onboarding.recent != settings.recent_files {
            let before =
                std::mem::replace(&mut self.onboarding.recent, settings.recent_files.clone());
            if self.onboarding.recent.is_empty() && !before.is_empty() {
                recent::clear(&cache);
            } else {
                for gone in before
                    .iter()
                    .filter(|p| !self.onboarding.recent.contains(p))
                {
                    recent::remove(&cache, gone);
                }
            }
        }
    }

    fn ask_slice(&mut self, ticket: u64, doc: DocId, slice: Slice, source: Option<SourceId>) {
        let tx = self.onboarding.tx.clone();
        self.connection
            .request(Request::GetSlice { doc, slice }, move |_, result| {
                let _ = tx.send((ticket, source, result));
            });
    }

    /// Starts the thumbnail of `doc`, which is saved in a file. With `close` the document is
    /// closed afterwards. `false` when there is nothing to draw: the caller goes on itself.
    ///
    /// `saved_to` is the file a save just wrote: the list of documents learns the new path of a
    /// first save or a save under another name only later.
    pub(super) fn capture_thumbnail(
        &mut self,
        doc: DocId,
        close: bool,
        saved_to: Option<&str>,
    ) -> bool {
        if self.cache.is_none() {
            return false;
        }
        let Some(path) = saved_to.map(str::to_owned).or_else(|| {
            self.connection
                .state()
                .document(doc)
                .and_then(|d| d.path.clone())
        }) else {
            return false;
        };
        let ticket = self.onboarding.next_ticket;
        self.onboarding.next_ticket += 1;
        self.onboarding.captures.push(Capture {
            ticket,
            doc,
            path: super::files::canonical(&path),
            close,
            waiting: 1,
            job: None,
            sheet: None,
            metas: HashMap::new(),
        });
        self.ask_slice(ticket, doc, Slice::Job, None);
        true
    }

    /// Takes the answers of the session for the thumbnails.
    pub(super) fn follow_captures(&mut self) {
        while let Ok((ticket, source, result)) = self.onboarding.rx.try_recv() {
            let Some(at) = self
                .onboarding
                .captures
                .iter()
                .position(|c| c.ticket == ticket)
            else {
                continue;
            };
            let capture = &mut self.onboarding.captures[at];
            capture.waiting -= 1;
            let mut more = Vec::new();
            if let Ok(Response::Slice { data, .. }) = result {
                match data {
                    SliceData::Job { job } => {
                        if let Some(layout) = job.layouts.iter().next() {
                            more.push((
                                Slice::Sheet {
                                    layout: layout.id,
                                    index: 0,
                                },
                                None,
                            ));
                            more.extend(
                                job.sources
                                    .iter()
                                    .map(|s| (Slice::Analysis { source: s.id }, Some(s.id))),
                            );
                        }
                        capture.job = Some(job);
                    }
                    SliceData::Sheet { sheet, .. } => capture.sheet = Some(sheet),
                    SliceData::Analysis { meta, .. } => {
                        if let Some(source) = source {
                            capture.metas.insert(source, *meta);
                        }
                    }
                    _ => {}
                }
            }
            capture.waiting += more.len();
            let doc = capture.doc;
            for (slice, source) in more {
                self.ask_slice(ticket, doc, slice, source);
            }
            if self.onboarding.captures[at].waiting == 0 {
                let capture = self.onboarding.captures.remove(at);
                self.write_thumbnail(&capture);
                if capture.close {
                    self.close_now(capture.doc);
                }
            }
        }
    }

    fn write_thumbnail(&mut self, capture: &Capture) {
        let (Some(cache), Some(job), Some(sheet)) = (&self.cache, &capture.job, &capture.sheet)
        else {
            return;
        };
        let sources: Vec<_> = job.sources.iter().cloned().collect();
        let caches = [cache.clone(), cache.join("panels")];
        let drawn = recent::draw(&recent::Input {
            sheet,
            sources: &sources,
            metas: &capture.metas,
            caches: &caches,
        });
        if let Some(image) = drawn
            && let Err(error) = image.write(&recent::path(cache, &capture.path))
        {
            tracing::warn!("thumbnail: {error}");
        }
    }
}
