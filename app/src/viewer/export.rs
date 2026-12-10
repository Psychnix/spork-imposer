// SPDX-License-Identifier: GPL-3.0-or-later

//! The export: one PDF with front and back of every sheet, written by the PDF worker.

use std::collections::BTreeMap;
use std::path::Path;

use spork_engine::output::{PressOutput, SheetOutline, plan_output};
use spork_model::ImposedJob;
use spork_model::compose::{ComposeFile, ComposeRequest, ComposeSource, FileContent};
use spork_model::job::{RenderContext, SourceKind};
use spork_model::output::OutputSettings;

use crate::viewer::job::{SOURCE_ID, Source};
use crate::viewer::workers::{self, Paths};

/// The request that writes every side of every sheet of `imposed` into one file `out`.
#[must_use]
pub fn request(imposed: &ImposedJob, source: &Source, out: &Path) -> ComposeRequest {
    let settings = OutputSettings::default();
    // The default settings give one file; if they ever split, the pages still go into one file.
    let sheets: Vec<SheetOutline> = imposed
        .sheets
        .iter()
        .map(|s| SheetOutline::of(s, false))
        .collect();
    let pages = plan_output(&sheets, &settings, &|_| PressOutput::default())
        .into_iter()
        .flat_map(|file| file.pages)
        .collect();
    ComposeRequest {
        title: source
            .path
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned()),
        producer: format!("Spork Imposer {}", env!("CARGO_PKG_VERSION")),
        context: RenderContext::default(),
        settings,
        sources: vec![ComposeSource {
            id: SOURCE_ID,
            path: source.path.display().to_string(),
            kind: SourceKind::Pdf,
            fallback_dpi: None,
            analysis: (*source.analysis).clone(),
        }],
        sheets: imposed.sheets.clone(),
        files: vec![ComposeFile {
            path: out.display().to_string(),
            pages,
            content: FileContent::All,
            header: None,
        }],
        output_intent: None,
        cut_layer: false,
    }
}

/// Writes `request` in a new PDF worker. Returns the files written.
///
/// # Errors
/// With a readable message.
pub fn write(
    paths: &Paths,
    request: &ComposeRequest,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Vec<String>, String> {
    let mut worker = workers::spawn_pdf_worker(paths)?;
    let result = spork_session::compose_in_worker(
        &mut worker,
        request,
        &BTreeMap::new(),
        &mut |done, total| {
            progress(done, total);
            true
        },
    )
    .map_err(|e| e.to_string())?;
    Ok(result.files)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use spork_geom::Side;

    use super::*;
    use crate::viewer::job::{build, synthetic_source};
    use crate::viewer::presets::Preset;

    #[test]
    fn the_request_lists_every_side_of_every_sheet_once() {
        let source = synthetic_source(32, (148.0, 210.0), 3.0);
        for preset in Preset::ALL {
            let imposed = build(preset, &source, true).expect("job").impose();
            let out = Path::new("/tmp/out.pdf");
            let request = request(&imposed, &source, out);

            assert_eq!(request.sheets, imposed.sheets);
            assert_eq!(request.sources.len(), 1);
            assert_eq!(request.sources[0].id, SOURCE_ID);
            assert_eq!(request.sources[0].path, "/test/source.pdf");
            assert_eq!(request.files.len(), 1);
            assert_eq!(request.files[0].path, "/tmp/out.pdf");

            let listed: Vec<(u32, Side)> = request.files[0]
                .pages
                .iter()
                .map(|p| (p.sheet, p.side))
                .collect();
            let unique: BTreeSet<(u32, u8)> = listed
                .iter()
                .map(|(sheet, side)| (*sheet, u8::from(*side == Side::Back)))
                .collect();
            assert_eq!(unique.len(), listed.len(), "{preset:?}: a side twice");

            let mut expected = 0;
            for (i, sheet) in imposed.sheets.iter().enumerate() {
                let i = u32::try_from(i).expect("index");
                assert!(listed.contains(&(i, Side::Front)), "{preset:?} sheet {i}");
                expected += 1;
                if sheet.back.is_some() {
                    assert!(listed.contains(&(i, Side::Back)), "{preset:?} sheet {i}");
                    expected += 1;
                }
            }
            assert_eq!(listed.len(), expected, "{preset:?}");
        }
    }
}
