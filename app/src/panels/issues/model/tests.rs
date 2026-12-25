// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the model of the Prüfungen panel: object paths (`panels-core.md` 8.8 test 4),
//! whether a place is gone (test 6), filters and groups, and the steps of the jumps and fixes.

use spork_i18n::Lang;
use spork_model::layout::SlotKey;
use spork_model::{IssueLoc, LayoutId, MarkId, PageId, PartId, ProductId, SourceId};
use uuid::Uuid;

use super::*;

fn layout() -> LayoutId {
    LayoutId(Uuid::from_u128(0x65))
}

fn source() -> SourceId {
    SourceId(Uuid::from_u128(0x14))
}

fn page() -> PageId {
    PageId(Uuid::from_u128(0x3e8))
}

fn product() -> ProductId {
    ProductId(Uuid::from_u128(0x0b))
}

fn part() -> PartId {
    PartId(Uuid::from_u128(0xbb9))
}

fn mark() -> MarkId {
    MarkId(Uuid::from_u128(0x77))
}

/// Names as the slices of a small job give them: a book with a layout "Buch" of three sheets.
fn names() -> Names {
    Names {
        sources: Some(BTreeMap::from([(source(), "inhalt.pdf".to_owned())])),
        pages: BTreeMap::from([(
            page(),
            PageName {
                number: 3,
                source: Some(("inhalt.pdf".to_owned(), 7)),
            },
        )]),
        pool_complete: true,
        products: Some(vec![
            ProductName {
                id: product(),
                name: "Buch".to_owned(),
                parts: vec![(part(), "Inhalt".to_owned())],
            },
            ProductName {
                id: ProductId(Uuid::from_u128(0x0c)),
                name: "Flyer".to_owned(),
                parts: Vec::new(),
            },
        ]),
        layouts: Some(vec![layout()]),
        layout: BTreeMap::from([(
            layout(),
            LayoutName {
                name: "Buch".to_owned(),
                manual: false,
                marks: vec![(mark(), Some("Schnittmarke".to_owned()))],
            },
        )]),
        sheets: Some(BTreeMap::from([(layout(), 3)])),
    }
}

fn issue(code: IssueCode, location: IssueLoc) -> Issue {
    Issue {
        severity: code.default_severity(),
        code,
        args: BTreeMap::new(),
        location,
    }
}

fn slot_on_back_of_sheet_3() -> IssueLoc {
    IssueLoc::Slot {
        layout: layout(),
        sheet: 2,
        slot: SlotKey {
            side: Side::Back,
            index: 1,
        },
    }
}

#[test]
fn every_kind_of_place_has_its_object_path() {
    let texts = Texts::new(Lang::De);
    let names = names();
    let path = |location: IssueLoc| path_text(&path(&location, &names, &texts));
    assert_eq!(path(IssueLoc::Job), "Auftrag");
    assert_eq!(path(IssueLoc::Source { id: source() }), "Quelle inhalt.pdf");
    assert_eq!(
        path(IssueLoc::Page { id: page() }),
        "Seite 3 (inhalt.pdf S. 7)"
    );
    assert_eq!(path(IssueLoc::Product { id: product() }), "Buch");
    assert_eq!(path(IssueLoc::Part { id: part() }), "Buch › Inhalt");
    assert_eq!(path(IssueLoc::Layout { id: layout() }), "Buch");
    assert_eq!(
        path(IssueLoc::Sheet {
            layout: layout(),
            index: 2
        }),
        "Buch › Bogen 3"
    );
    assert_eq!(
        path(slot_on_back_of_sheet_3()),
        "Buch › Bogen 3 › Rückseite › Nutzen 2"
    );
    assert_eq!(
        path(IssueLoc::Mark {
            layout: layout(),
            id: mark()
        }),
        "Buch › Marke Schnittmarke"
    );
    let field = IssueLoc::Field {
        path: PropertyPath {
            target: EntityPath::Page { id: page() },
            pointer: "/adjust/scale".to_owned(),
        },
    };
    assert_eq!(
        path(field),
        format!(
            "Seite 3 (inhalt.pdf S. 7) › {}",
            texts.get("field-page-adjust-scale")
        )
    );
    // Without the names: the kind of the object, never an id.
    let empty = Names::default();
    assert_eq!(
        path_text(&super::path(&IssueLoc::Page { id: page() }, &empty, &texts)),
        "Seite"
    );
    assert_eq!(
        path_text(&super::path(
            &IssueLoc::Layout { id: layout() },
            &empty,
            &texts
        )),
        "Layout"
    );
}

