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
//! A file is taken when it is dropped on the panel, chosen in the system dialog ("Choose a
//! file …") or typed into the field for a path. A dropped job (`.spork`, `.sporkpack`) is opened.
//!
//! Back shows a step again. Confirming step 2 again replaces what it made: with `replace_last`
//! while its transaction is the newest step of the history, else with a new step that removes
//! the product made before.

pub mod model;

use egui::{
    CornerRadius, Frame, Id, Key, Margin, Modifiers, RichText, Role, Sense, Stroke, Ui, WidgetInfo,
};
use serde_json::json;
use spork_model::suggest::SuggestStatus;
use spork_model::{LayoutId, PartId, ProductId};
use spork_session::{Command, DocId, Remember, Request, TaskSpec, ViewChange};

use self::model::{Card, Choice, Facts, Hint};
use super::frame;
use super::sources::model as sources;
use super::suggestions;
use crate::commands::invocation::Invocation;
use crate::design::tokens::{radius, size, space};
use crate::shell::chrome::{Env, Out};

/// The three steps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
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
    /// The furthest step reached: the step bar takes the user back to every step up to it.
    reached: Step,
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
#[derive(Clone, Debug)]
struct Made {
    card: Card,
    product: ProductId,
    part: PartId,
    layout: Option<LayoutId>,
    /// The finished size of the first page, for a layout made later.
    trim: Option<spork_geom::Size<spork_geom::Length>>,
    /// The session has had the product: it is gone only when the user undid the step.
    seen: bool,
    /// The number the step was sent under (`Out::Step`).
    ticket: u64,
    /// The revision the session committed the step at: while the document is still at it, the
    /// step of the quick start is the newest step of the history.
    revision: Option<u64>,
    /// The facts before the product was made: a choice made again starts from them.
    before: Facts,
    /// The name of the job before the product was made.
    job_name: String,
    /// The commands of the step that come before the plan: the removal of what an earlier
    /// confirmation made, when the step is a new one after another change. Replacing the step
    /// keeps them, because `replace_last` starts from the job before the step.
    removals: Vec<Command>,
    /// What was made before this was made again: when the session refused the change, a
    /// confirmation starts from it again, and when the change is undone, the restored product is
    /// the one the quick start made again. One level only: its own `previous` is dropped.
    previous: Option<Box<Made>>,
}

/// The keys of the quick start pressed in this frame (11.6).
#[derive(Clone, Copy, Debug, Default)]
struct Keys {
    /// `Ctrl+Enter`: next, apply.
    next: bool,
    /// `Alt+←`: back.
    back: bool,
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
    open_dropped_documents(ui, area, out);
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
            // Centre the three buttons.
            ui.add_space((ui.available_width() - 340.0).max(0.0) / 2.0);
            if ui.button(env.texts.get("quickstart-choose")).clicked() {
                out.push(Out::PickSources(None));
            }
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

/// A job or pack dropped on the area is opened (`file.open`), as on the sheet.
fn open_dropped_documents(ui: &Ui, area: egui::Rect, out: &mut Vec<Out>) {
    for path in frame::dropped_documents(ui, area).unwrap_or_default() {
        out.push(Out::Run(Invocation::with(
            "file.open",
            json!({ "path": path }),
        )));
    }
}

/// A field for the path of a file and the button that takes it.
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
    let listed = env
        .state
        .documents
        .iter()
        .find(|d| d.doc == doc)
        .map_or(0, |d| d.revision);
    let revision = suggestions::model::known_revision(listed, store);
    follow_made(
        &mut local,
        store,
        &facts,
        &env.state.committed,
        &env.state.failed_steps,
    );
    let keys = keys(ui);
    let area = ui.max_rect();
    egui::ScrollArea::vertical()
        .id_salt(("quickstart-scroll", doc.0))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let layout_open = layout_current(&local, &facts, store);
            steps(ui, env, &mut local, layout_open);
            ui.add_space(space::S3);
            match local.step {
                Step::Source => step_source(ui, env, out, doc, &mut local, &facts, area, keys),
                Step::Product => {
                    step_product(ui, env, out, doc, &mut local, &facts, keys, revision);
                }
                Step::Layout => step_layout(ui, env, out, doc, &mut local, keys),
            }
        });
    local.reached = local.reached.max(local.step);
    ui.data_mut(|d| d.insert_temp(id, local));
}

