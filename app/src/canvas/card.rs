// SPDX-License-Identifier: GPL-3.0-or-later

//! The hover card (spec `canvas.md` 8): what the pointer rests on, said in a few lines.
//!
//! The card comes up after half a second of rest over a slot or a mark with the tool Select,
//! Transform or Assign, and goes when the pointer moves, a key or a button goes down, or a
//! gesture starts. With `Alt` held it stays and its text can be selected. The lines are made from
//! what the window already holds (the placement, the analysis of the source, the findings), so
//! showing a card asks the session for nothing.

use egui::{Area, Event, Frame as Pane, Label, Order, Pos2, RichText, Sense, Vec2};
use spork_canvas::ScreenPoint;
use spork_canvas::gesture::Context;
use spork_canvas::hit::{self, HitOptions, ItemId};
use spork_geom::{DecimalStyle, Insets, Length, Quadrant, Rect, Side, Unit};
use spork_model::imposed::{MarkGeom, MarkOrigin, PlacedMark, Placement};
use spork_model::job::{BleedMode, SourceStatus};
use spork_model::layout::{Layout, SlotKey};
use spork_model::marks::{MarkAnchor, MarkDefRef, MarkKind};
use spork_model::{ImposedSheet, Issue, IssueLoc, Severity};
use spork_session::Tool;

use super::dimensions::{style_of, unit_text};
use super::gestures::{Frame, Input, Pointer};
use super::pages::Pages;
use crate::design::icons::{self, Icon};
use crate::design::size;
use crate::texts::Texts;

/// How long the pointer rests before the card comes up, in seconds.
pub const REST_SECONDS: f64 = 0.5;

/// How far the pointer may move and still rest, in pixels.
const REST_PX: f32 = 4.0;

/// How many findings of a slot the card lists before it says how many more there are.
const MOST_ISSUES: usize = 3;

/// Where the card lies relative to the pointer, in pixels.
const OFFSET: Vec2 = Vec2::new(14.0, 18.0);

/// The widest the card gets, in pixels.
const MAX_WIDTH: f32 = 340.0;

/// What a line of the card says (the numbers are those of the list in spec 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// 1: page and slot.
    Slot,
    /// 2: file and page of the source.
    Source,
    /// 3: format of the source page and, if another, of the slot.
    Format,
    /// 4: scale.
    Scale,
    /// 5: rotation.
    Rotation,
    /// 6: bleed.
    Bleed,
    /// 7: creep.
    Creep,
    /// 8: position by hand.
    Override,
    /// 9: a finding of the slot.
    Issue,
    /// 9: the findings beyond the ones that are listed.
    More,
    /// A mark: name and kind.
    Mark,
    /// A mark: the anchor.
    Anchor,
    /// A mark: it comes from a mark set.
    Set,
}

/// One line of the card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// What it says.
    pub kind: LineKind,
    /// A symbol before the text (the status of the source, the severity of a finding).
    pub icon: Option<Icon>,
    /// The text.
    pub text: String,
}

fn line(kind: LineKind, text: String) -> Line {
    Line {
        kind,
        icon: None,
        text,
    }
}

/// What the lines are made from.
#[allow(
    missing_debug_implementations,
    reason = "borrows the state of the frame"
)]
pub struct Facts<'a> {
    /// The texts of the language.
    pub texts: &'a Texts,
    /// The display unit.
    pub unit: Unit,
    /// How numbers are written.
    pub style: DecimalStyle,
    /// The sources of the sheet and their analysis.
    pub pages: &'a Pages<'a>,
    /// The findings that name the sheet or a slot on it.
    pub issues: &'a [Issue],
    /// The layout.
    pub layout: &'a Layout,
    /// The sheet.
    pub sheet: &'a ImposedSheet,
}

impl Facts<'_> {
    /// A length in the display unit, without the unit: what the eye needs (two places for
    /// millimetres and points, three for centimetres and inches), not what a field keeps.
    fn length(&self, pt: f64) -> String {
        let places = match self.unit {
            Unit::Cm | Unit::In => 3,
            _ => 2,
        };
        crate::inspector::units::display_number(
            Length::from_pt_in(pt, self.unit).value(),
            places,
            self.style,
        )
    }

    /// A length in the display unit, with the unit.
    fn with_unit(&self, pt: f64) -> String {
        format!("{} {}", self.length(pt), unit_text(self.unit))
    }

    /// Width and height as "w × h unit".
    fn size_text(&self, w: f64, h: f64) -> String {
        format!(
            "{} \u{d7} {} {}",
            self.length(w),
            self.length(h),
            unit_text(self.unit)
        )
    }

    /// Four edges: one value when they are alike, else all four.
    fn insets(&self, i: Insets) -> String {
        let alike = |a: f64, b: f64| (a - b).abs() < 0.005;
        if alike(i.left, i.right) && alike(i.left, i.top) && alike(i.left, i.bottom) {
            return self.with_unit(i.left);
        }
        self.texts.fmt(
            "canvas-card-edges",
            &[
                ("left", &self.length(i.left)),
                ("right", &self.length(i.right)),
                ("bottom", &self.length(i.bottom)),
                ("top", &self.length(i.top)),
                ("unit", unit_text(self.unit)),
            ],
        )
    }
}