#[test]
fn the_accessible_name_reads_severity_text_and_place() {
    let texts = Texts::new(Lang::De);
    let finding = issue(IssueCode::SlotOutsidePrintable, slot_on_back_of_sheet_3());
    let steps = path(&finding.location, &names(), &texts);
    let name = accessible_name(&finding, &steps, &texts);
    assert!(name.starts_with("Warnung: "), "{name}");
    assert!(
        name.ends_with(", Buch, Bogen 3, Rückseite, Nutzen 2"),
        "{name}"
    );
}

#[test]
fn a_place_that_is_not_in_the_job_is_gone_and_unknown_while_loading() {
    let names = names();
    assert_eq!(presence(&slot_on_back_of_sheet_3(), &names), Presence::Here);
    let beyond = IssueLoc::Sheet {
        layout: layout(),
        index: 3,
    };
    assert_eq!(presence(&beyond, &names), Presence::Gone);
    let other = IssueLoc::Layout {
        id: LayoutId(Uuid::from_u128(0x99)),
    };
    assert_eq!(presence(&other, &names), Presence::Gone);
    let missing = IssueLoc::Page {
        id: PageId(Uuid::from_u128(0x999)),
    };
    assert_eq!(presence(&missing, &names), Presence::Gone);
    let loading = Names {
        pool_complete: false,
        ..names.clone()
    };
    assert_eq!(presence(&missing, &loading), Presence::Unknown);
    assert_eq!(presence(&other, &Names::default()), Presence::Unknown);
}

#[test]
fn the_summary_counts_by_severity() {
    let texts = Texts::new(Lang::De);
    let list = [
        issue(IssueCode::SourceMissing, IssueLoc::Job),
        issue(IssueCode::BleedMissing, IssueLoc::Job),
        issue(IssueCode::BleedMissing, IssueLoc::Job),
        issue(IssueCode::BlanksAdded, IssueLoc::Job),
    ];
    assert_eq!(
        summary(counts(&list), &texts),
        "1 Fehler · 2 Warnungen · 1 Hinweis"
    );
}

#[test]
fn filters_and_groups() {
    let list = vec![
        issue(IssueCode::SourceMissing, IssueLoc::Source { id: source() }),
        issue(IssueCode::SlotOutsidePrintable, slot_on_back_of_sheet_3()),
        issue(IssueCode::BleedMissing, IssueLoc::Page { id: page() }),
        issue(IssueCode::BleedMissing, IssueLoc::Job),
    ];
    let all: Vec<usize> = (0..list.len()).collect();
    let pass = |filter: &Filter| -> Vec<usize> {
        all.iter()
            .copied()
            .filter(|&i| passes(filter, &list[i], "Anschnitt fehlt", &[]))
            .collect()
    };
    let mut filter = Filter::default();
    assert_eq!(pass(&filter), all);
    filter.severities = [false, true, false];
    assert_eq!(pass(&filter), vec![1, 2, 3]);
    filter.search = "printable".to_owned();
    assert_eq!(pass(&filter), vec![1], "the code is searched, case ignored");
    let filter = Filter {
        sheet: Some((layout(), 2)),
        ..Filter::default()
    };
    assert_eq!(pass(&filter), vec![1], "only the slot on sheet 3");

    assert_eq!(
        lines(&list, &all, Grouping::Code),
        vec![
            Line::Group {
                key: GroupKey::Code(IssueCode::SourceMissing),
                count: 1
            },
            Line::Issue(0),
            Line::Group {
                key: GroupKey::Code(IssueCode::SlotOutsidePrintable),
                count: 1
            },
            Line::Issue(1),
            Line::Group {
                key: GroupKey::Code(IssueCode::BleedMissing),
                count: 2
            },
            Line::Issue(2),
            Line::Issue(3),
        ]
    );
    assert_eq!(
        lines(&list, &[1, 3], Grouping::None),
        vec![Line::Issue(1), Line::Issue(3)]
    );
    let by_severity = lines(&list, &all, Grouping::Severity);
    assert_eq!(
        by_severity[0],
        Line::Group {
            key: GroupKey::Severity(0),
            count: 1
        }
    );
}

