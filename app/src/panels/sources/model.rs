// SPDX-License-Identifier: GPL-3.0-or-later

//! What the sources panel shows, made from the slices (spec `ui/panels-core.md` 2.2 and 2.3):
//! one [`Row`] per source in the order of the job, with the summary the analysis gives.

use spork_model::analysis::{ColorFamily, ImageFormat, PreflightReport, SourceMeta};
use spork_model::common::SourceId;
use spork_model::job::{SourceKind, SourceStatus};
use spork_model::{Severity, SourceDoc};
use spork_session::{Slice, SliceData};

use crate::session::SliceStore;

/// Two sizes in points that differ by less than this are the same size.
const SIZE_STEP: f64 = 0.1;

/// The colours of a source.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Colours {
    /// A device or ICC based CMYK space is used.
    pub cmyk: bool,
    /// An RGB space is used (device, calibrated or ICC based).
    pub rgb: bool,
    /// A gray space is used.
    pub gray: bool,
    /// A Lab space is used.
    pub lab: bool,
    /// A `DeviceN` space is used.
    pub device_n: bool,
    /// A space that is none of the others.
    pub other: bool,
    /// The spot colours, by name.
    pub spots: Vec<String>,
}

/// What the analysis says about a source.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Brief {
    /// The trimmed sizes of the pages in points, each once, with the number of pages that have
    /// it, in the order they first appear.
    pub sizes: Vec<((f64, f64), usize)>,
    /// Whether a page has bleed: its bleed box reaches beyond its trim box.
    pub bleed: bool,
    /// The colour spaces.
    pub colours: Colours,
    /// `GTS_PDFXVersion`, e.g. `PDF/X-4`.
    pub pdfx: Option<String>,
    /// The output condition of the first PDF/X output intent.
    pub condition: Option<String>,
    /// Names of the fonts that are not embedded.
    pub unembedded: Vec<String>,
    /// Number of layers.
    pub layers: usize,
    /// What the parser repaired.
    pub repairs: Vec<String>,
    /// The file is encrypted: with a password to open it?
    pub encryption: Option<bool>,
    /// The image the source wraps, when it is one.
    pub image: Option<Image>,
}

/// The image of an image source.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    /// File format.
    pub format: &'static str,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Resolution, rounded to whole dpi.
    pub dpi: u32,
    /// The resolution comes from the file.
    pub from_file: bool,
}

/// How many findings of each severity name a source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Findings {
    /// Errors.
    pub errors: usize,
    /// Warnings.
    pub warnings: usize,
    /// Information.
    pub infos: usize,
}

impl Findings {
    /// The most serious severity there is, with its number.
    #[must_use]
    pub fn highest(&self) -> Option<(Severity, usize)> {
        if self.errors > 0 {
            Some((Severity::Error, self.errors))
        } else if self.warnings > 0 {
            Some((Severity::Warning, self.warnings))
        } else if self.infos > 0 {
            Some((Severity::Info, self.infos))
        } else {
            None
        }
    }

    /// All findings.
    #[must_use]
    pub fn total(&self) -> usize {
        self.errors + self.warnings + self.infos
    }
}

/// A source with what the slices tell about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The source.
    pub doc: SourceDoc,
    /// The name of the file.
    pub name: String,
    /// The analysis, once its slice is there; `None` while it is loading or when the file is
    /// missing.
    pub brief: Option<Brief>,
    /// The analysis is on its way.
    pub loading: bool,
    /// The findings that name the source.
    pub findings: Findings,
}

/// The rows and the sum line of the panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    /// The rows in the order of the job.
    pub rows: Vec<Row>,
    /// The sources are known (their slice is there).
    pub known: bool,
}

impl Table {
    /// Pages of all sources.
    #[must_use]
    pub fn pages(&self) -> u32 {
        self.rows.iter().map(|row| row.doc.page_count).sum()
    }

    /// Sources with `status`.
    #[must_use]
    pub fn with_status(&self, status: SourceStatus) -> usize {
        self.rows
            .iter()
            .filter(|row| row.doc.status == status)
            .count()
    }

    /// The row of a source.
    #[must_use]
    pub fn row(&self, id: SourceId) -> Option<&Row> {
        self.rows.iter().find(|row| row.doc.id == id)
    }
}

/// The slices the panel needs: the sources, the findings, and the analysis of every source.
#[must_use]
pub fn slices(store: &SliceStore) -> Vec<Slice> {
    let mut slices = vec![Slice::Sources, Slice::Issues];
    if let Some(entry) = store.get(&Slice::Sources)
        && let Some(SliceData::Sources { sources }) = &entry.data
    {
        slices.extend(
            sources
                .iter()
                .filter(|doc| doc.status != SourceStatus::Missing)
                .map(|doc| Slice::Analysis { source: doc.id }),
        );
    }
    slices
}

