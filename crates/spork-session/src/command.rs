// SPDX-License-Identifier: GPL-3.0-or-later

//! Commands that change a job (plan 4.9). Every change of a job goes through a command, so it
//! can be undone, recorded and sent over any transport.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use spork_model::common::EntityPath;
use spork_model::job::{CoverSource, PageKind, ReadingDirection, SpreadHalf};
use spork_model::layout::{BackPattern, Generator, SlotContent, SlotKey, SlotOverride};
use spork_model::marks::{MarkDefRef, MarkInstance};
use spork_model::suggest::Suggestion;
use spork_model::{
    AssetId, Job, Layout, LayoutId, LibrarySnapshots, LogicalPage, MarkId, PageId, PartId, Product,
    ProductId, ProductPart, PropertyPath, SourceDoc, SourceId,
};

use crate::pointer;

/// A change of a job.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    /// Sets one field of an entity, e.g. from the inspector.
    SetProperty {
        /// Entity and field.
        path: PropertyPath,
        /// New value in the job file format.
        value: Value,
    },
    /// Adds a source document.
    AddSource {
        /// The source.
        source: SourceDoc,
    },
    /// Removes a source and its pages.
    RemoveSource {
        /// Source.
        id: SourceId,
    },
    /// Adds logical pages to the pool, and optionally to a part.
    AddPages {
        /// The pages.
        pages: Vec<LogicalPage>,
        /// Part that gets the pages in its order.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        part: Option<PartId>,
        /// Position in the part; appended when missing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<u32>,
    },
    /// Removes logical pages from the pool and from all parts.
    RemovePages {
        /// The pages.
        ids: Vec<PageId>,
    },
    /// Splits reader spreads into single pages (plan 5.22). Each page gives way to two pages
    /// of the same source page that show its left and right half, in its place in the pool
    /// and in every part; parts of right-to-left products read the right half first.
    SplitSpreads {
        /// Pages to split, with the ids of their halves.
        pages: Vec<SpreadSplit>,
    },
    /// Sets the pages of a part and their order.
    SetPartPages {
        /// Part.
        part: PartId,
        /// Pages in reading order.
        pages: Vec<PageId>,
    },
    /// Adds a product.
    AddProduct {
        /// The product.
        product: Product,
    },
    /// Removes a product with its parts.
    RemoveProduct {
        /// Product.
        id: ProductId,
    },
    /// Adds a part to a product.
    AddPart {
        /// Product.
        product: ProductId,
        /// The part.
        part: ProductPart,
    },
    /// Removes a part.
    RemovePart {
        /// Part.
        id: PartId,
    },
    /// Adds a layout.
    AddLayout {
        /// The layout.
        layout: Box<Layout>,
        /// Position; appended when missing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<u32>,
    },
    /// Removes a layout.
    RemoveLayout {
        /// Layout.
        id: LayoutId,
    },
    /// Moves a layout to another position.
    MoveLayout {
        /// Layout.
        id: LayoutId,
        /// New position.
        to: u32,
    },
    /// Adds a mark to a layout.
    AddMark {
        /// Layout.
        layout: LayoutId,
        /// The mark.
        mark: MarkInstance,
    },
    /// Removes a mark from a layout.
    RemoveMark {
        /// Layout.
        layout: LayoutId,
        /// Mark.
        id: MarkId,
    },
    /// Sets the manual change of one slot, replacing an earlier one.
    SetSlotOverride {
        /// Layout.
        layout: LayoutId,
        /// The change.
        #[serde(rename = "override")]
        value: SlotOverride,
    },
    /// Removes the manual change of one slot.
    ClearSlotOverride {
        /// Layout.
        layout: LayoutId,
        /// Slot.
        slot: SlotKey,
    },
    /// Replaces the whole job, e.g. when a template is applied. The id must stay the same.
    ReplaceJob {
        /// The new job.
        job: Box<Job>,
    },
    /// Moves pages in the pool to `to`: before the page at that position counted without the
    /// moved ones. The moved pages keep their order; parts are not changed.
    MovePages {
        /// Pages.
        pages: Vec<PageId>,
        /// New position.
        to: u32,
    },
    /// Copies a layout. Its marks get new ids derived from `new_id` and their old ids.
    DuplicateLayout {
        /// Layout to copy.
        id: LayoutId,
        /// Id of the copy.
        new_id: LayoutId,
        /// Position; right after the original when missing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<u32>,
    },
    /// Removes the overrides of a layout: all, or those of the slots named.
    ClearSlotOverrides {
        /// Layout.
        layout: LayoutId,
        /// Slots; all when missing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slots: Option<Vec<SlotKey>>,
    },
    /// Takes over a suggestion of the auto-planning (plan 5.14).
    ApplySuggestion {
        /// The suggestion.
        suggestion: Box<Suggestion>,
    },
}

