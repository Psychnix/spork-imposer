// SPDX-License-Identifier: GPL-3.0-or-later

//! The header line of the canvas (spec `canvas.md` 1): sheet navigation, the sides, the view
//! mode, the zoom and the overlay preset. Everything that has a command runs as that command, so
//! the header, the menus and the keys cannot drift apart; what has none (a typed sheet number, a
//! typed zoom) changes the view or the viewport directly.

use egui::{
    Align, Align2, Button, ComboBox, Key, Layout, Rect, RichText, TextEdit, Ui, UiBuilder, pos2,
    vec2,
};
use spork_canvas::Viewport;
use spork_canvas::viewport::{MAX_PERCENT, MIN_PERCENT, ZOOM_STEPS};
use spork_model::Product;
use spork_session::{DocId, Request, SheetSummary, Slice, SliceData, ViewChange, ViewState};

use super::Canvas;
use super::surface::Env;
use super::window::{Mode, Preset, Zoom};
use crate::commands::invocation::Invocation;
use crate::session::SliceStore;
use crate::shell::statusbar::number;
use crate::texts::Texts;

/// Height of the header line in logical pixels.
pub const HEIGHT: f32 = 32.0;

/// Width of the zoom and preset group at the right.
const RIGHT_WIDTH: f32 = 230.0;

/// Width of the line below which the zoom and the preset are left out: the sheet navigation
/// matters more, and the status bar shows the zoom as well.
const NARROW: f32 = 480.0;

/// Width of the left group from which the sides are four buttons instead of a list.
const WIDE_SIDES: f32 = 640.0;

/// The largest zoom step the list offers.
const LIST_MAX: f64 = 1600.0;

/// What the header asks the shell to do after the frame.
#[derive(Debug, Default, PartialEq)]
pub struct Asks {
    /// Commands, as if chosen in the menu.
    pub calls: Vec<Invocation>,
    /// Requests to the session.
    pub requests: Vec<Request>,
    /// Requests of a gesture: their refusal goes back to it.
    pub tracked: Vec<super::gestures::Tracked>,
    /// Pages to show the sheet of (`locate_pages`, then `update_view show`).
    pub locate: Vec<(DocId, spork_model::PageId)>,
    /// Background tasks to start (files dropped on the sheet).
    pub tasks: Vec<spork_session::TaskSpec>,
    /// Assets of the library dropped on the sheet, to be applied.
    pub assets: Vec<AssetDrop>,
}

/// An asset of the library dropped on the sheet of a layout.
#[derive(Clone, Debug, PartialEq)]
pub struct AssetDrop {
    /// Document.
    pub doc: DocId,
    /// The layout that was shown.
    pub layout: spork_model::LayoutId,
    /// The asset.
    pub asset: spork_model::AssetRef,
}

/// The text a field holds while it is edited; `None` shows the value of the view.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Typing {
    /// The sheet number.
    sheet: Option<String>,
    /// The zoom.
    zoom: Option<String>,
}

/// Where the active sheet is in the output order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// Position from 1.
    pub number: usize,
    /// Sheets of the job.
    pub total: usize,
}

/// The sheets of the job in output order, once the slice is there.
#[must_use]
pub fn sheets(store: &SliceStore) -> Option<&[SheetSummary]> {
    match store.get(&Slice::Imposed { layout: None })?.data.as_ref()? {
        SliceData::Imposed { sheets } => Some(sheets),
        _ => None,
    }
}

/// The place of the sheet the view shows.
#[must_use]
pub fn place(sheets: &[SheetSummary], view: &ViewState) -> Option<Place> {
    let layout = view.active_layout?;
    let at = sheets
        .iter()
        .position(|s| s.id.layout == layout && s.id.index == view.active_sheet)?;
    Some(Place {
        number: at + 1,
        total: sheets.len(),
    })
}

/// The request that shows sheet `number` (from 1, clamped to the job) on the side now shown.
#[must_use]
pub fn show_sheet(
    doc: DocId,
    sheets: &[SheetSummary],
    view: &ViewState,
    number: usize,
) -> Option<Request> {
    if sheets.is_empty() {
        return None;
    }
    let sheet = sheets.get(number.clamp(1, sheets.len()) - 1)?;
    Some(Request::UpdateView {
        doc,
        change: ViewChange::Show {
            layout: sheet.id.layout,
            sheet: sheet.id.index,
            side: view.active_side,
        },
    })
}

