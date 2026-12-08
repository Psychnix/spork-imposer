// SPDX-License-Identifier: GPL-3.0-or-later

//! State and panels of the viewer. All slow work runs on background threads that report
//! through one `mpsc` channel; the UI thread only drains it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use egui::{Color32, ColorImage, Context, Key, RichText, ScrollArea, TextureOptions, Ui};
use spork_geom::{Rect, Side};
use spork_i18n::Lang;
use spork_model::{ImposedJob, Severity};
use spork_render::Image;

use crate::export;
use crate::job::{self, Source};
use crate::presets::Preset;
use crate::sheet_view::{self, Camera, SideView, Thumbs};
use crate::texts::Texts;
use crate::workers::{self, Missing, Paths};

/// Messages from the background threads.
enum Msg {
    Analyzed(Result<Source, String>),
    Imposed {
        generation: u64,
        result: Result<Arc<ImposedJob>, String>,
    },
    Thumb {
        generation: u64,
        page: u32,
        image: Image,
    },
    PreviewFailed {
        generation: u64,
        error: String,
    },
    ExportProgress(u64, u64),
    Exported(Result<Vec<String>, String>),
}

enum Analysis {
    Idle,
    Running(String),
    Failed(String),
}

enum Export {
    Idle,
    Running(u64, u64),
    Done(Vec<String>),
    Failed(String),
}

/// The viewer.
pub struct App {
    texts: Texts,
    paths: Paths,
    ctx: Context,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,

    path_input: String,
    analysis: Analysis,
    source: Option<Source>,
    /// Counts sources; messages of an older source are dropped.
    source_generation: u64,
    page_rects: Vec<Rect>,

    preset: Preset,
    marks: bool,
    /// Counts imposition runs; only the newest answer counts.
    impose_generation: u64,
    imposing: bool,
    impose_error: Option<String>,
    imposed: Option<Arc<ImposedJob>>,

    selected: usize,
    side: Side,
    camera: Camera,

    thumbs: Thumbs,
    thumb_requests: Option<Sender<u32>>,
    requested: HashSet<u32>,
    preview_error: Option<String>,

    export_path: String,
    export: Export,
}

