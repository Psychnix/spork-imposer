// SPDX-License-Identifier: GPL-3.0-or-later

//! What the Verlauf panel shows, without the drawing (`panels-core.md` 9): the entries of the
//! history and the values of the last step.
//!
//! The values come from the commands of the newest step. A `set_property` of a known pointer
//! becomes a field, as do the parts of `move_pages` and `set_slot_override`; every other command
//! is shown as its text only. Changing a field gives the commands of the step again, with only
//! that value changed, for `replace_last`.

use serde_json::{Value as Json, json};
use spork_geom::{Length, Point, Rotation};
use spork_model::PropertyPath;
use spork_session::{Command, HistoryItem, Label};

use crate::design::icons::Icon;

/// Where an entry stands relative to the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// A step before the cursor.
    Done,
    /// The step at the cursor: the state of the job.
    Current,
    /// A step after the cursor (undone, can be redone).
    Undone,
}

/// A line of the list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry<'a> {
    /// The position the job is at after the step: 0 for the opened job.
    pub position: usize,
    /// What the step did; `None` for the opened job.
    pub label: Option<&'a Label>,
    /// Where it stands relative to the cursor.
    pub state: State,
}

/// The lines of the list: the opened job first, then a line for every step.
#[must_use]
pub fn entries(items: &[HistoryItem], cursor: usize) -> Vec<Entry<'_>> {
    let state = |position: usize| match position.cmp(&cursor) {
        std::cmp::Ordering::Less => State::Done,
        std::cmp::Ordering::Equal => State::Current,
        std::cmp::Ordering::Greater => State::Undone,
    };
    std::iter::once(Entry {
        position: 0,
        label: None,
        state: state(0),
    })
    .chain(items.iter().enumerate().map(|(i, item)| Entry {
        position: i + 1,
        label: Some(&item.label),
        state: state(i + 1),
    }))
    .collect()
}

/// The symbol of a step, by the kind of its text.
#[must_use]
pub fn icon(label: Option<&Label>) -> Icon {
    let Some(label) = label else {
        return Icon::Dot;
    };
    let key = label.key.strip_prefix("history-").unwrap_or(&label.key);
    match key {
        k if k.contains("mark") => Icon::Mark,
        k if k.contains("guide") => Icon::Guide,
        k if k.contains("swap") => Icon::Swap,
        k if k.contains("assign") => Icon::Assign,
        k if k.starts_with("add") || k.starts_with("duplicate") => Icon::Plus,
        k if k.starts_with("remove") || k.starts_with("clear") => Icon::Close,
        k if k.contains("move") || k.contains("transform") || k.contains("slot") => Icon::Transform,
        k if k.starts_with("set") || k.contains("gutter") || k.contains("grid") => Icon::Pencil,
        _ => Icon::Dot,
    }
}

/// What a field holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// A length.
    Length(Length),
    /// A text.
    Text(String),
    /// A number: a percentage, an angle in degrees or a position counted from 1.
    Number(f64),
    /// A switch.
    Switch(bool),
}

/// What a field edits, for the component that draws it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A length in the unit of the settings.
    Length,
    /// A line of text.
    Text,
    /// A percentage from 1 % to 1000 %.
    Percent,
    /// An angle in degrees.
    Angle,
    /// A position, counted from 1.
    Position,
    /// A switch.
    Switch,
}

/// Where the value of a field is written.
#[derive(Clone, Debug, PartialEq)]
enum Place {
    /// `set_property` commands: all of `writes` get the value, the commands in `drops` repeat an
    /// earlier setting of the same property and go.
    Property {
        writes: Vec<usize>,
        drops: Vec<usize>,
    },
    /// The target of `move_pages`.
    MoveTo(usize),
    /// A part of `set_slot_override`.
    Override(usize, Part),
}

/// The parts of a manual slot change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    X,
    Y,
    Rotation,
    Hidden,
}

/// A value of the last step that can be changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// Fluent id of the label.
    pub label: &'static str,
    /// What it edits.
    pub kind: Kind,
    /// The value; `None` where there is none to show (no replacement rotation).
    pub value: Option<Value>,
    /// What tells the fields of a step apart (the index of the first command it writes).
    pub key: usize,
    place: Place,
}