/// What the session says about the product step 2 made. The revision the session committed the
/// step at is kept: while the document stays at it, the step is the newest one of the history.
/// When the product goes away later (undo), the quick start forgets it and step 3 shows the
/// choice again. Until the session has answered the transaction and has the product, the
/// transaction is on its way (the products slice can show the part while the rest of the step,
/// such as its layout, is still to come).
fn follow_made(
    local: &mut Local,
    store: &crate::session::SliceStore,
    facts: &Facts,
    committed: &std::collections::BTreeMap<u64, Option<u64>>,
    failed: &std::collections::BTreeSet<u64>,
) {
    let Some(made) = local.made.as_mut() else {
        return;
    };
    if made.revision.is_none() {
        made.revision = committed.get(&made.ticket).copied().flatten();
    }
    let answered = committed.contains_key(&made.ticket);
    let present = model::product_of_part(store, made.part).is_some();
    // The session refused the step, or committed it and its products, read at that revision or
    // later, do not have the product (undone before the quick start looked): what was made
    // before it stays (when the session still has it) and step 2 can be confirmed again.
    let refused = failed.contains(&made.ticket);
    let gone = answered
        && !present
        && made.revision.is_some_and(|revision| {
            model::products_valid_at(store).is_some_and(|valid_at| valid_at >= revision)
        });
    if !made.seen && (refused || gone) {
        local.made = made
            .previous
            .take()
            .map(|previous| *previous)
            .filter(|previous| model::product_of_part(store, previous.part).is_some());
        local.step = Step::Product;
        local.reached = Step::Product;
        return;
    }
    if present {
        if !made.seen && answered {
            made.seen = true;
        }
    } else if made.seen && facts.ready {
        // The step is undone: when that brought back what the quick start made before it, that
        // is the product of the quick start again, else there is none. The step stays its
        // `previous`, so a redo makes it the product of the quick start again.
        let mut step = local.made.take().expect("the product made");
        local.made = step
            .previous
            .take()
            .map(|previous| *previous)
            .filter(|previous| model::product_of_part(store, previous.part).is_some())
            .map(|mut previous| {
                previous.previous = Some(Box::new(step));
                previous
            });
        if let Some(previous) = &local.made {
            local.card = Some(previous.card);
        }
        if local.step == Step::Layout {
            local.step = Step::Product;
        }
        local.reached = local.step;
    }
}

/// Whether step 3 shows what step 2 would make now: a product made (or on its way) from the card
/// chosen, from the pages there are now and with its layout still there. Pages imported since,
/// another card or a removed layout make step 2 the way to step 3 again.
fn layout_current(local: &Local, facts: &Facts, store: &crate::session::SliceStore) -> bool {
    let Some(made) = &local.made else {
        return false;
    };
    if !made.seen {
        return true;
    }
    local.card.is_none_or(|card| card == made.card)
        && choice_facts(local, facts, store).pages == made.before.pages
        && layout_kept(store, made)
}

/// Whether the layout `made` made (if any) is still there.
fn layout_kept(store: &crate::session::SliceStore, made: &Made) -> bool {
    made.layout
        .is_none_or(|id| model::has_layout(store, id) != Some(false))
}

/// `Ctrl+Enter` and `Alt+←`, unless a text field has the keyboard.
fn keys(ui: &mut Ui) -> Keys {
    if ui.ctx().egui_wants_keyboard_input() {
        return Keys::default();
    }
    ui.input_mut(|i| Keys {
        next: i.consume_key(Modifiers::COMMAND, Key::Enter),
        back: i.consume_key(Modifiers::ALT, Key::ArrowLeft),
    })
}

