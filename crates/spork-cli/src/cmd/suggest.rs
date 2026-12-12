// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork suggest` (spec `cli` 3): the automatic planning of the engine for PDF files.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use clap::{Args, ValueEnum};
use serde_json::{Value, json};
use spork_engine::{Input, MonoMeasure};
use spork_geom::{Length, Size};
use spork_model::analysis::SourceAnalysis;
use spork_model::common::IdGen;
use spork_model::job::{
    Binding, LogicalPage, PageAdjust, PageKind, PartKind, Product, ProductKind, ProductPart,
    SizeSpec, SourceDoc, SourceStatus,
};
use spork_model::layout::{Generator, SheetSizeSpec};
use spork_model::suggest::{SuggestRequest, SuggestStatus};
use spork_model::{
    AssetId, AssetKind, AssetRef, Job, JobId, LayoutId, PageId, PartId, ProductId, SeededIdGen,
    SourceId, to_file_string,
};

use crate::common::{Ctx, Failure, Outcome};
use crate::run::{input_file, password_for, read_passwords};

/// The product to plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ProductArg {
    /// Bound body (saddle or perfect binding).
    Booklet,
    /// Flat product.
    Flat,
    /// Folded product; needs `--fold`.
    Folded,
    /// Cover of a bound product.
    Cover,
}

/// The binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum BindingArg {
    /// Saddle stitching.
    Saddle,
    /// Perfect binding.
    Perfect,
    /// Section sewn.
    Sewn,
}

/// Arguments of `spork suggest`.
#[derive(Debug, Args)]
pub struct SuggestArgs {
    /// PDF files or images.
    #[arg(value_name = "FILE", required = true)]
    pub files: Vec<PathBuf>,
    /// The product.
    #[arg(long, value_enum)]
    pub product: ProductArg,
    /// Finished size: a format name (`A5`) or a measure (`148x210mm`); default: the first page.
    #[arg(long, value_name = "FORMAT")]
    pub finished: Option<String>,
    /// Binding of a bound product.
    #[arg(long, value_enum)]
    pub binding: Option<BindingArg>,
    /// Fold scheme of a folded product (library id).
    #[arg(long, value_name = "ID")]
    pub fold: Option<String>,
    /// Allowed presses (library ids); repeatable.
    #[arg(long, value_name = "ID")]
    pub press: Vec<String>,
    /// Allowed sheet formats (library ids); repeatable.
    #[arg(long, value_name = "ID")]
    pub sheet: Vec<String>,
    /// Number of suggestions.
    #[arg(long, value_name = "N", default_value_t = 3)]
    pub top: u32,
    /// Take over this suggestion (rank from 1) and save the job; needs `-o`.
    #[arg(long, value_name = "RANK", requires = "output")]
    pub apply: Option<usize>,
    /// Job file written by `--apply`.
    #[arg(short, long, value_name = "FILE")]
    pub output: Option<PathBuf>,
    /// File with lines `<file name><TAB><password>` for encrypted files; `-` reads the lines from the standard input.
    #[arg(long = "password-file", value_name = "FILE")]
    pub password_file: Option<PathBuf>,
}

fn asset_id(text: &str) -> Result<AssetId, Failure> {
    AssetId::new(text).map_err(|_| Failure::input(format!("`{text}` is not a library id")))
}

fn source_doc(id: SourceId, file: &spork_library::InputFile) -> SourceDoc {
    SourceDoc {
        id,
        kind: file.kind,
        path_abs: file.path.clone(),
        path_rel: None,
        sha256: file.sha256.clone(),
        size: file.size,
        mtime: file.mtime,
        page_count: u32::try_from(file.pages.len()).unwrap_or(u32::MAX),
        fallback_dpi: None,
        password: None,
        color_info_cache_key: None,
        status: SourceStatus::Ok,
    }
}

