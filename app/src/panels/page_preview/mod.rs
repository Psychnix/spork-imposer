// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Page preview" (`docs/specs/ui/panels-core.md` 3.9): the first selected page, or
//! the page of the first selected slot, large, fitted into the panel, with the page boxes as
//! outlines that can be switched and the content area dashed.
//!
//! The picture is the source page as it is in the file (the adjustments of the logical page are
//! the business of the canvas); it comes from the tile service of the panels like the
//! thumbnails. A blank page and a placeholder are a rectangle with their size.

mod outlines;

use egui::{Align2, Color32, FontId, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo};
use spork_geom::Quadrant;
use spork_model::imposed::SourcePage;
use spork_model::job::PageKind;
use spork_model::{LogicalPage, PageId};
use spork_session::{DocId, SelectionItem, Slice, SliceData};

use self::outlines::{Kind, Outlines};
use super::frame;
use super::pages::model::{self, Lookup};
use super::pages::view;
use crate::canvas::colours::Colours;
use crate::canvas::pages::Pages;
use crate::canvas::scenes;
use crate::design::tokens::{size, space};
use crate::render::service::{PageInfo, Region};
use crate::shell::chrome::{Env, Out};

/// The edge of a page picture, as a fraction of the size of the panel, below which it is not
/// worth drawing.
const MIN_EDGE: f32 = 24.0;

/// The size a blank page is drawn in when no slot gives it one: A4, in points.
const BLANK_SIZE: (f64, f64) = (595.0, 842.0);

/// What the panel keeps between frames: which outlines are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Local {
    media: bool,
    crop: bool,
    bleed: bool,
    trim: bool,
    content: bool,
}

impl Default for Local {
    fn default() -> Self {
        Self {
            media: true,
            crop: true,
            bleed: true,
            trim: true,
            content: true,
        }
    }
}

impl Local {
    fn shown(self, kind: Kind) -> bool {
        match kind {
            Kind::Media => self.media,
            Kind::Crop => self.crop,
            Kind::Bleed => self.bleed,
            Kind::Trim => self.trim,
            Kind::Content => self.content,
        }
    }

    fn flag(&mut self, kind: Kind) -> &mut bool {
        match kind {
            Kind::Media => &mut self.media,
            Kind::Crop => &mut self.crop,
            Kind::Bleed => &mut self.bleed,
            Kind::Trim => &mut self.trim,
            Kind::Content => &mut self.content,
        }
    }
}

fn local_id(doc: DocId) -> egui::Id {
    egui::Id::unique(("page-preview", doc.0))
}

/// What the selection points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Subject {
    /// A logical page.
    Page(PageId),
    /// A slot of a sheet.
    Slot {
        layout: spork_model::common::LayoutId,
        sheet: u32,
        slot: spork_model::layout::SlotKey,
    },
}

/// The first selected page or slot.
fn subject_of(selection: &[SelectionItem]) -> Option<Subject> {
    selection.iter().find_map(|item| match item {
        SelectionItem::Page { id } => Some(Subject::Page(*id)),
        SelectionItem::Slot {
            layout,
            sheet,
            slot,
        } => Some(Subject::Slot {
            layout: *layout,
            sheet: *sheet,
            slot: *slot,
        }),
        _ => None,
    })
}

/// What is to be shown, once it is known.
enum Shown<'a> {
    /// Not known yet: the slices are on their way.
    Loading,
    /// The page is not in the job any more.
    Nothing,
    /// A page of the job at `number` in the pool.
    Page { number: u32, page: &'a LogicalPage },
    /// A slot without a page, with the size of its trim.
    EmptySlot { size: (f64, f64) },
}

/// The chunks of the pool the preview wants besides the first one, given what the lookup of its
/// page found: all of them while the page is not found, then the one that holds the page, so
/// that the store does not let it go while the page is shown.
fn pool_slices(found: Lookup<'_>) -> Vec<Slice> {
    match found {
        Lookup::Loading { total } if total > 0 => {
            // The page is somewhere in the pool: all of it, in chunks.
            model::wanted_chunks(total, true, (0, 0), 0)
        }
        Lookup::Found { index, .. } => model::chunk_slices(index, index, index + 1),
        Lookup::Loading { .. } | Lookup::Gone => Vec::new(),
    }
}