/// The table, from what the store holds.
#[must_use]
pub fn table(store: &SliceStore) -> Table {
    let Some(SliceData::Sources { sources }) = store
        .get(&Slice::Sources)
        .and_then(|entry| entry.data.as_ref())
    else {
        return Table::default();
    };
    let issues: &[spork_model::Issue] = match store
        .get(&Slice::Issues)
        .and_then(|entry| entry.data.as_ref())
    {
        Some(SliceData::Issues { issues, .. }) => issues,
        _ => &[],
    };
    let rows = sources
        .iter()
        .map(|doc| {
            let name = file_name(doc);
            let analysis = store.get(&Slice::Analysis { source: doc.id });
            let brief = analysis.and_then(|entry| match &entry.data {
                Some(SliceData::Analysis { meta, report, .. }) => Some(brief_of(meta, report)),
                _ => None,
            });
            let loading = doc.status != SourceStatus::Missing
                && brief.is_none()
                && analysis.is_none_or(|entry| entry.data.is_none() && entry.in_flight());
            let mut findings = Findings::default();
            for issue in issues {
                if crate::panels::frame::source_of_issue(&issue.location) == Some(doc.id) {
                    match issue.severity {
                        Severity::Error => findings.errors += 1,
                        Severity::Warning => findings.warnings += 1,
                        Severity::Info => findings.infos += 1,
                    }
                }
            }
            Row {
                doc: doc.clone(),
                name,
                brief,
                loading,
                findings,
            }
        })
        .collect();
    Table { rows, known: true }
}

/// The name of the file of a source.
#[must_use]
pub fn file_name(doc: &SourceDoc) -> String {
    let path = doc.path_rel.as_deref().unwrap_or(&doc.path_abs);
    std::path::Path::new(path).file_name().map_or_else(
        || path.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Whether the bleed box reaches beyond the trim box on a side, by more than a rounding step.
fn has_bleed(bleed: spork_geom::Rect, trim: spork_geom::Rect) -> bool {
    trim.x0 - bleed.x0 > SIZE_STEP
        || trim.y0 - bleed.y0 > SIZE_STEP
        || bleed.x1 - trim.x1 > SIZE_STEP
        || bleed.y1 - trim.y1 > SIZE_STEP
}

fn brief_of(meta: &SourceMeta, report: &PreflightReport) -> Brief {
    let mut sizes: Vec<((f64, f64), usize)> = Vec::new();
    let mut bleed = false;
    for page in &meta.pages {
        let boxes = page.boxes.effective();
        let trim = boxes.trim;
        bleed |= has_bleed(boxes.bleed, trim);
        let size = (trim.width(), trim.height());
        match sizes.iter_mut().find(|(known, _)| {
            (known.0 - size.0).abs() < SIZE_STEP && (known.1 - size.1).abs() < SIZE_STEP
        }) {
            Some((_, count)) => *count += 1,
            None => sizes.push((size, 1)),
        }
    }
    let mut colours = Colours {
        spots: meta.spot_colors.clone(),
        ..Colours::default()
    };
    for family in report
        .pages
        .iter()
        .flat_map(|page| page.colors.families.iter().copied())
    {
        match family {
            ColorFamily::DeviceCmyk | ColorFamily::IccCmyk => colours.cmyk = true,
            ColorFamily::DeviceRgb | ColorFamily::CalRgb | ColorFamily::IccRgb => {
                colours.rgb = true;
            }
            ColorFamily::DeviceGray | ColorFamily::CalGray | ColorFamily::IccGray => {
                colours.gray = true;
            }
            ColorFamily::Lab => colours.lab = true,
            ColorFamily::DeviceN => colours.device_n = true,
            ColorFamily::Separation => {}
            ColorFamily::Other => colours.other = true,
        }
    }
    Brief {
        sizes,
        bleed,
        colours,
        pdfx: report.pdfx_version.clone(),
        condition: report
            .output_intents
            .iter()
            .map(|intent| {
                if intent.condition.is_empty() {
                    intent.condition_identifier.clone()
                } else {
                    intent.condition.clone()
                }
            })
            .find(|condition| !condition.is_empty()),
        unembedded: report
            .fonts
            .iter()
            .filter(|font| !font.embedded)
            .map(|font| font.name.clone())
            .collect(),
        layers: report.layers.len(),
        repairs: report.repairs.clone(),
        encryption: report
            .encryption
            .as_ref()
            .map(|encryption| encryption.user_password),
        image: meta.image.as_ref().map(|image| Image {
            format: match image.format {
                ImageFormat::Jpeg => "JPEG",
                ImageFormat::Png => "PNG",
                ImageFormat::Tiff => "TIFF",
            },
            width: image.width_px,
            height: image.height_px,
            dpi: image.dpi[0].round() as u32,
            from_file: image.dpi_from_file,
        }),
    }
}

/// Whether the source is an image (its pages come from a wrapper PDF).
#[must_use]
pub fn is_image(doc: &SourceDoc) -> bool {
    doc.kind == SourceKind::Image
}

#[cfg(test)]
mod tests {
    use super::*;
    use spork_geom::Rect;

    #[test]
    fn bleed_is_a_bleed_box_beyond_the_trim_box() {
        let trim = Rect::new(10.0, 10.0, 110.0, 210.0);
        assert!(has_bleed(Rect::new(1.5, 1.5, 118.5, 218.5), trim));
        // Beyond one side is enough.
        assert!(has_bleed(Rect::new(10.0, 10.0, 113.0, 210.0), trim));
        // The same box, or one that differs by less than a rounding step, is no bleed.
        assert!(!has_bleed(trim, trim));
        assert!(!has_bleed(Rect::new(10.05, 9.95, 110.05, 210.0), trim));
    }
}
