// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Passerkorrektur" (`docs/specs/ui/panels-domain.md` 13): the effective correction
//! of the active layout, the export of the registration test sheet, the readings at its points
//! and the correction computed from them, applied to the layout or saved in the press. The
//! readings stay in the panel, per document; they are not part of the job.

pub mod model;

use egui::accesskit::{Live, Role as AccessRole};
use egui::{
    CollapsingHeader, Context, Id, Key, Modifiers, Role, Sense, Ui, UiBuilder, Vec2, WidgetInfo,
};
use spork_geom::DecimalStyle;
use spork_model::layout::{DuplexOffset, Layout, SheetSizeSpec};
use spork_model::library::Press;
use spork_model::{Asset, AssetKind, AssetRef, Job, LayoutId};
use spork_session::{DocId, LibraryLayer, Slice, SliceData, TaskId};

use super::frame;
use crate::commands::invocation::Invocation;
use crate::design::icons::{self, Icon};
use crate::design::tokens::space;
use crate::inspector::fields::{Ctx, DragPhase, NumberEvent, NumberField, NumberKind, Row, Value};
use crate::shell::chrome::{Env, LibraryOp, Out, error_text};
use crate::texts::Texts;

/// The residual in millimetres from which a reading is probably wrong.
const WARN_FROM: f64 = spork_engine::registration::RESIDUAL_WARNING;

/// The actions of the commands `panel.registration.*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegistrationOp {
    /// Export the test sheet.
    ExportTest,
    /// Compute the correction from the readings.
    Calibrate,
    /// Write the computed correction to the sheet setup of the layout.
    ApplyLayout,
    /// Write the computed correction to the press.
    SavePress,
}

/// What the panel keeps per document.
#[derive(Clone, Debug, Default)]
struct Local {
    /// The texts of the readings.
    readings: model::Texts,
    /// The calculation whose answer is shown.
    calibration: Option<model::Calculation>,
    /// What the test sheet of each layout exported in this session was printed with.
    exported: Vec<(LayoutId, model::Printed)>,
    /// The export task of the test sheet.
    export_task: Option<TaskId>,
}

fn local_id(doc: DocId) -> Id {
    Id::unique(("registration", doc.0))
}

fn request_id(doc: DocId) -> Id {
    Id::unique(("registration-request", doc.0))
}

/// Asks the panel to do `op` the next time it is drawn.
pub fn request(ctx: &Context, doc: DocId, op: RegistrationOp) {
    ctx.data_mut(|data| data.insert_temp(request_id(doc), Some(op)));
    ctx.request_repaint();
}

/// The session accepted the export of the test sheet as task `task`, printed with the
/// correction `offset`.
pub fn exported(
    ctx: &Context,
    doc: DocId,
    layout: LayoutId,
    printed: model::Printed,
    task: Option<TaskId>,
) {
    ctx.data_mut(|data| {
        let local = data.get_temp_mut_or_default::<Local>(local_id(doc));
        local.exported.retain(|(of, _)| *of != layout);
        local.exported.push((layout, printed));
        local.export_task = task;
    });
}

/// The press of the layout: the copy of the job if it holds one, else that of the library
/// (`None` while it is on its way).
fn press_of<'a>(env: &'a Env<'_>, job: &'a Job, layout: &Layout) -> Option<&'a Press> {
    let id = layout.sheet.press.as_ref()?;
    if let Some(press) = job.overrides.presses.get(id) {
        return Some(press);
    }
    library_press(env, id).map(|(press, _)| press)
}

fn press_reference(id: &spork_model::AssetId) -> AssetRef {
    AssetRef::new(AssetKind::Press, id.clone())
}

fn library_press<'a>(
    env: &'a Env<'_>,
    id: &spork_model::AssetId,
) -> Option<(&'a Press, LibraryLayer)> {
    match env.state.asset(&press_reference(id))?? {
        (Asset::Press(press), layer) => Some((press, *layer)),
        _ => None,
    }
}

/// The correction in effect for `layout`, as the panel shows it and the test sheet is printed.
#[must_use]
pub fn effective_of(env: &Env<'_>, job: &Job, layout: LayoutId) -> Option<DuplexOffset> {
    let layout = job.layouts.iter().find(|l| l.id == layout)?;
    let press = press_of(env, job, layout).and_then(|p| p.back_registration);
    Some(model::effective(layout.sheet.back_registration, press).1)
}

