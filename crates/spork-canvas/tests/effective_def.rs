// SPDX-License-Identifier: GPL-3.0-or-later

//! `effective_def`: the definition of a mark with the overrides of its instance merged in as a
//! JSON merge patch (RFC 7386), as the engine applies them.

use serde_json::{Map, Value, json};
use spork_canvas::gesture::{effective_anchor, effective_def};
use spork_geom::Length;
use spork_library::Library;
use spork_model::AssetId;
use spork_model::library::{Asset, AssetKind, AssetRef};
use spork_model::marks::{MarkDef, MarkKind, Stacking};

fn library_mark(id: &str) -> MarkDef {
    let reference = AssetRef::new(AssetKind::MarkDef, AssetId::new(id).expect("id"));
    match Library::builtin().get(&reference) {
        Some(Asset::MarkDef(def)) => (**def).clone(),
        other => panic!("{id}: {other:?}"),
    }
}

fn patch(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        other => panic!("not an object: {other}"),
    }
}

#[test]
fn no_overrides_leave_the_definition_as_it_is() {
    let def = library_mark("mark.crop");
    assert_eq!(effective_def(&def, &Map::new()), def);
}

#[test]
fn a_member_of_the_patch_replaces_the_member() {
    let def = library_mark("mark.crop");
    let merged = effective_def(
        &def,
        &patch(json!({ "stacking": "below", "overprint": true })),
    );
    assert_eq!(merged.stacking, Stacking::Below);
    assert!(merged.overprint);
    // What the patch does not name stays.
    assert_eq!(merged.name, def.name);
    assert_eq!(merged.anchor, def.anchor);
}

#[test]
fn an_object_in_the_patch_merges_into_the_object() {
    let def = library_mark("mark.crop");
    // Only `length` changes; `offset` and `width` of the kind stay.
    let merged = effective_def(&def, &patch(json!({ "kind": { "length": "9mm" } })));
    let (
        MarkKind::Crop {
            length,
            offset,
            width,
        },
        MarkKind::Crop {
            offset: o,
            width: w,
            ..
        },
    ) = (&merged.kind, &def.kind)
    else {
        panic!("a crop mark");
    };
    assert_eq!(*length, Length::mm(9.0));
    assert_eq!((offset, width), (o, w));
}

#[test]
fn null_removes_a_member() {
    let def = library_mark("mark.crop");
    let with_layer = effective_def(&def, &patch(json!({ "layer": "Marken" })));
    assert_eq!(with_layer.layer.as_deref(), Some("Marken"));
    // A `null` in the patch takes the member out again (RFC 7386, 2).
    let back = effective_def(&with_layer, &patch(json!({ "layer": null })));
    assert_eq!(back.layer, None);
}

#[test]
fn a_patch_that_makes_the_definition_invalid_keeps_the_definition() {
    let def = library_mark("mark.crop");
    assert_eq!(
        effective_def(&def, &patch(json!({ "kind": { "length": "five" } }))),
        def
    );
    assert_eq!(effective_def(&def, &patch(json!({ "stacking": 7 }))), def);
}

#[test]
fn the_anchor_of_the_effective_definition_is_the_effective_anchor() {
    let def = library_mark("mark.crop");
    let overrides = patch(json!({ "anchor": { "offset": { "x": "7mm", "y": "1mm" } } }));
    assert_eq!(
        effective_def(&def, &overrides).anchor,
        effective_anchor(&def.anchor, &overrides)
    );
}
