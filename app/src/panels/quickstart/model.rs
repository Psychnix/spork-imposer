// SPDX-License-Identifier: GPL-3.0-or-later

//! What the quick start decides, without drawing (`docs/specs/ui/panels-core.md` 11): the cards
//! of the products, the card the pages suggest (11.5) and the requests that make the job of the
//! card (11.3 step 2).

use std::collections::HashSet;

use serde_json::json;
use spork_geom::{Length, Size};
use spork_model::job::{Binding, Job, PartKind, Product, ProductKind, ProductPart, SizeSpec};
use spork_model::layout::SheetSizeSpec;
use spork_model::{
    AssetId, EntityPath, Generator, JobId, Layout, LayoutId, PageId, PartId, ProductId,
    PropertyPath,
};
use spork_session::defaults::{self, LayoutDefaults, LayoutKind};
use spork_session::{Command, DocId, Label, Request, Slice, SliceData};

use crate::panels::pages::model::Model;
use crate::panels::sources::model as sources;
use crate::session::SliceStore;

/// The name of a new document: `base`, else `base 2`, `base 3` … the smallest number that no
/// document of `taken` has.
#[must_use]
pub fn untitled_name(base: &str, taken: &[&str]) -> String {
    if !taken.contains(&base) {
        return base.to_owned();
    }
    (2..)
        .map(|number| format!("{base} {number}"))
        .find(|name| !taken.contains(&name.as_str()))
        .unwrap_or_else(|| base.to_owned())
}

/// Whether `name` is one that [`untitled_name`] makes from `base`.
#[must_use]
pub fn is_untitled(name: &str, base: &str) -> bool {
    name == base
        || name
            .strip_prefix(base)
            .and_then(|rest| rest.strip_prefix(' '))
            .is_some_and(|number| number.parse::<u32>().is_ok_and(|n| n >= 2))
}

/// What the third step does for a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step3 {
    /// The auto-planning suggests layouts.
    Suggestions,
    /// The step makes a layout of this kind and shows it.
    Layout(LayoutKind),
}

/// The cards of the second step (spec 11.4), in the order of the spec.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Card {
    /// Brochure, saddle stitched.
    Brochure,
    /// Book or catalogue, perfect bound.
    Book,
    /// Folded flyer.
    FoldedFlyer,
    /// Business cards and other ganged small products.
    Cards,
    /// Labels and stickers.
    Labels,
    /// Numbered tickets.
    Tickets,
    /// Poster in tiles.
    Poster,
    /// Calendar.
    Calendar,
    /// Several jobs on one sheet.
    Gang,
    /// Free placement.
    FreeMount,
    /// Start from a template.
    Template,
}

impl Card {
    /// Every card, in the order they are shown.
    pub const ALL: [Self; 11] = [
        Self::Brochure,
        Self::Book,
        Self::FoldedFlyer,
        Self::Cards,
        Self::Labels,
        Self::Tickets,
        Self::Poster,
        Self::Calendar,
        Self::Gang,
        Self::FreeMount,
        Self::Template,
    ];

