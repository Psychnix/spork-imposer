// SPDX-License-Identifier: GPL-3.0-or-later

//! `inspector_fields_match_spec` (`docs/specs/ui/panels-core.md` 13.1 no. 2): the tables of 5.3.1
//! to 5.3.3 are the test data. The fields of this program are the pointers of the tables, and
//! every field sends a `set_property` (or `set_part_pages`) that a real session accepts.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use spork_library::Library;
use spork_model::{AssetKind, EntityPath, Job, PartId, ProductId, PropertyPath, RenderContext};
use spork_session::{
    Command, DocId, Identity, Recording, Request, Response, Session, Slice, SliceData,
};

use super::fields::{self, COLORS, Entity, Field, Kind, Shown};

/// The spec, as the program is built against it.
const SPEC: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../docs/specs/ui/panels-core.md"
));

// ---------------------------------------------------------------------------------------------
// The tables of the spec
// ---------------------------------------------------------------------------------------------

/// The text of the section that starts with the heading `heading` (up to the next heading).
fn section(heading: &str) -> &'static str {
    let start = SPEC
        .find(heading)
        .unwrap_or_else(|| panic!("no section {heading:?} in the spec"));
    let rest = &SPEC[start + heading.len()..];
    let end = rest.find("\n#").unwrap_or(rest.len());
    &rest[..end]
}

/// The pointers named in the second column of a table row: the tokens in backticks that start
/// with `/`. A token in brackets goes behind the one before it (`/cover/flaps` (`/front`)); a
/// short one behind a deep pointer is its neighbour.
fn pointers_of_cell(cell: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut last: Option<String> = None;
    let mut depth = 0_u32;
    let mut chars = cell.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            '`' => {
                let Some(end) = cell[at + 1..].find('`') else {
                    break;
                };
                let token = &cell[at + 1..at + 1 + end];
                // Skip to the closing backtick.
                while let Some(&(next, _)) = chars.peek() {
                    if next <= at + 1 + end {
                        chars.next();
                    } else {
                        break;
                    }
                }
                if !token.starts_with('/') {
                    continue;
                }
                if depth > 0 {
                    let parent = last.clone().expect("a pointer before the bracket");
                    found.push(format!("{parent}{token}"));
                } else if let Some(sibling) = last
                    .as_deref()
                    .filter(|last| last.matches('/').count() >= 3)
                    .filter(|_| token.matches('/').count() == 1)
                    .and_then(|last| last.rsplit_once('/'))
                    .map(|(parent, _)| format!("{parent}{token}"))
                {
                    // A short token behind a deep pointer names a neighbour of it
                    // (`/sheet/back_registration/dx`, `/dy`).
                    found.push(sibling);
                } else {
                    last = Some(token.to_owned());
                    found.push(token.to_owned());
                }
            }
            _ => {}
        }
    }
    found
}

/// The pointers of the table in `heading`: the second column of every row.
fn spec_pointers(heading: &str) -> BTreeSet<String> {
    section(heading)
        .lines()
        .filter(|line| line.starts_with('|'))
        .filter_map(|line| line.split('|').nth(2))
        .flat_map(pointers_of_cell)
        .collect()
}

fn table_pointers(entity: Entity) -> BTreeSet<String> {
    fields::of(entity)
        .iter()
        .map(|field| field.pointer.to_owned())
        .collect()
}

#[test]
fn the_cells_of_the_spec_give_their_pointers() {
    assert_eq!(
        pointers_of_cell("`/cover/flaps` (`/front`, `/back`)"),
        ["/cover/flaps", "/cover/flaps/front", "/cover/flaps/back"]
    );
    assert_eq!(
        pointers_of_cell("`/cover/source/outside`, `/cover/source/inside`"),
        ["/cover/source/outside", "/cover/source/inside"]
    );
    assert!(pointers_of_cell("Liste: Name, Art, Seitenzahl").is_empty());
    assert!(pointers_of_cell("5.4").is_empty());
    assert_eq!(
        pointers_of_cell("`/sheet/back_registration/dx`, `/dy`, `/shear`"),
        [
            "/sheet/back_registration/dx",
            "/sheet/back_registration/dy",
            "/sheet/back_registration/shear"
        ]
    );
}