impl App {
    /// A viewer without a source; `open` it to start.
    #[must_use]
    pub fn new(ctx: Context, lang: Lang, paths: Paths) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            texts: Texts::new(lang),
            paths,
            ctx,
            tx,
            rx,
            path_input: String::new(),
            analysis: Analysis::Idle,
            source: None,
            source_generation: 0,
            page_rects: Vec::new(),
            preset: Preset::NUp,
            marks: true,
            impose_generation: 0,
            imposing: false,
            impose_error: None,
            imposed: None,
            selected: 0,
            side: Side::Front,
            camera: Camera::new(),
            thumbs: Thumbs::new(),
            thumb_requests: None,
            requested: HashSet::new(),
            preview_error: None,
            export_path: String::new(),
            export: Export::Idle,
        }
    }

    /// Starts analysing `path` on a background thread.
    pub fn open(&mut self, path: &Path) {
        self.path_input = path.display().to_string();
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        self.analysis = Analysis::Running(name);
        let (paths, path, tx, ctx) = (
            self.paths.clone(),
            path.to_path_buf(),
            self.tx.clone(),
            self.ctx.clone(),
        );
        let started = thread::Builder::new()
            .name("viewer-analysis".to_owned())
            .spawn(move || {
                let result = workers::analyze(&paths, &path, &mut |_, _| {});
                let _ = tx.send(Msg::Analyzed(result));
                ctx.request_repaint();
            });
        if let Err(e) = started {
            self.analysis = Analysis::Failed(e.to_string());
        }
    }

    fn on_analyzed(&mut self, result: Result<Source, String>) {
        match result {
            Err(error) => self.analysis = Analysis::Failed(error),
            Ok(source) => {
                self.analysis = Analysis::Idle;
                self.source_generation += 1;
                self.page_rects = source
                    .analysis
                    .meta
                    .pages
                    .iter()
                    .map(|p| p.boxes.effective().crop)
                    .collect();
                self.export_path = source.default_output().display().to_string();
                self.export = Export::Idle;
                self.thumbs.clear();
                self.requested.clear();
                self.preview_error = None;
                self.thumb_requests = self.start_thumbnails(&source);
                self.source = Some(source);
                self.impose();
            }
        }
    }

    /// Starts the thumbnail thread for `source`; it ends when the returned sender is dropped.
    fn start_thumbnails(&self, source: &Source) -> Option<Sender<u32>> {
        if !self.paths.render_worker.is_file() || self.paths.pdfium.is_none() {
            return None;
        }
        let (request_tx, request_rx) = mpsc::channel::<u32>();
        let (paths, path, tx, ctx) = (
            self.paths.clone(),
            source.path.clone(),
            self.tx.clone(),
            self.ctx.clone(),
        );
        let generation = self.source_generation;
        let started = thread::Builder::new()
            .name("viewer-thumbnails".to_owned())
            .spawn(move || {
                let fail = |error: String| {
                    let _ = tx.send(Msg::PreviewFailed { generation, error });
                    ctx.request_repaint();
                };
                let mut worker = match workers::spawn_render_worker(&paths) {
                    Ok(w) => w,
                    Err(e) => return fail(e),
                };
                let doc = match worker.open(&path, None) {
                    Ok(doc) => doc,
                    Err(e) => return fail(e.to_string()),
                };
                while let Ok(page) = request_rx.recv() {
                    match worker.thumbnail(doc.doc, page, workers::THUMB_EDGE, workers::THUMB_EDGE)
                    {
                        Ok(image) => {
                            let _ = tx.send(Msg::Thumb {
                                generation,
                                page,
                                image,
                            });
                            ctx.request_repaint();
                        }
                        Err(e) => return fail(format!("{}: {e}", page + 1)),
                    }
                }
            });
        started.ok().map(|_| request_tx)
    }

    /// Builds and imposes the job of the current template on a background thread.
    fn impose(&mut self) {
        let Some(source) = self.source.clone() else {
            return;
        };
        self.impose_generation += 1;
        self.imposing = true;
        self.impose_error = None;
        let (generation, preset, marks) = (self.impose_generation, self.preset, self.marks);
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        let started = thread::Builder::new()
            .name("viewer-impose".to_owned())
            .spawn(move || {
                let result = job::build(preset, &source, marks).map(|b| Arc::new(b.impose()));
                let _ = tx.send(Msg::Imposed { generation, result });
                ctx.request_repaint();
            });
        if let Err(e) = started {
            self.imposing = false;
            self.impose_error = Some(e.to_string());
        }
    }

    fn start_export(&mut self) {
        let (Some(source), Some(imposed)) = (self.source.clone(), self.imposed.clone()) else {
            return;
        };
        self.export = Export::Running(0, 1);
        let request = export::request(&imposed, &source, Path::new(self.export_path.trim()));
        let (paths, tx, ctx) = (self.paths.clone(), self.tx.clone(), self.ctx.clone());
        let started = thread::Builder::new()
            .name("viewer-export".to_owned())
            .spawn(move || {
                let progress_tx = tx.clone();
                let progress_ctx = ctx.clone();
                let result = export::write(&paths, &request, &mut |done, total| {
                    let _ = progress_tx.send(Msg::ExportProgress(done, total));
                    progress_ctx.request_repaint();
                });
                let _ = tx.send(Msg::Exported(result));
                ctx.request_repaint();
            });
        if let Err(e) = started {
            self.export = Export::Failed(e.to_string());
        }
    }

    fn drain(&mut self, ctx: &Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Analyzed(result) => self.on_analyzed(result),
                Msg::Imposed { generation, result } => {
                    if generation != self.impose_generation {
                        continue;
                    }
                    self.imposing = false;
                    match result {
                        Ok(imposed) => {
                            self.selected =
                                self.selected.min(imposed.sheets.len().saturating_sub(1));
                            self.imposed = Some(imposed);
                            self.camera.set_fit();
                        }
                        Err(e) => {
                            self.imposed = None;
                            self.impose_error = Some(e);
                        }
                    }
                }
                Msg::Thumb {
                    generation,
                    page,
                    image,
                } => {
                    if generation == self.source_generation {
                        let color = ColorImage::from_rgba_unmultiplied(
                            [image.width as usize, image.height as usize],
                            &image.rgba,
                        );
                        let handle =
                            ctx.load_texture(format!("page-{page}"), color, TextureOptions::LINEAR);
                        self.thumbs.insert(page, handle);
                    }
                }
                Msg::PreviewFailed { generation, error } => {
                    if generation == self.source_generation {
                        self.preview_error = Some(error);
                        self.thumb_requests = None;
                    }
                }
                Msg::ExportProgress(done, total) => {
                    if matches!(self.export, Export::Running(..)) {
                        self.export = Export::Running(done, total);
                    }
                }
                Msg::Exported(result) => {
                    self.export = match result {
                        Ok(files) => Export::Done(files),
                        Err(e) => Export::Failed(e),
                    };
                }
            }
        }
    }

    /// Asks for the page images the shown side needs and has not asked for yet.
    fn request_thumbnails(&mut self, pages: &[u32]) {
        let Some(requests) = &self.thumb_requests else {
            return;
        };
        for page in pages {
            if self.requested.insert(*page) && requests.send(*page).is_err() {
                self.thumb_requests = None;
                return;
            }
        }
    }

    fn t(&self, id: &str) -> String {
        self.texts.get(id)
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let hint = self.t("app-path-hint");
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.path_input)
                    .hint_text(hint)
                    .desired_width(ui.available_width() * 0.5),
            );
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let busy = matches!(self.analysis, Analysis::Running(_));
            let can_open = !busy
                && !self.path_input.trim().is_empty()
                && !self
                    .paths
                    .missing()
                    .iter()
                    .any(|m| matches!(m, Missing::PdfWorker(_)));
            if (ui
                .add_enabled(can_open, egui::Button::new(self.t("app-open")))
                .clicked()
                || (enter && can_open))
                && !self.path_input.trim().is_empty()
            {
                let path = PathBuf::from(self.path_input.trim());
                self.open(&path);
            }
        });
        if self.source.is_some() {
            ui.horizontal(|ui| {
                ui.label(self.t("app-template"));
                let before = (self.preset, self.marks);
                egui::ComboBox::from_id_salt("preset")
                    .selected_text(self.t(self.preset.text_id()))
                    .show_ui(ui, |ui| {
                        for preset in Preset::ALL {
                            ui.selectable_value(
                                &mut self.preset,
                                preset,
                                self.texts.get(preset.text_id()),
                            );
                        }
                    });
                let marks_label = self.t("app-marks");
                ui.checkbox(&mut self.marks, marks_label);
                if (self.preset, self.marks) != before {
                    self.impose();
                }
                if let Some(source) = &self.source {
                    let (w, h) = source.trim_size().unwrap_or_default();
                    let mm = |pt: f64| format!("{:.1}", pt * 25.4 / 72.0);
                    ui.label(self.texts.fmt(
                        "app-source-line",
                        &[
                            ("name", &source.name()),
                            ("pages", &source.page_count().to_string()),
                            ("w", &mm(w)),
                            ("h", &mm(h)),
                        ],
                    ));
                }
            });
        }
    }

    fn sheet_list(&mut self, ui: &mut Ui) {
        ui.heading(self.t("app-sheets"));
        let Some(imposed) = self.imposed.clone() else {
            return;
        };
        let total = imposed.sheets.len().to_string();
        ScrollArea::vertical().show(ui, |ui| {
            for (i, sheet) in imposed.sheets.iter().enumerate() {
                let label = self.texts.fmt(
                    "app-sheet-item",
                    &[("n", &(i + 1).to_string()), ("total", &total)],
                );
                if ui.selectable_label(self.selected == i, label).clicked() {
                    self.selected = i;
                    if sheet.back.is_none() {
                        self.side = Side::Front;
                    }
                }
            }
        });
    }

    fn bottom_bar(&mut self, ui: &mut Ui) {
        if let Some(imposed) = self.imposed.clone() {
            let placements: usize = imposed
                .sheets
                .iter()
                .map(|s| {
                    s.front.placements.len() + s.back.as_ref().map_or(0, |b| b.placements.len())
                })
                .sum();
            ui.label(self.texts.fmt(
                "app-stats",
                &[
                    ("sheets", &imposed.sheets.len().to_string()),
                    ("placements", &placements.to_string()),
                    ("issues", &imposed.issues.len().to_string()),
                ],
            ));
            ui.label(RichText::new(self.t("app-issues")).strong());
            if imposed.issues.is_empty() {
                ui.label(self.t("app-no-issues"));
            }
            ScrollArea::vertical().max_height(110.0).show(ui, |ui| {
                for issue in &imposed.issues {
                    let color = match issue.severity {
                        Severity::Error => Color32::from_rgb(220, 60, 60),
                        Severity::Warning => Color32::from_rgb(200, 140, 20),
                        Severity::Info => ui.visuals().text_color(),
                    };
                    let text = self.texts.issue(issue);
                    ui.label(RichText::new(text).color(color));
                }
            });
            if self.marks {
                ui.label(RichText::new(self.t("app-marks-note")).weak());
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(self.t("app-export-path"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.export_path)
                        .desired_width(ui.available_width() * 0.6),
                );
                let running = matches!(self.export, Export::Running(..));
                let can = !running
                    && !imposed.sheets.is_empty()
                    && !self.export_path.trim().is_empty()
                    && !self
                        .paths
                        .missing()
                        .iter()
                        .any(|m| matches!(m, Missing::PdfWorker(_)));
                if ui
                    .add_enabled(can, egui::Button::new(self.t("app-export")))
                    .clicked()
                {
                    self.start_export();
                }
            });
            match &self.export {
                Export::Idle => {}
                Export::Running(done, total) => {
                    ui.label(self.texts.fmt(
                        "app-exporting",
                        &[("done", &done.to_string()), ("total", &total.to_string())],
                    ));
                }
                Export::Done(files) => {
                    ui.label(
                        self.texts
                            .fmt("app-exported", &[("path", &files.join(", "))]),
                    );
                }
                Export::Failed(error) => {
                    ui.colored_label(
                        Color32::from_rgb(220, 60, 60),
                        self.texts.fmt("app-export-failed", &[("error", error)]),
                    );
                }
            }
        }
        if let Some(error) = &self.preview_error {
            ui.colored_label(
                Color32::from_rgb(200, 140, 20),
                self.texts.fmt("app-preview-failed", &[("error", error)]),
            );
        }
    }

    fn centre(&mut self, ui: &mut Ui) {
        for missing in self.paths.missing() {
            let text = match missing {
                Missing::PdfWorker(path) => self.texts.fmt(
                    "app-missing-worker",
                    &[
                        ("path", &path.display().to_string()),
                        ("option", "--pdf-worker"),
                    ],
                ),
                Missing::RenderWorker(path) => self.texts.fmt(
                    "app-missing-worker",
                    &[
                        ("path", &path.display().to_string()),
                        ("option", "--worker"),
                    ],
                ),
                Missing::Pdfium => self.t("app-missing-pdfium"),
            };
            ui.colored_label(Color32::from_rgb(220, 60, 60), text);
        }
        match &self.analysis {
            Analysis::Running(name) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(self.texts.fmt("app-analyzing", &[("name", name)]));
                });
            }
            Analysis::Failed(error) => {
                ui.colored_label(
                    Color32::from_rgb(220, 60, 60),
                    self.texts.fmt("app-failed", &[("error", error)]),
                );
            }
            Analysis::Idle => {}
        }
        if self.source.is_none() {
            if matches!(self.analysis, Analysis::Idle) {
                ui.label(self.t("app-no-source"));
            }
            return;
        }
        if self.imposing {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(self.t("app-imposing"));
            });
        }
        if let Some(error) = &self.impose_error {
            ui.colored_label(
                Color32::from_rgb(220, 60, 60),
                self.texts.fmt("app-failed", &[("error", error)]),
            );
        }
        let Some(imposed) = self.imposed.clone() else {
            return;
        };
        let Some(sheet) = imposed.sheets.get(self.selected) else {
            ui.label(self.t("app-no-sheets"));
            return;
        };
        if sheet.back.is_none() {
            self.side = Side::Front;
        }
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.side, Side::Front, self.texts.get("app-front"));
            if sheet.back.is_some() {
                ui.selectable_value(&mut self.side, Side::Back, self.texts.get("app-back"));
            }
            if ui.button(self.t("app-fit")).clicked() {
                self.camera.set_fit();
            }
            ui.label(RichText::new(self.t("app-hint-view")).weak());
            ui.label(
                self.texts
                    .fmt("app-previews", &[("n", &self.thumbs.len().to_string())]),
            );
        });
        let surface = match (self.side, &sheet.back) {
            (Side::Back, Some(back)) => back,
            _ => &sheet.front,
        };
        let pages = sheet_view::pages_shown(surface);
        self.request_thumbnails(&pages);
        let view = SideView {
            sheet,
            surface,
            thumbs: &self.thumbs,
            page_rects: &self.page_rects,
        };
        sheet_view::show(ui, &mut self.camera, &view);
    }

    /// One frame.
    pub fn ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.drain(&ctx);
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if let Some(path) = dropped.first() {
            self.open(path);
        }
        egui::Panel::top("top").show(ui, |ui| self.top_bar(ui));
        egui::Panel::bottom("bottom").show(ui, |ui| self.bottom_bar(ui));
        egui::Panel::left("sheets")
            .default_size(180.0)
            .show(ui, |ui| self.sheet_list(ui));
        egui::CentralPanel::default().show(ui, |ui| self.centre(ui));
    }
}
