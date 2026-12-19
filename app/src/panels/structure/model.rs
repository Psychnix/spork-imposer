// SPDX-License-Identifier: GPL-3.0-or-later

//! The tree of the structure panel without any drawing (`docs/specs/ui/panels-core.md` 6.3):
//! which nodes there are for the slices the session gave, which of them are open, what each row
//! says, and how the keys move through the rows.

use std::collections::{BTreeMap, BTreeSet};

use spork_geom::Side;
use spork_model::layout::{Layout, SlotKey, WorkStyle};
use spork_model::{
    ImposedSheet, Issue, IssueLoc, LayoutId, MarkId, PartId, Product, ProductId, Severity,
};
use spork_session::{SelectionItem, SheetSummary};

use crate::canvas::flags::{Flag, Flags, Item};

/// A node of the tree.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Node {
    /// The job.
    Job,
    /// A product; only there from two products on.
    Product(ProductId),
    /// A part of a product.
    Part(PartId),
    /// The layouts that name no part or several.
    Shared,
    /// A layout.
    Layout(LayoutId),
    /// A sheet of a layout.
    Sheet {
        /// Layout.
        layout: LayoutId,
        /// Index in the layout.
        index: u32,
    },
    /// One side of a sheet.
    Side {
        /// Layout.
        layout: LayoutId,
        /// Sheet index.
        sheet: u32,
        /// Side.
        side: Side,
    },
    /// A slot of a sheet.
    Slot {
        /// Layout.
        layout: LayoutId,
        /// Sheet index.
        sheet: u32,
        /// Slot.
        slot: SlotKey,
    },
    /// The list of the marks of a layout.
    Marks(LayoutId),
    /// A mark of a layout.
    Mark {
        /// Layout.
        layout: LayoutId,
        /// Mark.
        id: MarkId,
    },
}

impl Node {
    /// Whether the node is open until the user closes it: the structure of the job is, the
    /// sheets and marks are not (they are loaded when they are opened).
    #[must_use]
    pub fn default_open(&self) -> bool {
        matches!(
            self,
            Node::Job | Node::Product(_) | Node::Part(_) | Node::Shared | Node::Layout(_)
        )
    }

    /// What the eye and the lock act on; sheets, lists and the upper levels have neither.
    #[must_use]
    pub fn item(&self) -> Option<Item> {
        match *self {
            Node::Layout(layout) => Some(Item::Layout { layout }),
            Node::Side {
                layout,
                sheet,
                side,
            } => Some(Item::Side {
                layout,
                sheet,
                side,
            }),
            Node::Slot {
                layout,
                sheet,
                slot,
            } => Some(Item::Slot {
                layout,
                sheet,
                slot,
            }),
            Node::Mark { layout, id } => Some(Item::Mark { layout, id }),
            _ => None,
        }
    }

    /// What a choice of the node selects in the view: products, parts, layouts, slots and
    /// marks are selected, sheets and sides are shown instead.
    #[must_use]
    pub fn selection(&self) -> Option<SelectionItem> {
        match *self {
            Node::Product(id) => Some(SelectionItem::Product { id }),
            Node::Part(id) => Some(SelectionItem::Part { id }),
            Node::Layout(id) => Some(SelectionItem::Layout { id }),
            Node::Slot {
                layout,
                sheet,
                slot,
            } => Some(SelectionItem::Slot {
                layout,
                sheet,
                slot,
            }),
            Node::Mark { layout, id } => Some(SelectionItem::Mark { layout, id }),
            _ => None,
        }
    }

    /// The node a selected item stands for.
    #[must_use]
    pub fn of_selection(item: &SelectionItem) -> Option<Self> {
        Some(match *item {
            SelectionItem::Product { id } => Node::Product(id),
            SelectionItem::Part { id } => Node::Part(id),
            SelectionItem::Layout { id } => Node::Layout(id),
            SelectionItem::Slot {
                layout,
                sheet,
                slot,
            } => Node::Slot {
                layout,
                sheet,
                slot,
            },
            SelectionItem::Mark { layout, id } => Node::Mark { layout, id },
            SelectionItem::Source { .. } | SelectionItem::Page { .. } => return None,
        })
    }
}

