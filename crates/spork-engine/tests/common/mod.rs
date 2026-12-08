// SPDX-License-Identifier: GPL-3.0-or-later

//! Builders for engine tests: a job with one source of equal pages, one product and layouts.

#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};

use spork_engine::{ImposePlan, Input, MonoMeasure, plan};
use spork_geom::{Length, PageBoxes, Point, Quadrant, Rect, Size};
use spork_model::analysis::{PageMeta, SourceMeta};
use spork_model::compose::StreamHeader;
use spork_model::imposed::{FormSource, MarkGeom};
use spork_model::job::{
    Binding, LogicalPage, PageAdjust, PageKind, Product, ProductKind, ProductPart, SourceDoc,
    SourceKind, SourceStatus,
};
use spork_model::layout::{Generator, SheetSizeSpec, WorkStyle};
use spork_model::output::OutputMedia;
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
    /// Records of the data source.
    pub records: Option<std::sync::Arc<dyn spork_engine::Records>>,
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
            records: None,
        }
    }

    /// Adds a flat product `n` of `pages` pages of `size_mm` with `bleed_mm` of bleed box, its
    /// pages appended to the source after all others. Returns the product and its part.
    pub fn add_product(
        &mut self,
        n: u128,
        size_mm: (f64, f64),
        bleed_mm: f64,
        pages: usize,
    ) -> (ProductId, PartId) {
        let source = SourceId(id(SOURCE));
        let (w, h) = (size_mm.0 * MM, size_mm.1 * MM);
        let b = bleed_mm * MM;
        let meta = self.sources.get_mut(&source).expect("source");
        let part = PartId(id(3_000 + n));
        let mut product_part = ProductPart::new(part, "Teil", spork_model::job::PartKind::Body);
        for _ in 0..pages {
            let index = meta.pages.len();
            meta.pages.push(PageMeta {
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
            });
            self.job.pages.push_back(LogicalPage {
                id: page_id(index),
                kind: PageKind::Content {
                    source,
                    page_index: u32::try_from(index).unwrap(),
                },
                label: None,
                adjust: PageAdjust::default(),
            });
            product_part.pages.push_back(page_id(index));
        }
        self.job.sources[0].page_count = u32::try_from(meta.pages.len()).unwrap();
        let product = ProductId(id(2_000 + n));
        let mut p = Product::new(product, format!("Produkt {n}"), ProductKind::Flat);
        p.parts.push_back(product_part);
        self.job.products.push_back(p);
        (product, part)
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
            records: self.records.clone(),
        })
    }

    /// Imposes the job and checks that the outlines and the stream header of its plan agree
    /// with its sheets.
    pub fn impose(&self) -> ImposedJob {
        let plan = self.plan();
        let imposed = plan.impose();
        check_outlines(&self.job, &plan, &imposed);
        imposed
    }
}

