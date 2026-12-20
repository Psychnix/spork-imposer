// SPDX-License-Identifier: GPL-3.0-or-later

use spork_model::Generator;
use spork_model::job::SizeSpec;
use spork_model::layout::{BlockContent, Collect, SheetSizeSpec};

use super::*;

fn facts(pages: usize, size_pt: Option<(f64, f64)>, file: Option<&str>) -> Facts {
    Facts {
        pages: (0..pages)
            .map(|_| PageId::from(uuid::Uuid::now_v7()))
            .collect(),
        has_product: false,
        sources: 1,
        size_pt,
        first_file: file.map(str::to_owned),
        ready: true,
    }
}

fn choice(card: Card) -> Choice<'static> {
    Choice {
        doc: DocId(7),
        card,
        job_name: "Untitled",
        untitled: "Untitled",
        part_name: "Body",
        layout_name: "Signature",
        press: None,
    }
}

/// A5 in points.
const A5: (f64, f64) = (419.5, 595.3);

fn dispatched(request: &Request) -> &Command {
    match request {
        Request::Dispatch { command, .. } => command,
        other => panic!("not a dispatch: {other:?}"),
    }
}

#[test]
fn a_new_document_takes_the_smallest_free_number() {
    assert_eq!(untitled_name("Untitled", &[]), "Untitled");
    assert_eq!(untitled_name("Untitled", &["Untitled"]), "Untitled 2");
    assert_eq!(
        untitled_name("Untitled", &["Untitled", "Untitled 2"]),
        "Untitled 3"
    );
    assert_eq!(
        untitled_name("Untitled", &["Untitled", "Untitled 3"]),
        "Untitled 2"
    );
    assert_eq!(untitled_name("Untitled", &["Flyer"]), "Untitled");
}

#[test]
fn only_the_names_of_new_documents_are_untitled() {
    assert!(is_untitled("Untitled", "Untitled"));
    assert!(is_untitled("Untitled 2", "Untitled"));
    assert!(!is_untitled("Untitled 1", "Untitled"));
    assert!(!is_untitled("Untitled flyer", "Untitled"));
    assert!(!is_untitled("Flyer", "Untitled"));
}

// Spec 11.5: one test for each rule.
#[test]
fn up_to_two_small_pages_suggest_business_cards() {
    assert_eq!(
        suggested(1, Some((85.0, 55.0))),
        (Card::Cards, Hint::None),
        "rule 1"
    );
    assert_eq!(suggested(2, Some((100.0, 60.0))).0, Card::Cards);
}

#[test]
fn up_to_two_huge_pages_suggest_a_poster() {
    assert_eq!(
        suggested(1, Some((594.0, 841.0))),
        (Card::Poster, Hint::None),
        "rule 2"
    );
    assert_eq!(suggested(2, Some((420.0, 600.0))).0, Card::Poster);
}

#[test]
fn up_to_two_other_pages_suggest_cards_too() {
    assert_eq!(
        suggested(2, Some((210.0, 297.0))),
        (Card::Cards, Hint::None),
        "rule 3"
    );
    assert_eq!(suggested(1, None).0, Card::Cards);
}

#[test]
fn a_multiple_of_four_up_to_sixty_four_suggests_a_brochure() {
    assert_eq!(
        suggested(16, Some((148.0, 210.0))),
        (Card::Brochure, Hint::None),
        "rule 4"
    );
    assert_eq!(suggested(64, Some((148.0, 210.0))).0, Card::Brochure);
    assert_eq!(suggested(4, Some((148.0, 210.0))).0, Card::Brochure);
}

#[test]
fn more_than_sixty_four_pages_suggest_a_book() {
    assert_eq!(
        suggested(65, Some((148.0, 210.0))),
        (Card::Book, Hint::None),
        "rule 5"
    );
    assert_eq!(suggested(300, None).0, Card::Book);
}

#[test]
fn a_number_of_pages_that_does_not_fit_gets_blank_pages() {
    assert_eq!(
        suggested(10, Some((148.0, 210.0))),
        (Card::Brochure, Hint::BlankPages),
        "rule 6"
    );
    assert_eq!(suggested(3, None), (Card::Brochure, Hint::BlankPages));
}

