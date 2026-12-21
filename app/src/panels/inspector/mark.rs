// SPDX-License-Identifier: GPL-3.0-or-later

//! The context Mark of the inspector (`docs/specs/ui/panels-domain.md` 2.3.2 to 2.3.4, 2.4.2):
//! what the fields of a mark show and how a change is written.
//!
//! The fields read the effective definition of the mark (the definition with the patch of the
//! instance applied). Beside it the object the fields see carries the fields of the instance
//! under `/instance`. A change of a mark of the library becomes a new patch (`/overrides`, the
//! whole patch), a change of a mark defined inside the layout goes to `/def/def/<pointer>`, a
//! change of the instance to its own pointer.

use serde_json::{Map, Value, json};
use spork_model::marks::{MarkDefRef, MarkInstance};
use spork_model::{AssetId, EntityPath, LayoutId, MarkId, PropertyPath};
use spork_session::{Command, DocId, Label, Request};

/// The pointer of the fields of the instance inside the object the fields see.
pub const INSTANCE: &str = "/instance";

/// What a write to a mark needs besides the value: where the mark is and what it is made of.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkInfo {
    /// The layout.
    pub layout: LayoutId,
    /// The instance.
    pub id: MarkId,
    /// The mark of the library the instance points to; `None` for a mark inside the layout.
    pub library: Option<AssetId>,
    /// The patch of the instance (empty for a mark inside the layout).
    pub patch: Map<String, Value>,
    /// The effective definition as JSON.
    pub def: Value,
    /// The definition without the patch as JSON (`Null` where it is not known).
    pub base: Value,
}

impl MarkInfo {
    /// What a write needs of `inst` whose effective definition is `def`.
    #[must_use]
    pub fn of(layout: LayoutId, inst: &MarkInstance, def: Value, base: Value) -> Self {
        Self {
            layout,
            id: inst.id,
            library: match &inst.def {
                MarkDefRef::Library { id } => Some(id.clone()),
                MarkDefRef::Inline { .. } => None,
            },
            patch: inst.overrides.clone(),
            def,
            base,
        }
    }

    /// Whether the patch changes the value at `pointer` of the definition (the field shows `✎`).
    #[must_use]
    pub fn overrides(&self, pointer: &str) -> bool {
        self.library.is_some() && covers(&self.patch, pointer)
    }
}

/// Whether the patch holds `pointer` or one of the objects above it as a value of its own (not
/// as an object it goes into).
fn covers(patch: &Map<String, Value>, pointer: &str) -> bool {
    let mut at = patch;
    let mut keys = pointer.trim_start_matches('/').split('/').peekable();
    while let Some(key) = keys.next() {
        match at.get(key) {
            None => return false,
            Some(Value::Object(inner)) if keys.peek().is_some() => at = inner,
            Some(_) => return true,
        }
    }
    true
}

/// The object the fields of an instance see: the effective definition, and under `/instance`
/// whether it is on, the piece, and where the definition comes from (`origin` is the text of
/// the field "Herkunft").
#[must_use]
pub fn view(inst: &MarkInstance, def: &Value, origin: &str) -> Value {
    let mut view = def.clone();
    if let Value::Object(map) = &mut view {
        map.insert(
            "instance".to_owned(),
            json!({ "enabled": inst.enabled, "piece": inst.piece, "def": origin }),
        );
    }
    view
}

/// The rules of repetition a kind of anchor allows, the first is the one a new anchor takes
/// (`engine-marken.md` 3).
#[must_use]
pub fn allowed_repeats(anchor: &str) -> &'static [&'static str] {
    match anchor {
        "slot" => &["per_slot"],
        "signature_spine" => &["per_signature"],
        "fold_line" => &["per_fold_line"],
        "cut_line" => &["per_cut_line"],
        _ => &["per_sheet", "per_side", "along_edge"],
    }
}

/// Whether the anchor is one of the areas (sheet, plate, printable area, block of slots).
#[must_use]
pub fn is_area(anchor: &str) -> bool {
    matches!(
        anchor,
        "sheet" | "plate" | "printable_area" | "layout_block"
    )
}

