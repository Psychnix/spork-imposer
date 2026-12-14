// SPDX-License-Identifier: GPL-3.0-or-later

//! The quick start (`docs/specs/ui/panels-core.md` 11): from a PDF to a layout in three steps,
//! as a panel and never as a dialog. Step 1 takes the files, step 2 asks what is to be produced
//! and makes the product (one step of the history), step 3 shows the suggestions of the
//! auto-planning, or the layout the card made itself, and goes on to the imposition workspace.
//!
//! The start workspace has the panel "Drop area" in its middle: with no document it takes a PDF
//! (and makes the document for it) or makes an empty one; with the document of the quick start
//! it is the quick start.
//!
//! The system has no file dialog yet: where the spec says "choose a file", the panel has a field
//! for the path of the file, and a file dropped on the panel is taken.

pub mod model;

use egui::{CornerRadius, Frame, Id, Key, Margin, RichText, Role, Sense, Stroke, Ui, WidgetInfo};
use spork_model::suggest::SuggestStatus;
use spork_model::{LayoutId, PartId};
use spork_session::{DocId, Remember, Request, TaskSpec, ViewChange};

use self::model::{Card, Choice, Facts, Hint};
use super::frame;
use super::sources::model as sources;
use super::suggestions;
use crate::design::tokens::{radius, size, space};
use crate::shell::chrome::{Env, Out};

/// The three steps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    /// Files.
    #[default]
    Source,
    /// What is produced.
    Product,
    /// The layout.
    Layout,
}

impl Step {
    fn number(self) -> usize {
        match self {
            Self::Source => 1,
            Self::Product => 2,
            Self::Layout => 3,
        }
    }
}

/// What the panel keeps between frames, per document.
#[derive(Clone, Debug, Default)]
struct Local {
    step: Step,
    /// The card that is chosen; the suggested one until the user chooses.
    card: Option<Card>,
    /// The part the product of step 2 made, and the layout it made with it.
    made: Option<Made>,
    /// The path typed for a file.
    path: String,
}

/// The width of a card of step 2, without its margin.
const CARD_WIDTH: f32 = 150.0;

/// What step 2 made.
#[derive(Clone, Copy, Debug)]
struct Made {
    card: Card,
    part: PartId,
    layout: Option<LayoutId>,
    /// The finished size of the first page, for a layout made later.
    trim: Option<spork_geom::Size<spork_geom::Length>>,
    /// The session has had the product: it is gone only when the user undid the step.
    seen: bool,
}

fn local_id(doc: DocId) -> Id {
    Id::unique(("quickstart-panel", doc.0))
}

/// The panel "Quick start".
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        centered(ui, env, "ui-no-document");
        return;
    };
    document(ui, env, out, doc);
}

/// The panel "Drop area": the quick start of the active document, or, with no document, the
/// place where a PDF is dropped to make one.
pub fn show_start(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    match env.active {
        Some(doc) => document(ui, env, out, doc),
        None => no_document(ui, env, out),
    }
}

fn centered(ui: &mut Ui, env: &Env<'_>, key: &str) {
    ui.centered_and_justified(|ui| {
        ui.colored_label(env.t.text_secondary, env.texts.get(key));
    });
}

/// The drop zone with no document: a dropped PDF makes a document and takes the quick start
/// there.
fn no_document(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let area = ui.max_rect();
    if let Some((files, _)) = frame::dropped_sources(ui, area) {
        out.push(Out::NewDocument { files });
        return;
    }
    let path_id = Id::unique("quickstart-path-start");
    let mut path: String = ui.data(|d| d.get_temp(path_id)).unwrap_or_default();
    ui.vertical_centered(|ui| {
        ui.add_space(space::S8);
        ui.label(
            RichText::new(env.texts.get("quickstart-drop"))
                .size(size::XL)
                .color(env.t.text_primary),
        );
        ui.add_space(space::S2);
        ui.colored_label(env.t.text_secondary, env.texts.get("quickstart-drop-hint"));
        ui.add_space(space::S4);
        ui.horizontal(|ui| {
            // Centre the two buttons.
            ui.add_space((ui.available_width() - 220.0).max(0.0) / 2.0);
            frame::command_button(ui, env, "file.new", "quickstart-new", out);
            frame::command_button(ui, env, "file.open", "quickstart-open", out);
        });
        ui.add_space(space::S4);
        path_row(ui, env, &mut path, |files| {
            out.push(Out::NewDocument { files });
        });
    });
    ui.data_mut(|d| d.insert_temp(path_id, path));
}

