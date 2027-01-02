// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Ausgabe" (`docs/specs/ui/panels-domain.md` 11): the output profile, the PDF
//! settings, the files with their list, the data exports and the export button. The export flow
//! with its check, conflict question and progress line is M10g2.

pub mod model;
pub mod preview;

use egui::{CollapsingHeader, Id, RichText, Role, Ui, UiBuilder};
use serde_json::{Value, json};
use spork_geom::Length;
use spork_model::common::LengthRect;
use spork_model::library::OutputProfile;
use spork_model::output::{
    BackRotation, CutDataFormat, FileConflict, JdfVersion, OutputMedia, OutputOrientation,
    PdfStandard, SheetOrder, SplitMode, TrimBoxChoice, VariableMarks,
};
use spork_model::{Asset, AssetId, AssetKind, AssetRef, Job};
use spork_session::{DocId, LibraryLayer, OutputFile, Slice, SliceData, ViewChange};

use super::frame;
use crate::commands::invocation::Invocation;
use crate::design::{size, space};
use crate::inspector::fields::{
    AssetItem, Choice, Ctx, PresetEvent, PresetHeader, Row, Segment, Segmented, Select, Switch,
    TextEvent, TextField, TextKind,
};
use crate::session::SliceStore;
use crate::shell::chrome::{Env, LibraryOp, Out};

/// The sections and their anchors for `F1` (11.3).
pub const SECTIONS: [&str; 5] = ["profile", "pdf", "files", "exports", "export"];

/// The variables of the file name template (`cli.md` 6).
pub const VARIABLES: [&str; 13] = [
    "job.name",
    "job.number",
    "customer",
    "part.name",
    "layout",
    "layout.name",
    "sheet.index",
    "side",
    "date",
    "time",
    "user",
    "counter",
    "content",
];

/// Output conditions offered for PDF/X (registered characterization data).
const INTENTS: [&str; 5] = ["FOGRA39", "FOGRA51", "FOGRA52", "FOGRA47", "IFRA26"];

/// Height of a row of the file list.
const FILE_ROW: f32 = 22.0;

/// What the panel keeps per document.
#[derive(Clone, Debug, Default)]
struct Local {
    /// A profile chosen whose asset is still on its way: applied once it is there.
    apply: Option<AssetId>,
    /// The form "Als Preset speichern…" when it is open.
    save: Option<SaveForm>,
    /// A save that was sent: its ticket and the id the job takes when it went through.
    saving: Option<(u64, AssetId)>,
}

#[derive(Clone, Debug, Default)]
struct SaveForm {
    name: String,
    layer: usize,
    error: Option<String>,
}

fn local_id(doc: DocId) -> Id {
    Id::unique(("output", doc.0))
}

/// The tickets of the saves of the panel; above those of the marks form.
static TICKETS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1 << 40);

struct Cx<'a> {
    env: &'a Env<'a>,
    ctx: Ctx<'a>,
    doc: DocId,
    job: &'a Job,
    revision: u64,
    writable: bool,
}

impl Cx<'_> {
    fn t(&self, key: &str) -> String {
        self.env.texts.get(key)
    }

    fn set(&self, out: &mut Vec<Out>, pointer: &str, value: Value) {
        out.push(Out::Request(Box::new(model::set(self.doc, pointer, value))));
    }
}

/// The target folder: the one chosen, else the folder of the job file.
#[must_use]
pub fn target_dir(env: &Env<'_>, doc: DocId) -> Option<String> {
    if let Some(dir) = env.output_dir {
        return Some(dir.to_owned());
    }
    let path = env
        .state
        .documents
        .iter()
        .find(|d| d.doc == doc)?
        .path
        .as_deref()?;
    std::path::Path::new(path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .filter(|p| !p.is_empty())
}

/// The list of output files of `doc`, when the session gave it.
#[must_use]
pub fn files_of<'a>(store: &'a SliceStore, dir: Option<&str>) -> Option<&'a [OutputFile]> {
    let slice = Slice::OutputFiles {
        dir: dir.map(str::to_owned),
    };
    match store.get(&slice)?.data.as_ref()? {
        SliceData::OutputFiles { files } => Some(files),
        _ => None,
    }
}

/// The request that shows the first sheet of `file` in the output preview.
#[must_use]
pub fn show_file(doc: DocId, file: &OutputFile) -> Option<Out> {
    let sheet = file.first_sheet?;
    Some(Out::Request(Box::new(spork_session::Request::UpdateView {
        doc,
        change: ViewChange::Show {
            layout: sheet.layout,
            sheet: sheet.index,
            side: file.first_side.unwrap_or_default(),
        },
    })))
}

/// The controls of the panel as commands (`panel.output.*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputOp {
    /// "Auf Preset zurücksetzen": the profile of the job is applied again.
    ApplyProfile,
    /// "Als Preset speichern…": the form opens.
    SaveProfile,
    /// "Preset aktualisieren".
    UpdateProfile,
    /// The folder dialog of the target folder (run by the shell).
    ChooseDir,
    /// The target folder in the file manager (run by the shell).
    Reveal,
}

