// SPDX-License-Identifier: GPL-3.0-or-later

//! The template gallery: the tab Vorlagen of the Bibliothek panel (`panels-core.md` 7.4). A card
//! for each template of the library; the chosen one shows the form of its parameters. In the
//! mode "Neu" the form takes files as well and makes a new job (`new_from_template`); in the mode
//! "Anwenden" it applies the template to the active job (`instantiate_template`, then
//! `replace_job` in one step of the history).

use egui::{Frame, Id, Margin, RichText, Role, Sense, Stroke, Ui, WidgetInfo, vec2};
use spork_model::AssetId;
use spork_model::library::{ParamKind, TemplateParameter};
use spork_session::TemplateInfo;

use super::templates::{self, FormField, Input};
use super::{frame, layer_text};
use crate::design::icons::{self, Icon};
use crate::design::tokens::{radius, size, space};
use crate::session::TaskStatus;
use crate::session::TemplateRun;
use crate::shell::chrome::{Env, Out, TemplateOp, error_text};

/// What the gallery keeps between frames.
#[derive(Clone, Debug, Default)]
pub(super) struct Gallery {
    /// The gallery applies the template to the active job ("Anwenden"); else it makes a new one.
    pub apply: bool,
    /// The chosen template.
    chosen: Option<AssetId>,
    /// The form of the chosen template.
    form: Vec<FormField>,
    /// The parameters the form was made from: a new definition under the same id makes it anew.
    defined: Vec<TemplateParameter>,
    /// The files of a new job.
    files: Vec<String>,
    /// The path typed into the field for files.
    path: String,
    /// Why the last action failed, shown at the form.
    error: Option<String>,
    /// What the last action did.
    note: Option<String>,
    /// The action on its way.
    waiting: Option<u64>,
}

fn gallery_id() -> Id {
    Id::unique("library-gallery")
}

/// Shows the gallery in a mode the next time it is drawn (the commands open it).
pub(super) fn set_mode(ctx: &egui::Context, apply: bool) {
    let mut gallery: Gallery = ctx.data(|d| d.get_temp(gallery_id())).unwrap_or_default();
    gallery.apply = apply;
    ctx.data_mut(|d| d.insert_temp(gallery_id(), gallery));
}

/// Chooses the template `id`; its form is made once the list of templates has it.
pub(super) fn preselect(ctx: &egui::Context, id: &AssetId) {
    let mut gallery: Gallery = ctx.data(|d| d.get_temp(gallery_id())).unwrap_or_default();
    gallery.chosen = Some(id.clone());
    gallery.form.clear();
    gallery.defined.clear();
    gallery.error = None;
    gallery.note = None;
    ctx.data_mut(|d| d.insert_temp(gallery_id(), gallery));
}

/// Whether the gallery is in the mode "Apply".
#[cfg(test)]
pub(crate) fn applies(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<Gallery>(gallery_id()))
        .is_some_and(|gallery| gallery.apply)
}

/// The gallery.
pub(super) fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let ctx = ui.ctx().clone();
    let mut gallery: Gallery = ctx.data(|d| d.get_temp(gallery_id())).unwrap_or_default();
    let Some(items) = env.state.templates.as_deref() else {
        out.push(Out::LoadTemplates);
        super::note(ui, env, &env.texts.get("panel-library-loading"));
        return;
    };
    follow(env, &mut gallery);
    reconcile(&mut gallery, items);
    let area = ui.max_rect();
    mode_row(ui, env, &mut gallery);
    ui.separator();
    if items.is_empty() {
        super::note(ui, env, &env.texts.get("panel-gallery-empty"));
    }
    egui::ScrollArea::vertical()
        .id_salt("library-gallery")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for item in items {
                card(ui, env, item, &mut gallery);
            }
            ui.add_space(space::S3);
            form(ui, env, items, &mut gallery, out);
        });
    // Files dropped on the gallery are for a new job; on a card they choose it as well.
    if let Some((files, _)) = frame::dropped_sources(ui, area) {
        gallery.apply = false;
        for file in files {
            if !gallery.files.contains(&file) {
                gallery.files.push(file);
            }
        }
    }
    ctx.data_mut(|d| d.insert_temp(gallery_id(), gallery));
}