/// A page to split into two halves, and the ids of the halves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpreadSplit {
    /// The spread page.
    pub page: PageId,
    /// Id of the page showing the left half.
    pub left: PageId,
    /// Id of the page showing the right half.
    pub right: PageId,
}

/// Why a command could not be applied. The job is unchanged then.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    /// The entity does not exist.
    #[error("{0} does not exist")]
    NotFound(String),
    /// The id exists already.
    #[error("{0} exists already")]
    Duplicate(String),
    /// Ids cannot be changed.
    #[error("ids cannot be changed")]
    IdImmutable,
    /// The field cannot be set with `SetProperty`.
    #[error("{0} cannot be set as a property; use its own command")]
    NotAProperty(String),
    /// The value does not fit the field.
    #[error("invalid value at {pointer}: {message}")]
    InvalidValue {
        /// JSON pointer.
        pointer: String,
        /// Details.
        message: String,
    },
}

/// Text of a history entry: Fluent id and arguments (`history-…` in `resources/i18n`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Label {
    /// Fluent message id.
    pub key: String,
    /// Arguments.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub args: BTreeMap<String, String>,
}

impl Label {
    /// A label without arguments.
    #[must_use]
    pub fn new(key: &str) -> Self {
        Self {
            key: key.to_owned(),
            args: BTreeMap::new(),
        }
    }

    /// Adds an argument.
    #[must_use]
    pub fn arg(mut self, name: &str, value: impl std::fmt::Display) -> Self {
        self.args.insert(name.to_owned(), format!("{value}"));
        self
    }
}

/// Fluent ids of all command labels, for completeness checks.
pub const LABEL_KEYS: &[&str] = &[
    "history-open",
    "history-set-property",
    "history-add-source",
    "history-remove-source",
    "history-add-pages",
    "history-remove-pages",
    "history-split-spreads",
    "history-set-part-pages",
    "history-add-product",
    "history-remove-product",
    "history-add-part",
    "history-duplicate-pages",
    "history-reverse-pages",
    "history-assign-part",
    "history-remove-part",
    "history-add-layout",
    "history-remove-layout",
    "history-move-layout",
    "history-add-mark",
    "history-remove-mark",
    "history-set-slot-override",
    "history-clear-slot-override",
    "history-replace-job",
    "history-move-pages",
    "history-duplicate-layout",
    "history-clear-overrides",
    "history-apply-suggestion",
    "history-apply-template",
    "history-apply-asset",
    "history-add-sources",
    "history-replace-source",
    "history-check-sources",
    "history-relink-sources",
    "history-source-pages",
    "history-move-slots",
    "history-align-slots",
    "history-transform-slot",
    "history-drag-gutter",
    "history-move-block",
    "history-move-mark",
    "history-guide",
    "history-duplicate-items",
    "history-grid-size",
    "history-assign-pages",
    "history-swap-slots",
    "history-split-by-size",
    "history-edit-mark",
    "history-reorder-marks",
    "history-add-marks",
    "history-detach-mark",
    "history-link-mark",
    "history-unpack-mark-set",
    "history-remove-mark-set",
    "history-edit-fold-scheme",
    "history-edit-signature-plan",
    "history-edit-creep",
    "history-edit-gang-items",
    "history-add-gang-product",
    "history-apply-output-profile",
    "history-apply-registration",
];

