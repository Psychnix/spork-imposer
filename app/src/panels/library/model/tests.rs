// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use spork_i18n::Lang;

/// An asset of the library that ships with the program, read from its file.
fn builtin(folder: &str, id: &str) -> Asset {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../resources/library")
        .join(folder)
        .join(format!("{id}.json"));
    let mut value: Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("an asset file"))
            .expect("JSON");
    value
        .as_object_mut()
        .expect("an object")
        .remove("schema_version");
    serde_json::from_value(value).expect("an asset")
}

fn info(kind: AssetKind, id: &str, layer: LibraryLayer, name: &str) -> AssetInfo {
    AssetInfo {
        reference: AssetRef::new(kind, AssetId::new(id).expect("id")),
        layer,
        name: name.into(),
        hidden: false,
        writable: layer != LibraryLayer::Builtin,
    }
}

fn layout() -> LayoutId {
    LayoutId::from(uuid::Uuid::from_u128(0x64))
}

fn setter(command: &Command) -> (&EntityPath, &str, &Value) {
    match command {
        Command::SetProperty { path, value } => (&path.target, path.pointer.as_str(), value),
        other => panic!("{other:?}"),
    }
}

fn commands(plan: Plan) -> Vec<(Command, Option<u64>)> {
    match plan {
        Plan::Commands(commands) => commands,
        other => panic!("{other:?}"),
    }
}

#[test]
fn favourites_come_first_and_the_rest_keeps_the_order_of_the_list() {
    let items = vec![
        info(AssetKind::Paper, "paper.a", LibraryLayer::User, "A"),
        info(AssetKind::Paper, "paper.b", LibraryLayer::Builtin, "B"),
        info(AssetKind::Paper, "paper.c", LibraryLayer::Builtin, "C"),
    ];
    let favourites = vec![items[2].reference.clone()];
    let shown: Vec<&str> = entries(
        &items,
        &favourites,
        &Filter::default(),
        &Texts::new(Lang::En),
    )
    .iter()
    .map(|i| i.name.as_str())
    .collect();
    assert_eq!(shown, ["C", "A", "B"]);
}

#[test]
fn the_search_looks_at_id_and_name_and_the_layer_and_favourite_filters_narrow_it() {
    let items = vec![
        info(
            AssetKind::Paper,
            "paper.coated-135",
            LibraryLayer::User,
            "Mein Papier",
        ),
        info(
            AssetKind::Paper,
            "paper.coated-135",
            LibraryLayer::Builtin,
            "Bilderdruck",
        ),
        info(
            AssetKind::Paper,
            "paper.offset-80",
            LibraryLayer::Builtin,
            "Offset",
        ),
    ];
    let names = |filter: &Filter, favourites: &[AssetRef]| -> Vec<String> {
        entries(&items, favourites, filter, &Texts::new(Lang::En))
            .iter()
            .map(|i| i.name.clone())
            .collect()
    };
    let by_id = Filter {
        query: "COATED".into(),
        ..Filter::default()
    };
    assert_eq!(names(&by_id, &[]), ["Mein Papier", "Bilderdruck"]);
    let by_name = Filter {
        query: "offset".into(),
        ..Filter::default()
    };
    assert_eq!(names(&by_name, &[]), ["Offset"]);
    let builtin = Filter {
        layer: LayerFilter::Builtin,
        ..Filter::default()
    };
    assert_eq!(names(&builtin, &[]), ["Bilderdruck", "Offset"]);
    let favourites = Filter {
        favourites: true,
        ..Filter::default()
    };
    assert_eq!(
        names(&favourites, &[items[2].reference.clone()]),
        ["Offset"]
    );
}

#[test]
fn a_favourite_is_added_at_the_end_and_taken_out_again() {
    let a = AssetRef::new(AssetKind::Paper, AssetId::new("paper.a").unwrap());
    let b = AssetRef::new(AssetKind::Press, AssetId::new("press.b").unwrap());
    let list = toggle_favourite(std::slice::from_ref(&a), &b);
    assert_eq!(list, [a.clone(), b.clone()]);
    assert_eq!(toggle_favourite(&list, &a), [b]);
}

