// SPDX-License-Identifier: GPL-3.0-or-later

//! One field of the inspector in its row (`panels-core.md` 5.1, 5.3): the component of the kind,
//! the origin symbol with its tooltip, the message under the field, and what the user did turned
//! into the value to write.

use std::cell::Cell;

use egui::Ui;
use serde_json::{Value, json};
use spork_canvas::ruler::Ruler;
use spork_geom::{Length, Point, Rect, Size, Unit};
use spork_model::PageId;

use super::fields::{COLORS, Entity, Field, Kind, Match, Opt};
use super::origin::{Computed, Extra, Reset, Source};
use crate::inspector::fields::{
    Anchor9Field, AssetField, AssetItem, Choice, Ctx, DragPhase, GroupEvent, How, LinkedInsets,
    ListEvent, Menu, Message, NumberEvent, NumberField, NumberKind, Origin, PageRefEvent,
    PageRefField, PointField, Row, Segment, Segmented, Select, SizeField, Switch, TagsField,
    TextEvent, TextField, TextKind, Value as Number,
};
use crate::panels::frame;
use crate::panels::pages::range::{self, Reading};
use crate::texts::Texts;

/// What the fields draw with, the same for all of them.
pub struct Draw<'a> {
    /// The texts and the way numbers are written.
    pub fx: Ctx<'a>,
    /// The unit of lengths.
    pub unit: Unit,
    /// The document cannot be changed.
    pub read_only: bool,
    /// The lists the fields pick from.
    pub lists: &'a Lists,
    /// What the origin rules need.
    pub extra: &'a Extra,
    /// The sheet of each selected slot of a free montage, in the order of the targets of the
    /// slot fields; `None` while that sheet is not known.
    pub slot_frames: Vec<Option<SlotFrame>>,
}

/// The sheet a slot of a free montage lies on, for its position fields.
#[derive(Clone, Copy, Debug)]
pub struct SlotFrame {
    /// The rulers of the sheet.
    pub ruler: Ruler,
    /// Where the engine put the origin of the montage on the sheet: its slot rectangles are
    /// stored relative to it (with a sheet size from the layout it lies at the margins).
    pub origin: Point,
}

/// The lists a field can pick from.
#[derive(Debug, Default)]
pub struct Lists {
    /// The papers of the library.
    pub papers: Vec<AssetItem>,
    /// The presses of the library.
    pub presses: Vec<AssetItem>,
    /// The fold schemes of the library.
    pub folds: Vec<AssetItem>,
    /// The ids of the pages of the pool, in order, as far as they are loaded.
    pub pool: Vec<PageId>,
    /// The number of pages of the pool.
    pub pool_total: u32,
    /// The variables of the templates and expressions of a mark, with whether only a mark on
    /// slots can use them (`panels-domain.md` 2.3.4).
    pub variables: Vec<(String, bool)>,
    /// The parts of the job: id and name, in order.
    pub parts: Vec<(String, String)>,
    /// The mark sets of the cutting systems (`markset.cutter.*`).
    pub profiles: Vec<AssetItem>,
    /// The folder of the job file, when it has one: a path of a mark inside it shows relative.
    pub job_dir: Option<String>,
    /// Where each page lies in `pool`, made when a field first asks: a part names its pages by
    /// id, and a lookup in the list for each one would take time that grows with the square of
    /// the pages.
    pub(super) positions: std::sync::OnceLock<std::collections::HashMap<PageId, usize>>,
}

impl Lists {
    /// The place in the pool (from 0) of the page with this id as the field has it in JSON.
    pub fn position_of(&self, id: &str) -> Option<usize> {
        let id = PageId(uuid::Uuid::parse_str(id).ok()?);
        self.positions
            .get_or_init(|| {
                let mut positions = std::collections::HashMap::with_capacity(self.pool.len());
                for (at, &page) in self.pool.iter().enumerate() {
                    positions.entry(page).or_insert(at);
                }
                positions
            })
            .get(&id)
            .copied()
    }

    /// Whether every page of the pool is loaded: a range or a reference can be resolved only
    /// then, and one that is written before would drop the pages that are not there yet.
    pub fn pool_complete(&self) -> bool {
        self.pool.len() >= self.pool_total as usize
    }
}

/// A field with its value.
pub struct One<'a> {
    /// What the field belongs to.
    pub entity: Entity,
    /// The field.
    pub field: &'a Field,
    /// The current value, `null` for none.
    pub value: &'a Value,
    /// The whole object of the first target (a field of a mark looks at its anchor and kind).
    pub object: &'a Value,
    /// The whole objects of all targets (a choice must fit every one of them).
    pub objects: &'a [&'a Value],
    /// Several objects have different values.
    pub mixed: bool,
    /// The origin of the value.
    pub source: &'a Source,
    /// The message under the field.
    pub message: Option<&'a Message>,
    /// The name of the field in the interface (unique inside the panel).
    pub salt: &'a str,
    /// The context menu of the label (sharing the field as a template parameter).
    pub menu: Option<Menu<'a>>,
    /// The badge of the template parameter the field is shared as, with its tooltip.
    pub badge: Option<(&'a str, &'a str)>,
}

/// What the user did in a field.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Write this value at the pointer of the field.
    Set(Value),
    /// Change only these keys of the value of the field: each object keeps what it has for the
    /// others (a coordinate that was not touched while the objects differ in it). An object
    /// that has no value (`null`) starts from `base`.
    Merge {
        /// The keys that changed.
        part: Value,
        /// The value of an object that has none.
        base: Value,
        /// The pointer of the object when it is not the one of the field (the correction of
        /// the back side has a field for each value, and the object is their parent).
        at: Option<&'static str>,
    },
    /// Write its own value to each object, in the order of the objects of the field (`One::objects`):
    /// a change that keeps what each object has, while the objects differ.
    Each(Vec<Value>),
    /// Set the pages of the part.
    Pages(Vec<PageId>),
    /// Go back to the automatic value.
    Reset(Reset),
    /// The input cannot be sent; this is the reason.
    Invalid(String),
    /// Ask the system dialog for the file of a mark (a PDF with `pdf`, otherwise an image).
    PickFile {
        /// A PDF file.
        pdf: bool,
    },
    /// Take the field out of the patch of a mark of the library (`✎`).
    Unpatch,
}

fn length_of(value: &Value) -> Option<Length> {
    serde_json::from_value(value.clone()).ok()
}

pub(super) fn length_json(length: Length) -> Value {
    serde_json::to_value(length).unwrap_or(Value::Null)
}

/// The text of a length in the unit of the program, with the unit.
fn length_text(texts: &Texts, length: Length, unit: Unit) -> String {
    let style = frame::decimal_style(texts);
    format!(
        "{} {}",
        frame::length_text(length.to_pt(), unit, style),
        frame::unit_name(unit)
    )
}

