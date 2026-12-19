// SPDX-License-Identifier: GPL-3.0-or-later

use serde_json::{Value, json};

use super::*;

const LAYOUT: &str = "0190d3a0-0000-8000-8000-000000000001";

fn path(pointer: &str) -> PropertyPath {
    serde_json::from_value(json!({
        "target": {"kind": "layout", "id": LAYOUT},
        "pointer": pointer,
    }))
    .expect("a property path")
}

fn param(name: &str, kind: ParamKind, default: Value) -> TemplateParameter {
    TemplateParameter {
        name: name.to_owned(),
        label: name.to_uppercase(),
        kind,
        default,
        min: None,
        max: None,
        choices: Vec::new(),
        bindings: vec![path(&format!("/{name}"))],
    }
}

#[test]
fn the_form_holds_the_default_of_each_parameter() {
    let mut split = param("teilung", ParamKind::Choice, json!("per_sheet"));
    split.choices = vec![json!("single"), json!("per_sheet")];
    let parameters = vec![
        param("rand", ParamKind::Length, json!("3mm")),
        param("auflage", ParamKind::Integer, json!(500)),
        param("an", ParamKind::Bool, json!(true)),
        split,
    ];
    let form = form(&parameters);
    let inputs: Vec<&Input> = form.iter().map(|f| &f.input).collect();
    assert_eq!(
        inputs,
        [
            &Input::Text("3mm".into()),
            &Input::Text("500".into()),
            &Input::Switch(true),
            &Input::Choice(1),
        ]
    );
    assert_eq!(form[0].label, "RAND");
    let sent = values(&form).expect("the defaults can be sent");
    assert_eq!(sent["rand"], "3mm");
    assert_eq!(sent["auflage"], "500");
    assert_eq!(sent["an"], "true");
    assert_eq!(sent["teilung"], "per_sheet");
}

#[test]
fn a_value_out_of_its_limits_or_of_the_wrong_kind_is_not_sent() {
    let mut margin = param("rand", ParamKind::Length, json!("3mm"));
    margin.min = Some(json!("1mm"));
    margin.max = Some(json!("5mm"));
    let mut form = form(&[margin, param("zahl", ParamKind::Number, json!(2))]);
    form[0].input = Input::Text("6mm".into());
    assert_eq!(
        values(&form),
        Err(("rand".to_owned(), Invalid::Above("5mm".into())))
    );
    form[0].input = Input::Text("0,5mm".into());
    assert_eq!(
        values(&form),
        Err(("rand".to_owned(), Invalid::Below("1mm".into())))
    );
    form[0].input = Input::Text("drei".into());
    assert_eq!(values(&form), Err(("rand".to_owned(), Invalid::Length)));
    // A decimal comma counts as a point.
    form[0].input = Input::Text("3,5mm".into());
    form[1].input = Input::Text("2,5".into());
    let sent = values(&form).expect("both can be sent");
    assert_eq!(sent["rand"], "3.5mm");
    assert_eq!(sent["zahl"], "2.5");
}

#[test]
fn an_object_choice_is_sent_as_json_and_found_by_its_kind() {
    let mut binding = param(
        "bindung",
        ParamKind::Choice,
        json!({"kind": "perfect_bind"}),
    );
    binding.choices = vec![
        json!({"kind": "saddle_stitch", "lip": "0mm"}),
        json!({"kind": "perfect_bind", "milling": "2mm"}),
    ];
    let form = form(&[binding]);
    assert_eq!(form[0].input, Input::Choice(1));
    assert_eq!(choice_text(&form[0].choices[1]), "perfect_bind");
    let sent = values(&form).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&sent["bindung"]).unwrap(),
        json!({"kind": "perfect_bind", "milling": "2mm"})
    );
}

