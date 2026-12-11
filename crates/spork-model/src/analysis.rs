// SPDX-License-Identifier: GPL-3.0-or-later

//! Results of the source analysis (plan 6.2).
//!
//! The PDF worker reads the structure of a source (boxes, colours, fonts, layers, output
//! intents), the render worker adds the object level (content area, images). Together they make
//! a [`SourceAnalysis`]: [`SourceMeta`] for the engine, [`PreflightReport`] for the source
//! checks. The result depends only on the bytes of the file and is cached by its SHA-256.
//!
//! Everything here is plain data in a fixed order (ADR-0016). Results travel between processes
//! and into the cache as JSON.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::{self, Read};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use spork_geom::{PageBoxes, Rect};

use crate::common::SourceId;
use crate::issue::{Issue, IssueCode, IssueLoc};

/// Version of the analysis. Raise it whenever the analysis finds more or other things; cached
/// results of another version are redone.
pub const ANALYSIS_VERSION: u32 = 2;

/// SHA-256 (lowercase hex) and length of everything `reader` yields: the key of a source in the
/// job ([`SourceDoc::sha256`](crate::SourceDoc::sha256)) and in the analysis cache.
///
/// # Errors
/// If reading fails.
pub fn sha256_of(mut reader: impl Read) -> io::Result<(String, u64)> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 16];
    let mut size = 0u64;
    loop {
        let n = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        hasher.update(&buffer[..n]);
        size += n as u64;
    }
    let hex = hasher.finalize().iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    });
    Ok((hex, size))
}

/// Whether `text` looks like a SHA-256 in lowercase hex.
#[must_use]
pub fn is_sha256_hex(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Everything the analysis found out about one source file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceAnalysis {
    /// [`ANALYSIS_VERSION`] of the analysis that made this result.
    pub version: u32,
    /// SHA-256 of the analysed bytes, lowercase hex.
    pub sha256: String,
    /// Size of the file in bytes.
    pub size: u64,
    /// What the engine needs.
    pub meta: SourceMeta,
    /// What the source checks need.
    pub report: PreflightReport,
}

/// What the engine needs to know about a source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceMeta {
    /// PDF version of the file, e.g. `"1.7"`.
    pub pdf_version: String,
    /// One entry per page, in the order of the file.
    pub pages: Vec<PageMeta>,
    /// Spot colours of all pages, sorted by name, each name once.
    pub spot_colors: Vec<String>,
    /// CMYK alternates of the spot colours whose full tint the file gives in CMYK, sorted by
    /// name, each name once (the first definition); for colour bars (spec `engine-marken` 7.12).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spot_alternates: Vec<SpotAlternate>,
    /// Set if the source is a raster image wrapped into a one-page PDF (plan 6.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageSource>,
}

/// A raster image used as a source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImageSource {
    /// File format.
    pub format: ImageFormat,
    /// Width in pixels as shown, after the file's orientation tag is applied.
    pub width_px: u32,
    /// Height in pixels as shown.
    pub height_px: u32,
    /// Resolution that gives the page size, horizontal and vertical as shown, in pixels per inch.
    pub dpi: [f64; 2],
    /// False if the file names no usable resolution and the fallback was used.
    pub dpi_from_file: bool,
    /// Bits per colour component as embedded.
    pub bits: u8,
    /// Colour model of the pixels.
    pub color: ImageColor,
    /// The image has transparency (an alpha channel or a colour key).
    pub alpha: bool,
    /// An embedded ICC profile was carried over.
    pub icc: bool,
}

/// File format of an image source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ImageFormat {
    /// JPEG, embedded unchanged.
    Jpeg,
    /// PNG.
    Png,
    /// TIFF (first image).
    Tiff,
}

/// Colour model of an image source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ImageColor {
    /// One component.
    Gray,
    /// Three components.
    Rgb,
    /// Four components.
    Cmyk,
}

