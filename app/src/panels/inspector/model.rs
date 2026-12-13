// SPDX-License-Identifier: GPL-3.0-or-later

//! What the inspector shows, without any drawing (`docs/specs/ui/panels-core.md` 5.1): the tabs
//! with the objects they stand for, the tab a new selection switches to, the path line, and the
//! findings of the job that belong to the fields of an object (5.2.5).

use std::collections::BTreeMap;

use spork_geom::Side;
use spork_model::layout::SlotKey;
use spork_model::{
    EntityPath, Issue, IssueLoc, LayoutId, MarkId, PageId, PartId, Product, ProductId,
};
use spork_session::{SelectionItem, SheetSummary};

/// A tab of the inspector, in the order of the tab row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tab {
    /// The job.
    #[default]
    Job,
    /// A product; only from two products on, with one its fields are in the job tab.
    Product,
    /// A part of a product.
    Part,
    /// The active layout.
    Layout,
    /// The active sheet.
    Sheet,
    /// The selected slots.
    Slot,
    /// The selected pages.
    Page,
    /// The selected marks.
    Mark,
    /// The output of the job.
    Output,
}

impl Tab {
    /// Every tab in the order of the tab row.
    pub const ALL: [Tab; 9] = [
        Tab::Job,
        Tab::Product,
        Tab::Part,
        Tab::Layout,
        Tab::Sheet,
        Tab::Slot,
        Tab::Page,
        Tab::Mark,
        Tab::Output,
    ];

    /// The id of the tab in Fluent keys and in the names of the controls.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Tab::Job => "job",
            Tab::Product => "product",
            Tab::Part => "part",
            Tab::Layout => "layout",
            Tab::Sheet => "sheet",
            Tab::Slot => "slot",
            Tab::Page => "page",
            Tab::Mark => "mark",
            Tab::Output => "output",
        }
    }
}

/// What the inspector reads from the slices and the view state.
#[derive(Clone, Copy, Debug)]
pub struct Input<'a> {
    /// The selection of the view.
    pub selection: &'a [SelectionItem],
    /// The layout shown on the canvas.
    pub active_layout: Option<LayoutId>,
    /// The sheet shown, by index in its layout.
    pub active_sheet: u32,
    /// The side shown.
    pub active_side: Side,
    /// The products of the job.
    pub products: &'a [Product],
    /// The sheets of the job, as far as the list has arrived.
    pub sheets: &'a [SheetSummary],
}

/// The objects the tabs stand for, found from the selection and the active sheet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Objects {
    /// How many products the job has.
    pub products: usize,
    /// The product: the selected one, else that of the part.
    pub product: Option<ProductId>,
    /// The parts: the selected ones, else those of the selected pages, else that of the active
    /// sheet.
    pub parts: Vec<PartId>,
    /// The active layout.
    pub layout: Option<LayoutId>,
    /// The active sheet.
    pub sheet: Option<(LayoutId, u32)>,
    /// The selected slots.
    pub slots: Vec<(LayoutId, u32, SlotKey)>,
    /// The selected pages.
    pub pages: Vec<PageId>,
    /// The selected marks.
    pub marks: Vec<(LayoutId, MarkId)>,
}

impl Objects {
    /// How many objects the tab stands for (0: the tab is grey).
    #[must_use]
    pub fn count(&self, tab: Tab) -> usize {
        match tab {
            Tab::Job | Tab::Output => 1,
            Tab::Product => usize::from(self.products >= 2 && self.product.is_some()),
            Tab::Part => self.parts.len(),
            Tab::Layout => usize::from(self.layout.is_some()),
            Tab::Sheet => usize::from(self.sheet.is_some()),
            Tab::Slot => self.slots.len(),
            Tab::Page => self.pages.len(),
            Tab::Mark => self.marks.len(),
        }
    }

    /// Whether the tab has an object.
    #[must_use]
    pub fn enabled(&self, tab: Tab) -> bool {
        self.count(tab) > 0
    }
}

