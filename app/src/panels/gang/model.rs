// SPDX-License-Identifier: GPL-3.0-or-later

//! What the panel "Sammelform" shows and sends (`docs/specs/ui/panels-domain.md` 8), without
//! drawing: the rows of the items with their outcome, the forms of the result and the requests
//! of the actions.

use serde_json::{Value, json};
use spork_geom::{Length, Size};
use spork_model::imposed::GangPlan;
use spork_model::job::{PartKind, ProductKind, SizeSpec};
use spork_model::layout::GangItem;
use spork_model::{
    EntityPath, GangItemId, Generator, Job, Layout, LayoutId, Product, PropertyPath,
};
use spork_session::{Command, DocId, Label, Request, SheetSummary};

/// The history text of a change of the items.
pub const LABEL_ITEMS: &str = "history-edit-gang-items";
/// The history text of a new product with its item.
pub const LABEL_PRODUCT: &str = "history-add-gang-product";
/// The quantity of a new item whose product names none.
pub const DEFAULT_QUANTITY: u64 = 1_000;

/// One row of the table of items.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The item as the layout holds it.
    pub item: GangItem,
    /// The name of the product; its id when the product is gone.
    pub product: String,
    /// The finished size of the product when it is fixed.
    pub size: Option<Size<Length>>,
    /// Copies printed, once the plan is known.
    pub produced: Option<u64>,
}

impl Row {
    /// Copies printed beyond the quantity, and that as a percentage of the quantity.
    #[must_use]
    pub fn overrun(&self) -> Option<(i128, f64)> {
        let produced = self.produced?;
        let extra = i128::from(produced) - i128::from(self.item.quantity);
        let percent = if self.item.quantity == 0 {
            0.0
        } else {
            extra as f64 * 100.0 / self.item.quantity as f64
        };
        Some((extra, percent))
    }

    /// The item was left out of the plan (nothing printed).
    #[must_use]
    pub fn left_out(&self) -> bool {
        self.produced == Some(0)
    }
}

/// The items of a gang layout; empty for any other generator.
#[must_use]
pub fn items(layout: &Layout) -> &[GangItem] {
    match &layout.generator {
        Generator::Gang { items, .. } => items,
        _ => &[],
    }
}

/// The plan of `layout` among the plans of the job.
#[must_use]
pub fn plan_of(plans: &[GangPlan], layout: LayoutId) -> Option<&GangPlan> {
    plans.iter().find(|p| p.layout == layout)
}

/// One row per item of the layout, in the order of the layout.
#[must_use]
pub fn rows(job: &Job, layout: &Layout, plan: Option<&GangPlan>) -> Vec<Row> {
    items(layout)
        .iter()
        .map(|item| {
            let product = job.products.iter().find(|p| p.id == item.product);
            Row {
                item: *item,
                product: product.map_or_else(|| item.product.to_string(), |p| p.name.clone()),
                size: product.and_then(|p| match p.finished_size {
                    SizeSpec::Fixed { size } => Some(size),
                    SizeSpec::FromPages => None,
                }),
                produced: plan.and_then(|plan| {
                    plan.items
                        .iter()
                        .find(|o| o.item == item.id)
                        .map(|o| o.produced)
                }),
            }
        })
        .collect()
}

/// The column the table is sorted by; the sort changes only the display (8.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortBy {
    /// The order of the layout.
    #[default]
    Layout,
    /// Product name.
    Product,
    /// Quantity.
    Quantity,
    /// Priority.
    Priority,
    /// Copies printed.
    Produced,
    /// Overrun.
    Overrun,
}

/// The positions of `rows` in display order: sorted by `by`, the order of the layout on a tie,
/// reversed with `descending`.
#[must_use]
pub fn order(rows: &[Row], by: SortBy, descending: bool) -> Vec<usize> {
    let mut order: Vec<usize> = (0..rows.len()).collect();
    let key = |row: &Row| -> (i128, String) {
        match by {
            SortBy::Layout => (0, String::new()),
            SortBy::Product => (0, row.product.to_lowercase()),
            SortBy::Quantity => (i128::from(row.item.quantity), String::new()),
            SortBy::Priority => (i128::from(row.item.priority), String::new()),
            SortBy::Produced => (row.produced.map_or(-1, i128::from), String::new()),
            SortBy::Overrun => (row.overrun().map_or(i128::MIN, |o| o.0), String::new()),
        }
    };
    order.sort_by(|a, b| {
        let ord = key(&rows[*a]).cmp(&key(&rows[*b]));
        if descending { ord.reverse() } else { ord }.then(a.cmp(b))
    });
    order
}

