// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the tabs, their objects, the switch of the tab and the path line (`panels-core.md`
//! 5.1) and of the findings at the fields (5.2.5).

use spork_geom::Side;
use spork_model::imposed::SheetKey;
use spork_model::job::{PartKind, ProductKind};
use spork_model::layout::{SlotKey, WorkStyle};
use spork_model::{
    EntityPath, Issue, IssueCode, IssueLoc, LayoutId, PageId, PartId, Product, ProductId,
    ProductPart, PropertyPath,
};
use spork_session::{SelectionItem, SheetSummary};

use super::*;

fn id<T: From<uuid::Uuid>>(n: u128) -> T {
    T::from(uuid::Uuid::from_u128(n))
}

/// Two products: a book with a cover (pages 1 and 2) and a body (pages 3 to 5), and a flyer.
fn products() -> Vec<Product> {
    let mut book = Product::new(id(10), "Book", ProductKind::Bound);
    let mut cover = ProductPart::new(id(11), "Cover", PartKind::Cover);
    cover.pages.push_back(id(1));
    cover.pages.push_back(id(2));
    let mut body = ProductPart::new(id(12), "Body", PartKind::Body);
    for n in 3..=5 {
        body.pages.push_back(id(n));
    }
    book.parts.push_back(cover);
    book.parts.push_back(body);
    let mut flyer = Product::new(id(20), "Flyer", ProductKind::Flat);
    let mut front = ProductPart::new(id(21), "Front", PartKind::Flat);
    front.pages.push_back(id(6));
    flyer.parts.push_back(front);
    vec![book, flyer]
}

fn layout() -> LayoutId {
    id(100)
}

fn sheet(index: u32, part: Option<PartId>) -> SheetSummary {
    SheetSummary {
        id: SheetKey {
            layout: layout(),
            index,
        },
        position: index,
        part,
        index_in_part: index,
        copies: 1,
        run_length: 1,
        work_style: WorkStyle::Simplex,
        paper_rect: spork_geom::Rect::new(0.0, 0.0, 283.0, 283.0),
        plate_rect: None,
        back: false,
        yield_per_sheet: 1,
        variable: false,
        issues: [0; 3],
    }
}

fn input<'a>(
    selection: &'a [SelectionItem],
    products: &'a [Product],
    sheets: &'a [SheetSummary],
) -> Input<'a> {
    Input {
        selection,
        active_layout: Some(layout()),
        active_sheet: 0,
        active_side: Side::Front,
        products,
        sheets,
    }
}

fn names(_: LayoutId) -> Option<String> {
    Some("Layout A".to_owned())
}

#[test]
fn a_selected_part_is_the_part_and_its_product_is_the_product() {
    let products = products();
    let selection = [SelectionItem::Part { id: id(12) }];
    let objects = resolve(&input(&selection, &products, &[]));
    assert_eq!(objects.parts, vec![id::<PartId>(12)]);
    assert_eq!(objects.product, Some(id::<ProductId>(10)));
}

#[test]
fn a_selected_page_names_the_part_that_holds_it() {
    let products = products();
    let selection = [SelectionItem::Page { id: id(4) }];
    let objects = resolve(&input(&selection, &products, &[]));
    assert_eq!(objects.parts, vec![id::<PartId>(12)]);
    assert_eq!(objects.pages, vec![id::<PageId>(4)]);
    assert_eq!(objects.product, Some(id::<ProductId>(10)));
}

#[test]
fn without_a_selection_the_part_of_the_active_sheet_is_the_part() {
    let products = products();
    let sheets = [sheet(0, Some(id(21)))];
    let objects = resolve(&input(&[], &products, &sheets));
    assert_eq!(objects.parts, vec![id::<PartId>(21)]);
    assert_eq!(
        objects.product,
        Some(id::<ProductId>(20)),
        "the product of that part"
    );
}

#[test]
fn a_selected_part_beats_the_part_of_the_active_sheet() {
    let products = products();
    let sheets = [sheet(0, Some(id(21)))];
    let selection = [SelectionItem::Part { id: id(11) }];
    let objects = resolve(&input(&selection, &products, &sheets));
    assert_eq!(objects.parts, vec![id::<PartId>(11)]);
}