/// A field for the path of a file and the button that takes it (the dialog comes later).
fn path_row(ui: &mut Ui, env: &Env<'_>, path: &mut String, mut take: impl FnMut(Vec<String>)) {
    ui.horizontal(|ui| {
        let field = ui.add(
            egui::TextEdit::singleline(path)
                .desired_width(260.0)
                .hint_text(env.texts.get("quickstart-path-hint")),
        );
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let go = ui
            .add_enabled(
                !path.trim().is_empty(),
                egui::Button::new(env.texts.get("quickstart-path-add")),
            )
            .clicked();
        if (go || enter) && !path.trim().is_empty() {
            take(vec![path.trim().to_owned()]);
            path.clear();
        }
    });
}

/// The quick start of a document.
fn document(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>, doc: DocId) {
    let Some(store) = env.state.store_of(doc) else {
        centered(ui, env, "ui-no-document");
        return;
    };
    frame::want(ui.ctx(), doc, model::slices(store));
    let id = local_id(doc);
    let mut local: Local = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let Some(facts) = model::facts(store) else {
        ui.colored_label(env.t.text_secondary, env.texts.get("quickstart-loading"));
        return;
    };
    if !frame::writable(env) {
        centered(ui, env, "quickstart-read-only");
        return;
    }
    // The product went away (undo) while the layout step was shown: back to the choice. Until
    // the session has the product the transaction is on its way.
    if let Some(made) = local.made.as_mut() {
        if facts.has_product {
            made.seen = true;
        } else if made.seen && local.step == Step::Layout && facts.ready {
            local.step = Step::Product;
            local.made = None;
        }
    }
    let area = ui.max_rect();
    egui::ScrollArea::vertical()
        .id_salt(("quickstart-scroll", doc.0))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            steps(ui, env, local.step);
            ui.add_space(space::S3);
            match local.step {
                Step::Source => step_source(ui, env, out, doc, &mut local, &facts, area),
                Step::Product => step_product(ui, env, out, doc, &mut local, &facts),
                Step::Layout => step_layout(ui, env, out, doc, &mut local, &facts),
            }
        });
    ui.data_mut(|d| d.insert_temp(id, local));
}

/// "1 Source · 2 Product · 3 Layout"; the current one is marked.
fn steps(ui: &mut Ui, env: &Env<'_>, current: Step) {
    ui.horizontal(|ui| {
        for step in [Step::Source, Step::Product, Step::Layout] {
            let key = match step {
                Step::Source => "quickstart-step-source",
                Step::Product => "quickstart-step-product",
                Step::Layout => "quickstart-step-layout",
            };
            let number = step.number().to_string();
            let text = env.texts.fmt(
                "quickstart-step",
                &[("number", &number), ("name", &env.texts.get(key))],
            );
            let here = step == current;
            let color = if here {
                env.t.text_primary
            } else {
                env.t.text_secondary
            };
            let mut label = RichText::new(text).color(color).size(size::LG);
            if here {
                label = label.strong();
            }
            let response = ui.label(label);
            let name = env.texts.fmt(
                "quickstart-step-name",
                &[
                    ("number", &number),
                    ("name", &env.texts.get(key)),
                    (
                        "state",
                        &env.texts.get(if here {
                            "quickstart-step-current"
                        } else {
                            "quickstart-step-other"
                        }),
                    ),
                ],
            );
            response.widget_info(|| WidgetInfo::labeled(Role::ListItem, true, &name));
            if step != Step::Layout {
                ui.colored_label(env.t.text_secondary, "·");
            }
        }
    });
}

