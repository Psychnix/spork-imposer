// SPDX-License-Identifier: GPL-3.0-or-later

//! The components of the fields of a mark that the other contexts do not have
//! (`panels-domain.md` 2.3.2 to 2.3.4): templates and expressions with the variables of marks,
//! the colour, the rotation, the font, the patches of a colour bar, the parts, the symbology, a
//! file, the profile of a cutting system, whole numbers below zero, the repetition the anchor
//! allows and the anchor on a slot.

use egui::Ui;
use serde_json::{Value, json};
use spork_geom::{Anchor9, Length, Size};
use spork_model::marks::MarkColor;

use super::fields::{Kind, REPEATS};
use super::mark;
use super::rows::{Draw, Edit, One, length_json, settled};
use crate::inspector::fields::{
    Anchor9Field, Choice, ColorEvent, ColorField, Level, Message, NumberField, NumberKind, Row,
    Segment, Segmented, Select, SizeField, Switch, TextEvent, TextField, TextKind, Value as Number,
};
use crate::inspector::fields::{GroupEvent, How};

/// The fonts a mark can use: those the program brings (the output embeds only these). The first
/// stands in for a font that is not there.
pub const FONTS: &[&str] = &[
    "Inter",
    "Inter SemiBold",
    "JetBrains Mono",
    "Noto Sans Arabic",
    "Noto Sans Hebrew",
];

/// The symbologies of a barcode, `other` with the number of Zint.
const SYMBOLOGIES: &[&str] = &[
    "code128",
    "ean13",
    "ean8",
    "upc_a",
    "code39",
    "itf14",
    "data_matrix",
    "qr",
    "pdf417",
    "aztec",
    "other",
];

/// Draws a field of a kind of this module; `None` when the kind is not one of them.
pub fn draw(
    ui: &mut Ui,
    d: &Draw<'_>,
    one: &One<'_>,
    label: &str,
    spec: &Row<'_>,
) -> Option<Option<Edit>> {
    Some(match one.field.kind {
        Kind::Template { optional } => template(ui, d, one, spec, optional),
        Kind::Expression => expression(ui, d, one, spec),
        Kind::MarkColor => color(ui, d, one, spec),
        Kind::Rotation { optional } => rotation(ui, d, one, spec, optional),
        Kind::Font => font(ui, d, one, spec),
        Kind::Patches => patches(ui, d, one, spec),
        Kind::TintSteps => tint_steps(ui, d, one, spec),
        Kind::Parts => parts(ui, d, one, label),
        Kind::Symbology => symbology(ui, d, one, spec),
        Kind::File { pdf } => file(ui, d, one, spec, pdf),
        Kind::Profile => profile(ui, d, one, spec),
        Kind::Signed { optional } => signed(ui, d, one, spec, optional),
        Kind::Repeat => repeat(ui, d, one, spec),
        Kind::SlotAt => slot_at(ui, d, one, spec),
        Kind::OptionalSize(default) => optional_size(ui, d, one, spec, label, default),
        _ => return None,
    })
}

/// The kind of anchor of the mark.
fn anchor_of(one: &One<'_>) -> String {
    one.object
        .pointer("/anchor/kind")
        .and_then(Value::as_str)
        .unwrap_or("sheet")
        .to_owned()
}

/// The variables a template or an expression of this mark can use, and those greyed out: the
/// variables of a slot only work for a mark anchored on slots (2.3.4).
fn variable_lists<'v>(d: &'v Draw<'_>, one: &One<'_>) -> (Vec<&'v str>, Vec<&'v str>) {
    let on_slot = anchor_of(one) == "slot";
    let mut usable = Vec::new();
    let mut greyed = Vec::new();
    for (name, slot_only) in &d.lists.variables {
        if *slot_only && !on_slot {
            greyed.push(name.as_str());
        } else {
            usable.push(name.as_str());
        }
    }
    (usable, greyed)
}