fn short_value(value: &Value) -> String {
    let text = match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    if text.chars().count() > 40 {
        let cut: String = text.chars().take(39).collect();
        format!("{cut}…")
    } else {
        text
    }
}

impl Command {
    /// The history text of this command.
    #[must_use]
    pub fn label(&self) -> Label {
        match self {
            Command::SetProperty { path, value } => {
                let field = pointer::tokens(&path.pointer)
                    .ok()
                    .and_then(|t| t.last().cloned())
                    .unwrap_or_default();
                Label::new("history-set-property")
                    .arg("field", field)
                    .arg("value", short_value(value))
            }
            Command::AddSource { source } => {
                Label::new("history-add-source").arg("name", file_name(&source.path_abs))
            }
            Command::RemoveSource { .. } => Label::new("history-remove-source"),
            Command::AddPages { pages, .. } => {
                Label::new("history-add-pages").arg("count", pages.len())
            }
            Command::RemovePages { ids } => {
                Label::new("history-remove-pages").arg("count", ids.len())
            }
            Command::SplitSpreads { pages } => {
                Label::new("history-split-spreads").arg("count", pages.len())
            }
            Command::SetPartPages { .. } => Label::new("history-set-part-pages"),
            Command::AddProduct { product } => {
                Label::new("history-add-product").arg("name", &product.name)
            }
            Command::RemoveProduct { .. } => Label::new("history-remove-product"),
            Command::AddPart { part, .. } => Label::new("history-add-part").arg("name", &part.name),
            Command::RemovePart { .. } => Label::new("history-remove-part"),
            Command::AddLayout { layout, .. } => {
                Label::new("history-add-layout").arg("name", &layout.name)
            }
            Command::RemoveLayout { .. } => Label::new("history-remove-layout"),
            Command::MoveLayout { .. } => Label::new("history-move-layout"),
            Command::AddMark { .. } => Label::new("history-add-mark"),
            Command::RemoveMark { .. } => Label::new("history-remove-mark"),
            Command::SetSlotOverride { .. } => Label::new("history-set-slot-override"),
            Command::ClearSlotOverride { .. } => Label::new("history-clear-slot-override"),
            Command::ReplaceJob { .. } => Label::new("history-replace-job"),
            Command::MovePages { pages, .. } => {
                Label::new("history-move-pages").arg("count", pages.len())
            }
            Command::DuplicateLayout { .. } => Label::new("history-duplicate-layout"),
            Command::ClearSlotOverrides { .. } => Label::new("history-clear-overrides"),
            Command::ApplySuggestion { .. } => Label::new("history-apply-suggestion"),
        }
    }