fn the_fields_are_the_pointers_of_the_tables_of_the_spec() {
    for (heading, entity) in [
        ("#### 5.3.1 Auftrag", Entity::Job),
        ("#### 5.3.2 Produkt", Entity::Product),
        ("#### 5.3.3 Teil", Entity::Part),
        ("#### 5.3.5 Bogen", Entity::Sheet),
        ("#### 5.3.7 Seite", Entity::Page),
    ] {
        let spec = spec_pointers(heading);
        assert!(!spec.is_empty(), "no pointers found under {heading:?}");
        assert_eq!(
            table_pointers(entity),
            spec,
            "the fields of {entity:?} differ from the table under {heading:?}"
        );
    }
}

#[test]
fn every_field_has_a_label_and_every_choice_an_entry_text_in_both_languages() {
    use spork_i18n::Lang;

    use crate::texts::Texts;
    for lang in [Lang::De, Lang::En] {
        let texts = Texts::new(lang);
        for entity in [
            Entity::Job,
            Entity::Product,
            Entity::Part,
            Entity::Page,
            Entity::Sheet,
            Entity::Slot,
            Entity::Override,
            Entity::Layout,
            Entity::Mark,
        ] {
            for field in fields::of(entity) {
                let key = field.label_key(entity);
                assert!(texts.has(&key), "{lang:?}: no text {key}");
                if let Kind::Segmented(options, _) | Kind::Select(options, _) = field.kind {
                    for option in options {
                        let key = field.option_key(entity, option);
                        assert!(texts.has(&key), "{lang:?}: no text {key}");
                    }
                }
            }
        }
    }
}

/// The acceptance test of `panels-core.md` 13.1 no. 2: the fields are the tables of 5.3.1 to
/// 5.3.3, and each of them sends a request that a real session answers without `command-failed`.
#[test]
fn inspector_fields_match_spec() {
    the_fields_are_the_pointers_of_the_tables_of_the_spec();
    the_fields_of_the_job_are_accepted_by_a_session();
    the_fields_of_a_bound_product_are_accepted_by_a_session();
    the_fields_of_a_folded_product_are_accepted_by_a_session();
    the_fields_of_a_part_are_accepted_by_a_session();
    the_fields_of_a_body_are_accepted_by_a_session();
    the_fields_of_a_page_are_accepted_by_a_session();
    the_fields_of_the_sheet_are_accepted_by_a_session();
    the_fields_of_a_layout_are_accepted_by_a_session();
    the_fields_of_a_slot_are_accepted_by_a_session();
    the_fields_of_a_manual_change_are_accepted_by_a_session();
}

// ---------------------------------------------------------------------------------------------
// A real session
// ---------------------------------------------------------------------------------------------