/// The lines of the card of a slot (spec 8, lines 1 to 9). A value that is not there leaves its
/// line out.
#[must_use]
pub fn slot_lines(f: &Facts<'_>, side: Side, placement: &Placement) -> Vec<Line> {
    let texts = f.texts;
    let mut lines = Vec::new();
    let side_word = texts.get(match side {
        Side::Front => "canvas-card-side-front",
        Side::Back => "canvas-card-side-back",
    });
    let slot = (placement.slot.index + 1).to_string();
    lines.push(line(
        LineKind::Slot,
        match placement.folio {
            Some(folio) => texts.fmt(
                "canvas-card-slot",
                &[
                    ("folio", &folio.to_string()),
                    ("slot", &slot),
                    ("side", &side_word),
                ],
            ),
            None => texts.fmt(
                "canvas-card-slot-blank",
                &[("slot", &slot), ("side", &side_word)],
            ),
        },
    ));

    let ctm = placement.ctm;
    if let Some(page) = placement.source {
        let file = f
            .pages
            .file_name(page.source)
            .unwrap_or_else(|| texts.get("canvas-card-source-unknown"));
        lines.push(Line {
            kind: LineKind::Source,
            icon: f.pages.source(page.source).map(|doc| match doc.status {
                SourceStatus::Ok => Icon::Check,
                SourceStatus::Missing => Icon::Error,
                SourceStatus::Changed => Icon::Warning,
            }),
            text: texts.fmt(
                "canvas-card-source",
                &[
                    ("file", &file),
                    ("page", &(page.page_index + 1).to_string()),
                ],
            ),
        });
        // What the page is worth is known once its analysis is there.
        let meta = f.pages.page_meta(page);
        if let Some(meta) = meta {
            let boxes = meta.boxes.effective();
            let (w, h) = (boxes.trim.width(), boxes.trim.height());
            // A slot that holds the page on its side shows its width where the page has height.
            let on_side = ctm.b.abs() > ctm.a.abs();
            let seen = if on_side { (h, w) } else { (w, h) };
            let slot_size = (placement.trim_rect.width(), placement.trim_rect.height());
            let differs =
                (slot_size.0 - seen.0).abs() > 0.05 || (slot_size.1 - seen.1).abs() > 0.05;
            let page_text = f.size_text(w, h);
            lines.push(line(
                LineKind::Format,
                if differs {
                    texts.fmt(
                        "canvas-card-format-slot",
                        &[
                            ("page", &page_text),
                            ("slot", &f.size_text(slot_size.0, slot_size.1)),
                        ],
                    )
                } else {
                    texts.fmt("canvas-card-format", &[("page", &page_text)])
                },
            ));
        }
        // The matrix goes from the page's own user space, which a user unit scales.
        let unit = meta
            .map(|m| m.boxes.user_unit)
            .filter(|u| u.is_finite() && *u > 0.0)
            .unwrap_or(1.0);
        let percent = ctm.a.hypot(ctm.b) / unit * 100.0;
        lines.push(line(
            LineKind::Scale,
            texts.fmt(
                "canvas-card-scale",
                &[("percent", &percent_text(percent, f.style))],
            ),
        ));
        let available = meta.and_then(|meta| {
            let boxes = meta.boxes.effective();
            let back = boxes.to_page.inverse()?;
            let on_sheet = |r: Rect| ctm.apply_rect(back.apply_rect(r));
            let (trim, bleed) = (on_sheet(boxes.trim), on_sheet(boxes.bleed));
            Some(Insets {
                left: (trim.x0 - bleed.x0).max(0.0),
                right: (bleed.x1 - trim.x1).max(0.0),
                top: (bleed.y1 - trim.y1).max(0.0),
                bottom: (trim.y0 - bleed.y0).max(0.0),
            })
        });
        lines.push(bleed_line(f, placement, available));
    }
    lines.push(line(
        LineKind::Rotation,
        texts.fmt(
            "canvas-card-rotation",
            &[("degrees", &degrees(placement.head).to_string())],
        ),
    ));
    let creep = placement.creep_shift.x.hypot(placement.creep_shift.y);
    if creep > 0.005 {
        lines.push(line(
            LineKind::Creep,
            texts.fmt("canvas-card-creep", &[("shift", &f.with_unit(creep))]),
        ));
    }
    if placement.is_override {
        lines.push(line(LineKind::Override, texts.get("canvas-card-override")));
    }
    lines.extend(issue_lines(f, placement.slot));
    lines
}