/// The anchor a choice of the field "Bezug" writes: the default of the new kind, keeping the
/// offset and, between two areas, the point.
#[must_use]
pub fn switched_anchor(old: &Value, mut new: Value) -> Value {
    let kind = |v: &Value| v.get("kind").and_then(Value::as_str).map(str::to_owned);
    let (Some(from), Some(to)) = (kind(old), kind(&new)) else {
        return new;
    };
    if from == to {
        return old.clone();
    }
    if let Some(offset) = old.get("offset") {
        new["offset"] = offset.clone();
    }
    if is_area(&from)
        && is_area(&to)
        && let Some(point) = old.get("anchor")
    {
        new["anchor"] = point.clone();
    }
    new
}

/// The values a change of the field at `pointer` writes into the definition: itself, and with a
/// new kind of anchor the first rule of repetition it allows when the rule it has is not one of
/// them.
#[must_use]
pub fn definition_writes(def: &Value, pointer: &str, value: Value) -> Vec<(String, Value)> {
    if pointer != "/anchor" {
        return vec![(pointer.to_owned(), value)];
    }
    let old = def.get("anchor").cloned().unwrap_or(Value::Null);
    let anchor = switched_anchor(&old, value);
    let kind = anchor
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let mut writes = vec![("/anchor".to_owned(), anchor)];
    let rule = def
        .pointer("/repeat/kind")
        .and_then(Value::as_str)
        .unwrap_or("per_sheet");
    let allowed = allowed_repeats(&kind);
    if !allowed.contains(&rule) {
        writes.push(("/repeat".to_owned(), json!({ "kind": allowed[0] })));
    }
    writes
}