#[test]
fn a_new_template_is_named_after_the_job() {
    assert_eq!(
        template_id("Broschüre A5 – Frühjahr"),
        "template.broschuere-a5-fruehjahr"
    );
    assert_eq!(template_id("  "), "template.job");
    assert_eq!(template_id("Straße/Nr. 7"), "template.strasse-nr-7");
    let long = template_id(&"x".repeat(300));
    assert_eq!(long.len(), 128);
    assert!(valid_id(&long));
    assert!(valid_id("template.flyer"));
    assert!(!valid_id("Template"));
    assert!(!valid_id(".flyer"));
}

#[test]
fn a_shared_field_becomes_a_parameter_named_after_its_pointer() {
    let spine = share(
        &[],
        Shared {
            path: path("/generator/cell/spine"),
            label: "Bundsteg".into(),
            kind: ParamKind::Length,
            value: json!("10mm"),
            choices: Vec::new(),
        },
    );
    assert_eq!(spine.name, "spine");
    assert_eq!(spine.label, "Bundsteg");
    assert_eq!(spine.kind, ParamKind::Length);
    assert_eq!(spine.default, json!("10mm"));
    assert_eq!(spine.bindings, [path("/generator/cell/spine")]);

    // The same name again gets a number; a pointer that ends in an index takes the segment
    // before it.
    let existing = vec![
        spine.clone(),
        param("spine_2", ParamKind::Length, json!("1mm")),
    ];
    assert_eq!(name_for(&existing, "/spine"), "spine_3");
    assert_eq!(name_for(&[], "/mark_sets/0"), "mark_sets");
    assert_eq!(name_for(&[], "/0"), "parameter");
}

#[test]
fn a_shared_choice_keeps_its_value_among_the_variants() {
    let shared = share(
        &[],
        Shared {
            path: path("/binding"),
            label: "Bindung".into(),
            kind: ParamKind::Choice,
            value: json!({"kind": "saddle_stitch", "lip": "4mm"}),
            choices: vec![
                json!({"kind": "none"}),
                json!({"kind": "saddle_stitch", "lip": "0mm"}),
            ],
        },
    );
    assert_eq!(
        shared.choices,
        [
            json!({"kind": "none"}),
            json!({"kind": "saddle_stitch", "lip": "4mm"})
        ]
    );
}

#[test]
fn a_field_joins_a_parameter_of_its_kind_and_leaves_it_again() {
    let mut existing = vec![
        param("spine", ParamKind::Length, json!("10mm")),
        param("name", ParamKind::Text, json!("a")),
    ];
    let names: Vec<&str> = joinable(
        &existing,
        ParamKind::Length,
        &[],
        &path("/generator/cell/head"),
    )
    .iter()
    .map(|p| p.name.as_str())
    .collect();
    assert_eq!(names, ["spine"]);
    assert!(join(&mut existing, "spine", &path("/generator/cell/head")));
    assert!(!join(&mut existing, "nothing", &path("/x")));
    assert_eq!(
        parameter_of(&existing, &path("/generator/cell/head")).map(|p| p.name.as_str()),
        Some("spine")
    );
    unshare(&mut existing, &path("/spine"));
    assert_eq!(existing[0].bindings, [path("/generator/cell/head")]);
    unshare(&mut existing, &path("/generator/cell/head"));
    assert_eq!(existing.len(), 1);
    assert_eq!(existing[0].name, "name");
}

#[test]
fn the_table_gives_back_the_parameters_it_was_made_from() {
    let mut margin = param("rand", ParamKind::Length, json!("3mm"));
    margin.min = Some(json!("1mm"));
    let mut count = param("auflage", ParamKind::Integer, json!(500));
    count.max = Some(json!(1000));
    let mut split = param("teilung", ParamKind::Choice, json!("single"));
    split.choices = vec![json!("single"), json!("per_sheet")];
    let given = vec![
        margin,
        count,
        param("an", ParamKind::Bool, json!(false)),
        split,
    ];
    assert_eq!(parameters(&rows(&given)), Ok(given));
}