/// "Content · Layout 1": the part of the sheet and the layout it belongs to.
#[must_use]
pub fn caption(
    texts: &Texts,
    layout: &str,
    summary: Option<&SheetSummary>,
    products: &[Product],
) -> String {
    let part = summary.and_then(|s| s.part).and_then(|id| {
        products
            .iter()
            .flat_map(|p| p.parts.iter())
            .find(|p| p.id == id)
            .map(|p| p.name.as_str())
    });
    match part {
        Some(part) => texts.fmt("canvas-header-part", &[("part", part), ("layout", layout)]),
        None => layout.to_owned(),
    }
}

/// The percent typed into the zoom field: a number with `.` or `,`, an optional `%`.
#[must_use]
pub fn parse_percent(text: &str) -> Option<f64> {
    let text = text.trim().trim_end_matches('%').trim().replace(',', ".");
    let value: f64 = text.parse().ok()?;
    value
        .is_finite()
        .then(|| value.clamp(MIN_PERCENT, MAX_PERCENT))
}

/// The number typed into the sheet field.
#[must_use]
pub fn parse_sheet(text: &str) -> Option<usize> {
    text.trim().parse().ok()
}

/// A zoom step as text, with the separator of the language.
fn percent_text(percent: f64, lang: spork_i18n::Lang) -> String {
    let decimals = usize::from((percent - percent.round()).abs() > 0.05);
    format!("{} %", number(percent, decimals, lang))
}

/// Sets the zoom of the window to `percent`, about the middle of the surface.
fn set_zoom(canvas: &mut Canvas, percent: f64) {
    if let Some(viewport) = canvas.current_viewport_mut() {
        let centre = viewport.size.center();
        viewport.zoom_at(viewport.natural_zoom() * percent / 100.0, centre);
    }
}

/// A button that is a plain label with a frame while `on`.
fn choice(ui: &mut Ui, on: bool, enabled: bool, text: &str) -> egui::Response {
    ui.add_enabled(enabled, Button::selectable(on, text))
}

/// Draws the header into the top of `ui`; the rest of `ui` is left for the surface.
pub fn show(ui: &mut Ui, env: &Env<'_>, canvas: &mut Canvas) -> Asks {
    let mut asks = Asks::default();
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, HEIGHT), egui::Sense::hover());
    let t = env.tokens;
    ui.painter().rect_filled(rect, 0.0, t.surface_1);
    ui.painter().hline(
        rect.x_range(),
        rect.max.y - 0.5,
        egui::Stroke::new(1.0, t.border),
    );
    let inner = Rect::from_min_max(rect.min + vec2(8.0, 2.0), rect.max - vec2(8.0, 2.0));
    // Zoom and preset keep their place at the right; the rest gets what is left of the line and
    // is cut off at the edge rather than drawn over them.
    let right_width = if inner.width() < NARROW {
        0.0
    } else {
        RIGHT_WIDTH
    };
    let right_rect = Rect::from_min_max(pos2(inner.max.x - right_width, inner.min.y), inner.max);
    let left_rect = Rect::from_min_max(inner.min, pos2(right_rect.min.x - 8.0, inner.max.y));
    let mut left_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(left_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    left_ui.set_clip_rect(left_rect.intersect(ui.clip_rect()));
    left_ui.spacing_mut().item_spacing.x = 6.0;
    left(&mut left_ui, env, canvas, &mut asks);
    if right_width > 0.0 {
        let mut right_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(right_rect)
                .layout(Layout::right_to_left(Align::Center)),
        );
        right_ui.spacing_mut().item_spacing.x = 6.0;
        right(&mut right_ui, env, canvas, &mut asks);
    }
    asks
}