struct Cx<'a> {
    env: &'a Env<'a>,
    doc: DocId,
    job: &'a Job,
    layout: &'a Layout,
    revision: u64,
    style: DecimalStyle,
}

impl Cx<'_> {
    fn t(&self, key: &str) -> String {
        self.env.texts.get(key)
    }

    /// The six values as name and text.
    fn values(&self, offset: DuplexOffset) -> [(String, String); 6] {
        let unit = frame::display_unit(&self.env.state.settings);
        let length = |l: spork_geom::Length| {
            format!(
                "{} {}",
                frame::length_text(l.to_pt(), unit, self.style),
                frame::unit_name(unit)
            )
        };
        let number =
            |v: f64, places| crate::inspector::units::display_number(v, places, self.style);
        [
            ("panel-registration-dx", length(offset.dx)),
            ("panel-registration-dy", length(offset.dy)),
            (
                "panel-registration-rotation",
                format!("{}°", number(offset.rotation, 3)),
            ),
            ("panel-registration-scale-x", number(offset.scale_x, 5)),
            ("panel-registration-scale-y", number(offset.scale_y, 5)),
            ("panel-registration-shear", number(offset.shear, 5)),
        ]
        .map(|(key, value)| (self.t(key), value))
    }
}

fn layout_of<'a>(env: &Env<'_>, doc: DocId, job: &'a Job) -> Option<&'a Layout> {
    let id = env.state.view(doc)?.active_layout?;
    job.layouts.iter().find(|l| l.id == id)
}

/// The panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        frame::note(ui, env, "ui-no-document");
        return;
    };
    let ctx = ui.ctx().clone();
    frame::want(&ctx, doc, [Slice::Job, Slice::Imposed { layout: None }]);
    let Some(store) = env.state.store_of(doc) else {
        frame::note(ui, env, "panel-registration-loading");
        return;
    };
    let Some((job, revision)) = frame::job_of(store) else {
        frame::note(ui, env, "panel-registration-loading");
        return;
    };
    let Some(layout) = layout_of(env, doc, job) else {
        frame::note(ui, env, "panel-registration-no-layout");
        return;
    };
    let cx = Cx {
        env,
        doc,
        job,
        layout,
        revision,
        style: frame::decimal_style(env.texts),
    };
    // The press of the library: read once, and again after the library changed.
    if let Some(id) = &layout.sheet.press {
        let reference = press_reference(id);
        if env.state.asset(&reference).is_none() {
            out.push(Out::Library(LibraryOp::Load(reference)));
        }
    }
    let mut local: Local = ctx.data(|d| d.get_temp(local_id(doc))).unwrap_or_default();
    let op: Option<RegistrationOp> = ctx
        .data_mut(|d| d.remove_temp::<Option<RegistrationOp>>(request_id(doc)))
        .flatten();
    ui.scope_builder(
        UiBuilder::new()
            .accessibility_role(Role::Group)
            .accessibility_label(cx.t("panel-registration-title")),
        |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("registration-scroll", doc.0))
                .auto_shrink([false, false])
                .show(ui, |ui| body(ui, &cx, &mut local, op, out));
        },
    );
    ctx.data_mut(|d| d.insert_temp(local_id(doc), local));
}

fn heading(ui: &mut Ui, cx: &Cx<'_>, key: &str) {
    ui.add_space(space::S3);
    ui.strong(cx.t(key));
}