/// Draws the panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        note(ui, env, "ui-no-document");
        return;
    };
    let Some(store) = env.state.store_of(doc) else {
        note(ui, env, "ui-no-document");
        return;
    };
    let ctx = ui.ctx().clone();
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let selection = env
        .state
        .view(doc)
        .map(|view| view.selection.as_slice())
        .unwrap_or_default();
    let Some(subject) = subject_of(selection) else {
        note(ui, env, "panel-preview-empty");
        return;
    };

    // What the subject is: a page of the pool, directly or by way of a slot.
    let mut wanted = vec![Slice::Sources, scenes::pool()];
    let (page_id, empty, slot_size) = match subject {
        Subject::Page(page) => (Some(page), None, None),
        Subject::Slot {
            layout,
            sheet,
            slot,
        } => {
            wanted.push(Slice::Sheet {
                layout,
                index: sheet,
            });
            match placed(store, layout, sheet, slot) {
                Placed::Page(page, size) => (Some(page), None, Some(size)),
                Placed::Empty(size) => (None, Some(size), None),
                Placed::Loading => (None, None, None),
            }
        }
    };
    let found = page_id.map(|page| model::find_page(store, page));
    if let Some(found) = found {
        wanted.extend(pool_slices(found));
    }
    let shown = match (found, empty) {
        (Some(Lookup::Found { index, page }), _) => Shown::Page {
            number: u32::try_from(index + 1).unwrap_or(u32::MAX),
            page,
        },
        (Some(Lookup::Gone), _) => Shown::Nothing,
        (Some(Lookup::Loading { .. }), _) => Shown::Loading,
        (None, Some(size)) => Shown::EmptySlot { size },
        (None, None) => Shown::Loading,
    };

    // The source page of a page with content, and what the analysis says about it.
    let source = match &shown {
        Shown::Page { page, .. } => match &page.kind {
            PageKind::Content { source, page_index } => Some(SourcePage {
                source: *source,
                page_index: *page_index,
            }),
            _ => None,
        },
        _ => None,
    };
    if let Some(source) = source {
        wanted.push(Slice::Analysis {
            source: source.source,
        });
    }
    frame::want(&ctx, doc, wanted);
    let slices: Vec<Slice> = source
        .map(|page| Slice::Analysis {
            source: page.source,
        })
        .into_iter()
        .collect();
    let mut pages = Pages::of(store, &slices);
    let meta = source.and_then(|page| pages.page_meta(page));

    let outlines = meta.map(Outlines::of);
    let mut footer: Vec<String> = Vec::new();
    let (name, face) = match &shown {
        Shown::Loading => {
            note(ui, env, "panel-preview-loading");
            return;
        }
        Shown::Nothing => {
            note(ui, env, "panel-preview-gone");
            return;
        }
        Shown::EmptySlot { size } => {
            let text = frame::size_text(env, size.0, size.1);
            footer.push(text.clone());
            (
                env.texts
                    .fmt("panel-preview-name-empty-slot", &[("format", &text)]),
                Face::Blank { size: *size },
            )
        }
        Shown::Page { number, page } => {
            let number_text = number.to_string();
            match &page.kind {
                PageKind::Blank => (
                    env.texts
                        .fmt("panel-preview-name-blank", &[("number", &number_text)]),
                    Face::Blank {
                        // In a slot the blank page has the size of the slot; picked from the pool
                        // it has none, so it shows as a sheet of the usual size.
                        size: slot_size.unwrap_or(BLANK_SIZE),
                    },
                ),
                PageKind::Placeholder { size } => {
                    let (w, h) = (size.w.to_pt(), size.h.to_pt());
                    let text = frame::size_text(env, w, h);
                    footer.push(text.clone());
                    (
                        env.texts.fmt(
                            "panel-preview-name-placeholder",
                            &[("number", &number_text), ("format", &text)],
                        ),
                        Face::Placeholder { size: (w, h) },
                    )
                }
                PageKind::Content { .. } => match &outlines {
                    Some(o) => {
                        let trim = o.size_of(Kind::Trim).unwrap_or(o.media_size());
                        let text = frame::size_text(env, trim.0, trim.1);
                        for kind in Kind::ALL {
                            if let Some((w, h)) = o.size_of(kind) {
                                footer.push(env.texts.fmt(
                                    "panel-preview-box-size",
                                    &[
                                        ("box", &env.texts.get(kind.text_key())),
                                        ("size", &frame::size_text(env, w, h)),
                                    ],
                                ));
                            }
                        }
                        (
                            env.texts.fmt(
                                "panel-preview-name",
                                &[("number", &number_text), ("format", &text)],
                            ),
                            Face::Content,
                        )
                    }
                    None => {
                        note(ui, env, "panel-preview-loading");
                        return;
                    }
                },
            }
        }
    };

    // The row of outline switches.
    let colours = Colours::default();
    if outlines.is_some() {
        ui.horizontal_wrapped(|ui| {
            for kind in Kind::ALL {
                let defined = outlines.as_ref().is_some_and(|o| o.has(kind));
                let colour = kind.colour(&colours, env.t);
                let text = egui::RichText::new(env.texts.get(kind.text_key())).color(if defined {
                    colour
                } else {
                    env.t.text_secondary
                });
                let flag = local.flag(kind);
                let response = ui.add_enabled(defined, egui::Button::selectable(*flag, text));
                if response.clicked() {
                    *flag = !*flag;
                }
                if !defined {
                    response.on_disabled_hover_text(env.texts.get("panel-preview-box-not-set"));
                }
            }
        });
    }

    // The footer first, so that the picture gets what is left.
    let footer_height = if footer.is_empty() {
        0.0
    } else {
        // One line per three entries, at least one.
        (footer.len().div_ceil(3).max(1) as f32) * (size::MD + space::S2) + space::S2
    };
    let mut area = ui.available_rect_before_wrap();
    area.max.y = (area.max.y - footer_height).max(area.min.y);
    let area = area.shrink(space::S2);
    if area.width() < MIN_EDGE || area.height() < MIN_EDGE {
        ctx.data_mut(|d| d.insert_temp(id, local));
        return;
    }
    let response = ui.allocate_rect(area, Sense::click());

    let media_size = match (&face, &outlines) {
        (Face::Content, Some(o)) => o.media_size(),
        (Face::Blank { size } | Face::Placeholder { size }, _) => *size,
        (Face::Content, None) => BLANK_SIZE,
    };
    let page = view::fit(area, media_size.0 as f32, media_size.1 as f32);
    let painter = ui.painter_at(area);
    painter.rect_filled(page, 0.0, env.t.paper);

    match face {
        Face::Content => {
            if let (Some(o), Some(source)) = (&outlines, source) {
                paint_picture(ui, env, &mut pages, source, o, page);
                for kind in Kind::ALL {
                    if local.shown(kind)
                        && let Some(rect) = o.rect_of(kind, page)
                    {
                        paint_outline(&painter, kind, rect, kind.colour(&colours, env.t));
                    }
                }
            }
        }
        Face::Blank { .. } => {}
        Face::Placeholder { .. } => {
            let stroke = Stroke::new(1.0, env.t.text_secondary);
            painter.line_segment([page.left_top(), page.right_bottom()], stroke);
            painter.line_segment([page.right_top(), page.left_bottom()], stroke);
        }
    }
    painter.rect_stroke(
        page,
        0.0,
        Stroke::new(1.0, env.t.border_strong),
        StrokeKind::Inside,
    );

    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, &name));
    let response = response.on_hover_text(env.texts.get("panel-preview-open-inspector"));
    if response.double_clicked() {
        // The tab "Page" with the section "Boxes" comes with the Inspector (M9d); until then the
        // panel itself is shown.
        out.push(Out::Run(crate::commands::invocation::Invocation::with(
            "window.panel",
            serde_json::json!({ "panel": "inspector" }),
        )));
    }

    if !footer.is_empty() {
        let at = Rect::from_min_max(
            egui::pos2(area.min.x, area.max.y),
            egui::pos2(area.max.x, area.max.y + footer_height),
        );
        let mut footer_ui = ui.new_child(egui::UiBuilder::new().max_rect(at));
        footer_ui.horizontal_wrapped(|ui| {
            for line in &footer {
                ui.colored_label(env.t.text_secondary, line);
            }
        });
    }
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// How the page is drawn.
enum Face {
    /// The picture of the source page with its boxes.
    Content,
    /// A white rectangle.
    Blank {
        /// In points.
        size: (f64, f64),
    },
    /// A crossed rectangle.
    Placeholder {
        /// In points.
        size: (f64, f64),
    },
}

