// SPDX-License-Identifier: GPL-3.0-or-later

//! Commands, history, transactions, files and the request interface of the session.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::json;
use spork_geom::{Length, Size};
use spork_i18n::{I18n, Lang};
use spork_library::{Layer, Library, LibraryDirs, SaveError};
use spork_model::common::EntityPath;
use spork_model::job::{
    CoverSource, PageAdjust, PageKind, PartKind, ProductKind, SourceKind, SourceStatus,
};
use spork_model::layout::{
    BackPattern, DuplexMode, FillLastSheet, Guide, GuideOrientation, NUpOrder,
};
use spork_model::{
    Asset, AssetId, AssetKind, AssetRef, Generator, IssueCode, Job, Layout, LayoutId, LogicalPage,
    PageId, PartId, Product, ProductPart, PropertyPath, SeededIdGen, SourceDoc, SourceId, validate,
};
use spork_session::{
    Changes, Command, CommandError, DocId, Document, Event, HistoryLimits, Identity, JobLock,
    LABEL_KEYS, LockInfo, OpenMode, RegistrationError, Request, Response, SelectionItem, Session,
    SessionError, Slice, SliceData, layout_key,
};
use uuid::Uuid;

fn id<T: From<Uuid>>(n: u128) -> T {
    T::from(Uuid::from_u128(n))
}

fn page(n: u128, source: u128, index: u32) -> LogicalPage {
    LogicalPage {
        id: id(n),
        kind: PageKind::Content {
            source: id(source),
            page_index: index,
        },
        label: None,
        adjust: PageAdjust::default(),
    }
}

fn source(n: u128, pages: u32) -> SourceDoc {
    SourceDoc {
        id: id(n),
        kind: SourceKind::Pdf,
        path_abs: format!("/jobs/source-{n}.pdf"),
        path_rel: None,
        sha256: format!("{n:064x}"),
        size: 1000,
        mtime: None,
        page_count: pages,
        fallback_dpi: None,
        password: None,
        color_info_cache_key: None,
        status: SourceStatus::Ok,
    }
}

fn nup(n: u128, name: &str, part: u128) -> Layout {
    let mut layout = Layout::new(
        id(n),
        name,
        Generator::NUpSequential {
            rows: 2,
            cols: 2,
            slot_size: Size::new(Length::mm(105.0), Length::mm(148.0)),
            order: NUpOrder::default(),
            copies_per_page: 1,
            fill_last_sheet: FillLastSheet::default(),
            duplex_mode: DuplexMode::default(),
        },
    );
    layout.parts.push(id(part));
    layout
}

/// Two sources with two pages each, two products with one part each, one layout per part.
fn sample() -> Job {
    let mut job = Job::new(id(1));
    job.meta.name = "Muster".into();
    for s in [10, 11] {
        job.sources.push_back(source(s, 2));
    }
    for (n, s, i) in [(20, 10, 0), (21, 10, 1), (22, 11, 0), (23, 11, 1)] {
        job.pages.push_back(page(n, s, i));
    }
    for (prod, part, pages) in [(30, 40, [20, 21]), (31, 41, [22, 23])] {
        let mut product = Product::new(id(prod), format!("Produkt {prod}"), ProductKind::Flat);
        let mut p = ProductPart::new(id(part), "Teil", PartKind::Flat);
        p.pages = pages.iter().map(|n| id::<PageId>(*n)).collect();
        product.parts.push_back(p);
        job.products.push_back(product);
    }
    job.layouts.push_back(nup(50, "A", 40));
    job.layouts.push_back(nup(51, "B", 41));
    job
}

fn set_name(name: &str) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target: EntityPath::Job,
            pointer: "/meta/name".into(),
        },
        value: json!(name),
    }
}

fn doc() -> Document {
    Document::new(DocId(1), sample(), HistoryLimits::default())
}

#[test]
fn undo_redo_and_revisions() {
    let mut d = doc();
    let r0 = d.revision();
    d.dispatch(set_name("Eins")).unwrap();
    d.dispatch(set_name("Zwei")).unwrap();
    assert_eq!(d.job().meta.name, "Zwei");
    assert!(d.revision() > r0);
    d.undo().unwrap().unwrap();
    assert_eq!(d.job().meta.name, "Eins");
    d.undo().unwrap().unwrap();
    assert_eq!(d.job().meta.name, "Muster");
    assert_eq!(d.undo().unwrap(), None);
    d.redo().unwrap().unwrap();
    assert_eq!(d.job().meta.name, "Eins");
    // Working on after undo discards the redo steps.
    d.dispatch(set_name("Drei")).unwrap();
    assert_eq!(d.redo().unwrap(), None);
    assert_eq!(d.history().len(), 2);
    d.goto(0).unwrap().unwrap();
    assert_eq!(d.job().meta.name, "Muster");
    let items = d.history().items();
    assert_eq!(items[1].label.key, "history-set-property");
    assert_eq!(items[1].label.args["value"], "Drei");
}