fn body(
    ui: &mut Ui,
    cx: &Cx<'_>,
    local: &mut Local,
    op: Option<RegistrationOp>,
    out: &mut Vec<Out>,
) {
    // `Ctrl+Enter` computes while the keyboard is in the panel.
    let area = ui.clip_rect();
    let background = ui.interact(
        area,
        Id::unique(("registration-panel", cx.doc.0)),
        Sense::click(),
    );
    if background.clicked() {
        background.request_focus();
    }
    let title = cx.t("panel-registration-title");
    background.widget_info(|| WidgetInfo::labeled(Role::Unknown, true, &title));
    // A reading has the keyboard even when it is scrolled out of sight.
    let focused = ui.memory(egui::Memory::focused).is_some_and(|id| {
        id == background.id
            || model::POINTS
                .iter()
                .any(|(_, letter)| ["x", "y"].iter().any(|a| id == reading_id(cx, letter, a)))
            || ui
                .ctx()
                .read_response(id)
                .is_some_and(|r| r.layer_id == ui.layer_id() && area.contains(r.rect.center()))
    });
    let enter = focused && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));

    let press = press_of(cx.env, cx.job, cx.layout);
    let sheet = cx.layout.sheet.back_registration;
    let (source, offset) = model::effective(sheet, press.and_then(|p| p.back_registration));

    heading(ui, cx, "panel-registration-step-effective");
    let name = cx.t(source.key());
    let line = cx
        .env
        .texts
        .fmt("panel-registration-source", &[("source", &name)]);
    ui.label(line);
    values_grid(ui, cx, "registration-effective", offset);
    if !model::has_own_back(cx.layout.sheet.work_style) {
        ui.colored_label(cx.env.t.warning, cx.t("panel-registration-simplex"));
    }
    advanced(ui, cx, out);

    let Some(press_id) = cx.layout.sheet.press.as_ref() else {
        ui.add_space(space::S3);
        ui.label(cx.t("panel-registration-no-press"));
        return;
    };

    // The computed correction of this layout.
    let now = model::Printed::of(cx.job, cx.layout, press);
    let calculation = local
        .calibration
        .as_ref()
        .filter(|c| c.belongs_to(cx.layout.id, Some(press_id)));
    let answer = calculation.and_then(|c| cx.env.state.calibrations.get(&(cx.doc, c.ticket)));
    // A result for a sheet printed with another correction would be applied twice.
    let stale = calculation.is_some_and(|c| c.stale(&now));
    let computed = answer
        .and_then(|a| a.as_ref().ok())
        .copied()
        .filter(|_| !stale);

    // Step 2: the test sheet.
    heading(ui, cx, "panel-registration-step-test");
    test_sheet(ui, cx, local, press_id, press);
    let export = ui.button(cx.t("panel-registration-export")).clicked();
    if export {
        out.push(Out::Run(Invocation::new("panel.registration.export_test")));
    }
    if op == Some(RegistrationOp::ExportTest) {
        out.push(Out::PickRegistrationSheet {
            doc: cx.doc,
            layout: cx.layout.id,
        });
    }
    ui.colored_label(
        cx.env.t.text_secondary,
        cx.t("panel-registration-instructions"),
    );
    let exported_other = local
        .exported
        .iter()
        .any(|(layout, printed)| *layout == cx.layout.id && *printed != now);
    if exported_other || stale {
        warning(ui, cx, "panel-registration-changed");
    }

    // Step 3: the readings.
    heading(ui, cx, "panel-registration-step-readings");
    if readings(ui, cx, local) {
        local.calibration = None;
    }
    // The session computes against the correction in effect now; readings from a sheet printed
    // with another one would give a wrong result.
    let ready = if exported_other {
        Err(model::NotReady::Reprint)
    } else {
        model::ready(&local.readings, cx.style)
    };
    let button = egui::Button::new(cx.t("panel-registration-calculate"));
    let mut response = ui.add_enabled(ready.is_ok(), button);
    if let Err(why) = ready {
        let why = cx.t(why.key());
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(why.clone()));
        response = response.on_disabled_hover_text(why.clone());
        ui.colored_label(cx.env.t.text_secondary, why);
    }
    if response.clicked() || (enter && ready.is_ok()) {
        out.push(Out::Run(Invocation::new("panel.registration.calibrate")));
    }
    if op == Some(RegistrationOp::Calibrate) && ready.is_ok() {
        let ticket = ui.ctx().data_mut(|d| {
            let next = d.get_temp_mut_or_default::<u64>(Id::unique("registration-ticket"));
            *next += 1;
            *next
        });
        // The session computes against the correction in effect now, which is also the one
        // the measured sheet was printed with (see `ready`).
        let basis = now.clone();
        local.calibration = Some(model::Calculation {
            layout: cx.layout.id,
            ticket,
            press: Some(press_id.clone()),
            basis,
        });
        out.push(Out::Calibrate {
            doc: cx.doc,
            layout: cx.layout.id,
            readings: model::readings(&local.readings, cx.style),
            ticket,
        });
    }

    // Step 4: the result.
    heading(ui, cx, "panel-registration-step-result");
    result(ui, cx, answer);
    let writable = frame::writable(cx.env);
    let apply = egui::Button::new(cx.t("panel-registration-apply"));
    if ui
        .add_enabled(computed.is_some() && writable, apply)
        .clicked()
    {
        out.push(Out::Run(Invocation::new("panel.registration.apply_layout")));
    }
    let in_library = library_press(cx.env, press_id);
    let save = egui::Button::new(cx.t("panel-registration-save-press"));
    if ui
        .add_enabled(computed.is_some() && in_library.is_some(), save)
        .clicked()
    {
        out.push(Out::Run(Invocation::new("panel.registration.save_press")));
    }
    if in_library.is_some_and(|(_, layer)| layer != LibraryLayer::User) {
        ui.colored_label(
            cx.env.t.text_secondary,
            cx.t("panel-registration-user-copy"),
        );
    }
    let job_copy = cx.job.overrides.presses.contains_key(press_id);
    if job_copy && in_library.is_some() {
        ui.colored_label(cx.env.t.text_secondary, cx.t("panel-registration-job-copy"));
    }
    match (op, computed) {
        (Some(RegistrationOp::ApplyLayout), Some((offset, _))) if writable => {
            out.push(Out::Chain(model::apply(
                cx.doc,
                cx.layout.id,
                offset,
                cx.revision,
            )));
        }
        (Some(RegistrationOp::SavePress), Some((offset, _))) => {
            if let Some((press, layer)) = in_library {
                let mut next = press.clone();
                next.back_registration = Some(offset);
                out.push(Out::SaveRegistrationPress {
                    asset: Box::new(Asset::Press(next)),
                    previous: Box::new(Asset::Press(press.clone())),
                    layer,
                    job_copy,
                });
            }
        }
        _ => {}
    }
}