/// Finds the objects of the tabs.
#[must_use]
pub fn resolve(input: &Input<'_>) -> Objects {
    let owner_of_part = |part: PartId| {
        input
            .products
            .iter()
            .find(|product| product.parts.iter().any(|p| p.id == part))
    };
    let owner_of_page = |page: PageId| {
        input.products.iter().find_map(|product| {
            product
                .parts
                .iter()
                .find(|part| part.pages.contains(&page))
                .map(|part| (product, part.id))
        })
    };
    let mut parts: Vec<PartId> = Vec::new();
    let mut products: Vec<ProductId> = Vec::new();
    let mut pages = Vec::new();
    let mut slots = Vec::new();
    let mut marks = Vec::new();
    for item in input.selection {
        match *item {
            SelectionItem::Product { id } => products.push(id),
            SelectionItem::Part { id } => {
                if !parts.contains(&id) {
                    parts.push(id);
                }
            }
            SelectionItem::Page { id } => pages.push(id),
            SelectionItem::Slot {
                layout,
                sheet,
                slot,
            } => slots.push((layout, sheet, slot)),
            SelectionItem::Mark { layout, id } => marks.push((layout, id)),
            SelectionItem::Source { .. } | SelectionItem::Layout { .. } => {}
        }
    }
    if parts.is_empty() {
        for &page in &pages {
            if let Some((_, part)) = owner_of_page(page)
                && !parts.contains(&part)
            {
                parts.push(part);
            }
        }
    }
    let sheet = input
        .active_layout
        .map(|layout| (layout, input.active_sheet));
    if parts.is_empty()
        && let Some((layout, index)) = sheet
        && let Some(part) = input
            .sheets
            .iter()
            .find(|s| s.id.layout == layout && s.id.index == index)
            .and_then(|s| s.part)
    {
        parts.push(part);
    }
    let product = products
        .first()
        .copied()
        .or_else(|| parts.first().and_then(|&p| owner_of_part(p)).map(|p| p.id))
        .or(match input.products {
            [only] => Some(only.id),
            _ => None,
        });
    Objects {
        products: input.products.len(),
        product,
        parts,
        layout: input.active_layout,
        sheet,
        slots,
        pages,
        marks,
    }
}

/// The tab a new selection switches to: the most specific object in it, `Mark` over `Slot` over
/// `Page` over `Part` over `Product` over `Layout`. `None` for an empty selection and for one of
/// sources only; the tab then stays as it is. With one product the product is a section of the
/// job tab, so a selected product shows there.
#[must_use]
pub fn follow(selection: &[SelectionItem], products: usize) -> Option<Tab> {
    let has = |wanted: fn(&SelectionItem) -> bool| selection.iter().any(wanted);
    if has(|i| matches!(i, SelectionItem::Mark { .. })) {
        Some(Tab::Mark)
    } else if has(|i| matches!(i, SelectionItem::Slot { .. })) {
        Some(Tab::Slot)
    } else if has(|i| matches!(i, SelectionItem::Page { .. })) {
        Some(Tab::Page)
    } else if has(|i| matches!(i, SelectionItem::Part { .. })) {
        Some(Tab::Part)
    } else if has(|i| matches!(i, SelectionItem::Product { .. })) {
        Some(if products >= 2 {
            Tab::Product
        } else {
            Tab::Job
        })
    } else if has(|i| matches!(i, SelectionItem::Layout { .. })) {
        Some(Tab::Layout)
    } else {
        None
    }
}

/// The tab that shows: `wanted` when it has an object, else the job tab.
#[must_use]
pub fn settle(wanted: Tab, objects: &Objects) -> Tab {
    if objects.enabled(wanted) {
        wanted
    } else {
        Tab::Job
    }
}

/// One link of the path line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crumb {
    /// What the link names.
    pub what: Link,
    /// The tab a click goes to; `None` for the side, which has no tab.
    pub tab: Option<Tab>,
}