/// A line of the values of the last step.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A value to change.
    Field(Field),
    /// A command without a field: its text.
    Info(Label),
}

/// The pointers that become a length field.
const LENGTHS: &[(&str, &str)] = &[
    ("/generator/cell/trim_head", "panel-history-field-trim-head"),
    ("/generator/cell/trim_foot", "panel-history-field-trim-foot"),
    ("/generator/cell/trim_face", "panel-history-field-trim-face"),
    ("/generator/cell/spine", "panel-history-field-spine"),
    ("/generator/cell/milling", "panel-history-field-milling"),
    ("/generator/cell/lip", "panel-history-field-lip"),
    (
        "/generator/cell/cut_gutter_h",
        "panel-history-field-cut-gutter-h",
    ),
    (
        "/generator/cell/cut_gutter_v",
        "panel-history-field-cut-gutter-v",
    ),
    ("/sheet/gripper", "panel-history-field-gripper"),
];

/// The pointers that become a text field.
const TEXTS: &[(&str, &str)] = &[
    ("/name", "panel-history-field-name"),
    ("/meta/name", "panel-history-field-job-name"),
];

/// The scale of a page.
const SCALE: &str = "/adjust/scale";

/// The pointers are the same or one lies inside the other.
fn related(a: &str, b: &str) -> bool {
    let inside = |outer: &str, inner: &str| {
        inner == outer
            || inner
                .strip_prefix(outer)
                .is_some_and(|rest| rest.starts_with('/'))
    };
    inside(a, b) || inside(b, a)
}

/// The field a `set_property` becomes, when its pointer is a known one and the value fits.
fn property_field(pointer: &str, value: &Json) -> Option<(&'static str, Kind, Value)> {
    if let Some((_, label)) = LENGTHS.iter().find(|(p, _)| *p == pointer) {
        let length: Length = serde_json::from_value(value.clone()).ok()?;
        return Some((label, Kind::Length, Value::Length(length)));
    }
    if let Some((_, label)) = TEXTS.iter().find(|(p, _)| *p == pointer) {
        return Some((label, Kind::Text, Value::Text(value.as_str()?.to_owned())));
    }
    if pointer == SCALE {
        let object = value.as_object()?;
        if object.get("kind")?.as_str()? != "percent" {
            return None;
        }
        let (x, y) = (object.get("x")?.as_f64()?, object.get("y")?.as_f64()?);
        // Different factors in the two directions have no single field.
        return ((x - y).abs() < f64::EPSILON).then_some((
            "panel-history-field-scale",
            Kind::Percent,
            Value::Number(x),
        ));
    }
    None
}