/// The symbol, and the tooltip of it.
fn origin_of(d: &Draw<'_>, source: &Source) -> (Origin, Option<String>) {
    let texts = d.fx.texts;
    match source {
        Source::None => (Origin::None, None),
        Source::Overridden => (Origin::Manual, Some(texts.get("inspector-goal-library"))),
        Source::Manual(reset) => {
            let goal = match reset.goal {
                super::origin::Goal::Automatic => texts.get("inspector-goal-automatic"),
                super::origin::Goal::FromPages => texts.get("inspector-goal-from-pages"),
                super::origin::Goal::FromBinding => texts.get("inspector-goal-from-binding"),
            };
            (Origin::Manual, Some(goal))
        }
        Source::Computed(Computed::SpineWidth(width)) => (
            Origin::Computed,
            Some(width.map_or_else(
                || texts.get("inspector-computed-unknown"),
                |w| length_text(texts, w, d.unit),
            )),
        ),
        Source::Computed(Computed::FinishedSize(size)) => (
            Origin::Computed,
            Some(size.map_or_else(
                || texts.get("inspector-computed-unknown"),
                |s| {
                    format!(
                        "{} × {}",
                        length_text(texts, s.w, d.unit),
                        length_text(texts, s.h, d.unit)
                    )
                },
            )),
        ),
        Source::Preset { name } => (
            Origin::Preset,
            Some(texts.fmt("inspector-from-fold-scheme", &[("name", name)])),
        ),
        Source::FromLayout { name } => (
            Origin::Inherited,
            Some(texts.fmt("inspector-from-layout", &[("name", name)])),
        ),
        Source::FromBinding { value } => (
            Origin::Inherited,
            Some(texts.fmt(
                "inspector-from-binding",
                &[("value", &length_text(texts, *value, d.unit))],
            )),
        ),
    }
}

/// The label of an option.
fn option_label(texts: &Texts, entity: Entity, field: &Field, option: &Opt) -> String {
    texts.get(&field.option_key(entity, option))
}

/// The index of the option the value stands for.
fn selected_of(options: &[Opt], matching: Match, value: &Value) -> Option<usize> {
    options.iter().position(|option| match matching {
        Match::Tag => value.get("kind").and_then(Value::as_str) == Some(option.id),
        Match::Plain => value.as_str() == Some(option.id),
        Match::Number => {
            // An option that sends `null` is the one for "none".
            (value.is_null() && option.json == "null")
                || value.as_u64().map(|n| n.to_string()).as_deref() == Some(option.id)
        }
    })
}

/// What an option sends: the value of the spec, with the effective value where the field has
/// one (a size or a spine that goes to "fixed" keeps what it showed).
fn chosen(field: &Field, option: &Opt, extra: &Extra) -> Value {
    let mut value = option.value();
    match (field.pointer, option.id) {
        ("/finished_size", "fixed") => {
            if let Some(size) = extra.size_from_pages {
                value = json!({ "kind": "fixed", "size": size });
            }
        }
        ("/spine", "fixed") => {
            if let Some(width) = extra.spine_width {
                value = json!({ "kind": "fixed", "width": width });
            }
        }
        _ => {}
    }
    value
}

/// The text of the pages of a part as a range, from their positions in the pool.
#[must_use]
pub fn range_text(positions: &[u32]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut at = 0;
    while at < positions.len() {
        let start = positions[at];
        let mut end = start;
        while at + 1 < positions.len() && positions[at + 1] == end + 1 {
            at += 1;
            end = positions[at];
        }
        parts.push(if start == end {
            start.to_string()
        } else {
            format!("{start}-{end}")
        });
        at += 1;
    }
    parts.join(", ")
}

/// Draws the field and returns what the user did.
pub fn show(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>) -> Option<Edit> {
    let texts = d.fx.texts;
    let label = texts.get(&one.field.label_key(one.entity));
    let (origin, hint) = origin_of(d, one.source);
    let reset = Cell::new(false);
    let spec = Row {
        label: &label,
        origin,
        origin_hint: hint.as_deref(),
        message: one.message,
        reset: Some(&reset),
        menu: one.menu,
        badge: one.badge,
        ..Row::default()
    };
    let edit = draw(ui, d, one, &label, &spec);
    if reset.get() && !d.read_only {
        match one.source {
            Source::Manual(target) => return Some(Edit::Reset(*target)),
            Source::Overridden => return Some(Edit::Unpatch),
            _ => {}
        }
    }
    edit
}