#[test]
fn a_gesture_is_one_step_and_can_be_cancelled() {
    let mut d = doc();
    d.begin_tx(None).unwrap();
    for i in 0..10 {
        d.dispatch(set_name(&format!("Ziehen {i}"))).unwrap();
    }
    assert_eq!(d.job().meta.name, "Ziehen 9");
    assert!(matches!(d.undo(), Err(SessionError::TxOpen)));
    d.commit_tx().unwrap();
    assert_eq!(d.history().len(), 1);
    d.undo().unwrap();
    assert_eq!(d.job().meta.name, "Muster");

    d.begin_tx(None).unwrap();
    d.dispatch(set_name("weg")).unwrap();
    let changes = d.cancel_tx().unwrap();
    assert!(changes.meta);
    assert_eq!(d.job().meta.name, "Muster");
    assert_eq!(d.history().len(), 1);
    assert!(matches!(d.commit_tx(), Err(SessionError::NoTx)));
}

#[test]
fn a_gesture_without_net_change_leaves_a_saved_document_clean() {
    let dir = scratch("gesture-clean");
    let path = dir.join("auftrag.spork");
    fs::write(&path, fixture()).unwrap();
    let lock = LockInfo {
        user: "test".into(),
        host: "ci".into(),
        pid: 1,
        since: 0,
    };
    let mut d = Document::open(
        DocId(1),
        &path,
        OpenMode::Exclusive,
        &lock,
        HistoryLimits::default(),
    )
    .unwrap()
    .document;
    let name = d.job().meta.name.clone();
    assert!(!d.is_dirty());
    d.begin_tx(None).unwrap();
    d.dispatch(set_name("Ziehen")).unwrap();
    d.dispatch(set_name(&name)).unwrap();
    d.commit_tx().unwrap();
    assert!(d.history().is_empty());
    assert!(!d.is_dirty());
}

#[test]
fn a_read_only_document_takes_no_changes_until_saved_as() {
    let dir = scratch("read-only");
    let path = dir.join("auftrag.spork");
    fs::write(&path, fixture()).unwrap();
    let lock = LockInfo {
        user: "test".into(),
        host: "ci".into(),
        pid: 1,
        since: 0,
    };
    let mut d = Document::open(
        DocId(1),
        &path,
        OpenMode::ReadOnly,
        &lock,
        HistoryLimits::default(),
    )
    .unwrap()
    .document;
    let name = d.job().meta.name.clone();
    assert!(d.read_only());
    assert!(matches!(
        d.dispatch(set_name("x")),
        Err(SessionError::ReadOnly)
    ));
    assert!(matches!(d.begin_tx(None), Err(SessionError::ReadOnly)));
    assert!(matches!(
        d.replace_last(vec![set_name("x")]),
        Err(SessionError::ReadOnly)
    ));
    assert!(matches!(d.undo(), Err(SessionError::ReadOnly)));
    assert!(matches!(d.redo(), Err(SessionError::ReadOnly)));
    assert!(matches!(d.goto(0), Err(SessionError::ReadOnly)));
    assert_eq!(d.job().meta.name, name);
    assert!(d.history().is_empty());

    let copy = dir.join("kopie.spork");
    d.save_as(&copy, &Library::builtin(), &lock).unwrap();
    assert!(!d.read_only());
    d.dispatch(set_name("Kopie")).unwrap();
    assert_eq!(d.job().meta.name, "Kopie");
}

#[test]
fn the_last_step_can_be_changed_in_place() {
    let mut d = doc();
    d.dispatch(set_name("erster Wert")).unwrap();
    d.replace_last(vec![set_name("korrigiert")]).unwrap();
    assert_eq!(d.history().len(), 1);
    assert_eq!(d.job().meta.name, "korrigiert");
    d.undo().unwrap();
    assert_eq!(d.job().meta.name, "Muster");
    assert!(matches!(
        d.replace_last(vec![set_name("x")]),
        Err(SessionError::NoLastStep)
    ));
}

#[test]
fn the_last_step_changed_in_place_keeps_the_name_it_is_given() {
    let mut d = doc();
    d.begin_tx(Some(spork_session::Label::new("history-quickstart")))
        .unwrap();
    d.dispatch(set_name("erster Wert")).unwrap();
    d.commit_tx().unwrap();
    d.replace_last_named(
        vec![set_name("korrigiert")],
        Some(spork_session::Label::new("history-quickstart")),
    )
    .unwrap();
    let items = d.history().items();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label.key, "history-quickstart");
    assert_eq!(d.job().meta.name, "korrigiert");
    // Without a name the step takes the one of its last command, as before.
    d.replace_last(vec![set_name("wieder")]).unwrap();
    assert_eq!(d.history().items()[0].label, set_name("wieder").label());
}

#[test]
fn failed_commands_change_nothing() {
    let mut d = doc();
    let before = d.job().clone();
    let r = d.revision();
    let bad = [
        Command::SetProperty {
            path: PropertyPath {
                target: EntityPath::Page { id: id(20) },
                pointer: "/id".into(),
            },
            value: json!(Uuid::from_u128(99).to_string()),
        },
        Command::SetProperty {
            path: PropertyPath {
                target: EntityPath::Layout { id: id(50) },
                pointer: "/generator/rows".into(),
            },
            value: json!("viele"),
        },
        Command::SetProperty {
            path: PropertyPath {
                target: EntityPath::Job,
                pointer: "/pages".into(),
            },
            value: json!([]),
        },
        Command::SetProperty {
            path: PropertyPath {
                target: EntityPath::Product { id: id(30) },
                pointer: "/parts".into(),
            },
            value: json!([]),
        },
        Command::RemovePages { ids: vec![id(99)] },
        Command::AddLayout {
            layout: Box::new(nup(50, "doppelt", 40)),
            at: None,
        },
    ];
    for command in bad {
        assert!(d.dispatch(command.clone()).is_err(), "{command:?}");
    }
    assert!(Arc::ptr_eq(d.job(), &before));
    assert_eq!(d.revision(), r);
    assert!(d.history().is_empty());
}

