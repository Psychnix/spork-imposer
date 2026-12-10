// SPDX-License-Identifier: GPL-3.0-or-later

//! The overlay of the command palette (spec `shell.md` 7.1, 7.4, 7.5): a search field above a
//! list of at most twelve visible rows, the parameter mode for commands that need values, and
//! pinning. The overlay changes nothing itself: it reports what the user chose as [`Event`]s.

use egui::{Align2, Key, Modifiers, Sense, Vec2};
use serde_json::{Map, Number, Value};

use super::invocation::Invocation;
use super::palette::{Hit, HitKind, Query, search};
use super::registry::{ParamKind, ParamSpec, get};
use spork_session::Density;

use crate::design::tokens::{row_height, space};
use crate::texts::Texts;

/// Most rows visible at once.
const VISIBLE_ROWS: usize = 12;
/// Width of the overlay in points; a narrow window gives it the window width minus 48.
const WIDTH: f32 = 640.0;
/// Commands remembered for the empty query.
const RECENTS: usize = 20;

/// What the user chose.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Run this call.
    Run(Invocation),
    /// Pin the call (its text goes to `settings.pinned_commands`).
    Pin(String),
    /// Take the pin away.
    Unpin(String),
}

#[derive(Clone, Debug, Default)]
enum Mode {
    #[default]
    List,
    Params {
        hit: Box<Hit>,
        inputs: Vec<String>,
        error: Option<String>,
    },
}

/// The state of the palette.
#[derive(Clone, Debug, Default)]
pub struct Palette {
    open: bool,
    query: String,
    selected: usize,
    mode: Mode,
    recents: Vec<String>,
    focus: bool,
    scroll_y: f32,
    follow: bool,
}

impl Palette {
    /// Opens the palette with an empty query.
    pub fn open(&mut self) {
        self.open = true;
        self.query.clear();
        self.selected = 0;
        self.mode = Mode::List;
        self.focus = true;
        self.scroll_y = 0.0;
        // The list keeps its scroll offset between openings unless it is set again.
        self.follow = true;
    }

    /// Opens the palette with a text in the search field (typing into the field of the document row).
    pub fn open_with(&mut self, text: &str) {
        self.open();
        self.query = text.to_owned();
    }

    /// Closes it.
    pub fn close(&mut self) {
        self.open = false;
        self.mode = Mode::List;
    }

    /// Whether it is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The calls run in this session, the last one first (for the empty query).
    #[must_use]
    pub fn recents(&self) -> &[String] {
        &self.recents
    }

    /// Notes that a call ran, from the palette or from anywhere else.
    pub fn note_run(&mut self, key: String) {
        // A command that asks for a value is one hit whatever the value: it is remembered by its
        // id, like the hit it came from.
        let key = match Invocation::parse(&key) {
            Some(call)
                if call.args.is_some() && get(&call.id).is_some_and(|c| !c.params.is_empty()) =>
            {
                call.id
            }
            _ => key,
        };
        self.recents.retain(|r| *r != key);
        self.recents.insert(0, key);
        self.recents.truncate(RECENTS);
    }