fn values_grid(ui: &mut Ui, cx: &Cx<'_>, salt: &str, offset: DuplexOffset) {
    egui::Grid::new((salt, cx.doc.0))
        .num_columns(2)
        .show(ui, |ui| {
            for (name, value) in cx.values(offset) {
                ui.colored_label(cx.env.t.text_secondary, &name);
                let label = ui.label(&value);
                let spoken = format!("{name}: {value}");
                label.widget_info(|| WidgetInfo::labeled(Role::Label, true, &spoken));
                ui.end_row();
            }
        });
}

/// The six values of the sheet setup, editable, and "Remove".
fn advanced(ui: &mut Ui, cx: &Cx<'_>, out: &mut Vec<Out>) {
    let own = cx.layout.sheet.back_registration;
    // Empty fields: the press applies. The first input starts from no correction.
    let shown = own.unwrap_or_default();
    let writable = frame::writable(cx.env);
    CollapsingHeader::new(cx.t("panel-registration-advanced"))
        .id_salt(("registration-advanced", cx.doc.0))
        .show(ui, |ui| {
            let fields = Ctx::new(cx.env.texts);
            let unit = frame::display_unit(&cx.env.state.settings);
            let mut next = None;
            let field = |ui: &mut Ui, key: &str, kind: NumberKind, value: Value| {
                let label = cx.env.texts.get(&format!("field-layout-sheet-{key}"));
                let row = Row {
                    label: &label,
                    ..Row::default()
                };
                let salt = ("registration-field", cx.doc.0, cx.layout.id, key.to_owned());
                let event = NumberField::new(salt, kind, own.map(|_| value))
                    .read_only(!writable)
                    .show(ui, &fields, &row)?;
                match event {
                    NumberEvent::Commit(v) | NumberEvent::Step { value: v, .. } => Some(v),
                    NumberEvent::Drag {
                        phase: DragPhase::End,
                        value: v,
                    } => Some(v),
                    NumberEvent::Drag { .. } => None,
                }
            };
            let number = |decimals| NumberKind::Number {
                decimals,
                range: None,
            };
            let length = NumberKind::Length(unit);
            if let Some(Value::Length(v)) =
                field(ui, "back_registration-dx", length, Value::Length(shown.dx))
            {
                next = Some(DuplexOffset { dx: v, ..shown });
            }
            if let Some(Value::Length(v)) =
                field(ui, "back_registration-dy", length, Value::Length(shown.dy))
            {
                next = Some(DuplexOffset { dy: v, ..shown });
            }
            if let Some(Value::Number(v)) = field(
                ui,
                "back_registration-rotation",
                number(3),
                Value::Number(shown.rotation),
            ) {
                next = Some(DuplexOffset {
                    rotation: v,
                    ..shown
                });
            }
            if let Some(Value::Number(v)) = field(
                ui,
                "back_registration-scale_x",
                number(5),
                Value::Number(shown.scale_x),
            ) {
                next = Some(DuplexOffset {
                    scale_x: v,
                    ..shown
                });
            }
            if let Some(Value::Number(v)) = field(
                ui,
                "back_registration-scale_y",
                number(5),
                Value::Number(shown.scale_y),
            ) {
                next = Some(DuplexOffset {
                    scale_y: v,
                    ..shown
                });
            }
            if let Some(Value::Number(v)) = field(
                ui,
                "back_registration-shear",
                number(5),
                Value::Number(shown.shear),
            ) {
                next = Some(DuplexOffset { shear: v, ..shown });
            }
            if let Some(next) = next {
                out.push(Out::Request(Box::new(model::set_direct(
                    cx.doc,
                    cx.layout.id,
                    Some(next),
                    cx.revision,
                ))));
            }
            let remove = egui::Button::new(cx.t("panel-registration-remove"));
            if ui.add_enabled(writable && own.is_some(), remove).clicked() {
                out.push(Out::Request(Box::new(model::set_direct(
                    cx.doc,
                    cx.layout.id,
                    None,
                    cx.revision,
                ))));
            }
        });
}