/// The bleed line: what the source has beyond its trim, and what the slot uses of it.
fn bleed_line(f: &Facts<'_>, placement: &Placement, available: Option<Insets>) -> Line {
    let texts = f.texts;
    let trim = placement.trim_rect;
    let used = placement
        .clip
        .bounds()
        .map_or_else(Insets::default, |clip| Insets {
            left: (trim.x0 - clip.x0).max(0.0),
            right: (clip.x1 - trim.x1).max(0.0),
            top: (clip.y1 - trim.y1).max(0.0),
            bottom: (trim.y0 - clip.y0).max(0.0),
        });
    let used_text = f.insets(used);
    let text = match (placement.generated_bleed, available) {
        (Some(generated), _) => texts.fmt(
            "canvas-card-bleed-generated",
            &[
                (
                    "mode",
                    &texts.get(match generated.mode {
                        BleedMode::Mirror => "canvas-card-bleed-mirror",
                        BleedMode::Stretch => "canvas-card-bleed-stretch",
                        BleedMode::Scale => "canvas-card-bleed-scale",
                    }),
                ),
                ("used", &used_text),
            ],
        ),
        (None, Some(available)) => texts.fmt(
            "canvas-card-bleed",
            &[("available", &f.insets(available)), ("used", &used_text)],
        ),
        (None, None) => texts.fmt("canvas-card-bleed-used", &[("used", &used_text)]),
    };
    line(LineKind::Bleed, text)
}

/// The findings of a slot: up to three with their symbol, then how many more there are.
pub(super) fn issue_lines(f: &Facts<'_>, slot: SlotKey) -> Vec<Line> {
    let (layout, index) = (f.sheet.id.layout, f.sheet.id.index);
    let mine: Vec<&Issue> = f
        .issues
        .iter()
        .filter(|issue| {
            matches!(&issue.location, IssueLoc::Slot { layout: l, sheet: i, slot: s }
                if *l == layout && *i == index && *s == slot)
        })
        .collect();
    let mut lines: Vec<Line> = mine
        .iter()
        .take(MOST_ISSUES)
        .map(|issue| Line {
            kind: LineKind::Issue,
            icon: Some(match issue.severity {
                Severity::Error => Icon::Error,
                Severity::Warning => Icon::Warning,
                Severity::Info => Icon::Info,
            }),
            text: f.texts.issue(issue),
        })
        .collect();
    if mine.len() > MOST_ISSUES {
        lines.push(line(
            LineKind::More,
            f.texts.fmt(
                "canvas-card-more",
                &[("count", &(mine.len() - MOST_ISSUES).to_string())],
            ),
        ));
    }
    lines
}

/// The definition of a mark of the layout. A mark from the library or a mark set has none here
/// (the window does not hold the assets).
pub(super) fn inline_def<'a>(
    f: &'a Facts<'_>,
    mark: &PlacedMark,
) -> Option<&'a spork_model::marks::MarkDef> {
    match &mark.origin {
        MarkOrigin::Instance { id, .. } => f.layout.marks.iter().find(|m| m.id == *id),
        _ => None,
    }
    .and_then(|instance| match &instance.def {
        MarkDefRef::Inline { def } => Some(&**def),
        MarkDefRef::Library { .. } => None,
    })
}

/// The short card of a mark: its name and kind and its anchor, or where it comes from when the
/// window does not hold its definition.
#[must_use]
pub fn mark_lines(f: &Facts<'_>, mark: &PlacedMark) -> Vec<Line> {
    let texts = f.texts;
    if let Some(def) = inline_def(f, mark) {
        return vec![
            line(
                LineKind::Mark,
                texts.fmt(
                    "canvas-card-mark",
                    &[
                        ("name", &def.name),
                        ("kind", &texts.get(mark_kind_id(&def.kind))),
                    ],
                ),
            ),
            line(
                LineKind::Anchor,
                texts.fmt(
                    "canvas-card-anchor",
                    &[("anchor", &texts.get(anchor_id(&def.anchor)))],
                ),
            ),
        ];
    }
    match &mark.origin {
        MarkOrigin::Set { .. } => {
            // What the drawing says of the kind: crop marks, a line of text, a barcode.
            let kind = match &mark.geom {
                _ if mark.crop => Some("mark-kind-crop"),
                MarkGeom::Text { .. } => Some("mark-kind-text"),
                MarkGeom::Barcode { .. } => Some("mark-kind-barcode"),
                _ => None,
            };
            vec![
                line(
                    LineKind::Mark,
                    texts.get(kind.unwrap_or("canvas-card-mark-plain")),
                ),
                line(LineKind::Set, texts.get("canvas-card-mark-set")),
            ]
        }
        MarkOrigin::Instance { .. } => {
            vec![line(LineKind::Mark, texts.get("canvas-card-mark-library"))]
        }
        MarkOrigin::Tiling { .. } => {
            vec![line(LineKind::Mark, texts.get("canvas-card-mark-tiling"))]
        }
        MarkOrigin::RegistrationTest => {
            vec![line(LineKind::Mark, texts.get("canvas-card-mark-test"))]
        }
    }
}