    /// Draws the overlay when it is open and returns what the user chose in this frame.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        hits: &[Hit],
        pinned: &[String],
        texts: &Texts,
    ) -> Vec<Event> {
        let mut events = Vec::new();
        if !self.open {
            return events;
        }
        let tokens = crate::design::current(ctx);
        let screen = ctx.content_rect();
        let width = WIDTH.min((screen.width() - 48.0).max(240.0));
        let row_h = row_height(Density::Standard);

        // Keys the field must not see.
        let (escape, down, up, enter, pin_enter) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::Escape),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::COMMAND, Key::Enter),
            )
        });

        if escape {
            if matches!(self.mode, Mode::Params { .. }) {
                self.mode = Mode::List;
                self.focus = true;
            } else {
                self.close();
                return events;
            }
        }

        let area = egui::Area::new(egui::Id::unique("command-palette"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 56.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(tokens.surface_2)
                    .stroke(egui::Stroke::new(1.0, tokens.border_strong))
                    .show(ui, |ui| {
                        ui.set_width(width - 2.0 * space::S3);
                        self.contents(
                            ui,
                            hits,
                            pinned,
                            texts,
                            row_h,
                            (down, up, enter, pin_enter),
                            &mut events,
                        );
                    });
            });
        // A click outside closes the palette.
        let outside = ctx.input(|i| i.pointer.any_pressed())
            && !area.response.contains_pointer()
            && ctx.input(|i| i.pointer.hover_pos()).is_some();
        if outside {
            self.close();
        }
        events
    }

    #[allow(clippy::too_many_arguments)]
    fn contents(
        &mut self,
        ui: &mut egui::Ui,
        hits: &[Hit],
        pinned: &[String],
        texts: &Texts,
        row_h: f32,
        keys: (bool, bool, bool, bool),
        events: &mut Vec<Event>,
    ) {
        let (down, up, enter, pin_enter) = keys;
        if let Mode::Params { hit, inputs, error } = &mut self.mode {
            let mut run = None;
            ui.label(egui::RichText::new(&hit.title).strong());
            for (param, input) in hit.params.iter().zip(inputs.iter_mut()) {
                ui.horizontal(|ui| {
                    let label = ui.label(texts.get(param.label));
                    let ParamKind::Number { unit, .. } = param.kind;
                    let field = ui
                        .add(egui::TextEdit::singleline(input).desired_width(120.0))
                        .labelled_by(label.id);
                    ui.label(unit);
                    if self.focus {
                        field.request_focus();
                    }
                });
            }
            self.focus = false;
            if let Some(message) = error {
                ui.colored_label(crate::design::current(ui.ctx()).danger, message.as_str());
            }
            ui.label(egui::RichText::new(texts.get("ui-palette-param-hint")).weak());
            if enter {
                match parse_params(hit.params, inputs, texts) {
                    Ok(args) => run = Some(Invocation::with(&hit.call.id, args)),
                    Err(message) => *error = Some(message),
                }
            }
            if let Some(call) = run {
                self.finish(call, events);
            }
            return;
        }

        let response = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .hint_text(texts.get("ui-palette-placeholder"))
                .desired_width(f32::INFINITY),
        );
        if self.focus {
            response.request_focus();
            self.focus = false;
        }
        if response.changed() {
            self.selected = 0;
            self.scroll_y = 0.0;
            // The first hit must be in view, also when the list was scrolled down before.
            self.follow = true;
        }

        let order = search(
            hits,
            &Query {
                text: &self.query,
                pinned,
                recents: &self.recents,
            },
        );
        if down && !order.is_empty() {
            self.selected = (self.selected + 1).min(order.len() - 1);
            self.follow = true;
        }
        if up {
            self.selected = self.selected.saturating_sub(1);
            self.follow = true;
        }
        self.selected = self.selected.min(order.len().saturating_sub(1));

        if order.is_empty() {
            let message = if self.query.trim().is_empty() {
                "ui-palette-hint-empty"
            } else {
                "ui-palette-empty"
            };
            ui.add_space(space::S2);
            ui.label(egui::RichText::new(texts.get(message)).weak());
            return;
        }

        let mut chosen = None;
        let mut pin_toggle = None;
        let max_height = row_h * VISIBLE_ROWS as f32;
        let mut area = egui::ScrollArea::vertical()
            .max_height(max_height)
            .auto_shrink([false, true]);
        if self.follow {
            area = area.vertical_scroll_offset(self.scroll_to(row_h, order.len()));
            self.follow = false;
        }
        let output = area.show_rows(ui, row_h, order.len(), |ui, range| {
            for row in range {
                let hit = &hits[order[row]];
                let key = hit.key();
                let is_pinned = pinned.contains(&key);
                let outcome = draw_row(ui, hit, is_pinned, row == self.selected, row_h, texts);
                if outcome.clicked {
                    chosen = Some(row);
                }
                if outcome.pin_clicked {
                    pin_toggle = Some((key, is_pinned));
                }
                if outcome.hovered {
                    self.selected = row;
                }
            }
        });
        self.scroll_y = output.state.clamped_offset().y;

        if enter {
            chosen = Some(self.selected);
        }
        if pin_enter {
            let hit = &hits[order[self.selected]];
            pin_toggle = Some((hit.key(), pinned.contains(&hit.key())));
        }
        if let Some((key, was_pinned)) = pin_toggle {
            events.push(if was_pinned {
                Event::Unpin(key)
            } else {
                Event::Pin(key)
            });
        }
        if let Some(row) = chosen {
            let hit = &hits[order[row]];
            if hit.unavailable.is_none() {
                self.choose(hit, events);
            }
        }
    }

    /// The scroll offset that shows the selected row.
    fn scroll_to(&self, row_h: f32, rows: usize) -> f32 {
        let top = self.selected as f32 * row_h;
        let view = row_h * VISIBLE_ROWS as f32;
        let max = (rows as f32 * row_h - view).max(0.0);
        let offset = if top < self.scroll_y {
            top
        } else if top + row_h > self.scroll_y + view {
            top + row_h - view
        } else {
            self.scroll_y
        };
        offset.clamp(0.0, max)
    }

    fn choose(&mut self, hit: &Hit, events: &mut Vec<Event>) {
        if hit.params.is_empty() || hit.call.args.is_some() {
            self.finish(hit.call.clone(), events);
        } else {
            let inputs = hit.params.iter().map(default_text).collect();
            self.mode = Mode::Params {
                hit: Box::new(hit.clone()),
                inputs,
                error: None,
            };
            self.focus = true;
        }
    }

    fn finish(&mut self, call: Invocation, events: &mut Vec<Event>) {
        self.note_run(call.to_text());
        events.push(Event::Run(call));
        self.close();
    }
}