/// What the engine needs to know about one page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PageMeta {
    /// Page boxes with inherited values applied, in PDF user space.
    pub boxes: PageBoxes,
    /// Spot colours used on the page, sorted by name.
    pub spot_colors: Vec<String>,
    /// Object level from the render worker; `None` if it did not run.
    pub objects: Option<PageObjects>,
}

/// Object level of a page (render worker).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PageObjects {
    /// Rectangle around all page objects in PDF user space; `None` for a page without objects
    /// (a blank page).
    pub content: Option<Rect>,
    /// Images placed on the page, in drawing order.
    pub images: Vec<ImageUse>,
}

impl PageObjects {
    /// Whether the page has no objects at all.
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.content.is_none()
    }
}

/// An image placed on a page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImageUse {
    /// Where the image lies, in PDF user space.
    pub bounds: Rect,
    /// Width in pixels.
    pub width_px: u32,
    /// Height in pixels.
    pub height_px: u32,
    /// Effective resolution: the lower of both directions, in pixels per inch.
    pub ppi: f64,
}

/// Findings of the analysis for the source checks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreflightReport {
    /// Encryption, if the file is encrypted.
    pub encryption: Option<Encryption>,
    /// Value of `GTS_PDFXVersion` in the document information, e.g. `"PDF/X-4"`.
    pub pdfx_version: Option<String>,
    /// Output intents of the document catalog, in file order.
    pub output_intents: Vec<OutputIntentInfo>,
    /// Layers (optional content groups), in file order.
    pub layers: Vec<LayerInfo>,
    /// Fonts used on the pages, sorted by name.
    pub fonts: Vec<FontInfo>,
    /// One entry per page, in the order of the file.
    pub pages: Vec<PageReport>,
    /// What the PDF parser had to repair, as it reported it.
    pub repairs: Vec<String>,
}

/// How a file is encrypted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Encryption {
    /// Opening needed a user password (otherwise only an owner password restricts use).
    pub user_password: bool,
}

/// `/S` of a PDF/X output intent. Other kinds, e.g. `GTS_PDFA1` of PDF/A, do not make a file
/// PDF/X.
pub const PDFX_INTENT: &str = "GTS_PDFX";

/// An output intent of the document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutputIntentInfo {
    /// `/S`, e.g. `"GTS_PDFX"`.
    pub subtype: String,
    /// `/OutputConditionIdentifier`.
    pub condition_identifier: String,
    /// `/OutputCondition`.
    pub condition: String,
    /// `/RegistryName`.
    pub registry: String,
    /// `/Info`.
    pub info: String,
    /// The embedded ICC profile (`/DestOutputProfile`), if any.
    pub profile: Option<IccInfo>,
}

impl OutputIntentInfo {
    /// Whether this is a PDF/X output intent ([`PDFX_INTENT`]).
    #[must_use]
    pub fn is_pdfx(&self) -> bool {
        self.subtype == PDFX_INTENT
    }

    /// Whether two intents describe the same printing condition: same identifier and, if both
    /// embed a profile, the same profile bytes.
    #[must_use]
    pub fn same_condition(&self, other: &Self) -> bool {
        self.condition_identifier == other.condition_identifier
            && match (&self.profile, &other.profile) {
                (Some(a), Some(b)) => a.hash == b.hash,
                _ => true,
            }
    }
}

/// Header data of an embedded ICC profile.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IccInfo {
    /// Profile description (`desc` tag); empty if the profile has none that can be read.
    pub description: String,
    /// Data colour space of the header, e.g. `"CMYK"`.
    pub color_space: String,
    /// Number of components from the stream dictionary (`/N`).
    pub components: u32,
    /// BLAKE3 of the decoded profile bytes, lowercase hex.
    pub hash: String,
}

/// A layer (optional content group).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayerInfo {
    /// Name as shown to the user.
    pub name: String,
    /// Visible in the default configuration.
    pub visible: bool,
}