/// Step 1: the files.
fn step_source(
    ui: &mut Ui,
    env: &Env<'_>,
    out: &mut Vec<Out>,
    doc: DocId,
    local: &mut Local,
    facts: &Facts,
    area: egui::Rect,
) {
    let add = |files: Vec<String>, out: &mut Vec<Out>| {
        out.push(Out::Task(Box::new(TaskSpec::AddSources {
            doc,
            files,
            part: None,
            at: None,
            passwords: std::collections::BTreeMap::new(),
            remember: Remember::Session,
        })));
    };
    if let Some((files, _)) = frame::dropped_sources(ui, area) {
        add(files, out);
    }
    if facts.has_product {
        ui.colored_label(
            env.t.text_secondary,
            env.texts.get("quickstart-has-product"),
        );
        ui.add_space(space::S2);
        if ui
            .button(env.texts.get("quickstart-to-imposition"))
            .clicked()
        {
            out.push(Out::FinishQuickstart(doc));
        }
        return;
    }
    // The zone: the text and the field for a path.
    Frame::new()
        .fill(env.t.surface_2)
        .stroke(Stroke::new(1.0, env.t.border_strong))
        .corner_radius(CornerRadius::same(radius::CARD))
        .inner_margin(Margin::same(space::S4 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(env.texts.get("quickstart-drop"))
                    .size(size::LG)
                    .color(env.t.text_primary),
            );
            ui.colored_label(env.t.text_secondary, env.texts.get("quickstart-drop-hint"));
            ui.add_space(space::S2);
            path_row(ui, env, &mut local.path, |files| add(files, out));
        });
    ui.add_space(space::S3);

    // What has come in.
    let table = sources::table(store_of(env, doc));
    let running: Vec<_> = env
        .state
        .tasks
        .ordered()
        .into_iter()
        .filter(|t| t.is_running() && t.doc == Some(doc) && t.kind == "add_sources")
        .collect();
    for row in &table.rows {
        let size_text = row
            .brief
            .as_ref()
            .and_then(|b| b.sizes.first())
            .map(|((w, h), _)| frame::size_text(env, *w, *h));
        let pages = row.doc.page_count.to_string();
        let line = match size_text {
            Some(size) => env.texts.fmt(
                "quickstart-source-line",
                &[("name", &row.name), ("pages", &pages), ("size", &size)],
            ),
            None => env.texts.fmt(
                "quickstart-source-line-loading",
                &[("name", &row.name), ("pages", &pages)],
            ),
        };
        ui.label(line);
    }
    for task in &running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.colored_label(env.t.text_secondary, env.texts.get("quickstart-analysing"));
            if ui
                .button(env.texts.get("panel-suggestions-cancel"))
                .clicked()
            {
                out.push(Out::Cancel(task.id));
            }
        });
    }
    ui.add_space(space::S3);
    let ready = facts.ready && !facts.pages.is_empty() && running.is_empty();
    if ui
        .add_enabled(
            ready,
            egui::Button::new(
                RichText::new(env.texts.get("quickstart-next")).color(env.t.on_accent),
            )
            .fill(env.t.accent_fill),
        )
        .clicked()
    {
        local.step = Step::Product;
    }
}

fn store_of<'a>(env: &'a Env<'_>, doc: DocId) -> &'a crate::session::SliceStore {
    env.state
        .store_of(doc)
        .expect("the caller looked at the store")
}