    /// The word the texts of the card carry (`quickstart-card-<key>`).
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Brochure => "brochure",
            Self::Book => "book",
            Self::FoldedFlyer => "folded",
            Self::Cards => "cards",
            Self::Labels => "labels",
            Self::Tickets => "tickets",
            Self::Poster => "poster",
            Self::Calendar => "calendar",
            Self::Gang => "gang",
            Self::FreeMount => "free",
            Self::Template => "template",
        }
    }

    /// Whether the app does the card yet. The others wait for the parts of the app they need
    /// (numbering marks, the editor of ganged forms); they are shown
    /// and cannot be chosen.
    #[must_use]
    pub fn available(self) -> bool {
        !matches!(self, Self::Tickets | Self::Calendar | Self::Gang)
    }

    /// What the third step does.
    #[must_use]
    pub fn step3(self) -> Step3 {
        match self {
            Self::Poster => Step3::Layout(LayoutKind::Tiling),
            Self::FreeMount => Step3::Layout(LayoutKind::Manual),
            Self::Tickets => Step3::Layout(LayoutKind::CutStack),
            Self::Calendar => Step3::Layout(LayoutKind::NUpSequential),
            Self::Gang => Step3::Layout(LayoutKind::Gang),
            // The auto-planning knows folded products only as montage pages (whole outsides
            // and insides); the pages of this card are single panels.
            Self::FoldedFlyer => Step3::Layout(LayoutKind::Signature),
            Self::Brochure | Self::Book | Self::Cards | Self::Labels => Step3::Suggestions,
            Self::Template => Step3::Layout(LayoutKind::StepRepeat),
        }
    }

    /// The part the card makes.
    #[must_use]
    pub fn part_kind(self) -> PartKind {
        match self {
            Self::Brochure | Self::Book | Self::Calendar => PartKind::Body,
            _ => PartKind::Flat,
        }
    }

    /// The fold scheme of a folded flyer of `pages` pages; `None` for a number of pages no scheme
    /// of the card does.
    #[must_use]
    pub fn fold_scheme(pages: usize) -> Option<&'static str> {
        match pages {
            4 => Some("fold.single-4"),
            6 => Some("fold.zigzag-6"),
            8 => Some("fold.gate-8"),
            _ => None,
        }
    }

    /// The next card in the order they are shown (`forward`) or the one before, that can be
    /// chosen for `pages` pages; `None` at the end of the row (the arrow keys of the cards).
    #[must_use]
    pub fn neighbour(from: Self, forward: bool, pages: usize) -> Option<Self> {
        let at = Self::ALL.iter().position(|card| *card == from)?;
        if forward {
            Self::ALL[at + 1..]
                .iter()
                .copied()
                .find(|card| card.chooseable(pages))
        } else {
            Self::ALL[..at]
                .iter()
                .rev()
                .copied()
                .find(|card| card.chooseable(pages))
        }
    }

    /// Whether the card can be chosen for `pages` pages.
    #[must_use]
    pub fn chooseable(self, pages: usize) -> bool {
        self.available() && (self != Self::FoldedFlyer || Self::fold_scheme(pages).is_some())
    }

    /// The product of the card, or `None` for a card that makes none.
    fn product(
        self,
        id: ProductId,
        name: &str,
        pages: usize,
        size: Option<Size<Length>>,
    ) -> Option<Product> {
        let (kind, binding) = match self {
            Self::Brochure => (
                ProductKind::Bound,
                Binding::SaddleStitch {
                    lip: Length::mm(0.0),
                },
            ),
            Self::Book => (
                ProductKind::Bound,
                Binding::PerfectBound {
                    milling: Length::mm(3.0),
                },
            ),
            Self::FoldedFlyer => (
                ProductKind::Folded {
                    fold: AssetId::new(Self::fold_scheme(pages)?).ok()?,
                },
                Binding::None,
            ),
            Self::Cards | Self::Labels | Self::Poster | Self::FreeMount => {
                (ProductKind::Flat, Binding::None)
            }
            Self::Tickets | Self::Calendar | Self::Gang | Self::Template => return None,
        };
        let mut product = Product::new(id, name, kind);
        product.binding = binding;
        if let Some(size) = size {
            product.finished_size = SizeSpec::Fixed { size };
        }
        Some(product)
    }
}

/// Why a card is the suggested one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hint {
    /// Nothing to add.
    None,
    /// The number of pages does not fit a brochure: blank pages are added.
    BlankPages,
}

/// The card the pages suggest (spec 11.5): `pages` is the number of pages of the new sources,
/// `size_mm` the finished size of the first page.
#[must_use]
pub fn suggested(pages: usize, size_mm: Option<(f64, f64)>) -> (Card, Hint) {
    let (w, h) = size_mm.unwrap_or((0.0, 0.0));
    let (long, short) = (w.max(h), w.min(h));
    if pages <= 2 {
        if long <= 100.0 && size_mm.is_some() {
            return (Card::Cards, Hint::None);
        }
        if short >= 420.0 {
            return (Card::Poster, Hint::None);
        }
        return (Card::Cards, Hint::None);
    }
    if pages > 64 {
        return (Card::Book, Hint::None);
    }
    if pages.is_multiple_of(4) {
        (Card::Brochure, Hint::None)
    } else {
        (Card::Brochure, Hint::BlankPages)
    }
}

