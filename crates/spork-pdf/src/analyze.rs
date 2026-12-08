// SPDX-License-Identifier: GPL-3.0-or-later

//! Structural analysis of a source (plan 6.2) with qpdf.
//!
//! [`analyze`] fills everything of a [`SourceAnalysis`] of a PDF except the object level
//! (content area, images); that comes from the render worker and is added with
//! [`SourceAnalysis::set_objects`].
//!
//! JPEG, PNG and TIFF files (plan 6.1) are wrapped into a one-page PDF first
//! ([`crate::image::wrap_image`]) and analysed like any PDF. Their object level is known without
//! rendering and is filled in here; [`SourceMeta::image`] marks them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use spork_geom::{PageBoxes, Quadrant, Rect};
use spork_model::analysis::{
    ANALYSIS_VERSION, AnnotationInfo, ColorFamily, ColorUse, Encryption, FontInfo, IccInfo,
    ImageSource, ImageUse, LayerInfo, OutputIntentInfo, PageMeta, PageObjects, PageReport,
    PreflightReport, SourceAnalysis, SourceMeta, SpotColor, sha256_of, spot_alternates, spot_names,
};
use spork_qpdf::{Analyzer, IntentScan, PageInfo, PageScan, ScanSpot};

use crate::image::{self, ImageError, ImageOptions, WrappedImage};