/// Keeps the form in step with the list: a template that is gone leaves it, one whose parameters
/// changed under the same id gets its form anew.
fn reconcile(gallery: &mut Gallery, items: &[TemplateInfo]) {
    let Some(id) = &gallery.chosen else {
        return;
    };
    match items.iter().find(|t| &t.id == id) {
        None => {
            gallery.chosen = None;
            gallery.form.clear();
            gallery.defined.clear();
        }
        Some(item) if item.parameters != gallery.defined => {
            gallery.form = templates::form(&item.parameters);
            gallery.defined = item.parameters.clone();
        }
        Some(_) => {}
    }
}

/// Follows the action on its way: a refusal goes to the form, a success clears it.
fn follow(env: &Env<'_>, gallery: &mut Gallery) {
    let Some(ticket) = gallery.waiting else {
        return;
    };
    let texts = env.texts;
    match env.state.template_runs.get(&ticket) {
        None => {}
        Some(TemplateRun::Failed(error)) => {
            gallery.waiting = None;
            gallery.error = Some(refusal(env, error));
        }
        Some(TemplateRun::Done(_)) => {
            gallery.waiting = None;
            gallery.note = Some(texts.get("panel-gallery-applied"));
        }
        Some(TemplateRun::Started(task)) => {
            match outcome(env.state.tasks.get(*task).map(|t| &t.status)) {
                Outcome::Running => {}
                Outcome::Created => {
                    gallery.waiting = None;
                    gallery.files.clear();
                    gallery.note = Some(texts.get("panel-gallery-created"));
                }
                Outcome::Failed(error) => {
                    gallery.waiting = None;
                    gallery.error = Some(refusal(env, error));
                }
                Outcome::Over => gallery.waiting = None,
            }
        }
    }
}

/// Where the task of a new job stands.
#[derive(Debug, PartialEq)]
enum Outcome<'a> {
    Running,
    Created,
    Failed(&'a spork_session::RpcError),
    /// Cancelled, or taken off the list of tasks (only a finished task is) before the gallery
    /// saw how it ended: the gallery waits no longer.
    Over,
}

fn outcome(status: Option<&TaskStatus>) -> Outcome<'_> {
    match status {
        Some(TaskStatus::Running) => Outcome::Running,
        Some(TaskStatus::Done { .. }) => Outcome::Created,
        Some(TaskStatus::Failed(error)) => Outcome::Failed(error),
        Some(TaskStatus::Cancelled) | None => Outcome::Over,
    }
}

/// The text of a refusal: what the code means, and what the session says about it.
fn refusal(env: &Env<'_>, error: &spork_session::RpcError) -> String {
    let text = error_text(env.texts, error);
    if error.message.is_empty() {
        text
    } else {
        format!("{text} ({})", error.message)
    }
}

/// "Neu" or "Anwenden".
fn mode_row(ui: &mut Ui, env: &Env<'_>, gallery: &mut Gallery) {
    let texts = env.texts;
    let can_apply = env.active.is_some() && frame::writable(env);
    ui.horizontal(|ui| {
        let new = texts.get("panel-gallery-mode-new");
        if ui
            .add(egui::Button::selectable(!gallery.apply, &new))
            .clicked()
        {
            gallery.apply = false;
            gallery.error = None;
        }
        let apply = texts.get("panel-gallery-mode-apply");
        let response = ui.add_enabled(can_apply, egui::Button::selectable(gallery.apply, &apply));
        if response.clicked() {
            gallery.apply = true;
            gallery.error = None;
        }
        response.on_disabled_hover_text(texts.get("panel-library-no-job"));
    });
    if gallery.apply && !can_apply {
        gallery.apply = false;
    }
}

