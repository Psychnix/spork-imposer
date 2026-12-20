// SPDX-License-Identifier: GPL-3.0-or-later

//! What the PDF worker needs to write the output files of a job (plan 6.4), and the PDF/X
//! preconditions.
//!
//! The caller resolves everything that needs the job, the library or the user's language:
//! which sheet sides go into which file, file names, page labels, the press settings of the
//! back sides and the ICC profile of the output intent. The worker only draws and writes.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use spork_geom::{Quadrant, Side};

use crate::analysis::{ColorFamily, OutputIntentInfo, SourceAnalysis};
use crate::common::SourceId;
use crate::imposed::ImposedSheet;
use crate::issue::{Issue, IssueCode, IssueLoc};
use crate::job::{RenderContext, SourceKind};
use crate::layout::DuplexOffset;
use crate::output::{OutputSettings, PdfStandard};

/// Everything needed to write the output files of a job.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComposeRequest {
    /// Title of the documents: the job name.
    pub title: String,
    /// Producer, e.g. `"Spork Imposer 0.3.0"`.
    pub producer: String,
    /// Time of the output; the same context gives the same bytes.
    pub context: RenderContext,
    /// The output settings of the job.
    pub settings: OutputSettings,
    /// Every source a placement may refer to.
    pub sources: Vec<ComposeSource>,
    /// The sheets the files refer to by index.
    pub sheets: Vec<ImposedSheet>,
    /// The files to write, in this order.
    pub files: Vec<ComposeFile>,
    /// ICC profile of the output intent chosen by the user; `None` takes the output intent of
    /// the first source that has one.
    pub output_intent: Option<IntentProfile>,
    /// Draw the cut lines of the sheets in the layer „Spork – Schnitt“ (ISO 19593-1 step
    /// „Cutting“).
    #[serde(default)]
    pub cut_layer: bool,
}

/// A source document of the output.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComposeSource {
    /// Id the placements use.
    pub id: SourceId,
    /// File to read.
    pub path: String,
    /// PDF or raster image.
    pub kind: SourceKind,
    /// Resolution for an image that names none; `None` means 300 dpi.
    pub fallback_dpi: Option<u32>,
    /// Analysis of the file, for the PDF/X preconditions.
    pub analysis: SourceAnalysis,
}

/// ICC profile and printing condition of the output intent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntentProfile {
    /// ICC file.
    pub path: String,
    /// `/OutputConditionIdentifier`, e.g. `"FOGRA39"`.
    pub identifier: String,
    /// `/OutputCondition`, readable.
    pub condition: String,
    /// `/RegistryName`, e.g. `"http://www.color.org"`.
    pub registry: String,
}

/// One output file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComposeFile {
    /// Where to write it; numbered when it exists and the settings say so.
    pub path: String,
    /// Its pages in order.
    pub pages: Vec<ComposePage>,
    /// What its pages show of their sheet sides (spec `vdp` 7).
    #[serde(default, skip_serializing_if = "is_default")]
    pub content: FileContent,
    /// What the file needs before its first page; required when the sheets come one at a
    /// time, otherwise taken from the sheets (spec `vdp` 8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<StreamHeader>,
}

/// What the pages of an output file show of their sheet sides (spec `vdp` 7).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FileContent {
    /// Everything.
    #[default]
    All,
    /// Placements, marks that are the same on every piece, and cut lines. A page equal to the
    /// page before it in the same file is left out.
    Background,
    /// Only the marks that change from piece to piece.
    Variable,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// What an output file needs before its first sheet, so that sheets can be composed one at a
/// time (spec `vdp` 8). Marks and mark files are what may occur, not what will.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamHeader {
    /// Source pages placed on any sheet, from 0, by source.
    pub pages: BTreeMap<SourceId, BTreeSet<u32>>,
    /// Image and PDF files of marks that may be placed, with their pages from 0 and where the
    /// first of them is set up.
    pub mark_files: Vec<HeaderMarkFile>,
    /// Some sheet side may carry marks.
    pub marks: bool,
    /// Some sheet side has cut lines.
    pub cut_lines: bool,
    /// Longest edge of the output media of any sheet, in points.
    pub max_media_edge: f64,
}

/// An image or PDF file of marks in a [`StreamHeader`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeaderMarkFile {
    /// The file.
    pub path: String,
    /// Its pages, from 0; an image has page 0.
    pub pages: BTreeSet<u32>,
    /// It is an image, not a PDF.
    pub image: bool,
    /// Where the first mark that places it is set up, for findings about the file.
    pub location: IssueLoc,
}