/// A font used on the pages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FontInfo {
    /// `/BaseFont` without a subset prefix (`ABCDEF+`); for Type 3 fonts `/Name` or empty.
    pub name: String,
    /// `/Subtype`, e.g. `"Type0"`, `"TrueType"`, `"Type1"`, `"Type3"`.
    pub kind: String,
    /// The font program is in the file (Type 3 fonts always count as embedded).
    pub embedded: bool,
    /// Only the used glyphs are embedded (name with subset prefix).
    pub subset: bool,
    /// Pages that use the font, from 0, ascending.
    pub pages: Vec<u32>,
}

/// Findings for one page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PageReport {
    /// Colour spaces in use.
    pub colors: ColorUse,
    /// The page has a transparency group (`/Group /S /Transparency`).
    pub group: bool,
    /// Something on the page uses transparency: soft masks, constant alpha below 1, blend
    /// modes other than normal, transparency groups of forms.
    pub transparency: bool,
    /// An object overprints (`/OP` or `/op` true).
    pub overprint: bool,
    /// Annotations of the page, in file order.
    pub annotations: Vec<AnnotationInfo>,
}

/// Colour spaces used on a page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ColorUse {
    /// Families in use, sorted.
    pub families: Vec<ColorFamily>,
    /// Spot colours from `Separation` and `DeviceN` spaces, sorted by name, each definition
    /// once.
    pub spots: Vec<SpotColor>,
}

impl ColorUse {
    /// Whether RGB content is used (device, calibrated or ICC based).
    #[must_use]
    pub fn has_rgb(&self) -> bool {
        self.families.iter().any(|f| f.is_rgb())
    }
}

/// Kind of colour space, as far as the checks need it.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ColorFamily {
    /// `DeviceGray`.
    DeviceGray,
    /// `DeviceRGB`.
    DeviceRgb,
    /// `DeviceCMYK`.
    DeviceCmyk,
    /// `CalGray`.
    CalGray,
    /// `CalRGB`.
    CalRgb,
    /// `Lab`.
    Lab,
    /// `ICCBased` with one component.
    IccGray,
    /// `ICCBased` with three components.
    IccRgb,
    /// `ICCBased` with four components.
    IccCmyk,
    /// `Separation` (spot colour, `All` or `None`).
    Separation,
    /// `DeviceN`.
    DeviceN,
    /// Anything else, or a space that could not be read.
    Other,
}

impl ColorFamily {
    /// Whether this is an RGB space.
    #[must_use]
    pub fn is_rgb(self) -> bool {
        matches!(self, Self::DeviceRgb | Self::CalRgb | Self::IccRgb)
    }
}

/// The CMYK alternate of a spot colour's full tint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpotAlternate {
    /// Colorant name.
    pub name: String,
    /// Cyan, magenta, yellow and black, each 0 to 1.
    pub cmyk: [f64; 4],
}

/// A spot colour as defined in the file.
#[derive(Clone, Debug, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpotColor {
    /// Colorant name.
    pub name: String,
    /// Family of the alternate space.
    pub alternate: ColorFamily,
    /// Alternate colour of the full tint, if the tint transform gives it directly (an
    /// exponential function); four decimals.
    pub full_tint: Option<Vec<f64>>,
}

impl SpotColor {
    /// Whether two definitions of the same name print differently: other alternate space, or
    /// alternate values of the full tint more than 0.01 apart.
    #[must_use]
    pub fn conflicts_with(&self, other: &Self) -> bool {
        if self.name != other.name {
            return false;
        }
        if self.alternate != other.alternate {
            return true;
        }
        match (&self.full_tint, &other.full_tint) {
            (Some(a), Some(b)) => {
                a.len() != b.len() || a.iter().zip(b).any(|(x, y)| (x - y).abs() > 0.01)
            }
            _ => false,
        }
    }
}

/// An annotation of a page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnnotationInfo {
    /// `/Subtype`, e.g. `"Link"`, `"Widget"`, `"Stamp"`.
    pub kind: String,
    /// Print flag set and hidden flag not set.
    pub printable: bool,
}

