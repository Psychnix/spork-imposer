// SPDX-License-Identifier: GPL-3.0-or-later

//! Builds a job from an analysed source and a template, and imposes it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use spork_engine::{Input, MonoMeasure};
use spork_geom::{Length, Size};
use spork_library::Library;
use spork_model::analysis::{SourceAnalysis, SourceMeta};
use spork_model::job::{
    LogicalPage, PageAdjust, PageKind, PartKind, Product, ProductKind, ProductPart, SourceDoc,
    SourceKind, SourceStatus,
};
use spork_model::{
    AssetId, AssetKind, ImposedJob, Job, JobId, Layout, LayoutId, LibrarySnapshots, PageId, PartId,
    ProductId, RenderContext, SourceId,
};

use crate::viewer::presets::{self, Preset};

/// The id of the one source of the viewer.
pub const SOURCE_ID: SourceId = SourceId(uuid::Uuid::from_u128(1));

/// An analysed source file.
#[derive(Clone, Debug)]
pub struct Source {
    /// The file.
    pub path: PathBuf,
    /// Its analysis.
    pub analysis: Arc<SourceAnalysis>,
}

impl Source {
    /// Pages of the file.
    #[must_use]
    pub fn page_count(&self) -> usize {
        self.analysis.meta.pages.len()
    }

    /// Trim size of the first page in points (width, height), as the page appears.
    #[must_use]
    pub fn trim_size(&self) -> Option<(f64, f64)> {
        let trim = self.analysis.meta.pages.first()?.boxes.effective().trim;
        Some((trim.width(), trim.height()))
    }

    /// File name for messages.
    #[must_use]
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    }

    /// `<stem>-ausgeschossen.pdf` next to the source.
    #[must_use]
    pub fn default_output(&self) -> PathBuf {
        default_output(&self.path)
    }
}

/// `<stem>-ausgeschossen.pdf` next to `source`.
#[must_use]
pub fn default_output(source: &Path) -> PathBuf {
    let stem = source.file_stem().map_or_else(
        || "ausgabe".to_owned(),
        |s| s.to_string_lossy().into_owned(),
    );
    source.with_file_name(format!("{stem}-ausgeschossen.pdf"))
}

/// Everything the engine needs.
#[derive(Debug)]
pub struct Built {
    /// The job.
    pub job: Job,
    /// Analyses of the sources.
    pub sources: BTreeMap<SourceId, SourceMeta>,
    /// Assets the job refers to.
    pub library: LibrarySnapshots,
    /// Render context.
    pub context: RenderContext,
}

impl Built {
    /// Imposes the job.
    #[must_use]
    pub fn impose(&self) -> ImposedJob {
        spork_engine::plan(&Input {
            job: &self.job,
            sources: &self.sources,
            library: &self.library,
            context: &self.context,
            measure: Arc::new(MonoMeasure),
            mark_files: &BTreeMap::new(),
            records: None,
        })
        .impose()
    }
}

fn id(n: u128) -> uuid::Uuid {
    uuid::Uuid::from_u128(n)
}

/// Builds the job of `preset` over `source`, with the standard mark set if `marks`.
///
/// # Errors
/// If the source has no pages or the first page has no area.
pub fn build(preset: Preset, source: &Source, marks: bool) -> Result<Built, String> {
    let (w, h) = source
        .trim_size()
        .filter(|(w, h)| *w > 0.0 && *h > 0.0)
        .ok_or_else(|| "source has no pages".to_owned())?;
    let slot = Size::new(Length::pt(w), Length::pt(h));
    let plan = preset.plan(slot);
    let analysis = &source.analysis;

    let mut job = Job::new(JobId(id(0)));
    job.sources.push_back(SourceDoc {
        id: SOURCE_ID,
        kind: SourceKind::Pdf,
        path_abs: source.path.display().to_string(),
        path_rel: None,
        sha256: analysis.sha256.clone(),
        size: analysis.size,
        mtime: None,
        page_count: u32::try_from(source.page_count()).unwrap_or(u32::MAX),
        fallback_dpi: None,
        password: None,
        color_info_cache_key: None,
        status: SourceStatus::Ok,
    });
    let part_id = PartId(id(3));
    let mut part = ProductPart::new(part_id, "Inhalt", PartKind::Body);
    let used = if plan.first_page_only {
        1
    } else {
        source.page_count()
    };
    for i in 0..used {
        let page = PageId(id(1_000 + i as u128));
        job.pages.push_back(LogicalPage {
            id: page,
            kind: PageKind::Content {
                source: SOURCE_ID,
                page_index: u32::try_from(i).unwrap_or(u32::MAX),
            },
            label: None,
            adjust: PageAdjust::default(),
        });
        part.pages.push_back(page);
    }
    let mut product = Product::new(ProductId(id(2)), "Produkt", ProductKind::Bound);
    product.binding = plan.binding;
    product.parts.push_back(part);
    job.products.push_back(product);

    let mut layout = Layout::new(LayoutId(id(100)), "Layout", plan.generator);
    layout.parts.push(part_id);
    layout.sheet.sheet_size = plan.sheet;
    layout.sheet.work_style = plan.style;
    job.layouts.push_back(layout);

    let mut library = LibrarySnapshots::default();
    for scheme in presets::fold_schemes() {
        library.fold_schemes.insert(scheme.id.clone(), scheme);
    }
    if marks {
        let builtin = Library::builtin();
        for kind in [AssetKind::MarkDef, AssetKind::MarkSet] {
            for asset in builtin.list(kind) {
                library.insert(asset.doc.clone());
            }
        }
        job.mark_sets
            .push(AssetId::new("markset.standard").map_err(|e| format!("mark set id: {e}"))?);
    }

    let mut sources = BTreeMap::new();
    sources.insert(SOURCE_ID, analysis.meta.clone());
    Ok(Built {
        job,
        sources,
        library,
        context: RenderContext::default(),
    })
}