/// One page of an output file: one side of a sheet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComposePage {
    /// Index into [`ComposeRequest::sheets`].
    pub sheet: u32,
    /// Side of the sheet.
    pub side: Side,
    /// Clockwise turn of the side on the output page.
    pub turn: Quadrant,
    /// Duplex registration correction, applied last, on the output page (plan 5.15). Boxed:
    /// most pages have none, and a streamed output holds a page list of every sheet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registration: Option<Box<DuplexOffset>>,
    /// Page label, e.g. "Bogen 1 Vorderseite".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// What the worker reports after writing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComposeResult {
    /// The files written, in the order of the request; numbered names where a file existed.
    pub files: Vec<String>,
    /// The files carry the PDF/X label of the settings.
    pub pdfx: bool,
    /// Findings, e.g. why the PDF/X label is missing.
    pub issues: Vec<Issue>,
}

/// A source as far as the PDF/X preconditions see it.
#[derive(Clone, Copy, Debug)]
pub struct PdfxSource<'a> {
    /// Its id.
    pub id: SourceId,
    /// Its analysis.
    pub analysis: &'a SourceAnalysis,
    /// Pages placed in the output, from 0.
    pub pages: &'a BTreeSet<u32>,
}

/// Highest PDF version a PDF/X standard allows; `None` for plain PDF.
#[must_use]
pub fn pdfx_version(standard: PdfStandard) -> Option<&'static str> {
    match standard {
        PdfStandard::PdfX4 => Some("1.6"),
        PdfStandard::PdfX1a => Some("1.4"),
        PdfStandard::Pdf17 => None,
    }
}

/// Checks whether the output may carry the PDF/X label of `standard` (plan 6.4 item 1). We
/// convert nothing, so every placed page must already fit: fonts embedded, no encryption,
/// one printing condition, colour spaces that fit it, a PDF version the standard allows and,
/// for PDF/X-1a, no transparency.
///
/// `intent` is the output intent the files get. Each reason is one `W_PDFX_NOT_LABELED` with
/// the argument `reason`; an empty result means the label is set. Sources whose output intent
/// differs from `intent` also give `W_MIXED_OUTPUT_INTENTS`, for every standard.
#[must_use]
pub fn pdfx_findings(
    standard: PdfStandard,
    sources: &[PdfxSource<'_>],
    intent: Option<&OutputIntentInfo>,
) -> Vec<Issue> {
    let mut out = Vec::new();
    let label = pdfx_version(standard).map(|max| (standard_name(standard), max));
    let not_labeled = |reason: &str, at: IssueLoc| {
        let (name, _) = label.unwrap_or_default();
        Issue::new(IssueCode::PdfxNotLabeled, at)
            .arg("standard", name)
            .arg("reason", reason)
    };
    // Only a PDF/X output intent makes a file PDF/X; one for PDF/A does not.
    if label.is_some() && !intent.is_some_and(OutputIntentInfo::is_pdfx) {
        out.push(not_labeled("output_intent", IssueLoc::Job));
    }
    let intent_space = intent
        .and_then(|i| i.profile.as_ref())
        .map(|p| p.color_space.trim().to_ascii_uppercase());
    // PDF/X-1a prints in CMYK (or grey): an RGB or other printing condition does not fit.
    if standard == PdfStandard::PdfX1a
        && let Some(space) = intent_space.as_deref()
        && !matches!(space, "CMYK" | "GRAY")
    {
        out.push(not_labeled("intent_color", IssueLoc::Job).arg("color", space));
    }

    for source in sources {
        let at = || IssueLoc::Source { id: source.id };
        let report = &source.analysis.report;
        // A source's intents for other purposes (e.g. PDF/A next to PDF/X) say nothing about
        // the printing condition of the chosen kind.
        let differs = |own: &&OutputIntentInfo| {
            intent.is_some_and(|i| own.subtype == i.subtype && !own.same_condition(i))
        };
        if let Some(intent) = intent
            && let Some(own) = report.output_intents.iter().find(differs)
        {
            out.push(
                Issue::new(IssueCode::MixedOutputIntents, at())
                    .arg("found", &own.condition_identifier)
                    .arg("expected", &intent.condition_identifier),
            );
        }
        let Some((_, max)) = label else { continue };
        if report.encryption.is_some() {
            out.push(not_labeled("encrypted", at()));
        }
        let version = &source.analysis.meta.pdf_version;
        if version_above(version, max) {
            out.push(not_labeled("version", at()).arg("version", version));
        }
        if report.output_intents.iter().any(|own| differs(&own)) {
            out.push(not_labeled("intent_mismatch", at()));
        }
        for font in report.fonts.iter().filter(|f| !f.embedded) {
            if font.pages.iter().any(|p| source.pages.contains(p)) {
                out.push(not_labeled("font", at()).arg("font", &font.name));
            }
        }
        let used = || {
            report
                .pages
                .iter()
                .zip(0u32..)
                .filter(|(_, index)| source.pages.contains(index))
                .map(|(page, _)| page)
        };
        let mut families = BTreeSet::new();
        for page in used() {
            families.extend(page.colors.families.iter().copied());
            families.extend(page.colors.spots.iter().map(|s| s.alternate));
        }
        for family in families {
            if !color_fits(standard, family, intent_space.as_deref()) {
                out.push(not_labeled("color", at()).arg("color", pdf_name(family)));
            }
        }
        if standard == PdfStandard::PdfX1a && used().any(|page| page.transparency || page.group) {
            out.push(not_labeled("transparency", at()));
        }
        // Optional content came with PDF 1.5; PDF/X-1a (1.4) has none.
        if standard == PdfStandard::PdfX1a && !report.layers.is_empty() {
            out.push(not_labeled("layers", at()));
        }
    }
    out
}

/// Name of the standard as written into `GTS_PDFXVersion`.
#[must_use]
pub fn standard_name(standard: PdfStandard) -> &'static str {
    match standard {
        PdfStandard::PdfX4 => "PDF/X-4",
        PdfStandard::PdfX1a => "PDF/X-1a:2003",
        PdfStandard::Pdf17 => "PDF 1.7",
    }
}