fn request_id(doc: DocId) -> Id {
    Id::unique(("output-request", doc.0))
}

/// Asks the panel to run `op` the next time it is drawn with its profile.
pub fn request(ctx: &egui::Context, doc: DocId, op: OutputOp) {
    frame::post_request(ctx, request_id(doc), op);
}

/// The panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        return;
    };
    let ctx = ui.ctx().clone();
    let dir = target_dir(env, doc);
    frame::want(
        &ctx,
        doc,
        [Slice::Job, Slice::OutputFiles { dir: dir.clone() }],
    );
    let Some((job, revision)) = env.state.store_of(doc).and_then(frame::job_of) else {
        frame::note(ui, env, "panel-output-loading");
        return;
    };
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let cx = Cx {
        env,
        ctx: Ctx::new(env.texts),
        doc,
        job,
        revision,
        writable: frame::writable(env),
    };
    ui.scope_builder(
        UiBuilder::new()
            .accessibility_role(Role::Group)
            .accessibility_label(cx.t("panel-output-title")),
        |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // What a command asked of the header is done by this section: a collapsed
                    // one opens for it.
                    let asked = frame::has_request::<OutputOp>(ui.ctx(), request_id(doc));
                    section_opened(ui, &cx, "profile", asked.then_some(true), |ui| {
                        profile(ui, &cx, &mut local, out);
                    });
                    section(ui, &cx, "pdf", |ui| {
                        ui.add_enabled_ui(cx.writable, |ui| pdf(ui, &cx, out));
                    });
                    section(ui, &cx, "files", |ui| {
                        ui.add_enabled_ui(cx.writable, |ui| files(ui, &cx, out));
                        // The folder is the app's and the program a setting: a read-only job
                        // can still be exported (11.5).
                        target_folder(ui, &cx, dir.as_deref(), out);
                        open_after(ui, &cx, out);
                        file_list(ui, &cx, dir.as_deref(), out);
                    });
                    section(ui, &cx, "exports", |ui| {
                        ui.add_enabled_ui(cx.writable, |ui| exports(ui, &cx, out));
                    });
                    section(ui, &cx, "export", |ui| export(ui, &cx, out));
                });
        },
    );
    ctx.data_mut(|d| d.insert_temp(id, local));
}

fn section(ui: &mut Ui, cx: &Cx<'_>, name: &str, body: impl FnOnce(&mut Ui)) {
    section_opened(ui, cx, name, None, body);
}

/// A [`section`] that `open` forces open or shut.
fn section_opened(
    ui: &mut Ui,
    cx: &Cx<'_>,
    name: &str,
    open: Option<bool>,
    body: impl FnOnce(&mut Ui),
) {
    CollapsingHeader::new(RichText::new(cx.t(&format!("panel-output-section-{name}"))).strong())
        .id_salt(("output-section", cx.doc.0, name))
        .default_open(true)
        .open(open)
        .show(ui, body);
}

fn row<'a>(label: &'a str) -> Row<'a> {
    Row {
        label,
        ..Row::default()
    }
}

// --- 1. profile --------------------------------------------------------------------------