    /// Applies the command. On error the job may be partly changed; callers apply commands to
    /// a copy (cheap thanks to persistent lists) and keep it only on success.
    ///
    /// # Errors
    /// When an entity is missing, an id is taken, or a value does not fit.
    pub fn apply(&self, job: &mut Job) -> Result<(), CommandError> {
        match self {
            Command::SetProperty { path, value } => set_property(job, path, value.clone()),
            Command::AddSource { source } => {
                if job.source(source.id).is_some() {
                    return Err(CommandError::Duplicate(format!("source {}", source.id)));
                }
                job.sources.push_back(source.clone());
                Ok(())
            }
            Command::RemoveSource { id } => {
                let i = job
                    .sources
                    .iter()
                    .position(|s| s.id == *id)
                    .ok_or_else(|| CommandError::NotFound(format!("source {id}")))?;
                job.sources.remove(i);
                let pages: Vec<PageId> = job
                    .pages
                    .iter()
                    .filter(|p| matches!(p.kind, PageKind::Content { source, .. } if source == *id))
                    .map(|p| p.id)
                    .collect();
                remove_pages(job, &pages);
                Ok(())
            }
            Command::AddPages { pages, part, at } => add_pages(job, pages, *part, *at),
            Command::RemovePages { ids } => {
                if let Some(missing) = ids.iter().find(|id| job.page(**id).is_none()) {
                    return Err(CommandError::NotFound(format!("page {missing}")));
                }
                remove_pages(job, ids);
                Ok(())
            }
            Command::SplitSpreads { pages } => split_spreads(job, pages),
            Command::SetPartPages { part, pages } => {
                if let Some(missing) = pages.iter().find(|id| job.page(**id).is_none()) {
                    return Err(CommandError::NotFound(format!("page {missing}")));
                }
                let target = part_mut(job, *part)?;
                target.pages = pages.iter().copied().collect();
                Ok(())
            }
            Command::AddProduct { product } => {
                if job.products.iter().any(|p| p.id == product.id) {
                    return Err(CommandError::Duplicate(format!("product {}", product.id)));
                }
                if let Some(part) = product.parts.iter().find(|p| job.part(p.id).is_some()) {
                    return Err(CommandError::Duplicate(format!("part {}", part.id)));
                }
                job.products.push_back(product.clone());
                Ok(())
            }
            Command::RemoveProduct { id } => {
                let i = product_index(job, *id)?;
                let product = job.products.remove(i);
                for part in &product.parts {
                    forget_part(job, part.id);
                }
                for layout in &mut job.layouts {
                    if let Generator::Gang { items, .. } = &mut layout.generator {
                        items.retain(|item| item.product != *id);
                    }
                }
                Ok(())
            }
            Command::AddPart { product, part } => {
                if job.part(part.id).is_some() {
                    return Err(CommandError::Duplicate(format!("part {}", part.id)));
                }
                let i = product_index(job, *product)?;
                job.products[i].parts.push_back(part.clone());
                Ok(())
            }
            Command::RemovePart { id } => {
                let (pi, qi) = part_index(job, *id)?;
                job.products[pi].parts.remove(qi);
                forget_part(job, *id);
                Ok(())
            }
            Command::AddLayout { layout, at } => {
                if job.layouts.iter().any(|l| l.id == layout.id) {
                    return Err(CommandError::Duplicate(format!("layout {}", layout.id)));
                }
                let at = position(*at, job.layouts.len());
                job.layouts.insert(at, (**layout).clone());
                Ok(())
            }
            Command::RemoveLayout { id } => {
                let i = layout_index(job, *id)?;
                job.layouts.remove(i);
                Ok(())
            }
            Command::MoveLayout { id, to } => {
                let i = layout_index(job, *id)?;
                let layout = job.layouts.remove(i);
                let to = position(Some(*to), job.layouts.len());
                job.layouts.insert(to, layout);
                Ok(())
            }
            Command::AddMark { layout, mark } => {
                let l = layout_mut(job, *layout)?;
                if l.marks.iter().any(|m| m.id == mark.id) {
                    return Err(CommandError::Duplicate(format!("mark {}", mark.id)));
                }
                l.marks.push(mark.clone());
                Ok(())
            }
            Command::RemoveMark { layout, id } => {
                let l = layout_mut(job, *layout)?;
                let i = l
                    .marks
                    .iter()
                    .position(|m| m.id == *id)
                    .ok_or_else(|| CommandError::NotFound(format!("mark {id}")))?;
                l.marks.remove(i);
                Ok(())
            }
            Command::SetSlotOverride { layout, value } => {
                let l = layout_mut(job, *layout)?;
                l.overrides.retain(|o| o.slot != value.slot);
                l.overrides.push(*value);
                l.overrides.sort_by_key(|o| o.slot);
                Ok(())
            }
            Command::ClearSlotOverride { layout, slot } => {
                let l = layout_mut(job, *layout)?;
                l.overrides.retain(|o| o.slot != *slot);
                Ok(())
            }
            Command::ReplaceJob { job: new } => {
                if new.id != job.id {
                    return Err(CommandError::IdImmutable);
                }
                *job = (**new).clone();
                Ok(())
            }
            Command::MovePages { pages, to } => {
                if let Some(missing) = pages.iter().find(|id| job.page(**id).is_none()) {
                    return Err(CommandError::NotFound(format!("page {missing}")));
                }
                let moved: Vec<LogicalPage> = job
                    .pages
                    .iter()
                    .filter(|p| pages.contains(&p.id))
                    .cloned()
                    .collect();
                job.pages.retain(|p| !pages.contains(&p.id));
                let at = position(Some(*to), job.pages.len());
                for (offset, page) in moved.into_iter().enumerate() {
                    job.pages.insert(at + offset, page);
                }
                Ok(())
            }
            Command::DuplicateLayout { id, new_id, at } => {
                if job.layouts.iter().any(|l| l.id == *new_id) {
                    return Err(CommandError::Duplicate(format!("layout {new_id}")));
                }
                let i = layout_index(job, *id)?;
                let mut copy = job.layouts[i].clone();
                copy.id = *new_id;
                for mark in &mut copy.marks {
                    mark.id = derived_mark_id(*new_id, mark.id);
                }
                let at = position(
                    Some(at.unwrap_or(u32::try_from(i + 1).unwrap_or(u32::MAX))),
                    job.layouts.len(),
                );
                job.layouts.insert(at, copy);
                Ok(())
            }
            Command::ClearSlotOverrides { layout, slots } => {
                let l = layout_mut(job, *layout)?;
                match slots {
                    Some(slots) => l.overrides.retain(|o| !slots.contains(&o.slot)),
                    None => l.overrides.clear(),
                }
                Ok(())
            }
            Command::ApplySuggestion { suggestion } => {
                spork_engine::suggest::apply(job, suggestion);
                Ok(())
            }
        }
    }
}