/// "1 Source · 2 Product · 3 Layout"; the current one is marked, the ones reached before can be
/// clicked to show them again.
fn steps(ui: &mut Ui, env: &Env<'_>, local: &mut Local, layout_open: bool) {
    let current = local.step;
    let mut go = None;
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
            // Step 3 needs what step 2 made, made from the choice as it is now.
            let reachable = !here && step <= local.reached && (step != Step::Layout || layout_open);
            let color = if here {
                env.t.text_primary
            } else if reachable {
                env.t.accent
            } else {
                env.t.text_secondary
            };
            let mut label = RichText::new(text).color(color).size(size::LG);
            if here {
                label = label.strong();
            }
            let sense = if reachable {
                Sense::click()
            } else {
                Sense::hover()
            };
            let response = ui.add(egui::Label::new(label).sense(sense));
            let state = if here {
                "quickstart-step-current"
            } else if reachable {
                "quickstart-step-reached"
            } else {
                "quickstart-step-other"
            };
            let name = env.texts.fmt(
                "quickstart-step-name",
                &[
                    ("number", &number),
                    ("name", &env.texts.get(key)),
                    ("state", &env.texts.get(state)),
                ],
            );
            response.widget_info(|| WidgetInfo::labeled(Role::ListItem, true, &name));
            if reachable && response.clicked() {
                go = Some(step);
            }
            if step != Step::Layout {
                ui.colored_label(env.t.text_secondary, "·");
            }
        }
    });
    if let Some(step) = go {
        local.step = step;
    }
}

/// The facts step 2 chooses from: inside the quick start the ones from before the product was
/// made, without the pages that are gone since (their file was removed) and with the pages of
/// files added since.
fn choice_facts(local: &Local, facts: &Facts, store: &crate::session::SliceStore) -> Facts {
    match &local.made {
        Some(made) => {
            let mut before = made.before.clone();
            if let Some(product) = model::product_of_part(store, made.part) {
                // The pages the part holds now: without those of a file removed since, with the
                // halves of a spread split since.
                before.pages = product
                    .parts
                    .iter()
                    .filter(|part| part.id == made.part)
                    .flat_map(|part| part.pages.iter().copied())
                    .collect();
            }
            for page in &facts.pages {
                if !before.pages.contains(page) {
                    before.pages.push(*page);
                }
            }
            // The size is the one of the first page of those (the first file may be gone, the
            // pages may all be of files added since).
            if let Some(size) = model::size_of_pages(store, &before.pages) {
                before.size_pt = Some(size);
            }
            before.ready = facts.ready;
            before
        }
        None => facts.clone(),
    }
}