fn profile(ui: &mut Ui, cx: &Cx<'_>, local: &mut Local, out: &mut Vec<Out>) {
    let env = cx.env;
    let Some(list) = env.state.assets_of(AssetKind::OutputProfile) else {
        out.push(Out::LoadAssets(AssetKind::OutputProfile));
        ui.label(cx.t("panel-output-loading"));
        return;
    };
    let items: Vec<AssetItem> = list
        .iter()
        .filter(|a| !a.hidden)
        .map(|a| AssetItem {
            id: a.reference.id.as_str().to_owned(),
            name: crate::panels::library::model::shown_name(env.texts, a),
            favourite: false,
        })
        .collect();
    let current = cx.job.output.profile.as_ref();
    let info = current.and_then(|id| list.iter().find(|a| !a.hidden && &a.reference.id == id));
    let loaded = current.and_then(|id| loaded_profile(cx, id, out));
    // A profile that is not in the library any more is named by its id.
    let name = info
        .map(|a| crate::panels::library::model::shown_name(env.texts, a))
        .or_else(|| current.map(|id| format!("⚠ {}", id.as_str())));
    let changed = loaded.is_some_and(|p| model::changed(cx.job, p));
    let writable = info.is_some_and(|a| {
        a.writable && matches!(a.layer, LibraryLayer::User | LibraryLayer::Team(_))
    });
    // A profile chosen before its asset came.
    if let Some(id) = local.apply.clone()
        && let Some(found) = loaded_profile(cx, &id, out)
    {
        out.push(Out::Chain(model::apply_profile(cx.doc, found, cx.revision)));
        local.apply = None;
    }
    // A save that went through: the job names the new profile.
    if let Some((ticket, id)) = local.saving.clone() {
        match env.state.save_outcome(ticket) {
            Some(true) => {
                cx.set(out, "/output/profile", json!(id.as_str()));
                local.saving = None;
            }
            Some(false) => local.saving = None,
            None => {}
        }
    }
    let header = PresetHeader::new(
        ("output-profile", cx.doc.0),
        name.as_deref(),
        changed,
        &items,
    )
    .writable(writable)
    .read_only(!cx.writable)
    .show(ui, &cx.ctx);
    // What a command asked for stands for a click in the header; it waits until the profile
    // it works on is there.
    let waits = current.is_some() && loaded.is_none() && info.is_some();
    let asked = if waits {
        None
    } else {
        match frame::take_request::<OutputOp>(ui.ctx(), request_id(cx.doc)) {
            Some(OutputOp::ApplyProfile) if cx.writable => Some(PresetEvent::Reset),
            Some(OutputOp::SaveProfile) if cx.writable => Some(PresetEvent::SaveAs),
            // As in the menu of the header: not from a read-only job.
            Some(OutputOp::UpdateProfile) if cx.writable && writable && changed => {
                Some(PresetEvent::Update)
            }
            _ => None,
        }
    };
    match header.or(asked) {
        Some(PresetEvent::Choose(id)) => {
            if let Ok(id) = AssetId::new(&id) {
                match loaded_profile(cx, &id, out) {
                    Some(found) => {
                        out.push(Out::Chain(model::apply_profile(cx.doc, found, cx.revision)));
                    }
                    None => local.apply = Some(id),
                }
            }
        }
        Some(PresetEvent::Reset) => {
            if let Some(found) = loaded {
                out.push(Out::Chain(model::apply_profile(cx.doc, found, cx.revision)));
            }
        }
        Some(PresetEvent::Update) => {
            if let (Some(found), Some(info)) = (loaded, info) {
                let asset = model::profile_of(cx.job, found.id.clone(), &found.name);
                out.push(Out::Library(LibraryOp::Save {
                    asset: Box::new(Asset::OutputProfile(asset)),
                    layer: info.layer,
                    done: env
                        .texts
                        .fmt("panel-library-saved", &[("name", &found.name)]),
                    ticket: None,
                }));
            }
        }
        Some(PresetEvent::SaveAs) => {
            local.save = Some(SaveForm {
                name: name.clone().unwrap_or_default(),
                ..SaveForm::default()
            });
        }
        None => {}
    }
    if local.save.is_some() {
        save_form(ui, cx, local, out);
    }
}

/// The profile `id` once its asset is there; asks for it otherwise.
fn loaded_profile<'a>(cx: &Cx<'a>, id: &AssetId, out: &mut Vec<Out>) -> Option<&'a OutputProfile> {
    let reference = AssetRef::new(AssetKind::OutputProfile, id.clone());
    match cx.env.state.asset(&reference) {
        None => {
            out.push(Out::Library(LibraryOp::Load(reference)));
            None
        }
        Some(Some((Asset::OutputProfile(profile), _))) => Some(profile),
        Some(_) => None,
    }
}

/// The layers a profile can be saved into: the user's folder and the known team folders.
fn layers(env: &Env<'_>) -> Vec<LibraryLayer> {
    let mut out = vec![LibraryLayer::User];
    for layer in env.state.assets.values().flatten().map(|a| a.layer) {
        if matches!(layer, LibraryLayer::Team(_)) && !out.contains(&layer) {
            out.push(layer);
        }
    }
    out
}

fn layer_text(env: &Env<'_>, layer: LibraryLayer) -> String {
    let key = crate::panels::library::model::layer_key(layer);
    match layer {
        LibraryLayer::Team(n) => env.texts.fmt(key, &[("n", &(n + 1).to_string())]),
        _ => env.texts.get(key),
    }
}

fn save_form(ui: &mut Ui, cx: &Cx<'_>, local: &mut Local, out: &mut Vec<Out>) {
    let env = cx.env;
    let Some(form) = local.save.as_mut() else {
        return;
    };
    let layers = layers(env);
    let mut send = false;
    let mut close = false;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.label(RichText::new(cx.t("panel-output-save-title")).strong());
        ui.horizontal(|ui| {
            ui.label(cx.t("panel-output-save-name"));
            ui.add(egui::TextEdit::singleline(&mut form.name).desired_width(f32::INFINITY))
                .on_hover_text(cx.t("panel-output-save-name"));
        });
        let names: Vec<String> = layers.iter().map(|l| layer_text(env, *l)).collect();
        let choices: Vec<Choice<'_>> = names.iter().map(|n| Choice::new(n)).collect();
        let label = cx.t("panel-output-save-layer");
        if let Some(i) = Select::new(("output-save-layer", cx.doc.0), &choices, Some(form.layer))
            .show(ui, &cx.ctx, &row(&label))
        {
            form.layer = i;
        }
        if let Some(error) = &form.error {
            ui.colored_label(env.t.danger, error);
        }
        ui.horizontal(|ui| {
            send = ui.button(cx.t("panel-output-save-ok")).clicked();
            close = ui.button(cx.t("panel-output-save-cancel")).clicked();
        });
    });
    if close {
        local.save = None;
        return;
    }
    if !send {
        return;
    }
    let name = form.name.trim().to_owned();
    let mut slug = crate::panels::library::templates::slug(&name);
    slug.truncate(96);
    let slug = slug.trim_end_matches('-').to_owned();
    let Ok(id) = AssetId::new(format!("user.output.{slug}")) else {
        form.error = Some(cx.t("panel-output-save-no-name"));
        return;
    };
    if name.is_empty() || slug.is_empty() {
        form.error = Some(cx.t("panel-output-save-no-name"));
        return;
    }
    let taken = env
        .state
        .assets_of(AssetKind::OutputProfile)
        .is_some_and(|list| list.iter().any(|a| a.reference.id == id));
    if taken {
        form.error = Some(cx.t("panel-output-save-exists"));
        return;
    }
    let layer = layers
        .get(form.layer)
        .copied()
        .unwrap_or(LibraryLayer::User);
    let ticket = TICKETS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    out.push(Out::Library(LibraryOp::Save {
        asset: Box::new(Asset::OutputProfile(model::profile_of(
            cx.job,
            id.clone(),
            &name,
        ))),
        layer,
        done: env.texts.fmt("panel-library-saved", &[("name", &name)]),
        ticket: Some(ticket),
    }));
    local.saving = Some((ticket, id));
    local.save = None;
}