#[test]
fn the_cards_that_need_more_of_the_app_cannot_be_chosen() {
    for card in [Card::Tickets, Card::Calendar, Card::Gang] {
        assert!(!card.available(), "{card:?}");
        assert!(plan(&choice(card), &facts(16, Some(A5), None)).is_none());
    }
    // The template card can be chosen and makes no product: it opens the gallery instead.
    assert!(Card::Template.chooseable(16));
    assert!(plan(&choice(Card::Template), &facts(16, Some(A5), None)).is_none());
    for card in Card::ALL.into_iter().filter(|c| c.available()) {
        assert!(card.chooseable(8) || card == Card::FoldedFlyer, "{card:?}");
    }
}

#[test]
fn the_brochure_is_one_transaction_with_the_product_and_all_pages() {
    let facts = facts(16, Some(A5), Some("catalogue"));
    let plan = plan(&choice(Card::Brochure), &facts).expect("a plan");
    let requests = &plan.requests;
    let Request::BeginTx { label, .. } = &requests[0] else {
        panic!("begins with begin_tx: {requests:?}");
    };
    assert_eq!(label.as_ref().expect("a label").key, "history-quickstart");
    assert!(matches!(
        requests.last(),
        Some(Request::CommitTx { doc }) if *doc == DocId(7)
    ));
    let Command::AddProduct { product } = dispatched(&requests[1]) else {
        panic!("add_product second: {requests:?}");
    };
    assert_eq!(product.id, plan.product);
    assert_eq!(product.kind, ProductKind::Bound);
    assert_eq!(
        product.binding,
        Binding::SaddleStitch {
            lip: Length::mm(0.0)
        }
    );
    assert_eq!(
        product.name, "catalogue",
        "an unnamed job takes the name of the first file"
    );
    let SizeSpec::Fixed { size } = product.finished_size else {
        panic!("the size is fixed: {:?}", product.finished_size);
    };
    assert!(
        ((size.w.to_pt() * 25.4 / 72.0) - 148.0).abs() < 0.2,
        "{size:?}"
    );
    assert!(
        ((size.h.to_pt() * 25.4 / 72.0) - 210.0).abs() < 0.2,
        "{size:?}"
    );
    let Command::AddPart {
        product: owner,
        part,
    } = dispatched(&requests[2])
    else {
        panic!("add_part third: {requests:?}");
    };
    assert_eq!(*owner, plan.product);
    assert_eq!(part.id, plan.part);
    assert_eq!(part.kind, PartKind::Body);
    assert_eq!(part.pages.len(), 16);
    assert_eq!(
        part.pages.iter().copied().collect::<Vec<_>>(),
        facts.pages,
        "the pages keep the order of the pool"
    );
    let Command::SetProperty { path, value } = dispatched(&requests[3]) else {
        panic!("set_property fourth: {requests:?}");
    };
    assert_eq!(path.pointer, "/mark_sets");
    assert_eq!(*value, json!(["markset.standard"]));
    assert!(plan.layout.is_none(), "the suggestions make the layout");
}

#[test]
fn a_named_job_keeps_its_name_and_an_unnamed_one_is_named_after_the_file() {
    let facts = facts(16, Some(A5), Some("catalogue"));
    let mut named = choice(Card::Brochure);
    named.job_name = "Spring catalogue";
    assert_eq!(product_name(&named, &facts), "Spring catalogue");
    let plan_named = plan(&named, &facts).expect("a plan");
    assert!(
        !plan_named.requests.iter().any(|r| matches!(
            r,
            Request::Dispatch {
                command: Command::SetProperty { path, .. },
                ..
            } if path.pointer == "/meta/name"
        )),
        "a named job is not renamed"
    );
    let unnamed = plan(&choice(Card::Brochure), &facts).expect("a plan");
    assert!(
        unnamed.requests.iter().any(|r| matches!(
            r,
            Request::Dispatch {
                command: Command::SetProperty { path, value },
                ..
            } if path.pointer == "/meta/name" && *value == json!("catalogue")
        )),
        "an unnamed job takes the name of the file"
    );
}