/// A card: pictogram, name, layer, the number of parameters and "plant automatisch".
fn card(ui: &mut Ui, env: &Env<'_>, item: &TemplateInfo, gallery: &mut Gallery) {
    let texts = env.texts;
    let chosen = gallery.chosen.as_ref() == Some(&item.id);
    let name = texts.library_name(item.layer, item.id.as_str(), &item.name);
    let stroke = if chosen {
        Stroke::new(1.5, env.t.accent)
    } else {
        Stroke::new(1.0, env.t.border)
    };
    let count = texts.fmt(
        "panel-gallery-parameters",
        &[("n", &item.parameters.len().to_string())],
    );
    let inner = Frame::new()
        .stroke(stroke)
        .corner_radius(radius::FIELD)
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                icons::paint(ui.painter(), rect, Icon::Assign, env.t.text_secondary);
                ui.vertical(|ui| {
                    ui.label(RichText::new(&name).strong());
                    ui.horizontal_wrapped(|ui| {
                        let small = |text: String| {
                            RichText::new(text)
                                .size(size::XS)
                                .color(env.t.text_secondary)
                        };
                        ui.label(small(layer_text(env, item.layer)));
                        ui.label(small(count.clone()));
                        if item.auto_layout {
                            ui.label(
                                RichText::new(texts.get("panel-gallery-auto-layout"))
                                    .size(size::XS)
                                    .color(env.t.accent),
                            );
                        }
                    });
                });
            });
        });
    let response = ui.interact(
        inner.response.rect,
        Id::unique(("gallery-card", item.id.as_str())),
        Sense::click(),
    );
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, chosen, &name));
    if response.clicked() && !chosen {
        choose(gallery, item);
    }
    // A PDF dropped on a card makes a new job from it.
    if let Some((files, _)) = frame::dropped_sources(ui, inner.response.rect) {
        choose(gallery, item);
        gallery.apply = false;
        gallery.files = files;
    }
    ui.add_space(space::S1);
}

fn choose(gallery: &mut Gallery, item: &TemplateInfo) {
    gallery.chosen = Some(item.id.clone());
    gallery.form = templates::form(&item.parameters);
    gallery.defined = item.parameters.clone();
    gallery.error = None;
    gallery.note = None;
}

/// The form of the chosen template, the files of a new job and the button.
fn form(
    ui: &mut Ui,
    env: &Env<'_>,
    items: &[TemplateInfo],
    gallery: &mut Gallery,
    out: &mut Vec<Out>,
) {
    let texts = env.texts;
    let Some(item) = gallery
        .chosen
        .as_ref()
        .and_then(|id| items.iter().find(|t| &t.id == id))
    else {
        super::note(ui, env, &texts.get("panel-gallery-choose"));
        return;
    };
    let busy = gallery.waiting.is_some();
    let name = texts.library_name(item.layer, item.id.as_str(), &item.name);
    ui.label(RichText::new(name).strong());
    ui.add_enabled_ui(!busy, |ui| {
        egui::Grid::new("gallery-form")
            .num_columns(2)
            .show(ui, |ui| {
                for field in &mut gallery.form {
                    let label = ui.label(RichText::new(&field.label).size(size::SM));
                    input(ui, field, label.id);
                    ui.end_row();
                }
            });
        if !gallery.apply {
            files(ui, env, gallery);
        }
    });
    if let Some(error) = &gallery.error {
        ui.colored_label(env.t.danger, error);
    }
    if let Some(note) = &gallery.note {
        ui.colored_label(env.t.text_secondary, note);
    }
    let (key, enabled) = if gallery.apply {
        (
            "panel-gallery-apply",
            env.active.is_some() && frame::writable(env),
        )
    } else {
        ("panel-gallery-create", true)
    };
    let go = ui
        .add_enabled(enabled && !busy, egui::Button::new(texts.get(key)))
        .clicked();
    if busy {
        ui.colored_label(env.t.text_secondary, texts.get("panel-gallery-busy"));
    }
    if !go {
        return;
    }
    let params = match templates::values(&gallery.form) {
        Ok(params) => params,
        Err((name, why)) => {
            let label = gallery
                .form
                .iter()
                .find(|f| f.name == name)
                .map_or(name.clone(), |f| f.label.clone());
            gallery.error =
                Some(texts.fmt(why.key(), &[("field", &label), ("limit", why.limit())]));
            return;
        }
    };
    let ticket = templates::ticket();
    let op = match (gallery.apply, env.active) {
        (true, Some(doc)) => TemplateOp::Apply {
            doc,
            template: item.id.clone(),
            params,
            ticket,
        },
        (true, None) => return,
        (false, _) => TemplateOp::New {
            template: item.id.clone(),
            params,
            files: gallery.files.clone(),
            ticket,
        },
    };
    out.push(Out::Template(op));
    gallery.waiting = Some(ticket);
    gallery.error = None;
    gallery.note = None;
}