/// The job a recording of `fixtures/mock-session` was made on.
fn job_of(name: &str) -> Job {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures/mock-session")
        .join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).expect("a recording");
    let rec: Recording = serde_json::from_str(&text).expect("a recording");
    rec.exchanges
        .iter()
        .find_map(|exchange| match (&exchange.request, &exchange.result) {
            (
                Request::GetSlice {
                    slice: Slice::Job, ..
                },
                Ok(Response::Slice {
                    data: SliceData::Job { job },
                    ..
                }),
            ) => Some((**job).clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no job in {name}"))
}

/// A session with `job` open.
fn open(job: &Job) -> (Session, DocId) {
    let mut session = Session::new(Arc::new(Library::builtin()), Identity::default())
        .with_context(RenderContext::default);
    let Response::Opened { doc, .. } = session
        .handle(Request::New {
            name: String::new(),
        })
        .expect("a new document")
    else {
        panic!("not opened");
    };
    let mut job = job.clone();
    job.id = session.document(doc).expect("the document").job().id;
    session
        .handle(Request::Dispatch {
            doc,
            command: Command::ReplaceJob { job: Box::new(job) },
            if_revision: None,
        })
        .expect("the job is taken");
    session.settle();
    session.take_events();
    (session, doc)
}

/// What a write needs to be sent: the parts and pages of the job it goes to.
struct Context {
    product: ProductId,
    /// The part that is a cover (the one a cover field writes to).
    cover: PartId,
    /// The part the other part fields write to.
    body: PartId,
    pages: Vec<spork_model::PageId>,
    /// The first layout of the job.
    layout: spork_model::LayoutId,
    /// A press of the library.
    press: String,
    /// The source a page of the job shows.
    source: Value,
    paper: String,
    fold: String,
}

fn context_of(job: &Job) -> Context {
    let product = job.products.front().expect("a product");
    let part = |kind: spork_model::job::PartKind| {
        product
            .parts
            .iter()
            .find(|part| part.kind == kind)
            .or_else(|| product.parts.front())
            .expect("a part")
            .id
    };
    Context {
        product: product.id,
        cover: part(spork_model::job::PartKind::Cover),
        body: part(spork_model::job::PartKind::Body),
        pages: job.pages.iter().map(|page| page.id).collect(),
        source: job
            .pages
            .iter()
            .find_map(|page| match &page.kind {
                spork_model::job::PageKind::Content { source, .. } => {
                    serde_json::to_value(source).ok()
                }
                _ => None,
            })
            .expect("a page with a source"),
        // Assets of the built-in library (`resources/library`).
        layout: job.layouts.front().expect("a layout").id,
        press: "press.digital-32x45".to_owned(),
        paper: "paper.coated-135".to_owned(),
        fold: "fold.roll-6".to_owned(),
    }
}

/// One write: where it goes, and the value.
#[derive(Clone, Debug)]
struct Step {
    target: EntityPath,
    pointer: String,
    value: Value,
}

fn step(target: &EntityPath, pointer: &str, value: Value) -> Step {
    Step {
        target: target.clone(),
        pointer: pointer.to_owned(),
        value,
    }
}

/// What has to be written first so that `field` shows (`Field::shown`), as the user would.
fn setup(entity: Entity, field: &Field, target: &EntityPath, context: &Context) -> Vec<Step> {
    let option = |fields_of: Entity, pointer: &str, id: &str| -> Value {
        match fields::of(fields_of)
            .iter()
            .find(|f| f.pointer == pointer)
            .map(|f| f.kind)
        {
            Some(Kind::Segmented(options, _) | Kind::Select(options, _)) => options
                .iter()
                .find(|option| option.id == id)
                .map(fields::Opt::value)
                .unwrap_or_else(|| panic!("no option {id} at {pointer}")),
            _ => panic!("no choice at {pointer}"),
        }
    };
    let product = &EntityPath::Product {
        id: context.product,
    };
    let cover = &EntityPath::Part { id: context.cover };
    let with_cover = || {
        vec![
            step(cover, "/kind", json!("cover")),
            step(
                cover,
                "/cover",
                json!({ "source": { "kind": "single_pages" } }),
            ),
        ]
    };
    let _ = (entity, target);
    // The values of the correction of the back side need the correction.
    if field.pointer.starts_with("/sheet/back_registration/") {
        return vec![step(
            target,
            "/sheet/back_registration",
            json!({
                "dx": "0pt", "dy": "0pt", "rotation": 0.0,
                "scale_x": 1.0, "scale_y": 1.0, "shear": 0.0
            }),
        )];
    }
    match field.shown {
        // The slot fields are checked on their own (`slot_showing`).
        Shown::Always
        | Shown::Bound
        | Shown::BleedFixed
        | Shown::ContentPage
        | Shown::ContentAssigned => Vec::new(),
        Shown::Folded => vec![step(
            product,
            "/kind",
            json!({ "kind": "folded", "fold": context.fold }),
        )],
        Shown::SaddleStitch => vec![step(
            product,
            "/binding",
            option(Entity::Product, "/binding", "saddle_stitch"),
        )],
        Shown::PerfectBound => vec![step(
            product,
            "/binding",
            option(Entity::Product, "/binding", "perfect_bound"),
        )],
        Shown::HoleMargin => vec![step(
            product,
            "/binding",
            option(Entity::Product, "/binding", "spiral"),
        )],
        Shown::HeadBind => vec![step(
            product,
            "/binding",
            option(Entity::Product, "/binding", "head_bind"),
        )],
        Shown::SpineAuto => vec![step(
            product,
            "/spine",
            option(Entity::Product, "/spine", "auto"),
        )],
        Shown::SpineFixed => vec![step(
            product,
            "/spine",
            option(Entity::Product, "/spine", "fixed"),
        )],
        Shown::PlateOn => vec![step(
            target,
            "/sheet/plate",
            serde_json::from_str(
                match fields::of(Entity::Sheet)
                    .iter()
                    .find(|f| f.pointer == "/sheet/plate")
                    .map(|f| f.kind)
                {
                    Some(Kind::Toggle(on)) => on,
                    _ => panic!("the plate is a toggle"),
                },
            )
            .expect("json"),
        )],
        Shown::SheetFromLayout => vec![step(
            target,
            "/sheet/sheet_size",
            option(Entity::Sheet, "/sheet/sheet_size", "from_layout"),
        )],
        Shown::TrimCustom => vec![step(
            target,
            "/adjust/trim_source",
            option(Entity::Page, "/adjust/trim_source", "custom"),
        )],
        Shown::Cover => with_cover(),
        // The mark fields are written through their own patch rules (`mark_tests`).
        Shown::TagIn(..) | Shown::Pieces => unreachable!("only marks show by tag or pieces"),
        Shown::CoverSpread => {
            let mut steps = with_cover();
            steps.push(step(
                cover,
                "/cover/source",
                json!({ "kind": "spread", "outside": context.pages[0] }),
            ));
            steps
        }
        Shown::CoverFlaps => {
            let mut steps = with_cover();
            steps.push(step(
                cover,
                "/cover/flaps",
                json!({ "front": "80mm", "back": "80mm" }),
            ));
            steps
        }
        Shown::Tag(pointer, id) => {
            // The kind of the object at `/generator` is the one of the job.
            if pointer == "/generator" {
                Vec::new()
            } else {
                vec![step(target, pointer, layout_choice(pointer, id))]
            }
        }
        Shown::NotTag(..) => Vec::new(),
    }
}

/// The object of kind `id` at `pointer` of a layout: the entry of the choice there, or (where no
/// field chooses) the object the engine takes.
fn layout_choice(pointer: &str, id: &str) -> Value {
    if pointer == "/creep/amount" {
        return json!({ "kind": id, "factor": 1.0, "model": "linear" });
    }
    fields::of(Entity::Layout)
        .iter()
        .filter(|field| field.pointer == pointer)
        .find_map(|field| match field.kind {
            Kind::Segmented(options, _) | Kind::Select(options, _) => {
                options.iter().find(|option| option.id == id)
            }
            _ => None,
        })
        .map(fields::Opt::value)
        .unwrap_or_else(|| panic!("no choice {id} at {pointer}"))
}

/// The values a field can send, for the fields that are one `set_property`.
fn values(entity: Entity, field: &Field, context: &Context) -> Vec<Value> {
    match field.kind {
        Kind::Text => vec![json!("Test")],
        Kind::TextArea => vec![json!("first line\nsecond line")],
        Kind::Date => vec![json!("2026-12-31"), Value::Null],
        Kind::Tags => vec![json!(["rush", "repeat"])],
        Kind::Length => vec![json!("9mm")],
        Kind::OptionalLength => vec![json!("9mm"), Value::Null],
        Kind::Integer { optional, .. } => {
            // A grid of 500 by 500 slots is a job of its own, not a field test.
            let mut values = vec![json!(if entity == Entity::Layout { 2 } else { 500 })];
            if optional {
                values.push(Value::Null);
            }
            values
        }
        Kind::Segmented(options, _) | Kind::Select(options, _) => options
            .iter()
            .map(fields::Opt::value)
            .map(|mut value| {
                // A spread names the first page of the part (the panel fills it in).
                if value.get("outside").is_some_and(Value::is_null) {
                    value["outside"] = json!(context.pages[0]);
                }
                // A page that shows a source page names the source (a drop does that).
                if value.get("source").is_some_and(Value::is_null) {
                    value["source"] = context.source.clone();
                }
                value
            })
            .collect(),
        Kind::Asset { kind, optional } => {
            let id = match kind {
                AssetKind::Press => context.press.clone(),
                AssetKind::Paper => context.paper.clone(),
                AssetKind::FoldScheme => context.fold.clone(),
                other => panic!("no asset of {other:?} in the fixtures"),
            };
            let mut values = vec![json!(id)];
            if optional {
                values.push(Value::Null);
            }
            values
        }
        Kind::Colors => COLORS
            .iter()
            .map(|&(front, back)| json!({ "front": front, "back": back }))
            .chain([Value::Null])
            .collect(),
        Kind::Switch => vec![json!({ "front": "80mm", "back": "80mm" }), Value::Null],
        Kind::PageRef { optional } => {
            let mut values = vec![json!(context.pages[1])];
            if optional {
                values.push(Value::Null);
            }
            values
        }
        Kind::Summary => {
            assert_eq!(
                (entity, field.pointer),
                (Entity::Job, "/data"),
                "only the data source is a summary"
            );
            vec![Value::Null]
        }
        Kind::PageRange => Vec::new(),
        Kind::Flag => vec![json!(true), json!(false)],
        Kind::OptionalText => vec![json!("Cover"), Value::Null],
        Kind::Point => vec![json!({ "x": "2mm", "y": "-1mm" })],
        Kind::Anchor9 => vec![json!("top_left"), json!("center"), json!("bottom_right")],
        Kind::Rect => vec![json!({ "x0": "1mm", "y0": "2mm", "x1": "100mm", "y1": "150mm" })],
        Kind::Info => vec![json!("left"), Value::Null],
        Kind::Toggle(on) => vec![serde_json::from_str(on).expect("json"), Value::Null],
        Kind::Size => vec![json!({ "w": "500mm", "h": "700mm" })],
        Kind::Insets { optional } => {
            let mut values = vec![json!({
                "left": "1mm", "right": "2mm", "top": "3mm", "bottom": "4mm"
            })];
            if optional {
                values.push(Value::Null);
            }
            values
        }
        Kind::Decimal(_) => vec![json!(1.5)],
        Kind::Count { .. } => vec![json!("auto"), json!(3)],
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
        | Kind::OptionalSize(_) => unreachable!("only marks have {:?}", field.kind),
        Kind::Rules => vec![
            json!([]),
            json!([
                { "kind": "page_range", "range": "1-4" },
                { "kind": "page_size", "size": { "w": "210mm", "h": "297mm" }, "tolerance": "1mm" },
                { "kind": "sheet_count", "first_n_sheets": 1 }
            ]),
        ],
    }
}

/// The command for a step.
fn command(step: &Step) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target: step.target.clone(),
            pointer: step.pointer.clone(),
        },
        value: step.value.clone(),
    }
}

