// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork render` (spec `cli` 3): a sheet of a job or a page of a PDF as PNG.
//!
//! PDFium runs only in the render worker process (ADR-0014). The worker program is found next
//! to this program; the environment variables `SPORK_RENDER_WORKER` and `SPORK_PDFIUM` name
//! other locations (development and tests).

use std::path::{Path, PathBuf};

use clap::{Args, ValueEnum};
use serde_json::json;
use spork_geom::{Quadrant, Side};
use spork_model::compose::{ComposeFile, ComposePage, ComposeRequest, FileContent};
use spork_pdf::compose::compose;
use spork_render::RenderWorker;

use crate::common::{Ctx, Failure, FileReport, Outcome};
use crate::run::{Inputs, plan, prepare};
use crate::write::compose_sources;

/// The largest image edge in pixels.
const MAX_EDGE: f64 = 8192.0;

/// Which side of a sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum SideArg {
    /// Front side.
    Front,
    /// Back side.
    Back,
}

/// Arguments of `spork render`.
#[derive(Debug, Args)]
pub struct RenderArgs {
    /// A job file, or a PDF whose page is rendered.
    #[arg(value_name = "JOB|PDF")]
    pub input: PathBuf,
    /// Sheet of a job, from 1 over the sheets of all layouts, one layout after the other.
    #[arg(long, value_name = "N", default_value_t = 1)]
    pub sheet: usize,
    /// Side of the sheet.
    #[arg(long, value_enum, default_value = "front")]
    pub side: SideArg,
    /// Page of a PDF, from 1.
    #[arg(long, value_name = "N", default_value_t = 1)]
    pub page: usize,
    /// Resolution: pixels = points x dpi / 72.
    #[arg(long, value_name = "DPI")]
    pub dpi: f64,
    /// The PNG file.
    #[arg(short, long, value_name = "FILE")]
    pub output: PathBuf,
    /// File with lines `<file name><TAB><password>` for encrypted files; `-` reads the lines from the standard input.
    #[arg(long = "password-file", value_name = "FILE")]
    pub password_file: Option<PathBuf>,
}

fn worker_paths() -> (PathBuf, Option<PathBuf>) {
    let program = std::env::var_os("SPORK_RENDER_WORKER").map_or_else(
        || {
            let name = format!("spork-render-worker{}", std::env::consts::EXE_SUFFIX);
            std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|dir| dir.join(&name)))
                .unwrap_or_else(|| PathBuf::from(name))
        },
        PathBuf::from,
    );
    (program, std::env::var_os("SPORK_PDFIUM").map(PathBuf::from))
}