#[test]
fn set_property_follows_the_file_format() {
    let mut d = doc();
    d.dispatch(Command::SetProperty {
        path: PropertyPath {
            target: EntityPath::Layout { id: id(50) },
            pointer: "/sheet/gripper".into(),
        },
        value: json!("12mm"),
    })
    .unwrap();
    assert_eq!(d.job().layouts[0].sheet.gripper, Length::mm(12.0));
    let err = Command::SetProperty {
        path: PropertyPath {
            target: EntityPath::Layout { id: id(50) },
            pointer: "/sheet/gripper".into(),
        },
        value: json!("12 Meilen"),
    }
    .apply(&mut sample())
    .unwrap_err();
    assert!(matches!(err, CommandError::InvalidValue { .. }));
}

fn set_job(pointer: &str, value: serde_json::Value) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target: EntityPath::Job,
            pointer: pointer.into(),
        },
        value,
    }
}

#[test]
fn set_property_sets_and_clears_the_data_source() {
    let mut d = doc();
    let changes = d
        .dispatch(set_job(
            "/data",
            json!({"path_abs": "/daten/tickets.csv", "format": {"kind": "delimited"}}),
        ))
        .unwrap();
    assert!(changes.settings);
    assert!(changes.affects(&Slice::Records {
        start: 0,
        count: 10
    }));
    assert!(changes.affects(&Slice::Job));
    assert!(!changes.affects(&Slice::Layout { id: id(50) }));
    assert!(!changes.affects(&Slice::Stats), "follows imposed_changed");
    assert_eq!(
        d.job().data.as_ref().unwrap().path_abs,
        "/daten/tickets.csv"
    );
    d.dispatch(set_job("/data/first", json!(3))).unwrap();
    assert_eq!(d.job().data.as_ref().unwrap().first, 3);
    let err = d
        .dispatch(set_job("/data/first", json!("drei")))
        .unwrap_err();
    assert!(
        matches!(
            err,
            SessionError::Command(CommandError::InvalidValue { .. })
        ),
        "{err:?}"
    );
    d.dispatch(set_job("/data", json!(null))).unwrap();
    assert!(d.job().data.is_none());
    d.undo().unwrap();
    assert_eq!(d.job().data.as_ref().unwrap().first, 3);
}

#[test]
fn set_property_edits_copies_of_library_assets() {
    let mut d = doc();
    let paper = json!({
        "id": "job.paper-1",
        "name": "Kopie",
        "grain": "long",
        "weight_gsm": 135.0,
        "thickness": {"kind": "volume", "factor": 0.95},
        "coating": "coated"
    });
    let changes = d
        .dispatch(set_job("/overrides/papers/job.paper-1", paper.clone()))
        .unwrap();
    assert!(changes.settings);
    let key = AssetId::new("job.paper-1").unwrap();
    assert_eq!(d.job().overrides.papers[&key].name, "Kopie");
    d.dispatch(set_job(
        "/overrides/papers/job.paper-1/weight_gsm",
        json!(150.0),
    ))
    .unwrap();
    assert_eq!(d.job().overrides.papers[&key].weight_gsm, 150.0);

    // A copy must sit under its own id, and the kinds are fixed.
    let elsewhere = d.dispatch(set_job("/overrides/papers/job.paper-2", paper.clone()));
    assert!(
        matches!(
            elsewhere,
            Err(SessionError::Command(CommandError::InvalidValue { .. }))
        ),
        "{elsewhere:?}"
    );
    let renamed = d.dispatch(set_job("/overrides/papers/job.paper-1/id", json!("job.x")));
    assert!(renamed.is_err(), "{renamed:?}");
    let kind = d.dispatch(set_job("/overrides/paperz/job.paper-1", paper));
    assert!(kind.is_err(), "{kind:?}");
    let missing = d.dispatch(set_job("/overrides/papers/job.paper-9", json!(null)));
    assert!(
        matches!(
            missing,
            Err(SessionError::Command(CommandError::NotFound(_)))
        ),
        "{missing:?}"
    );

    d.dispatch(set_job("/overrides/papers/job.paper-1", json!(null)))
        .unwrap();
    assert!(d.job().overrides.papers.is_empty());
    d.undo().unwrap();
    assert_eq!(d.job().overrides.papers[&key].weight_gsm, 150.0);
    assert!(validate(d.job()).is_empty(), "{:?}", validate(d.job()));
}

#[test]
fn removing_cleans_references_and_the_view() {
    let mut d = doc();
    let mut view = d.view().clone();
    view.selection = vec![
        SelectionItem::Page { id: id(22) },
        SelectionItem::Page { id: id(20) },
        SelectionItem::Layout { id: id(51) },
    ];
    view.active_layout = Some(id(51));
    d.set_view(view);
    d.dispatch(Command::RemoveSource { id: id(11) }).unwrap();
    let job = d.job();
    assert_eq!(job.pages.len(), 2);
    assert!(job.products[1].parts[0].pages.is_empty());
    let changes = d.dispatch(Command::RemoveProduct { id: id(31) }).unwrap();
    assert!(changes.products);
    assert!(changes.layouts.contains(&id(51)), "layout B lost its part");
    assert!(d.job().layouts[1].parts.is_empty());
    d.dispatch(Command::RemoveLayout { id: id(51) }).unwrap();
    assert_eq!(d.view().selection, vec![SelectionItem::Page { id: id(20) }]);
    assert_eq!(d.view().active_layout, Some(id::<LayoutId>(50)));
}