/// What a row says, without the words of a language.
#[derive(Clone, Debug, PartialEq)]
pub enum Label {
    /// The job and its name.
    Job(String),
    /// A product.
    Product(String),
    /// A part and the number of its pages.
    Part {
        /// Name.
        name: String,
        /// Pages.
        pages: usize,
    },
    /// The layouts for several parts.
    Shared,
    /// A layout.
    Layout(String),
    /// A sheet by its number in the job and its work style.
    Sheet {
        /// Number from 1.
        number: u32,
        /// How it is printed.
        style: WorkStyle,
    },
    /// One side.
    Side(Side),
    /// A slot and the page on it.
    Slot {
        /// Number from 1 on its side.
        number: u32,
        /// Page number of the product; none for a slot with no page.
        page: Option<u32>,
    },
    /// The list of marks.
    Marks,
    /// A mark, with the name of its definition when the job holds it and its kind.
    Mark {
        /// Name, when known.
        name: Option<String>,
        /// Fluent id of the kind, when known.
        kind: Option<&'static str>,
        /// Position in the list, from 1.
        number: usize,
    },
}

/// One row of the tree as it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// What the row stands for.
    pub node: Node,
    /// Depth below the job, from 0.
    pub depth: usize,
    /// What it says.
    pub label: Label,
    /// Open or closed; none for a node that has nothing below it.
    pub open: Option<bool>,
    /// Findings by severity: errors, warnings, information.
    pub issues: [u32; 3],
    /// The eye: hidden (set on the node or on what it lies on).
    pub hidden: bool,
    /// Hidden by the node itself.
    pub hidden_own: bool,
    /// The lock: locked (set on the node or on what it lies on).
    pub locked: bool,
    /// Locked by the node itself.
    pub locked_own: bool,
}

/// What the tree is built from.
#[allow(missing_debug_implementations, reason = "holds a function")]
pub struct Input<'a> {
    /// The name of the job.
    pub job: String,
    /// The products.
    pub products: &'a [Product],
    /// The sheets in output order.
    pub sheets: &'a [SheetSummary],
    /// All layouts of the job in job order, also those that came out without a sheet; empty as
    /// long as the list has not arrived (the layouts of the sheets stand then).
    pub layout_order: &'a [LayoutId],
    /// The layouts that are loaded.
    pub layouts: BTreeMap<LayoutId, &'a Layout>,
    /// The sheet of a layout, when its slice is loaded.
    pub loaded: &'a dyn Fn(LayoutId, u32) -> Option<&'a ImposedSheet>,
    /// All findings.
    pub issues: &'a [Issue],
    /// What the user hid and locked.
    pub flags: &'a Flags,
}

type Counts = [u32; 3];

fn add(a: Counts, b: Counts) -> Counts {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn slot_of(severity: Severity) -> usize {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Info => 2,
    }
}

/// The findings by the place they name.
#[derive(Default)]
struct Findings {
    products: BTreeMap<ProductId, Counts>,
    parts: BTreeMap<PartId, Counts>,
    layouts: BTreeMap<LayoutId, Counts>,
    slots: BTreeMap<(LayoutId, u32, SlotKey), Counts>,
    marks: BTreeMap<(LayoutId, MarkId), Counts>,
}

impl Findings {
    fn of(issues: &[Issue]) -> Self {
        let mut found = Self::default();
        for issue in issues {
            let mut one = [0; 3];
            one[slot_of(issue.severity)] = 1;
            match &issue.location {
                IssueLoc::Product { id } => bump(&mut found.products, *id, one),
                IssueLoc::Part { id } => bump(&mut found.parts, *id, one),
                IssueLoc::Layout { id } => bump(&mut found.layouts, *id, one),
                IssueLoc::Slot {
                    layout,
                    sheet,
                    slot,
                } => bump(&mut found.slots, (*layout, *sheet, *slot), one),
                IssueLoc::Mark { layout, id } => bump(&mut found.marks, (*layout, *id), one),
                _ => {}
            }
        }
        found
    }
}