/// The patch with `value` at `pointer`. A tagged object (anchor, colour, geometry, repetition) is
/// written whole, and the keys of the old one that the new one has not become `null`, so the
/// merge takes them away. Lists are replaced whole.
#[must_use]
pub fn patched(
    patch: &Map<String, Value>,
    def: &Value,
    pointer: &str,
    value: Value,
) -> Map<String, Value> {
    let mut value = value;
    // A tagged object is always written whole: a key the new one leaves out (a tint of 100 %
    // is not serialised) must not keep the value of the definition below.
    if let (Some(Value::Object(old)), Value::Object(new)) = (def.pointer(pointer), &mut value)
        && new.get("kind").is_some()
    {
        for key in old.keys() {
            if !new.contains_key(key) {
                new.insert(key.clone(), Value::Null);
            }
        }
    }
    let mut root = Value::Object(patch.clone());
    // Keys the patch already takes away stay away when the object is written anew: the old
    // effective object no longer names them.
    if let (Some(Value::Object(before)), Value::Object(new)) = (root.pointer(pointer), &mut value) {
        for (key, old) in before {
            if old.is_null() && !new.contains_key(key) {
                new.insert(key.clone(), Value::Null);
            }
        }
    }
    put(&mut root, pointer, value);
    match root {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// `root` with `value` at `pointer`, making the objects above it where they are missing.
fn put(root: &mut Value, pointer: &str, value: Value) {
    let keys: Vec<&str> = pointer.trim_start_matches('/').split('/').collect();
    let mut at = root;
    for key in &keys[..keys.len() - 1] {
        if !at.is_object() {
            *at = json!({});
        }
        let map = at.as_object_mut().expect("an object");
        let next = map.entry((*key).to_owned()).or_insert_with(|| json!({}));
        if !next.is_object() {
            *next = json!({});
        }
        at = next;
    }
    if let Some(map) = at.as_object_mut() {
        map.insert(keys[keys.len() - 1].to_owned(), value);
    }
}

/// The patch with the tagged object `value` at `pointer`, where the definition of the library
/// (`base`) is known and holds an object there: the patch takes exactly the difference to it, so
/// the merge gives `value` and nothing of the object below, at any depth (a point of a slot
/// anchor that is now "every corner"). Otherwise as [`patched`].
#[must_use]
pub fn written(
    patch: &Map<String, Value>,
    def: &Value,
    base: &Value,
    pointer: &str,
    value: Value,
) -> Map<String, Value> {
    if let (Some(below @ Value::Object(_)), Value::Object(new)) = (base.pointer(pointer), &value)
        && new.contains_key("kind")
    {
        let mut root = Value::Object(patch.clone());
        put(&mut root, pointer, difference(below, &value));
        if let Value::Object(map) = root {
            return map;
        }
    }
    patched(patch, def, pointer, value)
}

/// The merge patch (RFC 7396) that turns `from` into `to`.
fn difference(from: &Value, to: &Value) -> Value {
    let (Value::Object(from), Value::Object(to)) = (from, to) else {
        return to.clone();
    };
    let mut out = Map::new();
    for key in from.keys() {
        if !to.contains_key(key) {
            out.insert(key.clone(), Value::Null);
        }
    }
    for (key, value) in to {
        match from.get(key) {
            Some(old) if old == value => {}
            Some(old @ Value::Object(_)) if value.is_object() => {
                out.insert(key.clone(), difference(old, value));
            }
            _ => {
                out.insert(key.clone(), value.clone());
            }
        }
    }
    Value::Object(out)
}

/// The patch without `pointer`, and without the objects that became empty by it (`✎`).
#[must_use]
pub fn unpatched(patch: &Map<String, Value>, pointer: &str) -> Map<String, Value> {
    fn remove(map: &mut Map<String, Value>, keys: &[&str]) {
        let Some((first, rest)) = keys.split_first() else {
            return;
        };
        if rest.is_empty() {
            map.remove(*first);
            return;
        }
        if let Some(Value::Object(inner)) = map.get_mut(*first) {
            remove(inner, rest);
            if inner.is_empty() {
                map.remove(*first);
            }
        } else {
            // The object above the field is a value of the patch: it goes as a whole.
            map.remove(*first);
        }
    }
    let mut out = patch.clone();
    let keys: Vec<&str> = pointer.trim_start_matches('/').split('/').collect();
    remove(&mut out, &keys);
    out
}

/// The patch after `✎` on `pointer`. Anchor and repetition go together: when the reset leaves
/// a rule of repetition the anchor does not allow, a reset of the anchor also takes the rule out
/// of the patch, and where that is not enough (or the rule itself was reset) the patch names the
/// first rule the anchor allows.
///
/// A field that belongs to the variant the patch chose (the point of a slot anchor) has nothing
/// to fall back to in a definition of another variant: where the reset would leave a definition
/// the model cannot read, the object above it is reset instead.
#[must_use]
pub fn reset(info: &MarkInfo, pointer: &str) -> Map<String, Value> {
    let patch = reset_field(info, pointer);
    if info.base.is_null() || readable(&info.base, &patch) {
        return patch;
    }
    match pointer.rfind('/') {
        Some(at) if at > 0 => reset(info, &pointer[..at]),
        _ => patch,
    }
}

/// Whether `base` with `patch` is a definition of a mark the model reads.
fn readable(base: &Value, patch: &Map<String, Value>) -> bool {
    let mut def = base.clone();
    merge_patch(&mut def, &Value::Object(patch.clone()));
    serde_json::from_value::<spork_model::marks::MarkDef>(def).is_ok()
}

fn reset_field(info: &MarkInfo, pointer: &str) -> Map<String, Value> {
    let mut patch = unpatched(&info.patch, pointer);
    if info.base.is_null() || !(pointer.starts_with("/anchor") || pointer.starts_with("/repeat")) {
        return patch;
    }
    let fits = |patch: &Map<String, Value>| {
        let mut def = info.base.clone();
        merge_patch(&mut def, &Value::Object(patch.clone()));
        let anchor = def
            .pointer("/anchor/kind")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let rule = def
            .pointer("/repeat/kind")
            .and_then(Value::as_str)
            .unwrap_or("per_sheet");
        let allowed = allowed_repeats(anchor);
        (allowed.contains(&rule), allowed[0])
    };
    if fits(&patch).0 {
        return patch;
    }
    if pointer.starts_with("/anchor") {
        let without = unpatched(&patch, "/repeat");
        if fits(&without).0 {
            return without;
        }
        patch = without;
    }
    // The rule is written as a whole object, so the keys of the rule below it go away.
    let first = fits(&patch).1;
    let mut below = info.base.clone();
    merge_patch(&mut below, &Value::Object(patch.clone()));
    written(
        &patch,
        &below,
        &info.base,
        "/repeat",
        json!({ "kind": first }),
    )
}

/// `patch` merged into `target` (RFC 7396), as the engine applies the patch of a mark.
fn merge_patch(target: &mut Value, patch: &Value) {
    let Value::Object(patch) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = json!({});
    }
    let map = target.as_object_mut().expect("an object");
    for (key, value) in patch {
        if value.is_null() {
            map.remove(key);
        } else {
            merge_patch(map.entry(key.clone()).or_insert(Value::Null), value);
        }
    }
}

/// Where a value of a mark inside the layout is written: at its pointer under `/def/def`, or,
/// when an object above it is not there yet (an optional object such as `shift`), the shallowest
/// missing object with the value in it.
#[must_use]
pub fn inline_write(def: &Value, pointer: &str, value: Value) -> (String, Value) {
    let keys: Vec<&str> = pointer.trim_start_matches('/').split('/').collect();
    let mut prefix = String::new();
    for (at, key) in keys.iter().enumerate().take(keys.len() - 1) {
        prefix.push('/');
        prefix.push_str(key);
        if def.pointer(&prefix).is_none_or(Value::is_null) {
            // Build the object from here down.
            let mut built = value;
            for key in keys[at + 1..].iter().rev() {
                built = json!({ (*key): built });
            }
            return (format!("/def/def{prefix}"), built);
        }
    }
    (format!("/def/def{pointer}"), value)
}

/// The writes of one change of a mark: pointers inside the instance and their values. A field of
/// the instance writes itself; a mark of the library writes its whole new patch; a mark inside
/// the layout writes each value under `/def/def`.
#[must_use]
pub fn writes(info: &MarkInfo, pointer: &str, value: Value) -> Vec<(String, Value)> {
    if let Some(own) = pointer.strip_prefix(INSTANCE) {
        return vec![(own.to_owned(), value)];
    }
    let changes = definition_writes(&info.def, pointer, value);
    if info.library.is_some() {
        let mut patch = info.patch.clone();
        for (pointer, value) in changes {
            patch = written(&patch, &info.def, &info.base, &pointer, value);
        }
        return vec![("/overrides".to_owned(), Value::Object(patch))];
    }
    // A mark inside the layout can carry a patch too (a drag on the canvas writes the whole
    // anchor there). A value the patch would cover takes its whole top object, as it is in
    // effect, into the definition, and the patch lets go of it; otherwise the edit would not
    // show.
    let mut patch = info.patch.clone();
    let mut effective = info.def.clone();
    let mut folded: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for (pointer, value) in changes {
        let top = pointer
            .trim_start_matches('/')
            .split('/')
            .next()
            .unwrap_or_default()
            .to_owned();
        if patch.contains_key(&top) {
            put(&mut effective, &pointer, value);
            if !folded.contains(&top) {
                folded.push(top);
            }
        } else {
            out.push(inline_write(&info.def, &pointer, value));
        }
    }
    if folded.is_empty() {
        return out;
    }
    for top in folded {
        patch.remove(&top);
        let whole = effective.get(&top).cloned().unwrap_or(Value::Null);
        out.push((format!("/def/def/{top}"), whole));
    }
    out.push(("/overrides".to_owned(), Value::Object(patch)));
    out
}

/// The command that writes `value` at `pointer` of the instance.
#[must_use]
pub fn set(info: &MarkInfo, pointer: String, value: Value) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target: EntityPath::Mark {
                layout: info.layout,
                id: info.id,
            },
            pointer,
        },
        value,
    }
}