/// What the slices of the document tell the quick start.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// The pages that no part holds yet, in the order of the pool: the pages of the new sources.
    pub pages: Vec<PageId>,
    /// Whether a product exists already (the quick start makes the first one only).
    pub has_product: bool,
    /// The number of sources.
    pub sources: usize,
    /// The finished size of the first page that has one, in points.
    pub size_pt: Option<(f64, f64)>,
    /// The name of the first file, without its extension.
    pub first_file: Option<String>,
    /// Everything the facts need is loaded: the pool, the analyses.
    pub ready: bool,
}

impl Facts {
    /// The finished size of the first page in millimetres.
    #[must_use]
    pub fn size_mm(&self) -> Option<(f64, f64)> {
        self.size_pt
            .map(|(w, h)| (w * 25.4 / 72.0, h * 25.4 / 72.0))
    }

    /// The finished size of the first page as a length, rounded to a tenth of a millimetre.
    #[must_use]
    pub fn size(&self) -> Option<Size<Length>> {
        self.size_mm().map(|(w, h)| {
            Size::new(
                Length::mm((w * 10.0).round() / 10.0),
                Length::mm((h * 10.0).round() / 10.0),
            )
        })
    }
}

/// The slices the quick start reads.
#[must_use]
pub fn slices(store: &SliceStore) -> Vec<Slice> {
    let total = crate::panels::pages::model::pool_total(store).unwrap_or(0);
    let mut slices = sources::slices(store);
    slices.push(Slice::Products);
    slices.push(Slice::Layouts);
    slices.extend(crate::panels::pages::model::wanted_chunks(
        total,
        true,
        (0, 0),
        0,
    ));
    slices
}

/// The facts of the store; `None` while the pool is not there at all.
#[must_use]
pub fn facts(store: &SliceStore) -> Option<Facts> {
    let model = Model::of(store)?;
    let in_parts: HashSet<PageId> = model
        .parts
        .iter()
        .flat_map(|part| part.pages.iter().copied())
        .collect();
    let pages: Vec<PageId> = model
        .pool
        .iter()
        .flatten()
        .map(|page| page.id)
        .filter(|id| !in_parts.contains(id))
        .collect();
    let size_pt = model
        .pool
        .iter()
        .flatten()
        .filter(|page| !in_parts.contains(&page.id))
        .find_map(|page| model.format_of(page))
        .map(super::super::pages::model::Format::pt);
    let analysed = model.sources.iter().all(|source| {
        source.status == spork_model::job::SourceStatus::Missing
            || store
                .get(&Slice::Analysis { source: source.id })
                .is_some_and(|entry| matches!(entry.data, Some(SliceData::Analysis { .. })))
    });
    let has_product = match store.get(&Slice::Products).and_then(|e| e.data.as_ref()) {
        Some(SliceData::Products { products }) => !products.is_empty(),
        _ => false,
    };
    let first_file = model.sources.first().and_then(|source| {
        std::path::Path::new(&source.path_abs)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
    });
    Some(Facts {
        ready: model.complete && analysed && (size_pt.is_some() || pages.is_empty()),
        pages,
        has_product,
        sources: model.sources.len(),
        size_pt,
        first_file,
    })
}

/// The size of the first of `pages` (in their order) the pool knows the format of, in points.
#[must_use]
pub fn size_of_pages(store: &SliceStore, pages: &[PageId]) -> Option<(f64, f64)> {
    let model = Model::of(store)?;
    let known: std::collections::HashMap<PageId, (f64, f64)> = model
        .pool
        .iter()
        .flatten()
        .filter_map(|page| {
            model
                .format_of(page)
                .map(|format| (page.id, super::super::pages::model::Format::pt(format)))
        })
        .collect();
    pages.iter().find_map(|page| known.get(page).copied())
}