// --- 2. PDF ------------------------------------------------------------------------------

fn segmented<T: Copy + PartialEq + serde::Serialize>(
    ui: &mut Ui,
    cx: &Cx<'_>,
    out: &mut Vec<Out>,
    field: &str,
    values: &[(T, &str)],
    current: T,
) {
    let labels: Vec<String> = values.iter().map(|(_, key)| cx.t(key)).collect();
    let segments: Vec<Segment<'_>> = labels
        .iter()
        .map(|label| Segment { label, icon: None })
        .collect();
    let selected = values.iter().position(|(v, _)| *v == current);
    let label = cx.t(&format!("panel-output-{}", field.replace('_', "-")));
    if let Some(i) = Segmented::new(("output", cx.doc.0, field), &segments, selected).show(
        ui,
        &cx.ctx,
        &row(&label),
    ) && Some(i) != selected
    {
        cx.set(out, &format!("/output/{field}"), json!(values[i].0));
    }
}

fn switch(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>, field: &str, on: bool, enabled: bool) {
    let label = cx.t(&format!("panel-output-{}", field.replace('_', "-")));
    let answer = ui
        .add_enabled_ui(enabled, |ui| {
            Switch::new(("output", cx.doc.0, field), Some(on)).show(ui, &cx.ctx, &row(&label))
        })
        .inner;
    if let Some(next) = answer
        && next != on
    {
        cx.set(out, &format!("/output/{field}"), json!(next));
    }
}

fn select(
    ui: &mut Ui,
    cx: &Cx<'_>,
    salt: &str,
    label_key: &str,
    labels: &[String],
    selected: usize,
) -> Option<usize> {
    let choices: Vec<Choice<'_>> = labels.iter().map(|l| Choice::new(l)).collect();
    let label = cx.t(label_key);
    Select::new(("output", cx.doc.0, salt), &choices, Some(selected))
        .show(ui, &cx.ctx, &row(&label))
        .filter(|i| *i != selected)
}

fn has_plate(cx: &Cx<'_>, out: &mut Vec<Out>) -> bool {
    cx.job.layouts.iter().any(|layout| {
        layout.sheet.plate.is_some()
            || layout.sheet.press.as_ref().is_some_and(|press| {
                let reference = AssetRef::new(AssetKind::Press, press.clone());
                match cx.env.state.asset(&reference) {
                    None => {
                        out.push(Out::Library(LibraryOp::Load(reference)));
                        false
                    }
                    Some(Some((Asset::Press(press), _))) => press.plate.is_some(),
                    Some(_) => false,
                }
            })
    })
}