/// What a link of the path line stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// The job.
    Job,
    /// A product, by name.
    Product(String),
    /// A part, by name.
    Part(String),
    /// A layout, by name.
    Layout(String),
    /// The sheet, from 1.
    Sheet(u32),
    /// The side shown.
    Side(Side),
    /// A slot, from 1.
    Slot(u32),
    /// A page, by its position in the part from 1 or, for a page without a part, in the pool in
    /// brackets.
    Page(PageLabel),
}

/// The name of a page in the path line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageLabel {
    /// The position in the part, from 1.
    InPart(u32),
    /// The position in the pool, from 1, shown in brackets.
    InPool(u32),
}

/// The path line up to the object of `tab` (5.1): job, product (from two products on), part,
/// layout, sheet, side, slot, page. `names` gives the names of layouts. The last link of a
/// multiple selection is followed by the count; the caller adds it when [`Objects::count`] is
/// more than 1.
#[must_use]
pub fn path(
    input: &Input<'_>,
    objects: &Objects,
    tab: Tab,
    layout_name: &dyn Fn(LayoutId) -> Option<String>,
) -> Vec<Crumb> {
    let mut crumbs = vec![Crumb {
        what: Link::Job,
        tab: Some(Tab::Job),
    }];
    if tab == Tab::Job || tab == Tab::Output {
        return crumbs;
    }
    let product = objects
        .product
        .and_then(|id| input.products.iter().find(|p| p.id == id));
    if let Some(product) = product
        && objects.products >= 2
    {
        crumbs.push(Crumb {
            what: Link::Product(product.name.clone()),
            tab: Some(Tab::Product),
        });
    }
    if tab == Tab::Product {
        return crumbs;
    }
    let part = objects.parts.first().and_then(|&id| {
        input
            .products
            .iter()
            .find_map(|p| p.parts.iter().find(|part| part.id == id))
    });
    if let Some(part) = part {
        crumbs.push(Crumb {
            what: Link::Part(part.name.clone()),
            tab: Some(Tab::Part),
        });
    }
    if tab == Tab::Part {
        return crumbs;
    }
    if tab == Tab::Page && objects.slots.is_empty() {
        // A page that is selected on its own is a page of its part.
        push_page(&mut crumbs, input, objects);
        return crumbs;
    }
    if let Some(layout) = objects.layout {
        crumbs.push(Crumb {
            what: Link::Layout(layout_name(layout).unwrap_or_default()),
            tab: Some(Tab::Layout),
        });
    }
    if tab == Tab::Layout || tab == Tab::Mark {
        return crumbs;
    }
    if let Some((_, index)) = objects.sheet {
        crumbs.push(Crumb {
            what: Link::Sheet(index + 1),
            tab: Some(Tab::Sheet),
        });
        crumbs.push(Crumb {
            what: Link::Side(input.active_side),
            tab: None,
        });
    }
    if tab == Tab::Sheet {
        return crumbs;
    }
    if let Some((_, _, slot)) = objects.slots.first() {
        crumbs.push(Crumb {
            what: Link::Slot(slot.index + 1),
            tab: Some(Tab::Slot),
        });
    }
    if tab == Tab::Page {
        push_page(&mut crumbs, input, objects);
    }
    crumbs
}

fn push_page(crumbs: &mut Vec<Crumb>, input: &Input<'_>, objects: &Objects) {
    let Some(&page) = objects.pages.first() else {
        return;
    };
    let position = input.products.iter().find_map(|product| {
        product
            .parts
            .iter()
            .find_map(|part| part.pages.iter().position(|&p| p == page))
    });
    if let Some(position) = position {
        crumbs.push(Crumb {
            what: Link::Page(PageLabel::InPart(
                u32::try_from(position + 1).unwrap_or(u32::MAX),
            )),
            tab: Some(Tab::Page),
        });
    }
}

// ---------------------------------------------------------------------------------------------
// Findings at the fields (5.2.5)
// ---------------------------------------------------------------------------------------------

