// SPDX-License-Identifier: GPL-3.0-or-later

//! Structural checks of a job: unique ids, references and value ranges.
//!
//! Checks that need the library (presets) live in `spork-library`, checks that need the
//! sources or the computed layout live in the engine.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;

use crate::common::{EntityPath, Grid, LayoutId, PageId, PartId, PropertyPath};
use crate::issue::{Issue, IssueCode, IssueLoc};
use crate::job::{CoverSource, Job, PageKind, SCHEMA_VERSION, ScaleMode};
use crate::layout::{BackPattern, Generator, Layout, SlotContent};
use crate::marks::{MarkDef, MarkDefRef};
use crate::output::{SplitMode, TrimBoxChoice};

/// Checks a job and returns all findings in a stable order.
#[must_use]
pub fn validate(job: &Job) -> Vec<Issue> {
    let mut v = Validator {
        job,
        issues: Vec::new(),
    };
    v.run();
    v.issues
}

struct Validator<'a> {
    job: &'a Job,
    issues: Vec<Issue>,
}

impl Validator<'_> {
    fn run(&mut self) {
        let job = self.job;
        if job.schema_version != SCHEMA_VERSION {
            self.push(
                Issue::new(IssueCode::SchemaVersion, IssueLoc::Job)
                    .arg("found", job.schema_version)
                    .arg("expected", SCHEMA_VERSION),
            );
        }

        self.unique(
            job.sources
                .iter()
                .map(|s| (s.id, IssueLoc::Source { id: s.id })),
        );
        self.unique(
            job.pages
                .iter()
                .map(|p| (p.id, IssueLoc::Page { id: p.id })),
        );
        self.unique(
            job.products
                .iter()
                .map(|p| (p.id, IssueLoc::Product { id: p.id })),
        );
        self.unique(
            job.products
                .iter()
                .flat_map(|p| p.parts.iter())
                .map(|part| (part.id, IssueLoc::Part { id: part.id })),
        );
        self.unique(
            job.layouts
                .iter()
                .map(|l| (l.id, IssueLoc::Layout { id: l.id })),
        );

        for source in &job.sources {
            if source.fallback_dpi == Some(0) {
                self.invalid(EntityPath::Source { id: source.id }, "/fallback_dpi", 0);
            }
        }
        self.pages();
        self.parts();
        for layout in &job.layouts {
            self.layout(layout);
        }
        self.output();
    }

    fn output(&mut self) {
        let output = &self.job.output;
        if let SplitMode::Sheets { count: 0 } = output.split {
            self.invalid(EntityPath::Job, "/output/split/sheets/count", 0);
        }
        if let TrimBoxChoice::Custom { rect } = output.trim_box {
            let pt = rect.to_pt();
            if !(pt.width() > 0.0 && pt.height() > 0.0) {
                self.invalid(
                    EntityPath::Job,
                    "/output/trim_box/rect",
                    format_args!("{} × {} pt", pt.width(), pt.height()),
                );
            }
        }
    }

    fn push(&mut self, issue: Issue) {
        self.issues.push(issue);
    }

    fn unique<T: Ord + Copy + Display>(&mut self, items: impl Iterator<Item = (T, IssueLoc)>) {
        let mut seen = BTreeSet::new();
        for (id, loc) in items {
            if !seen.insert(id) {
                self.push(Issue::new(IssueCode::DuplicateId, loc).arg("id", id));
            }
        }
    }

    fn unknown(&mut self, loc: IssueLoc, kind: &str, id: impl Display) {
        self.push(
            Issue::new(IssueCode::UnknownReference, loc)
                .arg("kind", kind)
                .arg("id", id),
        );
    }

    fn invalid(&mut self, target: EntityPath, pointer: &str, value: impl Display) {
        let path = PropertyPath {
            target,
            pointer: pointer.to_owned(),
        };
        self.push(
            Issue::new(IssueCode::InvalidValue, IssueLoc::Field { path }).arg("value", value),
        );
    }

    fn has_page(&self, id: PageId) -> bool {
        self.job.pages.iter().any(|p| p.id == id)
    }

    fn has_part(&self, id: PartId) -> bool {
        self.job.part(id).is_some()
    }

    fn pages(&mut self) {
        let job = self.job;
        for page in &job.pages {
            let loc = IssueLoc::Page { id: page.id };
            if let PageKind::Content { source, page_index } = page.kind {
                match job.source(source) {
                    None => self.unknown(loc.clone(), "source", source),
                    Some(doc) if page_index >= doc.page_count => self.push(
                        Issue::new(IssueCode::PageIndexOutOfRange, loc.clone())
                            .arg("page", page_index + 1)
                            .arg("count", doc.page_count),
                    ),
                    Some(_) => {}
                }
            }
            let target = EntityPath::Page { id: page.id };
            if let ScaleMode::Percent { x, y } = page.adjust.scale {
                if !(x > 0.0 && x.is_finite()) {
                    self.invalid(target.clone(), "/adjust/scale/x", x);
                }
                if !(y > 0.0 && y.is_finite()) {
                    self.invalid(target.clone(), "/adjust/scale/y", y);
                }
            }
            if page.adjust.copies == Some(0) {
                self.invalid(target, "/adjust/copies", 0);
            }
        }
    }

    fn parts(&mut self) {
        let job = self.job;
        let mut owner: BTreeMap<PageId, PartId> = BTreeMap::new();
        for product in &job.products {
            if product.quantity == Some(0) {
                self.invalid(EntityPath::Product { id: product.id }, "/quantity", 0);
            }
            for part in &product.parts {
                let loc = IssueLoc::Part { id: part.id };
                for &page in &part.pages {
                    if !self.has_page(page) {
                        self.unknown(loc.clone(), "page", page);
                    } else if let Some(&first) = owner.get(&page) {
                        if first != part.id {
                            self.push(
                                Issue::new(
                                    IssueCode::PageInSeveralParts,
                                    IssueLoc::Page { id: page },
                                )
                                .arg("part", part.id)
                                .arg("first", first),
                            );
                        }
                    } else {
                        owner.insert(page, part.id);
                    }
                }
                if let Some(cover) = &part.cover
                    && let CoverSource::Spread { outside, inside } = cover.source
                {
                    for page in std::iter::once(outside).chain(inside) {
                        if !self.has_page(page) {
                            self.unknown(loc.clone(), "page", page);
                        }
                    }
                }
            }
        }
        if !job.products.is_empty() {
            for page in &job.pages {
                if !owner.contains_key(&page.id) {
                    self.push(Issue::new(
                        IssueCode::PageUnused,
                        IssueLoc::Page { id: page.id },
                    ));
                }
            }
        }
    }

    fn layout(&mut self, layout: &Layout) {
        let loc = IssueLoc::Layout { id: layout.id };
        let target = EntityPath::Layout { id: layout.id };
        for &part in &layout.parts {
            if !self.has_part(part) {
                self.unknown(loc.clone(), "part", part);
            }
        }
        self.unique(layout.marks.iter().map(|m| {
            (
                m.id,
                IssueLoc::Mark {
                    layout: layout.id,
                    id: m.id,
                },
            )
        }));
        for mark in &layout.marks {
            if let MarkDefRef::Inline { def } = &mark.def {
                self.mark_def(layout.id, mark.id, def);
            }
        }
        if let Some(offset) = &layout.sheet.back_registration
            && !(offset.scale_x > 0.0 && offset.scale_y > 0.0)
        {
            self.invalid(
                target.clone(),
                "/sheet/back_registration",
                format_args!("{} × {}", offset.scale_x, offset.scale_y),
            );
        }
        self.generator(layout, &loc, &target);
    }

    fn mark_def(&mut self, layout: LayoutId, id: crate::common::MarkId, def: &MarkDef) {
        for &part in &def.visibility.parts {
            if !self.has_part(part) {
                self.unknown(IssueLoc::Mark { layout, id }, "part", part);
            }
        }
    }

    fn generator(&mut self, layout: &Layout, loc: &IssueLoc, target: &EntityPath) {
        let grid = |v: &mut Self, g: Grid, at: &str| {
            if g.cols == 0 {
                v.invalid(target.clone(), &format!("{at}/cols"), 0);
            }
            if g.rows == 0 {
                v.invalid(target.clone(), &format!("{at}/rows"), 0);
            }
        };
        match &layout.generator {
            Generator::Signature { n_up, .. } => grid(self, *n_up, "/generator/n_up"),
            Generator::StepRepeat { back, .. } => {
                if let BackPattern::SamePage { page } = back
                    && !self.has_page(*page)
                {
                    self.unknown(loc.clone(), "page", page);
                }
            }
            Generator::CutStack {
                rows,
                cols,
                copies,
                items_per_slot,
                ..
            } => {
                grid(
                    self,
                    Grid {
                        cols: *cols,
                        rows: *rows,
                    },
                    "/generator",
                );
                if *copies == 0 {
                    self.invalid(target.clone(), "/generator/copies", 0);
                }
                if *items_per_slot == 0 {
                    self.invalid(target.clone(), "/generator/items_per_slot", 0);
                }
            }
            Generator::NUpSequential {
                rows,
                cols,
                copies_per_page,
                ..
            } => {
                grid(
                    self,
                    Grid {
                        cols: *cols,
                        rows: *rows,
                    },
                    "/generator",
                );
                if *copies_per_page == 0 {
                    self.invalid(target.clone(), "/generator/copies_per_page", 0);
                }
            }
            Generator::Gang {
                items,
                spacing,
                max_forms,
                form_cost,
                ..
            } => {
                self.unique(items.iter().map(|i| (i.id, loc.clone())));
                for (n, item) in items.iter().enumerate() {
                    if !self.job.products.iter().any(|p| p.id == item.product) {
                        self.unknown(loc.clone(), "product", item.product);
                    }
                    if item.quantity == 0 {
                        self.invalid(target.clone(), &format!("/generator/items/{n}/quantity"), 0);
                    }
                }
                if !(spacing.to_pt() >= 0.0 && spacing.to_pt().is_finite()) {
                    self.invalid(target.clone(), "/generator/spacing", spacing.to_pt());
                }
                if *max_forms == Some(0) {
                    self.invalid(target.clone(), "/generator/max_forms", 0);
                }
                if !(*form_cost >= 0.0 && form_cost.is_finite()) {
                    self.invalid(target.clone(), "/generator/form_cost", form_cost);
                }
            }
            Generator::Tiling { overlap, .. } => {
                if !(overlap.to_pt() >= 0.0 && overlap.to_pt().is_finite()) {
                    self.invalid(target.clone(), "/generator/overlap", overlap.to_pt());
                }
            }
            Generator::Manual { slots } => {
                self.unique(slots.iter().map(|s| (s.id, loc.clone())));
                for slot in slots {
                    if let SlotContent::Page { page } = slot.content
                        && !self.has_page(page)
                    {
                        self.unknown(loc.clone(), "page", page);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use spork_geom::{Length, Size};
    use uuid::Uuid;

    use super::*;
    use crate::common::{List, ProductId, SourceId};
    use crate::job::{
        LogicalPage, PageAdjust, PartKind, Product, ProductKind, ProductPart, SourceDoc,
        SourceKind, SourceStatus,
    };

    fn id<T: From<Uuid>>(n: u128) -> T {
        T::from(Uuid::from_u128(n))
    }

    fn page(n: u128, kind: PageKind) -> LogicalPage {
        LogicalPage {
            id: id(n),
            kind,
            label: None,
            adjust: PageAdjust::default(),
        }
    }

    fn sample() -> Job {
        let mut job = Job::new(id(1));
        let source: SourceId = id(10);
        job.sources.push_back(SourceDoc {
            id: source,
            kind: SourceKind::Pdf,
            path_abs: "/tmp/a.pdf".into(),
            path_rel: None,
            sha256: "0".repeat(64),
            size: 1000,
            mtime: None,
            page_count: 2,
            fallback_dpi: None,
            password: None,
            color_info_cache_key: None,
            status: SourceStatus::Ok,
        });
        job.pages.push_back(page(
            20,
            PageKind::Content {
                source,
                page_index: 0,
            },
        ));
        job.pages.push_back(page(
            21,
            PageKind::Content {
                source,
                page_index: 1,
            },
        ));
        let mut product = Product::new(id(30), "Flyer", ProductKind::Flat);
        let mut part = ProductPart::new(id(40), "Inhalt", PartKind::default());
        part.pages = List::from_iter([id(20), id(21)]);
        product.parts.push_back(part);
        job.products.push_back(product);
        job
    }

    fn codes(job: &Job) -> Vec<IssueCode> {
        validate(job).into_iter().map(|i| i.code).collect()
    }

    #[test]
    fn a_consistent_job_has_no_findings() {
        assert_eq!(validate(&sample()), vec![]);
    }

    #[test]
    fn output_settings_out_of_range() {
        let mut job = sample();
        job.sources[0].fallback_dpi = Some(0);
        job.output.split = SplitMode::Sheets { count: 0 };
        job.output.trim_box = TrimBoxChoice::Custom {
            rect: crate::common::LengthRect::default(),
        };
        let issues = validate(&job);
        let pointers: Vec<_> = issues
            .iter()
            .map(|i| match &i.location {
                IssueLoc::Field { path } => path.pointer.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(
            pointers,
            [
                "/fallback_dpi",
                "/output/split/sheets/count",
                "/output/trim_box/rect"
            ]
        );
    }

    #[test]
    fn duplicate_and_dangling_ids() {
        let mut job = sample();
        job.pages.push_back(page(20, PageKind::Blank));
        let mut issues = validate(&job);
        assert_eq!(issues.remove(0).code, IssueCode::DuplicateId);

        let mut job = sample();
        job.pages.push_back(page(
            22,
            PageKind::Content {
                source: id(11),
                page_index: 0,
            },
        ));
        assert_eq!(
            codes(&job),
            vec![IssueCode::UnknownReference, IssueCode::PageUnused]
        );

        let mut job = sample();
        job.pages.push_back(page(
            22,
            PageKind::Content {
                source: id(10),
                page_index: 2,
            },
        ));
        let issues = validate(&job);
        assert_eq!(issues[0].code, IssueCode::PageIndexOutOfRange);
        assert_eq!(issues[0].args["page"], "3");
        assert_eq!(issues[0].args["count"], "2");
    }

    #[test]
    fn pages_in_two_parts_and_unknown_products() {
        let mut job = sample();
        let mut second = ProductPart::new(id(41), "Umschlag", PartKind::default());
        second.pages = List::from_iter([id(21)]);
        job.products[0].parts.push_back(second);
        assert_eq!(codes(&job), vec![IssueCode::PageInSeveralParts]);

        let mut job = sample();
        let mut layout = Layout::new(
            id(50),
            "Sammelform",
            Generator::Gang {
                items: vec![crate::layout::GangItem {
                    id: id(60),
                    product: id::<ProductId>(99),
                    quantity: 100,
                    allow_rotation: true,
                    priority: 0,
                }],
                strategy: crate::layout::GangStrategy::MinSheets,
                guillotine_only: false,
                blocks: true,
                spacing: Length::ZERO,
                max_forms: None,
                form_cost: 0.0,
            },
        );
        layout.parts.push(id(40));
        job.layouts.push_back(layout);
        assert_eq!(codes(&job), vec![IssueCode::UnknownReference]);
    }

    #[test]
    fn gang_values_out_of_range_are_reported() {
        let mut job = sample();
        let product = job.products[0].id;
        let layout = Layout::new(
            id(50),
            "Sammelform",
            Generator::Gang {
                items: vec![crate::layout::GangItem {
                    id: id(60),
                    product,
                    quantity: 0,
                    allow_rotation: true,
                    priority: 0,
                }],
                strategy: crate::layout::GangStrategy::MinSheets,
                guillotine_only: false,
                blocks: true,
                spacing: Length::mm(-1.0),
                max_forms: Some(0),
                form_cost: -1.0,
            },
        );
        job.layouts.push_back(layout);
        let pointers: Vec<String> = validate(&job)
            .into_iter()
            .filter(|i| i.code == IssueCode::InvalidValue)
            .filter_map(|i| match i.location {
                IssueLoc::Field { path } => Some(path.pointer),
                _ => None,
            })
            .collect();
        assert_eq!(
            pointers,
            [
                "/generator/items/0/quantity",
                "/generator/spacing",
                "/generator/max_forms",
                "/generator/form_cost",
            ]
        );
    }

    #[test]
    fn a_negative_overlap_is_reported() {
        let mut job = sample();
        job.layouts.push_back(Layout::new(
            id(50),
            "Poster",
            Generator::Tiling {
                overlap: Length::mm(-1.0),
                glue_edge: None,
                tile_order: crate::common::Axis::Rows,
                tile_size: crate::layout::TileSize::Equal,
                labels: false,
                align_marks: true,
            },
        ));
        let pointers: Vec<String> = validate(&job)
            .into_iter()
            .filter(|i| i.code == IssueCode::InvalidValue)
            .filter_map(|i| match i.location {
                IssueLoc::Field { path } => Some(path.pointer),
                _ => None,
            })
            .collect();
        assert_eq!(pointers, ["/generator/overlap"]);
    }

    #[test]
    fn zero_grids_are_invalid() {
        let mut job = sample();
        job.layouts.push_back(Layout::new(
            id(50),
            "Nutzen",
            Generator::NUpSequential {
                rows: 0,
                cols: 2,
                slot_size: Size::new(Length::mm(85.0), Length::mm(55.0)),
                order: crate::layout::NUpOrder::default(),
                copies_per_page: 1,
                fill_last_sheet: crate::layout::FillLastSheet::default(),
                duplex_mode: crate::layout::DuplexMode::default(),
            },
        ));
        let issues = validate(&job);
        assert_eq!(issues.len(), 1);
        let IssueLoc::Field { path } = &issues[0].location else {
            panic!("expected a field location");
        };
        assert_eq!(path.pointer, "/generator/rows");
    }
}