/// The lines of the values of a step: a field for what can be changed, the text of the command
/// for the rest.
#[must_use]
pub fn items(commands: &[Command]) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    // A property set again later in the same step is one field, shown with the last value.
    let mut dropped: Vec<usize> = Vec::new();
    for (i, command) in commands.iter().enumerate() {
        if dropped.contains(&i) {
            continue;
        }
        match command {
            Command::SetProperty { path, value } => {
                let Some((label, kind, value)) = property_field(&path.pointer, value) else {
                    out.push(Item::Info(command.label()));
                    continue;
                };
                // The last setting of this property in the step, and the ones before it.
                let same = |c: &Command| {
                    matches!(c, Command::SetProperty { path: p, .. }
                        if p.target == path.target && p.pointer == path.pointer)
                };
                let mut last = i;
                let mut repeats: Vec<usize> = Vec::new();
                for (j, other) in commands.iter().enumerate().skip(i + 1) {
                    if same(other) && collapsible(commands, last, j, path) {
                        repeats.push(last);
                        last = j;
                    }
                }
                if last != i {
                    // The field is one for all of them: the last setting is the one it writes,
                    // and the settings in between are taken in as well, so that none of them
                    // gives a field of its own.
                    dropped.push(last);
                    dropped.extend(repeats.iter().copied().filter(|&r| r != i));
                }
                let value = match commands.get(last) {
                    Some(Command::SetProperty { value, .. }) => {
                        property_field(&path.pointer, value).map(|(_, _, v)| v)
                    }
                    _ => None,
                }
                .unwrap_or(value);
                let mut writes = vec![last];
                // The same value of the same property on other targets is one field.
                for (j, other) in commands.iter().enumerate().skip(last + 1) {
                    if let Command::SetProperty { path: p, value: v } = other
                        && p.pointer == path.pointer
                        && p.target != path.target
                        && property_field(&p.pointer, v).is_some_and(|(_, _, v)| v == value)
                        && !dropped.contains(&j)
                    {
                        writes.push(j);
                        dropped.push(j);
                    }
                }
                out.push(Item::Field(Field {
                    label,
                    kind,
                    value: Some(value),
                    key: i,
                    place: Place::Property {
                        writes,
                        drops: repeats,
                    },
                }));
            }
            Command::MovePages { to, .. } => out.push(Item::Field(Field {
                label: "panel-history-field-to",
                kind: Kind::Position,
                value: Some(Value::Number(f64::from(*to) + 1.0)),
                key: i,
                place: Place::MoveTo(i),
            })),
            Command::SetSlotOverride { value, .. } => {
                let field = |label, kind, value, part| {
                    Item::Field(Field {
                        label,
                        kind,
                        value,
                        key: i * 4 + part as usize,
                        place: Place::Override(i, part),
                    })
                };
                out.push(field(
                    "panel-history-field-offset-x",
                    Kind::Length,
                    Some(Value::Length(value.offset.x)),
                    Part::X,
                ));
                out.push(field(
                    "panel-history-field-offset-y",
                    Kind::Length,
                    Some(Value::Length(value.offset.y)),
                    Part::Y,
                ));
                out.push(field(
                    "panel-history-field-rotation",
                    Kind::Angle,
                    value.rotation.map(|r| Value::Number(r.degrees())),
                    Part::Rotation,
                ));
                out.push(field(
                    "panel-history-field-hidden",
                    Kind::Switch,
                    Some(Value::Switch(value.hidden)),
                    Part::Hidden,
                ));
            }
            other => out.push(Item::Info(other.label())),
        }
    }
    out
}

/// Whether the setting at `later` can take the place of the one at `earlier`: nothing between
/// them is anything but a `set_property` of an unrelated property of the same target.
fn collapsible(commands: &[Command], earlier: usize, later: usize, path: &PropertyPath) -> bool {
    commands[earlier + 1..later]
        .iter()
        .all(|between| match between {
            Command::SetProperty { path: p, .. } => {
                p.target != path.target
                    || !related(&p.pointer, &path.pointer)
                    || p.pointer == path.pointer
            }
            _ => false,
        })
}

