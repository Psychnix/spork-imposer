// SPDX-License-Identifier: GPL-3.0-or-later

//! Builders for engine tests: a job with one source of equal pages, one product and layouts.

#![allow(dead_code)]

use std::collections::BTreeMap;

use spork_engine::{ImposePlan, Input, MonoMeasure, plan};
use spork_geom::{Length, PageBoxes, Point, Quadrant, Rect, Size};
use spork_model::analysis::{PageMeta, SourceMeta};
use spork_model::job::{
    Binding, LogicalPage, PageAdjust, PageKind, Product, ProductKind, ProductPart, SourceDoc,
    SourceKind, SourceStatus,
};
use spork_model::layout::{Generator, SheetSizeSpec, WorkStyle};
use spork_model::{
    ImposedJob, ImposedSheet, Job, JobId, Layout, LayoutId, LibrarySnapshots, PageId, PartId,
    Placement, ProductId, RenderContext, SourceId,
};

/// One millimetre in points.
pub const MM: f64 = 72.0 / 25.4;

pub fn id(n: u128) -> uuid::Uuid {
    uuid::Uuid::from_u128(n)
}

pub fn page_id(n: usize) -> PageId {
    PageId(id(1_000 + n as u128))
}

pub const SOURCE: u128 = 1;
pub const PRODUCT: u128 = 2;
pub const PART: u128 = 3;

pub fn part_id() -> PartId {
    PartId(id(PART))
}

pub fn layout_id(n: u128) -> LayoutId {
    LayoutId(id(100 + n))
}

/// A test job: `pages` pages of `size` (mm) with `bleed` mm of bleed box on every edge.
pub struct TestJob {
    pub job: Job,
    pub sources: BTreeMap<SourceId, SourceMeta>,
    pub library: LibrarySnapshots,
    pub context: RenderContext,
    /// Analysis of mark files by path.
    pub mark_files: BTreeMap<String, SourceMeta>,
}

impl TestJob {
    pub fn new(pages: usize, size_mm: (f64, f64), bleed_mm: f64) -> Self {
        let mut job = Job::new(JobId(id(0)));
        let source = SourceId(id(SOURCE));
        job.sources.push_back(SourceDoc {
            id: source,
            kind: SourceKind::Pdf,
            path_abs: "/test/source.pdf".into(),
            path_rel: None,
            sha256: "0".repeat(64),
            size: 1,
            mtime: None,
            page_count: u32::try_from(pages).unwrap(),
            fallback_dpi: None,
            password: None,
            color_info_cache_key: None,
            status: SourceStatus::Ok,
        });
        let (w, h) = (size_mm.0 * MM, size_mm.1 * MM);
        let b = bleed_mm * MM;
        let meta = SourceMeta {
            pdf_version: "1.7".into(),
            spot_alternates: Vec::new(),
            pages: (0..pages)
                .map(|_| PageMeta {
                    boxes: PageBoxes {
                        media: Rect::new(0.0, 0.0, w + 2.0 * b, h + 2.0 * b),
                        crop: None,
                        bleed: Some(Rect::new(0.0, 0.0, w + 2.0 * b, h + 2.0 * b)),
                        trim: Some(Rect::new(b, b, b + w, b + h)),
                        art: None,
                        rotate: Quadrant::R0,
                        user_unit: 1.0,
                    },
                    spot_colors: Vec::new(),
                    objects: None,
                })
                .collect(),
            spot_colors: Vec::new(),
            image: None,
        };
        let mut part = ProductPart::new(part_id(), "Inhalt", spork_model::job::PartKind::Body);
        for i in 0..pages {
            job.pages.push_back(LogicalPage {
                id: page_id(i),
                kind: PageKind::Content {
                    source,
                    page_index: u32::try_from(i).unwrap(),
                },
                label: None,
                adjust: PageAdjust::default(),
            });
            part.pages.push_back(page_id(i));
        }
        let mut product = Product::new(ProductId(id(PRODUCT)), "Produkt", ProductKind::Bound);
        product.parts.push_back(part);
        job.products.push_back(product);
        let mut sources = BTreeMap::new();
        sources.insert(source, meta);
        Self {
            job,
            sources,
            library: LibrarySnapshots::default(),
            context: RenderContext::default(),
            mark_files: BTreeMap::new(),
        }
    }

    pub fn binding(mut self, binding: Binding) -> Self {
        self.job.products[0].binding = binding;
        self
    }

    pub fn quantity(mut self, q: u64) -> Self {
        self.job.products[0].quantity = Some(q);
        self
    }

    /// Adds a layout on a fixed sheet of `sheet_mm`.
    pub fn layout(mut self, generator: Generator, sheet_mm: (f64, f64), style: WorkStyle) -> Self {
        let n = self.job.layouts.len() as u128;
        let mut layout = Layout::new(layout_id(n), format!("Layout {n}"), generator);
        layout.parts.push(part_id());
        layout.sheet.sheet_size = SheetSizeSpec::Fixed {
            size: Size::new(Length::mm(sheet_mm.0), Length::mm(sheet_mm.1)),
        };
        layout.sheet.orientation = if sheet_mm.0 > sheet_mm.1 {
            spork_model::common::Orientation::Landscape
        } else {
            spork_model::common::Orientation::Portrait
        };
        layout.sheet.work_style = style;
        self.job.layouts.push_back(layout);
        self
    }

    pub fn last_layout(&mut self) -> &mut Layout {
        let n = self.job.layouts.len() - 1;
        &mut self.job.layouts[n]
    }

    pub fn plan(&self) -> ImposePlan {
        plan(&Input {
            job: &self.job,
            sources: &self.sources,
            library: &self.library,
            context: &self.context,
            measure: std::sync::Arc::new(MonoMeasure),
            mark_files: &self.mark_files,
        })
    }

    pub fn impose(&self) -> ImposedJob {
        self.plan().impose()
    }
}

/// The page number (1-based) a placement shows.
pub fn page_no(p: &Placement) -> Option<usize> {
    p.logical_page
        .map(|id| (id.0.as_u128() - 1_000) as usize + 1)
}

/// Page numbers of a side, in slot order; 0 for empty slots.
pub fn pages_of(placements: &[Placement]) -> Vec<usize> {
    placements.iter().map(|p| page_no(p).unwrap_or(0)).collect()
}

/// Where the lower left corner of a page's trim box lands on the sheet, and where its upper
/// right corner lands.
pub fn trim_corners(p: &Placement, size_mm: (f64, f64), bleed_mm: f64) -> (Point, Point) {
    let b = bleed_mm * MM;
    let a = p.ctm.apply(Point::new(b, b));
    let c = p
        .ctm
        .apply(Point::new(b + size_mm.0 * MM, b + size_mm.1 * MM));
    (a, c)
}

/// Asserts that the trim box of every placed source page covers its slot exactly.
pub fn assert_trims_on_slots(sheet: &ImposedSheet, size_mm: (f64, f64), bleed_mm: f64) {
    for side in std::iter::once(&sheet.front).chain(sheet.back.as_ref()) {
        for p in side.placements.iter().filter(|p| p.source.is_some()) {
            let (a, c) = trim_corners(p, size_mm, bleed_mm);
            let r = Rect::new(a.x.min(c.x), a.y.min(c.y), a.x.max(c.x), a.y.max(c.y));
            assert!(
                r.approx_eq(p.trim_rect),
                "trim {r:?} is not on slot {:?}",
                p.trim_rect
            );
        }
    }
}

pub fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}
