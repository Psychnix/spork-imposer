// SPDX-License-Identifier: GPL-3.0-or-later

//! Raster images wrapped as one-page PDFs (plan 6.1).

use std::fs;
use std::io::Cursor;
use std::path::PathBuf;

use spork_pdf::image::{
    ImageColor, ImageError, ImageFormat, ImageOptions, WrappedImage, detect, wrap_image,
};

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("image");
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Wraps twice (must be byte-identical), checks the PDF with qpdf and returns the result plus the
/// MediaBox size in points as qpdf reads it.
fn wrap_checked(name: &str, bytes: &[u8]) -> (WrappedImage, (f64, f64)) {
    let options = ImageOptions::default();
    let wrapped = wrap_image(bytes, &options).expect("wrap");
    let again = wrap_image(bytes, &options).expect("wrap again");
    assert_eq!(
        wrapped.pdf, again.pdf,
        "{name}: output must be deterministic"
    );

    let path = out_dir().join(format!("{name}.pdf"));
    fs::write(&path, &wrapped.pdf).expect("write pdf");
    let report = spork_qpdf::check_file(&path).expect("qpdf check");
    if wrapped.format == ImageFormat::Jpeg {
        // The synthetic JPEGs have no tables or entropy coded data, so qpdf can only complain that
        // the DCT stream cannot be decoded. Any other finding is still an error.
        let other: Vec<&str> = report
            .output
            .lines()
            .filter(|l| l.starts_with("WARNING") || l.starts_with("ERROR"))
            .filter(|l| {
                !l.contains("error decoding stream data")
                    && !l.contains("stream will be re-processed without filtering")
            })
            .collect();
        assert!(other.is_empty(), "{name}: qpdf check: {other:?}");
    } else {
        assert!(
            report.is_clean(),
            "{name}: qpdf check is not clean: {report:?}"
        );
    }

    let mut analyzer = spork_qpdf::Analyzer::open(&path, None).expect("open");
    assert_eq!(analyzer.page_count().expect("page count"), 1);
    let media = analyzer.page_info(0).expect("page info").media;
    assert!(media.llx.abs() < 1e-9 && media.lly.abs() < 1e-9);
    (wrapped, (media.width(), media.height()))
}

fn assert_close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 0.01, "{actual} vs {expected}");
}

fn png_bytes(
    width: u32,
    height: u32,
    color: png::ColorType,
    depth: png::BitDepth,
    dims: Option<png::PixelDimensions>,
    palette: Option<(Vec<u8>, Option<Vec<u8>>)>,
    data: &[u8],
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(color);
    encoder.set_depth(depth);
    if let Some(d) = dims {
        encoder.set_pixel_dims(Some(d));
    }
    if let Some((plte, trns)) = palette {
        encoder.set_palette(plte);
        if let Some(t) = trns {
            encoder.set_trns(t);
        }
    }
    let mut writer = encoder.write_header().expect("png header");
    writer.write_image_data(data).expect("png data");
    writer.finish().expect("png finish");
    out
}

fn tiff_bytes<C: tiff::encoder::colortype::ColorType>(
    width: u32,
    height: u32,
    resolution: Option<(tiff::tags::ResolutionUnit, u32)>,
    data: &[C::Inner],
) -> Vec<u8>
where
    [C::Inner]: tiff::encoder::TiffValue,
{
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut encoder = tiff::encoder::TiffEncoder::new(&mut cursor).expect("tiff encoder");
        let mut image = encoder.new_image::<C>(width, height).expect("tiff image");
        if let Some((unit, value)) = resolution {
            image.resolution(unit, tiff::encoder::Rational { n: value, d: 1 });
        }
        image.write_data(data).expect("tiff data");
    }
    cursor.into_inner()
}