fn template(
    ui: &mut Ui,
    d: &Draw<'_>,
    one: &One<'_>,
    spec: &Row<'_>,
    optional: bool,
) -> Option<Edit> {
    let text = one.value.as_str().unwrap_or_default();
    let shown = (!one.mixed).then_some(text);
    let (usable, greyed) = variable_lists(d, one);
    let reason = d.fx.texts.get("inspector-mark-slot-only");
    let words = mark::words(true);
    let TextEvent::Commit(typed) = TextField::new(one.salt, TextKind::Template, shown)
        .read_only(d.read_only)
        .variables(&usable)
        .unavailable(&greyed, &reason)
        .words(&words)
        .show(ui, &d.fx, spec)?;
    Some(Edit::Set(if typed.is_empty() && optional {
        Value::Null
    } else {
        Value::String(typed)
    }))
}

fn expression(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>, spec: &Row<'_>) -> Option<Edit> {
    let text = one.value.as_str().unwrap_or_default();
    let shown = (!one.mixed).then_some(text);
    let (usable, greyed) = variable_lists(d, one);
    let reason = d.fx.texts.get("inspector-mark-slot-only");
    let words = mark::words(false);
    // The shift is a length: the hint shows one that grows with each signature.
    let hint = one
        .field
        .pointer
        .starts_with("/shift/")
        .then(|| d.fx.texts.get("inspector-mark-shift-hint"));
    let mut field = TextField::new(one.salt, TextKind::Expression, shown)
        .read_only(d.read_only)
        .variables(&usable)
        .unavailable(&greyed, &reason)
        .words(&words);
    if let Some(hint) = &hint {
        field = field.hint(hint);
    }
    let TextEvent::Commit(typed) = field.show(ui, &d.fx, spec)?;
    Some(Edit::Set(stored_expression(&typed, d.fx.style)))
}

/// The value an accepted expression is stored as: in the syntax the job reads (decimal point),
/// whatever separator it was typed with; empty is `null`.
fn stored_expression(typed: &str, style: spork_geom::DecimalStyle) -> Value {
    if typed.is_empty() {
        return Value::Null;
    }
    match spork_expr::Expression::parse_with(typed, style) {
        Ok(expression) => Value::String(expression.source().to_owned()),
        Err(_) => Value::String(typed.to_owned()),
    }
}

fn color(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>, spec: &Row<'_>) -> Option<Edit> {
    let now: Option<MarkColor> = (!one.mixed)
        .then(|| serde_json::from_value(one.value.clone()).ok())
        .flatten();
    let ColorEvent { color, how } = ColorField::new(one.salt, now.as_ref(), &[])
        .read_only(d.read_only)
        .show(ui, &d.fx, spec)?;
    if matches!(how, How::Drag(crate::inspector::fields::DragPhase::Move)) {
        return None;
    }
    // "Per separation" is for the colour control strip only, and it goes to every selected mark.
    if matches!(color, MarkColor::PerSeparation) && !all_bars(one.objects) {
        return Some(Edit::Invalid(
            d.fx.texts.get("inspector-mark-per-separation-bar-only"),
        ));
    }
    Some(Edit::Set(serde_json::to_value(color).ok()?))
}