/// The Fluent id of a kind of mark.
pub(crate) fn mark_kind_id(kind: &MarkKind) -> &'static str {
    match kind {
        MarkKind::Crop { .. } => "mark-kind-crop",
        MarkKind::Bleed { .. } => "mark-kind-bleed",
        MarkKind::Fold { .. } => "mark-kind-fold",
        MarkKind::Collating { .. } => "mark-kind-collating",
        MarkKind::Registration { .. } => "mark-kind-registration",
        MarkKind::CenterMark { .. } => "mark-kind-center",
        MarkKind::SideLay { .. } => "mark-kind-side_lay",
        MarkKind::Gripper { .. } => "mark-kind-gripper",
        MarkKind::ColorBar { .. } => "mark-kind-color_bar",
        MarkKind::Text { .. } => "mark-kind-text",
        MarkKind::Numbering { .. } => "mark-kind-numbering",
        MarkKind::Barcode { .. } => "mark-kind-barcode",
        MarkKind::Shape { .. } => "mark-kind-shape",
        MarkKind::Image { .. } => "mark-kind-image",
        MarkKind::PdfMark { .. } => "mark-kind-pdf",
        MarkKind::CutterRegistration { .. } => "mark-kind-cutter_registration",
    }
}

/// The Fluent id of what a mark is anchored to.
fn anchor_id(anchor: &MarkAnchor) -> &'static str {
    match anchor {
        MarkAnchor::Sheet(_) => "canvas-card-anchor-sheet",
        MarkAnchor::Plate(_) => "canvas-card-anchor-plate",
        MarkAnchor::PrintableArea(_) => "canvas-card-anchor-printable",
        MarkAnchor::LayoutBlock(_) => "canvas-card-anchor-block",
        MarkAnchor::Slot { .. } => "canvas-card-anchor-slot",
        MarkAnchor::SignatureSpine { .. } => "canvas-card-anchor-spine",
        MarkAnchor::FoldLine { .. } => "canvas-card-anchor-fold",
        MarkAnchor::CutLine { .. } => "canvas-card-anchor-cut",
    }
}

/// The head of the page as degrees.
fn degrees(head: Quadrant) -> u32 {
    90 * u32::from(head.turns())
}

/// A percentage with at most one decimal and no trailing zeros: `100`, `98,5`.
fn percent_text(percent: f64, style: DecimalStyle) -> String {
    crate::inspector::units::display_number(percent, 1, style)
}

/// What the pointer rests on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A slot of a side.
    Slot(Side, SlotKey),
    /// A mark of a side, by its index in `surface.marks`.
    Mark(Side, usize),
}

/// Where the pointer has rested, and since when.
#[derive(Clone, Copy, Debug)]
struct Rest {
    at: Pos2,
    since: f64,
    target: Option<Target>,
}

/// The card that is shown.
#[derive(Clone, Copy, Debug)]
struct Shown {
    target: Target,
    /// Where the pointer was when it came up.
    at: Pos2,
}

/// The hover card of a window.
#[derive(Debug, Default)]
pub struct State {
    rest: Option<Rest>,
    shown: Option<Shown>,
    /// After a press or a key the card stays away until the pointer has moved from here.
    quiet: Option<Pos2>,
    /// The lines of the card that was drawn last.
    lines: Vec<Line>,
}

impl State {
    /// The lines of the card that is shown, empty when there is none.
    #[must_use]
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// Whether a card is shown.
    #[must_use]
    pub fn is_shown(&self) -> bool {
        self.shown.is_some()
    }

    /// Takes the card away.
    pub fn clear(&mut self) {
        self.rest = None;
        self.shown = None;
        self.lines.clear();
    }