fn draw(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>, label: &str, spec: &Row<'_>) -> Option<Edit> {
    let texts = d.fx.texts;
    let ro = d.read_only;
    let salt = one.salt;
    let value = one.value;
    let mixed = one.mixed;
    match one.field.kind {
        Kind::Text | Kind::TextArea | Kind::Date => {
            let kind = match one.field.kind {
                Kind::TextArea => TextKind::Multiline,
                Kind::Date => TextKind::Date,
                _ => TextKind::Plain,
            };
            let text = value.as_str().unwrap_or_default();
            let shown = (!mixed).then_some(text);
            match TextField::new(salt, kind, shown)
                .read_only(ro)
                .show(ui, &d.fx, spec)?
            {
                TextEvent::Commit(text) => Some(Edit::Set(
                    if text.is_empty() && matches!(one.field.kind, Kind::Date) {
                        Value::Null
                    } else {
                        Value::String(text)
                    },
                )),
            }
        }
        Kind::Tags => {
            let tags: Vec<String> = value
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|t| t.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            match TagsField::new(salt, &tags)
                .read_only(ro)
                .show(ui, &d.fx, spec)?
            {
                ListEvent::Commit(tags) => Some(Edit::Set(json!(tags))),
            }
        }
        Kind::Length | Kind::OptionalLength => {
            let registration = one.field.pointer.starts_with("/sheet/back_registration/");
            let shown = (!mixed)
                .then(|| length_of(value).or(registration.then_some(Length::ZERO)))
                .flatten()
                .map(Number::Length);
            let event = NumberField::new(salt, NumberKind::Length(d.unit), shown)
                .read_only(ro)
                .show(ui, &d.fx, spec);
            // The number field has no empty input: an optional length that is set is taken away
            // with a button of its own.
            if matches!(one.field.kind, Kind::OptionalLength)
                && !ro
                && !mixed
                && !value.is_null()
                && ui
                    .small_button(texts.get("inspector-length-clear"))
                    .clicked()
            {
                return Some(Edit::Set(Value::Null));
            }
            let Number::Length(length) = settled(event)? else {
                return None;
            };
            Some(if registration {
                back_registration(one, &length_json(length))
            } else {
                Edit::Set(length_json(length))
            })
        }
        Kind::Integer { min, optional } => {
            if optional {
                let text = value.as_u64().map(|n| n.to_string()).unwrap_or_default();
                let shown = (!mixed).then_some(text.as_str());
                let TextEvent::Commit(typed) = TextField::new(salt, TextKind::Plain, shown)
                    .read_only(ro)
                    .show(ui, &d.fx, spec)?;
                let typed = typed.trim();
                if typed.is_empty() {
                    return Some(Edit::Set(Value::Null));
                }
                return match typed.parse::<u64>() {
                    Ok(n) if i64::try_from(n).is_ok_and(|n| n >= min) => Some(Edit::Set(json!(n))),
                    Ok(_) => Some(Edit::Invalid(texts.get("field-error-out-of-range"))),
                    Err(_) => Some(Edit::Invalid(texts.get("field-error-number-expected"))),
                };
            }
            let shown = (!mixed)
                .then(|| value.as_u64())
                .flatten()
                .map(|n| Number::Number(n as f64));
            let kind = NumberKind::integer(min as f64, 1.0e9);
            match NumberField::new(salt, kind, shown)
                .read_only(ro)
                .show(ui, &d.fx, spec)?
            {
                NumberEvent::Commit(Number::Number(n))
                | NumberEvent::Step {
                    value: Number::Number(n),
                    ..
                }
                | NumberEvent::Drag {
                    phase: DragPhase::End,
                    value: Number::Number(n),
                } => Some(Edit::Set(json!(n.round() as u64))),
                _ => None,
            }
        }
        Kind::Segmented(options, matching) => {
            let labels: Vec<String> = options
                .iter()
                .map(|o| option_label(texts, one.entity, one.field, o))
                .collect();
            let segments: Vec<Segment<'_>> = labels
                .iter()
                .map(|label| Segment { label, icon: None })
                .collect();
            let selected = if mixed {
                None
            } else {
                selected_of(options, matching, value)
            };
            // "Fixed" keeps the size the pages have: it waits until that is known.
            let waiting = one.field.pointer == "/finished_size" && d.extra.size_pending;
            let picked = Segmented::new(salt, &segments, selected)
                .read_only(ro || waiting)
                .show(ui, &d.fx, spec)?;
            if Some(picked) == selected {
                return None;
            }
            // A page shows a source page only when one is dropped on it (the Sources panel): a
            // choice cannot name the source.
            if one.entity == Entity::Page
                && one.field.pointer == "/kind"
                && options[picked].id == "content"
            {
                return Some(Edit::Invalid(texts.get("field-page-kind-needs-source")));
            }
            // The page of a slot comes by dropping it there, as for the content of a page.
            if one.entity == Entity::Slot
                && one.field.pointer == "/content"
                && options[picked].id == "page"
            {
                return Some(Edit::Invalid(texts.get("field-slot-content-needs-page")));
            }
            Some(Edit::Set(chosen(one.field, &options[picked], d.extra)))
        }
        Kind::Select(options, matching) => {
            let labels: Vec<String> = options
                .iter()
                .map(|o| option_label(texts, one.entity, one.field, o))
                .collect();
            let choices: Vec<Choice<'_>> = labels.iter().map(|l| Choice::new(l)).collect();
            let selected = if mixed {
                None
            } else {
                selected_of(options, matching, value)
            };
            let picked = Select::new(salt, &choices, selected)
                .read_only(ro)
                .show(ui, &d.fx, spec)?;
            if Some(picked) == selected {
                return None;
            }
            Some(Edit::Set(chosen(one.field, &options[picked], d.extra)))
        }
        Kind::Colors => colors(ui, d, one, spec),
        Kind::Asset { kind, optional } => {
            let items = match kind {
                spork_model::AssetKind::FoldScheme => &d.lists.folds,
                spork_model::AssetKind::Press => &d.lists.presses,
                _ => &d.lists.papers,
            };
            let mut list = Vec::with_capacity(items.len() + 1);
            if optional {
                list.push(AssetItem {
                    id: String::new(),
                    name: texts.get("field-asset-none"),
                    favourite: false,
                });
            }
            list.extend(items.iter().cloned());
            let own = value
                .as_str()
                .or_else(|| value.pointer("/fold").and_then(Value::as_str));
            let inherited = d
                .extra
                .layout_of_part
                .as_ref()
                .map(|layout| layout.paper.as_str())
                .filter(|_| matches!(one.source, Source::FromLayout { .. }));
            let current = own.or(inherited).unwrap_or_default();
            let picked = AssetField::new(salt, &list, Some(current))
                .mixed(mixed)
                .read_only(ro)
                .show(ui, &d.fx, spec)?;
            if picked == own.unwrap_or_default() && !mixed {
                return None;
            }
            Some(Edit::Set(if picked.is_empty() {
                Value::Null
            } else {
                json!(picked)
            }))
        }
        Kind::Switch => {
            let on = (!mixed).then(|| !value.is_null());
            let now = Switch::new(salt, on).read_only(ro).show(ui, &d.fx, spec)?;
            Some(Edit::Set(if now {
                json!({ "front": "80mm", "back": "80mm" })
            } else {
                Value::Null
            }))
        }
        Kind::PageRef { optional } => {
            let ro = ro || !d.lists.pool_complete();
            let at = value.as_str().and_then(|id| d.lists.position_of(id));
            let page = at.map(|i| u32::try_from(i + 1).unwrap_or(u32::MAX));
            let event = PageRefField::new(salt, &[], None, page, Some(d.lists.pool_total))
                .read_only(ro)
                .show(ui, &d.fx, spec);
            // The number field has no empty input: an optional page that is set is taken away
            // with a button of its own.
            if optional
                && !ro
                && !mixed
                && !value.is_null()
                && ui.small_button(texts.get("inspector-page-clear")).clicked()
            {
                return Some(Edit::Set(Value::Null));
            }
            let PageRefEvent::Page { page, .. } = event? else {
                return None;
            };
            let id = d.lists.pool.get(page.checked_sub(1)? as usize)?;
            Some(Edit::Set(json!(id.to_string())))
        }
        Kind::PageRange => {
            // Pages that are not loaded yet cannot be named in a range, and a range that is
            // written without them would take them out of the part.
            let ro = ro || !d.lists.pool_complete();
            let positions: Vec<u32> = value
                .as_array()
                .map(|ids| {
                    ids.iter()
                        .filter_map(|id| id.as_str())
                        .filter_map(|id| d.lists.position_of(id))
                        .map(|i| u32::try_from(i + 1).unwrap_or(u32::MAX))
                        .collect()
                })
                .unwrap_or_default();
            let text = range_text(&positions);
            let shown = (!mixed).then_some(text.as_str());
            let TextEvent::Commit(typed) = TextField::new(salt, TextKind::Range, shown)
                .read_only(ro)
                .show(ui, &d.fx, spec)?;
            let reading = range::read(&typed, d.lists.pool_total);
            match reading {
                Reading::Empty => Some(Edit::Pages(Vec::new())),
                // A part lists its pages in reading order and may name a page twice: every
                // number of the range stays, unlike a selection (`range::pick`).
                Reading::Numbers(numbers) => Some(Edit::Pages(
                    numbers
                        .iter()
                        .filter_map(|&n| d.lists.pool.get(n.checked_sub(1)? as usize).copied())
                        .collect(),
                )),
                Reading::Error(error) => Some(Edit::Invalid(texts.expr_error(&error))),
            }
        }
        Kind::Summary => {
            ui.label(label);
            None
        }
        Kind::Flag => {
            // A switch the model does not write while it is on (the blocks of a ganged form).
            let default = one.field.pointer == "/generator/blocks";
            let on = (!mixed).then(|| value.as_bool().unwrap_or(default));
            let now = Switch::new(salt, on).read_only(ro).show(ui, &d.fx, spec)?;
            Some(Edit::Set(json!(now)))
        }
        Kind::OptionalText => {
            let text = value.as_str().unwrap_or_default();
            let shown = (!mixed).then_some(text);
            let TextEvent::Commit(text) = TextField::new(salt, TextKind::Plain, shown)
                .read_only(ro)
                .show(ui, &d.fx, spec)?;
            Some(Edit::Set(if text.is_empty() {
                Value::Null
            } else {
                Value::String(text)
            }))
        }
        Kind::Info => {
            let text = match value {
                Value::Null => String::new(),
                // The kind of a mark by its name (`mark-kind-…`).
                Value::String(kind)
                    if one.entity == Entity::Mark && one.field.pointer == "/kind/kind" =>
                {
                    let slug = match kind.as_str() {
                        "center_mark" => "center",
                        "pdf_mark" => "pdf",
                        other => other,
                    };
                    texts.get(&format!("mark-kind-{slug}"))
                }
                Value::String(text) => text.clone(),
                // The slots of a free montage: how many there are.
                Value::Array(list) => list.len().to_string(),
                other => other.to_string(),
            };
            let shown = (!mixed).then_some(text.as_str());
            let _ = TextField::new(salt, TextKind::Plain, shown)
                .read_only(true)
                .show(ui, &d.fx, spec);
            None
        }
        Kind::Point => {
            ui.label(label);
            let x = (!mixed).then(|| length_of(&value["x"])).flatten();
            let y = (!mixed).then(|| length_of(&value["y"])).flatten();
            let names = [texts.get("field-point-x"), texts.get("field-point-y")];
            let event = PointField::new(salt, [&names[0], &names[1]], [x, y], d.unit)
                .read_only(ro)
                .show(ui, &d.fx)?;
            let GroupEvent::Changed { values, how, .. } = event else {
                return None;
            };
            if is_drag_on_the_way(how) {
                return None;
            }
            let mut touched = serde_json::Map::new();
            for (name, value) in ["x", "y"].into_iter().zip(values) {
                if let Some(length) = value {
                    touched.insert(name.to_owned(), length_json(length));
                }
            }
            (!touched.is_empty()).then_some(Edit::Merge {
                part: Value::Object(touched),
                base: json!({}),
                at: None,
            })
        }
        Kind::Anchor9 => {
            let current: Option<spork_geom::Anchor9> = (!mixed)
                .then(|| serde_json::from_value(value.clone()).ok())
                .flatten();
            let picked = Anchor9Field::new(salt, current)
                .read_only(ro)
                .show(ui, &d.fx, spec)?;
            Some(Edit::Set(serde_json::to_value(picked).ok()?))
        }
        Kind::Rect if one.entity == Entity::Slot => slot_rect(ui, d, one),
        Kind::Rect => rect(ui, d, one),
        Kind::Toggle(on_value) => {
            let on = (!mixed).then(|| !value.is_null());
            let now = Switch::new(salt, on).read_only(ro).show(ui, &d.fx, spec)?;
            Some(Edit::Set(if now {
                serde_json::from_str(on_value).unwrap_or(Value::Null)
            } else {
                Value::Null
            }))
        }
        Kind::Size => size(ui, d, one, label),
        Kind::Rules => rules(ui, d, one, label),
        Kind::Insets { .. } => insets(ui, d, one),
        Kind::Count { min } => {
            let auto = texts.get("field-count-auto");
            let text = match value {
                Value::Number(n) => n.to_string(),
                _ => auto.clone(),
            };
            let shown = (!mixed).then_some(text.as_str());
            let TextEvent::Commit(typed) = TextField::new(salt, TextKind::Plain, shown)
                .read_only(ro)
                .show(ui, &d.fx, spec)?;
            let typed = typed.trim();
            if typed.is_empty()
                || typed.eq_ignore_ascii_case(&auto)
                || typed.eq_ignore_ascii_case("auto")
            {
                return Some(Edit::Set(json!("auto")));
            }
            match typed.parse::<u64>() {
                Ok(n) if i64::try_from(n).is_ok_and(|n| n >= min) => Some(Edit::Set(json!(n))),
                Ok(_) => Some(Edit::Invalid(texts.get("field-error-out-of-range"))),
                Err(_) => Some(Edit::Invalid(texts.get("field-error-number-expected"))),
            }
        }
        Kind::Template { .. }
        | Kind::Expression
        | Kind::MarkColor
        | Kind::Rotation { .. }
        | Kind::Font
        | Kind::Patches
        | Kind::TintSteps
        | Kind::Parts
        | Kind::Symbology
        | Kind::File { .. }
        | Kind::Profile
        | Kind::Signed { .. }
        | Kind::Repeat
        | Kind::SlotAt
        | Kind::OptionalSize(_) => super::mark_rows::draw(ui, d, one, label, spec).flatten(),
        Kind::Decimal(places) => {
            let default = default_of(one.field.pointer);
            let shown = (!mixed)
                .then(|| value.as_f64().or(default))
                .flatten()
                .map(Number::Number);
            let kind = NumberKind::Number {
                decimals: places,
                range: None,
            };
            let n = number_of(
                NumberField::new(salt, kind, shown)
                    .read_only(ro)
                    .show(ui, &d.fx, spec),
            )?;
            Some(if one.entity == Entity::Sheet {
                back_registration(one, &json!(n))
            } else {
                Edit::Set(json!(n))
            })
        }
    }
}