/// Step 2: what is produced.
fn step_product(
    ui: &mut Ui,
    env: &Env<'_>,
    out: &mut Vec<Out>,
    doc: DocId,
    local: &mut Local,
    facts: &Facts,
) {
    let pages = facts.pages.len();
    let (proposed, hint) = model::suggested(pages, facts.size_mm());
    let chosen = local.card.unwrap_or(proposed);
    ui.label(
        RichText::new(env.texts.get("quickstart-product-title"))
            .size(size::LG)
            .color(env.t.text_primary),
    );
    ui.add_space(space::S2);
    // The cards wrap by hand: a frame that has a width of its own does not wrap by itself.
    let gap = ui.spacing().item_spacing.x;
    let card_width = CARD_WIDTH + 2.0 * f32::from(space::S2 as i8) + 2.0;
    let per_row = (((ui.available_width() + gap) / (card_width + gap)).floor() as usize).max(1);
    let mut ids = Vec::new();
    let mut focused = None;
    for cards in Card::ALL.chunks(per_row) {
        ui.horizontal_top(|ui| {
            for &card in cards {
                let selected = card == chosen;
                let enabled = card.chooseable(pages);
                let name = env.texts.get(&format!("quickstart-card-{}", card.key()));
                let mut text = RichText::new(&name).size(size::MD);
                if selected {
                    text = text.strong();
                }
                let response = Frame::new()
                    .fill(if selected {
                        env.t.surface_3
                    } else {
                        env.t.surface_2
                    })
                    .stroke(if selected {
                        Stroke::new(2.0, env.t.accent)
                    } else {
                        Stroke::new(1.0, env.t.border_strong)
                    })
                    .corner_radius(CornerRadius::same(radius::CARD))
                    .inner_margin(Margin::same(space::S2 as i8))
                    .show(ui, |ui| {
                        ui.set_width(CARD_WIDTH);
                        ui.label(if enabled {
                            text
                        } else {
                            text.color(env.t.text_secondary)
                        });
                        ui.colored_label(
                            env.t.text_secondary,
                            env.texts
                                .get(&format!("quickstart-card-{}-hint", card.key())),
                        );
                        if card == proposed && enabled {
                            ui.colored_label(env.t.info, env.texts.get("quickstart-suggested"));
                        }
                    })
                    .response;
                // Every card has an id of its own: the response of the frame was allocated as
                // hover-only, and egui would not offer such an id to the Tab order.
                let id = ui.scope_id().with(("quickstart-card", card.key()));
                let response = if enabled {
                    ui.interact(response.rect, id, Sense::click())
                } else {
                    let why = if card.available() {
                        "quickstart-card-folded-pages"
                    } else {
                        "quickstart-card-later"
                    };
                    ui.interact(response.rect, id, Sense::hover())
                        .on_hover_text(env.texts.get(why))
                };
                response.widget_info(|| {
                    WidgetInfo::selected(Role::RadioButton, enabled, selected && enabled, &name)
                });
                if enabled && response.clicked() {
                    local.card = Some(card);
                }
                ids.push((card, response.id));
                if enabled && response.has_focus() {
                    focused = Some(card);
                    // The arrows move between the cards, not between widgets.
                    ui.ctx().memory_mut(|m| {
                        m.set_focus_lock_filter(
                            response.id,
                            egui::EventFilter {
                                horizontal_arrows: true,
                                vertical_arrows: true,
                                ..egui::EventFilter::default()
                            },
                        );
                    });
                }
            }
        });
    }
    // The arrow keys move the choice (and the focus) from the card that has the focus.
    if let Some(card) = focused {
        let (back, forward) = ui.input(|i| {
            (
                i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::ArrowDown),
            )
        });
        let moved = if forward {
            Card::neighbour(card, true, pages)
        } else if back {
            Card::neighbour(card, false, pages)
        } else {
            None
        };
        if let Some(next) = moved {
            local.card = Some(next);
            if let Some((_, id)) = ids.iter().find(|(c, _)| *c == next) {
                ui.memory_mut(|m| m.request_focus(*id));
            }
        }
    }
    if hint == Hint::BlankPages && chosen == Card::Brochure {
        ui.colored_label(env.t.warning, env.texts.get("quickstart-blank-pages"));
    }
    ui.add_space(space::S3);
    // What the product gets.
    let size_text = facts
        .size_pt
        .map_or_else(|| "—".to_owned(), |(w, h)| frame::size_text(env, w, h));
    let count = pages.to_string();
    ui.label(env.texts.fmt(
        "quickstart-product-line",
        &[("size", &size_text), ("pages", &count)],
    ));
    let none = "—".to_owned();
    let press = env
        .state
        .settings
        .default_press
        .as_ref()
        .map_or(none.clone(), ToString::to_string);
    let paper = env
        .state
        .settings
        .default_paper
        .as_ref()
        .map_or(none, ToString::to_string);
    ui.colored_label(
        env.t.text_secondary,
        env.texts.fmt(
            "quickstart-press-line",
            &[("press", &press), ("paper", &paper)],
        ),
    );
    ui.add_space(space::S3);
    ui.horizontal(|ui| {
        if ui.button(env.texts.get("quickstart-back")).clicked() {
            local.step = Step::Source;
        }
        let can = chosen.chooseable(pages) && facts.ready && pages > 0;
        let next = egui::Button::new(
            RichText::new(env.texts.get("quickstart-next")).color(env.t.on_accent),
        )
        .fill(env.t.accent_fill);
        if ui.add_enabled(can, next).clicked() {
            make(env, out, doc, local, facts, chosen);
        }
    });
}

/// Sends the transaction of step 2.
fn make(
    env: &Env<'_>,
    out: &mut Vec<Out>,
    doc: DocId,
    local: &mut Local,
    facts: &Facts,
    card: Card,
) {
    let job_name = env
        .state
        .documents
        .iter()
        .find(|d| d.doc == doc)
        .map_or_else(String::new, |d| d.name.clone());
    let untitled = env.texts.get("ui-untitled");
    let part_name = env
        .texts
        .get(spork_session::defaults::part_name_key(card.part_kind()));
    let layout_name = match card.step3() {
        model::Step3::Layout(kind) => env.texts.get(kind.name_key()),
        model::Step3::Suggestions => String::new(),
    };
    let choice = Choice {
        doc,
        card,
        job_name: &job_name,
        untitled: &untitled,
        part_name: &part_name,
        layout_name: &layout_name,
        press: env.state.settings.default_press.as_ref(),
    };
    let Some(plan) = model::plan(&choice, facts) else {
        return;
    };
    local.made = Some(Made {
        card,
        part: plan.part,
        layout: plan.layout,
        trim: facts.size(),
        seen: false,
    });
    local.step = Step::Layout;
    out.push(Out::Chain(plan.requests));
}