fn rotation(
    ui: &mut Ui,
    d: &Draw<'_>,
    one: &One<'_>,
    spec: &Row<'_>,
    optional: bool,
) -> Option<Edit> {
    let texts = d.fx.texts;
    let mut angle_spec = spec.clone();
    let angle_label;
    if optional {
        // The switch "differs on the back", then the angle of the back.
        let on = (!one.mixed).then(|| !one.value.is_null());
        if let Some(now) = Switch::new(format!("{}-on", one.salt), on)
            .read_only(d.read_only)
            .show(ui, &d.fx, spec)
        {
            // Each mark starts its back from its own front.
            return Some(Edit::Each(back_rotations(one.objects, now)));
        }
        if one.value.is_null() || one.mixed {
            return None;
        }
        angle_label = texts.get("field-mark-rotation_back-angle");
        angle_spec = Row {
            label: &angle_label,
            ..Row::default()
        };
    }
    let degrees = one.value.as_f64();
    // A quarter turn is one of the four segments; anything else is "free".
    let quarter = degrees.and_then(|deg| {
        let turn = deg.rem_euclid(360.0);
        [0.0, 90.0, 180.0, 270.0]
            .iter()
            .position(|q: &f64| (turn - q).abs() < 1e-9)
    });
    let free = texts.get("field-mark-rotation-free");
    let labels = ["0°", "90°", "180°", "270°", free.as_str()];
    let segments: Vec<Segment<'_>> = labels
        .iter()
        .map(|label| Segment { label, icon: None })
        .collect();
    let selected = if one.mixed {
        None
    } else {
        Some(quarter.unwrap_or(4))
    };
    if let Some(picked) = Segmented::new(format!("{}-q", one.salt), &segments, selected)
        .read_only(d.read_only)
        .show(ui, &d.fx, &angle_spec)
        && Some(picked) != selected
    {
        let deg = [0.0, 90.0, 180.0, 270.0, 45.0][picked];
        return Some(Edit::Set(json!(deg)));
    }
    if selected == Some(4) {
        let label = texts.get("field-mark-rotation-degrees");
        let row = Row {
            label: &label,
            ..Row::default()
        };
        let kind = NumberKind::Number {
            decimals: 1,
            range: None,
        };
        let shown = degrees.map(Number::Number);
        let event = NumberField::new(format!("{}-deg", one.salt), kind, shown)
            .read_only(d.read_only)
            .show(ui, &d.fx, &row);
        if let Some(Number::Number(n)) = settled(event) {
            return Some(Edit::Set(json!(n)));
        }
    }
    None
}

fn font(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>, spec: &Row<'_>) -> Option<Edit> {
    let now = one.value.as_str().unwrap_or_default();
    let missing = !now.is_empty() && !FONTS.contains(&now);
    let mut names: Vec<&str> = FONTS.to_vec();
    if missing {
        names.push(now);
    }
    let choices: Vec<Choice<'_>> = names.iter().map(|n| Choice::new(n)).collect();
    let selected = (!one.mixed)
        .then(|| names.iter().position(|n| *n == now))
        .flatten();
    // A font the program does not have is drawn with the first of its own.
    let hint = missing.then(|| Message {
        level: Level::Warning,
        text: d.fx.texts.fmt(
            "inspector-mark-font-missing",
            &[("font", now), ("stand_in", FONTS[0])],
        ),
    });
    let mut row = spec.clone();
    if spec.message.is_none() {
        row.message = hint.as_ref();
    }
    let picked = Select::new(one.salt, &choices, selected)
        .read_only(d.read_only)
        .show(ui, &d.fx, &row)?;
    (Some(picked) != selected).then(|| Edit::Set(json!(names[picked])))
}