#[test]
fn the_table_refuses_what_cannot_be_saved() {
    let base = rows(&[
        param("rand", ParamKind::Length, json!("3mm")),
        param("zahl", ParamKind::Number, json!(1)),
    ]);
    let mut table = base.clone();
    table[1].name = "Zahl".into();
    assert_eq!(parameters(&table), Err((1, Invalid::Name)));
    let mut table = base.clone();
    table[1].name = "rand".into();
    assert_eq!(parameters(&table), Err((1, Invalid::Twice)));
    let mut table = base.clone();
    table[0].bindings.clear();
    assert_eq!(parameters(&table), Err((0, Invalid::Unbound)));
    let mut table = base.clone();
    table[0].max = "2mm".into();
    assert_eq!(parameters(&table), Err((0, Invalid::Above("2mm".into()))));
    let mut table = base;
    table[1].default = "eins".into();
    assert_eq!(parameters(&table), Err((1, Invalid::Number)));
}

#[test]
fn tickets_of_the_gallery_and_the_save_page_never_meet() {
    let (a, b) = (ticket(), ticket());
    assert!(a >= 1 && b > a);
}

#[test]
fn fields_of_sources_and_pages_are_not_kept_in_a_template() {
    use spork_model::EntityPath;
    let at = |target, pointer: &str| PropertyPath {
        target,
        pointer: pointer.to_owned(),
    };
    assert!(kept_in_template(&at(EntityPath::Job, "/bleed")));
    assert!(!kept_in_template(&at(
        EntityPath::Page {
            id: spork_model::PageId(uuid::Uuid::nil())
        },
        "/rotation"
    )));
    // The manual change of a slot is a path of the inspector, not of the model.
    let layout = EntityPath::Layout {
        id: spork_model::LayoutId(uuid::Uuid::nil()),
    };
    assert!(!kept_in_template(&at(
        layout.clone(),
        "/override/3/override/rotation"
    )));
    assert!(kept_in_template(&at(layout, "/generator/cell/spine")));
}

#[test]
fn a_choice_joins_only_a_parameter_with_the_same_entries() {
    let mut orientation = param("lage", ParamKind::Choice, json!("portrait"));
    orientation.choices = vec![json!("portrait"), json!("landscape")];
    let existing = vec![orientation];
    let grain = [json!("long"), json!("short")];
    assert!(joinable(&existing, ParamKind::Choice, &grain, &path("/sheet/grain")).is_empty());
    let same = [json!("portrait"), json!("landscape")];
    assert_eq!(
        joinable(
            &existing,
            ParamKind::Choice,
            &same,
            &path("/sheet/orientation")
        )
        .len(),
        1
    );
}

#[test]
fn the_flaps_switch_is_not_shared_as_a_truth_value() {
    use crate::panels::inspector::fields::{Kind, parameter_kind};
    assert!(parameter_kind(&Kind::Switch).is_none());
    // A choice of object kinds is filled in by the inspector, not by a template.
    let generators =
        crate::panels::inspector::fields::of(crate::panels::inspector::fields::Entity::Layout)
            .iter()
            .find(|f| f.pointer == "/generator")
            .expect("the generator field");
    assert!(parameter_kind(&generators.kind).is_none());
    assert_eq!(
        parameter_kind(&Kind::Flag).map(|(kind, _)| kind),
        Some(ParamKind::Bool)
    );
}

#[test]
fn a_null_choice_is_sent_as_json() {
    let mut choice = param("drehung", ParamKind::Choice, Value::Null);
    choice.choices = vec![Value::Null, json!(90)];
    let form = form(&[choice]);
    assert_eq!(values(&form).unwrap()["drehung"], "null");
}

#[test]
fn an_asset_joins_only_a_parameter_of_the_same_kind_of_asset() {
    let mut press = param("maschine", ParamKind::Asset, json!("press.a"));
    press.bindings = vec![path("/sheet/press")];
    let existing = vec![press];
    assert!(joinable(&existing, ParamKind::Asset, &[], &path("/sheet/paper")).is_empty());
    assert_eq!(
        joinable(&existing, ParamKind::Asset, &[], &path("/other/press")).len(),
        1
    );
}