/// Id of the copy of mark `old` in the layout copy `layout`: the same on every system
/// (ADR-0016), different for every copy.
fn derived_mark_id(layout: LayoutId, old: MarkId) -> MarkId {
    let mut h = blake3::Hasher::new_derive_key("spork-imposer duplicated mark id v1");
    h.update(layout.0.as_bytes());
    h.update(old.0.as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&h.finalize().as_bytes()[..16]);
    MarkId(uuid::Uuid::new_v8(bytes))
}

fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned()
}

fn position(at: Option<u32>, len: usize) -> usize {
    at.map_or(len, |a| (a as usize).min(len))
}

fn add_pages(
    job: &mut Job,
    pages: &[LogicalPage],
    part: Option<PartId>,
    at: Option<u32>,
) -> Result<(), CommandError> {
    let mut seen = std::collections::BTreeSet::new();
    for page in pages {
        if job.page(page.id).is_some() || !seen.insert(page.id) {
            return Err(CommandError::Duplicate(format!("page {}", page.id)));
        }
    }
    if let Some(part) = part {
        let target = part_mut(job, part)?;
        let start = position(at, target.pages.len());
        for (at, page) in (start..).zip(pages) {
            target.pages.insert(at, page.id);
        }
    }
    for page in pages {
        job.pages.push_back(page.clone());
    }
    Ok(())
}

fn split_spreads(job: &mut Job, splits: &[SpreadSplit]) -> Result<(), CommandError> {
    let mut seen = std::collections::BTreeSet::new();
    for split in splits {
        let page = job
            .page(split.page)
            .ok_or_else(|| CommandError::NotFound(format!("page {}", split.page)))?;
        let invalid = |message: &str| CommandError::InvalidValue {
            pointer: format!("/pages/{}", split.page),
            message: message.to_owned(),
        };
        if !matches!(page.kind, PageKind::Content { .. }) {
            return Err(invalid("only pages of a source can be split"));
        }
        if page.adjust.spread_half.is_some() {
            return Err(invalid("the page is half of a spread already"));
        }
        if page_referenced(job, split.page) {
            return Err(invalid("a cover or a slot shows the page"));
        }
        for id in [split.left, split.right] {
            if job.page(id).is_some() || !seen.insert(id) {
                return Err(CommandError::Duplicate(format!("page {id}")));
            }
        }
        if !seen.insert(split.page) {
            return Err(CommandError::Duplicate(format!("page {}", split.page)));
        }
    }
    for split in splits {
        let Some(at) = job.pages.iter().position(|p| p.id == split.page) else {
            continue;
        };
        let page = job.pages.remove(at);
        let half = |id: PageId, side: SpreadHalf| {
            let mut p = page.clone();
            p.id = id;
            p.label = None;
            p.adjust.spread_half = Some(side);
            p
        };
        job.pages.insert(at, half(split.right, SpreadHalf::Right));
        job.pages.insert(at, half(split.left, SpreadHalf::Left));
        for product in &mut job.products {
            let order = match product.reading_direction {
                ReadingDirection::Ltr => [split.left, split.right],
                ReadingDirection::Rtl => [split.right, split.left],
            };
            for part in &mut product.parts {
                while let Some(i) = part.pages.iter().position(|p| *p == split.page) {
                    part.pages.remove(i);
                    part.pages.insert(i, order[1]);
                    part.pages.insert(i, order[0]);
                }
            }
        }
    }
    Ok(())
}