fn patches(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>, spec: &Row<'_>) -> Option<Edit> {
    let texts = d.fx.texts;
    let analysis = texts.get("field-mark-kind-patches-from_analysis");
    let list = texts.get("field-mark-kind-patches-list");
    let segments = [
        Segment {
            label: &analysis,
            icon: None,
        },
        Segment {
            label: &list,
            icon: None,
        },
    ];
    let is_list = one.value.get("kind").and_then(Value::as_str) == Some("list");
    let selected = (!one.mixed).then_some(usize::from(is_list));
    if let Some(picked) = Segmented::new(one.salt, &segments, selected)
        .read_only(d.read_only)
        .show(ui, &d.fx, spec)
        && Some(picked) != selected
    {
        return Some(Edit::Set(if picked == 1 {
            json!({ "kind": "list", "colors": [
                { "kind": "process", "c": 1.0, "m": 0.0, "y": 0.0, "k": 0.0 },
                { "kind": "process", "c": 0.0, "m": 1.0, "y": 0.0, "k": 0.0 },
                { "kind": "process", "c": 0.0, "m": 0.0, "y": 1.0, "k": 0.0 },
                { "kind": "process", "c": 0.0, "m": 0.0, "y": 0.0, "k": 1.0 },
            ] })
        } else {
            json!({ "kind": "from_analysis" })
        }));
    }
    if !is_list || one.mixed {
        return None;
    }
    // Each colour of the list in a row of its own; a change writes the whole list.
    let colors: Vec<MarkColor> = one
        .value
        .get("colors")
        .and_then(|c| serde_json::from_value(c.clone()).ok())
        .unwrap_or_default();
    let mut out = None;
    let mut next = colors.clone();
    let mut remove = None;
    for (at, color) in colors.iter().enumerate() {
        let name = texts.fmt(
            "field-mark-kind-patches-color",
            &[("n", &(at + 1).to_string())],
        );
        let row = Row {
            label: &name,
            ..Row::default()
        };
        if let Some(event) = ColorField::new(format!("{}-{at}", one.salt), Some(color), &[])
            .read_only(d.read_only)
            .show(ui, &d.fx, &row)
            && !matches!(event.color, MarkColor::PerSeparation)
            && !matches!(
                event.how,
                How::Drag(crate::inspector::fields::DragPhase::Move)
            )
        {
            next[at] = event.color;
            out = Some(());
        }
        if !d.read_only
            && colors.len() > 1
            && ui
                .small_button(texts.get("field-mark-kind-patches-remove"))
                .clicked()
        {
            remove = Some(at);
        }
    }
    if let Some(at) = remove {
        next.remove(at);
        out = Some(());
    }
    if !d.read_only
        && ui
            .small_button(texts.get("field-mark-kind-patches-add"))
            .clicked()
    {
        next.push(MarkColor::Process {
            c: 0.0,
            m: 0.0,
            y: 0.0,
            k: 1.0,
        });
        out = Some(());
    }
    out?;
    Some(Edit::Set(json!({ "kind": "list", "colors": next })))
}

/// `25; 50; 75` from a list of percentages.
#[must_use]
pub fn steps_text(value: &Value) -> String {
    value
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(Value::as_f64)
                .map(|n| {
                    if n.fract() == 0.0 {
                        format!("{n:.0}")
                    } else {
                        n.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join("; ")
        })
        .unwrap_or_default()
}

/// The percentages typed as `25; 50; 75` (a comma also works as the decimal sign); `None` when
/// one is not a number from 0 to 100.
#[must_use]
pub fn parse_steps(text: &str) -> Option<Vec<f64>> {
    text.split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| {
            part.trim_end_matches('%')
                .trim()
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|n| (0.0..=100.0).contains(n))
        })
        .collect()
}

fn tint_steps(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>, spec: &Row<'_>) -> Option<Edit> {
    let text = steps_text(one.value);
    let shown = (!one.mixed).then_some(text.as_str());
    let TextEvent::Commit(typed) = TextField::new(one.salt, TextKind::Plain, shown)
        .read_only(d.read_only)
        .hint("25; 50; 75")
        .show(ui, &d.fx, spec)?;
    Some(match parse_steps(&typed) {
        Some(steps) => Edit::Set(json!(steps)),
        None => Edit::Invalid(d.fx.texts.get("inspector-mark-tint-steps-invalid")),
    })
}