/// Limits of the source checks.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckOptions {
    /// Images below this effective resolution are reported (`W_LOW_RES_IMAGE`).
    pub min_ppi: f64,
    /// Report RGB content (`W_RGB_CONTENT`).
    pub report_rgb: bool,
    /// The output is PDF/X-1a: report transparency (`W_TRANSPARENCY_FOR_PDFX1A`).
    pub pdfx1a: bool,
}

impl Default for CheckOptions {
    fn default() -> Self {
        Self {
            min_ppi: 250.0,
            report_rgb: true,
            pdfx1a: false,
        }
    }
}

impl SourceAnalysis {
    /// Adds the object level of the render worker, one entry per page. Extra entries are
    /// ignored; pages without an entry keep what they had.
    pub fn set_objects(&mut self, objects: Vec<PageObjects>) {
        for (page, objects) in self.meta.pages.iter_mut().zip(objects) {
            page.objects = Some(objects);
        }
    }

    /// False for an image without its own resolution that was sized with a fallback other than
    /// `fallback_dpi`: the page size would differ, so a cached analysis must be redone.
    #[must_use]
    pub fn fits_fallback_dpi(&self, fallback_dpi: f64) -> bool {
        self.meta.image.as_ref().is_none_or(|image| {
            image.dpi_from_file || image.dpi.iter().all(|d| (d - fallback_dpi).abs() < 1e-9)
        })
    }

    /// Findings of the source checks (plan 6.2, catalogue H03) for the source `id`.
    ///
    /// Each kind of finding is reported once per source, with the affected pages (from 1) in
    /// the argument `pages`.
    #[must_use]
    pub fn issues(&self, id: SourceId, options: &CheckOptions) -> Vec<Issue> {
        let at = || IssueLoc::Source { id };
        let report = &self.report;
        let mut out = Vec::new();

        if report.encryption.is_some() {
            out.push(Issue::new(IssueCode::SourceProtected, at()));
        }
        if !report.repairs.is_empty() {
            out.push(
                Issue::new(IssueCode::SourceRepaired, at()).arg("count", report.repairs.len()),
            );
        }
        if let Some(image) = self.meta.image.as_ref().filter(|i| !i.dpi_from_file) {
            out.push(Issue::new(IssueCode::ImageDpiAssumed, at()).arg("dpi", image.dpi[0]));
        }

        let mut low = Vec::new();
        let mut lowest = f64::INFINITY;
        for (index, page) in self.meta.pages.iter().enumerate() {
            let Some(objects) = &page.objects else {
                continue;
            };
            let page_min = objects
                .images
                .iter()
                .map(|image| image.ppi)
                .fold(f64::INFINITY, f64::min);
            if page_min < options.min_ppi {
                low.push(index);
                lowest = lowest.min(page_min);
            }
        }
        if !low.is_empty() {
            out.push(
                Issue::new(IssueCode::LowResImage, at())
                    .arg("pages", page_list(&low))
                    .arg("ppi", lowest.floor())
                    .arg("min", options.min_ppi),
            );
        }

        if options.report_rgb {
            let rgb = pages_where(&report.pages, |p| p.colors.has_rgb());
            if !rgb.is_empty() {
                out.push(Issue::new(IssueCode::RgbContent, at()).arg("pages", page_list(&rgb)));
            }
        }

        for font in report.fonts.iter().filter(|f| !f.embedded) {
            let pages: Vec<usize> = font.pages.iter().map(|&p| p as usize).collect();
            out.push(
                Issue::new(IssueCode::FontNotEmbedded, at())
                    .arg("font", &font.name)
                    .arg("pages", page_list(&pages)),
            );
        }

        let mut conflicts = BTreeSet::new();
        let spots: Vec<&SpotColor> = report.pages.iter().flat_map(|p| &p.colors.spots).collect();
        for (i, a) in spots.iter().enumerate() {
            if spots[i + 1..].iter().any(|b| a.conflicts_with(b)) {
                conflicts.insert(a.name.as_str());
            }
        }
        for name in conflicts {
            out.push(Issue::new(IssueCode::SpotNameConflict, at()).arg("color", name));
        }

        if options.pdfx1a {
            let transparent = pages_where(&report.pages, |p| p.transparency || p.group);
            if !transparent.is_empty() {
                out.push(
                    Issue::new(IssueCode::TransparencyForPdfx1a, at())
                        .arg("pages", page_list(&transparent)),
                );
            }
        }
        out
    }
}