/// Whether PDF version `version` (e.g. `"1.7"`) is above `max`.
fn version_above(version: &str, max: &str) -> bool {
    let parse = |v: &str| {
        let mut parts = v.trim().split('.').map(|p| p.parse::<u32>().unwrap_or(0));
        (parts.next().unwrap_or(0), parts.next().unwrap_or(0))
    };
    parse(version) > parse(max)
}

/// Whether content in `family` may stay unconverted under `standard`, with an output intent of
/// ICC data colour space `intent` (e.g. `"CMYK"`).
fn color_fits(standard: PdfStandard, family: ColorFamily, intent: Option<&str>) -> bool {
    use ColorFamily as F;
    match standard {
        PdfStandard::Pdf17 => true,
        // CMYK, grey and spot colours only; CMYK needs a CMYK printing condition.
        PdfStandard::PdfX1a => match family {
            F::DeviceGray | F::Separation | F::DeviceN => true,
            F::DeviceCmyk => intent.is_none_or(|i| i == "CMYK"),
            _ => false,
        },
        // Device-independent colour is fine; device RGB and CMYK need an intent of their own
        // kind. Without any intent the missing intent is the reason already.
        PdfStandard::PdfX4 => match family {
            F::DeviceRgb => intent.is_none_or(|i| i == "RGB"),
            F::DeviceCmyk => intent.is_none_or(|i| i == "CMYK"),
            F::Other => false,
            _ => true,
        },
    }
}

/// PDF name of a colour space family, for messages.
fn pdf_name(family: ColorFamily) -> &'static str {
    match family {
        ColorFamily::DeviceGray => "DeviceGray",
        ColorFamily::DeviceRgb => "DeviceRGB",
        ColorFamily::DeviceCmyk => "DeviceCMYK",
        ColorFamily::CalGray => "CalGray",
        ColorFamily::CalRgb => "CalRGB",
        ColorFamily::Lab => "Lab",
        ColorFamily::IccGray => "ICCBased (Gray)",
        ColorFamily::IccRgb => "ICCBased (RGB)",
        ColorFamily::IccCmyk => "ICCBased (CMYK)",
        ColorFamily::Separation => "Separation",
        ColorFamily::DeviceN => "DeviceN",
        ColorFamily::Other => "?",
    }
}

#[cfg(test)]
mod tests {
    use spork_geom::{PageBoxes, Rect};

    use super::*;
    use crate::analysis::{
        ColorUse, Encryption, FontInfo, IccInfo, PageMeta, PageReport, PreflightReport, SourceMeta,
    };