fn parts(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>, label: &str) -> Option<Edit> {
    let texts = d.fx.texts;
    let chosen: Vec<String> = one
        .value
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    ui.label(label);
    if chosen.is_empty() {
        ui.weak(texts.get("field-mark-visibility-parts-all"));
    }
    let mut changed = None;
    for (id, name) in &d.lists.parts {
        let on = chosen.contains(id);
        let row = Row {
            label: name,
            ..Row::default()
        };
        if let Some(now) = Switch::new(format!("{}-{id}", one.salt), (!one.mixed).then_some(on))
            .read_only(d.read_only)
            .show(ui, &d.fx, &row)
            && switched(now, on, one.mixed)
        {
            changed = Some((id.clone(), now));
        }
    }
    let (id, now) = changed?;
    let order: Vec<&str> = d
        .lists
        .parts
        .iter()
        .map(|(part, _)| part.as_str())
        .collect();
    // Each mark keeps its own other parts.
    Some(Edit::Each(
        one.objects
            .iter()
            .map(|object| {
                let own = object.pointer(one.field.pointer).unwrap_or(&Value::Null);
                toggled_parts(own, &order, &id, now)
            })
            .collect(),
    ))
}

/// The back rotation of each of `objects` when "differs on the back" is switched `on`: each
/// starts from its own front rotation; switched off, none has one.
fn back_rotations(objects: &[&Value], on: bool) -> Vec<Value> {
    objects
        .iter()
        .map(|object| {
            if on {
                object.get("rotation").cloned().unwrap_or(json!(0))
            } else {
                Value::Null
            }
        })
        .collect()
}

/// The part list `own` with `id` switched `on`, in the order of the parts of the job.
fn toggled_parts(own: &Value, order: &[&str], id: &str, on: bool) -> Value {
    let has = |part: &str| {
        own.as_array()
            .is_some_and(|list| list.iter().any(|v| v.as_str() == Some(part)))
    };
    let next: Vec<&str> = order
        .iter()
        .copied()
        .filter(|&part| if part == id { on } else { has(part) })
        .collect();
    json!(next)
}

fn symbology(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>, spec: &Row<'_>) -> Option<Edit> {
    let texts = d.fx.texts;
    let labels: Vec<String> = SYMBOLOGIES
        .iter()
        .map(|id| texts.get(&format!("field-mark-kind-symbology-{id}")))
        .collect();
    let choices: Vec<Choice<'_>> = labels.iter().map(|l| Choice::new(l)).collect();
    let now = one.value.get("kind").and_then(Value::as_str);
    let selected = (!one.mixed)
        .then(|| SYMBOLOGIES.iter().position(|id| Some(*id) == now))
        .flatten();
    if let Some(picked) = Select::new(one.salt, &choices, selected)
        .read_only(d.read_only)
        .show(ui, &d.fx, spec)
        && Some(picked) != selected
    {
        let id = SYMBOLOGIES[picked];
        return Some(Edit::Set(if id == "other" {
            json!({ "kind": "other", "zint": 20 })
        } else {
            json!({ "kind": id })
        }));
    }
    if now != Some("other") || one.mixed {
        return None;
    }
    let label = texts.get("field-mark-kind-symbology-zint");
    let row = Row {
        label: &label,
        ..Row::default()
    };
    let shown = one
        .value
        .get("zint")
        .and_then(Value::as_i64)
        .map(|n| Number::Number(n as f64));
    let event = NumberField::new(
        format!("{}-zint", one.salt),
        NumberKind::integer(1.0, 999.0),
        shown,
    )
    .read_only(d.read_only)
    .show(ui, &d.fx, &row);
    let Number::Number(n) = settled(event)? else {
        return None;
    };
    Some(Edit::Set(
        json!({ "kind": "other", "zint": n.round() as i64 }),
    ))
}

/// The path as the field shows it: relative to the folder of the job file when it lies inside
/// it.
#[must_use]
pub fn shown_path(path: &str, job_dir: Option<&str>) -> String {
    let Some(dir) = job_dir else {
        return path.to_owned();
    };
    std::path::Path::new(path)
        .strip_prefix(dir)
        .map_or_else(|_| path.to_owned(), |rest| rest.display().to_string())
}