#[test]
fn free_placement_adds_a_manual_layout_for_the_part() {
    let facts = facts(2, Some(A5), None);
    let plan = plan(&choice(Card::FreeMount), &facts).expect("a plan");
    let layout = plan
        .requests
        .iter()
        .find_map(|r| match r {
            Request::Dispatch {
                command: Command::AddLayout { layout, .. },
                ..
            } => Some(layout),
            _ => None,
        })
        .expect("an add_layout");
    assert!(matches!(layout.generator, Generator::Manual { .. }));
    assert_eq!(Some(layout.id), plan.layout);
    assert_eq!(layout.parts, vec![plan.part]);
    // The layout comes before the commit.
    assert!(matches!(
        plan.requests.last(),
        Some(Request::CommitTx { .. })
    ));
}

#[test]
fn a_poster_adds_a_tiling_layout_with_a_fixed_sheet() {
    let plan = plan(
        &choice(Card::Poster),
        &facts(1, Some((1200.0, 1700.0)), None),
    )
    .expect("a plan");
    let layouts: Vec<_> = plan
        .requests
        .iter()
        .filter_map(|r| match r {
            Request::Dispatch {
                command: Command::AddLayout { layout, .. },
                ..
            } => Some(layout),
            _ => None,
        })
        .collect();
    assert_eq!(layouts.len(), 1);
    assert!(matches!(layouts[0].generator, Generator::Tiling { .. }));
    // The engine lays out tiles only on a sheet of a known size.
    assert!(
        matches!(layouts[0].sheet.sheet_size, SheetSizeSpec::Fixed { .. }),
        "{:?}",
        layouts[0].sheet.sheet_size
    );
}

#[test]
fn a_folded_flyer_takes_the_scheme_of_its_pages() {
    for (pages, scheme) in [
        (4, "fold.single-4"),
        (6, "fold.zigzag-6"),
        (8, "fold.gate-8"),
    ] {
        let plan = plan(&choice(Card::FoldedFlyer), &facts(pages, Some(A5), None)).expect("a plan");
        let Command::AddProduct { product } = dispatched(&plan.requests[1]) else {
            panic!("add_product second");
        };
        assert_eq!(
            product.kind,
            ProductKind::Folded {
                fold: AssetId::new(scheme).expect("an id")
            }
        );
        assert_eq!(product.binding, Binding::None);
    }
    assert!(
        plan(&choice(Card::FoldedFlyer), &facts(5, Some(A5), None)).is_none(),
        "no scheme does five pages"
    );
    assert!(!Card::FoldedFlyer.chooseable(5));
    assert!(Card::FoldedFlyer.chooseable(4));
}

#[test]
fn a_folded_flyer_adds_a_signature_layout_of_single_panels_in_the_same_transaction() {
    // The auto-planning suggests montage layouts for folded products, which take whole
    // outsides and insides; the pages of the card are single panels, so the layout is the
    // signature of the product's own fold with the open flyer as the block.
    assert_eq!(
        Card::FoldedFlyer.step3(),
        Step3::Layout(LayoutKind::Signature)
    );
    for (pages, scheme) in [
        (4, "fold.single-4"),
        (6, "fold.zigzag-6"),
        (8, "fold.gate-8"),
    ] {
        let plan = plan(&choice(Card::FoldedFlyer), &facts(pages, Some(A5), None)).expect("a plan");
        let layouts: Vec<&Layout> = plan
            .requests
            .iter()
            .filter(|r| {
                matches!(
                    r,
                    Request::Dispatch {
                        command: Command::AddLayout { .. },
                        ..
                    }
                )
            })
            .map(layout_of)
            .collect();
        assert_eq!(layouts.len(), 1, "{pages} pages");
        let Generator::Signature {
            scheme: used,
            block_content,
            ..
        } = &layouts[0].generator
        else {
            panic!("a signature: {:?}", layouts[0].generator);
        };
        assert_eq!(used.to_string(), scheme, "{pages} pages");
        assert_eq!(*block_content, BlockContent::Repeat);
        assert_eq!(plan.layout, Some(layouts[0].id));
    }
}