/// The commands as one step with `label`, guarded at its start by `revision`.
#[must_use]
pub fn chain(doc: DocId, label: Label, commands: Vec<Command>, revision: u64) -> Vec<Request> {
    let mut out = vec![Request::BeginTx {
        doc,
        label: Some(label),
        if_revision: Some(revision),
    }];
    out.extend(commands.into_iter().map(|command| Request::Dispatch {
        doc,
        command,
        if_revision: None,
    }));
    out.push(Request::CommitTx { doc });
    out
}

/// The file of an image or a PDF mark, asked for with the system dialog: what is written once
/// the dialog answers.
#[derive(Clone, Debug, PartialEq)]
pub struct PathPick {
    /// The document.
    pub doc: DocId,
    /// A PDF file, otherwise an image.
    pub pdf: bool,
    /// The field (`/kind/path` or `/kind/source`).
    pub pointer: String,
    /// The marks with the revision they were read at.
    pub marks: Vec<(MarkInfo, u64)>,
}

impl PathPick {
    /// The step that writes the chosen `path` to every mark, `history-edit-mark`.
    #[must_use]
    pub fn requests(&self, path: &str) -> Vec<Request> {
        let name = self
            .marks
            .first()
            .and_then(|(info, _)| info.def.get("name").and_then(Value::as_str))
            .unwrap_or_default();
        let commands: Vec<Command> = self
            .marks
            .iter()
            .flat_map(|(info, _)| {
                writes(info, &self.pointer, json!(path))
                    .into_iter()
                    .map(|(pointer, value)| set(info, pointer, value))
            })
            .collect();
        let revision = self.marks.first().map_or(0, |(_, revision)| *revision);
        chain(
            self.doc,
            Label::new("history-edit-mark").arg("name", name),
            commands,
            revision,
        )
    }
}