/// Indexes of the pages that meet `test`.
fn pages_where(pages: &[PageReport], test: impl Fn(&PageReport) -> bool) -> Vec<usize> {
    pages
        .iter()
        .enumerate()
        .filter(|(_, p)| test(p))
        .map(|(i, _)| i)
        .collect()
}

/// Page indexes (from 0, ascending) as page numbers from 1 with ranges: `"1-3, 7"`.
#[must_use]
pub fn page_list(indexes: &[usize]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < indexes.len() {
        let start = indexes[i];
        let mut end = start;
        while i + 1 < indexes.len() && indexes[i + 1] == end + 1 {
            i += 1;
            end += 1;
        }
        if !out.is_empty() {
            out.push_str(", ");
        }
        if end == start {
            let _ = write!(out, "{}", start + 1);
        } else {
            let _ = write!(out, "{}-{}", start + 1, end + 1);
        }
        i += 1;
    }
    out
}

/// Merges the spot colours of all pages into the sorted list of names.
#[must_use]
pub fn spot_names(pages: &[PageReport]) -> Vec<String> {
    let names: BTreeSet<&str> = pages
        .iter()
        .flat_map(|p| p.colors.spots.iter().map(|s| s.name.as_str()))
        .collect();
    names.into_iter().map(str::to_owned).collect()
}