/// Whether `split_spreads` takes the page: a content page that is not half of a spread already
/// and that no cover spread, manual slot or step-and-repeat back shows.
#[must_use]
pub fn splittable(job: &Job, id: PageId) -> bool {
    job.pages.iter().any(|p| {
        p.id == id && matches!(p.kind, PageKind::Content { .. }) && p.adjust.spread_half.is_none()
    }) && !page_referenced(job, id)
}

/// Whether a cover spread, a manual slot or a step-and-repeat back shows `id`.
fn page_referenced(job: &Job, id: PageId) -> bool {
    let cover = job.products.iter().flat_map(|p| &p.parts).any(|part| {
        part.cover.as_ref().is_some_and(|c| {
            matches!(c.source, CoverSource::Spread { outside, inside } if outside == id || inside == Some(id))
        })
    });
    let layout = job.layouts.iter().any(|l| match &l.generator {
        Generator::Manual { slots } => slots
            .iter()
            .any(|s| matches!(s.content, SlotContent::Page { page } if page == id)),
        Generator::StepRepeat { back, .. } => {
            matches!(back, BackPattern::SamePage { page } if *page == id)
        }
        _ => false,
    });
    cover || layout
}

fn remove_pages(job: &mut Job, ids: &[PageId]) {
    let ids: std::collections::BTreeSet<PageId> = ids.iter().copied().collect();
    job.pages.retain(|p| !ids.contains(&p.id));
    for product in &mut job.products {
        for part in &mut product.parts {
            if part.pages.iter().any(|p| ids.contains(p)) {
                part.pages.retain(|p| !ids.contains(p));
            }
        }
    }
    // References to a removed page fall back to what needs no page: a cover from single
    // pages (flaps kept), no inside spread, an empty back, an empty slot.
    for product in &mut job.products {
        for part in &mut product.parts {
            if let Some(cover) = &mut part.cover
                && let CoverSource::Spread { outside, inside } = &mut cover.source
            {
                if ids.contains(outside) {
                    cover.source = CoverSource::SinglePages;
                } else if inside.is_some_and(|p| ids.contains(&p)) {
                    *inside = None;
                }
            }
        }
    }
    for layout in &mut job.layouts {
        match &mut layout.generator {
            Generator::Manual { slots } => {
                for slot in slots {
                    if matches!(slot.content, SlotContent::Page { page } if ids.contains(&page)) {
                        slot.content = SlotContent::Empty;
                    }
                }
            }
            Generator::StepRepeat { back, .. } => {
                if matches!(back, BackPattern::SamePage { page } if ids.contains(page)) {
                    *back = BackPattern::None;
                }
            }
            _ => {}
        }
    }
}

/// Removes references to a removed part. A mark shown only for removed parts would appear
/// nowhere and goes too; an empty part list would mean "all parts".
fn forget_part(job: &mut Job, id: PartId) {
    for layout in &mut job.layouts {
        if layout.parts.contains(&id) {
            layout.parts.retain(|p| *p != id);
        }
        let mentions = |mark: &MarkInstance| matches!(&mark.def, MarkDefRef::Inline { def } if def.visibility.parts.contains(&id));
        if !layout.marks.iter().any(mentions) {
            continue;
        }
        layout.marks.retain_mut(|mark| {
            if let MarkDefRef::Inline { def } = &mut mark.def {
                let parts = &mut def.visibility.parts;
                if parts.contains(&id) {
                    parts.retain(|p| *p != id);
                    return !parts.is_empty();
                }
            }
            true
        });
    }
}