/// A short note in the middle of the panel.
fn note(ui: &mut Ui, env: &Env<'_>, key: &str) {
    ui.add_space(space::S3);
    ui.vertical_centered(|ui| {
        ui.colored_label(env.t.text_secondary, env.texts.get(key));
    });
}

/// The picture of the source page, in the place of its crop box.
fn paint_picture(
    ui: &Ui,
    env: &Env<'_>,
    pages: &mut Pages<'_>,
    source: SourcePage,
    outlines: &Outlines,
    page: Rect,
) {
    let picture = outlines.rect_of(Kind::Crop, page).unwrap_or(page);
    let painter = ui.painter().with_clip_rect(page);
    let info: Option<std::sync::Arc<PageInfo>> = pages.info(source);
    let drawing = info.and_then(|info| {
        let ppp = f64::from(ui.ctx().pixels_per_point());
        let edge = f64::from(picture.width().max(picture.height())) * ppp;
        env.thumbs
            .drawings(
                ui.ctx(),
                env.render,
                &env.state.settings,
                vec![frame::thumb(info, edge, Region::WHOLE)],
            )
            .into_iter()
            .next()
    });
    painter.rect_filled(picture, 0.0, Color32::WHITE);
    match drawing {
        Some(drawing) if !drawing.pieces.is_empty() => {
            view::pieces(
                &painter,
                picture,
                Quadrant::R0,
                false,
                Region::WHOLE,
                &drawing,
            );
        }
        _ => {
            painter.rect_filled(picture, 0.0, env.t.surface_3);
            painter.text(
                picture.center(),
                Align2::CENTER_CENTER,
                env.texts.get("panel-preview-no-image"),
                FontId::proportional(size::MD),
                env.t.text_secondary,
            );
        }
    }
}