/// The controls that belong under a choice of the page fields: the percentages of a scale, the
/// method and width of a generated bleed, the size of a placeholder. Each writes the whole value
/// of the field it belongs to.
pub fn extras(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>) -> Option<Edit> {
    if one.mixed {
        return None;
    }
    let kind = one.value.get("kind").and_then(Value::as_str);
    match (one.entity, one.field.pointer, kind) {
        (Entity::Sheet, "/sheet/sheet_size", Some("fixed")) => {
            let size: Size<Length> = serde_json::from_value(one.value.get("size")?.clone()).ok()?;
            let title = d.fx.texts.get("field-layout-sheet-sheet_size-size");
            let w = d.fx.texts.get("field-size-width");
            let h = d.fx.texts.get("field-size-height");
            let salt = format!("{}-size", one.salt);
            let event =
                SizeField::new(salt, &title, [&w, &h], [Some(size.w), Some(size.h)], d.unit)
                    .read_only(d.read_only)
                    .show(ui, &d.fx)?;
            let GroupEvent::Changed { values, how, .. } = event else {
                return None;
            };
            if is_drag_on_the_way(how) {
                return None;
            }
            Some(Edit::Set(json!({
                "kind": "fixed",
                "size": { "w": values[0].unwrap_or(size.w), "h": values[1].unwrap_or(size.h) },
            })))
        }
        (Entity::Page, _, _) => page_extras(ui, d, one, kind),
        _ => None,
    }
}