/// The outlines and the stream header of `plan` agree with the sheets it gives (spec `vdp` 7,
/// 8): the outlines are those of the sheets, the header names exactly the source pages placed,
/// the cut lines drawn and the longest media edge, and at least the marks and mark files placed.
pub fn check_outlines(job: &Job, plan: &ImposePlan, imposed: &ImposedJob) {
    assert_eq!(
        plan.outlines(),
        spork_engine::output::outlines(job, imposed),
        "outlines"
    );
    for media in [OutputMedia::Paper, OutputMedia::Plate] {
        let header = plan.stream_header(0..plan.len(), media);
        let mut pages: BTreeMap<SourceId, BTreeSet<u32>> = BTreeMap::new();
        let mut files: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
        let (mut marks, mut cut_lines, mut edge) = (false, false, 0.0_f64);
        for sheet in &imposed.sheets {
            for surface in std::iter::once(&sheet.front).chain(sheet.back.as_ref()) {
                for p in surface.placements.iter().filter_map(|p| p.source) {
                    pages.entry(p.source).or_default().insert(p.page_index);
                }
                marks |= !surface.marks.is_empty();
                cut_lines |= !surface.cut_lines.is_empty();
                for mark in &surface.marks {
                    if let MarkGeom::Form { source, .. } = &mark.geom {
                        let (path, page) = match source {
                            FormSource::Image { path } => (path, 0),
                            FormSource::Pdf { path, page } => (path, *page),
                        };
                        files.entry(path.clone()).or_default().insert(page);
                    }
                }
            }
            let rect = match (media, sheet.plate_rect) {
                (OutputMedia::Plate, Some(plate)) => plate,
                _ => sheet.paper_rect,
            };
            edge = edge.max(rect.width().max(rect.height()));
        }
        assert_eq!(header.pages, pages, "source pages");
        assert!(header.marks || !marks, "marks placed that the header lacks");
        assert_eq!(header.cut_lines, cut_lines, "cut lines");
        assert_eq!(header.max_media_edge, edge, "media edge");
        let each: Vec<StreamHeader> = (0..plan.len())
            .map(|i| plan.stream_header([i], media))
            .collect();
        let joined: BTreeMap<SourceId, BTreeSet<u32>> =
            each.iter().fold(BTreeMap::new(), |mut all, h| {
                for (source, pages) in &h.pages {
                    all.entry(*source).or_default().extend(pages);
                }
                all
            });
        assert_eq!(joined, header.pages, "source pages sheet by sheet");
        for (path, used) in files {
            let known = header
                .mark_files
                .iter()
                .find(|f| f.path == path)
                .unwrap_or_else(|| panic!("mark file {path} missing in the header"));
            assert!(used.is_subset(&known.pages), "pages of mark file {path}");
        }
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

/// Replays every cut plan of the job on the paper of its sheets, independently of the engine,
/// and asserts plan 5.20: each cut runs straight through exactly one stack, its measure is taken
/// from the high side of that stack, `turned` and `waste` are right, no cut runs through a
/// placed page, every sheet has exactly one plan (at most one when its layout is reported as
/// not cuttable) and, except on signature sheets, every piece ends up alone.
pub fn assert_cut_plans(job: &ImposedJob) {
    use spork_model::issue::{IssueCode, IssueLoc};
    const EPS: f64 = 1e-6;
    let not_cuttable: Vec<LayoutId> = job
        .issues
        .iter()
        .filter(|i| i.code == IssueCode::NotGuillotineCuttable)
        .filter_map(|i| match i.location {
            IssueLoc::Layout { id } => Some(id),
            _ => None,
        })
        .collect();
    for sheet in &job.sheets {
        let plans = job
            .cut_plans
            .iter()
            .filter(|p| p.sheets.contains(&sheet.id))
            .count();
        // A reported layout may still have forms that can be cut.
        if not_cuttable.contains(&sheet.id.layout) {
            assert!(plans <= 1, "plans of sheet {:?}", sheet.id);
        } else {
            assert_eq!(plans, 1, "plans of sheet {:?}", sheet.id);
        }
    }
    for plan in &job.cut_plans {
        for key in &plan.sheets {
            let sheet = job
                .sheets
                .iter()
                .find(|s| s.id == *key)
                .expect("sheet of plan");
            // A signature may span several sheets of its layout; its sheets are cut whole.
            let signature = job
                .signature_plan
                .iter()
                .any(|s| s.sheet.layout == key.layout);
            // A freely turned page counts with its bounding box.
            let trims: Vec<[f64; 4]> = sheet
                .front
                .placements
                .iter()
                .map(|p| {
                    let r = p.trim_rect;
                    [r.x0, r.y0, r.x1, r.y1]
                })
                .collect();
            let r = sheet.paper_rect;
            let mut stacks = vec![[r.x0, r.y0, r.x1, r.y1]];
            let mut previous: Option<usize> = None;
            let mut turns = 0;
            for (i, cut) in plan.cuts.iter().enumerate() {
                assert_eq!(cut.number as usize, i + 1, "numbering");
                let (f, t) = (cut.line.from, cut.line.to);
                // Axis 0: a vertical line at x; axis 1: a horizontal line at y.
                let (axis, pos, lo, hi) = if (f.x - t.x).abs() < EPS {
                    (0, f.x, f.y.min(t.y), f.y.max(t.y))
                } else {
                    assert!(
                        (f.y - t.y).abs() < EPS,
                        "cut {} is not straight",
                        cut.number
                    );
                    (1, f.y, f.x.min(t.x), f.x.max(t.x))
                };
                let other = 1 - axis;
                let hits: Vec<usize> = stacks
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| {
                        (s[other] - lo).abs() < EPS
                            && (s[other + 2] - hi).abs() < EPS
                            && s[axis] + EPS < pos
                            && pos + EPS < s[axis + 2]
                    })
                    .map(|(n, _)| n)
                    .collect();
                assert_eq!(
                    hits.len(),
                    1,
                    "cut {} must run through one stack",
                    cut.number
                );
                let s = stacks.remove(hits[0]);
                assert!(
                    (cut.measure - (s[axis + 2] - pos)).abs() < EPS,
                    "measure of cut {}",
                    cut.number
                );
                let turned = previous.is_some_and(|a| a != axis);
                assert_eq!(cut.turned, turned, "turned of cut {}", cut.number);
                turns += u32::from(turned);
                previous = Some(axis);
                for t in &trims {
                    let across = t[axis] + EPS < pos && pos + EPS < t[axis + 2];
                    let along = t[other] + EPS < hi && lo + EPS < t[other + 2];
                    assert!(!(across && along), "cut {} runs through a page", cut.number);
                }
                let (mut a, mut b) = (s, s);
                a[axis + 2] = pos;
                b[axis] = pos;
                let holds = |p: &[f64; 4]| {
                    trims.iter().any(|t| {
                        t[0] + EPS < p[2]
                            && p[0] + EPS < t[2]
                            && t[1] + EPS < p[3]
                            && p[1] + EPS < t[3]
                    })
                };
                assert_eq!(
                    cut.waste,
                    !holds(&a) || !holds(&b),
                    "waste of cut {}",
                    cut.number
                );
                stacks.push(a);
                stacks.push(b);
            }
            assert_eq!(plan.turns, turns, "turns");
            if !signature {
                for s in &stacks {
                    let inside = trims
                        .iter()
                        .filter(|t| {
                            t[0] + EPS < s[2]
                                && s[0] + EPS < t[2]
                                && t[1] + EPS < s[3]
                                && s[1] + EPS < t[3]
                        })
                        .count();
                    assert!(
                        inside <= 1,
                        "{inside} pages left together on {:?}",
                        sheet.id
                    );
                }
            }
        }
    }
}