#[test]
fn a_copy_takes_the_first_free_id() {
    let id = AssetId::new("paper.coated-135").unwrap();
    assert_eq!(copy_id(&id, &[]).as_str(), "paper.coated-135-kopie");
    let taken = vec![
        info(
            AssetKind::Paper,
            "paper.coated-135-kopie",
            LibraryLayer::User,
            "x",
        ),
        info(
            AssetKind::Paper,
            "paper.coated-135-kopie-2",
            LibraryLayer::User,
            "y",
        ),
    ];
    assert_eq!(copy_id(&id, &taken).as_str(), "paper.coated-135-kopie-3");
    // A long id is cut so that the copy is still an id.
    let long = AssetId::new("a".repeat(128)).unwrap();
    let copy = copy_id(&long, &[]);
    assert_eq!(copy.as_str().len(), 128);
    assert!(copy.as_str().ends_with("-kopie"));
}

#[test]
fn a_renamed_copy_has_the_new_id_and_name_and_the_rest_of_the_asset() {
    let paper = builtin("papers", "paper.coated-135");
    let id = AssetId::new("paper.coated-135-kopie").unwrap();
    let copy = renamed(&paper, &id, "Kopie").expect("a copy");
    assert_eq!(copy.asset_ref().id, id);
    assert_eq!(copy.name(), "Kopie");
    let (Asset::Paper(a), Asset::Paper(b)) = (&paper, &copy) else {
        panic!("papers");
    };
    assert_eq!(a.weight_gsm, b.weight_gsm);
    assert_eq!(a.grain, b.grain);
}

#[test]
fn the_editor_changes_the_fields_it_shows_and_refuses_values_that_do_not_fit() {
    let paper = builtin("papers", "paper.coated-135");
    let mut values = fields(&paper);
    assert!(values.iter().all(|(key, _)| key != "id"), "the id stays");
    for (key, field) in &mut values {
        match key.as_str() {
            "name" => *field = Field::Text("Neu".into()),
            "weight_gsm" => *field = Field::Number(150.0),
            _ => {}
        }
    }
    let changed = edited(&paper, &values).expect("a paper");
    let Asset::Paper(changed) = changed else {
        panic!("a paper");
    };
    assert_eq!(changed.name, "Neu");
    assert!((changed.weight_gsm - 150.0).abs() < 1e-9);
    // A grain that is no grain is refused.
    for (key, field) in &mut values {
        if key == "grain" {
            *field = Field::Text("diagonal".into());
        }
    }
    assert!(edited(&paper, &values).is_err());
}

/// Whole numbers go back as whole numbers: a press keeps its printing units (`u32`) when only
/// its name changes, and a fractional count is refused.
#[test]
fn the_editor_keeps_whole_numbers_whole() {
    let press = builtin("presses", "press.offset-50x70");
    let mut values = fields(&press);
    assert!(
        values
            .iter()
            .any(|(key, field)| key == "units" && matches!(field, Field::Number(_))),
        "{values:?}"
    );
    for (key, field) in &mut values {
        if key == "name" {
            *field = Field::Text("Meine Maschine".into());
        }
    }
    let Asset::Press(changed) = edited(&press, &values).expect("a press") else {
        panic!("a press");
    };
    let Asset::Press(original) = &press else {
        panic!("a press");
    };
    assert_eq!(changed.name, "Meine Maschine");
    assert_eq!(changed.units, original.units);
    for (key, field) in &mut values {
        if key == "units" {
            *field = Field::Number(2.5);
        }
    }
    assert!(edited(&press, &values).is_err());
}

#[test]
fn a_press_sets_press_gripper_and_plate_of_the_active_layout() {
    let press = builtin("presses", "press.offset-50x70");
    let target = Target {
        layout: Some(layout()),
        ..Target::default()
    };
    let list = commands(plan(&press, &target));
    let pointers: Vec<&str> = list.iter().map(|(c, _)| setter(c).1).collect();
    assert_eq!(pointers, ["/sheet/press", "/sheet/gripper", "/sheet/plate"]);
    let (target, _, value) = setter(&list[0].0);
    assert_eq!(*target, EntityPath::Layout { id: layout() });
    assert_eq!(*value, json!("press.offset-50x70"));
    assert_eq!(*setter(&list[1].0).2, json!("10mm"));
    assert_eq!(setter(&list[2].0).2["sheet_offset"], json!("35mm"));
    // Without a layout there is nothing to put it on.
    assert_eq!(plan(&press, &Target::default()), Plan::NotHere);
}