/// The extras of the page fields.
fn page_extras(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>, kind: Option<&str>) -> Option<Edit> {
    match (one.field.pointer, kind) {
        ("/adjust/scale", Some("percent")) => percent_pair(ui, d, one),
        ("/adjust/bleed_source", Some("generate")) => generated_bleed(ui, d, one),
        ("/kind", Some("content")) => {
            let n = one
                .value
                .get("page_index")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                + 1;
            let text =
                d.fx.texts
                    .fmt("field-page-kind-origin", &[("n", &n.to_string())]);
            ui.label(text);
            None
        }
        ("/kind", Some("placeholder")) => {
            let size: Size<Length> = serde_json::from_value(one.value.get("size")?.clone()).ok()?;
            let title = d.fx.texts.get("field-page-kind-swap");
            let w = d.fx.texts.get("field-page-kind-width");
            let h = d.fx.texts.get("field-page-kind-height");
            let salt = format!("{}-size", one.salt);
            let event =
                SizeField::new(salt, &title, [&w, &h], [Some(size.w), Some(size.h)], d.unit)
                    .read_only(d.read_only)
                    .show(ui, &d.fx)?;
            let GroupEvent::Changed { values, how, .. } = event else {
                return None;
            };
            if is_drag_on_the_way(how) {
                return None;
            }
            Some(Edit::Set(json!({
                "kind": "placeholder",
                "size": { "w": values[0].unwrap_or(size.w), "h": values[1].unwrap_or(size.h) },
            })))
        }
        _ => None,
    }
}

/// The value a number field ends with: a typed one, a step, or the end of a drag.
pub(super) fn settled(event: Option<NumberEvent>) -> Option<Number> {
    match event? {
        NumberEvent::Commit(value)
        | NumberEvent::Step { value, .. }
        | NumberEvent::Drag {
            phase: DragPhase::End,
            value,
        } => Some(value),
        NumberEvent::Drag { .. } => None,
    }
}

/// What a value of the correction of the back side is when the layout has none: the neutral one.
fn default_of(pointer: &str) -> Option<f64> {
    match pointer.rsplit('/').next()? {
        "rotation" | "shear" => Some(0.0),
        "scale_x" | "scale_y" => Some(1.0),
        _ => None,
    }
}

/// The neutral correction of the back side, what the first input starts from.
fn no_correction() -> Value {
    json!({ "dx": "0pt", "dy": "0pt", "rotation": 0.0, "scale_x": 1.0, "scale_y": 1.0, "shear": 0.0 })
}

/// A change of one value of the correction of the back side: the first one makes the correction
/// (`/sheet/back_registration` is empty until then, taken from the press).
fn back_registration(one: &One<'_>, value: &Value) -> Edit {
    let key = one.field.pointer.rsplit('/').next().unwrap_or_default();
    Edit::Merge {
        part: json!({ key: value }),
        base: no_correction(),
        at: Some("/sheet/back_registration"),
    }
}

fn number_of(event: Option<NumberEvent>) -> Option<f64> {
    match settled(event)? {
        Number::Number(n) => Some(n),
        Number::Length(_) => None,
    }
}

/// The horizontal and vertical percentage of a scale in percent.
fn percent_pair(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>) -> Option<Edit> {
    let texts = d.fx.texts;
    let mut now = [
        one.value.get("x").and_then(Value::as_f64).unwrap_or(100.0),
        one.value.get("y").and_then(Value::as_f64).unwrap_or(100.0),
    ];
    let mut changed = false;
    for (at, axis) in ["x", "y"].into_iter().enumerate() {
        let label = texts.get(&format!("field-page-adjust-scale-{axis}"));
        let spec = Row {
            label: &label,
            ..Row::default()
        };
        let kind = NumberKind::Percent {
            range: Some((1.0, 10_000.0)),
        };
        let salt = format!("{}-{axis}", one.salt);
        let event = NumberField::new(salt, kind, Some(Number::Number(now[at])))
            .read_only(d.read_only)
            .show(ui, &d.fx, &spec);
        if let Some(n) = number_of(event) {
            now[at] = n;
            changed = true;
        }
    }
    changed.then(|| Edit::Set(json!({ "kind": "percent", "x": now[0], "y": now[1] })))
}

/// The method and the width of a bleed that is generated.
fn generated_bleed(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>) -> Option<Edit> {
    let texts = d.fx.texts;
    let mode = one
        .value
        .get("mode")
        .and_then(Value::as_str)
        .unwrap_or("mirror");
    let width = one.value.get("width").and_then(length_of);
    let modes = ["mirror", "stretch", "scale"];
    let labels: Vec<String> = modes
        .iter()
        .map(|m| texts.get(&format!("field-page-adjust-bleed_source-{m}")))
        .collect();
    let segments: Vec<Segment<'_>> = labels
        .iter()
        .map(|label| Segment { label, icon: None })
        .collect();
    let selected = modes.iter().position(|m| *m == mode);
    let method = texts.get("field-page-adjust-bleed_source-mode");
    let spec = Row {
        label: &method,
        ..Row::default()
    };
    let salt = format!("{}-mode", one.salt);
    if let Some(picked) = Segmented::new(salt, &segments, selected)
        .read_only(d.read_only)
        .show(ui, &d.fx, &spec)
        && Some(picked) != selected
    {
        return Some(Edit::Set(
            json!({ "kind": "generate", "mode": modes[picked], "width": width }),
        ));
    }
    let label = texts.get("field-page-adjust-bleed_source-width");
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    let salt = format!("{}-width", one.salt);
    let event = NumberField::new(salt, NumberKind::Length(d.unit), width.map(Number::Length))
        .read_only(d.read_only)
        .show(ui, &d.fx, &spec);
    let Number::Length(length) = settled(event)? else {
        return None;
    };
    Some(Edit::Set(
        json!({ "kind": "generate", "mode": mode, "width": length }),
    ))
}

/// Whether a change of a group is a step of a drag that has not ended: the steps on the way would
/// be one undo step each, and a cancelled drag would leave them behind.
fn is_drag_on_the_way(how: How) -> bool {
    matches!(
        how,
        How::Drag(DragPhase::Start | DragPhase::Move | DragPhase::Cancel)
    )
}