/// One form of the result: a sheet of the layout with its run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    /// Index of the sheet in the layout.
    pub index: u32,
    /// Copies of the form (the run without spoilage).
    pub copies: u64,
    /// Sheets to print with spoilage.
    pub run_length: u64,
}

/// The forms of `layout`, in output order.
#[must_use]
pub fn forms(sheets: &[SheetSummary], layout: LayoutId) -> Vec<Form> {
    sheets
        .iter()
        .filter(|s| s.id.layout == layout)
        .map(|s| Form {
            index: s.id.index,
            copies: s.copies,
            run_length: s.run_length,
        })
        .collect()
}

fn set(layout: LayoutId, pointer: &str, value: Value) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target: EntityPath::Layout { id: layout },
            pointer: pointer.to_owned(),
        },
        value,
    }
}

fn dispatch(doc: DocId, command: Command) -> Request {
    Request::Dispatch {
        doc,
        command,
        if_revision: None,
    }
}

/// A change of the items: the whole list in one step, against the revision that was shown.
#[must_use]
pub fn set_items(doc: DocId, layout: LayoutId, items: &[GangItem], revision: u64) -> Vec<Request> {
    let value = serde_json::to_value(items).unwrap_or(Value::Null);
    vec![
        Request::BeginTx {
            doc,
            label: Some(Label::new(LABEL_ITEMS)),
            if_revision: Some(revision),
        },
        dispatch(doc, set(layout, "/generator/items", value)),
        Request::CommitTx { doc },
    ]
}

/// A new item for `product` as one step: the item list and, when the layout picks its parts,
/// the parts of the product that the layout does not list yet, since the engine places only the
/// pages of listed parts (8.4).
#[must_use]
pub fn add_item(
    doc: DocId,
    layout: &Layout,
    base: &[GangItem],
    product: &Product,
    id: GangItemId,
    revision: u64,
) -> Vec<Request> {
    let mut next = base.to_vec();
    next.push(new_item(id, product));
    let mut requests = set_items(doc, layout.id, &next, revision);
    if !layout.parts.is_empty() {
        let mut parts = layout.parts.clone();
        let missing: Vec<_> = product
            .parts
            .iter()
            .map(|p| p.id)
            .filter(|id| !parts.contains(id))
            .collect();
        if !missing.is_empty() {
            parts.extend(missing);
            let at = requests.len() - 1;
            requests.insert(at, dispatch(doc, set(layout.id, "/parts", json!(parts))));
        }
    }
    requests
}

/// A setting of the layout: one command with the standard text.
#[must_use]
pub fn set_field(doc: DocId, layout: LayoutId, pointer: &str, value: Value) -> Request {
    dispatch(doc, set(layout, pointer, value))
}

/// A new item for `product`: the quantity of the product, else 1,000; rotation allowed;
/// priority 0 (8.4).
#[must_use]
pub fn new_item(id: GangItemId, product: &Product) -> GangItem {
    GangItem {
        id,
        product: product.id,
        quantity: product.quantity.unwrap_or(DEFAULT_QUANTITY),
        allow_rotation: true,
        priority: 0,
    }
}

/// The products of the job without an item in `layout`.
#[must_use]
pub fn products_without_item<'a>(job: &'a Job, layout: &Layout) -> Vec<&'a Product> {
    let taken = items(layout);
    job.products
        .iter()
        .filter(|p| taken.iter().all(|i| i.product != p.id))
        .collect()
}

/// What the popover "Produkt anlegen" asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct NewProduct {
    /// Name.
    pub name: String,
    /// Finished size.
    pub size: Size<Length>,
    /// Copies needed.
    pub quantity: u64,
}

/// The ids the new product, its part and its item get.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewIds {
    /// Product.
    pub product: spork_model::ProductId,
    /// Part.
    pub part: spork_model::PartId,
    /// Item.
    pub item: GangItemId,
}