/// `spork suggest`.
///
/// # Errors
/// Exit code 2 for input that cannot be used or a rank that does not exist.
pub fn run(ctx: &Ctx, args: &SuggestArgs) -> Result<Outcome, Failure> {
    let library = ctx.library();
    let passwords = match &args.password_file {
        Some(path) => read_passwords(path)?,
        None => BTreeMap::new(),
    };

    // The job: all pages of all files in one part.
    let mut seed = String::new();
    let mut analyses: Vec<(PathBuf, SourceAnalysis, Option<String>)> = Vec::new();
    for path in &args.files {
        let password = password_for(&passwords, path);
        let analysis = crate::run::analyse(path, password.as_deref(), None, None)?;
        seed.push_str(&analysis.sha256);
        analyses.push((path.clone(), analysis, password));
    }
    let mut ids = SeededIdGen::new("spork-cli.suggest", seed.as_bytes());
    let mut job = Job::new(JobId(ids.next_uuid()));
    job.meta.name = args
        .files
        .first()
        .and_then(|p| p.file_stem())
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let part_id = PartId(ids.next_uuid());
    let layout_id = LayoutId(ids.next_uuid());
    let mut part = ProductPart::new(
        part_id,
        "Content",
        match args.product {
            ProductArg::Cover => PartKind::Cover,
            ProductArg::Booklet => PartKind::Body,
            ProductArg::Flat | ProductArg::Folded => PartKind::Flat,
        },
    );
    let mut metas = BTreeMap::new();
    let mut first_page: Option<Size<Length>> = None;
    for (path, analysis, _) in &analyses {
        let file = input_file(path, analysis)?;
        let source = SourceId(ids.next_uuid());
        job.sources.push_back(source_doc(source, &file));
        metas.insert(source, analysis.meta.clone());
        for (index, size) in file.pages.iter().enumerate() {
            first_page.get_or_insert(*size);
            let page = PageId(ids.next_uuid());
            job.pages.push_back(LogicalPage {
                id: page,
                kind: PageKind::Content {
                    source,
                    page_index: u32::try_from(index).unwrap_or(u32::MAX),
                },
                label: None,
                adjust: PageAdjust::default(),
            });
            part.pages.push_back(page);
        }
    }

    let finished = match &args.finished {
        Some(text) => spork_library::parse_size(text).ok_or_else(|| {
            Failure::input(format!(
                "`{text}` is neither a format name nor a size like 148x210mm"
            ))
        })?,
        None => first_page.ok_or_else(|| Failure::input("the files have no pages"))?,
    };
    let kind = match args.product {
        ProductArg::Booklet | ProductArg::Cover => ProductKind::Bound,
        ProductArg::Flat => ProductKind::Flat,
        ProductArg::Folded => {
            let fold = args
                .fold
                .as_deref()
                .ok_or_else(|| Failure::input("a folded product needs --fold <scheme id>"))?;
            let fold = asset_id(fold)?;
            if library
                .get(&AssetRef::new(AssetKind::FoldScheme, fold.clone()))
                .is_none()
            {
                return Err(Failure::input(format!(
                    "the library has no fold scheme `{fold}`"
                )));
            }
            ProductKind::Folded { fold }
        }
    };
    let mut product = Product::new(ProductId(ids.next_uuid()), "Product", kind);
    product.finished_size = SizeSpec::Fixed { size: finished };
    product.binding = match (args.product, args.binding) {
        (ProductArg::Flat | ProductArg::Folded, _) => Binding::None,
        (_, Some(BindingArg::Perfect)) => Binding::PerfectBound {
            milling: Length::mm(3.0),
        },
        (_, Some(BindingArg::Sewn)) => Binding::SectionSewn,
        (_, Some(BindingArg::Saddle) | None) => Binding::SaddleStitch {
            lip: Length::mm(0.0),
        },
    };
    product.parts.push_back(part);
    job.products.push_back(product);

    // The planning reads every preset of the library through the job's snapshots.
    for kind in [
        AssetKind::Press,
        AssetKind::Paper,
        AssetKind::SheetFormat,
        AssetKind::FoldScheme,
        AssetKind::MarkDef,
        AssetKind::MarkSet,
    ] {
        for entry in library.list(kind) {
            job.overrides.insert(entry.doc.clone());
        }
    }
    if let Ok(id) = AssetId::new("markset.standard")
        && job
            .overrides
            .contains(&AssetRef::new(AssetKind::MarkSet, id.clone()))
    {
        job.mark_sets.push(id);
    }

    let mut request = SuggestRequest::new(part_id, layout_id);
    request.top = args.top.max(1);
    for id in &args.press {
        request.presses.push(asset_id(id)?);
    }
    for id in &args.sheet {
        request.sheets.push(asset_id(id)?);
    }
    if let Some(fold) = &args.fold
        && args.product != ProductArg::Folded
    {
        request.folds.push(asset_id(fold)?);
    }

    let suggestions = spork_engine::suggest::suggest(
        &Input {
            job: &job,
            sources: &metas,
            library: &job.overrides,
            context: &ctx.context,
            measure: Arc::new(MonoMeasure),
            mark_files: &BTreeMap::new(),
            records: None,
        },
        &request,
    );

    let mut outcome = Outcome::default();
    let name_of = |kind: AssetKind, id: &AssetId| {
        library
            .get(&AssetRef::new(kind, id.clone()))
            .map_or_else(|| id.to_string(), |a| a.name().to_owned())
    };
    let mut rows = Vec::new();
    outcome.line(ctx.i18n.suggest_status(ctx.lang, &suggestions));
    for (i, s) in suggestions.list.iter().enumerate() {
        let sheet = &s.layout.sheet;
        let press = sheet.press.as_ref().map(|id| name_of(AssetKind::Press, id));
        let sheet_format = s
            .sheet_format
            .as_ref()
            .map(|id| name_of(AssetKind::SheetFormat, id));
        let size_mm = match sheet.sheet_size {
            SheetSizeSpec::Fixed { size } => Some([mm(size.w), mm(size.h)]),
            SheetSizeSpec::FromLayout { .. } => None,
        };
        let scheme = match &s.layout.generator {
            Generator::Signature { scheme, .. } => Some(name_of(AssetKind::FoldScheme, scheme)),
            _ => None,
        };
        let style = serde_json::to_value(sheet.work_style)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        let reason = ctx.i18n.suggest_reason(ctx.lang, &s.reason);
        outcome.line(format!(
            "{}. {} | {} | {} | {} | {} sheet(s) | index {} | {}",
            i + 1,
            press.as_deref().unwrap_or("-"),
            match (&sheet_format, size_mm) {
                (Some(f), _) => f.clone(),
                (None, Some([w, h])) => format!("{w} x {h} mm"),
                (None, None) => "-".to_owned(),
            },
            scheme.as_deref().unwrap_or("-"),
            style,
            s.figures.paper,
            s.index,
            reason
        ));
        rows.push(json!({
            "rank": i + 1,
            "press": press,
            "sheet_format": sheet_format,
            "sheet_size_mm": size_mm,
            "scheme": scheme,
            "work_style": style,
            "sheets": s.figures.sheets,
            "press_sheets": s.figures.paper,
            "forms": s.figures.forms,
            "plates": s.figures.plates,
            "utilization": (s.figures.utilization * 1000.0).round() / 1000.0,
            "index": s.index,
            "reason": reason,
        }));
    }
    outcome.field("status", json!(suggestions.status.as_str()));
    outcome.field("suggestions", Value::Array(rows));

    if let Some(rank) = args.apply {
        let output = args
            .output
            .as_ref()
            .ok_or_else(|| Failure::input("--apply needs -o <job file>"))?;
        let Some(chosen) = rank.checked_sub(1).and_then(|i| suggestions.list.get(i)) else {
            return Err(Failure::input(format!(
                "there is no suggestion {rank} ({} found)",
                suggestions.list.len()
            )));
        };
        spork_engine::suggest::apply(&mut job, chosen);
        job.overrides = Default::default();
        let _ = spork_library::embed_snapshots(&mut job, &library);
        let out_dir = output
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default();
        for source in &mut job.sources {
            source.path_rel =
                crate::cmd::template::relative_to(&out_dir, std::path::Path::new(&source.path_abs))
                    .map(|p| p.to_string_lossy().replace('\\', "/"));
        }
        std::fs::write(output, to_file_string(&job))
            .map_err(|e| Failure::io(format!("cannot write {}: {e}", output.display())))?;
        outcome.line(format!("Wrote {}", output.display()));
        outcome
            .files
            .push(crate::common::FileReport::of(output, "job", None)?);
    } else if suggestions.status != SuggestStatus::Ok {
        // Nothing to apply, nothing failed: the status line says it.
    }
    let _ = password_for;
    Ok(outcome)
}

fn mm(l: Length) -> f64 {
    (l.to_pt() * 25.4 / 72.0 * 10.0).round() / 10.0
}