/// The four lengths of a rectangle, each in a row of its own; the whole rectangle is written.
/// Width and height of the field: only the one that was touched is written, so that objects that
/// differ in the other one keep theirs.
fn size(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>, label: &str) -> Option<Edit> {
    let texts = d.fx.texts;
    let now: Option<Size<Length>> = (!one.mixed)
        .then(|| serde_json::from_value(one.value.clone()).ok())
        .flatten();
    let w = texts.get("field-size-width");
    let h = texts.get("field-size-height");
    let event = SizeField::new(
        one.salt.to_owned(),
        label,
        [&w, &h],
        [now.map(|size| size.w), now.map(|size| size.h)],
        d.unit,
    )
    .read_only(d.read_only)
    .show(ui, &d.fx)?;
    let GroupEvent::Changed { values, how, .. } = event else {
        return None;
    };
    if is_drag_on_the_way(how) {
        return None;
    }
    let mut touched = serde_json::Map::new();
    for (name, value) in ["w", "h"].into_iter().zip(values) {
        if let Some(length) = value {
            touched.insert(name.to_owned(), length_json(length));
        }
    }
    (!touched.is_empty()).then_some(Edit::Merge {
        part: Value::Object(touched),
        base: json!({ "w": "0pt", "h": "0pt" }),
        at: None,
    })
}

/// Four distances from the edges. Without a value (taken from elsewhere) the first input makes
/// them all.
fn insets(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>) -> Option<Edit> {
    let texts = d.fx.texts;
    let names = ["top", "bottom", "left", "right"];
    let shown = |name: &str| (!one.mixed).then(|| length_of(&one.value[name])).flatten();
    let labels: Vec<String> = names
        .iter()
        .map(|name| texts.get(&format!("field-inset-{name}")))
        .collect();
    let title = texts.get(&one.field.label_key(one.entity));
    let event = LinkedInsets::new(
        one.salt.to_owned(),
        &title,
        [&labels[0], &labels[1], &labels[2], &labels[3]],
        [
            shown(names[0]),
            shown(names[1]),
            shown(names[2]),
            shown(names[3]),
        ],
        d.unit,
    )
    .read_only(d.read_only)
    .show(ui, &d.fx)?;
    let GroupEvent::Changed { values, how, .. } = event else {
        return None;
    };
    if is_drag_on_the_way(how) {
        return None;
    }
    let mut touched = serde_json::Map::new();
    for (name, value) in names.into_iter().zip(values) {
        if let Some(length) = value {
            touched.insert(name.to_owned(), length_json(length));
        }
    }
    (!touched.is_empty()).then_some(Edit::Merge {
        part: Value::Object(touched),
        base: json!({ "left": "0pt", "right": "0pt", "top": "0pt", "bottom": "0pt" }),
        at: None,
    })
}

fn rect(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>) -> Option<Edit> {
    let texts = d.fx.texts;
    let ro = d.read_only;
    let label = texts.get(&one.field.label_key(one.entity));
    ui.label(label);
    let names = ["x0", "y0", "x1", "y1"];
    let mut edit = None;
    for name in names {
        let shown = (!one.mixed)
            .then(|| length_of(&one.value[name]))
            .flatten()
            .map(Number::Length);
        let row_label = texts.get(&format!("field-rect-{name}"));
        let spec = Row {
            label: &row_label,
            ..Row::default()
        };
        let salt = format!("{}-{name}", one.salt);
        let event = NumberField::new(salt, NumberKind::Length(d.unit), shown)
            .read_only(ro)
            .show(ui, &d.fx, &spec);
        let length = match event {
            Some(
                NumberEvent::Commit(Number::Length(l))
                | NumberEvent::Step {
                    value: Number::Length(l),
                    ..
                }
                | NumberEvent::Drag {
                    phase: DragPhase::End,
                    value: Number::Length(l),
                },
            ) => Some(l),
            _ => None,
        };
        if let Some(length) = length {
            edit = Some(Edit::Merge {
                part: json!({ name: length_json(length) }),
                base: json!({}),
                at: None,
            });
        }
    }
    edit
}

/// The smallest width and height of a slot (`panels-core.md` 5.3.6).
const MIN_SLOT: f64 = 1.0;

/// The trim rectangle of a slot of a free montage: the position of the corner that matches the
/// corner of the ruler origin, in ruler coordinates, then width and height. What is typed is
/// converted back to sheet coordinates; only the coordinates the input moves are written.
fn slot_rect(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>) -> Option<Edit> {
    let texts = d.fx.texts;
    ui.label(texts.get(&one.field.label_key(one.entity)));
    let stored: Vec<Value> = one
        .objects
        .iter()
        .map(|object| {
            object
                .pointer(one.field.pointer)
                .cloned()
                .unwrap_or(Value::Null)
        })
        .collect();
    // Each slot with the sheet it lies on; slots of several layouts each count on their own.
    let frames: Vec<Option<SlotFrame>> = (0..stored.len())
        .map(|i| d.slot_frames.get(i).copied().flatten())
        .collect();
    // In sheet space: the stored rectangles are relative to the origin of the montage.
    let rects: Vec<Option<Rect>> = stored
        .iter()
        .zip(&frames)
        .map(|(value, frame)| {
            let origin = (*frame)?.origin;
            slot_bounds(value).map(|r| r.translate(origin.x, origin.y))
        })
        .collect();
    // x, y, width and height of each slot, in points.
    let numbers: Vec<Option<[f64; 4]>> = rects
        .iter()
        .zip(&frames)
        .map(|(rect, frame)| {
            let (rect, ruler) = ((*rect)?, (*frame)?.ruler);
            let at = ruler.position(rect);
            Some([at.x, at.y, rect.x1 - rect.x0, rect.y1 - rect.y0])
        })
        .collect();
    let unknown = frames.iter().any(Option::is_none);
    let mut edit = None;
    for (part, name) in ["x", "y", "w", "h"].into_iter().enumerate() {
        let first = numbers.first().copied().flatten().map(|n| n[part]);
        let same = first.filter(|first| {
            numbers
                .iter()
                .all(|n| n.is_some_and(|n| (n[part] - first).abs() < 1e-6))
        });
        let shown = same.map(|pt| Number::Length(Length::from_pt_in(pt, d.unit)));
        let row_label = texts.get(&format!("field-slot-rect-{name}"));
        let spec = Row {
            label: &row_label,
            ..Row::default()
        };
        let salt = format!("{}-{name}", one.salt);
        let event = NumberField::new(salt, NumberKind::Length(d.unit), shown)
            .read_only(d.read_only || unknown)
            .show(ui, &d.fx, &spec);
        let Some(
            NumberEvent::Commit(Number::Length(length))
            | NumberEvent::Step {
                value: Number::Length(length),
                ..
            }
            | NumberEvent::Drag {
                phase: DragPhase::End,
                value: Number::Length(length),
            },
        ) = event
        else {
            continue;
        };
        if part > 1 && length.to_pt() < MIN_SLOT - 1e-9 {
            edit = Some(Edit::Invalid(texts.get("field-error-out-of-range")));
            continue;
        }
        let values = stored
            .iter()
            .zip(&rects)
            .zip(&numbers)
            .zip(&frames)
            .map(|(((stored, rect), numbers), frame)| {
                let (Some(rect), Some([x, y, width, height]), Some(frame)) =
                    (*rect, *numbers, *frame)
                else {
                    return stored.clone();
                };
                let (ruler, shift) = (frame.ruler, frame.origin);
                let to = length.to_pt();
                let new = match part {
                    0 => ruler.moved(rect, Point::new(to, y)),
                    1 => ruler.moved(rect, Point::new(x, to)),
                    2 => ruler.resized(rect, to, height),
                    _ => ruler.resized(rect, width, to),
                };
                let back = |r: Rect| r.translate(-shift.x, -shift.y);
                slot_written(stored, back(rect), back(new), d.unit)
            })
            .collect();
        edit = Some(Edit::Each(values));
    }
    edit
}