fn file(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>, spec: &Row<'_>, pdf: bool) -> Option<Edit> {
    let path = one.value.as_str().unwrap_or_default();
    let text = shown_path(path, d.lists.job_dir.as_deref());
    let shown = (!one.mixed).then_some(text.as_str());
    let _ = TextField::new(one.salt, TextKind::Plain, shown)
        .read_only(true)
        .show(ui, &d.fx, spec);
    (!d.read_only
        && ui
            .button(d.fx.texts.get("inspector-mark-choose-file"))
            .clicked())
    .then_some(Edit::PickFile { pdf })
}

fn profile(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>, spec: &Row<'_>) -> Option<Edit> {
    let items = &d.lists.profiles;
    let choices: Vec<Choice<'_>> = items.iter().map(|item| Choice::new(&item.name)).collect();
    let now = one.value.as_str();
    let selected = (!one.mixed)
        .then(|| items.iter().position(|item| Some(item.id.as_str()) == now))
        .flatten();
    let picked = Select::new(one.salt, &choices, selected)
        .read_only(d.read_only)
        .show(ui, &d.fx, spec)?;
    (Some(picked) != selected).then(|| Edit::Set(json!(items[picked].id)))
}

fn signed(
    ui: &mut Ui,
    d: &Draw<'_>,
    one: &One<'_>,
    spec: &Row<'_>,
    optional: bool,
) -> Option<Edit> {
    let text = one
        .value
        .as_i64()
        .map(|n| n.to_string())
        .unwrap_or_default();
    let shown = (!one.mixed).then_some(text.as_str());
    let TextEvent::Commit(typed) = TextField::new(one.salt, TextKind::Plain, shown)
        .read_only(d.read_only)
        .show(ui, &d.fx, spec)?;
    let typed = typed.trim();
    if typed.is_empty() {
        return optional.then_some(Edit::Set(Value::Null));
    }
    Some(match typed.parse::<i64>() {
        // A step of 0 would print the same number on every piece.
        Ok(0) if one.field.pointer == "/kind/step" => {
            Edit::Invalid(d.fx.texts.get("field-error-out-of-range"))
        }
        Ok(n) => Edit::Set(json!(n)),
        Err(_) => Edit::Invalid(d.fx.texts.get("field-error-number-expected")),
    })
}

fn repeat(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>, spec: &Row<'_>) -> Option<Edit> {
    let texts = d.fx.texts;
    // The choice is written to every selected mark: only rules every anchor allows.
    let allowed = common_repeats(one.objects);
    let options: Vec<_> = REPEATS.iter().filter(|o| allowed.contains(&o.id)).collect();
    if options.is_empty() {
        let none = texts.get("field-mark-repeat-none-common");
        let choices = [Choice::new(&none)];
        Select::new(one.salt, &choices, None)
            .read_only(true)
            .show(ui, &d.fx, spec);
        return None;
    }
    let labels: Vec<String> = options
        .iter()
        .map(|o| texts.get(&format!("field-mark-repeat-{}", o.id)))
        .collect();
    let choices: Vec<Choice<'_>> = labels.iter().map(|l| Choice::new(l)).collect();
    let now = one.value.get("kind").and_then(Value::as_str);
    let selected = (!one.mixed)
        .then(|| options.iter().position(|o| Some(o.id) == now))
        .flatten();
    let picked = Select::new(one.salt, &choices, selected)
        .read_only(d.read_only)
        .show(ui, &d.fx, spec)?;
    (Some(picked) != selected).then(|| Edit::Set(options[picked].value()))
}

/// Whether every one of `objects` is a colour control strip.
fn all_bars(objects: &[&Value]) -> bool {
    objects
        .iter()
        .all(|object| object.pointer("/kind/kind").and_then(Value::as_str) == Some("color_bar"))
}

/// The rules of repetition the anchors of all `objects` allow, in the order of the first.
fn common_repeats(objects: &[&Value]) -> Vec<&'static str> {
    let anchor = |object: &Value| {
        object
            .pointer("/anchor/kind")
            .and_then(Value::as_str)
            .unwrap_or("sheet")
            .to_owned()
    };
    let Some((first, rest)) = objects.split_first() else {
        return Vec::new();
    };
    let mut rules = mark::allowed_repeats(&anchor(first)).to_vec();
    for object in rest {
        let allowed = mark::allowed_repeats(&anchor(object));
        rules.retain(|rule| allowed.contains(rule));
    }
    rules
}