fn pdf(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>) {
    let o = &cx.job.output;
    segmented(
        ui,
        cx,
        out,
        "standard",
        &[
            (PdfStandard::PdfX4, "panel-output-standard-pdf-x4"),
            (PdfStandard::PdfX1a, "panel-output-standard-pdf-x1a"),
            (PdfStandard::Pdf17, "panel-output-standard-pdf17"),
        ],
        o.standard,
    );
    if o.standard != PdfStandard::Pdf17 {
        let label = cx.t("panel-output-output-intent");
        if let Some(TextEvent::Commit(text)) = TextField::new(
            ("output-intent", cx.doc.0),
            TextKind::Plain,
            Some(o.output_intent.as_deref().unwrap_or("")),
        )
        .words(&INTENTS)
        .read_only(!cx.writable)
        .show(ui, &cx.ctx, &row(&label))
        {
            let text = text.trim();
            let value = if text.is_empty() {
                Value::Null
            } else {
                json!(text)
            };
            cx.set(out, "/output/output_intent", value);
        }
    }
    switch(ui, cx, out, "marks_layer", o.marks_layer, true);
    segmented(
        ui,
        cx,
        out,
        "orientation",
        &[
            (
                OutputOrientation::AsSheet,
                "panel-output-orientation-as-sheet",
            ),
            (
                OutputOrientation::Portrait,
                "panel-output-orientation-portrait",
            ),
            (
                OutputOrientation::Landscape,
                "panel-output-orientation-landscape",
            ),
        ],
        o.orientation,
    );
    let rotations = [None, Some(BackRotation::R0), Some(BackRotation::R180)];
    let labels = [
        cx.t("panel-output-back-rotation-press"),
        cx.t("panel-output-back-rotation-r0"),
        cx.t("panel-output-back-rotation-r180"),
    ];
    let at = rotations
        .iter()
        .position(|r| *r == o.back_rotation)
        .unwrap_or(0);
    if let Some(i) = select(
        ui,
        cx,
        "back_rotation",
        "panel-output-back-rotation",
        &labels,
        at,
    ) {
        cx.set(out, "/output/back_rotation", json!(rotations[i]));
    }
    let media: &[(OutputMedia, &str)] = if o.media == OutputMedia::Plate || has_plate(cx, out) {
        &[
            (OutputMedia::Paper, "panel-output-media-paper"),
            (OutputMedia::Plate, "panel-output-media-plate"),
        ]
    } else {
        &[(OutputMedia::Paper, "panel-output-media-paper")]
    };
    segmented(ui, cx, out, "media", media, o.media);
    trim_box(ui, cx, out);
    switch(ui, cx, out, "bleed_box", o.bleed_box, true);
    CollapsingHeader::new(cx.t("panel-output-advanced"))
        .id_salt(("output-advanced", cx.doc.0))
        .default_open(false)
        .show(ui, |ui| {
            switch(ui, cx, out, "clip_to_crop_box", o.clip_to_crop_box, true);
            switch(
                ui,
                cx,
                out,
                "flatten_annotations",
                o.flatten_annotations,
                true,
            );
            let x1a = o.standard == PdfStandard::PdfX1a;
            switch(
                ui,
                cx,
                out,
                "object_streams",
                o.object_streams && !x1a,
                !x1a,
            );
            switch(ui, cx, out, "linearize", o.linearize, true);
            switch(ui, cx, out, "page_labels", o.page_labels, true);
        });
}

fn trim_box(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>) {
    let current = &cx.job.output.trim_box;
    let labels = [
        cx.t("panel-output-trim-box-sheet"),
        cx.t("panel-output-trim-box-block"),
        cx.t("panel-output-trim-box-custom"),
    ];
    let at = match current {
        TrimBoxChoice::Sheet => 0,
        TrimBoxChoice::Block => 1,
        TrimBoxChoice::Custom { .. } => 2,
    };
    if let Some(i) = select(ui, cx, "trim_box", "panel-output-trim-box", &labels, at) {
        let value = match i {
            0 => json!({ "kind": "sheet" }),
            1 => json!({ "kind": "block" }),
            _ => {
                let rect = LengthRect {
                    x0: Length::mm(0.0),
                    y0: Length::mm(0.0),
                    x1: Length::mm(210.0),
                    y1: Length::mm(297.0),
                };
                json!({ "kind": "custom", "rect": rect })
            }
        };
        cx.set(out, "/output/trim_box", value);
    }
    let TrimBoxChoice::Custom { rect } = current else {
        return;
    };
    let unit = frame::display_unit(&cx.env.state.settings);
    let style = frame::decimal_style(cx.env.texts);
    for (field, value) in [
        ("x0", rect.x0),
        ("y0", rect.y0),
        ("x1", rect.x1),
        ("y1", rect.y1),
    ] {
        ui.horizontal(|ui| {
            let name = cx.t(&format!("panel-output-trim-box-{field}"));
            ui.label(&name);
            if let Some(next) = frame::length_edit(
                ui,
                Id::unique(("output-trim", cx.doc.0, field)),
                &name,
                value,
                unit,
                style,
            ) {
                cx.set(out, &format!("/output/trim_box/rect/{field}"), json!(next));
            }
        });
    }
}

// --- 3. files ----------------------------------------------------------------------------

/// The kinds of split in the order of the choice, with their keys.
const SPLITS: [(&str, &str); 7] = [
    ("single", "panel-output-split-single"),
    ("per_layout", "panel-output-split-per-layout"),
    ("per_sheet", "panel-output-split-per-sheet"),
    ("per_side", "panel-output-split-per-side"),
    ("sheets", "panel-output-split-sheets"),
    ("fronts_and_backs", "panel-output-split-fronts-and-backs"),
    ("records", "panel-output-split-records"),
];

fn split_word(split: &SplitMode) -> &'static str {
    match split {
        SplitMode::Single => "single",
        SplitMode::PerLayout => "per_layout",
        SplitMode::PerSheet => "per_sheet",
        SplitMode::PerSide => "per_side",
        SplitMode::Sheets { .. } => "sheets",
        SplitMode::FrontsAndBacks => "fronts_and_backs",
        SplitMode::Records { .. } => "records",
    }
}

/// The value of `split` for the kind `word`, with the count kept where it fits.
fn split_value(word: &str, current: &SplitMode) -> Value {
    match word {
        "sheets" => {
            let count = match current {
                SplitMode::Sheets { count } => *count,
                _ => 1,
            };
            json!({ "sheets": { "count": count } })
        }
        "records" => {
            let count = match current {
                SplitMode::Records { count } => *count,
                _ => 1,
            };
            json!({ "records": { "count": count } })
        }
        other => json!(other),
    }
}