/// The rectangle a stored value of a slot names, in points.
fn slot_bounds(value: &Value) -> Option<Rect> {
    let at = |name: &str| length_of(&value[name]).map(Length::to_pt);
    Some(Rect::new(at("x0")?, at("y0")?, at("x1")?, at("y1")?))
}

/// `stored` with the coordinates that differ between `old` and `new` written in `unit`; the
/// others stay as they were entered.
fn slot_written(stored: &Value, old: Rect, new: Rect, unit: Unit) -> Value {
    let mut value = stored.clone();
    for (name, was, now) in [
        ("x0", old.x0, new.x0),
        ("y0", old.y0, new.y0),
        ("x1", old.x1, new.x1),
        ("y1", old.y1, new.y1),
    ] {
        if (was - now).abs() > 1e-6 {
            value[name] = length_json(Length::from_pt_in(now, unit));
        }
    }
    value
}

/// The colours of a part: the usual ones in a list, "custom" with two integers, and "unknown".
fn colors(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>, spec: &Row<'_>) -> Option<Edit> {
    let texts = d.fx.texts;
    let value = one.value;
    // Whether the user chose "Custom": the numbers may equal a usual combination, and the
    // inputs stay until another entry is chosen.
    let editing = egui::Id::unique(("inspector-colors-custom", one.salt));
    let asked = ui
        .data(|data| data.get_temp::<bool>(editing))
        .unwrap_or(false);
    let custom = !value.is_null()
        && (asked
            || !COLORS
                .iter()
                .any(|&(front, back)| super::fields::colors_are(value, front, back)));
    let mut labels: Vec<String> = COLORS
        .iter()
        .map(|(front, back)| format!("{front}/{back}"))
        .collect();
    labels.push(texts.get("field-part-colors-custom"));
    labels.push(texts.get("field-part-colors-unknown"));
    let choices: Vec<Choice<'_>> = labels.iter().map(|l| Choice::new(l)).collect();
    let selected = if one.mixed {
        None
    } else if value.is_null() {
        Some(COLORS.len() + 1)
    } else if custom {
        Some(COLORS.len())
    } else {
        COLORS
            .iter()
            .position(|&(front, back)| super::fields::colors_are(value, front, back))
    };
    let mut edit = None;
    if let Some(picked) = Select::new(one.salt, &choices, selected)
        .read_only(d.read_only)
        .show(ui, &d.fx, spec)
        && Some(picked) != selected
    {
        // "Custom" keeps the numbers the part has (a usual combination too) and shows the two
        // inputs for them; a part without colours starts at 4/4. Parts with different colours
        // take the colours of the first one, so that the inputs have one value to show.
        ui.data_mut(|data| data.insert_temp(editing, picked == COLORS.len()));
        edit = match picked {
            i if i < COLORS.len() => Some(Edit::Set(
                json!({ "front": COLORS[i].0, "back": COLORS[i].1 }),
            )),
            i if i == COLORS.len() => {
                if value.is_null() {
                    Some(Edit::Set(json!({ "front": 4, "back": 4 })))
                } else {
                    one.mixed.then(|| Edit::Set(value.clone()))
                }
            }
            _ => Some(Edit::Set(Value::Null)),
        };
    }
    if custom && !one.mixed {
        for (side, name) in [
            ("front", "field-part-colors-front"),
            ("back", "field-part-colors-back"),
        ] {
            let label = texts.get(name);
            let row = Row {
                label: &label,
                ..Row::default()
            };
            let n = value.get(side).and_then(Value::as_u64).unwrap_or(0);
            let salt = format!("{}-{side}", one.salt);
            if let Some(
                NumberEvent::Commit(Number::Number(n))
                | NumberEvent::Step {
                    value: Number::Number(n),
                    ..
                }
                | NumberEvent::Drag {
                    phase: DragPhase::End,
                    value: Number::Number(n),
                },
            ) = NumberField::new(
                salt,
                NumberKind::integer(0.0, 255.0),
                Some(Number::Number(n as f64)),
            )
            .read_only(d.read_only)
            .show(ui, &d.fx, &row)
            {
                let mut next = value.clone();
                next[side] = json!(n.round() as u64);
                edit = Some(Edit::Set(next));
            }
        }
    }
    edit
}

/// The kinds of assignment rule, in the order of the menu (`panels-core.md` 5.4).
const RULE_KINDS: [&str; 3] = ["page_range", "page_size", "sheet_count"];

/// A new rule of a kind: the range of all pages, a size of A4 and one sheet.
fn rule_default(kind: &str) -> Value {
    match kind {
        "page_size" => json!({
            "kind": "page_size",
            "size": { "w": "210mm", "h": "297mm" },
            "tolerance": "1mm"
        }),
        "sheet_count" => json!({ "kind": "sheet_count", "first_n_sheets": 1 }),
        _ => json!({ "kind": "page_range", "range": "1-n" }),
    }
}