/// Sends `command` to the session and says what came of it.
fn send(session: &mut Session, doc: DocId, command: Command) -> Result<(), String> {
    let result = session.handle(Request::Dispatch {
        doc,
        command,
        if_revision: None,
    });
    session.settle();
    session.take_events();
    result.map(|_| ()).map_err(|error| format!("{error:?}"))
}

/// Sends every write of the fields of `entity` to a session on `job`, each after the writes
/// that make it show; the writes are fresh from the state the one before left.
fn write_all(job: &Job, entity: Entity, target: impl Fn(&Context) -> EntityPath, skip: &[&str]) {
    write_fields(job, entity, target, skip, |_| true);
}

/// `write_all` for the fields `applies` takes.
fn write_fields(
    job: &Job,
    entity: Entity,
    target: impl Fn(&Context) -> EntityPath,
    skip: &[&str],
    applies: impl Fn(&Field) -> bool,
) {
    let context = context_of(job);
    let (mut session, doc) = open(job);
    let mut done = BTreeSet::new();
    for field in fields::of(entity) {
        let target = target(&context);
        if skip.contains(&field.pointer) || !applies(field) {
            continue;
        }
        let steps = setup(entity, field, &target, &context);
        for prepare in &steps {
            send(&mut session, doc, command(prepare)).unwrap_or_else(|error| {
                panic!(
                    "{entity:?}: the setup of {} was refused: {prepare:?}: {error}",
                    field.pointer
                )
            });
        }
        if matches!(field.kind, Kind::PageRange) {
            let EntityPath::Part { id: part } = target else {
                panic!("pages belong to a part");
            };
            let pages = job
                .products
                .iter()
                .flat_map(|p| p.parts.iter())
                .find(|p| p.id == part)
                .map(|p| p.pages.iter().copied().collect::<Vec<_>>())
                .expect("the part");
            send(&mut session, doc, Command::SetPartPages { part, pages })
                .unwrap_or_else(|error| panic!("{entity:?} {}: {error}", field.pointer));
            done.insert(field.pointer);
            continue;
        }
        for value in values(entity, field, &context) {
            let step = step(&target, field.pointer, value);
            send(&mut session, doc, command(&step)).unwrap_or_else(|error| {
                panic!(
                    "{entity:?} {}: {step:?} was refused: {error}",
                    field.pointer
                )
            });
        }
        done.insert(field.pointer);
    }
    let all: BTreeSet<&str> = fields::of(entity)
        .iter()
        .filter(|field| applies(field))
        .map(|field| field.pointer)
        .filter(|pointer| !skip.contains(pointer))
        .collect();
    assert_eq!(done, all, "{entity:?}: a field was not sent");
}