fn bump<K: Ord>(map: &mut BTreeMap<K, Counts>, key: K, one: Counts) {
    let entry = map.entry(key).or_insert([0; 3]);
    *entry = add(*entry, one);
}

/// Where the layouts stand: under the part they name alone, or with the others.
struct Homes {
    /// The layouts of each part.
    parts: BTreeMap<PartId, Vec<LayoutId>>,
    /// The layouts for no part or several.
    shared: Vec<LayoutId>,
}

impl Homes {
    fn of(input: &Input<'_>) -> Self {
        let mut order: Vec<LayoutId> = input.layout_order.to_vec();
        for sheet in input.sheets {
            if !order.contains(&sheet.id.layout) {
                order.push(sheet.id.layout);
            }
        }
        // The layouts whose slice has not arrived are left out until it does: where one belongs
        // depends on its parts.
        order.retain(|id| input.layouts.contains_key(id));
        let known = |part: PartId| {
            input
                .products
                .iter()
                .any(|p| p.parts.iter().any(|q| q.id == part))
        };
        let mut parts: BTreeMap<PartId, Vec<LayoutId>> = BTreeMap::new();
        let mut shared = Vec::new();
        for id in &order {
            match input.layouts[id].parts.as_slice() {
                [part] if known(*part) => parts.entry(*part).or_default().push(*id),
                _ => shared.push(*id),
            }
        }
        Self { parts, shared }
    }
}

struct Builder<'a, 'b> {
    input: &'b Input<'a>,
    homes: Homes,
    findings: Findings,
    open: &'b dyn Fn(&Node) -> bool,
    rows: Vec<Row>,
}

impl Builder<'_, '_> {
    fn sheets_of(&self, layout: LayoutId) -> impl Iterator<Item = &SheetSummary> {
        self.input
            .sheets
            .iter()
            .filter(move |s| s.id.layout == layout)
    }

    fn layout_total(&self, layout: LayoutId) -> Counts {
        self.sheets_of(layout).fold(
            self.findings
                .layouts
                .get(&layout)
                .copied()
                .unwrap_or([0; 3]),
            |sum, s| add(sum, s.issues),
        )
    }

    fn part_total(&self, part: PartId) -> Counts {
        self.homes.parts.get(&part).into_iter().flatten().fold(
            self.findings.parts.get(&part).copied().unwrap_or([0; 3]),
            |sum, layout| add(sum, self.layout_total(*layout)),
        )
    }

    fn product_total(&self, product: &Product) -> Counts {
        product.parts.iter().fold(
            self.findings
                .products
                .get(&product.id)
                .copied()
                .unwrap_or([0; 3]),
            |sum, part| add(sum, self.part_total(part.id)),
        )
    }

    /// Adds the row of `node`; whether it is open (and has something to show).
    fn push(
        &mut self,
        node: Node,
        depth: usize,
        label: Label,
        expandable: bool,
        issues: Counts,
    ) -> bool {
        let open = expandable.then(|| (self.open)(&node));
        let flags = self.input.flags;
        let state = |flag| {
            node.item().map_or((false, false), |item| {
                (flags.applies(flag, &item), flags.is_set(flag, &item))
            })
        };
        let ((hidden, hidden_own), (locked, locked_own)) =
            (state(Flag::Hidden), state(Flag::Locked));
        self.rows.push(Row {
            node,
            depth,
            label,
            open,
            issues,
            hidden,
            hidden_own,
            locked,
            locked_own,
        });
        open == Some(true)
    }

    fn parts(&mut self, product: &Product, depth: usize) {
        for part in &product.parts {
            let layouts = self.homes.parts.get(&part.id).cloned().unwrap_or_default();
            let total = self.part_total(part.id);
            let open = self.push(
                Node::Part(part.id),
                depth,
                Label::Part {
                    name: part.name.clone(),
                    pages: part.pages.len(),
                },
                !layouts.is_empty(),
                total,
            );
            if open {
                for layout in layouts {
                    self.layout(layout, depth + 1);
                }
            }
        }
    }