/// The commands of a step with the value of `field` set to `value`; `None` when the value does
/// not fit the field or the commands are not the ones the field was made from.
#[must_use]
pub fn change(commands: &[Command], field: &Field, value: &Value) -> Option<Vec<Command>> {
    let mut next = commands.to_vec();
    match (&field.place, value) {
        (Place::Property { writes, drops }, value) => {
            for &at in writes {
                let Command::SetProperty { path, value: json } = next.get_mut(at)? else {
                    return None;
                };
                *json = json_of(&path.pointer, value)?;
            }
            // The earlier settings of the same property go, last one first.
            let mut drops = drops.clone();
            drops.sort_unstable_by(|a, b| b.cmp(a));
            for at in drops {
                if at >= next.len() {
                    return None;
                }
                next.remove(at);
            }
        }
        (Place::MoveTo(at), Value::Number(position)) => {
            let Command::MovePages { to, .. } = next.get_mut(*at)? else {
                return None;
            };
            let target = position.round();
            if !(1.0..=f64::from(u32::MAX)).contains(&target) {
                return None;
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            {
                *to = target as u32 - 1;
            }
        }
        (Place::Override(at, part), value) => {
            let Command::SetSlotOverride { value: o, .. } = next.get_mut(*at)? else {
                return None;
            };
            match (part, value) {
                (Part::X, Value::Length(l)) => {
                    o.offset = Point {
                        x: *l,
                        y: o.offset.y,
                    }
                }
                (Part::Y, Value::Length(l)) => {
                    o.offset = Point {
                        x: o.offset.x,
                        y: *l,
                    }
                }
                (Part::Rotation, Value::Number(degrees)) => {
                    o.rotation = Some(Rotation::from_degrees(*degrees)?);
                }
                (Part::Hidden, Value::Switch(on)) => o.hidden = *on,
                _ => return None,
            }
        }
        _ => return None,
    }
    Some(next)
}

/// The JSON a value becomes for the property at `pointer`.
fn json_of(pointer: &str, value: &Value) -> Option<Json> {
    match value {
        Value::Length(l) => serde_json::to_value(l).ok(),
        Value::Text(t) => Some(Json::String(t.clone())),
        Value::Number(n) if pointer == SCALE => Some(json!({ "kind": "percent", "x": n, "y": n })),
        Value::Number(_) | Value::Switch(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use spork_geom::{Length, Point, Rotation};
    use spork_model::layout::{SlotKey, SlotOverride};
    use spork_model::{EntityPath, LayoutId, PageId};
    use spork_session::{Command, HistoryItem, Label};

    use super::*;

    const LAYOUT: LayoutId = LayoutId(uuid::Uuid::from_u128(1));

    fn layout() -> EntityPath {
        EntityPath::Layout { id: LAYOUT }
    }

    fn set(target: EntityPath, pointer: &str, value: Json) -> Command {
        Command::SetProperty {
            path: PropertyPath {
                target,
                pointer: pointer.to_owned(),
            },
            value,
        }
    }

    fn spine(mm: &str) -> Command {
        set(layout(), "/generator/cell/spine", json!(mm))
    }

    /// The number of fields and of text lines.
    fn items_of(commands: &[Command]) -> (usize, usize) {
        let shown = items(commands);
        let fields = shown.iter().filter(|i| matches!(i, Item::Field(_))).count();
        (fields, shown.len() - fields)
    }

    fn field(item: &Item) -> &Field {
        match item {
            Item::Field(f) => f,
            Item::Info(l) => panic!("no field: {l:?}"),
        }
    }

    #[test]
    fn the_list_starts_with_the_opened_job_and_marks_the_cursor() {
        let items: Vec<HistoryItem> = (0..3)
            .map(|_| HistoryItem {
                label: Label::new("history-guide"),
                commands: Vec::new(),
            })
            .collect();
        let at =
            |cursor| -> Vec<State> { entries(&items, cursor).iter().map(|e| e.state).collect() };
        assert_eq!(
            at(2),
            [State::Done, State::Done, State::Current, State::Undone]
        );
        assert_eq!(
            at(0),
            [State::Current, State::Undone, State::Undone, State::Undone]
        );
        let all = entries(&items, 3);
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].label, None, "the first line is the opened job");
        assert_eq!(all[0].position, 0);
        assert_eq!(all[3].position, 3);
        assert_eq!(all[3].state, State::Current);
        // A job without steps has the one line.
        let only = entries(&[], 0);
        assert_eq!(only.len(), 1);
        assert_eq!(only[0].state, State::Current);
    }

    #[test]
    fn a_step_has_the_symbol_of_its_kind() {
        let of = |key: &str| icon(Some(&Label::new(key)));
        assert_eq!(icon(None), Icon::Dot);
        assert_eq!(of("history-add-mark"), Icon::Mark);
        assert_eq!(of("history-add-layout"), Icon::Plus);
        assert_eq!(of("history-remove-source"), Icon::Close);
        assert_eq!(of("history-set-property"), Icon::Pencil);
        assert_eq!(of("history-move-slots"), Icon::Transform);
        assert_eq!(of("history-guide"), Icon::Guide);
        assert_eq!(of("history-swap-slots"), Icon::Swap);
    }

    #[test]
    fn a_property_set_twice_in_a_step_is_one_field_with_the_last_value() {
        let commands = [spine("1mm"), spine("2mm")];
        let items = items(&commands);
        assert_eq!(items.len(), 1);
        let f = field(&items[0]);
        assert_eq!(f.label, "panel-history-field-spine");
        assert_eq!(f.kind, Kind::Length);
        assert_eq!(f.value, Some(Value::Length(Length::mm(2.0))));
        // The change leaves one command with exactly the new value (what a `replace_last`
        // of the drag does).
        let next = change(&commands, f, &Value::Length(Length::mm(3.0))).unwrap();
        assert_eq!(next, vec![spine("3mm")]);
    }

    #[test]
    fn a_property_set_three_times_in_a_step_is_still_one_field() {
        // A drag keeps every setting in its step: the ones in between are not fields of their
        // own, and the change leaves one command.
        let commands = [spine("1mm"), spine("2mm"), spine("3mm")];
        let items = items(&commands);
        assert_eq!(items.len(), 1, "{items:?}");
        let f = field(&items[0]);
        assert_eq!(f.value, Some(Value::Length(Length::mm(3.0))));
        let next = change(&commands, f, &Value::Length(Length::mm(4.0))).unwrap();
        assert_eq!(next, vec![spine("4mm")]);
        // Four settings with another property in between, which does not touch the spine.
        let more = [
            spine("1mm"),
            set(layout(), "/name", json!("A")),
            spine("2mm"),
            spine("3mm"),
            spine("4mm"),
        ];
        let shown = items_of(&more);
        assert_eq!(shown, (2, 0), "one spine field and one name field");
    }

    #[test]
    fn related_properties_in_between_keep_the_settings_apart() {
        // A property of the same target inside the first one changes what the second means.
        let commands = [
            set(layout(), "/generator/cell", json!({})),
            spine("1mm"),
            set(layout(), "/generator/cell", json!({"spine": "9mm"})),
            spine("2mm"),
        ];
        let shown = items(&commands);
        let fields = shown.iter().filter(|i| matches!(i, Item::Field(_))).count();
        assert_eq!(fields, 2, "the two spine settings are not merged");
        assert_eq!(
            shown.iter().filter(|i| matches!(i, Item::Info(_))).count(),
            2,
            "the object values show their text only"
        );
    }

    #[test]
    fn the_same_value_on_several_targets_is_one_field_that_writes_to_all() {
        let page = |n: u128| EntityPath::Page {
            id: PageId(uuid::Uuid::from_u128(n)),
        };
        let percent = |n: u128, v: f64| {
            set(
                page(n),
                "/adjust/scale",
                json!({"kind": "percent", "x": v, "y": v}),
            )
        };
        let commands = [percent(1, 80.0), percent(2, 80.0), percent(3, 50.0)];
        let shown = items(&commands);
        assert_eq!(shown.len(), 2, "80 % twice is one field, 50 % another");
        let first = field(&shown[0]);
        assert_eq!(first.kind, Kind::Percent);
        assert_eq!(first.value, Some(Value::Number(80.0)));
        let next = change(&commands, first, &Value::Number(90.0)).unwrap();
        assert_eq!(next[0], percent(1, 90.0));
        assert_eq!(next[1], percent(2, 90.0));
        assert_eq!(next[2], percent(3, 50.0), "the other value stays");
    }

    #[test]
    fn a_scale_that_is_not_a_single_percentage_has_no_field() {
        let page = EntityPath::Page {
            id: PageId(uuid::Uuid::from_u128(1)),
        };
        for value in [
            json!({"kind": "fit"}),
            json!({"kind": "percent", "x": 80.0, "y": 90.0}),
        ] {
            let shown = items(&[set(page.clone(), "/adjust/scale", value)]);
            assert!(matches!(shown[0], Item::Info(_)), "{shown:?}");
        }
    }

    #[test]
    fn a_text_is_a_field_and_unknown_properties_are_shown_as_their_text() {
        let name = set(layout(), "/name", json!("Bogen"));
        let other = set(layout(), "/generator/slots", json!([1, 2]));
        let shown = items(&[name.clone(), other.clone()]);
        let f = field(&shown[0]);
        assert_eq!(f.kind, Kind::Text);
        assert_eq!(f.value, Some(Value::Text("Bogen".to_owned())));
        assert_eq!(
            change(&[name, other.clone()], f, &Value::Text("Neu".to_owned())).unwrap(),
            vec![set(layout(), "/name", json!("Neu")), other.clone()]
        );
        assert_eq!(shown[1], Item::Info(other.label()));
    }

    #[test]
    fn move_pages_has_its_target_counted_from_one() {
        let mv = Command::MovePages {
            pages: vec![PageId(uuid::Uuid::from_u128(1))],
            to: 4,
        };
        let shown = items(std::slice::from_ref(&mv));
        let f = field(&shown[0]);
        assert_eq!(f.kind, Kind::Position);
        assert_eq!(f.value, Some(Value::Number(5.0)));
        let next = change(std::slice::from_ref(&mv), f, &Value::Number(1.0)).unwrap();
        let Command::MovePages { to, pages } = &next[0] else {
            panic!("{next:?}");
        };
        assert_eq!((*to, pages.len()), (0, 1));
        assert!(
            change(&[mv], f, &Value::Number(0.0)).is_none(),
            "there is no position 0"
        );
    }

    #[test]
    fn a_manual_slot_change_shows_offset_rotation_and_hidden() {
        let slot = SlotOverride {
            slot: SlotKey {
                side: spork_geom::Side::Front,
                index: 3,
            },
            offset: Point {
                x: Length::mm(1.5),
                y: Length::mm(-2.0),
            },
            rotation: Some(Rotation::from_degrees(90.0).unwrap()),
            hidden: false,
        };
        let command = Command::SetSlotOverride {
            layout: LAYOUT,
            value: slot,
        };
        let shown = items(std::slice::from_ref(&command));
        let labels: Vec<_> = shown.iter().map(|i| field(i).label).collect();
        assert_eq!(
            labels,
            [
                "panel-history-field-offset-x",
                "panel-history-field-offset-y",
                "panel-history-field-rotation",
                "panel-history-field-hidden"
            ]
        );
        assert_eq!(
            field(&shown[1]).value,
            Some(Value::Length(Length::mm(-2.0)))
        );
        assert_eq!(field(&shown[2]).value, Some(Value::Number(90.0)));
        let keys: std::collections::BTreeSet<_> = shown.iter().map(|i| field(i).key).collect();
        assert_eq!(keys.len(), 4, "the fields are told apart");

        let changed = |at: usize, value: Value| -> SlotOverride {
            let next = change(std::slice::from_ref(&command), field(&shown[at]), &value).unwrap();
            let Command::SetSlotOverride { value, .. } = &next[0] else {
                panic!("{next:?}");
            };
            *value
        };
        let x = changed(0, Value::Length(Length::mm(4.0)));
        assert_eq!(
            (x.offset.x, x.offset.y),
            (Length::mm(4.0), Length::mm(-2.0))
        );
        assert_eq!(x.rotation, slot.rotation, "the rest stays");
        let r = changed(2, Value::Number(180.0));
        assert_eq!(r.rotation.map(Rotation::degrees), Some(180.0));
        assert_eq!(r.offset, slot.offset);
        let h = changed(3, Value::Switch(true));
        assert!(h.hidden);
        // A value of the wrong kind changes nothing.
        assert!(
            change(
                std::slice::from_ref(&command),
                field(&shown[0]),
                &Value::Switch(true)
            )
            .is_none()
        );
        // No replacement rotation: the field has no value to show.
        let plain = Command::SetSlotOverride {
            layout: LAYOUT,
            value: SlotOverride {
                rotation: None,
                ..slot
            },
        };
        assert_eq!(field(&items(&[plain])[2]).value, None);
    }

    #[test]
    fn a_command_that_changed_since_is_not_written() {
        let commands = [spine("1mm")];
        let shown = items(&commands);
        let f = field(&shown[0]);
        // The step is another one now: the field does not fit it.
        assert!(change(&[], f, &Value::Length(Length::mm(3.0))).is_none());
        assert!(
            change(
                &[Command::RemoveLayout { id: LAYOUT }],
                f,
                &Value::Length(Length::mm(3.0))
            )
            .is_none()
        );
    }
}