fn files(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>) {
    let o = &cx.job.output;
    let vdp = model::has_vdp(cx.job);
    let label = cx.t("panel-output-file-name");
    let pattern = o.file_name.source();
    if let Some(TextEvent::Commit(text)) = TextField::new(
        ("output-file-name", cx.doc.0),
        TextKind::Template,
        Some(pattern),
    )
    .variables(&VARIABLES)
    .read_only(!cx.writable)
    .show(ui, &cx.ctx, &row(&label))
        && !text.trim().is_empty()
        && spork_expr::Template::parse(&text).is_ok()
    {
        cx.set(out, "/output/file_name", json!(text));
    }
    // `records` only with a layout of variable data, or when the job has it already.
    let current = split_word(&o.split);
    let shown: Vec<(&str, &str)> = SPLITS
        .iter()
        .copied()
        .filter(|(word, _)| *word != "records" || vdp || current == "records")
        .collect();
    let labels: Vec<String> = shown.iter().map(|(_, key)| cx.t(key)).collect();
    let at = shown.iter().position(|(w, _)| *w == current).unwrap_or(0);
    if let Some(i) = select(ui, cx, "split", "panel-output-split", &labels, at) {
        cx.set(out, "/output/split", split_value(shown[i].0, &o.split));
    }
    split_count(ui, cx, out);
    segmented(
        ui,
        cx,
        out,
        "sheet_order",
        &[
            (SheetOrder::Ascending, "panel-output-sheet-order-ascending"),
            (
                SheetOrder::Descending,
                "panel-output-sheet-order-descending",
            ),
            (
                SheetOrder::BacksFirst,
                "panel-output-sheet-order-backs-first",
            ),
        ],
        o.sheet_order,
    );
    let conflicts = [
        FileConflict::Overwrite,
        FileConflict::Number,
        FileConflict::Ask,
    ];
    let labels = [
        cx.t("panel-output-on-conflict-overwrite"),
        cx.t("panel-output-on-conflict-number"),
        cx.t("panel-output-on-conflict-ask"),
    ];
    let at = conflicts
        .iter()
        .position(|c| *c == o.on_conflict)
        .unwrap_or(0);
    if let Some(i) = select(
        ui,
        cx,
        "on_conflict",
        "panel-output-on-conflict",
        &labels,
        at,
    ) {
        cx.set(out, "/output/on_conflict", json!(conflicts[i]));
    }
    if vdp || o.separate_variable_data {
        switch(
            ui,
            cx,
            out,
            "separate_variable_data",
            o.separate_variable_data,
            true,
        );
        if o.separate_variable_data {
            segmented(
                ui,
                cx,
                out,
                "variable_marks",
                &[
                    (VariableMarks::None, "panel-output-variable-marks-none"),
                    (VariableMarks::Crop, "panel-output-variable-marks-crop"),
                    (VariableMarks::All, "panel-output-variable-marks-all"),
                ],
                o.variable_marks,
            );
        }
    }
}

fn split_count(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>) {
    let (word, count) = match cx.job.output.split {
        SplitMode::Sheets { count } => ("sheets", u64::from(count)),
        SplitMode::Records { count } => ("records", count),
        _ => return,
    };
    let max = if word == "sheets" {
        u64::from(u32::MAX)
    } else {
        u64::MAX
    };
    ui.horizontal(|ui| {
        let name = cx.t(&format!("panel-output-split-{word}-count"));
        ui.label(&name);
        let mut value = count;
        let response = ui
            .add(
                egui::DragValue::new(&mut value)
                    .range(1..=max)
                    .update_while_editing(false)
                    .clamp_existing_to_range(false),
            )
            .on_hover_text(&name);
        if response.changed() && value != count && value >= 1 {
            cx.set(out, "/output/split", json!({ word: { "count": value } }));
        }
    });
}

fn target_folder(ui: &mut Ui, cx: &Cx<'_>, dir: Option<&str>, out: &mut Vec<Out>) {
    let env = cx.env;
    ui.horizontal(|ui| {
        ui.label(cx.t("panel-output-dir"));
        let shown = dir.map_or_else(|| cx.t("panel-output-dir-none"), str::to_owned);
        ui.add(egui::Label::new(RichText::new(shown).monospace()).truncate());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(cx.t("panel-output-dir-choose")).clicked() {
                out.push(Out::PickOutputDir(cx.doc));
            }
            if env.output_dir.is_some()
                && ui
                    .button(cx.t("panel-output-dir-reset"))
                    .on_hover_text(cx.t("panel-output-dir-reset-hint"))
                    .clicked()
            {
                out.push(Out::OutputDir(cx.doc, None));
            }
        });
    });
}

fn open_after(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>) {
    let settings = &cx.env.state.settings;
    let mut labels = vec![cx.t("panel-output-open-after-none")];
    if let Some(program) = &settings.open_after_export {
        labels.push(program.clone());
    }
    labels.push(cx.t("panel-output-open-after-choose"));
    let at = usize::from(settings.open_after_export.is_some());
    if let Some(i) = select(ui, cx, "open_after", "panel-output-open-after", &labels, at) {
        if i + 1 == labels.len() {
            out.push(Out::PickOpenAfterExport);
        } else if i == 0 {
            let mut next = settings.clone();
            next.open_after_export = None;
            out.push(Out::SetSettings(Box::new(next)));
        }
    }
}