struct RowOutcome {
    clicked: bool,
    pin_clicked: bool,
    hovered: bool,
}

/// One row: kind, title, path (the reason when the hit cannot run), shortcut and pin.
fn draw_row(
    ui: &mut egui::Ui,
    hit: &Hit,
    pinned: bool,
    selected: bool,
    row_h: f32,
    texts: &Texts,
) -> RowOutcome {
    let tokens = crate::design::current(ui.ctx());
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::click());
    let kind = texts.get(hit.kind.title_key());
    let reason = hit.unavailable.map(|key| texts.get(key));
    let path = reason.clone().unwrap_or_else(|| hit.path.clone());
    let shortcut = hit.shortcut.clone().unwrap_or_default();
    let label = [
        kind.as_str(),
        hit.title.as_str(),
        path.as_str(),
        shortcut.as_str(),
    ]
    .iter()
    .filter(|s| !s.is_empty())
    .copied()
    .collect::<Vec<_>>()
    .join(", ");
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, hit.unavailable.is_none(), &label)
    });

    if selected {
        ui.painter()
            .rect_filled(rect, 4.0, tokens.accent_fill.gamma_multiply(0.35));
    }
    let (primary, secondary) = if hit.unavailable.is_some() {
        (tokens.text_secondary, tokens.text_secondary)
    } else {
        (tokens.text_primary, tokens.text_secondary)
    };
    let font = egui::FontId::proportional(crate::design::tokens::size::MD);
    let small = egui::FontId::proportional(crate::design::tokens::size::SM);
    let painter = ui.painter();
    let mid = rect.center().y;
    let left = rect.left() + space::S2;
    painter.text(
        egui::pos2(left, mid),
        Align2::LEFT_CENTER,
        &kind,
        small.clone(),
        secondary,
    );
    let title_x = left + 96.0;
    let title_rect = painter.text(
        egui::pos2(title_x, mid),
        Align2::LEFT_CENTER,
        &hit.title,
        font.clone(),
        primary,
    );
    painter.text(
        egui::pos2(title_rect.right() + space::S2, mid),
        Align2::LEFT_CENTER,
        &path,
        small.clone(),
        secondary,
    );
    // The pin first, so that the shortcut stands left of it.
    let mut right = rect.right() - space::S2;
    let mut pin_clicked = false;
    if hit.kind == HitKind::Command {
        let pin_rect =
            egui::Rect::from_center_size(egui::pos2(right - 10.0, mid), Vec2::splat(20.0));
        let pin_response = ui.interact(pin_rect, response.id.with("pin"), Sense::click());
        let name = texts.get(if pinned {
            "ui-palette-unpin"
        } else {
            "ui-palette-pin"
        });
        pin_response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        let glyph = if pinned { "★" } else { "☆" };
        let colour = if pinned || pin_response.hovered() {
            tokens.accent
        } else {
            secondary
        };
        ui.painter().text(
            pin_rect.center(),
            Align2::CENTER_CENTER,
            glyph,
            font.clone(),
            colour,
        );
        pin_response.on_hover_text(name);
        pin_clicked = ui.input(|i| i.pointer.primary_clicked())
            && pin_rect.contains(ui.input(|i| i.pointer.interact_pos()).unwrap_or_default());
        right -= 28.0;
    }
    if !shortcut.is_empty() {
        ui.painter().text(
            egui::pos2(right, mid),
            Align2::RIGHT_CENTER,
            &shortcut,
            small,
            secondary,
        );
    }
    let response = match hit.unavailable.map(|key| texts.get(key)) {
        Some(reason) => response.on_hover_text(reason),
        None => response,
    };
    RowOutcome {
        clicked: response.clicked() && !pin_clicked,
        pin_clicked,
        hovered: response.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO),
    }
}