/// 8.8 test 2: the slot on the back of sheet 3 shows that side, selects the slot and brings the
/// inspector to the slot.
#[test]
fn the_jump_to_a_slot_shows_its_side_and_selects_it() {
    let steps = jump(&slot_on_back_of_sheet_3(), &names());
    assert_eq!(
        steps,
        vec![
            Step::View(ViewChange::Show {
                layout: layout(),
                sheet: 2,
                side: Side::Back
            }),
            Step::View(ViewChange::Select {
                items: vec![SelectionItem::Slot {
                    layout: layout(),
                    sheet: 2,
                    slot: SlotKey {
                        side: Side::Back,
                        index: 1
                    }
                }],
                mode: SelectMode::Replace
            }),
            Step::Inspector(Tab::Slot, None),
            Step::Panel(PanelId::Inspector),
        ]
    );
}

/// 8.8 test 1: a source is selected in the Quellen panel, a page is located on its sheet.
#[test]
fn the_jump_to_a_source_and_a_page() {
    let names = names();
    assert_eq!(
        jump(&IssueLoc::Source { id: source() }, &names),
        vec![
            Step::View(ViewChange::Select {
                items: vec![SelectionItem::Source { id: source() }],
                mode: SelectMode::Replace
            }),
            Step::Panel(PanelId::Sources),
        ]
    );
    let steps = jump(&IssueLoc::Page { id: page() }, &names);
    assert!(steps.contains(&Step::Locate(page())), "{steps:?}");
    assert!(
        steps.contains(&Step::Inspector(Tab::Page, None)),
        "{steps:?}"
    );
}

#[test]
fn the_fixes_open_the_right_section() {
    let names = names();
    // 8.8 test 3: the bleed of a page.
    let bleed = fix(
        &issue(IssueCode::BleedMissing, IssueLoc::Page { id: page() }),
        &names,
    );
    assert_eq!(
        bleed,
        Some(vec![
            Step::View(ViewChange::Select {
                items: vec![SelectionItem::Page { id: page() }],
                mode: SelectMode::Replace
            }),
            Step::Inspector(Tab::Page, Some("bleed")),
            Step::Panel(PanelId::Inspector),
        ])
    );
    let printable = fix(
        &issue(IssueCode::SlotOutsidePrintable, slot_on_back_of_sheet_3()),
        &names,
    )
    .unwrap();
    assert!(printable.contains(&Step::Inspector(Tab::Layout, Some("alignment"))));
    let missing = fix(
        &issue(IssueCode::SourceMissing, IssueLoc::Source { id: source() }),
        &names,
    )
    .unwrap();
    assert!(missing.contains(&Step::Relink(source())));
    // A spine width of the book: its product tab, as there are two products.
    let spine = fix(
        &issue(
            IssueCode::SpineWidthMismatch,
            IssueLoc::Product { id: product() },
        ),
        &names,
    )
    .unwrap();
    assert!(spine.contains(&Step::Inspector(Tab::Product, Some("binding"))));
    assert_eq!(
        fix(&issue(IssueCode::PresetNotEmbedded, IssueLoc::Job), &names),
        Some(vec![Step::Run("file.save")])
    );
    // A double page: the page selected, the Seiten panel and the popover that splits it.
    let spread = PageId(Uuid::from_u128(7));
    let steps = fix(
        &issue(IssueCode::SpreadsDetected, IssueLoc::Page { id: spread }),
        &names,
    )
    .expect("a fix");
    assert_eq!(steps.last(), Some(&Step::SplitSpreads(spread)));
    // The contents of a source are never changed: no fix.
    assert_eq!(
        fix(
            &issue(IssueCode::RgbContent, IssueLoc::Source { id: source() }),
            &names
        ),
        None
    );
}

#[test]
fn a_field_of_the_sheet_settings_opens_the_sheet_tab() {
    let at = IssueLoc::Field {
        path: PropertyPath {
            target: EntityPath::Layout { id: layout() },
            pointer: "/sheet/gripper".to_owned(),
        },
    };
    let steps = jump(&at, &names());
    assert!(
        steps.contains(&Step::Inspector(Tab::Sheet, Some("press"))),
        "{steps:?}"
    );
    assert!(
        steps.contains(&Step::Panel(PanelId::Inspector)),
        "{steps:?}"
    );
}