fn content_text(cx: &Cx<'_>, content: spork_model::compose::FileContent) -> Option<String> {
    match content {
        spork_model::compose::FileContent::All => None,
        spork_model::compose::FileContent::Background => {
            Some(cx.t("panel-output-content-background"))
        }
        spork_model::compose::FileContent::Variable => Some(cx.t("panel-output-content-variable")),
    }
}

fn file_list(ui: &mut Ui, cx: &Cx<'_>, dir: Option<&str>, out: &mut Vec<Out>) {
    let env = cx.env;
    ui.add_space(space::S2);
    let Some(store) = env.state.store_of(cx.doc) else {
        return;
    };
    let Some(files) = files_of(store, dir) else {
        ui.label(
            RichText::new(cx.t("panel-output-files-loading"))
                .size(size::SM)
                .color(env.t.text_secondary),
        );
        return;
    };
    let head = env.texts.fmt(
        "panel-output-files-head",
        &[("count", &files.len().to_string())],
    );
    ui.label(RichText::new(head).strong());
    let height = (files.len() as f32 * FILE_ROW).min(FILE_ROW * 12.0);
    egui::ScrollArea::vertical()
        .id_salt(("output-files", cx.doc.0))
        .max_height(height)
        .auto_shrink([false, true])
        .show_rows(ui, FILE_ROW, files.len(), |ui, range| {
            for file in &files[range] {
                ui.horizontal(|ui| {
                    ui.set_height(FILE_ROW);
                    let response = ui
                        .add(
                            egui::Button::new(RichText::new(&file.name).monospace())
                                .frame(false)
                                .truncate(),
                        )
                        .on_hover_text(cx.t("panel-output-files-show"));
                    if response.clicked()
                        && let Some(show) = show_file(cx.doc, file)
                    {
                        out.push(show);
                        out.push(Out::Run(Invocation::with(
                            "window.panel",
                            json!({ "panel": "output_preview" }),
                        )));
                    }
                    let mut facts = vec![
                        env.texts.fmt(
                            "panel-output-files-pages",
                            &[("n", &file.pages.to_string())],
                        ),
                        env.texts.fmt(
                            "panel-output-files-sheets",
                            &[("n", &file.sheets.to_string())],
                        ),
                    ];
                    facts.extend(content_text(cx, file.content));
                    ui.label(
                        RichText::new(facts.join(" · "))
                            .size(size::SM)
                            .color(env.t.text_secondary),
                    );
                    if file.exists {
                        ui.colored_label(env.t.warning, cx.t("panel-output-files-exists"));
                    }
                });
            }
        });
}

// --- 4. data exports ---------------------------------------------------------------------

fn exports(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>) {
    let e = &cx.job.exports;
    for kind in model::ExportKind::ALL {
        let on = kind.is_on(e);
        let label = cx.t(&format!(
            "panel-output-export-{}",
            kind.field().replace('_', "-")
        ));
        if let Some(next) = Switch::new(("output-export", cx.doc.0, kind.field()), Some(on)).show(
            ui,
            &cx.ctx,
            &row(&label),
        ) && next != on
        {
            let value = if next {
                kind.default_value()
            } else {
                Value::Null
            };
            cx.set(out, &kind.pointer(), value);
        }
        if !on {
            continue;
        }
        ui.indent(("output-export-fields", kind.field()), |ui| match kind {
            model::ExportKind::Jdf => {
                if let Some(jdf) = &e.jdf {
                    let versions = [
                        (JdfVersion::Jdf17, "panel-output-jdf-17", "jdf"),
                        (JdfVersion::Xjdf21, "panel-output-xjdf-21", "xjdf"),
                        (JdfVersion::Xjdf22, "panel-output-xjdf-22", "xjdf"),
                    ];
                    let labels: Vec<String> = versions.iter().map(|v| cx.t(v.1)).collect();
                    let at = versions
                        .iter()
                        .position(|v| v.0 == jdf.version)
                        .unwrap_or(2);
                    if let Some(i) = select(
                        ui,
                        cx,
                        "jdf_version",
                        "panel-output-jdf-version",
                        &labels,
                        at,
                    ) {
                        // Version and name in one command, so one undo takes back both.
                        let name = model::retarget_extension(
                            jdf.file_name.source(),
                            &["jdf", "xjdf"],
                            versions[i].2,
                        )
                        .unwrap_or_else(|| jdf.file_name.source().to_owned());
                        cx.set(
                            out,
                            "/exports/jdf",
                            json!({ "version": versions[i].0, "file_name": name }),
                        );
                    }
                    export_name(ui, cx, out, "jdf", jdf.file_name.source());
                }
            }
            model::ExportKind::CutData => {
                if let Some(cut) = &e.cut_data {
                    let formats = [
                        (CutDataFormat::PdfLayer, "panel-output-cut-pdf-layer", ""),
                        (CutDataFormat::Dxf, "panel-output-cut-dxf", "dxf"),
                        (CutDataFormat::Svg, "panel-output-cut-svg", "svg"),
                    ];
                    let labels: Vec<String> = formats.iter().map(|f| cx.t(f.1)).collect();
                    let at = formats.iter().position(|f| f.0 == cut.format).unwrap_or(0);
                    if let Some(i) =
                        select(ui, cx, "cut_format", "panel-output-cut-format", &labels, at)
                    {
                        let name = (!formats[i].2.is_empty())
                            .then(|| {
                                model::retarget_extension(
                                    cut.file_name.source(),
                                    &["dxf", "svg"],
                                    formats[i].2,
                                )
                            })
                            .flatten()
                            .unwrap_or_else(|| cut.file_name.source().to_owned());
                        cx.set(
                            out,
                            "/exports/cut_data",
                            json!({ "format": formats[i].0, "file_name": name }),
                        );
                    }
                    if cut.format != CutDataFormat::PdfLayer {
                        export_name(ui, cx, out, "cut_data", cut.file_name.source());
                    }
                }
            }
            model::ExportKind::Report => {
                if let Some(report) = &e.report {
                    export_name(ui, cx, out, "report", report.file_name.source());
                    ui.label(
                        RichText::new(cx.t("panel-output-report-hint"))
                            .size(size::SM)
                            .color(cx.env.t.text_secondary),
                    );
                }
            }
        });
    }
    ui.add_space(space::S1);
    ui.label(
        RichText::new(cx.t("panel-output-exports-more"))
            .size(size::SM)
            .color(cx.env.t.text_secondary),
    );
}