/// Press and sheet size of the test sheet, and the error of its export.
fn test_sheet(
    ui: &mut Ui,
    cx: &Cx<'_>,
    local: &Local,
    press_id: &spork_model::AssetId,
    press: Option<&Press>,
) {
    // A copy in the job keeps its name; the library's is shown in the interface language.
    let name = press.map_or_else(
        || press_id.to_string(),
        |p| match library_press(cx.env, press_id) {
            Some((_, layer)) if !cx.job.overrides.presses.contains_key(press_id) => {
                cx.env.texts.library_name(layer, press_id.as_str(), &p.name)
            }
            _ => p.name.clone(),
        },
    );
    ui.label(
        cx.env
            .texts
            .fmt("panel-registration-press", &[("name", &name)]),
    );
    let size = match &cx.layout.sheet.sheet_size {
        SheetSizeSpec::Fixed { size } => Some((size.w.to_pt(), size.h.to_pt())),
        SheetSizeSpec::FromLayout { .. } => sheet_of(ui.ctx(), cx),
    };
    if let Some((w, h)) = size {
        let size = frame::size_text(cx.env, w, h);
        ui.label(
            cx.env
                .texts
                .fmt("panel-registration-sheet", &[("size", &size)]),
        );
    }
    let failed = local
        .export_task
        .and_then(|id| cx.env.state.tasks.get(id))
        .and_then(|task| match &task.status {
            crate::session::TaskStatus::Failed(error) => Some(error),
            _ => None,
        });
    if let Some(error) = failed {
        ui.colored_label(cx.env.t.danger, error_text(cx.env.texts, error));
    }
}

/// The paper of the first sheet of a layout whose size follows the layout.
fn sheet_of(ctx: &Context, cx: &Cx<'_>) -> Option<(f64, f64)> {
    let store = cx.env.state.store_of(cx.doc)?;
    frame::sheets_of(store)?
        .iter()
        .find(|s| s.id.layout == cx.layout.id)?;
    let slice = Slice::Sheet {
        layout: cx.layout.id,
        index: 0,
    };
    frame::want(ctx, cx.doc, [slice.clone()]);
    match store.get(&slice)?.data.as_ref()? {
        SliceData::Sheet { sheet, .. } => {
            Some((sheet.paper_rect.width(), sheet.paper_rect.height()))
        }
        _ => None,
    }
}

/// The id of the field of a reading.
fn reading_id(cx: &Cx<'_>, point: &str, axis: &str) -> Id {
    Id::unique(("reading", cx.doc.0, point, axis))
}