fn the_fields_of_the_job_are_accepted_by_a_session() {
    write_all(
        &job_of("book-perfect-cover"),
        Entity::Job,
        |_| EntityPath::Job,
        &[],
    );
}

fn the_fields_of_a_bound_product_are_accepted_by_a_session() {
    write_all(
        &job_of("book-perfect-cover"),
        Entity::Product,
        |context| EntityPath::Product {
            id: context.product,
        },
        // The kind is the first choice in the table and is sent below, on a flyer.
        &["/kind", "/kind/fold"],
    );
}

fn the_fields_of_a_folded_product_are_accepted_by_a_session() {
    let job = job_of("folded-flyer-6");
    let context = context_of(&job);
    let (mut session, doc) = open(&job);
    let product = EntityPath::Product {
        id: context.product,
    };
    for pointer in ["/kind", "/kind/fold"] {
        let field = fields::of(Entity::Product)
            .iter()
            .find(|field| field.pointer == pointer)
            .expect("the field");
        let prepare = setup(Entity::Product, field, &product, &context);
        for step in &prepare {
            send(&mut session, doc, command(step)).expect("the setup");
        }
        for value in values(Entity::Product, field, &context) {
            let step = step(&product, pointer, value);
            send(&mut session, doc, command(&step))
                .unwrap_or_else(|error| panic!("{pointer}: {step:?} was refused: {error}"));
        }
    }
}