#[test]
fn removing_pages_clears_cover_and_back_references() {
    let mut job = sample();
    // Part 40 is a cover from a spread of pages 22 (outside) and 23 (inside).
    job.products[0].parts[0].cover = Some(
        serde_json::from_value(json!({
            "source": {"kind": "spread", "outside": Uuid::from_u128(22), "inside": Uuid::from_u128(23)},
            "flaps": {"front": "80mm", "back": "80mm"}
        }))
        .unwrap(),
    );
    // Layout 51 repeats one page with page 21 on every back slot.
    job.layouts[1].generator = serde_json::from_value(json!({
        "kind": "step_repeat",
        "slot_size": {"w": "148mm", "h": "210mm"},
        "back": {"kind": "same_page", "page": Uuid::from_u128(21)}
    }))
    .unwrap();
    assert!(validate(&job).is_empty(), "{:?}", validate(&job));
    let mut d = Document::new(DocId(1), job, HistoryLimits::default());

    d.dispatch(Command::RemovePages {
        ids: vec![id(23), id(21)],
    })
    .unwrap();
    let cover = d.job().products[0].parts[0].cover.clone().unwrap();
    assert!(matches!(
        cover.source,
        CoverSource::Spread { inside: None, .. }
    ));
    assert!(matches!(
        &d.job().layouts[1].generator,
        Generator::StepRepeat {
            back: BackPattern::None,
            ..
        }
    ));
    d.dispatch(Command::RemoveSource { id: id(11) }).unwrap();
    let cover = d.job().products[0].parts[0].cover.clone().unwrap();
    assert_eq!(cover.source, CoverSource::SinglePages);
    assert!(cover.flaps.is_some());
    assert!(validate(d.job()).is_empty(), "{:?}", validate(d.job()));
}

/// Every removal command, on every entity of the full sample job, leaves no reference that
/// points nowhere.
#[test]
fn no_removal_leaves_a_dangling_reference() {
    let job = spork_model::load_job(&fixture()).unwrap().doc;
    let dangling = |job: &Job| -> Vec<String> {
        validate(job)
            .into_iter()
            .filter(|i| i.code == IssueCode::UnknownReference)
            .map(|i| format!("{:?} {:?}", i.location, i.args))
            .collect()
    };
    assert!(dangling(&job).is_empty(), "{:?}", dangling(&job));

    let mut commands = Vec::new();
    commands.extend(
        job.sources
            .iter()
            .map(|s| Command::RemoveSource { id: s.id }),
    );
    commands.extend(
        job.pages
            .iter()
            .map(|p| Command::RemovePages { ids: vec![p.id] }),
    );
    for product in &job.products {
        commands.push(Command::RemoveProduct { id: product.id });
        commands.extend(
            product
                .parts
                .iter()
                .map(|p| Command::RemovePart { id: p.id }),
        );
    }
    for layout in &job.layouts {
        commands.push(Command::RemoveLayout { id: layout.id });
        commands.extend(layout.marks.iter().map(|m| Command::RemoveMark {
            layout: layout.id,
            id: m.id,
        }));
    }
    assert!(commands.len() > 50, "the sample covers every kind");
    for command in commands {
        let mut d = Document::new(DocId(1), job.clone(), HistoryLimits::default());
        d.dispatch(command.clone()).unwrap();
        let left = dangling(d.job());
        assert!(left.is_empty(), "{command:?}: {left:?}");
    }
}

#[test]
fn pages_are_inserted_into_parts_in_order() {
    let mut d = doc();
    d.dispatch(Command::AddPages {
        pages: vec![page(24, 10, 0), page(25, 10, 1)],
        part: Some(id(40)),
        at: Some(1),
    })
    .unwrap();
    let order: Vec<PageId> = d.job().products[0].parts[0].pages.iter().copied().collect();
    assert_eq!(order, [id(20), id(24), id(25), id(21)]);
    d.dispatch(Command::SetPartPages {
        part: id(40),
        pages: vec![id(21), id(20)],
    })
    .unwrap();
    assert_eq!(d.job().products[0].parts[0].pages.len(), 2);
    let err = d.dispatch(Command::AddPages {
        pages: vec![page(26, 10, 0), page(26, 10, 0)],
        part: None,
        at: None,
    });
    assert!(err.is_err());
}

#[test]
fn changes_name_what_changed() {
    let a = sample();
    let mut b = a.clone();
    assert!(Changes::between(&a, &b).is_empty());
    b.pages[1].label = Some("ii".into());
    b.layouts[0].name = "neu".into();
    let c = Changes::between(&a, &b);
    assert_eq!(c.pages, vec![id::<PageId>(21)]);
    assert_eq!(c.layouts, vec![id::<LayoutId>(50)]);
    assert!(!c.page_order && !c.meta && !c.products);
    let mut d = a.clone();
    let first = d.layouts.remove(0);
    d.layouts.push_back(first);
    let c = Changes::between(&a, &d);
    assert!(c.layout_order);
    assert!(c.layouts.is_empty());
}