/// Synthetic JPEG: only the markers matter, the entropy coded data is copied unread.
fn jpeg_bytes(components: u8, jfif_dpi: Option<u16>, adobe: bool) -> Vec<u8> {
    let mut j = vec![0xFF, 0xD8];
    if let Some(d) = jfif_dpi {
        j.extend([0xFF, 0xE0, 0x00, 0x10]);
        j.extend(b"JFIF\0");
        j.extend([1, 1, 1]);
        j.extend(d.to_be_bytes());
        j.extend(d.to_be_bytes());
        j.extend([0, 0]);
    }
    if adobe {
        j.extend([0xFF, 0xEE, 0x00, 0x0E]);
        j.extend(b"Adobe");
        j.extend([0, 100, 0, 0, 0, 0, 2]);
    }
    let n = usize::from(components);
    j.extend([0xFF, 0xC0]);
    j.extend(u16::try_from(8 + 3 * n).unwrap().to_be_bytes());
    j.extend([8, 0, 20, 0, 40, components]);
    for i in 0..components {
        j.extend([i + 1, 0x11, 0]);
    }
    j.extend([0xFF, 0xDA]);
    j.extend(u16::try_from(6 + 2 * n).unwrap().to_be_bytes());
    j.push(components);
    for i in 0..components {
        j.extend([i + 1, 0]);
    }
    j.extend([0, 63, 0]);
    j.extend([0x12, 0x34, 0x56, 0x78]);
    j.extend([0xFF, 0xD9]);
    j
}

#[test]
fn detects_formats() {
    assert_eq!(detect(&[0xFF, 0xD8, 0xFF, 0xE0]), Some(ImageFormat::Jpeg));
    assert_eq!(detect(b"\x89PNG\r\n\x1a\n"), Some(ImageFormat::Png));
    assert_eq!(detect(b"II*\0abcd"), Some(ImageFormat::Tiff));
    assert_eq!(detect(b"MM\0*abcd"), Some(ImageFormat::Tiff));
    assert_eq!(detect(b"%PDF-1.7"), None);
    assert_eq!(detect(b""), None);
}

#[test]
fn png_rgb8_with_phys() {
    let data: Vec<u8> = (0..10 * 5 * 3).map(|i| (i * 7 % 256) as u8).collect();
    let dims = png::PixelDimensions {
        xppu: 11811,
        yppu: 11811,
        unit: png::Unit::Meter,
    };
    let bytes = png_bytes(
        10,
        5,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        Some(dims),
        None,
        &data,
    );
    let (w, (mw, mh)) = wrap_checked("png_rgb8", &bytes);
    assert_eq!(w.format, ImageFormat::Png);
    assert_eq!((w.width_px, w.height_px, w.bits), (10, 5, 8));
    assert_eq!(w.color, ImageColor::Rgb);
    assert!(w.dpi_from_file && !w.has_alpha && !w.has_icc);
    assert_close(w.dpi.0, 299.9994);
    assert_close(mw, 10.0 / 300.0 * 72.0);
    assert_close(mh, 5.0 / 300.0 * 72.0);
    assert!(contains(&w.pdf, b"/DeviceRGB"));
    assert!(contains(&w.pdf, b"/FlateDecode"));
    // The lowest version that suits PDF/X-1a (1.4) and X-4 (1.6).
    assert!(w.pdf.starts_with(b"%PDF-1.4"));
}

#[test]
fn png_gray16_falls_back_to_default_dpi() {
    let data: Vec<u8> = (0..8 * 4 * 2).map(|i| (i * 3 % 256) as u8).collect();
    let bytes = png_bytes(
        8,
        4,
        png::ColorType::Grayscale,
        png::BitDepth::Sixteen,
        None,
        None,
        &data,
    );
    let (w, (mw, mh)) = wrap_checked("png_gray16", &bytes);
    assert_eq!((w.bits, w.color), (16, ImageColor::Gray));
    assert!(!w.dpi_from_file);
    assert_eq!(w.dpi, (300.0, 300.0));
    assert_close(mw, 8.0 / 300.0 * 72.0);
    assert_close(mh, 4.0 / 300.0 * 72.0);
    assert!(contains(&w.pdf, b"/BitsPerComponent 16"));
    // 16 bits per component came with PDF 1.5.
    assert!(w.pdf.starts_with(b"%PDF-1.5"));

    let custom = wrap_image(&bytes, &ImageOptions { fallback_dpi: 72.0 }).unwrap();
    assert_eq!(custom.dpi, (72.0, 72.0));
    assert!(contains(&custom.pdf, b"/MediaBox [0 0 8 4]"));
}