/// Pixels of a page edge; code 2 for more than the maximum.
fn edge_pixels(points: f64, dpi: f64) -> Result<u32, Failure> {
    let pixels = (points * dpi / 72.0).round().max(1.0);
    if pixels > MAX_EDGE {
        return Err(Failure::input(format!(
            "the image would be {pixels:.0} pixels wide or high; the limit is {MAX_EDGE:.0}, use a smaller --dpi"
        )));
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Ok(pixels as u32)
}

/// Size in points of a page as PDFium draws it.
fn page_points(boxes: &spork_geom::PageBoxes) -> (f64, f64) {
    let crop = boxes.effective().crop;
    let (w, h) = (
        crop.width() * boxes.user_unit,
        crop.height() * boxes.user_unit,
    );
    match boxes.rotate {
        Quadrant::R90 | Quadrant::R270 => (h, w),
        _ => (w, h),
    }
}

/// `spork render`.
///
/// # Errors
/// Exit code 2 for input that cannot be rendered, 3 for a PNG that cannot be written, 4 when
/// the render worker is missing or fails.
pub fn run(ctx: &Ctx, args: &RenderArgs) -> Result<Outcome, Failure> {
    if !args.dpi.is_finite() || args.dpi <= 0.0 {
        return Err(Failure::input("--dpi must be a positive number"));
    }
    if args.sheet == 0 || args.page == 0 {
        return Err(Failure::input("--sheet and --page count from 1"));
    }
    let temp = tempfile::tempdir().map_err(|e| Failure::io(format!("no temporary folder: {e}")))?;
    let is_pdf = args
        .input
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    let mut issues = Vec::new();

    // The PDF to draw, its page (from 0) and its size in points.
    let (pdf, page, points, password) = if is_pdf {
        let passwords = match &args.password_file {
            Some(file) => crate::run::read_passwords(file)?,
            None => std::collections::BTreeMap::new(),
        };
        let password = crate::run::password_for(&passwords, &args.input);
        let analysis = crate::run::analyse(&args.input, password.as_deref(), None, None)?;
        let Some(meta) = analysis.meta.pages.get(args.page - 1) else {
            return Err(Failure::input(format!(
                "{} has {} page(s); there is no page {}",
                args.input.display(),
                analysis.meta.pages.len(),
                args.page
            )));
        };
        (
            args.input.clone(),
            args.page - 1,
            page_points(&meta.boxes),
            password,
        )
    } else {
        let library = ctx.library();
        let prepared = prepare(
            ctx,
            &library,
            &Inputs {
                job: Some(&args.input),
                password_file: args.password_file.as_deref(),
                ..Inputs::default()
            },
        )?;
        let planned = plan(ctx, &prepared);
        let outlines = planned.plan.outlines();
        let Some(outline) = outlines.get(args.sheet - 1) else {
            return Err(Failure::input(format!(
                "the job has {} sheet(s); there is no sheet {}",
                outlines.len(),
                args.sheet
            )));
        };
        let side = match args.side {
            SideArg::Front => Side::Front,
            SideArg::Back => Side::Back,
        };
        if side == Side::Back && !outline.back {
            return Err(Failure::input(format!(
                "sheet {} has no back side",
                args.sheet
            )));
        }
        let (sheet, found) = planned
            .plan
            .sheet(args.sheet - 1)
            .ok_or_else(|| Failure::internal("the sheet cannot be placed"))?;
        issues.extend(prepared.issues.iter().cloned());
        issues.extend(planned.issues.iter().cloned());
        issues.extend(found);
        let path = temp.path().join("sheet.pdf");
        let request = ComposeRequest {
            title: prepared.job.meta.name.clone(),
            producer: format!("Spork Imposer {}", env!("CARGO_PKG_VERSION")),
            context: ctx.context.clone(),
            settings: prepared.job.output.clone(),
            sources: compose_sources(&prepared),
            sheets: vec![sheet],
            files: vec![ComposeFile {
                path: path.display().to_string(),
                pages: vec![ComposePage {
                    sheet: 0,
                    side,
                    turn: Quadrant::R0,
                    registration: None,
                    label: None,
                }],
                content: FileContent::All,
                header: None,
            }],
            output_intent: None,
            cut_layer: false,
        };
        compose(&request, &prepared.passwords, &mut |_, _| true)
            .map_err(|e| Failure::internal(format!("composing the sheet failed: {e}")))?;
        let analysis = crate::run::analyse(&path, None, None, None)?;
        let meta = analysis
            .meta
            .pages
            .first()
            .ok_or_else(|| Failure::internal("the composed sheet has no page"))?;
        (path.clone(), 0, page_points(&meta.boxes), None)
    };

    let width = edge_pixels(points.0, args.dpi)?;
    let height = edge_pixels(points.1, args.dpi)?;
    let image = draw(&pdf, page, password.as_deref(), width, height)?;
    write_png(&args.output, &image)?;

    let mut outcome = Outcome::default();
    outcome.line(format!(
        "Wrote {} ({} x {} px)",
        args.output.display(),
        image.width,
        image.height
    ));
    outcome.field("width_px", json!(image.width));
    outcome.field("height_px", json!(image.height));
    outcome
        .files
        .push(FileReport::of(&args.output, "png", None)?);
    outcome.issues = crate::common::dedup_issues(issues);
    Ok(outcome)
}

fn draw(
    pdf: &Path,
    page: usize,
    password: Option<&str>,
    width: u32,
    height: u32,
) -> Result<spork_render::Image, Failure> {
    let (program, pdfium) = worker_paths();
    let missing = |e: &dyn std::fmt::Display| {
        Failure::internal(format!(
            "the render worker {} cannot be used: {e}",
            program.display()
        ))
    };
    let mut worker = RenderWorker::spawn(&program, pdfium.as_deref()).map_err(|e| missing(&e))?;
    let doc = worker.open(pdf, password).map_err(|e| missing(&e))?;
    let page = u32::try_from(page).map_err(|_| Failure::input("page number too large"))?;
    let image = worker
        .thumbnail(doc.doc, page, width, height)
        .map_err(|e| Failure::internal(format!("rendering failed: {e}")))?;
    let _ = worker.close(doc.doc);
    let _ = worker.shutdown();
    Ok(image)
}

fn write_png(path: &Path, image: &spork_render::Image) -> Result<(), Failure> {
    let io =
        |e: &dyn std::fmt::Display| Failure::io(format!("cannot write {}: {e}", path.display()));
    let file = std::fs::File::create(path).map_err(|e| io(&e))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| io(&e))?;
    writer.write_image_data(&image.rgba).map_err(|e| io(&e))?;
    writer.finish().map_err(|e| io(&e))
}

#[cfg(test)]
mod tests {
    use super::edge_pixels;

    #[test]
    fn pixels_follow_points_and_dpi() {
        assert_eq!(edge_pixels(72.0, 72.0).ok(), Some(72));
        assert_eq!(edge_pixels(595.0, 150.0).ok(), Some(1240));
    }

    #[test]
    fn more_than_the_limit_is_an_input_error() {
        let e = edge_pixels(842.0, 1000.0).unwrap_err();
        assert_eq!(e.code, crate::common::EXIT_INPUT);
    }
}