/// What the user chose in step 2.
#[derive(Clone, Debug)]
pub struct Choice<'a> {
    /// The document.
    pub doc: DocId,
    /// The card.
    pub card: Card,
    /// The name of the job as it is now.
    pub job_name: &'a str,
    /// The translated word an unnamed job carries (`ui-untitled`).
    pub untitled: &'a str,
    /// The translated name of the part (`defaults::part_name_key`).
    pub part_name: &'a str,
    /// The translated name of the layout kind the card makes itself, if it does.
    pub layout_name: &'a str,
    /// The default press of the settings, to choose the mark set.
    pub press: Option<&'a AssetId>,
}

/// The transaction of step 2.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// The requests: `begin_tx`, the commands, `commit_tx`.
    pub requests: Vec<Request>,
    /// The product.
    pub product: ProductId,
    /// The part that holds the pages.
    pub part: PartId,
    /// The layout the transaction made, for the cards that make one themselves.
    pub layout: Option<LayoutId>,
}

/// The name of the product: the name of the job, else the first file (spec 11.3).
#[must_use]
pub fn product_name(choice: &Choice<'_>, facts: &Facts) -> String {
    match &facts.first_file {
        Some(file) if is_untitled(choice.job_name, choice.untitled) => file.clone(),
        _ => choice.job_name.to_owned(),
    }
}

/// The mark set of the press: `markset.offset` for an offset press, `markset.digital` for a
/// digital one, else `markset.standard`; labels take the generic cutter set.
#[must_use]
pub fn mark_set(card: Card, press: Option<&AssetId>) -> &'static str {
    if card == Card::Labels {
        return "markset.cutter.generic";
    }
    let id = press.map_or("", |id| id.as_str());
    if id.starts_with("press.offset") {
        "markset.offset"
    } else if id.starts_with("press.digital") {
        "markset.digital"
    } else {
        "markset.standard"
    }
}

/// The requests of step 2 for a card that can be chosen; `None` for any other.
#[must_use]
pub fn plan(choice: &Choice<'_>, facts: &Facts) -> Option<Plan> {
    if !choice.card.chooseable(facts.pages.len()) || facts.pages.is_empty() {
        return None;
    }
    let doc = choice.doc;
    let name = product_name(choice, facts);
    let product_id = ProductId::from(uuid::Uuid::now_v7());
    let part_id = PartId::from(uuid::Uuid::now_v7());
    let size = facts.size();
    let product = choice
        .card
        .product(product_id, &name, facts.pages.len(), size)?;
    let mut part = defaults::part(choice.card.part_kind(), part_id, choice.part_name);
    part.pages = facts.pages.iter().copied().collect();
    let dispatch = |command| Request::Dispatch {
        doc,
        command,
        if_revision: None,
    };
    let set = |target, pointer: &str, value| {
        dispatch(Command::SetProperty {
            path: PropertyPath {
                target,
                pointer: pointer.to_owned(),
            },
            value,
        })
    };
    let mut requests = vec![
        Request::BeginTx {
            doc,
            label: Some(Label::new("history-quickstart").arg("name", &name)),
            if_revision: None,
        },
        dispatch(Command::AddProduct {
            product: product.clone(),
        }),
        dispatch(Command::AddPart {
            product: product_id,
            part: part.clone(),
        }),
        set(
            EntityPath::Job,
            "/mark_sets",
            json!([mark_set(choice.card, choice.press)]),
        ),
    ];
    // A document that has no name yet takes the one of the product.
    if is_untitled(choice.job_name, choice.untitled) && facts.first_file.is_some() {
        requests.push(set(EntityPath::Job, "/meta/name", json!(name)));
    }
    let mut layout = None;
    if let Step3::Layout(kind) = choice.card.step3() {
        let id = LayoutId::from(uuid::Uuid::now_v7());
        layout = Some(id);
        let job = job_with(product.clone(), part.clone());
        requests.push(dispatch(Command::AddLayout {
            layout: Box::new(new_layout(&LayoutDefaults {
                kind,
                id,
                part: Some(part_id),
                job: &job,
                press: None,
                paper: None,
                trim: size,
                base_name: choice.layout_name,
            })),
            at: None,
        }));
    }
    requests.push(Request::CommitTx { doc });
    Some(Plan {
        requests,
        product: product_id,
        part: part_id,
        layout,
    })
}