fn default_text(param: &ParamSpec) -> String {
    let ParamKind::Number { default, .. } = param.kind;
    if default.fract() == 0.0 {
        format!("{default:.0}")
    } else {
        default.to_string()
    }
}

/// The values typed for the parameters of a call, as the arguments of its JSON. Both `.` and `,`
/// are decimal marks.
fn parse_params(params: &[ParamSpec], inputs: &[String], texts: &Texts) -> Result<Value, String> {
    let mut args = Map::new();
    for (param, input) in params.iter().zip(inputs) {
        let ParamKind::Number { min, max, .. } = param.kind;
        let value: f64 = input
            .trim()
            .replace(',', ".")
            .parse()
            .ok()
            .filter(|v: &f64| v.is_finite() && (min..=max).contains(v))
            .ok_or_else(|| {
                texts.fmt(
                    "ui-palette-param-invalid",
                    &[("min", &min.to_string()), ("max", &max.to_string())],
                )
            })?;
        let number = Number::from_f64(value).ok_or_else(String::new)?;
        args.insert(param.name.to_owned(), Value::Number(number));
    }
    Ok(Value::Object(args))
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use serde_json::json;
    use spork_i18n::Lang;
    use spork_session::Settings;

    use super::*;
    use crate::commands::keymap::{Keymap, Os, Preset};
    use crate::commands::lists::ListSource;
    use crate::commands::palette::{HitEnv, command_hits};
    use crate::commands::registry::CommandSpec;

    struct State {
        palette: Palette,
        hits: Vec<Hit>,
        pinned: Vec<String>,
        texts: Texts,
        events: Vec<Event>,
    }

    fn hits(lang: Lang, status: &dyn Fn(&CommandSpec) -> Result<(), &'static str>) -> Vec<Hit> {
        let other = if lang == Lang::De { Lang::En } else { Lang::De };
        let (texts, other) = (Texts::new(lang), Texts::new(other));
        let keymap = Keymap::preset(Preset::Standard, Os::Linux);
        let settings = Settings::default();
        command_hits(&HitEnv {
            texts: &texts,
            other: &other,
            keymap: &keymap,
            status,
            lists: ListSource {
                settings: &settings,
            },
        })
    }

    fn open(
        lang: Lang,
        pinned: &[&str],
        status: &dyn Fn(&CommandSpec) -> Result<(), &'static str>,
    ) -> Harness<'static, State> {
        let mut palette = Palette::default();
        palette.open();
        let state = State {
            palette,
            hits: hits(lang, status),
            pinned: pinned.iter().map(|p| (*p).to_owned()).collect(),
            texts: Texts::new(lang),
            events: Vec::new(),
        };
        let mut h = Harness::builder()
            .with_size(Vec2::new(900.0, 700.0))
            .with_context_setup(crate::design::fonts::install)
            .build_ui_state(
                |ui, state: &mut State| {
                    let events =
                        state
                            .palette
                            .show(ui.ctx(), &state.hits, &state.pinned, &state.texts);
                    state.events.extend(events);
                },
                state,
            );
        h.run();
        h
    }

    fn type_in(h: &mut Harness<'_, State>, text: &str) {
        h.get_by_role(Role::TextInput).type_text(text);
        h.run();
    }

    #[test]
    fn typing_finds_a_command_and_enter_runs_it() {
        let mut h = open(Lang::De, &[], &|_| Ok(()));
        type_in(&mut h, "speichern unter");
        h.get_by_label_contains("Speichern unter");
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(
            h.state().events,
            [Event::Run(Invocation::new("file.save_as"))]
        );
        assert!(!h.state().palette.is_open());
        assert_eq!(h.state().palette.recents(), ["file.save_as"]);
    }

    #[test]
    fn the_arrow_keys_move_the_selection() {
        let mut h = open(Lang::En, &[], &|_| Ok(()));
        type_in(&mut h, "rotate");
        let order = {
            let s = h.state();
            search(
                &s.hits,
                &Query {
                    text: "rotate",
                    pinned: &[],
                    recents: &[],
                },
            )
        };
        let second = h.state().hits[order[1]].call.clone();
        h.key_press(Key::ArrowDown);
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(h.state().events, [Event::Run(second)]);
    }

    #[test]
    fn escape_closes_the_palette() {
        let mut h = open(Lang::De, &[], &|_| Ok(()));
        h.key_press(Key::Escape);
        h.run();
        assert!(!h.state().palette.is_open());
        assert!(h.state().events.is_empty());
    }

    #[test]
    fn a_command_that_cannot_run_stays_in_the_list_with_its_reason() {
        let status = |c: &CommandSpec| {
            if c.id == "file.save_as" {
                Err("cmd-why-doc")
            } else {
                Ok(())
            }
        };
        let mut h = open(Lang::En, &[], &status);
        type_in(&mut h, "save as");
        let row = h.get_by_label_contains("A job must be open");
        assert!(row.accesskit_node().is_disabled());
        // "Save as template" comes first; the arrow key moves to "Save as".
        h.key_press(Key::ArrowDown);
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert!(h.state().events.is_empty());
        assert!(h.state().palette.is_open());
    }

    #[test]
    fn control_enter_pins_and_unpins() {
        let mut h = open(Lang::De, &[], &|_| Ok(()));
        type_in(&mut h, "speichern unter");
        h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
        h.run();
        assert_eq!(h.state().events, [Event::Pin("file.save_as".into())]);
        assert!(
            h.state().palette.is_open(),
            "pinning leaves the palette open"
        );

        let mut h = open(Lang::De, &["file.save_as"], &|_| Ok(()));
        type_in(&mut h, "speichern unter");
        h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
        h.run();
        assert_eq!(h.state().events, [Event::Unpin("file.save_as".into())]);
    }

    #[test]
    fn the_empty_query_shows_the_pinned_commands() {
        let h = open(Lang::De, &["file.open"], &|_| Ok(()));
        h.get_by_label_contains("Öffnen");
        let rows = h.query_all_by_role(Role::Button).count();
        assert!(rows <= 3, "{rows} rows for one pinned command");
    }

    #[test]
    fn a_query_without_hits_says_so() {
        let mut h = open(Lang::En, &[], &|_| Ok(()));
        type_in(&mut h, "qqqqqq");
        h.get_by_label("No results");
    }

    #[test]
    fn a_command_with_a_value_asks_for_it_first() {
        let mut h = open(Lang::En, &[], &|_| Ok(()));
        type_in(&mut h, "percent");
        h.key_press(Key::Enter);
        h.run();
        assert!(
            h.state().events.is_empty(),
            "nothing runs before the value is typed"
        );
        h.get_by_label("Percent");
        // The field holds the default; replace it.
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.run();
        type_in(&mut h, "87,5");
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(
            h.state().events,
            [Event::Run(Invocation::with(
                "pages.scale.percent",
                json!({"percent": 87.5})
            ))]
        );
    }

    /// The hit of a command with a value is found again by the call that ran with the value.
    #[test]
    fn a_command_run_with_a_value_is_a_recent_of_its_hit() {
        let mut h = open(Lang::En, &[], &|_| Ok(()));
        type_in(&mut h, "percent");
        h.key_press(Key::Enter);
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.run();
        type_in(&mut h, "87,5");
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(h.state().palette.recents(), ["pages.scale.percent"]);
        let state = h.state();
        let shown = search(
            &state.hits,
            &Query {
                text: "",
                pinned: &[],
                recents: state.palette.recents(),
            },
        );
        let ids: Vec<_> = shown
            .iter()
            .map(|&i| state.hits[i].call.id.as_str())
            .collect();
        assert_eq!(ids, ["pages.scale.percent"], "the empty query lists it");
    }

    #[test]
    fn a_new_query_shows_the_first_hit_also_when_the_list_was_scrolled() {
        let mut h = open(Lang::En, &[], &|_| Ok(()));
        type_in(&mut h, "s");
        for _ in 0..20 {
            h.key_press(Key::ArrowDown);
            h.run();
        }
        assert!(
            h.state().palette.scroll_y > 0.0,
            "the list is scrolled down"
        );
        // The same hits, a different text: the field changes, the offset must follow.
        type_in(&mut h, " ");
        assert_eq!(h.state().palette.selected, 0);
        assert_eq!(h.state().palette.scroll_y, 0.0);
    }

    #[test]
    fn opening_again_starts_at_the_top() {
        let mut h = open(Lang::En, &[], &|_| Ok(()));
        type_in(&mut h, "s");
        for _ in 0..20 {
            h.key_press(Key::ArrowDown);
            h.run();
        }
        assert!(h.state().palette.scroll_y > 0.0);
        h.key_press(Key::Escape);
        h.run();
        h.state_mut().palette.open_with("s");
        h.run();
        h.run();
        assert_eq!(h.state().palette.scroll_y, 0.0);
    }

    #[test]
    fn a_value_out_of_range_is_refused_and_escape_goes_back_to_the_list() {
        let mut h = open(Lang::En, &[], &|_| Ok(()));
        type_in(&mut h, "percent");
        h.key_press(Key::Enter);
        h.run();
        type_in(&mut h, "99999");
        h.key_press(Key::Enter);
        h.run();
        h.get_by_label_contains("Enter a value between 1 and 1000");
        assert!(h.state().events.is_empty());
        h.key_press(Key::Escape);
        h.run();
        assert!(h.state().palette.is_open());
        h.get_by_role(Role::TextInput);
        assert!(h.query_by_label_contains("Enter a value").is_none());
        assert!(
            h.query_all_by_label_contains(", Pages").count() >= 1,
            "the list is back"
        );
    }
}