#[test]
fn a_paper_goes_to_the_selected_part_or_else_to_the_sheet_with_its_grain() {
    let paper = builtin("papers", "paper.coated-135");
    let part = PartId::from(uuid::Uuid::from_u128(3));
    let on_part = commands(plan(
        &paper,
        &Target {
            layout: Some(layout()),
            part: Some(part),
            ..Target::default()
        },
    ));
    assert_eq!(on_part.len(), 1);
    assert_eq!(
        setter(&on_part[0].0),
        (
            &EntityPath::Part { id: part },
            "/paper",
            &json!("paper.coated-135")
        )
    );
    let on_sheet = commands(plan(
        &paper,
        &Target {
            layout: Some(layout()),
            ..Target::default()
        },
    ));
    let pointers: Vec<&str> = on_sheet.iter().map(|(c, _)| setter(c).1).collect();
    assert_eq!(pointers, ["/sheet/paper", "/sheet/grain"]);
}

#[test]
fn a_sheet_format_is_a_fixed_sheet_size() {
    let format = builtin("sheets", "sheet.32x45");
    let list = commands(plan(
        &format,
        &Target {
            layout: Some(layout()),
            ..Target::default()
        },
    ));
    let (_, pointer, value) = setter(&list[0].0);
    assert_eq!(pointer, "/sheet/sheet_size");
    assert_eq!(value["kind"], json!("fixed"));
    assert_eq!(value["size"]["w"], json!("320mm"));
}

#[test]
fn a_fold_scheme_fits_a_folded_product_or_a_signature_layout_only() {
    let scheme = builtin("folds", "fold.cross-16");
    let flat = Target {
        layout: Some(layout()),
        ..Target::default()
    };
    assert_eq!(plan(&scheme, &flat), Plan::NotHere);
    let signature = Target {
        signature: true,
        ..flat.clone()
    };
    let list = commands(plan(&scheme, &signature));
    assert_eq!(setter(&list[0].0).1, "/generator/scheme");
    let product = ProductId::from(uuid::Uuid::from_u128(2));
    let folded = Target {
        folded: Some(product),
        ..signature
    };
    let list = commands(plan(&scheme, &folded));
    assert_eq!(
        setter(&list[0].0),
        (
            &EntityPath::Product { id: product },
            "/kind/fold",
            &json!("fold.cross-16")
        )
    );
}

/// While the selected product or the active layout is still loading, a fold scheme waits: missing
/// data is no answer to whether it goes to a folded product or a signature layout.
#[test]
fn a_fold_scheme_waits_while_its_target_is_still_loading() {
    let scheme = builtin("folds", "fold.cross-16");
    let loading = Target {
        layout: Some(layout()),
        signature: true,
        unknown: true,
        ..Target::default()
    };
    assert_eq!(plan(&scheme, &loading), Plan::Waiting);
    let flat = Target {
        signature: false,
        ..loading.clone()
    };
    assert_eq!(plan(&scheme, &flat), Plan::Waiting);
    // A press goes to the layout whatever it shows; it does not wait.
    let press = builtin("presses", "press.offset-50x70");
    assert!(matches!(plan(&press, &loading), Plan::Commands(_)));
}

#[test]
fn a_mark_set_is_added_to_the_sets_of_the_job_once_naming_the_revision_read() {
    let set_ = builtin("marks", "markset.standard");
    assert_eq!(plan(&set_, &Target::default()), Plan::Waiting);
    let other = AssetId::new("markset.minimal").unwrap();
    let target = Target {
        mark_sets: Some((vec![other.clone()], 7)),
        ..Target::default()
    };
    let list = commands(plan(&set_, &target));
    assert_eq!(list[0].1, Some(7));
    assert_eq!(
        *setter(&list[0].0).2,
        json!(["markset.minimal", "markset.standard"])
    );
    let has_it = Target {
        mark_sets: Some((vec![other, AssetId::new("markset.standard").unwrap()], 7)),
        ..Target::default()
    };
    assert_eq!(plan(&set_, &has_it), Plan::Nothing);
}