#[test]
fn layout_keys_follow_their_inputs() {
    let job = sample();
    let a = layout_key(&job, id(50)).unwrap();
    let b = layout_key(&job, id(51)).unwrap();
    assert_ne!(a, b);
    assert_eq!(layout_key(&job.clone(), id(50)), Some(a));
    assert_eq!(layout_key(&job, id(99)), None);

    // A page of the other layout's part changes: layout A stays.
    let mut other = job.clone();
    other.pages[2].label = Some("x".into());
    assert_eq!(layout_key(&other, id(50)), Some(a));
    assert_ne!(layout_key(&other, id(51)), Some(b));

    // A page of its own part, its source or the job name: layout A changes.
    let mut own = job.clone();
    own.pages[0].label = Some("x".into());
    assert_ne!(layout_key(&own, id(50)), Some(a));
    let mut src = job.clone();
    src.sources[0].sha256 = "f".repeat(64);
    assert_ne!(layout_key(&src, id(50)), Some(a));
    let mut meta = job.clone();
    meta.meta.name = "anders".into();
    assert_ne!(layout_key(&meta, id(50)), Some(a));

    // Guides do not change the result.
    let mut guided = job;
    guided.layouts[0].guides.push(Guide {
        orientation: GuideOrientation::Vertical,
        position: Length::mm(20.0),
        locked: false,
    });
    assert_eq!(guided.layouts[0].id, id(50));
    assert_eq!(layout_key(&guided, id(50)), Some(a));
}

#[test]
fn layout_keys_follow_pages_named_directly() {
    // A manual layout without parts shows page 22 of the other product.
    let mut job = sample();
    let generator: Generator = serde_json::from_value(json!({
        "kind": "manual",
        "slots": [{
            "id": "00000000-0000-4000-8000-000000000060",
            "trim_rect": {"x0": "0mm", "y0": "0mm", "x1": "100mm", "y1": "100mm"},
            "content": {"kind": "page", "page": Uuid::from_u128(22)}
        }]
    }))
    .unwrap();
    job.layouts
        .push_back(Layout::new(id(52), "Frei", generator));
    let key = layout_key(&job, id(52)).unwrap();

    let mut adjusted = job.clone();
    adjusted.pages[2].label = Some("x".into());
    assert_ne!(layout_key(&adjusted, id(52)), Some(key));
    let mut src = job.clone();
    src.sources[1].sha256 = "f".repeat(64);
    assert_ne!(layout_key(&src, id(52)), Some(key));
    let mut unrelated = job;
    unrelated.pages[0].label = Some("x".into());
    assert_eq!(layout_key(&unrelated, id(52)), Some(key));
}

/// In the full sample job, a layout key changes exactly when a page or source changes that
/// the layout or the parts it places mention.
#[test]
fn layout_keys_depend_on_exactly_the_pages_they_mention() {
    let job = spork_model::load_job(&fixture()).unwrap().doc;
    // The same job with cover spreads only in the page pool, not in their part's page list.
    let mut spreads_apart = job.clone();
    let mut moved = 0;
    for product in &mut spreads_apart.products {
        for part in &mut product.parts {
            if let Some(cover) = &part.cover
                && let CoverSource::Spread { outside, inside } = cover.source
            {
                let before = part.pages.len();
                part.pages.retain(|p| *p != outside && Some(*p) != inside);
                moved += before - part.pages.len();
            }
        }
    }
    assert!(moved > 0, "the sample has a cover spread in a part's pages");
    keys_follow_mentioned_pages(&job);
    keys_follow_mentioned_pages(&spreads_apart);
}

fn keys_follow_mentioned_pages(job: &Job) {
    for layout in &job.layouts {
        let mut placed: Vec<PartId> = layout.parts.clone();
        if let Generator::Gang { items, .. } = &layout.generator {
            for item in items {
                let product = job.products.iter().find(|p| p.id == item.product).unwrap();
                placed.extend(product.parts.iter().map(|p| p.id));
            }
        }
        let mut text = serde_json::to_string(layout).unwrap();
        for part in &placed {
            text += &serde_json::to_string(job.part(*part).unwrap().1).unwrap();
        }
        let key = layout_key(job, layout.id).unwrap();
        for (i, page) in job.pages.iter().enumerate() {
            let mentioned = text.contains(&page.id.to_string());
            let mut changed = job.clone();
            changed.pages[i].label = Some("geändert".into());
            assert_eq!(
                layout_key(&changed, layout.id) != Some(key),
                mentioned,
                "layout {:?}, page {}",
                layout.name,
                page.id
            );
            if let PageKind::Content { source, .. } = page.kind
                && mentioned
            {
                let mut changed = job.clone();
                let s = changed.sources.iter().position(|s| s.id == source).unwrap();
                changed.sources[s].sha256 = "e".repeat(64);
                assert_ne!(layout_key(&changed, layout.id), Some(key));
            }
        }
    }
}