/// Whether a click on a switch is an edit. With several marks of different values the
/// switch shows no state and is compared with none of them: every click writes.
fn switched(now: bool, was: bool, mixed: bool) -> bool {
    mixed || now != was
}

/// The point a slot mark takes when it leaves "every corner": the middle of the bottom edge.
fn leaving_corners() -> Value {
    json!({ "kind": "point", "anchor": Anchor9::Bottom })
}

fn slot_at(ui: &mut Ui, d: &Draw<'_>, one: &One<'_>, spec: &Row<'_>) -> Option<Edit> {
    let texts = d.fx.texts;
    let corners = one.value.get("kind").and_then(Value::as_str) == Some("corner_each");
    if let Some(now) = Switch::new(
        format!("{}-each", one.salt),
        (!one.mixed).then_some(corners),
    )
    .read_only(d.read_only)
    .show(ui, &d.fx, spec)
        && switched(now, corners, one.mixed)
    {
        return Some(Edit::Set(if now {
            json!({ "kind": "corner_each" })
        } else {
            leaving_corners()
        }));
    }
    if corners || one.mixed {
        return None;
    }
    let label = texts.get("field-mark-anchor-anchor");
    let row = Row {
        label: &label,
        ..Row::default()
    };
    let current: Option<Anchor9> = one
        .value
        .get("anchor")
        .and_then(|a| serde_json::from_value(a.clone()).ok());
    let picked = Anchor9Field::new(format!("{}-point", one.salt), current)
        .read_only(d.read_only)
        .show(ui, &d.fx, &row)?;
    Some(Edit::Set(json!({ "kind": "point", "anchor": picked })))
}