    /// What the pointer is over, among what has a card.
    fn target_at(f: &Frame<'_>, ctx: &Context<'_>, at: Pos2) -> Option<Target> {
        let screen = ScreenPoint::new(
            f64::from(at.x - f.area.min.x),
            f64::from(at.y - f.area.min.y),
        );
        let world = ctx.viewport.to_world(screen);
        let panel = f.arrangement.panel_at(world, f.loaded.sheet.paper_rect)?;
        let scene = ctx.scenes.iter().find(|scene| scene.side == panel.side)?;
        // What is not drawn cannot be rested on: a hidden mark or guide leaves the card to the
        // slot under it, as it leaves it the press.
        let opts = HitOptions {
            marks: ctx.marks_shown,
            guides: ctx.guides_shown,
            ..HitOptions::at_zoom(ctx.viewport.zoom)
        };
        let found = hit::hit(scene, panel.to_sheet(world), &opts)?;
        match found {
            ItemId::Slot(key) | ItemId::Handle(key, _) => Some(Target::Slot(panel.side, key)),
            ItemId::Mark(index) => Some(Target::Mark(panel.side, index)),
            _ => None,
        }
    }

    /// Follows the pointer for one frame and draws the card when it is due. `busy` says a
    /// gesture runs.
    pub(super) fn frame(&mut self, f: &Frame<'_>, ctx: &Context<'_>, input: &Input, busy: bool) {
        let hover = input
            .hover
            .map(|p| Pos2::new(f.area.min.x + p.x as f32, f.area.min.y + p.y as f32));
        let pressed = input
            .pointer
            .iter()
            .any(|e| matches!(e, Pointer::Press(..) | Pointer::Ruler(..)));
        let typed = f.ui.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, Event::Key { pressed: true, .. } | Event::Text(_)))
        });
        let tool_ok = matches!(ctx.tool, Tool::Select | Tool::Transform | Tool::Assign);
        if busy || !tool_ok || pressed || typed {
            if pressed || typed {
                // It stays away until the pointer has moved on from where it was.
                self.quiet = hover;
            }
            self.clear();
            return;
        }
        if let (Some(quiet), Some(at)) = (self.quiet, hover) {
            if quiet.distance(at) <= REST_PX {
                return;
            }
            self.quiet = None;
        }
        // A card that is up goes when the pointer has left the place it came up at, unless `Alt`
        // holds it there.
        if let Some(shown) = self.shown
            && !input.mods.alt
            && hover.is_none_or(|at| at.distance(shown.at) > REST_PX)
        {
            self.clear();
        }
        if self.shown.is_none() {
            let Some(at) = hover else {
                self.rest = None;
                return;
            };
            let target = Self::target_at(f, ctx, at);
            let rest = match self.rest {
                Some(rest) if rest.at.distance(at) <= REST_PX && rest.target == target => rest,
                _ => Rest {
                    at,
                    since: input.time,
                    target,
                },
            };
            self.rest = Some(rest);
            let Some(target) = rest.target else { return };
            let waited = input.time - rest.since;
            if waited < REST_SECONDS {
                f.ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(
                        REST_SECONDS - waited,
                    ));
                return;
            }
            self.shown = Some(Shown {
                target,
                at: rest.at,
            });
        }
        self.draw(f, input.mods.alt);
    }

    /// Makes the lines of the card and draws it right below the pointer.
    fn draw(&mut self, f: &Frame<'_>, alt: bool) {
        let Some(shown) = self.shown else { return };
        let pages = Pages::new(f.env.store, f.loaded);
        let facts = Facts {
            texts: f.env.texts,
            unit: spork_canvas::ruler::unit_of(f.env.settings.units),
            style: style_of(f.env.texts),
            pages: &pages,
            issues: f.loaded.issues,
            layout: f.loaded.layout,
            sheet: f.loaded.sheet,
        };
        let surface = |side: Side| match side {
            Side::Front => Some(&f.loaded.sheet.front),
            Side::Back => f.loaded.sheet.back.as_ref(),
        };
        let lines = match shown.target {
            Target::Slot(side, key) => surface(side)
                .and_then(|s| s.placements.iter().find(|p| p.slot == key))
                .map(|p| slot_lines(&facts, side, p)),
            Target::Mark(side, index) => surface(side)
                .and_then(|s| s.marks.get(index))
                .map(|m| mark_lines(&facts, m)),
        };
        let Some(lines) = lines else {
            // What the card was about is gone: the sheet changed under it.
            self.clear();
            return;
        };
        let tokens = f.env.tokens;
        Area::new(f.ui.scope_id().with("hover-card"))
            .order(Order::Tooltip)
            .fixed_pos(shown.at + OFFSET)
            .constrain_to(f.area)
            .interactable(alt)
            .show(f.ui.ctx(), |ui| {
                Pane::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(MAX_WIDTH);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for line in &lines {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.spacing_mut().interact_size.y = 14.0;
                            if let Some(icon) = line.icon {
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                                let colour = match icon {
                                    Icon::Error => tokens.danger,
                                    Icon::Warning => tokens.warning,
                                    Icon::Check => tokens.success,
                                    _ => tokens.info,
                                };
                                icons::paint(ui.painter(), rect, icon, colour);
                            }
                            ui.add(
                                Label::new(
                                    RichText::new(&line.text)
                                        .size(size::SM)
                                        .color(tokens.text_primary),
                                )
                                .selectable(alt),
                            );
                        });
                    }
                });
            });
        self.lines = lines;
    }
}