#[test]
fn the_mark_set_follows_the_press() {
    let offset = AssetId::new("press.offset-70x100").expect("an id");
    let digital = AssetId::new("press.digital-32x45").expect("an id");
    let other = AssetId::new("press.my-press").expect("an id");
    assert_eq!(mark_set(Card::Brochure, Some(&offset)), "markset.offset");
    assert_eq!(mark_set(Card::Cards, Some(&digital)), "markset.digital");
    assert_eq!(mark_set(Card::Cards, Some(&other)), "markset.standard");
    assert_eq!(mark_set(Card::Cards, None), "markset.standard");
    assert_eq!(
        mark_set(Card::Labels, Some(&offset)),
        "markset.cutter.generic",
        "labels are cut"
    );
}

#[test]
fn nothing_is_planned_without_pages() {
    assert!(plan(&choice(Card::Brochure), &facts(0, None, None)).is_none());
}

/// The product of `card` with a part of `pages` pages, as the session has it after step 2.
fn made(card: Card, pages: usize) -> (Product, PartId) {
    let part_id = PartId::from(uuid::Uuid::now_v7());
    let mut product = card
        .product(ProductId::from(uuid::Uuid::now_v7()), "Job", pages, None)
        .expect("a product");
    let mut part = defaults::part(card.part_kind(), part_id, "Body");
    part.pages = (0..pages)
        .map(|_| PageId::from(uuid::Uuid::now_v7()))
        .collect();
    product.parts.push_back(part);
    (product, part_id)
}

fn layout_of(request: &Request) -> &Layout {
    let Command::AddLayout { layout, .. } = dispatched(request) else {
        panic!("add_layout");
    };
    layout
}

#[test]
fn the_default_layout_is_a_signature_for_bound_and_step_and_repeat_for_flat() {
    let (product, part) = made(Card::Brochure, 16);
    let (id, request) = default_layout(
        DocId(1),
        Card::Brochure,
        part,
        Some(&product),
        None,
        "Signature",
    );
    let layout = layout_of(&request);
    assert_eq!(layout.id, id);
    assert!(matches!(layout.generator, Generator::Signature { .. }));
    let (product, part) = made(Card::Cards, 2);
    let (_, request) = default_layout(
        DocId(1),
        Card::Cards,
        part,
        Some(&product),
        None,
        "Step and repeat",
    );
    assert!(matches!(
        layout_of(&request).generator,
        Generator::StepRepeat { .. }
    ));
}

#[test]
fn the_default_layout_of_a_brochure_keeps_its_binding_and_takes_its_scheme_from_the_pages() {
    let (product, part) = made(Card::Brochure, 16);
    let (_, request) = default_layout(
        DocId(1),
        Card::Brochure,
        part,
        Some(&product),
        None,
        "Signature",
    );
    let Generator::Signature {
        collect, scheme, ..
    } = &layout_of(&request).generator
    else {
        panic!("a signature");
    };
    assert_eq!(*collect, Collect::Inserting, "saddle stitch inserts");
    assert_eq!(scheme.as_str(), "fold.cross-16");
    let (product, part) = made(Card::Book, 16);
    let (_, request) = default_layout(
        DocId(1),
        Card::Book,
        part,
        Some(&product),
        None,
        "Signature",
    );
    let Generator::Signature { collect, .. } = &layout_of(&request).generator else {
        panic!("a signature");
    };
    assert_eq!(*collect, Collect::Gathering, "a perfect bound book gathers");
}

#[test]
fn the_arrow_keys_skip_cards_that_cannot_be_chosen() {
    // Sixteen pages: the folded flyer has no scheme for them.
    assert!(!Card::FoldedFlyer.chooseable(16));
    assert_eq!(Card::neighbour(Card::Brochure, true, 16), Some(Card::Book));
    assert_eq!(Card::neighbour(Card::Book, true, 16), Some(Card::Cards));
    assert_eq!(Card::neighbour(Card::Cards, false, 16), Some(Card::Book));
    // Calendar and Gang cannot be chosen yet.
    assert_eq!(
        Card::neighbour(Card::Poster, true, 16),
        Some(Card::FreeMount)
    );
    assert_eq!(
        Card::neighbour(Card::FreeMount, true, 16),
        Some(Card::Template)
    );
    assert_eq!(Card::neighbour(Card::Template, true, 16), None);
    assert_eq!(Card::neighbour(Card::Brochure, false, 16), None);
}