/// An outline with a white hem, so that it can be seen over every picture; the content area is
/// dashed.
fn paint_outline(painter: &egui::Painter, kind: Kind, rect: Rect, colour: Color32) {
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        rect.left_top(),
    ];
    if kind == Kind::Content {
        let hem = Stroke::new(3.0, Color32::WHITE);
        painter.extend(egui::Shape::dashed_line(&corners, hem, 6.0, 4.0));
        painter.extend(egui::Shape::dashed_line(
            &corners,
            Stroke::new(1.5, colour),
            6.0,
            4.0,
        ));
    } else {
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(3.0, Color32::WHITE),
            StrokeKind::Middle,
        );
        painter.rect_stroke(rect, 0.0, Stroke::new(1.5, colour), StrokeKind::Middle);
    }
}

/// What a slot holds.
enum Placed {
    /// The sheet is not there yet.
    Loading,
    /// A page of the job, and the size of the slot it fills as the page itself stands (its head
    /// up), in points.
    Page(PageId, (f64, f64)),
    /// Nothing; the size of the slot.
    Empty((f64, f64)),
}

/// The page in a slot of a sheet.
fn placed(
    store: &crate::session::SliceStore,
    layout: spork_model::common::LayoutId,
    sheet: u32,
    slot: spork_model::layout::SlotKey,
) -> Placed {
    let Some(entry) = store.get(&Slice::Sheet {
        layout,
        index: sheet,
    }) else {
        return Placed::Loading;
    };
    let Some(SliceData::Sheet { sheet, .. }) = entry.data.as_ref() else {
        return Placed::Loading;
    };
    let surfaces = std::iter::once(&sheet.front).chain(sheet.back.as_ref());
    for surface in surfaces {
        if let Some(placement) = surface.placements.iter().find(|p| p.slot == slot) {
            let (w, h) = (placement.trim_rect.width(), placement.trim_rect.height());
            return match placement.logical_page {
                // A page whose head points to a side stands on its side in the slot.
                Some(page) if matches!(placement.head, Quadrant::R90 | Quadrant::R270) => {
                    Placed::Page(page, (h, w))
                }
                Some(page) => Placed::Page(page, (w, h)),
                None => Placed::Empty((w, h)),
            };
        }
    }
    Placed::Loading
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_page_or_slot_of_the_selection_is_shown() {
        let page = |n: u128| PageId(uuid::Uuid::from_u128(n));
        let selection = [
            SelectionItem::Layout {
                id: spork_model::common::LayoutId(uuid::Uuid::from_u128(9)),
            },
            SelectionItem::Page { id: page(4) },
            SelectionItem::Page { id: page(2) },
        ];
        assert_eq!(subject_of(&selection), Some(Subject::Page(page(4))));
        assert_eq!(subject_of(&selection[..1]), None);
        assert_eq!(subject_of(&[]), None);
    }

    #[test]
    fn the_chunk_of_the_shown_page_stays_wanted_and_a_missing_page_asks_for_the_whole_pool() {
        let page = LogicalPage {
            id: PageId(uuid::Uuid::from_u128(1)),
            kind: PageKind::Blank,
            label: None,
            adjust: spork_model::job::PageAdjust::default(),
        };
        let chunk = |start: u32| Slice::Pages {
            start,
            count: scenes::POOL_CHUNK,
        };
        // Found in the second chunk: that chunk, no other.
        let found = Lookup::Found {
            index: 1500,
            page: &page,
        };
        assert_eq!(pool_slices(found), vec![chunk(1000)]);
        // Found at the very start: the first one.
        let found = Lookup::Found {
            index: 0,
            page: &page,
        };
        assert_eq!(pool_slices(found), vec![chunk(0)]);
        // Not found yet in a pool of 2,500 pages: all three chunks.
        let wanted = pool_slices(Lookup::Loading { total: 2500 });
        for start in [0, 1000, 2000] {
            assert!(wanted.contains(&chunk(start)), "{wanted:?}");
        }
        // Nothing to ask for when the size is not known, or the page is not in the job.
        assert!(pool_slices(Lookup::Loading { total: 0 }).is_empty());
        assert!(pool_slices(Lookup::Gone).is_empty());
    }
}