#[test]
fn png_unknown_unit_uses_fallback() {
    let dims = png::PixelDimensions {
        xppu: 1,
        yppu: 1,
        unit: png::Unit::Unspecified,
    };
    let bytes = png_bytes(
        2,
        2,
        png::ColorType::Grayscale,
        png::BitDepth::Eight,
        Some(dims),
        None,
        &[0, 1, 2, 3],
    );
    let (w, _) = wrap_checked("png_unspecified", &bytes);
    assert!(!w.dpi_from_file);
}

#[test]
fn png_rgba_gets_soft_mask() {
    let data: Vec<u8> = (0..6 * 3 * 4).map(|i| (i * 5 % 256) as u8).collect();
    let bytes = png_bytes(
        6,
        3,
        png::ColorType::Rgba,
        png::BitDepth::Eight,
        None,
        None,
        &data,
    );
    let (w, _) = wrap_checked("png_rgba", &bytes);
    assert!(w.has_alpha);
    assert_eq!((w.bits, w.color), (8, ImageColor::Rgb));
    assert!(contains(&w.pdf, b"/SMask"));
}

#[test]
fn png_palette_stays_indexed() {
    let palette = vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 10, 10, 10];
    let trns = vec![255, 128];
    let bytes = png_bytes(
        4,
        2,
        png::ColorType::Indexed,
        png::BitDepth::Eight,
        None,
        Some((palette, Some(trns))),
        &[0, 1, 2, 3, 3, 2, 1, 0],
    );
    let (w, _) = wrap_checked("png_palette", &bytes);
    assert_eq!((w.bits, w.color), (8, ImageColor::Rgb));
    assert!(w.has_alpha);
    assert!(contains(&w.pdf, b"/Indexed"));
}

#[test]
fn png_two_bit_palette_is_unpacked() {
    let bytes = png_bytes(
        3,
        2,
        png::ColorType::Indexed,
        png::BitDepth::Two,
        None,
        Some((vec![0, 0, 0, 255, 255, 255, 9, 9, 9], None)),
        &[0b0001_1000, 0b1000_0000],
    );
    let (w, _) = wrap_checked("png_palette2", &bytes);
    assert_eq!(w.bits, 8);
    assert!(!w.has_alpha);
}

#[test]
fn png_gray_one_bit_is_expanded() {
    let bytes = png_bytes(
        9,
        2,
        png::ColorType::Grayscale,
        png::BitDepth::One,
        None,
        None,
        &[0b1010_1010, 0b1000_0000, 0b0101_0101, 0b0000_0000],
    );
    let (w, _) = wrap_checked("png_gray1", &bytes);
    assert_eq!((w.bits, w.color), (8, ImageColor::Gray));
}

#[test]
fn tiff_cmyk8_200dpi() {
    let data: Vec<u8> = (0..20 * 10 * 4).map(|i| (i % 256) as u8).collect();
    let bytes = tiff_bytes::<tiff::encoder::colortype::CMYK8>(
        20,
        10,
        Some((tiff::tags::ResolutionUnit::Inch, 200)),
        &data,
    );
    let (w, (mw, mh)) = wrap_checked("tiff_cmyk8", &bytes);
    assert_eq!(w.format, ImageFormat::Tiff);
    assert_eq!((w.width_px, w.height_px, w.bits), (20, 10, 8));
    assert_eq!(w.color, ImageColor::Cmyk);
    assert!(w.dpi_from_file && !w.has_alpha && !w.has_icc);
    assert_eq!(w.dpi, (200.0, 200.0));
    assert_close(mw, 20.0 / 200.0 * 72.0);
    assert_close(mh, 10.0 / 200.0 * 72.0);
    assert!(contains(&w.pdf, b"/DeviceCMYK"));
    assert!(!contains(&w.pdf, b"/Decode"));
}

#[test]
fn tiff_gray16_centimetres() {
    let data: Vec<u16> = (0..12 * 6).map(|i| i * 900).collect();
    let bytes = tiff_bytes::<tiff::encoder::colortype::Gray16>(
        12,
        6,
        Some((tiff::tags::ResolutionUnit::Centimeter, 100)),
        &data,
    );
    let (w, (mw, _)) = wrap_checked("tiff_gray16_cm", &bytes);
    assert_eq!((w.bits, w.color), (16, ImageColor::Gray));
    assert!(w.dpi_from_file);
    assert_close(w.dpi.0, 254.0);
    assert_close(mw, 12.0 / 254.0 * 72.0);
}

