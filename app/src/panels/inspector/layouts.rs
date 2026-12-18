// SPDX-License-Identifier: GPL-3.0-or-later

//! The section Layouts of the tab Job (`docs/specs/ui/panels-core.md` 5.4) and what a new layout
//! starts from (5.5): the list of the layouts in job order with its page assignment, the
//! requests that add, copy and remove a layout, and the defaults taken from the settings.

use egui::{CollapsingHeader, RichText, Role, Ui, WidgetInfo};
use serde_json::Value;
use spork_geom::{Length, Size};
use spork_model::issue::{IssueCode, IssueLoc};
use spork_model::job::Job;
use spork_model::layout::Generator;
use spork_model::library::{Paper, Press};
use spork_model::{Layout, LayoutId, PartId, Product};
use spork_session::defaults::{self, LayoutDefaults, LayoutKind};
use spork_session::{Command, DocId, Label as HistoryLabel, Request, ViewChange};

use super::fields::Entity;
use super::model::Tab;
use super::{Panel, layout_ids, layout_of, meta_of, products_of};
use crate::canvas::header;
use crate::design::tokens::space;
use crate::panels::pages::model::Model;
use crate::session::SliceStore;
use crate::shell::chrome::Out;

/// The request that shows the first sheet of a layout (front side) on the canvas.
fn show(doc: DocId, layout: LayoutId) -> Request {
    Request::UpdateView {
        doc,
        change: ViewChange::Show {
            layout,
            sheet: 0,
            side: spork_geom::Side::Front,
        },
    }
}

/// The part a new layout takes its pages from: the one that was chosen, else the only part of
/// the job.
fn part_for<'a>(
    products: impl Iterator<Item = &'a Product> + Clone,
    chosen: Option<PartId>,
) -> Option<PartId> {
    if let Some(part) = chosen
        && products
            .clone()
            .any(|p| p.parts.iter().any(|candidate| candidate.id == part))
    {
        return Some(part);
    }
    let mut all = products.flat_map(|p| p.parts.iter());
    let first = all.next()?;
    all.next().is_none().then_some(first.id)
}

/// The job as far as the defaults read it: the meta data, the products and the layouts, except
/// `without`.
fn job_of(store: &SliceStore, without: Option<LayoutId>) -> Option<Job> {
    let meta = meta_of(store)?;
    let mut job = Job::new(spork_model::JobId(uuid::Uuid::now_v7()));
    job.meta = meta.clone();
    for product in products_of(store) {
        job.products.push_back(product.clone());
    }
    for id in layout_ids(store) {
        if Some(id) == without {
            continue;
        }
        if let Some(layout) = layout_of(store, id) {
            job.layouts.push_back(layout.clone());
        }
    }
    Some(job)
}

/// The generator a layout gets when its kind is switched to the one `choice` names (`{"kind":
/// …}`): the whole generator from the defaults of that kind (`panels-core.md` 5.5.2), made for
/// the first part of the layout.
#[must_use]
pub fn switched_generator(store: &SliceStore, id: LayoutId, choice: &Value) -> Option<Value> {
    let name = choice.get("kind")?.as_str()?;
    let kind = LayoutKind::ALL.into_iter().find(|k| k.id() == name)?;
    let layout = layout_of(store, id)?;
    let job = job_of(store, Some(id))?;
    let part = layout.parts.first().copied();
    let made = defaults::layout(&LayoutDefaults {
        kind,
        id,
        part,
        job: &job,
        press: None,
        paper: None,
        trim: trim_of(store, part),
        base_name: "",
    });
    serde_json::to_value(made.generator).ok()
}

/// The finished size of the first page of `part`, as the engine frames it (`analysis` slice);
/// `None` without a part, while the page or its analysis is not in the store.
fn trim_of(store: &SliceStore, part: Option<PartId>) -> Option<Size<Length>> {
    let model = Model::of(store)?;
    let first = *model
        .parts
        .iter()
        .find(|candidate| Some(candidate.id) == part)?
        .pages
        .first()?;
    let page = model.pool.iter().flatten().find(|page| page.id == first)?;
    let (w, h) = model.format_of(page)?.pt();
    // Points to millimetres, to a tenth the way the quick start rounds it.
    let mm = |pt: f64| Length::mm((pt * 25.4 / 72.0 * 10.0).round() / 10.0);
    Some(Size::new(mm(w), mm(h)))
}

/// The default press and paper of the settings: what a new layout starts from needs their
/// entries of the library (sheet size, work style, plate, grain), not only their ids.
#[derive(Clone, Copy, Debug, Default)]
pub struct Assets<'a> {
    /// The default press.
    pub press: Option<&'a Press>,
    /// The default paper.
    pub paper: Option<&'a Paper>,
}

