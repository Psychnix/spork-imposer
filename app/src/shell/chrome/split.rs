// SPDX-License-Identifier: GPL-3.0-or-later

//! The popover of `pages.split_spreads` (`docs/specs/ui/commands.md` 6): the two halves of each
//! selected page, cut at the middle of the trim box as the engine cuts them. "Split" sends
//! `split_spreads` for the pages that can be split, at the revision that was shown; "Cancel" and
//! `Esc` send nothing.

use crate::shell::confirmations::Question;
use egui::{Align2, Area, Context, Frame, Id, Key, Margin, Order, Rect, Role, Sense, Stroke};
use egui::{Ui, Vec2, WidgetInfo};
use spork_model::imposed::SourcePage;
use spork_model::job::{Job, PageKind, SpreadHalf};
use spork_model::{LogicalPage, PageId};
use spork_session::{Command, DocId, Request, Slice, SliceData, SpreadSplit, splittable};

use super::Shell;
use crate::canvas::pages::Pages;
use crate::design::Tokens;
use crate::design::tokens::{radius, space};
use crate::panels::frame;
use crate::panels::pages::view;
use crate::shell::windows::Key as Window;

/// The longest edge of a half in points.
const EDGE: f32 = 120.0;
/// The most height the list of pages takes.
const HEIGHT: f32 = 420.0;

/// What the popover was opened for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Ask {
    /// The document.
    doc: DocId,
    /// The selected pages.
    pages: Vec<PageId>,
    /// The window it was asked for in, `None` for the main window.
    pub(super) window: Option<Window>,
    /// "Don't ask again" is ticked.
    dont_ask: bool,
}

enum Choice {
    Split,
    Cancel,
}

/// The selected pages of the job: those that can be split with their number, and how many
/// cannot.
struct Listed<'a> {
    pages: Vec<(u32, &'a LogicalPage)>,
    skipped: usize,
}

fn listed<'a>(job: &'a Job, selected: &[PageId]) -> Listed<'a> {
    let mut pages = Vec::new();
    let mut skipped = 0;
    for (number, page) in (1_u32..).zip(job.pages.iter()) {
        if !selected.contains(&page.id) {
            continue;
        }
        if splittable(job, page.id) {
            pages.push((number, page));
        } else {
            skipped += 1;
        }
    }
    Listed { pages, skipped }
}

fn source_of(page: &LogicalPage) -> Option<SourcePage> {
    match page.kind {
        PageKind::Content { source, page_index } => Some(SourcePage { source, page_index }),
        _ => None,
    }
}

impl Shell {
    /// Opens the popover for `pages` of `doc`.
    pub(super) fn open_split(&mut self, ctx: &Context, doc: DocId, pages: Vec<PageId>) {
        if pages.is_empty() {
            return;
        }
        self.split = Some(Ask {
            doc,
            pages,
            window: self.scope.clone(),
            dont_ask: false,
        });
        ctx.request_repaint();
    }

    /// The popover, while it is open. Called once per frame of each window: it is drawn in the
    /// window that asked for it while that shows its document, and goes when the document closes.
    pub(super) fn split_popover(&mut self, ctx: &Context, t: &Tokens) {
        let Some(ask) = self.split.clone() else {
            return;
        };
        if self.connection.state().document(ask.doc).is_none() {
            self.split = None;
            return;
        }
        if ask.window != self.scope || self.active != Some(ask.doc) {
            return;
        }
        let slices = self.split_slices(&ask);
        for slice in &slices {
            self.connection.want(ask.doc, slice);
        }
        // A kept answer splits as soon as the job is there; with nothing to split the popover
        // opens and says why.
        if self.confirmations.get(Question::SplitSpreads) == Some("split")
            && self
                .split_job(ask.doc)
                .is_some_and(|(job, _)| !listed(job, &ask.pages).pages.is_empty())
        {
            self.split_confirmed(&ask);
            return;
        }
        let mut choice = None;
        let mut dont_ask = ask.dont_ask;
        Area::new(Id::unique("split-spreads"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(t.surface_2)
                    .stroke(Stroke::new(1.0, t.border_strong))
                    .corner_radius(radius::CARD)
                    .inner_margin(Margin::same(space::S3 as i8))
                    .show(ui, |ui| {
                        choice = self.split_content(ui, t, &ask, &slices, &mut dont_ask);
                    });
            });
        if let Some(open) = &mut self.split {
            open.dont_ask = dont_ask;
        }
        if choice.is_none() && ctx.input(|i| i.key_pressed(Key::Escape)) {
            choice = Some(Choice::Cancel);
        }
        match choice {
            None => {}
            Some(Choice::Cancel) => self.split = None,
            Some(Choice::Split) => {
                if dont_ask {
                    self.confirmations.remember(Question::SplitSpreads, "split");
                }
                self.split_confirmed(&ask);
            }
        }
    }

    /// The job, the sources and the analyses of the sources of the selected pages.
    fn split_slices(&self, ask: &Ask) -> Vec<Slice> {
        let mut slices = vec![Slice::Job, Slice::Sources];
        if let Some((job, _)) = self.split_job(ask.doc) {
            for (_, page) in listed(job, &ask.pages).pages {
                if let Some(source) = source_of(page) {
                    let slice = Slice::Analysis {
                        source: source.source,
                    };
                    if !slices.contains(&slice) {
                        slices.push(slice);
                    }
                }
            }
        }
        slices
    }

    /// The job as far as it has arrived, with the revision it is valid at.
    fn split_job(&self, doc: DocId) -> Option<(&Job, u64)> {
        let entry = self.connection.state().store_of(doc)?.get(&Slice::Job)?;
        match &entry.data {
            Some(SliceData::Job { job }) => Some((job, entry.valid_at)),
            _ => None,
        }
    }