/// The variables of a template or an expression of a mark (`engine-marken.md` 6), in the order
/// of the table, with the fields of the open data source as `data.<Feld>`. Those that only a
/// mark on a slot can use come with `true`.
#[must_use]
pub fn variables(data_fields: &[String]) -> Vec<(String, bool)> {
    const GENERAL: &[&str] = &[
        "job.name",
        "job.number",
        "customer",
        "layout.name",
        "part.name",
        "work_style",
        "sheet.index",
        "sheet.count",
        "side",
        "surface",
        "signature.index",
        "signature.count",
        "pages.first",
        "pages.last",
    ];
    const SLOT: &[&str] = &["slot.page", "slot.label", "counter"];
    const AFTER: &[&str] = &[
        "file.name",
        "date",
        "time",
        "user",
        "press.name",
        "paper.name",
        "paper.weight",
        "colors",
        "tile.label",
        "tile.row",
        "tile.col",
        "tile.index",
        "tile.count",
    ];
    let mut out: Vec<(String, bool)> = GENERAL.iter().map(|v| ((*v).to_owned(), false)).collect();
    out.extend(SLOT.iter().map(|v| ((*v).to_owned(), true)));
    out.extend(data_fields.iter().map(|f| (format!("data.{f}"), true)));
    out.push(("record".to_owned(), true));
    out.push(("record.count".to_owned(), true));
    out.extend(AFTER.iter().map(|v| ((*v).to_owned(), false)));
    out
}