#[cfg(test)]
mod tests {
    use spork_geom::{PageBoxes, Point};
    use spork_i18n::Lang;
    use spork_model::MarkId;
    use spork_model::analysis::{PageMeta, SourceMeta};
    use spork_model::common::AssetId;
    use spork_model::imposed::BleedGen;
    use spork_model::issue::IssueCode;
    use spork_session::{Slice, SliceData};

    use super::*;
    use crate::canvas::scenes::{self, Loaded};
    use crate::canvas::testing::store_of;
    use crate::session::SliceStore;

    /// The store of a recording, with an analysis of A5 pages for each of its sources.
    fn with_analysis(name: &str) -> (SliceStore, spork_session::ViewState) {
        let (mut store, view) = store_of(name);
        let sources: Vec<_> = match store.get(&Slice::Sources).and_then(|e| e.data.as_ref()) {
            Some(SliceData::Sources { sources }) => sources.iter().map(|s| s.id).collect(),
            _ => Vec::new(),
        };
        let a5 = Rect::new(0.0, 0.0, 419.53, 595.28);
        for source in sources {
            let meta = SourceMeta {
                pdf_version: "1.7".into(),
                pages: (0..32)
                    .map(|_| PageMeta {
                        boxes: PageBoxes::media_only(a5),
                        spot_colors: Vec::new(),
                        objects: None,
                    })
                    .collect(),
                spot_colors: Vec::new(),
                spot_alternates: Vec::new(),
                image: None,
            };
            let slice = Slice::Analysis { source };
            store.want(&slice, std::time::Instant::now());
            let revision = store.highest_revision();
            store.apply(
                &slice,
                Ok((
                    revision,
                    SliceData::Analysis {
                        source,
                        meta: Box::new(meta),
                        report: Box::default(),
                    },
                )),
            );
        }
        (store, view)
    }

    /// Runs `work` with the facts of the first sheet of a recording.
    fn on<R>(
        store_and_view: (SliceStore, spork_session::ViewState),
        lang: Lang,
        issues: &[Issue],
        work: impl FnOnce(&Facts<'_>, &Loaded<'_>) -> R,
    ) -> R {
        let (store, view) = store_and_view;
        let loaded = scenes::load(&store, &view).expect("a sheet");
        let texts = Texts::new(lang);
        let pages = Pages::new(&store, &loaded);
        let facts = Facts {
            texts: &texts,
            unit: Unit::Mm,
            style: match lang {
                Lang::De => DecimalStyle::Comma,
                Lang::En => DecimalStyle::Point,
            },
            pages: &pages,
            issues,
            layout: loaded.layout,
            sheet: loaded.sheet,
        };
        work(&facts, &loaded)
    }

    fn kinds(lines: &[Line]) -> Vec<LineKind> {
        lines.iter().map(|l| l.kind).collect()
    }

    fn of(lines: &[Line], kind: LineKind) -> &Line {
        lines
            .iter()
            .find(|l| l.kind == kind)
            .unwrap_or_else(|| panic!("no {kind:?} in {lines:?}"))
    }

    #[test]
    fn a_slot_with_a_source_says_page_file_format_scale_rotation_and_bleed() {
        on(
            with_analysis("booklet-saddle-16"),
            Lang::En,
            &[],
            |f, loaded| {
                let p = &loaded.sheet.front.placements[0];
                let lines = slot_lines(f, Side::Front, p);
                assert_eq!(
                    kinds(&lines),
                    [
                        LineKind::Slot,
                        LineKind::Source,
                        LineKind::Format,
                        LineKind::Scale,
                        LineKind::Bleed,
                        LineKind::Rotation,
                    ],
                    "{lines:?}"
                );
                assert_eq!(
                    of(&lines, LineKind::Slot).text,
                    format!(
                        "Page {} · Slot {} · Front",
                        p.folio.expect("a folio"),
                        p.slot.index + 1
                    )
                );
                let source = of(&lines, LineKind::Source);
                let page = p.source.expect("a source").page_index + 1;
                assert!(
                    source.text.ends_with(&format!("· page {page}")),
                    "{}",
                    source.text
                );
                assert_eq!(source.icon, Some(Icon::Check));
                assert!(
                    of(&lines, LineKind::Format)
                        .text
                        .starts_with("Trim size of the source: 148 × 210 mm"),
                    "{:?}",
                    of(&lines, LineKind::Format)
                );
                assert_eq!(of(&lines, LineKind::Scale).text, "Scale 100%");
            },
        );
    }