/// The findings of one object, sorted by where they are shown.
#[derive(Debug, Default)]
pub struct Findings<'a> {
    /// Findings at a field, by the pointer of the field.
    pub fields: BTreeMap<String, Vec<&'a Issue>>,
    /// Findings at the head of a section: the pointer of the finding is the prefix of several
    /// fields. By the pointer of the finding.
    pub sections: BTreeMap<String, Vec<&'a Issue>>,
    /// The other findings of the object: the block at the top of the tab.
    pub rest: Vec<&'a Issue>,
}

/// The findings of several objects together, for fields that show what they have in common: a
/// finding of any of them is shown, and one that belongs to a field of only one of them is not
/// lost because another object comes first.
#[must_use]
pub fn findings_of_all<'a>(
    issues: &'a [Issue],
    targets: &[&EntityPath],
    pointers: &[&str],
) -> Findings<'a> {
    let mut all = Findings::default();
    for target in targets {
        let one = findings_of(issues, target, pointers);
        for (pointer, list) in one.fields {
            all.fields.entry(pointer).or_default().extend(list);
        }
        for (pointer, list) in one.sections {
            all.sections.entry(pointer).or_default().extend(list);
        }
        all.rest.extend(one.rest);
    }
    all
}

/// The last member of a JSON pointer.
fn last_member(pointer: &str) -> &str {
    pointer.rsplit('/').next().unwrap_or("")
}

/// Whether `location` is the object `target` itself.
fn is_object(location: &IssueLoc, target: &EntityPath) -> bool {
    match (location, target) {
        (IssueLoc::Job, EntityPath::Job) => true,
        (IssueLoc::Product { id }, EntityPath::Product { id: other }) => id == other,
        (IssueLoc::Part { id }, EntityPath::Part { id: other }) => id == other,
        (IssueLoc::Layout { id }, EntityPath::Layout { id: other }) => id == other,
        (IssueLoc::Page { id }, EntityPath::Page { id: other }) => id == other,
        (
            IssueLoc::Mark { layout, id },
            EntityPath::Mark {
                layout: other_layout,
                id: other,
            },
        ) => layout == other_layout && id == other,
        _ => false,
    }
}

/// Sorts the findings of the job that belong to `target` by field, section head and rest.
/// `pointers` are the pointers of the fields the tab shows.
///
/// A finding belongs to a field when its location is `field { path }` with the same target and
/// pointer, or the object itself and its argument `field` equals the last member of the pointer
/// (`work_style` for `/sheet/work_style`). When the pointer of a finding is the prefix of
/// several fields it stands at the head of their section; every other finding of the object
/// goes to the rest.
#[must_use]
pub fn findings_of<'a>(
    issues: &'a [Issue],
    target: &EntityPath,
    pointers: &[&str],
) -> Findings<'a> {
    let mut found = Findings::default();
    for issue in issues {
        let own_pointer = match &issue.location {
            IssueLoc::Field { path } if path.target == *target => Some(path.pointer.as_str()),
            location if is_object(location, target) => issue.args.get("field").and_then(|name| {
                pointers
                    .iter()
                    .copied()
                    .find(|pointer| last_member(pointer) == name)
            }),
            _ => continue,
        };
        let Some(pointer) = own_pointer else {
            found.rest.push(issue);
            continue;
        };
        if pointers.contains(&pointer) {
            found
                .fields
                .entry(pointer.to_owned())
                .or_default()
                .push(issue);
            continue;
        }
        let under = format!("{pointer}/");
        let several = pointers.iter().filter(|p| p.starts_with(&under)).count() > 1;
        if several {
            found
                .sections
                .entry(pointer.to_owned())
                .or_default()
                .push(issue);
        } else if let Some(only) = pointers.iter().find(|p| p.starts_with(&under)) {
            found
                .fields
                .entry((*only).to_owned())
                .or_default()
                .push(issue);
        } else {
            found.rest.push(issue);
        }
    }
    found
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