/// The functions and words of `spork-expr` the list of a template or an expression offers
/// after the variables; `{if …}{else}{end}` only in templates.
#[must_use]
pub fn words(template: bool) -> Vec<&'static str> {
    let mut out = vec![
        "abs", "ceil", "floor", "round", "min", "max", "len", "upper", "lower", "trim", "left",
        "right", "substr", "replace", "str", "and", "or", "not",
    ];
    if template {
        out.extend(["if", "else", "end"]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            _ => panic!("an object"),
        }
    }

    fn area_def() -> Value {
        json!({
            "name": "Passkreuz",
            "kind": { "kind": "registration", "style": "cross_circle", "size": "5mm" },
            "anchor": { "kind": "printable_area", "anchor": "left", "offset": { "x": "2mm", "y": "0mm" } },
            "repeat": { "kind": "per_side" },
        })
    }

    #[test]
    fn a_value_goes_into_the_patch_at_its_pointer() {
        let patch = patched(&Map::new(), &area_def(), "/anchor/offset/x", json!("7mm"));
        assert_eq!(
            Value::Object(patch),
            json!({ "anchor": { "offset": { "x": "7mm" } } })
        );
    }

    #[test]
    fn a_new_kind_writes_the_whole_object_and_nulls_the_keys_of_the_old_one() {
        let info = MarkInfo {
            layout: LayoutId(uuid::Uuid::from_u128(100)),
            id: MarkId(uuid::Uuid::from_u128(1)),
            library: Some(AssetId::new("mark.registration").expect("id")),
            patch: Map::new(),
            def: area_def(),
            base: Value::Null,
        };
        let new = json!({ "kind": "slot", "at": { "kind": "point", "anchor": "bottom" }, "offset": { "x": "0mm", "y": "0mm" } });
        let out = writes(&info, "/anchor", new);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].0, "/overrides");
        let anchor = &out[0].1["anchor"];
        assert_eq!(anchor["kind"], "slot");
        assert_eq!(anchor["at"]["kind"], "point");
        assert_eq!(anchor["anchor"], Value::Null);
        assert!(anchor.get("anchor").is_some(), "the old key is named");
        // The offset stays; the rule of repetition follows the anchor.
        assert_eq!(anchor["offset"]["x"], "2mm");
        assert_eq!(out[0].1["repeat"], json!({ "kind": "per_slot" }));
    }

    #[test]
    fn a_second_switch_keeps_the_keys_the_patch_already_took_away() {
        // The library mark is anchored to an area; the patch made it a slot mark before.
        let patch = map(json!({
            "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "bottom" }, "anchor": null },
            "repeat": { "kind": "per_slot" },
        }));
        let effective = json!({
            "name": "Passkreuz",
            "kind": { "kind": "registration", "style": "cross_circle", "size": "5mm" },
            "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "bottom" }, "offset": { "x": "2mm", "y": "0mm" } },
            "repeat": { "kind": "per_slot" },
        });
        let info = MarkInfo {
            layout: LayoutId(uuid::Uuid::from_u128(100)),
            id: MarkId(uuid::Uuid::from_u128(1)),
            library: Some(AssetId::new("mark.registration").expect("id")),
            patch,
            def: effective,
            base: Value::Null,
        };
        let out = writes(&info, "/anchor", json!({ "kind": "fold_line", "index": 0 }));
        let anchor = &out[0].1["anchor"];
        assert_eq!(anchor["kind"], "fold_line");
        assert_eq!(anchor["at"], Value::Null, "the key of the slot goes");
        assert!(
            anchor.get("anchor").is_some_and(Value::is_null),
            "the key of the area the library has stays away: {anchor}"
        );
    }

    #[test]
    fn an_edit_of_a_mark_inside_the_layout_takes_over_what_its_patch_holds() {
        // A drag on the canvas wrote the whole anchor into the patch of the mark.
        let dragged = json!({ "kind": "printable_area", "anchor": "left", "offset": { "x": "9mm", "y": "1mm" } });
        let mut effective = area_def();
        effective["anchor"] = dragged.clone();
        let info = MarkInfo {
            layout: LayoutId(uuid::Uuid::from_u128(100)),
            id: MarkId(uuid::Uuid::from_u128(1)),
            library: None,
            patch: map(json!({ "anchor": dragged })),
            def: effective,
            base: Value::Null,
        };
        let out = writes(&info, "/anchor/offset/x", json!("7mm"));
        assert_eq!(
            out,
            vec![
                (
                    "/def/def/anchor".to_owned(),
                    json!({ "kind": "printable_area", "anchor": "left", "offset": { "x": "7mm", "y": "1mm" } })
                ),
                ("/overrides".to_owned(), json!({})),
            ]
        );
        // A field the patch does not hold is written as before, and the patch stays.
        let out = writes(&info, "/kind/size", json!("6mm"));
        assert_eq!(out, vec![("/def/def/kind/size".to_owned(), json!("6mm"))]);
        // A new kind of anchor also replaces the whole anchor and the rule of repetition.
        let out = writes(
            &info,
            "/anchor",
            json!({ "kind": "slot", "at": { "kind": "point", "anchor": "bottom" }, "offset": { "x": "0mm", "y": "0mm" } }),
        );
        assert_eq!(out[0].0, "/def/def/repeat");
        assert_eq!(out[1].0, "/def/def/anchor");
        assert_eq!(out[1].1["kind"], "slot");
        assert_eq!(out[2], ("/overrides".to_owned(), json!({})));
    }

    #[test]
    fn a_reset_leaves_an_anchor_and_a_rule_that_fit() {
        // The library mark is anchored to an area; the patch made it a slot mark.
        let patch = map(json!({
            "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "bottom" }, "anchor": null },
            "repeat": { "kind": "per_slot" },
        }));
        let mut effective = area_def();
        effective["anchor"] = json!({ "kind": "slot", "at": { "kind": "point", "anchor": "bottom" }, "offset": { "x": "2mm", "y": "0mm" } });
        effective["repeat"] = json!({ "kind": "per_slot" });
        let info = MarkInfo {
            layout: LayoutId(uuid::Uuid::from_u128(100)),
            id: MarkId(uuid::Uuid::from_u128(1)),
            library: Some(AssetId::new("mark.registration").expect("id")),
            patch,
            def: effective,
            base: {
                let mut base = area_def();
                base["id"] = json!("mark.registration");
                base
            },
        };
        assert!(
            readable(&info.base, &Map::new()),
            "the library definition reads"
        );
        assert!(
            readable(&info.base, &info.patch),
            "the patched definition reads"
        );
        // The anchor goes back to the area: the rule of the slot goes with it.
        assert_eq!(reset(&info, "/anchor"), Map::new());
        // The rule goes back to the one of the area, which the slot does not allow: the patch
        // names the rule of the slot.
        assert_eq!(
            Value::Object(reset(&info, "/repeat")),
            json!({
                "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "bottom" }, "anchor": null },
                "repeat": { "kind": "per_slot" },
            })
        );
        // The point of the slot has nothing to fall back to in the area anchor of the library:
        // the whole anchor goes back, and the rule with it.
        assert_eq!(reset(&info, "/anchor/at"), Map::new());
        // A field the library has is reset on its own.
        let mut offset = info.clone();
        offset
            .patch
            .insert("name".to_owned(), json!("Eigenes Kreuz"));
        assert_eq!(reset(&offset, "/name"), info.patch,);
    }

    #[test]
    fn a_colour_of_the_same_kind_takes_away_what_it_leaves_out() {
        let mut def = area_def();
        def["color"] = json!({ "kind": "registration", "tint": 0.5 });
        // A tint of 100 % is not serialised.
        let patch = patched(
            &Map::new(),
            &def,
            "/color",
            json!({ "kind": "registration" }),
        );
        assert_eq!(
            Value::Object(patch),
            json!({ "color": { "kind": "registration", "tint": null } })
        );
    }

    #[test]
    fn a_rule_written_by_a_reset_takes_away_the_keys_of_the_rule_below() {
        let mut base = area_def();
        base["id"] = json!("mark.registration");
        base["repeat"] = json!({ "kind": "along_edge", "edge": "top", "spacing": "50mm" });
        let slot = json!({ "kind": "slot", "at": { "kind": "point", "anchor": "bottom" }, "anchor": null });
        let info = MarkInfo {
            layout: LayoutId(uuid::Uuid::from_u128(100)),
            id: MarkId(uuid::Uuid::from_u128(1)),
            library: Some(AssetId::new("mark.registration").expect("id")),
            patch: map(json!({
                "anchor": slot,
                "repeat": { "kind": "per_slot", "edge": null, "spacing": null },
            })),
            def: Value::Null,
            base,
        };
        let patch = reset(&info, "/repeat");
        assert_eq!(
            patch.get("repeat"),
            Some(&json!({ "kind": "per_slot", "edge": null, "spacing": null }))
        );
        assert!(
            readable(&info.base, &patch),
            "the definition reads: {patch:?}"
        );
    }

    #[test]
    fn a_variant_written_back_takes_away_the_nested_keys_of_the_library() {
        // The library mark sits on the slots at the bottom point; the patch made it a sheet mark.
        let mut base = area_def();
        base["id"] = json!("mark.registration");
        base["anchor"] = json!({ "kind": "slot", "at": { "kind": "point", "anchor": "bottom" }, "offset": { "x": "0mm", "y": "0mm" } });
        base["repeat"] = json!({ "kind": "per_slot" });
        let patch = map(json!({
            "anchor": { "kind": "sheet", "anchor": "top_left", "at": null },
            "repeat": { "kind": "per_sheet" },
        }));
        let mut effective = base.clone();
        merge_patch(&mut effective, &Value::Object(patch.clone()));
        let info = MarkInfo {
            layout: LayoutId(uuid::Uuid::from_u128(100)),
            id: MarkId(uuid::Uuid::from_u128(1)),
            library: Some(AssetId::new("mark.registration").expect("id")),
            patch,
            def: effective,
            base,
        };
        // Back to the slots, now on every corner.
        let new = json!({ "kind": "slot", "at": { "kind": "corner_each" }, "offset": { "x": "0mm", "y": "0mm" } });
        let out = writes(&info, "/anchor", new);
        let Value::Object(patch) = &out[0].1 else {
            panic!("a patch");
        };
        assert!(
            readable(&info.base, patch),
            "the definition reads: {patch:?}"
        );
        let mut merged = info.base.clone();
        merge_patch(&mut merged, &out[0].1);
        assert_eq!(merged["anchor"]["at"], json!({ "kind": "corner_each" }));
        assert_eq!(merged["repeat"], json!({ "kind": "per_slot" }));
    }

    #[test]
    fn between_two_areas_the_point_and_the_rule_stay() {
        let writes = definition_writes(
            &area_def(),
            "/anchor",
            json!({ "kind": "sheet", "anchor": "bottom_left", "offset": { "x": "0mm", "y": "0mm" } }),
        );
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].1["anchor"], "left");
        assert_eq!(writes[0].1["offset"]["x"], "2mm");
    }

    #[test]
    fn a_reset_takes_the_key_and_the_objects_it_leaves_empty() {
        let patch = map(json!({ "anchor": { "offset": { "x": "7mm" } }, "name": "A" }));
        assert_eq!(
            Value::Object(unpatched(&patch, "/anchor/offset/x")),
            json!({ "name": "A" })
        );
        let both = map(json!({ "anchor": { "offset": { "x": "7mm", "y": "1mm" } } }));
        assert_eq!(
            Value::Object(unpatched(&both, "/anchor/offset/x")),
            json!({ "anchor": { "offset": { "y": "1mm" } } })
        );
        assert!(unpatched(&patch, "/anchor").get("anchor").is_none());
    }

    #[test]
    fn the_patch_covers_a_field_when_it_holds_it_or_an_object_above_it() {
        let info = MarkInfo {
            layout: LayoutId(uuid::Uuid::from_u128(100)),
            id: MarkId(uuid::Uuid::from_u128(1)),
            library: Some(AssetId::new("mark.registration").expect("id")),
            patch: map(json!({ "anchor": { "kind": "slot", "at": { "kind": "corner_each" } } })),
            def: area_def(),
            base: Value::Null,
        };
        // A merge patch without the offset keeps the offset of the library.
        assert!(!info.overrides("/anchor/offset/x"));
        assert!(info.overrides("/anchor/at"));
        assert!(info.overrides("/anchor"));
        assert!(!info.overrides("/name"));
        let deeper = MarkInfo {
            patch: map(json!({ "anchor": { "offset": { "x": "7mm" } } })),
            ..info
        };
        assert!(deeper.overrides("/anchor/offset/x"));
        assert!(!deeper.overrides("/anchor/offset/y"));
    }

    #[test]
    fn a_mark_inside_the_layout_writes_under_its_definition() {
        let def = json!({ "name": "T", "kind": { "kind": "text", "template": "{job.name}" } });
        assert_eq!(
            inline_write(&def, "/kind/template", json!("{sheet.index}")),
            ("/def/def/kind/template".to_owned(), json!("{sheet.index}"))
        );
        // An optional object that is not there is written with the value inside.
        assert_eq!(
            inline_write(&def, "/shift/x", json!("3mm")),
            ("/def/def/shift".to_owned(), json!({ "x": "3mm" }))
        );
    }

    #[test]
    fn a_field_of_the_instance_writes_itself() {
        let info = MarkInfo {
            layout: LayoutId(uuid::Uuid::from_u128(100)),
            id: MarkId(uuid::Uuid::from_u128(1)),
            library: Some(AssetId::new("mark.registration").expect("id")),
            patch: Map::new(),
            def: area_def(),
            base: Value::Null,
        };
        assert_eq!(
            writes(&info, "/instance/enabled", json!(false)),
            [("/enabled".to_owned(), json!(false))]
        );
    }

    #[test]
    fn the_variables_of_a_slot_are_marked() {
        let list = variables(&["Name".to_owned()]);
        assert!(list.contains(&("data.Name".to_owned(), true)));
        assert!(list.contains(&("slot.page".to_owned(), true)));
        assert!(list.contains(&("sheet.index".to_owned(), false)));
    }
}