    fn layout(&mut self, id: LayoutId, depth: usize) {
        let Some(layout) = self.input.layouts.get(&id).copied() else {
            return;
        };
        let sheets: Vec<SheetSummary> = self.sheets_of(id).cloned().collect();
        let total = self.layout_total(id);
        let open = self.push(
            Node::Layout(id),
            depth,
            Label::Layout(layout.name.clone()),
            !sheets.is_empty() || !layout.marks.is_empty(),
            total,
        );
        if !open {
            return;
        }
        for sheet in &sheets {
            self.sheet(id, sheet, depth + 1);
        }
        if !layout.marks.is_empty() {
            let open = self.push(Node::Marks(id), depth + 1, Label::Marks, true, [0; 3]);
            if open {
                for (at, mark) in layout.marks.iter().enumerate() {
                    let (name, kind) = mark_name(mark);
                    let issues = self
                        .findings
                        .marks
                        .get(&(id, mark.id))
                        .copied()
                        .unwrap_or([0; 3]);
                    self.push(
                        Node::Mark {
                            layout: id,
                            id: mark.id,
                        },
                        depth + 2,
                        Label::Mark {
                            name,
                            kind,
                            number: at + 1,
                        },
                        false,
                        issues,
                    );
                }
            }
        }
    }

    fn sheet(&mut self, layout: LayoutId, sheet: &SheetSummary, depth: usize) {
        let index = sheet.id.index;
        let open = self.push(
            Node::Sheet { layout, index },
            depth,
            Label::Sheet {
                number: sheet.position + 1,
                style: sheet.work_style,
            },
            true,
            sheet.issues,
        );
        if !open {
            return;
        }
        let loaded = (self.input.loaded)(layout, index);
        let sides = [Some(Side::Front), sheet.back.then_some(Side::Back)];
        for side in sides.into_iter().flatten() {
            let slots: Vec<(SlotKey, Option<u32>)> = loaded
                .and_then(|s| match side {
                    Side::Front => Some(&s.front),
                    Side::Back => s.back.as_ref(),
                })
                .map(|surface| {
                    surface
                        .placements
                        .iter()
                        .map(|p| (p.slot, p.folio))
                        .collect()
                })
                .unwrap_or_default();
            let findings: Counts = slots.iter().fold([0; 3], |sum, (slot, _)| {
                add(
                    sum,
                    self.findings
                        .slots
                        .get(&(layout, index, *slot))
                        .copied()
                        .unwrap_or([0; 3]),
                )
            });
            let open = self.push(
                Node::Side {
                    layout,
                    sheet: index,
                    side,
                },
                depth + 1,
                Label::Side(side),
                true,
                findings,
            );
            if open {
                for (slot, page) in slots {
                    let issues = self
                        .findings
                        .slots
                        .get(&(layout, index, slot))
                        .copied()
                        .unwrap_or([0; 3]);
                    self.push(
                        Node::Slot {
                            layout,
                            sheet: index,
                            slot,
                        },
                        depth + 2,
                        Label::Slot {
                            number: slot.index + 1,
                            page,
                        },
                        false,
                        issues,
                    );
                }
            }
        }
    }
}

/// The name and kind of a mark of a layout, as far as the job holds its definition.
pub(crate) fn mark_name(
    mark: &spork_model::marks::MarkInstance,
) -> (Option<String>, Option<&'static str>) {
    use spork_model::marks::MarkDefRef;
    match &mark.def {
        MarkDefRef::Inline { def } => (
            Some(def.name.clone()),
            Some(crate::canvas::card::mark_kind_id(&def.kind)),
        ),
        MarkDefRef::Library { .. } => (None, None),
    }
}