#[test]
fn memory_limit_drops_the_oldest_steps() {
    let limits = HistoryLimits {
        max_bytes: 40 * 1024,
        max_steps: None,
    };
    let mut d = Document::new(DocId(1), sample(), limits);
    for i in 0..5 {
        d.dispatch(set_name(&format!("{i}"))).unwrap();
    }
    assert_eq!(d.history().len(), 2);
    assert_eq!(d.history().dropped(), 3);
    assert!(d.history().estimated_bytes() <= 40 * 1024);
    d.goto(0).unwrap();
    assert_eq!(d.job().meta.name, "2");
    let limits = HistoryLimits {
        max_bytes: usize::MAX,
        max_steps: Some(3),
    };
    let mut d = Document::new(DocId(1), sample(), limits);
    for i in 0..5 {
        d.dispatch(set_name(&format!("{i}"))).unwrap();
    }
    assert_eq!(d.history().len(), 3);
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("spork-session")
        .join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn fixture() -> String {
    fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../spork-model/tests/data/v1/job-full.spork"),
    )
    .unwrap()
}

fn session() -> Session {
    Session::new(
        Arc::new(Library::builtin()),
        Identity {
            user: "test".into(),
            host: "ci".into(),
        },
    )
    .with_id_gen(SeededIdGen::new("session-test", b""))
}

fn opened(r: Response) -> DocId {
    match r {
        Response::Opened { doc, .. } => doc,
        other => panic!("{other:?}"),
    }
}

#[test]
fn files_are_locked_saved_atomically_and_watched() {
    let dir = scratch("files");
    let path = dir.join("auftrag.spork");
    fs::write(&path, fixture()).unwrap();
    let path_text = path.display().to_string();

    let mut s = session();
    let doc = opened(
        s.handle(Request::Open {
            path: path_text.clone(),
            read_only: false,
            take_over_lock: false,
            unpack_to: None,
        })
        .unwrap(),
    );
    assert!(dir.join(".auftrag.spork.lock").exists());
    assert!(!s.document(doc).unwrap().is_dirty());

    // A second session finds the lock and who holds it.
    let mut other = session();
    let err = other
        .handle(Request::Open {
            path: path_text.clone(),
            read_only: false,
            take_over_lock: false,
            unpack_to: None,
        })
        .unwrap_err();
    assert_eq!(err.code, "locked");
    assert_eq!(err.holder.unwrap().user, "test");
    let ro = opened(
        other
            .handle(Request::Open {
                path: path_text.clone(),
                read_only: true,
                take_over_lock: false,
                unpack_to: None,
            })
            .unwrap(),
    );
    let err = other
        .handle(Request::Save {
            doc: ro,
            force: false,
        })
        .unwrap_err();
    assert_eq!(err.code, "read-only");

    // Saving embeds exactly the presets the job uses; the rest of the job is unchanged.
    s.handle(Request::Dispatch {
        doc,
        command: set_name("Broschüre Frühjahr"),
        if_revision: None,
    })
    .unwrap();
    s.handle(Request::Save { doc, force: false }).unwrap();
    assert!(!dir.join(".auftrag.spork.tmp").exists());
    let saved = fs::read_to_string(&path).unwrap();
    let reloaded = spork_model::load_job(&saved).unwrap().doc;
    let original = spork_model::load_job(&fixture()).unwrap().doc;
    let embedded = reloaded.overrides.refs();
    assert!(!embedded.is_empty());
    assert!(embedded.is_subset(&original.overrides.refs()));
    assert!(
        embedded.len() < original.overrides.refs().len(),
        "unused snapshots are dropped"
    );
    let mut a = reloaded.clone();
    let mut b = original;
    a.overrides = Default::default();
    b.overrides = Default::default();
    assert_eq!(a, b);
    // Saving again without changes writes the same bytes.
    s.handle(Request::Save { doc, force: false }).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), saved);
    assert!(!s.document(doc).unwrap().is_dirty());

    // Another program changes the file: saving needs force.
    fs::write(&path, fixture().replace("Broschüre", "Heft")).unwrap();
    assert!(s.document(doc).unwrap().changed_on_disk().unwrap());
    let err = s.handle(Request::Save { doc, force: false }).unwrap_err();
    assert_eq!(err.code, "changed-on-disk");
    s.handle(Request::Save { doc, force: true }).unwrap();

    // Closing with unsaved changes needs discard; closing releases the lock.
    s.handle(Request::Dispatch {
        doc,
        command: set_name("geändert"),
        if_revision: None,
    })
    .unwrap();
    assert_eq!(
        s.handle(Request::Close {
            doc,
            discard: false
        })
        .unwrap_err()
        .code,
        "unsaved"
    );
    s.handle(Request::Close { doc, discard: true }).unwrap();
    assert!(!dir.join(".auftrag.spork.lock").exists());
}

#[test]
fn a_taken_over_lock_survives_its_old_holder() {
    let dir = scratch("takeover");
    let path = dir.join("auftrag.spork");
    fs::write(&path, fixture()).unwrap();
    let info = |user: &str| LockInfo {
        user: user.into(),
        host: "ci".into(),
        pid: 1,
        since: 0,
    };
    let first = JobLock::acquire(&path, &info("a")).unwrap();
    let second = JobLock::take_over(&path, &info("b")).unwrap();
    drop(first);
    assert_eq!(JobLock::holder(&path), Some(Some(info("b"))));
    drop(second);
    assert_eq!(JobLock::holder(&path), None);
}