/// One step: `add_product` with a fixed finished size, `add_part` (a flat part named
/// `part_name`), and the items with the new one at the end (8.4). A layout with a list of parts
/// gets the new part in it, so the gang takes its pages.
#[must_use]
pub fn add_product(
    doc: DocId,
    layout: &Layout,
    base: &[GangItem],
    new: &NewProduct,
    ids: NewIds,
    part_name: &str,
    revision: u64,
) -> Vec<Request> {
    let mut product = Product::new(ids.product, new.name.clone(), ProductKind::Flat);
    product.finished_size = SizeSpec::Fixed { size: new.size };
    product.quantity = Some(new.quantity);
    let part = spork_session::defaults::part(PartKind::Flat, ids.part, part_name);
    let mut list = base.to_vec();
    list.push(GangItem {
        id: ids.item,
        product: ids.product,
        quantity: new.quantity,
        allow_rotation: true,
        priority: 0,
    });
    let mut requests = vec![
        Request::BeginTx {
            doc,
            label: Some(Label::new(LABEL_PRODUCT).arg("name", &new.name)),
            if_revision: Some(revision),
        },
        dispatch(doc, Command::AddProduct { product }),
        dispatch(
            doc,
            Command::AddPart {
                product: ids.product,
                part,
            },
        ),
    ];
    if !layout.parts.is_empty() {
        let mut parts = layout.parts.clone();
        parts.push(ids.part);
        requests.push(dispatch(doc, set(layout.id, "/parts", json!(parts))));
    }
    requests.push(dispatch(
        doc,
        set(
            layout.id,
            "/generator/items",
            serde_json::to_value(&list).unwrap_or(Value::Null),
        ),
    ));
    requests.push(Request::CommitTx { doc });
    requests
}

#[cfg(test)]
mod tests {
    use super::*;
    use spork_model::imposed::GangOutcome;
    use spork_model::{ProductId, SheetKey};

    fn id(n: u128) -> uuid::Uuid {
        uuid::Uuid::from_u128(n)
    }

    fn item(n: u128, product: u128, quantity: u64) -> GangItem {
        GangItem {
            id: GangItemId(id(n)),
            product: ProductId::from(id(product)),
            quantity,
            allow_rotation: true,
            priority: 0,
        }
    }

    fn gang_layout(items: Vec<GangItem>) -> Layout {
        Layout::new(
            LayoutId::from(id(100)),
            "Gang",
            Generator::Gang {
                items,
                strategy: spork_model::layout::GangStrategy::MinSheets,
                guillotine_only: false,
                blocks: true,
                spacing: Length::ZERO,
                max_forms: None,
                form_cost: 0.0,
            },
        )
    }

    fn row(quantity: u64, produced: Option<u64>) -> Row {
        Row {
            item: item(1, 2, quantity),
            product: "P".into(),
            size: None,
            produced,
        }
    }

    #[test]
    fn overrun_counts_the_extra_copies() {
        let r = row(2_500, Some(2_512));
        let (extra, percent) = r.overrun().expect("known");
        assert_eq!(extra, 12);
        assert!((percent - 0.48).abs() < 1e-9);
        assert!(!r.left_out());
        assert!(row(800, Some(0)).left_out());
        assert_eq!(row(800, None).overrun(), None);
    }

    #[test]
    fn rows_take_the_outcome_of_their_item() {
        let mut job = Job::new(spork_model::JobId(id(9)));
        let mut product = Product::new(ProductId::from(id(2)), "Karte", ProductKind::Flat);
        product.finished_size = SizeSpec::Fixed {
            size: Size::new(Length::mm(85.0), Length::mm(55.0)),
        };
        job.products.push_back(product);
        let layout = gang_layout(vec![item(1, 2, 100), item(3, 4, 50)]);
        let plan = GangPlan {
            layout: layout.id,
            items: vec![GangOutcome {
                item: GangItemId(id(3)),
                quantity: 50,
                produced: 0,
            }],
            lp_sheets: 3,
        };
        let rows = rows(&job, &layout, Some(&plan));
        assert_eq!(rows[0].product, "Karte");
        assert!(rows[0].size.is_some());
        assert_eq!(rows[0].produced, None);
        assert_eq!(rows[1].product, id(4).to_string());
        assert!(rows[1].left_out());
    }

    #[test]
    fn the_sort_changes_only_the_order() {
        let rows = vec![row(300, Some(300)), row(100, Some(120)), row(200, Some(0))];
        assert_eq!(order(&rows, SortBy::Layout, false), vec![0, 1, 2]);
        assert_eq!(order(&rows, SortBy::Quantity, false), vec![1, 2, 0]);
        assert_eq!(order(&rows, SortBy::Overrun, true), vec![1, 0, 2]);
    }