/// The requests that add a layout of `kind` with the defaults of the spec (5.5) and show it
/// (`job.new_layout.<kind>`) to `job`, which the caller has read from the session. `base_name`
/// is the translated name of the kind (`kind.name_key()`); `store` only helps with the size of
/// the first page, which it knows once the pages panel has loaded it.
#[must_use]
pub fn new_layout(
    doc: DocId,
    kind: LayoutKind,
    chosen: Option<PartId>,
    job: &Job,
    store: &SliceStore,
    assets: Assets<'_>,
    base_name: &str,
) -> Vec<Request> {
    let part = part_for(job.products.iter(), chosen);
    let id = LayoutId::from(uuid::Uuid::now_v7());
    let layout = defaults::layout(&LayoutDefaults {
        kind,
        id,
        part,
        job,
        press: assets.press,
        paper: assets.paper,
        trim: trim_of(store, part),
        base_name,
    });
    let label = HistoryLabel::new("history-add-layout").arg("name", &layout.name);
    vec![
        Request::BeginTx {
            doc,
            label: Some(label),
            if_revision: None,
        },
        Request::Dispatch {
            doc,
            command: Command::AddLayout {
                layout: Box::new(layout),
                at: None,
            },
            if_revision: None,
        },
        Request::CommitTx { doc },
        show(doc, id),
    ]
}

/// The request that copies a layout; the copy comes right after the original.
#[must_use]
pub fn duplicate_layout(doc: DocId, id: LayoutId) -> Request {
    Request::Dispatch {
        doc,
        command: Command::DuplicateLayout {
            id,
            new_id: LayoutId::from(uuid::Uuid::now_v7()),
            at: None,
        },
        if_revision: None,
    }
}

/// The request that removes a layout.
#[must_use]
pub fn delete_layout(doc: DocId, id: LayoutId) -> Request {
    Request::Dispatch {
        doc,
        command: Command::RemoveLayout { id },
        if_revision: None,
    }
}

/// The pages a layout places, as far as the app can tell without the engine (`panels-core.md`
/// PC5, E9): the pages its parts hold when nothing divides them. A layout with assignment rules,
/// without parts (it takes all of them) or sharing a part with another layout gets only the pages
/// the rules, the order of the layouts and the sheet limits leave it: that number is the engine's
/// (`None`, shown as a dash).
fn pages_of_layout(store: &SliceStore, products: &[Product], layout: &Layout) -> Option<usize> {
    if layout.parts.is_empty() || !layout.assignment.rules.is_empty() {
        return None;
    }
    let shared = layout_ids(store)
        .into_iter()
        .filter(|&id| id != layout.id)
        .filter_map(|id| layout_of(store, id))
        .any(|other| {
            other.parts.is_empty() || other.parts.iter().any(|part| layout.parts.contains(part))
        });
    if shared {
        return None;
    }
    Some(
        layout
            .parts
            .iter()
            .filter_map(|id| {
                products
                    .iter()
                    .flat_map(|p| p.parts.iter())
                    .find(|part| part.id == *id)
            })
            .map(|part| part.pages.len())
            .sum(),
    )
}

/// The Fluent key of the name of a kind of generator.
fn kind_key(generator: &Generator) -> &'static str {
    LayoutKind::of(generator).name_key()
}