    #[test]
    fn the_rotation_is_the_head_of_the_page() {
        on(
            with_analysis("booklet-saddle-16"),
            Lang::En,
            &[],
            |f, loaded| {
                let turned = loaded
                    .sheet
                    .front
                    .placements
                    .iter()
                    .find(|p| p.head == Quadrant::R180)
                    .expect("a page with its head down");
                let lines = slot_lines(f, Side::Front, turned);
                assert_eq!(of(&lines, LineKind::Rotation).text, "Rotation 180°");
            },
        );
    }

    #[test]
    fn without_the_analysis_the_card_keeps_what_the_placement_says() {
        on(store_of("booklet-saddle-16"), Lang::En, &[], |f, loaded| {
            let lines = slot_lines(f, Side::Front, &loaded.sheet.front.placements[0]);
            // No page boxes: no format and no bleed the source has, but the scale and what
            // the slot uses of the bleed.
            assert!(!kinds(&lines).contains(&LineKind::Format), "{lines:?}");
            assert!(kinds(&lines).contains(&LineKind::Scale));
            assert!(
                of(&lines, LineKind::Bleed).text.starts_with("Bleed: used"),
                "{lines:?}"
            );
        });
    }

    #[test]
    fn a_blank_or_placeholder_slot_has_no_source_lines() {
        on(
            store_of("template-booklet-16"),
            Lang::En,
            &[],
            |f, loaded| {
                let lines = slot_lines(f, Side::Front, &loaded.sheet.front.placements[0]);
                assert_eq!(
                    kinds(&lines),
                    [LineKind::Slot, LineKind::Rotation],
                    "{lines:?}"
                );
            },
        );
    }

    #[test]
    fn creep_override_and_generated_bleed_come_when_they_are_there() {
        on(
            with_analysis("booklet-saddle-16"),
            Lang::En,
            &[],
            |f, loaded| {
                let mut p = loaded.sheet.front.placements[0].clone();
                let plain = slot_lines(f, Side::Front, &p);
                for kind in [LineKind::Creep, LineKind::Override] {
                    assert!(!kinds(&plain).contains(&kind), "{plain:?}");
                }
                p.creep_shift = Point::new(1.5 * 72.0 / 25.4, 0.0);
                p.is_override = true;
                p.generated_bleed = Some(BleedGen {
                    mode: BleedMode::Mirror,
                    insets: Insets::uniform(9.0),
                    frame: None,
                });
                let lines = slot_lines(f, Side::Front, &p);
                assert_eq!(of(&lines, LineKind::Creep).text, "Creep: 1.5 mm");
                assert_eq!(of(&lines, LineKind::Override).text, "Position by hand");
                assert!(
                    of(&lines, LineKind::Bleed)
                        .text
                        .starts_with("Bleed generated (mirroring):"),
                    "{lines:?}"
                );
            },
        );
    }

    #[test]
    fn a_slot_that_differs_from_the_source_shows_both_formats() {
        on(
            with_analysis("booklet-saddle-16"),
            Lang::En,
            &[],
            |f, loaded| {
                let mut p = loaded.sheet.front.placements[0].clone();
                let r = p.trim_rect;
                p.trim_rect = Rect::new(r.x0, r.y0, r.x1 + 20.0, r.y1);
                let lines = slot_lines(f, Side::Front, &p);
                assert!(
                    of(&lines, LineKind::Format).text.contains("· in the slot:"),
                    "{lines:?}"
                );
            },
        );
    }

    #[test]
    fn findings_of_the_slot_are_listed_up_to_three_and_then_counted() {
        let (store, view) = with_analysis("booklet-saddle-16");
        let loaded = scenes::load(&store, &view).expect("a sheet");
        let (layout, sheet) = (loaded.sheet.id.layout, loaded.sheet.id.index);
        let p = loaded.sheet.front.placements[0].clone();
        let other = loaded.sheet.front.placements[1].slot;
        let at = |slot| IssueLoc::Slot {
            layout,
            sheet,
            slot,
        };
        let mut issues: Vec<Issue> = (0..5)
            .map(|_| Issue::new(IssueCode::BleedMissing, at(p.slot)))
            .collect();
        issues[0] = Issue::new(IssueCode::SourceMissing, at(p.slot));
        issues.push(Issue::new(IssueCode::BleedMissing, at(other)));
        on((store, view), Lang::En, &issues, |f, _| {
            let lines = slot_lines(f, Side::Front, &p);
            let found: Vec<&Line> = lines.iter().filter(|l| l.kind == LineKind::Issue).collect();
            assert_eq!(found.len(), 3, "{lines:?}");
            assert_eq!(found[0].icon, Some(Icon::Error));
            assert_eq!(found[1].icon, Some(Icon::Warning));
            assert_eq!(of(&lines, LineKind::More).text, "… and 2 more");
            // The finding of the other slot is not on this card.
            let none = slot_lines(f, Side::Front, &f.sheet.front.placements[2]);
            assert!(!kinds(&none).contains(&LineKind::Issue));
        });
    }