#[test]
fn tiff_without_resolution_uses_fallback() {
    let bytes = tiff_bytes::<tiff::encoder::colortype::RGB8>(2, 2, None, &[7; 12]);
    let (w, _) = wrap_checked("tiff_rgb_nores", &bytes);
    assert!(!w.dpi_from_file);
    assert_eq!(w.color, ImageColor::Rgb);
}

#[test]
fn tiff_rgba_gets_soft_mask() {
    let bytes = tiff_bytes::<tiff::encoder::colortype::RGBA8>(2, 2, None, &[9; 16]);
    // The encoder writes unspecified extra samples; whatever the decoder makes of them, the
    // result must either carry a soft mask or be rejected, never be silently wrong.
    match wrap_image(&bytes, &ImageOptions::default()) {
        Ok(w) => assert!(w.has_alpha),
        Err(ImageError::Unsupported(_)) => {}
        Err(other) => panic!("unexpected error {other}"),
    }
}

#[test]
fn jpeg_cmyk_with_adobe_marker_is_inverted() {
    let bytes = jpeg_bytes(4, Some(150), true);
    let (w, (mw, mh)) = wrap_checked("jpeg_cmyk", &bytes);
    assert_eq!(w.format, ImageFormat::Jpeg);
    assert_eq!((w.width_px, w.height_px, w.bits), (40, 20, 8));
    assert_eq!(w.color, ImageColor::Cmyk);
    assert!(w.dpi_from_file);
    assert_eq!(w.dpi, (150.0, 150.0));
    assert_close(mw, 40.0 / 150.0 * 72.0);
    assert_close(mh, 20.0 / 150.0 * 72.0);
    assert!(contains(&w.pdf, b"/DCTDecode"));
    assert!(contains(&w.pdf, b"/Decode [1 0 1 0 1 0 1 0]"));
    assert!(
        contains(&w.pdf, &bytes),
        "JPEG data must be embedded unchanged"
    );
}

#[test]
fn jpeg_cmyk_without_adobe_marker_has_no_decode() {
    let bytes = jpeg_bytes(4, None, false);
    let (w, _) = wrap_checked("jpeg_cmyk_plain", &bytes);
    assert!(!contains(&w.pdf, b"/Decode"));
}

#[test]
fn jpeg_gray_without_density_uses_fallback() {
    let bytes = jpeg_bytes(1, None, false);
    let (w, (mw, mh)) = wrap_checked("jpeg_gray", &bytes);
    assert_eq!(w.color, ImageColor::Gray);
    assert!(!w.dpi_from_file);
    assert_eq!(w.dpi, (300.0, 300.0));
    assert_close(mw, 40.0 / 300.0 * 72.0);
    assert_close(mh, 20.0 / 300.0 * 72.0);
    assert!(contains(&w.pdf, b"/DeviceGray"));
}

#[test]
fn jpeg_exif_resolution_and_icc() {
    // EXIF, big endian: XResolution 72, YResolution 144, unit inch.
    let mut exif = b"Exif\0\0MM\0*\0\0\0\x08".to_vec();
    exif.extend([0, 3]);
    for (tag, off) in [(282u16, 50u32), (283, 58)] {
        exif.extend(tag.to_be_bytes());
        exif.extend([0, 5, 0, 0, 0, 1]);
        exif.extend(off.to_be_bytes());
    }
    exif.extend([0x01, 0x28, 0, 3, 0, 0, 0, 1, 0, 2, 0, 0]);
    exif.extend([0, 0, 0, 0]); // next IFD
    exif.extend([0, 0, 0, 72, 0, 0, 0, 1]);
    exif.extend([0, 0, 0, 144, 0, 0, 0, 1]);
    // The offsets above are relative to the TIFF header (after "Exif\0\0").
    let mut profile = [0u8; 128];
    profile[16..20].copy_from_slice(b"GRAY");

    let mut j = vec![0xFF, 0xD8];
    j.extend([0xFF, 0xE1]);
    j.extend(u16::try_from(exif.len() + 2).unwrap().to_be_bytes());
    j.extend(&exif);
    // Two ICC chunks, stored out of order.
    let (a, b) = profile.split_at(60);
    for (seq, part) in [(2u8, b), (1u8, a)] {
        j.extend([0xFF, 0xE2]);
        j.extend(u16::try_from(part.len() + 16).unwrap().to_be_bytes());
        j.extend(b"ICC_PROFILE\0");
        j.extend([seq, 2]);
        j.extend(part);
    }
    let tail = jpeg_bytes(1, None, false);
    j.extend(&tail[2..]);

    let (w, _) = wrap_checked("jpeg_exif_icc", &j);
    assert!(w.has_icc);
    assert!(w.dpi_from_file);
    assert_eq!(w.dpi, (72.0, 144.0));
    assert!(contains(&w.pdf, b"/ICCBased"));
}