fn the_fields_of_a_part_are_accepted_by_a_session() {
    write_all(
        &job_of("book-perfect-cover"),
        Entity::Part,
        |context| EntityPath::Part { id: context.cover },
        &[],
    );
}

fn the_fields_of_a_body_are_accepted_by_a_session() {
    // The cover fields stay with the cover; the others are the same for a body.
    write_all(
        &job_of("book-perfect-cover"),
        Entity::Part,
        |context| EntityPath::Part { id: context.body },
        &[
            "/cover/source",
            "/cover/source/outside",
            "/cover/source/inside",
            "/cover/flaps",
            "/cover/flaps/front",
            "/cover/flaps/back",
        ],
    );
}

fn the_fields_of_a_page_are_accepted_by_a_session() {
    write_all(
        &job_of("book-perfect-cover"),
        Entity::Page,
        |context| EntityPath::Page {
            id: context.pages[2],
        },
        &[],
    );
}

fn the_fields_of_the_sheet_are_accepted_by_a_session() {
    write_all(
        &job_of("book-perfect-cover"),
        Entity::Sheet,
        |context| EntityPath::Layout { id: context.layout },
        &[],
    );
}

/// The generator a field of a layout belongs to (`None`: to every one).
fn generator_of(field: &Field) -> Option<&'static str> {
    match field.shown {
        Shown::Tag("/generator", kind) => Some(kind),
        Shown::Tag(pointer, _)
            if pointer.starts_with("/generator/rotation")
                || pointer.starts_with("/generator/spacing") =>
        {
            Some("step_repeat")
        }
        Shown::Tag(pointer, _)
            if pointer.starts_with("/generator/") || pointer.starts_with("/creep") =>
        {
            Some("signature")
        }
        _ => None,
    }
}