    #[test]
    fn forms_are_the_sheets_of_the_layout() {
        let layout = LayoutId::from(id(100));
        let other = LayoutId::from(id(101));
        let sheet = |layout, index, copies, run_length| SheetSummary {
            id: SheetKey { layout, index },
            position: index,
            part: None,
            index_in_part: index,
            copies,
            run_length,
            work_style: spork_model::layout::WorkStyle::Simplex,
            paper_rect: spork_geom::Rect::new(0.0, 0.0, 10.0, 10.0),
            plate_rect: None,
            back: false,
            yield_per_sheet: 1,
            variable: false,
            issues: [0; 3],
        };
        let sheets = vec![
            sheet(layout, 0, 200, 215),
            sheet(other, 0, 9, 9),
            sheet(layout, 1, 157, 170),
        ];
        let f = forms(&sheets, layout);
        assert_eq!(f.len(), 2);
        assert_eq!((f[1].index, f[1].copies, f[1].run_length), (1, 157, 170));
    }

    #[test]
    fn a_new_product_is_one_step_with_its_part_and_item() {
        let mut layout = gang_layout(vec![item(1, 2, 100)]);
        layout.parts = vec![spork_model::PartId::from(id(7))];
        let ids = NewIds {
            product: ProductId::from(id(20)),
            part: spork_model::PartId::from(id(21)),
            item: GangItemId(id(22)),
        };
        let new = NewProduct {
            name: "Flyer".into(),
            size: Size::new(Length::mm(105.0), Length::mm(148.0)),
            quantity: 500,
        };
        let r = add_product(
            DocId(1),
            &layout,
            items(&layout),
            &new,
            ids,
            "Planobogen",
            4,
        );
        assert!(matches!(
            &r[0],
            Request::BeginTx { label: Some(l), if_revision: Some(4), .. } if l.key == LABEL_PRODUCT
        ));
        let commands: Vec<&Command> = r
            .iter()
            .filter_map(|r| match r {
                Request::Dispatch { command, .. } => Some(command),
                _ => None,
            })
            .collect();
        let Command::AddProduct { product } = commands[0] else {
            panic!("add_product first");
        };
        assert_eq!(product.finished_size, SizeSpec::Fixed { size: new.size });
        assert!(matches!(commands[1], Command::AddPart { product, .. } if *product == ids.product));
        let Command::SetProperty { path, value } = commands[3] else {
            panic!("items last");
        };
        assert_eq!(path.pointer, "/generator/items");
        let list: Vec<GangItem> = serde_json::from_value(value.clone()).expect("items");
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].quantity, 500);
        assert!(matches!(r.last(), Some(Request::CommitTx { .. })));
    }

    #[test]
    fn a_picked_product_brings_its_parts_into_the_layout() {
        use spork_model::job::ProductPart;
        let mut layout = gang_layout(vec![item(1, 2, 100)]);
        layout.parts = vec![spork_model::PartId::from(id(7))];
        let mut product = Product::new(ProductId::from(id(3)), "Karte", ProductKind::Flat);
        product.quantity = Some(250);
        let part = spork_model::PartId::from(id(8));
        product
            .parts
            .push_back(ProductPart::new(part, "Inhalt", PartKind::Body));
        let r = add_item(
            DocId(1),
            &layout,
            items(&layout),
            &product,
            GangItemId(id(9)),
            5,
        );
        assert!(matches!(
            &r[0],
            Request::BeginTx {
                if_revision: Some(5),
                ..
            }
        ));
        let pointers: Vec<&str> = r
            .iter()
            .filter_map(|r| match r {
                Request::Dispatch {
                    command: Command::SetProperty { path, .. },
                    ..
                } => Some(path.pointer.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(pointers, vec!["/generator/items", "/parts"]);
        let Request::Dispatch {
            command: Command::SetProperty { value, .. },
            ..
        } = &r[2]
        else {
            panic!("the parts");
        };
        assert_eq!(value, &json!([id(7).to_string(), id(8).to_string()]));
        assert!(matches!(r.last(), Some(Request::CommitTx { .. })));
        // A layout that takes every part needs no change of its parts.
        layout.parts.clear();
        assert_eq!(
            add_item(
                DocId(1),
                &layout,
                items(&layout),
                &product,
                GangItemId(id(9)),
                5
            )
            .len(),
            3
        );
    }
}