#[test]
fn a_mark_is_dragged_onto_the_sheet_and_an_output_profile_goes_to_the_job() {
    let mark = builtin("marks", "mark.center");
    assert_eq!(plan(&mark, &Target::default()), Plan::DragOnly);
    // An output profile brings its settings: the job's output (naming the profile) and exports,
    // so that an export afterwards writes what the profile says.
    let profile = builtin("output", "output.pdf-x4");
    let Asset::OutputProfile(stored) = &profile else {
        panic!("an output profile");
    };
    let list = commands(plan(&profile, &Target::default()));
    assert_eq!(list.len(), 2, "{list:?}");
    let (target, pointer, output) = setter(&list[0].0);
    assert_eq!((target, pointer), (&EntityPath::Job, "/output"));
    let mut expected = serde_json::to_value(&stored.output).unwrap();
    expected["profile"] = json!("output.pdf-x4");
    assert_eq!(*output, expected);
    let (target, pointer, exports) = setter(&list[1].0);
    assert_eq!((target, pointer), (&EntityPath::Job, "/exports"));
    assert_eq!(*exports, serde_json::to_value(&stored.exports).unwrap());
}

#[test]
fn an_application_is_one_transaction_named_after_the_asset() {
    let press = builtin("presses", "press.offset-50x70");
    let target = Target {
        layout: Some(layout()),
        ..Target::default()
    };
    let requests = chain(DocId(1), press.name(), commands(plan(&press, &target)));
    assert_eq!(requests.len(), 5);
    let Request::BeginTx {
        label: Some(label), ..
    } = &requests[0]
    else {
        panic!("{:?}", requests[0]);
    };
    assert_eq!(label.key, "history-apply-asset");
    assert_eq!(label.args["name"], press.name());
    assert!(spork_session::LABEL_KEYS.contains(&label.key.as_str()));
    assert_eq!(requests[4], Request::CommitTx { doc: DocId(1) });
}

#[test]
fn deleting_an_entry_reveals_the_next_one_of_the_same_id_below() {
    let items = vec![
        info(AssetKind::Paper, "paper.a", LibraryLayer::User, "Mein A"),
        info(AssetKind::Paper, "paper.b", LibraryLayer::Builtin, "B"),
        info(AssetKind::Paper, "paper.a", LibraryLayer::Builtin, "A"),
    ];
    assert_eq!(
        revealed(&items, &items[0]).map(|i| i.name.as_str()),
        Some("A")
    );
    assert_eq!(revealed(&items, &items[1]), None);
}

#[test]
fn the_accessible_name_lists_name_kind_layer_and_the_marks_that_apply() {
    assert_eq!(
        access_name(
            "A",
            "Papier",
            "Eingebaut",
            Some("Favorit"),
            Some("verdeckt")
        ),
        "A, Papier, Eingebaut, Favorit, verdeckt"
    );
    assert_eq!(
        access_name("A", "Papier", "Benutzer", None, None),
        "A, Papier, Benutzer"
    );
}

#[test]
fn built_in_assets_are_listed_and_found_under_their_name_in_the_interface_language() {
    let mark = |layer| info(AssetKind::MarkDef, "mark.crop", layer, "Beschnittzeichen");
    let en = Texts::new(Lang::En);
    let de = Texts::new(Lang::De);
    let builtin = mark(LibraryLayer::Builtin);
    assert_eq!(shown_name(&en, &builtin), "Crop marks");
    assert_eq!(shown_name(&de, &builtin), "Schnittmarken");
    let user = mark(LibraryLayer::User);
    assert_eq!(shown_name(&en, &user), "Beschnittzeichen");

    let items = [builtin, user];
    let filter = Filter {
        query: "crop marks".into(),
        ..Filter::default()
    };
    let found = entries(&items, &[], &filter, &en);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].layer, LibraryLayer::Builtin);
}