    fn intent(id: &str, space: &str) -> OutputIntentInfo {
        OutputIntentInfo {
            subtype: "GTS_PDFX".into(),
            condition_identifier: id.into(),
            condition: String::new(),
            registry: String::new(),
            info: String::new(),
            profile: Some(IccInfo {
                description: id.into(),
                color_space: space.into(),
                components: 4,
                hash: id.into(),
            }),
        }
    }

    fn analysis(version: &str, pages: Vec<PageReport>) -> SourceAnalysis {
        SourceAnalysis {
            version: crate::analysis::ANALYSIS_VERSION,
            sha256: "0".repeat(64),
            size: 1,
            meta: SourceMeta {
                pdf_version: version.into(),
                spot_alternates: Vec::new(),
                pages: pages
                    .iter()
                    .map(|_| PageMeta {
                        boxes: PageBoxes::media_only(Rect::new(0.0, 0.0, 10.0, 10.0)),
                        spot_colors: vec![],
                        objects: None,
                    })
                    .collect(),
                spot_colors: vec![],
                image: None,
            },
            report: PreflightReport {
                pages,
                ..PreflightReport::default()
            },
        }
    }

    fn page(families: &[ColorFamily], transparency: bool) -> PageReport {
        PageReport {
            colors: ColorUse {
                families: families.to_vec(),
                spots: vec![],
            },
            transparency,
            ..PageReport::default()
        }
    }

    fn reasons(issues: &[Issue]) -> Vec<String> {
        issues
            .iter()
            .map(|i| {
                let mut s = i.code.as_str().to_owned();
                if let Some(r) = i.args.get("reason") {
                    s = format!("{s}:{r}");
                }
                s
            })
            .collect()
    }

    #[test]
    fn a_fitting_cmyk_source_keeps_the_label() {
        let a = analysis("1.6", vec![page(&[ColorFamily::DeviceCmyk], true)]);
        let pages = BTreeSet::from([0]);
        let sources = [PdfxSource {
            id: SourceId(uuid::Uuid::from_u128(1)),
            analysis: &a,
            pages: &pages,
        }];
        let fogra = intent("FOGRA39", "CMYK");
        assert_eq!(
            pdfx_findings(PdfStandard::PdfX4, &sources, Some(&fogra)),
            vec![]
        );
        assert_eq!(
            reasons(&pdfx_findings(PdfStandard::PdfX1a, &sources, Some(&fogra))),
            [
                "W_PDFX_NOT_LABELED:version",
                "W_PDFX_NOT_LABELED:transparency"
            ]
        );
    }

    #[test]
    fn every_unmet_precondition_is_a_reason() {
        let mut a = analysis(
            "1.7",
            vec![
                page(&[ColorFamily::DeviceRgb], false),
                page(&[ColorFamily::Lab], false),
            ],
        );
        a.report.encryption = Some(Encryption {
            user_password: false,
        });
        a.report.output_intents = vec![intent("GRACoL", "CMYK")];
        a.report.fonts = vec![
            FontInfo {
                name: "Unused".into(),
                kind: "TrueType".into(),
                embedded: false,
                subset: false,
                pages: vec![1],
            },
            FontInfo {
                name: "Arial".into(),
                kind: "TrueType".into(),
                embedded: false,
                subset: false,
                pages: vec![0],
            },
        ];
        // Only page 0 is placed: the Lab page and the font on it do not count.
        let pages = BTreeSet::from([0]);
        let sources = [PdfxSource {
            id: SourceId(uuid::Uuid::from_u128(1)),
            analysis: &a,
            pages: &pages,
        }];
        let fogra = intent("FOGRA39", "CMYK");
        let issues = pdfx_findings(PdfStandard::PdfX4, &sources, Some(&fogra));
        assert_eq!(
            reasons(&issues),
            [
                "W_MIXED_OUTPUT_INTENTS",
                "W_PDFX_NOT_LABELED:encrypted",
                "W_PDFX_NOT_LABELED:version",
                "W_PDFX_NOT_LABELED:intent_mismatch",
                "W_PDFX_NOT_LABELED:font",
                "W_PDFX_NOT_LABELED:color",
            ]
        );
        assert_eq!(issues[0].args["found"], "GRACoL");
        assert_eq!(issues[4].args["font"], "Arial");
        assert_eq!(issues[5].args["color"], "DeviceRGB");
        assert_eq!(issues[1].args["standard"], "PDF/X-4");

        // Plain PDF keeps only the warning about the printing condition.
        assert_eq!(
            reasons(&pdfx_findings(PdfStandard::Pdf17, &sources, Some(&fogra))),
            ["W_MIXED_OUTPUT_INTENTS"]
        );
        // Without any output intent PDF/X is impossible.
        assert_eq!(
            reasons(&pdfx_findings(PdfStandard::PdfX4, &[], None)),
            ["W_PDFX_NOT_LABELED:output_intent"]
        );
    }