/// The table of the readings next to the diagram of the points. Returns whether a text changed.
fn readings(ui: &mut Ui, cx: &Cx<'_>, local: &mut Local) -> bool {
    let mut changed = false;
    ui.colored_label(cx.env.t.text_secondary, cx.t("panel-registration-signs"));
    ui.horizontal_wrapped(|ui| {
        egui::Grid::new(("registration-readings", cx.doc.0))
            .num_columns(3)
            .striped(true)
            .show(ui, |ui| {
                for key in [
                    "panel-registration-col-point",
                    "panel-registration-col-x",
                    "panel-registration-col-y",
                ] {
                    ui.colored_label(cx.env.t.text_secondary, cx.t(key));
                }
                ui.end_row();
                for ((_, letter), texts) in model::POINTS.iter().zip(&mut local.readings) {
                    ui.label(*letter);
                    for (axis, text) in ["x", "y"].into_iter().zip(texts) {
                        let name = cx.env.texts.fmt(
                            &format!("panel-registration-field-{axis}"),
                            &[("point", letter)],
                        );
                        let bad = model::value(text, cx.style).is_err();
                        let mut edit = egui::TextEdit::singleline(text)
                            .id(reading_id(cx, letter, axis))
                            .desired_width(70.0);
                        if bad {
                            edit = edit.text_color(cx.env.t.danger);
                        }
                        let response = ui.add(edit);
                        ui.ctx().accesskit_node_builder(response.id, |node| {
                            node.set_label(name.clone());
                        });
                        changed |= response.changed();
                    }
                    ui.end_row();
                }
            });
        diagram(ui, cx);
    });
    changed
}

/// The sheet with its five points.
fn diagram(ui: &mut Ui, cx: &Cx<'_>) {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(110.0, 140.0), Sense::hover());
    let label = cx.t("panel-registration-diagram");
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, &label));
    let painter = ui.painter();
    let stroke = egui::Stroke::new(1.0, cx.env.t.text_secondary);
    painter.rect_stroke(rect, 2.0, stroke, egui::StrokeKind::Inside);
    for (letter, x, y) in [
        ("A", 0.18, 0.15),
        ("B", 0.82, 0.15),
        ("C", 0.82, 0.85),
        ("D", 0.18, 0.85),
        ("E", 0.5, 0.5),
    ] {
        let at = rect.min + Vec2::new(rect.width() * x, rect.height() * y);
        painter.circle_filled(at, 2.5, cx.env.t.text_primary);
        painter.text(
            at + Vec2::new(0.0, -4.0),
            egui::Align2::CENTER_BOTTOM,
            letter,
            egui::FontId::proportional(crate::design::tokens::size::MD),
            cx.env.t.text_primary,
        );
    }
}

/// A warning with its icon.
fn warning(ui: &mut Ui, cx: &Cx<'_>, key: &str) {
    let text = cx.t(key);
    let response = ui
        .horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
            icons::paint(ui.painter(), rect, Icon::Warning, cx.env.t.warning);
            ui.add(egui::Label::new(egui::RichText::new(&text).color(cx.env.t.warning)).wrap())
        })
        .inner;
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_role(AccessRole::Note);
        node.set_label(text.clone());
    });
}

/// The computed correction and the residual, as a polite live region.
fn result(
    ui: &mut Ui,
    cx: &Cx<'_>,
    answer: Option<&Result<(DuplexOffset, f64), spork_session::RpcError>>,
) {
    let response = ui.scope(|ui| match answer {
        None => {
            ui.label("–");
        }
        Some(Err(error)) => {
            ui.colored_label(cx.env.t.danger, calibration_error(cx.env.texts, error));
        }
        Some(Ok((offset, residual))) => {
            values_grid(ui, cx, "registration-result", *offset);
            let text = format!(
                "{} mm",
                crate::inspector::units::display_number(*residual, 2, cx.style)
            );
            ui.label(
                cx.env
                    .texts
                    .fmt("panel-registration-residual", &[("value", &text)]),
            );
            if *residual >= WARN_FROM {
                warning(ui, cx, "panel-registration-residual-warning");
            }
        }
    });
    ui.ctx()
        .accesskit_node_builder(response.response.id, |node| node.set_live(Live::Polite));
}

fn calibration_error(texts: &Texts, error: &spork_session::RpcError) -> String {
    match error.code.as_str() {
        "too-few-readings" | "degenerate" => texts.get("panel-registration-invalid"),
        _ => error_text(texts, error),
    }
}