    #[test]
    fn the_card_speaks_the_language_of_the_window() {
        on(
            with_analysis("booklet-saddle-16"),
            Lang::De,
            &[],
            |f, loaded| {
                let p = &loaded.sheet.front.placements[0];
                let lines = slot_lines(f, Side::Front, p);
                assert_eq!(
                    of(&lines, LineKind::Slot).text,
                    format!(
                        "Seite {} · Nutzen {} · Vorderseite",
                        p.folio.expect("a folio"),
                        p.slot.index + 1
                    )
                );
                assert_eq!(of(&lines, LineKind::Scale).text, "Maßstab 100 %");
                assert!(
                    of(&lines, LineKind::Format).text.contains("148 × 210 mm"),
                    "{lines:?}"
                );
            },
        );
    }

    #[test]
    fn a_source_that_is_missing_or_changed_has_its_own_symbol() {
        for (status, icon) in [
            (SourceStatus::Missing, Icon::Error),
            (SourceStatus::Changed, Icon::Warning),
        ] {
            let (mut store, view) = with_analysis("booklet-saddle-16");
            let mut sources = match store.get(&Slice::Sources).and_then(|e| e.data.as_ref()) {
                Some(SliceData::Sources { sources }) => sources.clone(),
                _ => panic!("sources"),
            };
            for source in &mut sources {
                source.status = status;
            }
            let revision = store.highest_revision();
            store.apply(
                &Slice::Sources,
                Ok((revision, SliceData::Sources { sources })),
            );
            on((store, view), Lang::En, &[], |f, loaded| {
                let lines = slot_lines(f, Side::Front, &loaded.sheet.front.placements[0]);
                assert_eq!(of(&lines, LineKind::Source).icon, Some(icon));
            });
        }
    }

    #[test]
    fn the_card_of_a_mark_names_it_and_where_it_is_anchored() {
        on(store_of("marks-custom"), Lang::En, &[], |f, loaded| {
            let named = f
                .layout
                .marks
                .iter()
                .find_map(|m| match &m.def {
                    MarkDefRef::Inline { def } => Some((m.id, (**def).clone())),
                    MarkDefRef::Library { .. } => None,
                })
                .expect("a mark with its definition");
            let mut mark = loaded
                .sheet
                .front
                .marks
                .iter()
                .find(|m| matches!(&m.origin, MarkOrigin::Instance { id, .. } if *id == named.0))
                .expect("its placed mark")
                .clone();
            let lines = mark_lines(f, &mark);
            assert_eq!(
                kinds(&lines),
                [LineKind::Mark, LineKind::Anchor],
                "{lines:?}"
            );
            assert!(
                of(&lines, LineKind::Mark).text.starts_with(&named.1.name),
                "{lines:?}"
            );
            assert!(
                of(&lines, LineKind::Anchor)
                    .text
                    .starts_with("Anchored to: "),
                "{lines:?}"
            );
            // A mark of a mark set has no definition here: its drawing says what it is, and it
            // says where it comes from.
            mark.origin = MarkOrigin::Set {
                set: AssetId::new("markset.test").expect("an id"),
                index: 0,
            };
            mark.crop = true;
            let lines = mark_lines(f, &mark);
            assert_eq!(kinds(&lines), [LineKind::Mark, LineKind::Set], "{lines:?}");
            assert_eq!(of(&lines, LineKind::Mark).text, "Crop marks");
            assert_eq!(of(&lines, LineKind::Set).text, "From a mark set");
            // Without the flag the geometry decides: this one is a line of text.
            mark.crop = false;
            let lines = mark_lines(f, &mark);
            assert_eq!(of(&lines, LineKind::Mark).text, "Text");
            // A mark the layout does not know (from the library) is named as such.
            mark.origin = MarkOrigin::Instance {
                layout: f.layout.id,
                id: MarkId::from(uuid::Uuid::from_u128(9)),
            };
            let lines = mark_lines(f, &mark);
            assert_eq!(kinds(&lines), [LineKind::Mark], "{lines:?}");
            assert_eq!(of(&lines, LineKind::Mark).text, "Mark from the library");
        });
    }
}