/// The sheet a layout gets when no press names one and the engine needs a size (SRA3).
const FALLBACK_SHEET_MM: (f64, f64) = (320.0, 450.0);

/// A new layout with the defaults of the spec. The quick start does not resolve the default
/// press, so a tiling, which the engine lays out only on a sheet of a known size, gets a fixed
/// fallback sheet instead of `from_layout`.
fn new_layout(d: &LayoutDefaults<'_>) -> Layout {
    let mut layout = defaults::layout(d);
    if matches!(layout.generator, Generator::Tiling { .. })
        && matches!(layout.sheet.sheet_size, SheetSizeSpec::FromLayout { .. })
    {
        layout.sheet.sheet_size = SheetSizeSpec::Fixed {
            size: Size::new(
                Length::mm(FALLBACK_SHEET_MM.0),
                Length::mm(FALLBACK_SHEET_MM.1),
            ),
        };
    }
    layout
}

/// A job that holds only `product` with `part`, which is what the defaults of a layout read
/// (the binding and the pages of the part decide the signature).
fn job_with(mut product: Product, part: ProductPart) -> Job {
    if !product.parts.iter().any(|p| p.id == part.id) {
        product.parts.push_back(part);
    }
    let mut job = Job::new(JobId(uuid::Uuid::now_v7()));
    job.products.push_back(product);
    job
}

/// The product of the job that holds `part`, from the slice `products`.
#[must_use]
pub fn product_of_part(store: &SliceStore, part: PartId) -> Option<Product> {
    let SliceData::Products { products } = store.get(&Slice::Products)?.data.as_ref()? else {
        return None;
    };
    products
        .iter()
        .find(|product| product.parts.iter().any(|p| p.id == part))
        .cloned()
}

/// The newest revision the slice `products` is known to hold the job's products at; `None` while
/// it is not there or a change made it out of date.
#[must_use]
pub fn products_valid_at(store: &SliceStore) -> Option<u64> {
    let entry = store.get(&Slice::Products)?;
    (entry.state == crate::session::SliceState::Fresh && entry.data.is_some())
        .then_some(entry.valid_at)
}

/// Whether the job has the layout `id`, from the slice `layouts`; `None` while that slice is not
/// there.
#[must_use]
pub fn has_layout(store: &SliceStore, id: LayoutId) -> Option<bool> {
    let SliceData::Layouts { layouts } = store.get(&Slice::Layouts)?.data.as_ref()? else {
        return None;
    };
    Some(layouts.contains(&id))
}

/// The default layout of a part when the auto-planning has nothing to suggest (spec 11.4):
/// `signature` for a bound product, `step_repeat` for the others. `product` is the product that
/// holds the part: its binding and the pages of the part decide the signature. The request is a
/// transaction of one command, so the step is one in the history.
#[must_use]
pub fn default_layout(
    doc: DocId,
    card: Card,
    part: PartId,
    product: Option<&Product>,
    trim: Option<Size<Length>>,
    layout_name: &str,
) -> (LayoutId, Request) {
    let kind = if card.part_kind() == PartKind::Body {
        LayoutKind::Signature
    } else {
        LayoutKind::StepRepeat
    };
    let id = LayoutId::from(uuid::Uuid::now_v7());
    let mut job = Job::new(JobId(uuid::Uuid::now_v7()));
    if let Some(product) = product {
        job.products.push_back(product.clone());
    }
    let layout = new_layout(&LayoutDefaults {
        kind,
        id,
        part: Some(part),
        job: &job,
        press: None,
        paper: None,
        trim,
        base_name: layout_name,
    });
    (
        id,
        Request::Dispatch {
            doc,
            command: Command::AddLayout {
                layout: Box::new(layout),
                at: None,
            },
            if_revision: None,
        },
    )
}

#[cfg(test)]
mod tests;