#[test]
fn a_failed_save_as_keeps_the_old_file_and_lock() {
    let dir = scratch("save-as-fails");
    let path = dir.join("auftrag.spork");
    fs::write(&path, fixture()).unwrap();
    // A folder where the new file should go: the lock can be taken, the file not written.
    let blocked = dir.join("ordner.spork");
    fs::create_dir_all(blocked.join("inhalt")).unwrap();

    let mut s = session();
    let doc = opened(
        s.handle(Request::Open {
            path: path.display().to_string(),
            read_only: false,
            take_over_lock: false,
            unpack_to: None,
        })
        .unwrap(),
    );
    s.handle(Request::Dispatch {
        doc,
        command: set_name("neu"),
        if_revision: None,
    })
    .unwrap();
    let err = s
        .handle(Request::SaveAs {
            doc,
            path: blocked.display().to_string(),
        })
        .unwrap_err();
    assert_eq!(err.code, "io");
    let d = s.document(doc).unwrap();
    assert_eq!(d.path(), Some(path.as_path()));
    assert!(d.is_dirty());
    assert!(dir.join(".auftrag.spork.lock").exists());
    assert!(!dir.join(".ordner.spork.lock").exists());

    // Saving to the old file still works.
    s.handle(Request::Save { doc, force: false }).unwrap();
    assert!(!s.document(doc).unwrap().is_dirty());
}

#[test]
fn saved_presets_stay_when_the_library_changes() {
    let dir = scratch("pinned");
    let user = dir.join("bibliothek");
    let paper = |name: &str| -> Asset {
        serde_json::from_value(json!({"paper": {
            "id": "paper.haus", "name": name, "weight_gsm": 90.0,
            "thickness": {"kind": "volume", "factor": 1.0}
        }}))
        .unwrap()
    };
    let dirs = LibraryDirs {
        team: Vec::new(),
        user: Some(user),
    };
    let mut library = Library::load(&dirs);
    library.save(paper("alt"), Layer::User).unwrap();

    let mut s = session();
    s.set_library(Arc::new(library.clone()));
    let doc = opened(
        s.handle(Request::New {
            name: "Auftrag".into(),
        })
        .unwrap(),
    );
    let mut job = sample();
    job.id = s.document(doc).unwrap().job().id;
    job.products[0].parts[0].paper = Some(AssetId::new("paper.haus").unwrap());
    s.handle(Request::Dispatch {
        doc,
        command: Command::ReplaceJob { job: Box::new(job) },
        if_revision: None,
    })
    .unwrap();
    let path = dir.join("auftrag.spork");
    s.handle(Request::SaveAs {
        doc,
        path: path.display().to_string(),
    })
    .unwrap();
    let haus = AssetRef::new(AssetKind::Paper, AssetId::new("paper.haus").unwrap());
    let name_in = |job: &Job| job.overrides.get(&haus).map(|a| a.name().to_owned());
    assert_eq!(name_in(s.document(doc).unwrap().job()), Some("alt".into()));
    assert!(!s.document(doc).unwrap().is_dirty());
    s.take_events();

    // The library changes: the open job and the next save keep the saved version.
    library.save(paper("neu"), Layer::User).unwrap();
    s.set_library(Arc::new(library));
    s.handle(Request::Undo { doc }).unwrap();
    s.handle(Request::Redo { doc }).unwrap();
    assert_eq!(name_in(s.document(doc).unwrap().job()), Some("alt".into()));
    assert!(!s.document(doc).unwrap().is_dirty());
    s.handle(Request::Save { doc, force: false }).unwrap();
    let saved = spork_model::load_job(&fs::read_to_string(&path).unwrap())
        .unwrap()
        .doc;
    assert_eq!(name_in(&saved), Some("alt".into()));
    assert_eq!(name_in(s.document(doc).unwrap().job()), Some("alt".into()));
}