fn export_name(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>, field: &str, current: &str) {
    let label = cx.t("panel-output-export-file-name");
    if let Some(TextEvent::Commit(text)) = TextField::new(
        ("output-export-name", cx.doc.0, field),
        TextKind::Template,
        Some(current),
    )
    .variables(&VARIABLES)
    .read_only(!cx.writable)
    .show(ui, &cx.ctx, &row(&label))
        && spork_expr::Template::parse(&text).is_ok()
        && !text.trim().is_empty()
    {
        cx.set(out, &format!("/exports/{field}/file_name"), json!(text));
    }
}

// --- 5. export ---------------------------------------------------------------------------

fn export(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>) {
    let env = cx.env;
    let running = env.running_export().filter(|task| task.doc == Some(cx.doc));
    ui.horizontal(|ui| {
        if let Some(task) = running {
            // While an export runs the button shows its progress and becomes "Abbrechen".
            let cancel = ui.button(cx.t("panel-output-export-cancel"));
            note_export_button(ui.ctx(), cancel.rect);
            if cancel.clicked() {
                out.push(Out::Cancel(task.id));
            }
            match task.fraction() {
                Some(f) => {
                    ui.add(
                        egui::ProgressBar::new(f)
                            .desired_width(120.0)
                            .show_percentage(),
                    );
                }
                None => {
                    ui.add(egui::Spinner::new());
                }
            }
        } else {
            let before = ui.next_widget_position();
            frame::command_button(ui, env, "file.export", "panel-output-export-button", out);
            let rect = egui::Rect::from_min_max(before, ui.min_rect().right_bottom());
            note_export_button(ui.ctx(), rect);
        }
    });
    let current = env
        .state
        .store_of(cx.doc)
        .map_or(0, SliceStore::highest_revision);
    if let Some(line) = env.export_line {
        // The line is a polite live region: its text changes only when an export begins or
        // ends, so a screen reader says each of them once (11.4 Nr. 8). What changes with the
        // job ("seither geändert", "nächster Export") stands beside it, outside the region.
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(line.text(env.texts));
            ui.ctx().accesskit_node_builder(label.id, |node| {
                node.set_live(egui::accesskit::Live::Polite);
            });
            if matches!(line, model::ExportLine::Done { revision, .. } if current > *revision) {
                ui.colored_label(
                    env.t.text_secondary,
                    format!("· {}", cx.t("panel-output-export-changed-since")),
                );
            }
        });
        match line {
            model::ExportLine::Running { revision, .. } if current > *revision => {
                ui.colored_label(env.t.text_secondary, cx.t("panel-output-export-next-time"));
            }
            model::ExportLine::Failed { error } => {
                ui.collapsing(cx.t("panel-output-export-details"), |ui| {
                    ui.label(crate::shell::chrome::error_text(env.texts, error));
                });
            }
            _ => {}
        }
    }
}

/// Where the export button the user sees is, for the popover of the checks (11.4 Nr. 2).
const EXPORT_BUTTON: &str = "export-button-rect";

/// An export button (the tool bar, the panel Ausgabe) tells where it is.
pub fn note_export_button(ctx: &egui::Context, rect: egui::Rect) {
    ctx.data_mut(|d| d.insert_temp(Id::unique(EXPORT_BUTTON), rect));
}

/// Where the last export button drawn is.
#[must_use]
pub fn export_button(ctx: &egui::Context) -> Option<egui::Rect> {
    ctx.data(|d| d.get_temp(Id::unique(EXPORT_BUTTON)))
}