#[test]
fn the_product_tab_exists_from_two_products_on_and_only_with_a_product() {
    let both = products();
    let selection = [SelectionItem::Product { id: id(20) }];
    let objects = resolve(&input(&selection, &both, &[]));
    assert!(objects.enabled(Tab::Product));
    assert_eq!(objects.product, Some(id::<ProductId>(20)));

    // Nothing tells which of the two products is meant.
    let none = resolve(&input(&[], &both, &[]));
    assert!(!none.enabled(Tab::Product));

    // One product: its fields are in the job tab, the product tab is grey.
    let one = vec![both[0].clone()];
    let alone = resolve(&input(&[], &one, &[]));
    assert!(!alone.enabled(Tab::Product));
    assert_eq!(
        alone.product,
        Some(id::<ProductId>(10)),
        "the job tab shows its fields"
    );
}

#[test]
fn the_tabs_without_an_object_are_grey_and_the_job_and_output_tabs_never_are() {
    let products = products();
    let mut input = input(&[], &products, &[]);
    input.active_layout = None;
    let objects = resolve(&input);
    assert!(objects.enabled(Tab::Job));
    assert!(objects.enabled(Tab::Output));
    for tab in [
        Tab::Product,
        Tab::Part,
        Tab::Layout,
        Tab::Sheet,
        Tab::Slot,
        Tab::Page,
        Tab::Mark,
    ] {
        assert!(!objects.enabled(tab), "{tab:?}");
    }
}

#[test]
fn a_new_selection_goes_to_the_most_specific_object() {
    let slot = SelectionItem::Slot {
        layout: layout(),
        sheet: 0,
        slot: SlotKey {
            side: Side::Front,
            index: 1,
        },
    };
    let page = SelectionItem::Page { id: id(1) };
    let part = SelectionItem::Part { id: id(11) };
    let product = SelectionItem::Product { id: id(10) };
    let on_layout = SelectionItem::Layout { id: layout() };
    let mark = SelectionItem::Mark {
        layout: layout(),
        id: id(7),
    };
    assert_eq!(follow(&[on_layout, product], 2), Some(Tab::Product));
    assert_eq!(follow(&[product, part], 2), Some(Tab::Part));
    assert_eq!(follow(&[part, page], 2), Some(Tab::Page));
    assert_eq!(follow(&[page, slot], 2), Some(Tab::Slot));
    assert_eq!(follow(&[slot, mark], 2), Some(Tab::Mark));
    assert_eq!(follow(&[on_layout], 2), Some(Tab::Layout));
}

#[test]
fn a_product_with_one_product_only_shows_in_the_job_tab() {
    let product = SelectionItem::Product { id: id(10) };
    assert_eq!(follow(&[product], 1), Some(Tab::Job));
}

#[test]
fn an_empty_selection_and_one_of_sources_leave_the_tab_alone() {
    assert_eq!(follow(&[], 2), None);
    assert_eq!(
        follow(&[SelectionItem::Source { id: id(3) }], 2),
        None,
        "a source has no tab"
    );
}

#[test]
fn a_tab_that_lost_its_object_falls_back_to_the_job_tab() {
    let products = products();
    let objects = resolve(&input(&[], &products, &[]));
    assert_eq!(settle(Tab::Slot, &objects), Tab::Job);
    assert_eq!(settle(Tab::Layout, &objects), Tab::Layout);
}

fn texts(crumbs: &[Crumb]) -> Vec<String> {
    crumbs
        .iter()
        .map(|c| match &c.what {
            Link::Job => "job".to_owned(),
            Link::Product(n) => format!("product {n}"),
            Link::Part(n) => format!("part {n}"),
            Link::Layout(n) => format!("layout {n}"),
            Link::Sheet(n) => format!("sheet {n}"),
            Link::Side(Side::Front) => "front".to_owned(),
            Link::Side(Side::Back) => "back".to_owned(),
            Link::Slot(n) => format!("slot {n}"),
            Link::Page(PageLabel::InPart(n)) => format!("page {n}"),
            Link::Page(PageLabel::InPool(n)) => format!("page ({n})"),
        })
        .collect()
}

#[test]
fn the_path_runs_down_to_the_object_of_the_tab_and_the_product_needs_two() {
    let products = products();
    let sheets = [sheet(2, Some(id(12)))];
    let selection = [SelectionItem::Slot {
        layout: layout(),
        sheet: 2,
        slot: SlotKey {
            side: Side::Back,
            index: 3,
        },
    }];
    let mut inp = input(&selection, &products, &sheets);
    inp.active_sheet = 2;
    inp.active_side = Side::Back;
    let objects = resolve(&inp);
    assert_eq!(
        texts(&path(&inp, &objects, Tab::Slot, &names)),
        [
            "job",
            "product Book",
            "part Body",
            "layout Layout A",
            "sheet 3",
            "back",
            "slot 4"
        ]
    );
    assert_eq!(
        texts(&path(&inp, &objects, Tab::Part, &names)),
        ["job", "product Book", "part Body"]
    );
    assert_eq!(texts(&path(&inp, &objects, Tab::Job, &names)), ["job"]);

    // With one product the product is not a link of the path.
    let one = vec![products[0].clone()];
    let inp = Input {
        products: &one,
        ..inp
    };
    let objects = resolve(&inp);
    assert_eq!(
        texts(&path(&inp, &objects, Tab::Part, &names)),
        ["job", "part Body"]
    );
}