/// CMYK alternates of the spot colours on `pages` whose full tint is given in CMYK, sorted by
/// name; the first definition of a name counts.
#[must_use]
pub fn spot_alternates(pages: &[PageReport]) -> Vec<SpotAlternate> {
    let mut found: BTreeMap<&str, [f64; 4]> = BTreeMap::new();
    for spot in pages.iter().flat_map(|p| &p.colors.spots) {
        let cmyk = matches!(
            spot.alternate,
            ColorFamily::DeviceCmyk | ColorFamily::IccCmyk
        );
        if let (true, Some(&[c, m, y, k])) = (cmyk, spot.full_tint.as_deref()) {
            found.entry(spot.name.as_str()).or_insert([c, m, y, k]);
        }
    }
    found
        .into_iter()
        .map(|(name, cmyk)| SpotAlternate {
            name: name.to_owned(),
            cmyk,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn analysis(pages: Vec<PageReport>, objects: Vec<Option<PageObjects>>) -> SourceAnalysis {
        let boxes = PageBoxes::media_only(Rect::new(0.0, 0.0, 100.0, 100.0));
        SourceAnalysis {
            version: ANALYSIS_VERSION,
            sha256: "0".repeat(64),
            size: 1,
            meta: SourceMeta {
                pdf_version: "1.7".into(),
                spot_alternates: Vec::new(),
                pages: objects
                    .into_iter()
                    .map(|objects| PageMeta {
                        boxes,
                        spot_colors: Vec::new(),
                        objects,
                    })
                    .collect(),
                spot_colors: Vec::new(),
                image: None,
            },
            report: PreflightReport {
                pages,
                ..PreflightReport::default()
            },
        }
    }

    fn image(ppi: f64) -> ImageUse {
        ImageUse {
            bounds: Rect::new(0.0, 0.0, 10.0, 10.0),
            width_px: 10,
            height_px: 10,
            ppi,
        }
    }

    fn spot(name: &str, alternate: ColorFamily, full_tint: Option<Vec<f64>>) -> SpotColor {
        SpotColor {
            name: name.into(),
            alternate,
            full_tint,
        }
    }

    #[test]
    fn sha256_of_known_input() {
        let (hex, size) = sha256_of(&b"abc"[..]).unwrap();
        assert_eq!(
            hex,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(size, 3);
        assert!(is_sha256_hex(&hex));
        assert!(!is_sha256_hex("../etc/passwd"));
        assert!(!is_sha256_hex(&hex.to_uppercase()));
    }

    #[test]
    fn page_lists_join_runs() {
        assert_eq!(page_list(&[]), "");
        assert_eq!(page_list(&[0]), "1");
        assert_eq!(page_list(&[0, 1, 2, 6, 8, 9]), "1-3, 7, 9-10");
    }

    #[test]
    fn low_resolution_is_reported_once_with_the_lowest_value() {
        let objects = |ppi: &[f64]| {
            Some(PageObjects {
                content: Some(Rect::new(0.0, 0.0, 10.0, 10.0)),
                images: ppi.iter().map(|&p| image(p)).collect(),
            })
        };
        let a = analysis(
            vec![PageReport::default(); 4],
            vec![
                objects(&[300.0]),
                objects(&[150.4, 600.0]),
                None,
                objects(&[99.9]),
            ],
        );
        let issues = a.issues(SourceId(uuid::Uuid::from_u128(1)), &CheckOptions::default());
        assert_eq!(issues.len(), 1);
        let issue = &issues[0];
        assert_eq!(issue.code, IssueCode::LowResImage);
        assert_eq!(issue.args["pages"], "2, 4");
        assert_eq!(issue.args["ppi"], "99");
        assert_eq!(issue.args["min"], "250");
    }

    #[test]
    fn rgb_fonts_and_transparency_follow_the_options() {
        let rgb = PageReport {
            colors: ColorUse {
                families: vec![ColorFamily::DeviceCmyk, ColorFamily::IccRgb],
                spots: Vec::new(),
            },
            group: true,
            ..PageReport::default()
        };
        let mut a = analysis(vec![PageReport::default(), rgb], vec![None, None]);
        a.report.fonts = vec![FontInfo {
            name: "Helvetica".into(),
            kind: "Type1".into(),
            embedded: false,
            subset: false,
            pages: vec![0, 1],
        }];
        let codes = |options: &CheckOptions| -> Vec<IssueCode> {
            a.issues(SourceId(uuid::Uuid::from_u128(1)), options)
                .iter()
                .map(|i| i.code)
                .collect()
        };
        assert_eq!(
            codes(&CheckOptions::default()),
            [IssueCode::RgbContent, IssueCode::FontNotEmbedded]
        );
        let x1a = CheckOptions {
            report_rgb: false,
            pdfx1a: true,
            ..CheckOptions::default()
        };
        assert_eq!(
            codes(&x1a),
            [IssueCode::FontNotEmbedded, IssueCode::TransparencyForPdfx1a]
        );
        let issues = a.issues(SourceId(uuid::Uuid::from_u128(1)), &x1a);
        assert_eq!(issues[0].args["pages"], "1-2");
        assert_eq!(issues[1].args["pages"], "2");
    }

    #[test]
    fn spot_conflicts_need_the_same_name_and_another_definition() {
        let cmyk = |values: [f64; 4]| Some(values.to_vec());
        let a = spot("Gold", ColorFamily::DeviceCmyk, cmyk([0.0, 0.2, 0.6, 0.1]));
        assert!(!a.conflicts_with(&spot(
            "Gold",
            ColorFamily::DeviceCmyk,
            cmyk([0.0, 0.205, 0.6, 0.1])
        )));
        assert!(a.conflicts_with(&spot(
            "Gold",
            ColorFamily::DeviceCmyk,
            cmyk([0.0, 0.3, 0.6, 0.1])
        )));
        assert!(a.conflicts_with(&spot("Gold", ColorFamily::Lab, None)));
        assert!(!a.conflicts_with(&spot("Gold", ColorFamily::DeviceCmyk, None)));
        assert!(!a.conflicts_with(&spot("Silber", ColorFamily::Lab, None)));

        let page = |spots: Vec<SpotColor>| PageReport {
            colors: ColorUse {
                families: vec![ColorFamily::Separation],
                spots,
            },
            ..PageReport::default()
        };
        let other = spot("Gold", ColorFamily::DeviceCmyk, cmyk([0.0, 0.3, 0.6, 0.1]));
        let analysis = analysis(
            vec![page(vec![a.clone()]), page(vec![other, a])],
            vec![None, None],
        );
        let issues = analysis.issues(SourceId(uuid::Uuid::from_u128(1)), &CheckOptions::default());
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].code, IssueCode::SpotNameConflict);
        assert_eq!(issues[0].args["color"], "Gold");
        assert_eq!(spot_names(&analysis.report.pages), ["Gold"]);
        // The first CMYK definition of a name counts; Lab alternates give none.
        let silver = spot("Silber", ColorFamily::Lab, None);
        let pages = [page(vec![silver]), analysis.report.pages[1].clone()];
        assert_eq!(
            spot_alternates(&pages),
            [SpotAlternate {
                name: "Gold".into(),
                cmyk: [0.0, 0.3, 0.6, 0.1]
            }]
        );
    }

    #[test]
    fn protected_and_repaired_sources_get_a_note() {
        let mut a = analysis(Vec::new(), Vec::new());
        a.report.encryption = Some(Encryption {
            user_password: false,
        });
        a.report.repairs = vec!["xref table rebuilt".into()];
        let issues = a.issues(SourceId(uuid::Uuid::from_u128(1)), &CheckOptions::default());
        let codes: Vec<IssueCode> = issues.iter().map(|i| i.code).collect();
        assert_eq!(
            codes,
            [IssueCode::SourceProtected, IssueCode::SourceRepaired]
        );
        assert_eq!(issues[1].args["count"], "1");
    }

    #[test]
    fn analyses_round_trip_through_json() {
        let mut a = analysis(vec![PageReport::default()], vec![None]);
        a.report.output_intents = vec![OutputIntentInfo {
            subtype: "GTS_PDFX".into(),
            condition_identifier: "FOGRA39".into(),
            condition: String::new(),
            registry: "http://www.color.org".into(),
            info: String::new(),
            profile: None,
        }];
        let json = serde_json::to_string(&a).unwrap();
        let back: SourceAnalysis = serde_json::from_str(&json).unwrap();
        assert_eq!(back, a);
    }

    #[test]
    fn images_without_resolution_say_so_and_tie_the_cache_to_the_fallback() {
        let mut a = analysis(vec![PageReport::default()], vec![None]);
        assert!(a.fits_fallback_dpi(300.0));
        let mut image = ImageSource {
            format: ImageFormat::Png,
            width_px: 600,
            height_px: 300,
            dpi: [300.0, 300.0],
            dpi_from_file: false,
            bits: 8,
            color: ImageColor::Rgb,
            alpha: false,
            icc: false,
        };
        a.meta.image = Some(image.clone());
        let codes = |a: &SourceAnalysis| -> Vec<IssueCode> {
            a.issues(SourceId(uuid::Uuid::from_u128(1)), &CheckOptions::default())
                .iter()
                .map(|i| i.code)
                .collect()
        };
        assert_eq!(codes(&a), [IssueCode::ImageDpiAssumed]);
        assert!(a.fits_fallback_dpi(300.0));
        assert!(!a.fits_fallback_dpi(150.0));
        let json = serde_json::to_string(&a).unwrap();
        assert_eq!(serde_json::from_str::<SourceAnalysis>(&json).unwrap(), a);

        image.dpi_from_file = true;
        a.meta.image = Some(image);
        assert!(codes(&a).is_empty());
        assert!(a.fits_fallback_dpi(150.0));
    }
}