/// The input of one value, by its kind.
fn input(ui: &mut Ui, field: &mut FormField, label: Id) {
    match &mut field.input {
        Input::Switch(on) => {
            ui.checkbox(on, "").labelled_by(label);
        }
        Input::Choice(at) => {
            let shown = field
                .choices
                .get(*at)
                .map(templates::choice_text)
                .unwrap_or_default();
            egui::ComboBox::from_id_salt(("gallery-choice", field.name.as_str()))
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for (n, choice) in field.choices.iter().enumerate() {
                        ui.selectable_value(at, n, templates::choice_text(choice));
                    }
                })
                .response
                .labelled_by(label);
        }
        Input::Text(text) => {
            let hint = match field.kind {
                ParamKind::Length => "3mm",
                ParamKind::Asset => "id",
                _ => "",
            };
            ui.add(
                egui::TextEdit::singleline(text)
                    .desired_width(160.0)
                    .hint_text(hint),
            )
            .labelled_by(label);
        }
    }
}

/// The files of a new job: dropped on the gallery or typed.
fn files(ui: &mut Ui, env: &Env<'_>, gallery: &mut Gallery) {
    let texts = env.texts;
    ui.label(RichText::new(texts.get("panel-gallery-files")).size(size::SM));
    let mut gone = None;
    for (n, file) in gallery.files.iter().enumerate() {
        ui.horizontal(|ui| {
            let name = std::path::Path::new(file)
                .file_name()
                .map_or_else(|| file.clone(), |n| n.to_string_lossy().into_owned());
            ui.label(RichText::new(name).size(size::SM))
                .on_hover_text(file);
            let remove = texts.fmt("panel-gallery-remove-file", &[("file", file)]);
            if ui.small_button("×").on_hover_text(&remove).clicked() {
                gone = Some(n);
            }
        });
    }
    if let Some(n) = gone {
        gallery.files.remove(n);
    }
    ui.horizontal(|ui| {
        let field = ui.add(
            egui::TextEdit::singleline(&mut gallery.path)
                .desired_width(200.0)
                .hint_text(texts.get("panel-gallery-path-hint")),
        );
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let path = gallery.path.trim().to_owned();
        let add = ui
            .add_enabled(
                !path.is_empty(),
                egui::Button::new(texts.get("panel-gallery-add-file")),
            )
            .clicked();
        if (add || enter) && !path.is_empty() {
            if !gallery.files.contains(&path) {
                gallery.files.push(path);
            }
            gallery.path.clear();
        }
    });
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use spork_model::library::{ParamKind, TemplateParameter};
    use spork_model::{AssetId, EntityPath, PropertyPath};
    use spork_session::{LibraryLayer, TemplateInfo};

    use super::{Gallery, Outcome, choose, outcome, reconcile};
    use crate::session::TaskStatus;

    #[test]
    fn a_task_taken_off_the_list_ends_the_wait() {
        assert_eq!(outcome(Some(&TaskStatus::Running)), Outcome::Running);
        assert_eq!(outcome(None), Outcome::Over);
        assert_eq!(outcome(Some(&TaskStatus::Cancelled)), Outcome::Over);
    }

    fn parameter(name: &str) -> TemplateParameter {
        TemplateParameter {
            name: name.into(),
            label: name.into(),
            kind: ParamKind::Length,
            default: json!("3mm"),
            min: None,
            max: None,
            choices: Vec::new(),
            bindings: vec![PropertyPath {
                target: EntityPath::Job,
                pointer: "/bleed".into(),
            }],
        }
    }

    fn info(parameters: Vec<TemplateParameter>) -> TemplateInfo {
        TemplateInfo {
            id: AssetId::new("template.mine").unwrap(),
            name: "Mine".into(),
            layer: LibraryLayer::User,
            parameters,
            auto_layout: false,
        }
    }

    #[test]
    fn a_new_definition_under_the_same_id_makes_the_form_anew() {
        let mut gallery = Gallery::default();
        choose(&mut gallery, &info(vec![parameter("old")]));
        assert_eq!(gallery.form[0].name, "old");
        let saved = [info(vec![parameter("new")])];
        reconcile(&mut gallery, &saved);
        assert_eq!(gallery.form.len(), 1);
        assert_eq!(gallery.form[0].name, "new");
        // The same definition keeps what was typed.
        gallery.form[0].input = super::Input::Text("5mm".into());
        reconcile(&mut gallery, &saved);
        assert_eq!(gallery.form[0].input, super::Input::Text("5mm".into()));
        // A template that is gone leaves the form.
        reconcile(&mut gallery, &[]);
        assert!(gallery.chosen.is_none() && gallery.form.is_empty());
    }
}