/// Sheet navigation, sides, mode and caption.
fn left(ui: &mut Ui, env: &Env<'_>, canvas: &mut Canvas, asks: &mut Asks) {
    let texts = env.texts;
    let list = sheets(env.store);
    let place = list.and_then(|l| place(l, env.view));

    // Sheet navigation: "Sheet [3] / 12 ‹ ›".
    let name =
        ui.label(RichText::new(texts.get("canvas-header-sheet")).color(env.tokens.text_secondary));
    let shown = place.map_or_else(|| "–".to_owned(), |p| p.number.to_string());
    let mut text = canvas.typing.sheet.clone().unwrap_or_else(|| shown.clone());
    let field = ui
        .add_enabled(
            place.is_some(),
            TextEdit::singleline(&mut text)
                .desired_width(30.0)
                .align(Align2::CENTER_CENTER),
        )
        .labelled_by(name.id)
        .on_hover_text(texts.get("canvas-header-sheet-number"));
    if field.has_focus() {
        canvas.typing.sheet = Some(text.clone());
    }
    if field.lost_focus() {
        let entered = ui.input(|i| i.key_pressed(Key::Enter));
        if entered
            && let (Some(list), Some(number)) = (list, parse_sheet(&text))
            && let Some(request) = show_sheet(env.doc, list, env.view, number)
        {
            asks.requests.push(request);
        }
        canvas.typing.sheet = None;
    }
    if let Some(p) = place {
        ui.label(
            RichText::new(texts.fmt("canvas-header-total", &[("total", &p.total.to_string())]))
                .color(env.tokens.text_secondary),
        );
    }
    let (has_previous, has_next) =
        place.map_or((false, false), |p| (p.number > 1, p.number < p.total));
    if ui
        .add_enabled(has_previous, Button::new("‹"))
        .on_hover_text(texts.get("canvas-header-sheet-previous"))
        .clicked()
    {
        asks.calls.push(Invocation::new("sheet.previous"));
    }
    if ui
        .add_enabled(has_next, Button::new("›"))
        .on_hover_text(texts.get("canvas-header-sheet-next"))
        .clicked()
    {
        asks.calls.push(Invocation::new("sheet.next"));
    }
    ui.separator();

    // Sides: four buttons, or a list when the line is short.
    let has_back = canvas.scenes.has_back();
    let sides = [
        ("view.side.front", "canvas-side-front", true),
        ("view.side.back", "canvas-side-back", has_back),
        (
            "view.side.side_by_side",
            "canvas-side-side-by-side",
            has_back,
        ),
        ("view.side.see_through", "canvas-side-see-through", has_back),
    ];
    let checked = |id: &str| canvas.view.checked(id, env.view.active_side) == Some(true);
    if ui.available_width() < WIDE_SIDES {
        let current = sides
            .iter()
            .find(|(id, ..)| checked(id))
            .map_or("canvas-side-front", |(_, key, _)| key);
        ComboBox::from_id_salt("canvas-sides")
            .selected_text(texts.get(current))
            .show_ui(ui, |ui| {
                for (id, key, enabled) in sides {
                    let on = checked(id);
                    if ui
                        .add_enabled(enabled, Button::selectable(on, texts.get(key)))
                        .clicked()
                        && !on
                    {
                        asks.calls.push(Invocation::new(id));
                    }
                }
            })
            .response
            .on_hover_text(texts.get("canvas-header-sides"));
    } else {
        for (id, key, enabled) in sides {
            let on = checked(id);
            if choice(ui, on, enabled, &texts.get(key)).clicked() && !on {
                asks.calls.push(Invocation::new(id));
            }
        }
    }
    ui.separator();

    // View mode.
    ComboBox::from_id_salt("canvas-mode")
        .selected_text(texts.get(&canvas.view.mode.text_key()))
        .show_ui(ui, |ui| {
            for mode in Mode::ALL {
                let on = canvas.view.mode == mode;
                if ui
                    .selectable_label(on, texts.get(&mode.text_key()))
                    .clicked()
                    && !on
                {
                    asks.calls
                        .push(Invocation::new(&format!("view.mode.{}", mode.name())));
                }
            }
        })
        .response
        .on_hover_text(texts.get("canvas-header-mode"));

    // The part and the layout of the sheet.
    if let Some(layout) = env.layout_name() {
        let summary = list.and_then(|l| {
            let layout_id = env.view.active_layout?;
            l.iter()
                .find(|s| s.id.layout == layout_id && s.id.index == env.view.active_sheet)
        });
        let products = env.products();
        ui.label(
            RichText::new(caption(texts, &layout, summary, products))
                .color(env.tokens.text_secondary),
        );
    }
}