fn the_fields_of_a_layout_are_accepted_by_a_session() {
    for (fixture, kind) in [
        ("sig-creep", "signature"),
        ("sig-auto-plan", "signature"),
        ("cards-step-repeat", "step_repeat"),
        ("cut-stack-cards", "cut_stack"),
        ("nup-2x2-duplex", "n_up_sequential"),
        ("gang-mixed", "gang"),
        ("manual-free", "manual"),
    ] {
        let job = job_of(fixture);
        let layout = job.layouts.front().expect("a layout");
        let shown = serde_json::to_value(&layout.generator).expect("a generator");
        assert_eq!(shown["kind"], kind, "{fixture}");
        write_fields(
            &job,
            Entity::Layout,
            |context| EntityPath::Layout { id: context.layout },
            // What the engine owns and the panel only shows.
            &["/generator", "/generator/slots"],
            |field| match field.shown {
                Shown::NotTag(_, kinds) => !kinds.contains(&kind),
                _ => generator_of(field).is_none_or(|owner| owner == kind),
            },
        );
    }
}

#[test]
fn every_kind_of_generator_can_replace_the_one_of_a_layout() {
    use spork_session::defaults::{self, LayoutDefaults, LayoutKind};
    for fixture in [
        "sig-creep",
        "cards-step-repeat",
        "manual-free",
        "gang-mixed",
    ] {
        let job = job_of(fixture);
        let layout = job.layouts.front().expect("a layout");
        let (mut session, doc) = open(&job);
        for kind in LayoutKind::ALL {
            // What the panel writes: the generator of the defaults of the kind, made for the
            // first part of the layout, without the layout itself in the job.
            let mut others = job.clone();
            others.layouts = others
                .layouts
                .iter()
                .filter(|l| l.id != layout.id)
                .cloned()
                .collect();
            let made = defaults::layout(&LayoutDefaults {
                kind,
                id: layout.id,
                part: layout.parts.first().copied(),
                job: &others,
                press: None,
                paper: None,
                trim: None,
                base_name: "",
            });
            let value = serde_json::to_value(&made.generator).expect("a generator");
            assert_eq!(value["kind"], kind.id());
            let target = EntityPath::Layout { id: layout.id };
            send(
                &mut session,
                doc,
                command(&step(&target, "/generator", value)),
            )
            .unwrap_or_else(|error| {
                panic!(
                    "{fixture}: the {} generator was refused: {error}",
                    kind.id()
                )
            });
        }
    }
}

/// The slot definitions of the first layout of `job`.
fn first_slot(job: &Job) -> Value {
    let layout = serde_json::to_value(job.layouts.front().expect("a layout")).expect("json");
    layout
        .pointer("/generator/slots/0")
        .cloned()
        .expect("a free montage with a slot")
}

/// The slot as it has to be for `field` to show.
fn slot_showing(field: &Field, mut slot: Value, context: &Context) -> Value {
    match field.shown {
        Shown::BleedFixed => {
            slot["bleed"]["source"] = fields::SLOT
                .iter()
                .find(|f| f.pointer == "/bleed/source")
                .and_then(|f| match f.kind {
                    Kind::Segmented(options, _) => options.iter().find(|o| o.id == "fixed"),
                    _ => None,
                })
                .expect("the fixed bleed")
                .value();
        }
        Shown::ContentPage => slot["content"] = json!({ "kind": "page", "page": context.pages[0] }),
        Shown::ContentAssigned => slot["content"] = json!({ "kind": "assigned", "index": 0 }),
        _ => {}
    }
    slot
}