#[test]
fn each_link_goes_to_its_tab_and_the_side_to_none() {
    let products = products();
    let sheets = [sheet(0, Some(id(11)))];
    let inp = input(&[], &products, &sheets);
    let objects = resolve(&inp);
    let crumbs = path(&inp, &objects, Tab::Sheet, &names);
    let tabs: Vec<Option<Tab>> = crumbs.iter().map(|c| c.tab).collect();
    assert_eq!(
        tabs,
        [
            Some(Tab::Job),
            Some(Tab::Product),
            Some(Tab::Part),
            Some(Tab::Layout),
            Some(Tab::Sheet),
            None
        ]
    );
}

#[test]
fn a_page_on_its_own_stands_after_its_part_with_its_place_in_the_part() {
    let products = products();
    let selection = [SelectionItem::Page { id: id(4) }];
    let inp = input(&selection, &products, &[]);
    let objects = resolve(&inp);
    assert_eq!(
        texts(&path(&inp, &objects, Tab::Page, &names)),
        ["job", "product Book", "part Body", "page 2"]
    );
}

fn field(target: EntityPath, pointer: &str) -> IssueLoc {
    IssueLoc::Field {
        path: PropertyPath {
            target,
            pointer: pointer.to_owned(),
        },
    }
}

#[test]
fn a_finding_at_a_field_stands_under_that_field_and_one_at_the_object_names_it_in_field() {
    let product = EntityPath::Product { id: id(10) };
    let issues = [
        Issue::new(
            IssueCode::SpineWidthMismatch,
            field(product.clone(), "/spine/width"),
        ),
        Issue::new(
            IssueCode::SpineWidthChanged,
            IssueLoc::Product { id: id(10) },
        )
        .arg("field", "spine"),
        Issue::new(IssueCode::PresetChanged, IssueLoc::Product { id: id(10) }),
        Issue::new(
            IssueCode::SpineWidthMismatch,
            IssueLoc::Product { id: id(99) },
        )
        .arg("field", "spine"),
    ];
    let pointers = ["/name", "/spine", "/spine/width", "/spine/allowance"];
    let found = findings_of(&issues, &product, &pointers);
    assert_eq!(found.fields["/spine/width"].len(), 1);
    assert_eq!(
        found.fields["/spine"].len(),
        1,
        "the argument `field` is the last member of the pointer"
    );
    assert_eq!(
        found.rest.len(),
        1,
        "the finding without a field: top block"
    );
    assert!(
        found.sections.is_empty(),
        "no pointer is the prefix of several fields here"
    );
}

#[test]
fn a_finding_whose_pointer_is_the_prefix_of_several_fields_stands_at_the_section_head() {
    let part = EntityPath::Part { id: id(11) };
    let issues = [Issue::new(
        IssueCode::PresetChanged,
        field(part.clone(), "/cover"),
    )];
    let pointers = ["/name", "/cover/source", "/cover/flaps"];
    let found = findings_of(&issues, &part, &pointers);
    assert_eq!(found.sections["/cover"].len(), 1);
    assert!(found.fields.is_empty());
    assert!(found.rest.is_empty());
}

#[test]
fn a_finding_whose_pointer_is_the_prefix_of_one_field_stands_under_that_field() {
    let part = EntityPath::Part { id: id(11) };
    let issues = [Issue::new(
        IssueCode::PresetChanged,
        field(part.clone(), "/paper"),
    )];
    let found = findings_of(&issues, &part, &["/name", "/paper/thickness"]);
    assert_eq!(found.fields["/paper/thickness"].len(), 1);
}

#[test]
fn a_finding_of_an_unknown_field_goes_to_the_top_block() {
    let job = EntityPath::Job;
    let issues = [Issue::new(
        IssueCode::PresetChanged,
        field(job.clone(), "/meta/unknown"),
    )];
    let found = findings_of(&issues, &job, &["/meta/name"]);
    assert_eq!(found.rest.len(), 1);
}