/// Zoom and overlay preset, flush right.
fn right(ui: &mut Ui, env: &Env<'_>, canvas: &mut Canvas, asks: &mut Asks) {
    let texts = env.texts;
    let lang = texts.lang();
    {
        // Zoom: the list at the very right, the field left of it.
        ComboBox::from_id_salt("canvas-zoom-list")
            .selected_text("")
            .width(14.0)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(false, texts.get("canvas-zoom-fit"))
                    .clicked()
                {
                    canvas.pending_zoom = Some(Zoom::Fit);
                }
                if ui
                    .selectable_label(false, texts.get("canvas-zoom-selection"))
                    .clicked()
                {
                    canvas.pending_zoom = Some(Zoom::Selection);
                }
                ui.separator();
                for step in ZOOM_STEPS.iter().copied().filter(|s| *s <= LIST_MAX) {
                    if ui
                        .selectable_label(false, percent_text(step, lang))
                        .clicked()
                    {
                        set_zoom(canvas, step);
                    }
                }
            })
            .response
            .on_hover_text(texts.get("canvas-header-zoom-list"));
        // The unit sits between the field and the list, so it is added first.
        let unit = ui.label(RichText::new("%").color(env.tokens.text_secondary));
        let percent = canvas.current_viewport().map(Viewport::percent);
        let shown = percent.map_or_else(String::new, |p| number(p.round(), 0, lang));
        let mut text = canvas.typing.zoom.clone().unwrap_or_else(|| shown.clone());
        let field = ui
            .add_enabled(
                percent.is_some(),
                TextEdit::singleline(&mut text)
                    .desired_width(40.0)
                    .align(Align2::RIGHT_CENTER),
            )
            .labelled_by(unit.id)
            .on_hover_text(texts.get("canvas-header-zoom"));
        if field.has_focus() {
            canvas.typing.zoom = Some(text.clone());
        }
        if field.lost_focus() {
            if ui.input(|i| i.key_pressed(Key::Enter))
                && let Some(value) = parse_percent(&text)
            {
                set_zoom(canvas, value);
            }
            canvas.typing.zoom = None;
        }
        ui.separator();

        // The overlay preset.
        let current = canvas.view.overlays.matching_preset();
        let current_text = current.map_or_else(
            || texts.get("canvas-preset-custom"),
            |p| texts.get(&format!("canvas-preset-{}", p.name())),
        );
        ComboBox::from_id_salt("canvas-preset")
            .selected_text(current_text)
            .show_ui(ui, |ui| {
                for preset in Preset::ALL {
                    let on = current == Some(preset);
                    if ui
                        .selectable_label(
                            on,
                            texts.get(&format!("canvas-preset-{}", preset.name())),
                        )
                        .clicked()
                        && !on
                    {
                        asks.calls.push(Invocation::new(&format!(
                            "view.overlay_preset.{}",
                            preset.name()
                        )));
                    }
                }
            })
            .response
            .on_hover_text(texts.get("canvas-header-preset"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::testing::store_of;

    #[test]
    fn a_zoom_is_read_with_either_decimal_separator_and_kept_in_range() {
        assert_eq!(parse_percent("150"), Some(150.0));
        assert_eq!(parse_percent(" 12,5 % "), Some(12.5));
        assert_eq!(parse_percent("12.5%"), Some(12.5));
        assert_eq!(parse_percent("1"), Some(MIN_PERCENT));
        assert_eq!(parse_percent("999999"), Some(MAX_PERCENT));
        assert_eq!(parse_percent("abc"), None);
        assert_eq!(parse_percent(""), None);
        assert_eq!(parse_percent("NaN"), None);
    }

    #[test]
    fn a_sheet_number_is_a_whole_number() {
        assert_eq!(parse_sheet(" 3 "), Some(3));
        assert_eq!(parse_sheet("3.5"), None);
        assert_eq!(parse_sheet("-1"), None);
        assert_eq!(parse_sheet(""), None);
    }

    #[test]
    fn the_place_counts_the_sheets_of_the_job_in_output_order() {
        let (store, view) = store_of("booklet-saddle-16");
        let list = sheets(&store).expect("the sheet list is there");
        let at = place(list, &view).expect("the shown sheet is on the list");
        assert_eq!(at.number, 1);
        assert_eq!(at.total, list.len());
        assert!(at.total >= 1);
    }

    #[test]
    fn a_typed_number_shows_that_sheet_on_the_side_now_shown() {
        let (store, view) = store_of("booklet-saddle-16");
        let list = sheets(&store).expect("the sheet list is there");
        let last = list.len();
        let Some(Request::UpdateView {
            doc,
            change:
                ViewChange::Show {
                    layout,
                    sheet,
                    side,
                },
        }) = show_sheet(DocId(1), list, &view, last + 10)
        else {
            panic!("a request is made");
        };
        assert_eq!(doc, DocId(1));
        assert_eq!(side, view.active_side);
        let target = &list[last - 1];
        assert_eq!((layout, sheet), (target.id.layout, target.id.index));
        // Zero and anything above the end are clamped to the first and the last sheet.
        assert!(matches!(
            show_sheet(DocId(1), list, &view, 0),
            Some(Request::UpdateView {
                change: ViewChange::Show { sheet: 0, .. },
                ..
            })
        ));
        assert_eq!(show_sheet(DocId(1), &[], &view, 1), None);
    }

    #[test]
    fn the_caption_names_the_part_when_the_sheet_has_one() {
        let texts = Texts::new(spork_i18n::Lang::En);
        assert_eq!(caption(&texts, "Layout 1", None, &[]), "Layout 1");
    }

    #[test]
    fn percent_texts_have_a_decimal_only_where_the_step_has_one() {
        assert_eq!(percent_text(100.0, spork_i18n::Lang::En), "100 %");
        assert_eq!(percent_text(12.5, spork_i18n::Lang::En), "12.5 %");
        assert_eq!(percent_text(12.5, spork_i18n::Lang::De), "12,5 %");
    }
}