/// Step 1: the files.
#[allow(clippy::too_many_arguments)]
fn step_source(
    ui: &mut Ui,
    env: &Env<'_>,
    out: &mut Vec<Out>,
    doc: DocId,
    local: &mut Local,
    facts: &Facts,
    area: egui::Rect,
    keys: Keys,
) {
    let add = |files: Vec<String>, out: &mut Vec<Out>| {
        out.push(Out::Task(Box::new(TaskSpec::AddSources {
            doc,
            files,
            part: None,
            at: None,
            after: None,
            passwords: std::collections::BTreeMap::new(),
            remember: Remember::Session,
        })));
    };
    open_dropped_documents(ui, area, out);
    if let Some((files, _)) = frame::dropped_sources(ui, area) {
        add(files, out);
    }
    // A job that has a product made outside of the quick start is not started again; inside the
    // quick start the step shows its files again.
    if facts.has_product && local.made.is_none() {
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
            if ui.button(env.texts.get("quickstart-choose")).clicked() {
                out.push(Out::PickSources(Some(doc)));
            }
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
        ui.label(source_line(env, row));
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
    let base = choice_facts(local, facts, store_of(env, doc));
    let ready = base.ready && !base.pages.is_empty() && running.is_empty();
    let next = ui
        .add_enabled(
            ready,
            egui::Button::new(
                RichText::new(env.texts.get("quickstart-next")).color(env.t.on_accent),
            )
            .fill(env.t.accent_fill),
        )
        .clicked();
    if ready && (next || keys.next) {
        local.step = Step::Product;
    }
}

/// "name · 16 pages · 148 × 210 mm · with bleed · CMYK" (11.3 step 1): pages, finished sizes,
/// bleed and colours of a file, from its analysis.
fn source_line(env: &Env<'_>, row: &sources::Row) -> String {
    let pages = row.doc.page_count.to_string();
    let Some(brief) = row.brief.as_ref().filter(|b| !b.sizes.is_empty()) else {
        return env.texts.fmt(
            "quickstart-source-line-loading",
            &[("name", &row.name), ("pages", &pages)],
        );
    };
    let sizes = brief
        .sizes
        .iter()
        .map(|((w, h), _)| frame::size_text(env, *w, *h))
        .collect::<Vec<_>>()
        .join(", ");
    let bleed = env.texts.get(if brief.bleed {
        "quickstart-bleed-yes"
    } else {
        "quickstart-bleed-no"
    });
    let colours = super::sources::colours_text(env, brief);
    env.texts.fmt(
        "quickstart-source-line",
        &[
            ("name", &row.name),
            ("pages", &pages),
            ("size", &sizes),
            ("bleed", &bleed),
            ("colours", &colours),
        ],
    )
}

fn store_of<'a>(env: &'a Env<'_>, doc: DocId) -> &'a crate::session::SliceStore {
    env.state
        .store_of(doc)
        .expect("the caller looked at the store")
}

/// Step 2: what is produced.
#[allow(clippy::too_many_arguments)]
fn step_product(
    ui: &mut Ui,
    env: &Env<'_>,
    out: &mut Vec<Out>,
    doc: DocId,
    local: &mut Local,
    current: &Facts,
    keys: Keys,
    revision: u64,
) {
    let base = choice_facts(local, current, store_of(env, doc));
    let facts = &base;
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
    let can = chosen.chooseable(pages) && facts.ready && pages > 0;
    let (back, next) = ui
        .horizontal(|ui| {
            let back = ui.button(env.texts.get("quickstart-back")).clicked();
            let next = egui::Button::new(
                RichText::new(env.texts.get("quickstart-next")).color(env.t.on_accent),
            )
            .fill(env.t.accent_fill);
            (back, ui.add_enabled(can, next).clicked())
        })
        .inner;
    if back || keys.back {
        local.step = Step::Source;
    } else if can && (next || keys.next) {
        let store = store_of(env, doc);
        make(env, out, doc, local, facts, chosen, store, revision);
    }
}

/// Step 2 confirmed: the template card opens the gallery of templates; any other card sends its
/// transaction. Confirmed again, the new transaction takes the place of the one made before:
/// `replace_last` while that is still the newest step of the history, else a new step that
/// removes the product (and the layout) made before.
#[allow(clippy::too_many_arguments)]
fn make(
    env: &Env<'_>,
    out: &mut Vec<Out>,
    doc: DocId,
    local: &mut Local,
    facts: &Facts,
    card: Card,
    store: &crate::session::SliceStore,
    revision: u64,
) {
    if card == Card::Template {
        // The gallery in the mode "Apply" (7.4) takes the place of steps 2 and 3.
        out.push(Out::Run(Invocation::new("job.apply_template")));
        return;
    }
    // What the new transaction replaces: the product the session has. While a change is on its
    // way, the quick start waits for it (step 3 shows that it is being made): a refusal brings
    // back what was there before it, an answer makes it the step to replace.
    let old = match local.made.take() {
        Some(made) if made.seen => Some(made),
        Some(made) => {
            local.made = Some(made);
            local.step = Step::Layout;
            return;
        }
        None => None,
    };
    // A layout the card made and that was removed since (in the inspector) is made again.
    if let Some(old) = old.as_ref().filter(|old| {
        old.card == card && old.before.pages == facts.pages && layout_kept(store, old)
    }) {
        // The same card for the same pages again: what it made stays.
        local.made = Some(old.clone());
        local.step = Step::Layout;
        return;
    }
    // The name before the step: the saved one when the step is replaced from the job before it,
    // else the current one, which may have been renamed since.
    let job_name = match &old {
        Some(old) if old.revision == Some(revision) => old.job_name.clone(),
        _ => env
            .state
            .documents
            .iter()
            .find(|d| d.doc == doc)
            .map_or_else(String::new, |d| d.name.clone()),
    };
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
        local.made = old;
        return;
    };
    let mut removals = Vec::new();
    let ticket = crate::panels::library::templates::ticket();
    let step = |requests| Out::Step {
        doc,
        requests,
        ticket,
    };
    match &old {
        None => out.push(step(plan.requests.clone())),
        Some(old) => {
            let (label, commands) = split(&plan.requests);
            if old.revision == Some(revision) {
                // The step is replaced from the job before it: what it removed is removed again.
                removals.clone_from(&old.removals);
                out.push(step(vec![Request::ReplaceLast {
                    doc,
                    commands: removals.iter().cloned().chain(commands).collect(),
                    label,
                    if_revision: Some(revision),
                }]));
            } else {
                let dispatch = |command| Request::Dispatch {
                    doc,
                    command,
                    if_revision: None,
                };
                let mut requests = vec![Request::BeginTx {
                    doc,
                    label,
                    if_revision: Some(revision),
                }];
                // A layout removed since (in the inspector) is not removed again.
                if let Some(layout) = old
                    .layout
                    .filter(|id| model::has_layout(store, *id) != Some(false))
                {
                    removals.push(Command::RemoveLayout { id: layout });
                }
                removals.push(Command::RemoveProduct { id: old.product });
                requests.extend(removals.iter().cloned().map(dispatch));
                requests.extend(commands.into_iter().map(dispatch));
                requests.push(Request::CommitTx { doc });
                out.push(step(requests));
            }
        }
    }
    local.made = Some(Made {
        card,
        product: plan.product,
        part: plan.part,
        layout: plan.layout,
        trim: facts.size(),
        seen: false,
        ticket,
        revision: None,
        before: Facts {
            has_product: false,
            ..facts.clone()
        },
        job_name,
        removals,
        previous: old.map(|mut old| {
            old.previous = None;
            Box::new(old)
        }),
    });
    local.step = Step::Layout;
}