/// Errors of the analysis.
#[derive(Debug, thiserror::Error)]
pub enum AnalyzeError {
    /// The file could not be read.
    #[error("cannot read {path}: {source}")]
    Io {
        /// The source file.
        path: String,
        /// Cause reported by the system.
        #[source]
        source: io::Error,
    },
    /// qpdf could not open or read the file.
    #[error(transparent)]
    Pdf(#[from] spork_qpdf::Error),
    /// The file is an image that cannot be wrapped.
    #[error(transparent)]
    Image(#[from] ImageError),
    /// The caller cancelled the analysis.
    #[error("analysis cancelled")]
    Cancelled,
}

/// Progress of an analysis: pages done and pages in all. Returning `false` cancels.
pub type Progress<'a> = &'a mut dyn FnMut(usize, usize) -> bool;

/// Analyses a PDF, or an image with the default [`ImageOptions`].
///
/// # Errors
/// See [`analyze_with`].
pub fn analyze(
    path: &Path,
    password: Option<&str>,
    progress: Progress<'_>,
) -> Result<SourceAnalysis, AnalyzeError> {
    analyze_with(path, password, &ImageOptions::default(), progress)
}

/// Analyses a PDF, or a JPEG, PNG or TIFF image wrapped into a one-page PDF with `image`.
///
/// The password is used only if a PDF cannot be opened without one; images ignore it. The hash
/// and size are those of the file itself.
///
/// # Errors
/// If the file cannot be read, needs a password that is missing or wrong
/// ([`spork_qpdf::Error::Password`]), is damaged beyond repair, is an image that cannot be
/// wrapped, or the analysis is cancelled.
pub fn analyze_with(
    path: &Path,
    password: Option<&str>,
    image: &ImageOptions,
    progress: Progress<'_>,
) -> Result<SourceAnalysis, AnalyzeError> {
    let io_error = |source| AnalyzeError::Io {
        path: path.display().to_string(),
        source,
    };
    if is_image(path).map_err(io_error)? {
        let bytes = std::fs::read(path).map_err(io_error)?;
        return analyze_image(&bytes, image, progress);
    }
    let (sha256, size) = hash_file(path).map_err(io_error)?;
    let pdf = Analyzer::open(path, password)?;
    analyze_document(pdf, sha256, size, progress)
}

/// Whether the file starts like a JPEG, PNG or TIFF file.
fn is_image(path: &Path) -> io::Result<bool> {
    let mut head = Vec::with_capacity(8);
    File::open(path)?.take(8).read_to_end(&mut head)?;
    Ok(image::detect(&head).is_some())
}

/// Wraps an image and analyses the wrapper. The object level is the image itself: it covers the
/// whole page, and its resolution is the one that gives the page size.
fn analyze_image(
    bytes: &[u8],
    options: &ImageOptions,
    progress: Progress<'_>,
) -> Result<SourceAnalysis, AnalyzeError> {
    let (sha256, size) = sha256_of(bytes).map_err(|source| AnalyzeError::Io {
        path: String::new(),
        source,
    })?;
    let wrapped = image::wrap_image(bytes, options)?;
    // The description appears in qpdf's messages; it must not be a path (plan 4.9).
    let pdf = Analyzer::open_memory(&wrapped.pdf, "image")?;
    let mut analysis = analyze_document(pdf, sha256, size, progress)?;
    let source = image_source(&wrapped);
    let page = analysis.meta.pages.first().map(|p| p.boxes.media);
    if let Some(page) = page {
        analysis.set_objects(vec![PageObjects {
            content: Some(page),
            images: vec![ImageUse {
                bounds: page,
                width_px: source.width_px,
                height_px: source.height_px,
                ppi: source.dpi[0].min(source.dpi[1]),
            }],
        }]);
    }
    analysis.meta.image = Some(source);
    Ok(analysis)
}

/// The image as shown on the page: orientations 5 to 8 swap width and height.
fn image_source(w: &WrappedImage) -> ImageSource {
    use spork_model::analysis::{ImageColor as Color, ImageFormat as Format};
    let (width_px, height_px, dpi) = if w.orientation >= 5 {
        (w.height_px, w.width_px, [w.dpi.1, w.dpi.0])
    } else {
        (w.width_px, w.height_px, [w.dpi.0, w.dpi.1])
    };
    ImageSource {
        format: match w.format {
            image::ImageFormat::Jpeg => Format::Jpeg,
            image::ImageFormat::Png => Format::Png,
            image::ImageFormat::Tiff => Format::Tiff,
        },
        width_px,
        height_px,
        dpi,
        dpi_from_file: w.dpi_from_file,
        bits: w.bits,
        color: match w.color {
            image::ImageColor::Gray => Color::Gray,
            image::ImageColor::Rgb => Color::Rgb,
            image::ImageColor::Cmyk => Color::Cmyk,
        },
        alpha: w.has_alpha,
        icc: w.has_icc,
    }
}

fn analyze_document(
    mut pdf: Analyzer,
    sha256: String,
    size: u64,
    progress: Progress<'_>,
) -> Result<SourceAnalysis, AnalyzeError> {
    let doc = pdf.scan_document()?;
    let count = pdf.page_count()?;

    let mut repairs = Vec::new();
    let mut pages = Vec::with_capacity(count);
    let mut reports = Vec::with_capacity(count);
    let mut fonts = FontTable::default();
    for index in 0..count {
        if !progress(index, count) {
            return Err(AnalyzeError::Cancelled);
        }
        let info = pdf.page_info(index)?;
        let (boxes, rotate_note) = page_boxes(&info);
        if let Some(degrees) = rotate_note {
            repairs.push(format!(
                "page {}: /Rotate {degrees} is not a multiple of 90; 0 used",
                index + 1
            ));
        }
        let scan = pdf.scan_page(index)?;
        fonts.add(&scan, index);
        let report = page_report(&scan);
        pages.push(PageMeta {
            boxes,
            spot_colors: spot_names(std::slice::from_ref(&report)),
            objects: None,
        });
        reports.push(report);
    }
    progress(count, count);

    let mut all_repairs = pdf.take_repairs();
    all_repairs.extend(repairs);

    let report = PreflightReport {
        encryption: doc.encrypted.then(|| Encryption {
            user_password: pdf.needed_password(),
        }),
        pdfx_version: (!doc.pdfx_version.is_empty()).then(|| doc.pdfx_version.clone()),
        output_intents: doc.intents.iter().map(intent_info).collect(),
        layers: doc
            .layers
            .iter()
            .map(|l| LayerInfo {
                name: l.name.clone(),
                visible: l.visible,
            })
            .collect(),
        fonts: fonts.into_list(),
        pages: reports,
        repairs: all_repairs,
    };
    Ok(SourceAnalysis {
        version: ANALYSIS_VERSION,
        sha256,
        size,
        meta: SourceMeta {
            pdf_version: doc.version.clone(),
            spot_colors: spot_names(&report.pages),
            spot_alternates: spot_alternates(&report.pages),
            pages,
            image: None,
        },
        report,
    })
}

/// SHA-256 (lowercase hex) and size of a file.
///
/// # Errors
/// If the file cannot be read.
pub fn hash_file(path: &Path) -> io::Result<(String, u64)> {
    sha256_of(File::open(path)?)
}

fn rect(r: spork_qpdf::Rect) -> Rect {
    Rect::new(r.llx, r.lly, r.urx, r.ury)
}

/// Page boxes in the model's form, and the `/Rotate` value if it had to be ignored.
fn page_boxes(info: &PageInfo) -> (PageBoxes, Option<i32>) {
    let (rotate, note) = match Quadrant::from_degrees(i64::from(info.rotate)) {
        Some(q) => (q, None),
        None => (Quadrant::R0, Some(info.rotate)),
    };
    let boxes = PageBoxes {
        media: rect(info.media),
        crop: info.has_crop.then(|| rect(info.crop)),
        bleed: info.has_bleed.then(|| rect(info.bleed)),
        trim: info.has_trim.then(|| rect(info.trim)),
        art: info.has_art.then(|| rect(info.art)),
        rotate,
        user_unit: info.user_unit,
    };
    (boxes, note)
}

fn family(token: &str) -> ColorFamily {
    match token {
        "DeviceGray" => ColorFamily::DeviceGray,
        "DeviceRGB" => ColorFamily::DeviceRgb,
        "DeviceCMYK" => ColorFamily::DeviceCmyk,
        "CalGray" => ColorFamily::CalGray,
        "CalRGB" => ColorFamily::CalRgb,
        "Lab" => ColorFamily::Lab,
        "ICC1" => ColorFamily::IccGray,
        "ICC3" => ColorFamily::IccRgb,
        "ICC4" => ColorFamily::IccCmyk,
        "Separation" => ColorFamily::Separation,
        "DeviceN" => ColorFamily::DeviceN,
        _ => ColorFamily::Other,
    }
}

fn round4(v: f64) -> f64 {
    let r = (v * 10_000.0).round() / 10_000.0;
    if r == 0.0 { 0.0 } else { r }
}

fn spot(s: &ScanSpot) -> SpotColor {
    SpotColor {
        name: s.name.clone(),
        alternate: family(&s.alternate),
        full_tint: s
            .has_full_tint
            .then(|| s.full_tint.iter().map(|&v| round4(v)).collect()),
    }
}

fn page_report(scan: &PageScan) -> PageReport {
    let families: BTreeSet<ColorFamily> = scan.families.iter().map(|f| family(f)).collect();
    let mut spots: Vec<SpotColor> = scan.spots.iter().map(spot).collect();
    spots.sort_by(|a, b| a.partial_cmp(b).unwrap_or_else(|| a.name.cmp(&b.name)));
    spots.dedup();
    PageReport {
        colors: ColorUse {
            families: families.into_iter().collect(),
            spots,
        },
        group: scan.group,
        transparency: scan.transparency,
        overprint: scan.overprint,
        annotations: scan
            .annotations
            .iter()
            .map(|a| AnnotationInfo {
                kind: a.kind.clone(),
                printable: a.flags & 4 != 0 && a.flags & 2 == 0,
            })
            .collect(),
    }
}

/// Fonts of all pages, merged by what the report shows about them.
#[derive(Default)]
struct FontTable {
    /// (name, kind, embedded, subset) → pages.
    fonts: BTreeMap<(String, String, bool, bool), BTreeSet<u32>>,
}

impl FontTable {
    fn add(&mut self, scan: &PageScan, page: usize) {
        let page = u32::try_from(page).unwrap_or(u32::MAX);
        for font in &scan.fonts {
            let (name, subset) = strip_subset(&font.name);
            self.fonts
                .entry((name.to_owned(), font.kind.clone(), font.embedded, subset))
                .or_default()
                .insert(page);
        }
    }

    fn into_list(self) -> Vec<FontInfo> {
        self.fonts
            .into_iter()
            .map(|((name, kind, embedded, subset), pages)| FontInfo {
                name,
                kind,
                embedded,
                subset,
                pages: pages.into_iter().collect(),
            })
            .collect()
    }
}

/// A font name without a subset prefix (`ABCDEF+`), and whether it had one.
fn strip_subset(name: &str) -> (&str, bool) {
    match name.split_once('+') {
        Some((tag, rest)) if tag.len() == 6 && tag.bytes().all(|b| b.is_ascii_uppercase()) => {
            (rest, true)
        }
        _ => (name, false),
    }
}

fn intent_info(scan: &IntentScan) -> OutputIntentInfo {
    OutputIntentInfo {
        subtype: scan.subtype.clone(),
        condition_identifier: scan.condition_identifier.clone(),
        condition: scan.condition.clone(),
        registry: scan.registry.clone(),
        info: scan.info.clone(),
        profile: scan.has_profile.then(|| IccInfo {
            description: icc_description(&scan.profile),
            color_space: icc_color_space(&scan.profile),
            components: u32::try_from(scan.components).unwrap_or(0),
            hash: blake3::hash(&scan.profile).to_hex().to_string(),
        }),
    }
}

fn be32(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(bytes.try_into().ok()?))
}

fn index(v: u32) -> usize {
    usize::try_from(v).unwrap_or(usize::MAX)
}

/// Data colour space of an ICC profile header, e.g. `"CMYK"`; empty if there is none.
fn icc_color_space(data: &[u8]) -> String {
    data.get(16..20)
        .filter(|b| b.iter().all(|&c| c.is_ascii_graphic() || c == b' '))
        .map(|b| String::from_utf8_lossy(b).trim().to_owned())
        .unwrap_or_default()
}

/// The `desc` tag of an ICC profile (v2 `desc` or v4 `mluc` type); empty if unreadable.
fn icc_description(data: &[u8]) -> String {
    let Some(count) = be32(data, 128) else {
        return String::new();
    };
    for i in 0..index(count).min(1000) {
        let entry = 132 + 12 * i;
        if data.get(entry..entry + 4) != Some(b"desc".as_slice()) {
            continue;
        }
        let (Some(offset), Some(size)) = (be32(data, entry + 4), be32(data, entry + 8)) else {
            return String::new();
        };
        let start = index(offset);
        let Some(tag) = start
            .checked_add(index(size))
            .and_then(|end| data.get(start..end))
        else {
            return String::new();
        };
        return description_tag(tag).unwrap_or_default();
    }
    String::new()
}

fn description_tag(tag: &[u8]) -> Option<String> {
    match tag.get(0..4)? {
        b"desc" => {
            let len = index(be32(tag, 8)?);
            let ascii = tag.get(12..12usize.checked_add(len)?)?;
            let text: String = ascii
                .iter()
                .take_while(|&&b| b != 0)
                .map(|&b| char::from(b))
                .collect();
            Some(text.trim().to_owned())
        }
        b"mluc" => {
            let records = index(be32(tag, 8)?);
            let record_size = index(be32(tag, 12)?);
            if records == 0 || record_size < 12 {
                return None;
            }
            // English if present, else the first record.
            let record = (0..records.min(100))
                .map(|r| 16 + r * record_size)
                .find(|&at| tag.get(at..at + 2) == Some(b"en".as_slice()))
                .unwrap_or(16);
            let len = index(be32(tag, record + 4)?);
            let offset = index(be32(tag, record + 8)?);
            let utf16: Vec<u16> = tag
                .get(offset..offset.checked_add(len)?)?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&c| u16::from_be_bytes(c))
                .collect();
            Some(
                String::from_utf16_lossy(&utf16)
                    .trim_end_matches('\0')
                    .trim()
                    .to_owned(),
            )
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subset_prefixes_are_six_capitals_and_a_plus() {
        assert_eq!(
            strip_subset("ABCDEF+Minion-Regular"),
            ("Minion-Regular", true)
        );
        assert_eq!(strip_subset("Minion-Regular"), ("Minion-Regular", false));
        assert_eq!(strip_subset("ABCDEf+Minion"), ("ABCDEf+Minion", false));
        assert_eq!(strip_subset("ABC+Minion"), ("ABC+Minion", false));
    }

    fn icc(tag: &[u8], space: &[u8; 4]) -> Vec<u8> {
        let mut data = vec![0u8; 128];
        data[16..20].copy_from_slice(space);
        data.extend_from_slice(&1u32.to_be_bytes());
        data.extend_from_slice(b"desc");
        data.extend_from_slice(&(144u32).to_be_bytes());
        data.extend_from_slice(&u32::try_from(tag.len()).unwrap().to_be_bytes());
        data.extend_from_slice(tag);
        data
    }

    #[test]
    fn icc_descriptions_of_version_2_and_4() {
        let mut v2 = b"desc\0\0\0\0".to_vec();
        v2.extend_from_slice(&15u32.to_be_bytes());
        v2.extend_from_slice(b"Coated FOGRA39\0");
        let profile = icc(&v2, b"CMYK");
        assert_eq!(icc_description(&profile), "Coated FOGRA39");
        assert_eq!(icc_color_space(&profile), "CMYK");

        let text: Vec<u8> = "PSO Coated v3"
            .encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect();
        let mut v4 = b"mluc\0\0\0\0".to_vec();
        v4.extend_from_slice(&1u32.to_be_bytes());
        v4.extend_from_slice(&12u32.to_be_bytes());
        v4.extend_from_slice(b"deDE");
        v4.extend_from_slice(&u32::try_from(text.len()).unwrap().to_be_bytes());
        v4.extend_from_slice(&28u32.to_be_bytes());
        v4.extend_from_slice(&text);
        assert_eq!(icc_description(&icc(&v4, b"CMYK")), "PSO Coated v3");
    }

    #[test]
    fn broken_profiles_give_empty_text() {
        assert_eq!(icc_description(&[]), "");
        assert_eq!(icc_color_space(&[]), "");
        let mut profile = icc(b"desc", b"RGB ");
        profile.truncate(150);
        assert_eq!(icc_description(&profile), "");
        assert_eq!(icc_color_space(&profile), "RGB");
        let mut lying = icc(b"desc\0\0\0\0\xff\xff\xff\xff", b"GRAY");
        lying[140..144].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(icc_description(&lying), "");
    }
}