    fn split_content(
        &self,
        ui: &mut Ui,
        t: &Tokens,
        ask: &Ask,
        slices: &[Slice],
        dont_ask: &mut bool,
    ) -> Option<Choice> {
        let texts = &self.texts;
        let mut choice = None;
        ui.set_width(2.0 * EDGE + 4.0 * space::S4);
        ui.label(egui::RichText::new(texts.get("ui-split-title")).strong());
        ui.add_space(space::S2);
        let listed = self
            .split_job(ask.doc)
            .map(|(job, _)| listed(job, &ask.pages));
        let splittable = listed.as_ref().map_or(0, |l| l.pages.len());
        match (&listed, self.connection.state().store_of(ask.doc)) {
            (Some(listed), Some(store)) => {
                let mut pages = Pages::of(store, slices);
                egui::ScrollArea::vertical()
                    .max_height(HEIGHT)
                    .show(ui, |ui| {
                        for &(number, page) in &listed.pages {
                            self.split_row(ui, t, &mut pages, number, page);
                        }
                    });
                if listed.skipped > 0 {
                    let count = listed.skipped.to_string();
                    ui.colored_label(
                        t.text_secondary,
                        texts.fmt("ui-split-skipped", &[("count", &count)]),
                    );
                }
            }
            _ => {
                ui.colored_label(t.text_secondary, texts.get("ui-split-loading"));
            }
        }
        ui.add_space(space::S2);
        ui.checkbox(dont_ask, texts.get("ui-confirm-dont-ask"));
        ui.horizontal(|ui| {
            let confirm = egui::Button::new(texts.get("ui-split-confirm"));
            if ui.add_enabled(splittable > 0, confirm).clicked() {
                choice = Some(Choice::Split);
            }
            if ui.button(texts.get("ui-split-cancel")).clicked() {
                choice = Some(Choice::Cancel);
            }
        });
        choice
    }

    /// The number of a page and its two halves.
    fn split_row(
        &self,
        ui: &mut Ui,
        t: &Tokens,
        pages: &mut Pages<'_>,
        number: u32,
        page: &LogicalPage,
    ) {
        let number = number.to_string();
        ui.label(self.texts.fmt("ui-split-page", &[("number", &number)]));
        ui.horizontal(|ui| {
            for (half, key) in [
                (SpreadHalf::Left, "ui-split-left"),
                (SpreadHalf::Right, "ui-split-right"),
            ] {
                let mut adjust = page.adjust.clone();
                adjust.spread_half = Some(half);
                let name = self.texts.get(key);
                let alt = self
                    .texts
                    .fmt("ui-split-picture", &[("number", &number), ("half", &name)]);
                let source = source_of(page);
                let part = source.and_then(|sp| pages.part(sp, &adjust));
                // Without an analysis yet the halves are empty boxes of the usual shape.
                let (w, h) = part.as_ref().map_or((1.0, 1.414), |p| p.size);
                let turned = adjust.rotate.turns() % 2 == 1;
                let (w, h) = if turned { (h, w) } else { (w, h) };
                let scale = f64::from(EDGE) / w.max(h);
                let size = Vec2::new((w * scale) as f32, (h * scale) as f32);
                ui.vertical(|ui| {
                    let (at, response) = ui.allocate_exact_size(size, Sense::hover());
                    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, &alt));
                    ui.painter().rect_filled(at, 0.0, t.surface_3);
                    if ui.is_rect_visible(at)
                        && let (Some(sp), Some(part)) = (source, part)
                    {
                        self.split_picture(ui, pages, sp, &adjust, &part, at);
                    }
                    ui.painter().rect_stroke(
                        at,
                        0.0,
                        Stroke::new(1.0, t.border_strong),
                        egui::StrokeKind::Inside,
                    );
                    ui.label(name);
                });
                ui.add_space(space::S2);
            }
        });
    }

    fn split_picture(
        &self,
        ui: &Ui,
        pages: &mut Pages<'_>,
        source: SourcePage,
        adjust: &spork_model::job::PageAdjust,
        part: &crate::canvas::pages::Part,
        at: Rect,
    ) {
        let (Some(info), Some(image)) = (pages.info(source), pages.image(source)) else {
            return;
        };
        // The whole image is asked for at the zoom the half needs.
        let whole = image.rect.width().max(image.rect.height());
        let widen = whole / part.size.0.max(part.size.1);
        let ppp = f64::from(ui.ctx().pixels_per_point());
        let edge = f64::from(at.width().max(at.height())) * ppp * widen;
        let drawing = self.thumbs.drawings(
            ui.ctx(),
            &self.render,
            &self.connection.state().settings,
            vec![frame::thumb(info, edge, part.of)],
        );
        if let Some(drawing) = drawing.first() {
            view::pieces(
                ui.painter(),
                at,
                adjust.rotate,
                adjust.mirror,
                part.of,
                drawing,
            );
        }
    }

    fn split_confirmed(&mut self, ask: &Ask) {
        let Some((job, revision)) = self.split_job(ask.doc) else {
            return;
        };
        let pages: Vec<SpreadSplit> = listed(job, &ask.pages)
            .pages
            .into_iter()
            .map(|(_, page)| SpreadSplit {
                page: page.id,
                left: PageId::from(uuid::Uuid::now_v7()),
                right: PageId::from(uuid::Uuid::now_v7()),
            })
            .collect();
        self.split = None;
        if pages.is_empty() {
            return;
        }
        self.connection.send(Request::Dispatch {
            doc: ask.doc,
            command: Command::SplitSpreads { pages },
            if_revision: Some(revision),
        });
    }
}