#[test]
fn requests_and_events_round_trip_as_json() {
    let mut s = session();
    let doc = opened(s.handle(Request::New { name: "Neu".into() }).unwrap());
    let request: Request = serde_json::from_value(json!({
        "method": "dispatch",
        "params": {"doc": doc, "command": {
            "op": "set_property",
            "path": {"target": {"kind": "job"}, "pointer": "/meta/customer"},
            "value": "Beispiel GmbH"
        }}
    }))
    .unwrap();
    let Response::Done { revision } = s.handle(request).unwrap() else {
        panic!("expected done");
    };
    let events = s.take_events();
    assert!(matches!(events[0], Event::DocumentOpened { .. }));
    let Event::JobChanged {
        revision: r,
        changes,
        ..
    } = &events[1]
    else {
        panic!("{events:?}");
    };
    assert_eq!(*r, revision);
    assert!(changes.meta);
    let text = serde_json::to_string(&events[1]).unwrap();
    assert_eq!(serde_json::from_str::<Event>(&text).unwrap(), events[1]);

    let Response::Slice {
        data: SliceData::Meta { meta },
        ..
    } = s
        .handle(Request::GetSlice {
            doc,
            slice: Slice::Meta,
        })
        .unwrap()
    else {
        panic!("expected meta");
    };
    assert_eq!(meta.customer, "Beispiel GmbH");
    s.handle(Request::Undo { doc }).unwrap();
    let err = s.handle(Request::Undo { doc: DocId(99) }).unwrap_err();
    assert_eq!(err.code, "no-such-document");
    let text = serde_json::to_string(&Request::ListDocuments).unwrap();
    assert_eq!(text, r#"{"method":"list_documents"}"#);
}

#[test]
fn every_label_and_error_has_a_text() {
    let i18n = I18n::new();
    for key in LABEL_KEYS {
        for lang in [Lang::De, Lang::En] {
            assert!(i18n.has(lang, key), "{lang}: {key}");
        }
    }
    let errors = [
        SessionError::NoSuchDocument(DocId(1)),
        SessionError::Command(CommandError::IdImmutable),
        SessionError::TxOpen,
        SessionError::NoTx,
        SessionError::NoLastStep,
        SessionError::ReadOnly,
        SessionError::NoPath,
        SessionError::ChangedOnDisk { path: "x".into() },
        SessionError::Unsaved,
        SessionError::Lock(spork_session::LockError::Locked(None)),
        SessionError::Stale {
            expected: 1,
            actual: 2,
        },
        SessionError::NoSuchSheet {
            layout: LayoutId(Uuid::nil()),
            index: 0,
        },
        SessionError::NoAnalysis(id(1)),
        SessionError::NoSuchAsset("paper.x".into()),
        SessionError::Busy,
        SessionError::NoSuchTask(1),
        SessionError::NoWorkers,
        SessionError::NoData,
        SessionError::Template("x".into()),
        SessionError::Library(SaveError::NameTaken { path: "x".into() }),
        SessionError::Library(SaveError::ReadOnly(Layer::Builtin)),
        SessionError::Registration(RegistrationError::NoPress),
        SessionError::Registration(RegistrationError::NoSheet),
        SessionError::Registration(RegistrationError::TestSheetTooSmall),
        SessionError::Registration(RegistrationError::TooFewReadings),
        SessionError::Registration(RegistrationError::Degenerate),
    ];
    let mut codes: Vec<String> = errors.iter().map(|e| e.code().to_owned()).collect();
    // The codes of tasks and the mock session (spec `session-rpc` 12).
    codes.extend(
        [
            "worker-crashed",
            "not-recorded",
            "task-failed",
            "password-required",
        ]
        .map(str::to_owned),
    );
    for code in codes {
        let key = format!("session-error-{code}");
        assert!(
            i18n.has(Lang::De, &key) && i18n.has(Lang::En, &key),
            "{key}"
        );
    }
    let label = Command::AddPages {
        pages: vec![page(1, 2, 0)],
        part: None,
        at: None,
    }
    .label();
    let args: Vec<(&str, &str)> = label
        .args
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    assert_eq!(
        i18n.message(Lang::De, &label.key, &args),
        "1 Seite hinzugefügt"
    );
    assert_eq!(i18n.message(Lang::En, &label.key, &args), "Added 1 page");
}

#[test]
fn ids_of_new_entities() {
    let mut s = session();
    let a: SourceId = s.next_id();
    let b: PartId = s.next_id();
    assert_ne!(a.0, b.0);
    let mut live = Session::new(Arc::new(Library::builtin()), Identity::default());
    let x: PageId = live.next_id();
    assert_eq!(x.0.get_version_num(), 7);
}

#[test]
fn spreads_split_into_halves_in_reading_order() {
    let mut d = doc();
    // Page 21 of product 30 is a reader spread; product 31 reads right to left.
    let mut job = (**d.job()).clone();
    job.products[1].reading_direction = spork_model::job::ReadingDirection::Rtl;
    job.products[1].parts[0].pages.push_back(id(21));
    d.dispatch(Command::ReplaceJob { job: Box::new(job) })
        .unwrap();
    d.dispatch(Command::SplitSpreads {
        pages: vec![spork_session::SpreadSplit {
            page: id(21),
            left: id(60),
            right: id(61),
        }],
    })
    .unwrap();
    let job = d.job();
    let pool: Vec<PageId> = job.pages.iter().map(|p| p.id).collect();
    assert_eq!(pool, [id(20), id(60), id(61), id(22), id(23)]);
    let halves: Vec<_> = job.pages.iter().map(|p| p.adjust.spread_half).collect();
    use spork_model::job::SpreadHalf::{Left, Right};
    assert_eq!(halves, [None, Some(Left), Some(Right), None, None]);
    let parts: Vec<Vec<PageId>> = job
        .products
        .iter()
        .map(|p| p.parts[0].pages.iter().copied().collect())
        .collect();
    assert_eq!(
        parts,
        [
            vec![id(20), id(60), id(61)],
            vec![id(22), id(23), id(61), id(60)]
        ]
    );
    // Both halves stand in two parts here, as the spread did; nothing else is wrong.
    let found = validate(job);
    assert!(
        found
            .iter()
            .all(|i| i.code == IssueCode::PageInSeveralParts),
        "{found:?}"
    );
    // A half cannot be split again, and new ids must be free.
    let again = d.dispatch(Command::SplitSpreads {
        pages: vec![spork_session::SpreadSplit {
            page: id(60),
            left: id(62),
            right: id(63),
        }],
    });
    assert!(
        matches!(&again, Err(e) if e.to_string().contains("half")),
        "{again:?}"
    );
    let taken = d.dispatch(Command::SplitSpreads {
        pages: vec![spork_session::SpreadSplit {
            page: id(20),
            left: id(22),
            right: id(64),
        }],
    });
    assert!(taken.is_err());
    assert_eq!(d.job().pages.len(), 5);
}