/// The label of the transaction of a plan and its commands.
fn split(requests: &[Request]) -> (Option<spork_session::Label>, Vec<Command>) {
    let mut label = None;
    let mut commands = Vec::new();
    for request in requests {
        match request {
            Request::BeginTx { label: l, .. } => label.clone_from(l),
            Request::Dispatch { command, .. } => commands.push(command.clone()),
            _ => {}
        }
    }
    (label, commands)
}

/// Step 3: the suggestions, or the layout the card made.
fn step_layout(
    ui: &mut Ui,
    env: &Env<'_>,
    out: &mut Vec<Out>,
    doc: DocId,
    local: &mut Local,
    keys: Keys,
) {
    let Some(made) = local.made.clone() else {
        local.step = Step::Product;
        return;
    };
    let back = ui.button(env.texts.get("quickstart-back")).clicked();
    ui.add_space(space::S2);
    if back || keys.back {
        local.step = Step::Product;
        return;
    }
    // The transaction is on its way until the session has the product.
    if !made.seen {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.colored_label(env.t.text_secondary, env.texts.get("quickstart-making"));
        });
        return;
    }
    match made.card.step3() {
        model::Step3::Suggestions => {
            let outcome = suggestions::show_for(ui, env, out, Some(made.part), keys.next);
            if outcome.applied {
                reset(local);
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
                    reset(local);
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
            if ui.add(done).clicked() || keys.next {
                if let Some(layout) = made.layout {
                    finish(out, doc, layout);
                } else {
                    out.push(Out::FinishQuickstart(doc));
                }
                reset(local);
            }
        }
    }
}

/// The quick start is done: the next one starts at step 1.
/// Forgets where the quick start of `doc` is: it starts again from the first step.
pub(crate) fn forget(ctx: &egui::Context, doc: DocId) {
    ctx.data_mut(|d| d.remove::<Local>(local_id(doc)));
}