/// The rows of the tree; `open` says which nodes are open.
#[must_use]
pub fn rows(input: &Input<'_>, open: &dyn Fn(&Node) -> bool) -> Vec<Row> {
    let mut builder = Builder {
        homes: Homes::of(input),
        findings: Findings::of(input.issues),
        input,
        open,
        rows: Vec::new(),
    };
    if input.layouts.is_empty() && input.products.iter().all(|p| p.parts.is_empty()) {
        return Vec::new();
    }
    let job = builder.push(Node::Job, 0, Label::Job(input.job.clone()), true, [0; 3]);
    if !job {
        return builder.rows;
    }
    if input.products.len() >= 2 {
        for product in input.products {
            let total = builder.product_total(product);
            let open = builder.push(
                Node::Product(product.id),
                1,
                Label::Product(product.name.clone()),
                !product.parts.is_empty(),
                total,
            );
            if open {
                builder.parts(product, 2);
            }
        }
    } else {
        for product in input.products {
            builder.parts(product, 1);
        }
    }
    if !builder.homes.shared.is_empty() {
        let shared = builder.homes.shared.clone();
        let open = builder.push(Node::Shared, 1, Label::Shared, true, [0; 3]);
        if open {
            for layout in shared {
                builder.layout(layout, 2);
            }
        }
    }
    builder.rows
}

/// The nodes above `node`, from the job down: what has to be open for the node to be seen.
#[must_use]
pub fn ancestors(input: &Input<'_>, node: &Node) -> Vec<Node> {
    let homes = Homes::of(input);
    let layout_path = |layout: LayoutId| -> Vec<Node> {
        let mut path = vec![Node::Job];
        let part = homes
            .parts
            .iter()
            .find(|(_, layouts)| layouts.contains(&layout))
            .map(|(part, _)| *part);
        match part {
            Some(part) => {
                if input.products.len() >= 2
                    && let Some(product) = input
                        .products
                        .iter()
                        .find(|p| p.parts.iter().any(|q| q.id == part))
                {
                    path.push(Node::Product(product.id));
                }
                path.push(Node::Part(part));
            }
            None => path.push(Node::Shared),
        }
        path
    };
    match *node {
        Node::Job => Vec::new(),
        Node::Product(_) | Node::Shared => vec![Node::Job],
        Node::Part(part) => {
            let mut path = vec![Node::Job];
            if input.products.len() >= 2
                && let Some(product) = input
                    .products
                    .iter()
                    .find(|p| p.parts.iter().any(|q| q.id == part))
            {
                path.push(Node::Product(product.id));
            }
            path
        }
        Node::Layout(layout) => layout_path(layout),
        Node::Sheet { layout, .. } | Node::Marks(layout) => {
            let mut path = layout_path(layout);
            path.push(Node::Layout(layout));
            path
        }
        Node::Mark { layout, .. } => {
            let mut path = layout_path(layout);
            path.push(Node::Layout(layout));
            path.push(Node::Marks(layout));
            path
        }
        Node::Side { layout, sheet, .. } => {
            let mut path = layout_path(layout);
            path.push(Node::Layout(layout));
            path.push(Node::Sheet {
                layout,
                index: sheet,
            });
            path
        }
        Node::Slot {
            layout,
            sheet,
            slot,
        } => {
            let mut path = layout_path(layout);
            path.push(Node::Layout(layout));
            path.push(Node::Sheet {
                layout,
                index: sheet,
            });
            path.push(Node::Side {
                layout,
                sheet,
                side: slot.side,
            });
            path
        }
    }
}

/// The row that holds `node`, if it is drawn.
#[must_use]
pub fn position(rows: &[Row], node: &Node) -> Option<usize> {
    rows.iter().position(|row| &row.node == node)
}

/// The row of the parent of row `at`.
#[must_use]
pub fn parent(rows: &[Row], at: usize) -> Option<usize> {
    let depth = rows.get(at)?.depth;
    rows[..at].iter().rposition(|row| row.depth + 1 == depth)
}

/// The row of the first child of row `at`, when it is open and has one.
#[must_use]
pub fn first_child(rows: &[Row], at: usize) -> Option<usize> {
    let row = rows.get(at)?;
    (row.open == Some(true) && rows.get(at + 1).is_some_and(|c| c.depth == row.depth + 1))
        .then_some(at + 1)
}