/// The rules that send pages to a layout: one block per rule with its kind and values, a way to
/// take a rule out and one to add a rule. Every change writes the whole list.
fn rules(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>, label: &str) -> Option<Edit> {
    let texts = d.fx.texts;
    let ro = d.read_only;
    let list: Vec<Value> = one.value.as_array().cloned().unwrap_or_default();
    let mut edit: Option<Edit> = None;
    ui.label(label);
    if list.is_empty() {
        ui.label(texts.get("field-rules-none"));
    }
    for (i, rule) in list.iter().enumerate() {
        let kind = rule
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("page_range");
        let salt = format!("{}-rule-{i}", one.salt);
        let with = |next: Value| {
            let mut all = list.clone();
            all[i] = next;
            Edit::Set(Value::Array(all))
        };
        let labels: Vec<String> = RULE_KINDS
            .iter()
            .map(|k| texts.get(&format!("field-rules-kind-{k}")))
            .collect();
        let choices: Vec<Choice<'_>> = labels.iter().map(|l| Choice::new(l)).collect();
        let selected = RULE_KINDS.iter().position(|k| *k == kind);
        let title = texts.get("field-rules-kind");
        let row = Row {
            label: &title,
            ..Row::default()
        };
        if let Some(picked) = Select::new(format!("{salt}-kind"), &choices, selected)
            .read_only(ro)
            .show(ui, &d.fx, &row)
            && Some(picked) != selected
        {
            edit = Some(with(rule_default(RULE_KINDS[picked])));
        }
        match kind {
            "page_size" => {
                let size: Size<Length> = rule
                    .get("size")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_else(|| Size::new(Length::mm(210.0), Length::mm(297.0)));
                if let Some(Edit::Set(size)) =
                    finished_size_value(ui, d, &format!("{salt}-size"), size)
                {
                    let mut next = rule.clone();
                    next["size"] = size;
                    edit = Some(with(next));
                }
                let tolerance = rule.get("tolerance").and_then(length_of);
                let title = texts.get("field-rules-tolerance");
                let row = Row {
                    label: &title,
                    ..Row::default()
                };
                let event = NumberField::new(
                    format!("{salt}-tolerance"),
                    NumberKind::Length(d.unit),
                    tolerance.map(Number::Length),
                )
                .read_only(ro)
                .show(ui, &d.fx, &row);
                if let Some(Number::Length(length)) = settled(event) {
                    let mut next = rule.clone();
                    next["tolerance"] = length_json(if length.to_pt() < 0.0 {
                        Length::ZERO
                    } else {
                        length
                    });
                    edit = Some(with(next));
                }
            }
            "sheet_count" => {
                let sheets = rule.get("first_n_sheets").and_then(Value::as_u64);
                let title = texts.get("field-rules-first-sheets");
                let row = Row {
                    label: &title,
                    ..Row::default()
                };
                let event = NumberField::new(
                    format!("{salt}-sheets"),
                    NumberKind::integer(1.0, 1.0e6),
                    sheets.map(|n| Number::Number(n as f64)),
                )
                .read_only(ro)
                .show(ui, &d.fx, &row);
                if let Some(Number::Number(n)) = settled(event) {
                    let mut next = rule.clone();
                    next["first_n_sheets"] = json!(n.round() as u64);
                    edit = Some(with(next));
                }
            }
            _ => {
                let text = rule
                    .get("range")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let title = texts.get("field-rules-range");
                let row = Row {
                    label: &title,
                    ..Row::default()
                };
                if let Some(TextEvent::Commit(typed)) =
                    TextField::new(format!("{salt}-range"), TextKind::Range, Some(text))
                        .read_only(ro)
                        .show(ui, &d.fx, &row)
                {
                    // The range is read against the pages of the layout's parts by the engine:
                    // here it only has to be well formed.
                    edit = Some(match spork_expr::PageRange::parse(typed.trim()) {
                        Ok(_) => {
                            let mut next = rule.clone();
                            next["range"] = json!(typed.trim());
                            with(next)
                        }
                        Err(error) => Edit::Invalid(texts.expr_error(&error)),
                    });
                }
            }
        }
        let remove = texts.fmt("field-rules-remove", &[("n", &(i + 1).to_string())]);
        let button = ui.add_enabled(!ro, egui::Button::new(remove.as_str()));
        if button.clicked() {
            let mut all = list.clone();
            all.remove(i);
            edit = Some(Edit::Set(Value::Array(all)));
        }
        ui.separator();
    }
    let add = texts.get("field-rules-add");
    ui.add_enabled_ui(!ro, |ui| {
        ui.menu_button(add, |ui| {
            for (kind, label) in RULE_KINDS.iter().zip(
                RULE_KINDS
                    .iter()
                    .map(|k| texts.get(&format!("field-rules-kind-{k}"))),
            ) {
                if ui.button(label).clicked() {
                    let mut all = list.clone();
                    all.push(rule_default(kind));
                    edit = Some(Edit::Set(Value::Array(all)));
                    ui.close();
                }
            }
        });
    });
    edit
}

/// The size of a finished page as a value to write into a rule: width and height.
fn finished_size_value(ui: &mut Ui, d: &Draw<'_>, salt: &str, size: Size<Length>) -> Option<Edit> {
    let texts = d.fx.texts;
    let title = texts.get("field-rules-size-swap");
    let w = texts.get("field-rules-size-width");
    let h = texts.get("field-rules-size-height");
    let event = SizeField::new(salt, &title, [&w, &h], [Some(size.w), Some(size.h)], d.unit)
        .read_only(d.read_only)
        .show(ui, &d.fx)?;
    let GroupEvent::Changed { values, how, .. } = event else {
        return None;
    };
    if is_drag_on_the_way(how) {
        return None;
    }
    let width = values[0].unwrap_or(size.w);
    let height = values[1].unwrap_or(size.h);
    Some(Edit::Set(json!({ "w": width, "h": height })))
}

/// The fields of a fixed finished size: width and height, with the button that swaps them. The
/// whole object is written.
pub fn finished_size(ui: &mut Ui, d: &Draw<'_>, salt: &str, size: Size<Length>) -> Option<Edit> {
    let texts = d.fx.texts;
    let title = texts.get("field-product-finished_size-swap");
    let w = texts.get("field-product-finished_size-width");
    let h = texts.get("field-product-finished_size-height");
    let event = SizeField::new(salt, &title, [&w, &h], [Some(size.w), Some(size.h)], d.unit)
        .read_only(d.read_only)
        .show(ui, &d.fx)?;
    let GroupEvent::Changed { values, how, .. } = event else {
        return None;
    };
    // A drag on a label is one edit, written when it ends: the steps on the way would be one
    // undo step each, and a cancelled drag would leave them behind.
    if matches!(
        how,
        How::Drag(DragPhase::Start | DragPhase::Move | DragPhase::Cancel)
    ) {
        return None;
    }
    let width = values[0].unwrap_or(size.w);
    let height = values[1].unwrap_or(size.h);
    Some(Edit::Set(
        json!({ "kind": "fixed", "size": { "w": width, "h": height } }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_found_by_its_id_wherever_it_lies_in_the_pool() {
        use spork_model::PageId;
        let id = |n: u128| PageId(uuid::Uuid::from_u128(n));
        let lists = Lists {
            pool: (1..=20_000).map(id).collect(),
            pool_total: 20_000,
            ..Lists::default()
        };
        assert_eq!(lists.position_of(&id(1).to_string()), Some(0));
        assert_eq!(lists.position_of(&id(20_000).to_string()), Some(19_999));
        assert_eq!(lists.position_of(&id(20_001).to_string()), None);
        assert_eq!(lists.position_of("not an id"), None);
        // Every page of a long part, as the range field looks them up on each frame.
        let found = (1..=20_000)
            .filter(|&n| lists.position_of(&id(n).to_string()) == Some(n as usize - 1))
            .count();
        assert_eq!(found, 20_000);
    }

    #[test]
    fn the_pages_of_a_part_read_as_runs() {
        assert_eq!(range_text(&[]), "");
        assert_eq!(range_text(&[1]), "1");
        assert_eq!(range_text(&[1, 2, 3, 4]), "1-4");
        assert_eq!(range_text(&[1, 2, 3, 9, 12, 13]), "1-3, 9, 12-13");
        assert_eq!(range_text(&[5, 3, 4]), "5, 3-4", "the order is kept");
    }
}