/// EXIF block (big endian) with only an orientation tag.
fn exif_orientation(value: u16) -> Vec<u8> {
    let mut exif = b"Exif\0\0MM\0*\0\0\0\x08".to_vec();
    exif.extend([0, 1]);
    exif.extend([0x01, 0x12, 0, 3, 0, 0, 0, 1]);
    exif.extend(value.to_be_bytes());
    exif.extend([0, 0]);
    exif.extend([0, 0, 0, 0]); // next IFD
    exif
}

#[test]
fn jpeg_orientation_turns_the_page_not_the_pixels() {
    // 40 × 20 pixels at 72 dpi: 40 × 20 pt as stored.
    for (value, size, matrix) in [
        (1u16, (40.0, 20.0), &b"q 40 0 0 20 0 0 cm"[..]),
        (3, (40.0, 20.0), b"q -40 0 0 -20 40 20 cm"),
        (6, (20.0, 40.0), b"q 0 -40 20 0 0 40 cm"),
        (8, (20.0, 40.0), b"q 0 40 -20 0 20 0 cm"),
        (9, (40.0, 20.0), b"q 40 0 0 20 0 0 cm"),
    ] {
        let exif = exif_orientation(value);
        let plain = jpeg_bytes(3, Some(72), false);
        let mut j = plain[..20].to_vec(); // SOI and JFIF
        j.extend([0xFF, 0xE1]);
        j.extend(u16::try_from(exif.len() + 2).unwrap().to_be_bytes());
        j.extend(&exif);
        j.extend(&plain[20..]);

        let (w, page) = wrap_checked(&format!("jpeg_orientation_{value}"), &j);
        assert_eq!(w.orientation, if value == 9 { 1 } else { value as u8 });
        assert_eq!((w.width_px, w.height_px), (40, 20), "pixels stay as stored");
        assert_close(page.0, size.0);
        assert_close(page.1, size.1);
        assert!(contains(&w.pdf, matrix), "orientation {value}");
        assert!(
            contains(&w.pdf, &plain[20..]),
            "the JPEG data is embedded unchanged"
        );
    }
}

#[test]
fn unsupported_and_damaged_inputs_are_errors() {
    let options = ImageOptions::default();
    assert!(matches!(
        wrap_image(b"this is not an image at all", &options),
        Err(ImageError::Damaged(_))
    ));
    assert!(wrap_image(&[], &options).is_err());
    // Truncated files of every format.
    assert!(wrap_image(&[0xFF, 0xD8, 0xFF, 0xE0, 0x00], &options).is_err());
    assert!(wrap_image(&jpeg_bytes(3, None, false)[..12], &options).is_err());
    assert!(wrap_image(b"\x89PNG\r\n\x1a\n\0\0\0\r", &options).is_err());
    assert!(wrap_image(b"II*\0\x08\0\0\0", &options).is_err());
    // Arithmetic coded JPEG (SOF9) is refused.
    let mut sof9 = jpeg_bytes(1, None, false);
    let at = sof9.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    sof9[at + 1] = 0xC9;
    assert!(matches!(
        wrap_image(&sof9, &options),
        Err(ImageError::Unsupported(_))
    ));
    // 12 bit JPEG is refused.
    let mut deep = jpeg_bytes(1, None, false);
    let at = deep.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    deep[at + 4] = 12;
    assert!(matches!(
        wrap_image(&deep, &options),
        Err(ImageError::Unsupported(_))
    ));
}