/// Step 3: the suggestions, or the layout the card made.
fn step_layout(
    ui: &mut Ui,
    env: &Env<'_>,
    out: &mut Vec<Out>,
    doc: DocId,
    local: &mut Local,
    facts: &Facts,
) {
    let Some(made) = local.made else {
        local.step = Step::Product;
        return;
    };
    // The transaction is on its way until the session has the product.
    if !facts.has_product {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.colored_label(env.t.text_secondary, env.texts.get("quickstart-making"));
        });
        return;
    }
    match made.card.step3() {
        model::Step3::Suggestions => {
            let outcome = suggestions::show_for(ui, env, out, Some(made.part));
            if outcome.applied {
                local.step = Step::Source;
                local.made = None;
                local.card = None;
                out.push(Out::FinishQuickstart(doc));
            } else if matches!(
                outcome.status,
                Some(SuggestStatus::Unsupported | SuggestStatus::NoneValid)
            ) {
                ui.add_space(space::S2);
                ui.colored_label(
                    env.t.text_secondary,
                    env.texts.get("quickstart-default-layout-hint"),
                );
                if ui
                    .button(env.texts.get("quickstart-default-layout"))
                    .clicked()
                {
                    let name = env
                        .texts
                        .get(spork_session::defaults::LayoutKind::Signature.name_key());
                    let name_flat = env
                        .texts
                        .get(spork_session::defaults::LayoutKind::StepRepeat.name_key());
                    let layout_name = if made.card.part_kind() == spork_model::job::PartKind::Body {
                        name
                    } else {
                        name_flat
                    };
                    let product = env
                        .state
                        .store_of(doc)
                        .and_then(|store| model::product_of_part(store, made.part));
                    let (layout, request) = model::default_layout(
                        doc,
                        made.card,
                        made.part,
                        product.as_ref(),
                        made.trim,
                        &layout_name,
                    );
                    out.push(Out::Request(Box::new(request)));
                    finish(out, doc, layout);
                    local.step = Step::Source;
                    local.made = None;
                    local.card = None;
                }
            }
        }
        model::Step3::Layout(kind) => {
            ui.label(
                RichText::new(env.texts.get(kind.name_key()))
                    .size(size::LG)
                    .color(env.t.text_primary),
            );
            ui.colored_label(
                env.t.text_secondary,
                env.texts.get("quickstart-layout-made"),
            );
            ui.add_space(space::S3);
            let done = egui::Button::new(
                RichText::new(env.texts.get("quickstart-done")).color(env.t.on_accent),
            )
            .fill(env.t.accent_fill);
            if ui.add(done).clicked() {
                if let Some(layout) = made.layout {
                    finish(out, doc, layout);
                } else {
                    out.push(Out::FinishQuickstart(doc));
                }
                local.step = Step::Source;
                local.made = None;
                local.card = None;
            }
        }
    }
}

/// Shows the first sheet of `layout` and goes on to the imposition workspace.
fn finish(out: &mut Vec<Out>, doc: DocId, layout: LayoutId) {
    out.push(Out::Request(Box::new(Request::UpdateView {
        doc,
        change: ViewChange::Show {
            layout,
            sheet: 0,
            side: spork_geom::Side::Front,
        },
    })));
    out.push(Out::FinishQuickstart(doc));
}

/// Puts the quick start of `doc` at the third step for a product of `card` whose part is `part`,
/// as the tests of the shell need it (the recordings do not change when the transaction of step 2
/// is sent).
#[cfg(test)]
pub(crate) fn seed_layout_step(ctx: &egui::Context, doc: DocId, card: Card, part: PartId) {
    let local = Local {
        step: Step::Layout,
        card: Some(card),
        made: Some(Made {
            card,
            part,
            layout: None,
            trim: None,
            seen: false,
        }),
        path: String::new(),
    };
    ctx.data_mut(|d| d.insert_temp(local_id(doc), local));
}