/// Each change of a slot of a free montage writes the whole slot at `/generator/slots/<i>`.
fn the_fields_of_a_slot_are_accepted_by_a_session() {
    let job = job_of("manual-free");
    let context = context_of(&job);
    let (mut session, doc) = open(&job);
    let target = EntityPath::Layout { id: context.layout };
    let mut done = BTreeSet::new();
    for field in fields::of(Entity::Slot) {
        let mut tried = Vec::new();
        for value in values(Entity::Slot, field, &context) {
            let mut slot = slot_showing(field, first_slot(&job), &context);
            let mut whole = slot.clone();
            // Writes the value the way the panel does: into the slot, which goes as a whole.
            let (parent, key) = field.pointer.rsplit_once('/').expect("a pointer");
            let inside = if parent.is_empty() {
                &mut whole
            } else {
                whole.pointer_mut(parent).expect("the parent")
            };
            inside[key] = value.clone();
            slot = whole;
            send(
                &mut session,
                doc,
                command(&step(&target, "/generator/slots/0", slot)),
            )
            .unwrap_or_else(|error| {
                panic!("slot {}: {value:?} was refused: {error}", field.pointer)
            });
            tried.push(value);
        }
        assert!(!tried.is_empty(), "no value for {}", field.pointer);
        done.insert(field.pointer);
    }
    let all: BTreeSet<&str> = fields::of(Entity::Slot).iter().map(|f| f.pointer).collect();
    assert_eq!(done, all);
}

/// The manual change of a slot of another generator goes with `set_slot_override`.
fn the_fields_of_a_manual_change_are_accepted_by_a_session() {
    let job = job_of("book-perfect-cover");
    let context = context_of(&job);
    let (mut session, doc) = open(&job);
    for field in fields::of(Entity::Override) {
        for value in values(Entity::Override, field, &context) {
            let mut change = json!({
                "slot": { "side": "front", "index": 0 },
                "offset": { "x": "0mm", "y": "0mm" },
                "hidden": false,
            });
            let key = field.pointer.trim_start_matches("/override/");
            if value.is_null() {
                change.as_object_mut().expect("object").remove(key);
            } else {
                change[key] = value.clone();
            }
            let value_of_change = serde_json::from_value(change)
                .unwrap_or_else(|error| panic!("{}: {value:?}: {error}", field.pointer));
            send(
                &mut session,
                doc,
                Command::SetSlotOverride {
                    layout: context.layout,
                    value: value_of_change,
                },
            )
            .unwrap_or_else(|error| {
                panic!("override {}: {value:?} was refused: {error}", field.pointer)
            });
        }
    }
}

/// The rows of 5.3.6 name the parts of a slot (`…/trim_rect`) and the manual change
/// (`set_slot_override` with `offset`, `rotation`, `hidden`): the fields are those.
#[test]
fn the_fields_of_a_slot_are_the_rows_of_the_spec() {
    let rows = section("#### 5.3.6 Nutzen");
    let named: BTreeSet<String> = rows
        .lines()
        .filter(|line| line.starts_with('|'))
        .filter_map(|line| line.split('|').nth(2))
        .flat_map(|cell| cell.split('`').skip(1).step_by(2))
        .filter_map(|token| token.strip_prefix("…/"))
        .map(str::to_owned)
        .collect();
    let first_segment = |pointer: &str| {
        pointer
            .trim_start_matches('/')
            .split('/')
            .next()
            .unwrap_or_default()
            .to_owned()
    };
    let slot: BTreeSet<String> = fields::of(Entity::Slot)
        .iter()
        .map(|field| first_segment(field.pointer))
        .collect();
    assert_eq!(slot, named, "the slot fields against the rows of the spec");
    assert!(rows.contains("set_slot_override"));
    let manual: BTreeSet<String> = fields::of(Entity::Override)
        .iter()
        .map(|field| field.pointer.trim_start_matches("/override/").to_owned())
        .collect();
    let spec: BTreeSet<String> = ["offset", "rotation", "hidden"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(manual, spec);
    assert!(rows.contains("offset, rotation, hidden"));
}