    #[test]
    fn only_a_pdfx_intent_makes_pdfx() {
        let mut pdfa = intent("SRC-CMYK", "CMYK");
        pdfa.subtype = "GTS_PDFA1".into();
        let mut a = analysis("1.6", vec![page(&[ColorFamily::DeviceCmyk], false)]);
        a.report.output_intents = vec![pdfa.clone()];
        let pages = BTreeSet::from([0]);
        let sources = [PdfxSource {
            id: SourceId(uuid::Uuid::from_u128(1)),
            analysis: &a,
            pages: &pages,
        }];
        // A PDF/A intent cannot be the output's PDF/X printing condition.
        assert_eq!(
            reasons(&pdfx_findings(PdfStandard::PdfX4, &sources, Some(&pdfa))),
            ["W_PDFX_NOT_LABELED:output_intent"]
        );
        // Next to a PDF/X intent it is neither a mismatch nor a mixed condition.
        let fogra = intent("FOGRA39", "CMYK");
        a.report.output_intents = vec![pdfa, fogra.clone()];
        let sources = [PdfxSource {
            id: SourceId(uuid::Uuid::from_u128(1)),
            analysis: &a,
            pages: &pages,
        }];
        assert!(reasons(&pdfx_findings(PdfStandard::PdfX4, &sources, Some(&fogra))).is_empty());
    }

    #[test]
    fn device_colour_needs_an_intent_of_its_kind() {
        let x4 = PdfStandard::PdfX4;
        assert!(color_fits(x4, ColorFamily::DeviceRgb, Some("RGB")));
        assert!(!color_fits(x4, ColorFamily::DeviceRgb, Some("CMYK")));
        assert!(!color_fits(x4, ColorFamily::DeviceCmyk, Some("RGB")));
        assert!(color_fits(x4, ColorFamily::IccRgb, Some("CMYK")));
        assert!(color_fits(x4, ColorFamily::DeviceGray, Some("CMYK")));
        assert!(!color_fits(PdfStandard::PdfX1a, ColorFamily::IccCmyk, None));
        assert!(!color_fits(
            PdfStandard::PdfX1a,
            ColorFamily::DeviceCmyk,
            Some("GRAY")
        ));
        assert!(color_fits(
            PdfStandard::PdfX1a,
            ColorFamily::DeviceGray,
            Some("GRAY")
        ));
        assert!(version_above("2.0", "1.6") && !version_above("1.6", "1.6"));
    }

    #[test]
    fn pdfx1a_needs_a_cmyk_or_grey_printing_condition() {
        let a = analysis("1.4", vec![page(&[ColorFamily::DeviceCmyk], false)]);
        let pages = BTreeSet::from([0]);
        let sources = [PdfxSource {
            id: SourceId(uuid::Uuid::from_u128(1)),
            analysis: &a,
            pages: &pages,
        }];
        let x1a = PdfStandard::PdfX1a;
        assert!(pdfx_findings(x1a, &sources, Some(&intent("FOGRA39", "CMYK"))).is_empty());
        let rgb = pdfx_findings(x1a, &sources, Some(&intent("sRGB", "RGB")));
        assert_eq!(
            reasons(&rgb),
            [
                "W_PDFX_NOT_LABELED:intent_color",
                "W_PDFX_NOT_LABELED:color"
            ]
        );
        assert_eq!(rgb[0].args["color"], "RGB");
        // A grey condition is allowed, but CMYK content does not fit it.
        assert_eq!(
            reasons(&pdfx_findings(x1a, &sources, Some(&intent("Grey", "GRAY")))),
            ["W_PDFX_NOT_LABELED:color"]
        );
        // PDF/X-4 allows RGB printing conditions.
        let gray = analysis("1.4", vec![page(&[ColorFamily::DeviceGray], false)]);
        let sources = [PdfxSource {
            id: SourceId(uuid::Uuid::from_u128(1)),
            analysis: &gray,
            pages: &pages,
        }];
        assert!(
            pdfx_findings(PdfStandard::PdfX4, &sources, Some(&intent("sRGB", "RGB"))).is_empty()
        );
    }
}