fn product_index(job: &Job, id: ProductId) -> Result<usize, CommandError> {
    job.products
        .iter()
        .position(|p| p.id == id)
        .ok_or_else(|| CommandError::NotFound(format!("product {id}")))
}

fn part_index(job: &Job, id: PartId) -> Result<(usize, usize), CommandError> {
    job.products
        .iter()
        .enumerate()
        .find_map(|(i, p)| p.parts.iter().position(|q| q.id == id).map(|j| (i, j)))
        .ok_or_else(|| CommandError::NotFound(format!("part {id}")))
}

fn part_mut(job: &mut Job, id: PartId) -> Result<&mut ProductPart, CommandError> {
    let (i, j) = part_index(job, id)?;
    Ok(&mut job.products[i].parts[j])
}

fn layout_index(job: &Job, id: LayoutId) -> Result<usize, CommandError> {
    job.layouts
        .iter()
        .position(|l| l.id == id)
        .ok_or_else(|| CommandError::NotFound(format!("layout {id}")))
}

fn layout_mut(job: &mut Job, id: LayoutId) -> Result<&mut Layout, CommandError> {
    let i = layout_index(job, id)?;
    Ok(&mut job.layouts[i])
}

/// Sets a field of an entity by going through its JSON form, so the same rules apply as when
/// loading a file.
fn edit<T: Serialize + DeserializeOwned>(
    entity: &mut T,
    pointer: &str,
    value: Value,
) -> Result<(), CommandError> {
    let invalid = |message: String| CommandError::InvalidValue {
        pointer: pointer.to_owned(),
        message,
    };
    let mut json = serde_json::to_value(&*entity).map_err(|e| invalid(e.to_string()))?;
    pointer::set(&mut json, pointer, value).map_err(invalid)?;
    *entity = serde_json::from_value(json).map_err(|e| invalid(e.to_string()))?;
    Ok(())
}

/// Edits the job's copies of library assets. `null` at `/<kind>/<id>` removes a copy, and every
/// copy must sit under its own id.
fn set_override(
    overrides: &mut LibrarySnapshots,
    pointer: &str,
    value: Value,
) -> Result<(), CommandError> {
    const KINDS: [&str; 7] = [
        "presses",
        "papers",
        "sheet_formats",
        "fold_schemes",
        "mark_defs",
        "mark_sets",
        "output_profiles",
    ];
    let invalid = |message: String| CommandError::InvalidValue {
        pointer: pointer.to_owned(),
        message,
    };
    let tokens = pointer::tokens(pointer).map_err(invalid)?;
    let mut json = serde_json::to_value(&*overrides).map_err(|e| invalid(e.to_string()))?;
    if let Value::Object(kinds) = &mut json {
        for kind in KINDS {
            kinds
                .entry(kind)
                .or_insert_with(|| Value::Object(serde_json::Map::new()));
        }
    }
    if let ([kind, id], true) = (tokens.as_slice(), value.is_null()) {
        let removed = json
            .get_mut(kind)
            .and_then(Value::as_object_mut)
            .and_then(|copies| copies.remove(id));
        if removed.is_none() {
            return Err(CommandError::NotFound(format!("copy {kind}/{id}")));
        }
    } else {
        pointer::set(&mut json, pointer, value).map_err(invalid)?;
    }
    let changed: LibrarySnapshots =
        serde_json::from_value(json).map_err(|e| invalid(e.to_string()))?;
    if let Some(key) = misplaced_copy(&changed) {
        return Err(invalid(format!("the copy under {key} has another id")));
    }
    *overrides = changed;
    Ok(())
}