impl Panel<'_> {
    /// The section Layouts: one row per layout with its parts, sheets and pages, the ways to
    /// show, move, copy and remove it, its page assignment, and a menu for a new one.
    pub(super) fn layouts_section(&mut self, ui: &mut Ui) {
        let texts = self.env.texts;
        let t = self.env.t;
        let read_only = self.draw.read_only;
        let title = texts.get("panel-inspector-section-job-layouts");
        let ids = layout_ids(self.store);
        let sheets = header::sheets(self.store).unwrap_or(&[]);
        let doc = self.doc;
        let active = self.objects.layout;
        // `job.distribute_pages` opens the section once, whatever the user did to it before.
        let reveal = std::mem::take(&mut self.local.reveal_layouts);
        CollapsingHeader::new(RichText::new(title).strong())
            .id_salt(("inspector-section", doc.0, "job", "layouts"))
            .default_open(true)
            .open(reveal.then_some(true))
            .show(ui, |ui| {
                if ids.is_empty() {
                    ui.label(
                        RichText::new(texts.get("panel-inspector-layouts-none"))
                            .color(t.text_secondary),
                    );
                }
                for (at, &id) in ids.iter().enumerate() {
                    let Some(layout) = layout_of(self.store, id) else {
                        continue;
                    };
                    let count = sheets.iter().filter(|s| s.id.layout == id).count();
                    let text = texts.fmt(
                        "panel-inspector-layout-row",
                        &[
                            ("name", &layout.name),
                            ("kind", &texts.get(kind_key(&layout.generator))),
                            ("parts", &layout.parts.len().to_string()),
                            ("sheets", &count.to_string()),
                            (
                                "pages",
                                &pages_of_layout(self.store, self.products, layout)
                                    .map_or_else(|| "–".to_owned(), |pages| pages.to_string()),
                            ),
                        ],
                    );
                    let name = layout.name.clone();
                    let mixed = self.issues.iter().any(|issue| {
                        issue.code == IssueCode::MixedPageSizes
                            && matches!(issue.location, IssueLoc::Layout { id: l } if l == id)
                    });
                    ui.push_id(id, |ui| {
                        // The row takes a line of its own: the panel can be narrow, and the
                        // buttons would run out of it behind a long text.
                        let response = ui.selectable_label(active == Some(id), &text);
                        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &text));
                        if response.clicked() {
                            self.out.push(Out::Request(Box::new(show(doc, id))));
                        }
                        ui.horizontal(|ui| {
                            let last = at + 1 == ids.len();
                            let moves = [
                                (
                                    "panel-inspector-layout-up",
                                    "↑",
                                    at > 0,
                                    at.saturating_sub(1),
                                ),
                                ("panel-inspector-layout-down", "↓", !last, at + 1),
                            ];
                            for (key, glyph, can, to) in moves {
                                let label = texts.fmt(key, &[("name", &name)]);
                                let button = ui.add_enabled(
                                    can && !read_only,
                                    egui::Button::new(RichText::new(glyph).color(t.text_secondary)),
                                );
                                button.widget_info(|| {
                                    WidgetInfo::labeled(Role::Button, can && !read_only, &label)
                                });
                                if button.on_hover_text(&label).clicked() {
                                    self.out.push(Out::Request(Box::new(Request::Dispatch {
                                        doc,
                                        command: Command::MoveLayout {
                                            id,
                                            to: u32::try_from(to).unwrap_or(u32::MAX),
                                        },
                                        if_revision: None,
                                    })));
                                }
                            }
                            let copy =
                                texts.fmt("panel-inspector-layout-duplicate", &[("name", &name)]);
                            let button = ui.add_enabled(!read_only, egui::Button::new("+"));
                            button.widget_info(|| {
                                WidgetInfo::labeled(Role::Button, !read_only, &copy)
                            });
                            if button.on_hover_text(&copy).clicked() {
                                self.out
                                    .push(Out::Request(Box::new(duplicate_layout(doc, id))));
                            }
                            let remove =
                                texts.fmt("panel-inspector-layout-remove", &[("name", &name)]);
                            let button = ui.add_enabled(
                                !read_only,
                                egui::Button::new(RichText::new("✕").color(t.text_secondary)),
                            );
                            button.widget_info(|| {
                                WidgetInfo::labeled(Role::Button, !read_only, &remove)
                            });
                            if button.on_hover_text(&remove).clicked() {
                                self.out
                                    .push(Out::Request(Box::new(delete_layout(doc, id))));
                            }
                        });
                        if mixed {
                            let split = texts.get("panel-inspector-layout-split");
                            if ui
                                .add_enabled(!read_only, egui::Button::new(split))
                                .clicked()
                            {
                                self.out
                                    .push(Out::Request(Box::new(Request::SplitLayoutBySize {
                                        doc,
                                        layout: id,
                                        if_revision: None,
                                    })));
                            }
                        }
                        if let Some(target) = self.layout_target(id) {
                            self.sections(
                                ui,
                                Tab::Job,
                                Entity::Layout,
                                &[&target],
                                &["assignment"],
                            );
                        }
                    });
                    ui.add_space(space::S1);
                }
                self.new_layout_menu(ui);
            });
    }

    /// The menu for a new layout: one entry per kind.
    fn new_layout_menu(&mut self, ui: &mut Ui) {
        let texts = self.env.texts;
        let can = !self.draw.read_only && meta_of(self.store).is_some();
        let add = texts.get("panel-inspector-layout-add");
        let chosen = self.objects.parts.first().copied();
        ui.add_enabled_ui(can, |ui| {
            ui.menu_button(add, |ui| {
                for kind in LayoutKind::ALL {
                    if ui.button(texts.get(kind.name_key())).clicked() {
                        self.out.push(Out::NewLayout(kind, chosen));
                        ui.close();
                    }
                }
            });
        });
    }
}