fn reset(local: &mut Local) {
    *local = Local::default();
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
        reached: Step::Layout,
        card: Some(card),
        made: Some(Made {
            card,
            product: ProductId::from(uuid::Uuid::nil()),
            part,
            layout: None,
            trim: None,
            // A step the session has answered.
            seen: true,
            ticket: 0,
            revision: None,
            before: Facts::default(),
            job_name: String::new(),
            removals: Vec::new(),
            previous: None,
        }),
        path: String::new(),
    };
    ctx.data_mut(|d| d.insert_temp(local_id(doc), local));
}

/// Sets the layout the step the quick start of `doc` made has made, and the pages it was made
/// from.
#[cfg(test)]
pub(crate) fn seed_made_layout(
    ctx: &egui::Context,
    doc: DocId,
    layout: Option<LayoutId>,
    pages: Option<Vec<spork_model::PageId>>,
    size_pt: Option<(f64, f64)>,
) {
    ctx.data_mut(|d| {
        if let Some(made) = d
            .get_temp_mut_or_default::<Local>(local_id(doc))
            .made
            .as_mut()
        {
            made.layout = layout;
            if let Some(pages) = pages {
                made.before.pages = pages;
            }
            if size_pt.is_some() {
                made.before.size_pt = size_pt;
            }
        }
    });
}

/// Sets the name the job had before the step the quick start of `doc` made.
#[cfg(test)]
pub(crate) fn seed_job_name(ctx: &egui::Context, doc: DocId, name: &str) {
    ctx.data_mut(|d| {
        if let Some(made) = d
            .get_temp_mut_or_default::<Local>(local_id(doc))
            .made
            .as_mut()
        {
            name.clone_into(&mut made.job_name);
        }
    });
}

/// Lets the quick start of `doc` have made `product` with `part` as `card` in a step the session
/// answered, in place of what it made before; the session does not have `part` (the step was
/// undone since).
#[cfg(test)]
pub(crate) fn seed_replaced(
    ctx: &egui::Context,
    doc: DocId,
    card: Card,
    product: ProductId,
    part: PartId,
) {
    ctx.data_mut(|d| {
        let local = d.get_temp_mut_or_default::<Local>(local_id(doc));
        let mut previous = local.made.take().expect("a product made before");
        previous.seen = true;
        local.made = Some(Made {
            card,
            product,
            part,
            layout: None,
            trim: None,
            seen: true,
            ticket: crate::panels::library::templates::ticket(),
            revision: previous.revision,
            before: previous.before.clone(),
            job_name: previous.job_name.clone(),
            removals: vec![Command::RemoveProduct {
                id: previous.product,
            }],
            previous: Some(Box::new(previous)),
        });
        local.card = Some(card);
        local.step = Step::Layout;
        local.reached = Step::Layout;
    });
}

/// Puts the quick start of `doc` at the third step for a product the quick start made: `product`
/// with `part`, made from `pages` of the size `size_pt`. The session has the product already, so
/// the step is the newest one of the history at the revision the app knows.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn seed_made(
    ctx: &egui::Context,
    doc: DocId,
    card: Card,
    product: ProductId,
    part: PartId,
    pages: Vec<spork_model::PageId>,
    size_pt: (f64, f64),
    removals: Vec<Command>,
) -> u64 {
    let ticket = crate::panels::library::templates::ticket();
    let local = Local {
        step: Step::Layout,
        reached: Step::Layout,
        card: Some(card),
        made: Some(Made {
            card,
            product,
            part,
            layout: None,
            trim: None,
            seen: false,
            ticket,
            revision: None,
            before: Facts {
                pages,
                has_product: false,
                sources: 1,
                size_pt: Some(size_pt),
                first_file: Some("source".to_owned()),
                ready: true,
            },
            job_name: String::new(),
            removals,
            previous: None,
        }),
        path: String::new(),
    };
    ctx.data_mut(|d| d.insert_temp(local_id(doc), local));
    ticket
}