/// The first key whose asset carries another id.
fn misplaced_copy(o: &LibrarySnapshots) -> Option<String> {
    fn find<T>(
        kind: &str,
        copies: &BTreeMap<AssetId, T>,
        id: impl Fn(&T) -> &AssetId,
    ) -> Option<String> {
        copies
            .iter()
            .find(|(key, asset)| *key != id(asset))
            .map(|(key, _)| format!("{kind}/{key}"))
    }
    find("presses", &o.presses, |a| &a.id)
        .or_else(|| find("papers", &o.papers, |a| &a.id))
        .or_else(|| find("sheet_formats", &o.sheet_formats, |a| &a.id))
        .or_else(|| find("fold_schemes", &o.fold_schemes, |a| &a.id))
        .or_else(|| find("mark_defs", &o.mark_defs, |a| &a.id))
        .or_else(|| find("mark_sets", &o.mark_sets, |a| &a.id))
        .or_else(|| find("output_profiles", &o.output_profiles, |a| &a.id))
}

fn set_property(job: &mut Job, path: &PropertyPath, value: Value) -> Result<(), CommandError> {
    let tokens = pointer::tokens(&path.pointer).map_err(|message| CommandError::InvalidValue {
        pointer: path.pointer.clone(),
        message,
    })?;
    if tokens.first().is_some_and(|t| t == "id") {
        return Err(CommandError::IdImmutable);
    }
    let p = path.pointer.as_str();
    let check_id = |before: String, after: String| {
        if before == after {
            Ok(())
        } else {
            Err(CommandError::IdImmutable)
        }
    };
    match &path.target {
        EntityPath::Job => {
            let Some(first) = tokens.first() else {
                return Err(CommandError::NotAProperty("the whole job".into()));
            };
            let rest = &p[first.len() + 1..];
            match first.as_str() {
                "meta" => edit(&mut job.meta, rest, value),
                "output" => edit(&mut job.output, rest, value),
                "exports" => edit(&mut job.exports, rest, value),
                "mark_sets" => edit(&mut job.mark_sets, rest, value),
                "data" => edit(&mut job.data, rest, value),
                "overrides" => set_override(&mut job.overrides, rest, value),
                other => Err(CommandError::NotAProperty(other.to_owned())),
            }
        }
        EntityPath::Source { id } => {
            let i = job
                .sources
                .iter()
                .position(|s| s.id == *id)
                .ok_or_else(|| CommandError::NotFound(format!("source {id}")))?;
            edit(&mut job.sources[i], p, value)?;
            check_id(id.to_string(), job.sources[i].id.to_string())
        }
        EntityPath::Page { id } => {
            let i = job
                .pages
                .iter()
                .position(|s| s.id == *id)
                .ok_or_else(|| CommandError::NotFound(format!("page {id}")))?;
            edit(&mut job.pages[i], p, value)?;
            check_id(id.to_string(), job.pages[i].id.to_string())
        }
        EntityPath::Product { id } => {
            if tokens.first().is_some_and(|t| t == "parts") {
                return Err(CommandError::NotAProperty("parts".into()));
            }
            let i = product_index(job, *id)?;
            let before: Vec<PartId> = job.products[i].parts.iter().map(|q| q.id).collect();
            edit(&mut job.products[i], p, value)?;
            let after: Vec<PartId> = job.products[i].parts.iter().map(|q| q.id).collect();
            if before != after {
                return Err(CommandError::NotAProperty("parts".into()));
            }
            check_id(id.to_string(), job.products[i].id.to_string())
        }
        EntityPath::Part { id } => {
            let (i, j) = part_index(job, *id)?;
            edit(&mut job.products[i].parts[j], p, value)?;
            let after = job.products[i].parts[j].id;
            if job.products[i].parts[j]
                .pages
                .iter()
                .any(|page| job.page(*page).is_none())
            {
                return Err(CommandError::InvalidValue {
                    pointer: p.to_owned(),
                    message: "unknown page".into(),
                });
            }
            check_id(id.to_string(), after.to_string())
        }
        EntityPath::Layout { id } => {
            let l = layout_mut(job, *id)?;
            edit(l, p, value)?;
            check_id(id.to_string(), l.id.to_string())
        }
        EntityPath::Mark { layout, id } => {
            let l = layout_mut(job, *layout)?;
            let mark = l
                .marks
                .iter_mut()
                .find(|m| m.id == *id)
                .ok_or_else(|| CommandError::NotFound(format!("mark {id}")))?;
            edit(mark, p, value)?;
            check_id(id.to_string(), mark.id.to_string())
        }
    }
}