/// A synthetic source for tests: pages of `size_mm` with `bleed_mm` of bleed, no file.
#[cfg(test)]
pub fn synthetic_source(pages: usize, size_mm: (f64, f64), bleed_mm: f64) -> Source {
    use spork_geom::{PageBoxes, Quadrant};
    use spork_model::analysis::{ANALYSIS_VERSION, PageMeta, PreflightReport};

    const MM: f64 = 72.0 / 25.4;
    let (w, h, b) = (size_mm.0 * MM, size_mm.1 * MM, bleed_mm * MM);
    let page = || PageMeta {
        boxes: PageBoxes {
            media: spork_geom::Rect::new(0.0, 0.0, w + 2.0 * b, h + 2.0 * b),
            crop: None,
            bleed: Some(spork_geom::Rect::new(0.0, 0.0, w + 2.0 * b, h + 2.0 * b)),
            trim: Some(spork_geom::Rect::new(b, b, b + w, b + h)),
            art: None,
            rotate: Quadrant::R0,
            user_unit: 1.0,
        },
        spot_colors: Vec::new(),
        objects: None,
    };
    Source {
        path: PathBuf::from("/test/source.pdf"),
        analysis: Arc::new(SourceAnalysis {
            version: ANALYSIS_VERSION,
            sha256: "0".repeat(64),
            size: 1,
            meta: SourceMeta {
                pdf_version: "1.7".into(),
                spot_alternates: Vec::new(),
                pages: (0..pages).map(|_| page()).collect(),
                spot_colors: Vec::new(),
                image: None,
            },
            report: PreflightReport::default(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use spork_model::Severity;

    use super::*;

    fn counts(imposed: &ImposedJob) -> usize {
        imposed.sheets.len()
    }

    #[test]
    fn every_preset_imposes_without_errors() {
        let source = synthetic_source(32, (148.0, 210.0), 3.0);
        // 32 pages: 8 per sheet for 2 × 2 duplex, quarto and cut & stack, 16 per octavo sheet.
        let expected = [
            (Preset::NUp, 4),
            (Preset::Saddle, 4),
            (Preset::Perfect, 2),
            (Preset::CutStack, 4),
        ];
        for marks in [true, false] {
            for (preset, sheets) in expected {
                let imposed = build(preset, &source, marks).expect("job").impose();
                let errors: Vec<_> = imposed
                    .issues
                    .iter()
                    .filter(|i| i.severity == Severity::Error)
                    .collect();
                assert!(errors.is_empty(), "{preset:?} marks={marks}: {errors:?}");
                assert_eq!(counts(&imposed), sheets, "{preset:?} marks={marks}");
                let marked = imposed.sheets.iter().any(|s| !s.front.marks.is_empty());
                assert_eq!(marked, marks, "{preset:?}: marks only if asked for");
            }
        }
    }

    #[test]
    fn step_and_repeat_fills_the_sheet_with_page_one() {
        let source = synthetic_source(8, (148.0, 210.0), 3.0);
        let imposed = build(Preset::Repeat, &source, true).expect("job").impose();
        assert!(
            imposed.issues.iter().all(|i| i.severity != Severity::Error),
            "{:?}",
            imposed.issues
        );
        assert_eq!(imposed.sheets.len(), 1);
        let sheet = &imposed.sheets[0];
        assert!(sheet.back.is_none());
        // A5 on SRA3: two columns, two rows.
        assert_eq!(sheet.front.placements.len(), 4);
        for p in &sheet.front.placements {
            assert_eq!(p.source.map(|s| s.page_index), Some(0));
        }
    }

    #[test]
    fn slot_size_is_the_trim_size_of_the_first_page() {
        let source = synthetic_source(2, (100.0, 150.0), 2.0);
        let (w, h) = source.trim_size().expect("size");
        assert!((w - 100.0 * 72.0 / 25.4).abs() < 1e-6);
        assert!((h - 150.0 * 72.0 / 25.4).abs() < 1e-6);
        let built = build(Preset::NUp, &source, false).expect("job");
        assert_eq!(built.job.layouts.len(), 1);
    }

    #[test]
    fn an_empty_source_is_refused() {
        let source = synthetic_source(0, (148.0, 210.0), 3.0);
        assert!(build(Preset::NUp, &source, true).is_err());
    }

    #[test]
    fn output_name_sits_next_to_the_source() {
        assert_eq!(
            default_output(Path::new("/a/b/buch.pdf")),
            PathBuf::from("/a/b/buch-ausgeschossen.pdf")
        );
    }
}