fn optional_size(
    ui: &mut Ui,
    d: &Draw<'_>,
    one: &One<'_>,
    spec: &Row<'_>,
    label: &str,
    default: &str,
) -> Option<Edit> {
    let texts = d.fx.texts;
    let on = (!one.mixed).then(|| !one.value.is_null());
    if let Some(now) = Switch::new(format!("{}-on", one.salt), on)
        .read_only(d.read_only)
        .show(ui, &d.fx, spec)
    {
        return Some(Edit::Set(if now {
            serde_json::from_str(default).unwrap_or(Value::Null)
        } else {
            Value::Null
        }));
    }
    if one.value.is_null() || one.mixed {
        return None;
    }
    let now: Option<Size<Length>> = serde_json::from_value(one.value.clone()).ok();
    let w = texts.get("field-size-width");
    let h = texts.get("field-size-height");
    let event = SizeField::new(
        format!("{}-size", one.salt),
        label,
        [&w, &h],
        [now.map(|s| s.w), now.map(|s| s.h)],
        d.unit,
    )
    .read_only(d.read_only)
    .show(ui, &d.fx)?;
    let GroupEvent::Changed { values, how, .. } = event else {
        return None;
    };
    if matches!(how, How::Drag(crate::inspector::fields::DragPhase::Move)) {
        return None;
    }
    let mut size = one.value.clone();
    for (name, value) in ["w", "h"].into_iter().zip(values) {
        if let Some(length) = value {
            size[name] = length_json(length);
        }
    }
    Some(Edit::Set(size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_switched_over_several_marks_keeps_the_other_parts_of_each() {
        let order = ["p1", "p2", "p3"];
        assert_eq!(
            toggled_parts(&json!(["p1"]), &order, "p3", true),
            json!(["p1", "p3"])
        );
        assert_eq!(
            toggled_parts(&json!(["p3", "p2"]), &order, "p3", true),
            json!(["p2", "p3"])
        );
        assert_eq!(
            toggled_parts(&json!(["p2", "p3"]), &order, "p2", false),
            json!(["p3"])
        );
        assert_eq!(
            toggled_parts(&Value::Null, &order, "p1", true),
            json!(["p1"])
        );
    }

    #[test]
    fn the_back_of_each_mark_starts_from_its_own_front() {
        let a = json!({ "rotation": 90.0 });
        let b = json!({ "rotation": 180.0 });
        let c = json!({});
        assert_eq!(
            back_rotations(&[&a, &b, &c], true),
            vec![json!(90.0), json!(180.0), json!(0)]
        );
        assert_eq!(
            back_rotations(&[&a, &b], false),
            vec![Value::Null, Value::Null]
        );
    }

    #[test]
    fn a_switch_over_marks_of_different_values_writes_every_click() {
        // The first mark already has the value the click asks for; the others do not.
        assert!(switched(true, true, true));
        assert!(switched(false, false, true));
        assert!(!switched(true, true, false));
        assert!(switched(true, false, false));
    }

    #[test]
    fn an_expression_typed_with_a_decimal_comma_is_stored_with_a_point() {
        let stored = stored_expression("3,5mm * signature.index", spork_geom::DecimalStyle::Comma);
        assert_eq!(stored, json!("3.5mm * signature.index"));
        assert!(spork_expr::Expression::parse(stored.as_str().expect("text")).is_ok());
        assert_eq!(
            stored_expression("sheet.index > 1", spork_geom::DecimalStyle::Comma),
            json!("sheet.index > 1")
        );
        assert_eq!(
            stored_expression("", spork_geom::DecimalStyle::Comma),
            Value::Null
        );
    }

    #[test]
    fn leaving_every_corner_writes_a_point_the_model_reads() {
        let at = leaving_corners();
        assert_eq!(at, json!({ "kind": "point", "anchor": "bottom" }));
        let anchor = json!({ "kind": "slot", "at": at, "offset": { "x": "0mm", "y": "0mm" } });
        assert!(serde_json::from_value::<spork_model::marks::MarkAnchor>(anchor).is_ok());
    }

    #[test]
    fn per_separation_needs_every_selected_mark_to_be_a_colour_bar() {
        let bar = json!({ "kind": { "kind": "color_bar" } });
        let text = json!({ "kind": { "kind": "text" } });
        assert!(all_bars(&[&bar, &bar]));
        assert!(!all_bars(&[&bar, &text]));
    }

    #[test]
    fn several_marks_offer_only_the_rules_all_their_anchors_allow() {
        let slot = json!({ "anchor": { "kind": "slot" } });
        let sheet = json!({ "anchor": { "kind": "sheet" } });
        let area = json!({ "anchor": { "kind": "printable_area" } });
        assert_eq!(common_repeats(&[&slot]), vec!["per_slot"]);
        assert!(common_repeats(&[&slot, &sheet]).is_empty());
        assert_eq!(
            common_repeats(&[&sheet, &area]),
            vec!["per_sheet", "per_side", "along_edge"]
        );
    }

    #[test]
    fn tint_steps_read_and_write_as_a_list() {
        assert_eq!(parse_steps("25; 50; 75"), Some(vec![25.0, 50.0, 75.0]));
        assert_eq!(parse_steps("12,5 %; 40"), Some(vec![12.5, 40.0]));
        assert_eq!(parse_steps(""), Some(vec![]));
        assert_eq!(parse_steps("25; x"), None);
        assert_eq!(parse_steps("150"), None);
        assert_eq!(steps_text(&json!([25.0, 50.0, 12.5])), "25; 50; 12.5");
    }

    #[test]
    fn a_path_in_the_folder_of_the_job_shows_relative() {
        assert_eq!(shown_path("/jobs/a/logo.png", Some("/jobs/a")), "logo.png");
        assert_eq!(
            shown_path("/other/logo.png", Some("/jobs/a")),
            "/other/logo.png"
        );
        assert_eq!(shown_path("/other/logo.png", None), "/other/logo.png");
    }
}