/// The next row after `from` whose text starts with `letter` (case ignored), going on from
/// `from` and round the end; the same letter again goes to the next one.
#[must_use]
pub fn jump(
    rows: &[Row],
    from: usize,
    letter: char,
    text: &dyn Fn(&Row) -> String,
) -> Option<usize> {
    let wanted: Vec<char> = letter.to_lowercase().collect();
    let count = rows.len();
    (1..=count).map(|step| (from + step) % count).find(|&at| {
        text(&rows[at])
            .chars()
            .next()
            .is_some_and(|c| c.to_lowercase().eq(wanted.iter().copied()))
    })
}

/// The nodes a selection stands for.
#[must_use]
pub fn selected(selection: &[SelectionItem]) -> BTreeSet<Node> {
    selection.iter().filter_map(Node::of_selection).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(depth: usize, open: Option<bool>, text: &str) -> Row {
        Row {
            node: Node::Layout(LayoutId::from(uuid::Uuid::from_u128(depth as u128 + 100))),
            depth,
            label: Label::Layout(text.to_owned()),
            open,
            issues: [0; 3],
            hidden: false,
            hidden_own: false,
            locked: false,
            locked_own: false,
        }
    }

    fn text(row: &Row) -> String {
        match &row.label {
            Label::Layout(name) => name.clone(),
            _ => String::new(),
        }
    }

    fn tree() -> Vec<Row> {
        vec![
            row(0, Some(true), "Job"),
            row(1, Some(true), "Inhalt"),
            row(2, None, "Layout A"),
            row(2, None, "Layout B"),
            row(1, Some(false), "Umschlag"),
            row(1, None, "Anhang"),
        ]
    }

    #[test]
    fn the_parent_is_the_nearest_row_above_one_level_up() {
        let rows = tree();
        assert_eq!(parent(&rows, 3), Some(1));
        assert_eq!(parent(&rows, 5), Some(0));
        assert_eq!(parent(&rows, 0), None);
    }

    #[test]
    fn only_an_open_row_with_rows_below_has_a_first_child() {
        let rows = tree();
        assert_eq!(first_child(&rows, 1), Some(2));
        assert_eq!(first_child(&rows, 4), None, "closed");
        assert_eq!(first_child(&rows, 2), None, "a leaf");
    }

    #[test]
    fn a_letter_goes_on_to_the_next_row_that_starts_with_it_and_round_the_end() {
        let rows = tree();
        assert_eq!(jump(&rows, 0, 'l', &text), Some(2));
        assert_eq!(
            jump(&rows, 2, 'L', &text),
            Some(3),
            "the same letter goes on"
        );
        assert_eq!(jump(&rows, 3, 'l', &text), Some(2), "round the end");
        assert_eq!(jump(&rows, 0, 'x', &text), None);
        assert_eq!(jump(&rows, 5, 'j', &text), Some(0));
    }

    #[test]
    fn a_node_is_selected_by_the_items_that_name_it() {
        let layout = LayoutId::from(uuid::Uuid::from_u128(1));
        let slot = SlotKey {
            side: Side::Back,
            index: 4,
        };
        let items = [
            SelectionItem::Layout { id: layout },
            SelectionItem::Slot {
                layout,
                sheet: 2,
                slot,
            },
        ];
        let nodes = selected(&items);
        assert!(nodes.contains(&Node::Layout(layout)));
        assert!(nodes.contains(&Node::Slot {
            layout,
            sheet: 2,
            slot
        }));
        for node in &nodes {
            assert!(node.selection().is_some());
        }
        assert_eq!(Node::Job.selection(), None, "the job is not a selection");
        assert_eq!(
            Node::Sheet { layout, index: 0 }.selection(),
            None,
            "a sheet is shown, not selected"
        );
    }

    #[test]
    fn the_job_and_what_loads_later_are_open_or_closed_as_the_spec_says() {
        let layout = LayoutId::from(uuid::Uuid::from_u128(1));
        assert!(Node::Job.default_open());
        assert!(Node::Layout(layout).default_open());
        assert!(!Node::Sheet { layout, index: 0 }.default_open());
        assert!(!Node::Marks(layout).default_open());
    }
}
