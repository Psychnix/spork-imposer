// SPDX-License-Identifier: GPL-3.0-or-later

//! Raster images as sources (plan 6.1).
//!
//! JPEG, PNG and TIFF files become a one-page "wrapper PDF" that shows the image at its physical
//! size, so the rest of the pipeline treats them like any other PDF.
//!
//! Pixel and colour data are never changed: no colour conversion, no resampling, and JPEG data is
//! embedded byte for byte (`DCTDecode`). The output contains no ID, no dates and no producer, so
//! the same input always gives the same bytes on every OS.
//!
//! Decisions worth knowing:
//! - JPEG: markers are parsed by hand, nothing is decoded. Resolution comes from JFIF, else from
//!   the EXIF `XResolution`/`YResolution`/`ResolutionUnit` tags of IFD0.
//! - PNG: 8 and 16 bit samples are kept (16 bit big-endian, as PDF wants). Gray below 8 bit is
//!   expanded to 8 bit. Palette images stay `Indexed` with one byte per index, unless the file has
//!   an ICC profile: then the palette is expanded to RGB so the profile can be carried. A colour
//!   key (`tRNS` on gray or RGB) and a palette `tRNS` become a soft mask.
//! - TIFF: only the first image of a multi-page file is used. The TIFF decoder already turns
//!   `WhiteIsZero` into `BlackIsZero`, so no `/Decode` is needed and black stays black.
//!   Associated (pre-multiplied) alpha is rejected, because un-premultiplying changes the data.
//! - Orientation (EXIF or TIFF tag 274, values 2 to 8) is applied by the placement matrix, so the
//!   page shows the image upright while the pixel data stays as stored.

use std::io::Cursor;

use miniz_oxide::deflate::compress_to_vec_zlib;
use pdf_writer::{Filter, Name, Pdf, Rect, Ref};

/// Compression level for all Flate streams. Fixed so that the output never varies.
const FLATE_LEVEL: u8 = 6;

/// Largest decoded image the PNG and TIFF decoders accept, in bytes. Their own defaults (64 and
/// 256 MiB) would refuse large-format print images; this runs in a worker process, so running
/// out of memory ends only that process.
const MAX_DECODED_BYTES: usize = 4 << 30;

/// Options for [`wrap_image`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageOptions {
    /// Resolution in dpi used when the file has none (or an unusable one).
    pub fallback_dpi: f64,
}

impl Default for ImageOptions {
    fn default() -> Self {
        Self {
            fallback_dpi: 300.0,
        }
    }
}

/// Raster image file formats that can be wrapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    /// JPEG (baseline or progressive), embedded unchanged.
    Jpeg,
    /// PNG, all colour types.
    Png,
    /// TIFF, first image only.
    Tiff,
}

/// Colour model of the embedded samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageColor {
    /// One component, `DeviceGray` (or a gray ICC profile).
    Gray,
    /// Three components, `DeviceRGB` (or an RGB ICC profile).
    Rgb,
    /// Four components, `DeviceCMYK` (or a CMYK ICC profile).
    Cmyk,
}

/// A wrapper PDF together with what was learned about the image.
#[derive(Debug, Clone, PartialEq)]
pub struct WrappedImage {
    /// The wrapper PDF.
    pub pdf: Vec<u8>,
    /// Format of the input file.
    pub format: ImageFormat,
    /// Width of the pixel data, before the orientation is applied.
    pub width_px: u32,
    /// Height of the pixel data, before the orientation is applied.
    pub height_px: u32,
    /// Orientation tag (1 to 8, 1 = as stored). 5 to 8 swap width and height on the page.
    pub orientation: u8,
    /// Bits per component as embedded (1, 2, 4, 8 or 16).
    pub bits: u8,
    /// Colour model.
    pub color: ImageColor,
    /// Resolution in dpi of the pixel data (along its width, along its height).
    pub dpi: (f64, f64),
    /// False if the fallback resolution was used.
    pub dpi_from_file: bool,
    /// A soft mask (`SMask`) was written.
    pub has_alpha: bool,
    /// An embedded ICC profile was carried over.
    pub has_icc: bool,
}

/// Why an image could not be wrapped.
#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    /// Reading or writing failed.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// The file is valid but uses something that is not supported.
    #[error("unsupported image: {0}")]
    Unsupported(String),
    /// The file is not a readable image.
    #[error("damaged image: {0}")]
    Damaged(String),
}

/// Recognises the image format by its magic bytes.
#[must_use]
pub fn detect(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(b"II*\0")
        || bytes.starts_with(b"MM\0*")
        || bytes.starts_with(b"II+\0")
        || bytes.starts_with(b"MM\0+")
    {
        Some(ImageFormat::Tiff)
    } else {
        None
    }
}

/// Wraps an image file into a one-page PDF at its physical size.
///
/// # Errors
/// [`ImageError::Damaged`] if the bytes are not a readable image, [`ImageError::Unsupported`] for
/// valid files this crate refuses to embed without changing their data.
pub fn wrap_image(bytes: &[u8], options: &ImageOptions) -> Result<WrappedImage, ImageError> {
    let format = detect(bytes)
        .ok_or_else(|| ImageError::Damaged("not a JPEG, PNG or TIFF file".to_string()))?;
    let decoded = match format {
        ImageFormat::Jpeg => decode_jpeg(bytes)?,
        ImageFormat::Png => decode_png(bytes)?,
        ImageFormat::Tiff => decode_tiff(bytes)?,
    };
    if decoded.width == 0 || decoded.height == 0 {
        return Err(ImageError::Damaged("image has no pixels".to_string()));
    }
    let fallback = if options.fallback_dpi.is_finite() && options.fallback_dpi > 0.0 {
        options.fallback_dpi
    } else {
        300.0
    };
    let (dpi, dpi_from_file) = match decoded.dpi {
        Some(d) => (d, true),
        None => ((fallback, fallback), false),
    };
    let pdf = write_pdf(&decoded, dpi);
    Ok(WrappedImage {
        pdf,
        format,
        width_px: decoded.width,
        height_px: decoded.height,
        orientation: decoded.orientation,
        bits: decoded.bits,
        color: decoded.color,
        dpi,
        dpi_from_file,
        has_alpha: decoded.smask.is_some(),
        has_icc: decoded.icc.is_some(),
    })
}

/// A decoded file, ready to be written as an image XObject.
struct Embedded {
    width: u32,
    height: u32,
    /// Image data as it goes into the stream. Raw samples unless `dct`.
    data: Vec<u8>,
    /// `data` is a complete JPEG file.
    dct: bool,
    bits: u8,
    color: ImageColor,
    icc: Option<Vec<u8>>,
    /// Palette (RGB triples, padded to `hival + 1` entries) for an `Indexed` colour space.
    palette: Option<Vec<u8>>,
    decode: Option<Vec<f32>>,
    /// Raw soft mask samples (one gray component of `bits` bits).
    smask: Option<Vec<u8>>,
    dpi: Option<(f64, f64)>,
    /// Orientation tag, 1 to 8.
    orientation: u8,
}

/// An orientation tag value; anything outside 1 to 8 means "as stored".
fn orientation(tag: Option<u32>) -> u8 {
    tag.and_then(|t| u8::try_from(t).ok())
        .filter(|t| (1..=8).contains(t))
        .unwrap_or(1)
}

/// Page size and placement matrix that show the pixel data (`w` × `h` points as stored)
/// upright. In image space the first stored row lies at the top (v = 1) and the first column at
/// the left (u = 0); each orientation says where they belong on the page.
fn placement(orientation: u8, w: f64, h: f64) -> ((f64, f64), [f64; 6]) {
    match orientation {
        2 => ((w, h), [-w, 0.0, 0.0, h, w, 0.0]),
        3 => ((w, h), [-w, 0.0, 0.0, -h, w, h]),
        4 => ((w, h), [w, 0.0, 0.0, -h, 0.0, h]),
        5 => ((h, w), [0.0, -w, -h, 0.0, h, w]),
        6 => ((h, w), [0.0, -w, h, 0.0, 0.0, w]),
        7 => ((h, w), [0.0, w, h, 0.0, 0.0, 0.0]),
        8 => ((h, w), [0.0, w, -h, 0.0, h, 0.0]),
        _ => ((w, h), [w, 0.0, 0.0, h, 0.0, 0.0]),
    }
}

fn components(color: ImageColor) -> usize {
    match color {
        ImageColor::Gray => 1,
        ImageColor::Rgb => 3,
        ImageColor::Cmyk => 4,
    }
}

/// Rounds to four decimals, as written into the PDF.
fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

/// Formats a number with at most four decimals and no trailing zeros.
fn num(v: f64) -> String {
    let s = format!("{:.4}", round4(v));
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn write_pdf(img: &Embedded, dpi: (f64, f64)) -> Vec<u8> {
    let w = round4(f64::from(img.width) / dpi.0 * 72.0);
    let h = round4(f64::from(img.height) / dpi.1 * 72.0);
    let ((page_w, page_h), matrix) = placement(img.orientation, w, h);

    let catalog_id = Ref::new(1);
    let pages_id = Ref::new(2);
    let page_id = Ref::new(3);
    let content_id = Ref::new(4);
    let image_id = Ref::new(5);
    let icc_id = Ref::new(6);
    let smask_id = Ref::new(7);

    let mut pdf = Pdf::new();
    // The lowest version with the features used: soft masks need 1.4, 16 bits per
    // component 1.5. PDF/X-1a (1.4) and X-4 (1.6) can then take the wrapper.
    pdf.set_version(1, if img.bits > 8 { 5 } else { 4 });
    pdf.catalog(catalog_id).pages(pages_id);
    pdf.pages(pages_id).kids([page_id]).count(1);
    {
        let mut page = pdf.page(page_id);
        // Box coordinates are f32 in pdf-writer; the values were rounded to 4 decimals before.
        #[allow(clippy::cast_possible_truncation)]
        page.media_box(Rect::new(0.0, 0.0, page_w as f32, page_h as f32))
            .parent(pages_id)
            .contents(content_id);
        page.resources().x_objects().pair(Name(b"Im0"), image_id);
    }
    let matrix: Vec<String> = matrix.iter().map(|&v| num(v)).collect();
    let content = format!("q {} cm /Im0 Do Q\n", matrix.join(" "));
    pdf.stream(content_id, content.as_bytes());

    let compressed;
    let (payload, filter) = if img.dct {
        (img.data.as_slice(), Filter::DctDecode)
    } else {
        compressed = compress_to_vec_zlib(&img.data, FLATE_LEVEL);
        (compressed.as_slice(), Filter::FlateDecode)
    };
    {
        let mut image = pdf.image_xobject(image_id, payload);
        image.filter(filter);
        image.width(i32::try_from(img.width).unwrap_or(i32::MAX));
        image.height(i32::try_from(img.height).unwrap_or(i32::MAX));
        image.bits_per_component(i32::from(img.bits));
        {
            let cs = image.color_space();
            if let Some(palette) = &img.palette {
                let hival = i32::try_from(palette.len() / 3).unwrap_or(256) - 1;
                cs.indexed(Name(b"DeviceRGB"), hival, palette);
            } else if img.icc.is_some() {
                cs.icc_based(icc_id);
            } else {
                match img.color {
                    ImageColor::Gray => cs.device_gray(),
                    ImageColor::Rgb => cs.device_rgb(),
                    ImageColor::Cmyk => cs.device_cmyk(),
                }
            }
        }
        if let Some(decode) = &img.decode {
            image.decode(decode.iter().copied());
        }
        if img.smask.is_some() {
            image.s_mask(smask_id);
        }
    }
    if let Some(icc) = &img.icc {
        let data = compress_to_vec_zlib(icc, FLATE_LEVEL);
        let mut profile = pdf.icc_profile(icc_id, &data);
        profile.filter(Filter::FlateDecode);
        profile.n(i32::try_from(components(img.color)).unwrap_or(3));
        let alt = profile.alternate();
        match img.color {
            ImageColor::Gray => alt.device_gray(),
            ImageColor::Rgb => alt.device_rgb(),
            ImageColor::Cmyk => alt.device_cmyk(),
        }
    }
    if let Some(mask) = &img.smask {
        let data = compress_to_vec_zlib(mask, FLATE_LEVEL);
        let mut sm = pdf.image_xobject(smask_id, &data);
        sm.filter(Filter::FlateDecode);
        sm.width(i32::try_from(img.width).unwrap_or(i32::MAX));
        sm.height(i32::try_from(img.height).unwrap_or(i32::MAX));
        sm.bits_per_component(i32::from(img.bits));
        sm.color_space().device_gray();
    }
    pdf.finish()
}

/// True if the ICC profile header names a colour space with `n` components.
fn icc_matches(profile: &[u8], n: usize) -> bool {
    let Some(space) = profile.get(16..20) else {
        return false;
    };
    matches!((space, n), (b"GRAY", 1) | (b"RGB ", 3) | (b"CMYK", 4))
}

// ---------------------------------------------------------------------------------------------
// JPEG

fn be16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]))
}

fn decode_jpeg(bytes: &[u8]) -> Result<Embedded, ImageError> {
    let damaged = |m: &str| ImageError::Damaged(format!("JPEG: {m}"));
    let mut pos = 2;
    let mut sof: Option<(u32, u32, usize)> = None;
    let mut jfif_dpi: Option<(f64, f64)> = None;
    let mut exif: Option<Exif> = None;
    let mut adobe = false;
    let mut icc_chunks: Vec<(u8, u8, Vec<u8>)> = Vec::new();

    loop {
        // Find the next marker: 0xFF followed by a non-0xFF, non-zero byte.
        while bytes.get(pos) != Some(&0xFF) {
            if pos >= bytes.len() {
                return Err(damaged("no start of scan found"));
            }
            pos += 1;
        }
        while bytes.get(pos) == Some(&0xFF) {
            pos += 1;
        }
        let Some(&marker) = bytes.get(pos) else {
            return Err(damaged("truncated"));
        };
        pos += 1;
        match marker {
            0x00 | 0x01 | 0xD0..=0xD8 => continue,
            0xD9 => return Err(damaged("end of image before start of scan")),
            _ => {}
        }
        let len = usize::from(be16(bytes, pos).ok_or_else(|| damaged("truncated segment"))?);
        if len < 2 || pos + len > bytes.len() {
            return Err(damaged("bad segment length"));
        }
        let seg = &bytes[pos + 2..pos + len];
        pos += len;
        match marker {
            // Baseline, extended sequential, progressive.
            0xC0..=0xC2 => {
                if sof.is_some() {
                    continue;
                }
                if seg.len() < 6 {
                    return Err(damaged("short frame header"));
                }
                let precision = seg[0];
                let height = u32::from(be16(seg, 1).unwrap_or(0));
                let width = u32::from(be16(seg, 3).unwrap_or(0));
                let n = usize::from(seg[5]);
                if precision != 8 {
                    return Err(ImageError::Unsupported(format!(
                        "JPEG with {precision} bit samples"
                    )));
                }
                if !matches!(n, 1 | 3 | 4) {
                    return Err(ImageError::Unsupported(format!("JPEG with {n} components")));
                }
                sof = Some((width, height, n));
            }
            // Lossless, differential and arithmetic coded frames.
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                return Err(ImageError::Unsupported(
                    "JPEG with lossless, hierarchical or arithmetic coding".to_string(),
                ));
            }
            0xE0 if seg.starts_with(b"JFIF\0") && seg.len() >= 12 => {
                let units = seg[7];
                let xd = f64::from(be16(seg, 8).unwrap_or(0));
                let yd = f64::from(be16(seg, 10).unwrap_or(0));
                let scale = match units {
                    1 => 1.0,
                    2 => 2.54,
                    _ => 0.0,
                };
                if scale > 0.0 && xd > 0.0 && yd > 0.0 {
                    jfif_dpi = Some((xd * scale, yd * scale));
                }
            }
            0xE1 if seg.starts_with(b"Exif\0\0") && exif.is_none() => {
                exif = Some(exif_tags(&seg[6..]));
            }
            0xE2 if seg.starts_with(b"ICC_PROFILE\0") && seg.len() > 14 => {
                icc_chunks.push((seg[12], seg[13], seg[14..].to_vec()));
            }
            0xEE if seg.starts_with(b"Adobe") => adobe = true,
            0xDA => break,
            _ => {}
        }
    }
    let (width, height, n) = sof.ok_or_else(|| damaged("no frame header before start of scan"))?;
    let color = match n {
        1 => ImageColor::Gray,
        3 => ImageColor::Rgb,
        _ => ImageColor::Cmyk,
    };
    let icc = assemble_icc(icc_chunks).filter(|p| icc_matches(p, n));
    // Adobe CMYK JPEGs store inverted values.
    let decode =
        (color == ImageColor::Cmyk && adobe).then(|| vec![1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0]);
    Ok(Embedded {
        width,
        height,
        data: bytes.to_vec(),
        dct: true,
        bits: 8,
        color,
        icc,
        palette: None,
        decode,
        smask: None,
        dpi: jfif_dpi.or(exif.as_ref().and_then(|e| e.dpi)),
        orientation: orientation(exif.and_then(|e| e.orientation)),
    })
}

/// Joins `ICC_PROFILE` chunks by sequence number; `None` if the set is incomplete.
fn assemble_icc(mut chunks: Vec<(u8, u8, Vec<u8>)>) -> Option<Vec<u8>> {
    let total = chunks.first()?.1;
    if total == 0 || chunks.len() != usize::from(total) {
        return None;
    }
    chunks.sort_by_key(|c| c.0);
    let mut out = Vec::new();
    for (i, (seq, count, data)) in chunks.iter().enumerate() {
        if usize::from(*seq) != i + 1 || *count != total {
            return None;
        }
        out.extend_from_slice(data);
    }
    Some(out)
}

/// What the wrapper uses from an EXIF block.
#[derive(Default)]
struct Exif {
    dpi: Option<(f64, f64)>,
    orientation: Option<u32>,
}

/// Minimal TIFF structure reader for IFD0 of an EXIF block: resolution and orientation.
fn exif_tags(t: &[u8]) -> Exif {
    let mut found = Exif::default();
    let mut orientation = None;
    found.dpi = exif_ifd0(t, &mut orientation);
    found.orientation = orientation;
    found
}

fn exif_ifd0(t: &[u8], orientation: &mut Option<u32>) -> Option<(f64, f64)> {
    let le = match t.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let r16 = |at: usize| -> Option<u32> {
        let b = [*t.get(at)?, *t.get(at + 1)?];
        Some(u32::from(if le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        }))
    };
    let r32 = |at: usize| -> Option<u32> {
        let b = [
            *t.get(at)?,
            *t.get(at + 1)?,
            *t.get(at + 2)?,
            *t.get(at + 3)?,
        ];
        Some(if le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    };
    if r16(2)? != 42 {
        return None;
    }
    let ifd = usize::try_from(r32(4)?).ok()?;
    let count = usize::try_from(r16(ifd)?).ok()?;
    let (mut x, mut y, mut unit) = (None, None, 2);
    for i in 0..count {
        let e = ifd + 2 + 12 * i;
        let (tag, typ, n) = (r16(e)?, r16(e + 2)?, r32(e + 4)?);
        match tag {
            282 | 283 if typ == 5 && n == 1 => {
                let off = usize::try_from(r32(e + 8)?).ok()?;
                let den = f64::from(r32(off + 4)?);
                if den > 0.0 {
                    let v = f64::from(r32(off)?) / den;
                    if tag == 282 {
                        x = Some(v);
                    } else {
                        y = Some(v);
                    }
                }
            }
            296 if typ == 3 => unit = r16(e + 8)?,
            274 if typ == 3 => *orientation = r16(e + 8),
            _ => {}
        }
    }
    let scale = match unit {
        2 => 1.0,
        3 => 2.54,
        _ => return None,
    };
    let (x, y) = (x? * scale, y? * scale);
    (x > 0.0 && y > 0.0).then_some((x, y))
}

// ---------------------------------------------------------------------------------------------
// PNG

fn png_err(e: &png::DecodingError) -> ImageError {
    match e {
        png::DecodingError::LimitsExceeded => {
            ImageError::Unsupported("PNG exceeds decoder limits".to_string())
        }
        other => ImageError::Damaged(format!("PNG: {other}")),
    }
}

/// Unpacks 1, 2 or 4 bit samples (rows padded to bytes) to one byte per sample, unscaled.
fn unpack_samples(data: &[u8], width: usize, height: usize, depth: usize) -> Vec<u8> {
    let row_bytes = (width * depth).div_ceil(8);
    let mask = (1u8 << depth) - 1;
    let mut out = Vec::with_capacity(width * height);
    for row in data.chunks(row_bytes).take(height) {
        for x in 0..width {
            let bit = x * depth;
            let shift = 8 - depth - (bit % 8);
            out.push((row[bit / 8] >> shift) & mask);
        }
    }
    out
}

/// Splits interleaved samples into colour samples and the last sample (alpha).
fn split_alpha(data: &[u8], channels: usize, bytes_per_sample: usize) -> (Vec<u8>, Vec<u8>) {
    let px = channels * bytes_per_sample;
    let mut color = Vec::with_capacity(data.len() / channels * (channels - 1));
    let mut alpha = Vec::with_capacity(data.len() / channels);
    for pixel in data.chunks_exact(px) {
        color.extend_from_slice(&pixel[..px - bytes_per_sample]);
        alpha.extend_from_slice(&pixel[px - bytes_per_sample..]);
    }
    (color, alpha)
}

fn png_decoder(bytes: &[u8]) -> png::Decoder<Cursor<&[u8]>> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_limits(png::Limits {
        bytes: MAX_DECODED_BYTES,
    });
    decoder
}

fn decode_png(bytes: &[u8]) -> Result<Embedded, ImageError> {
    // First pass: find out whether the file is indexed, which needs different transformations.
    let probe = png_decoder(bytes).read_info().map_err(|e| png_err(&e))?;
    let indexed = probe.info().color_type == png::ColorType::Indexed;
    drop(probe);

    let mut decoder = png_decoder(bytes);
    decoder.set_transformations(if indexed {
        png::Transformations::IDENTITY
    } else {
        // Unpacks sub-byte gray and turns colour keys into an alpha channel; keeps 16 bit.
        png::Transformations::EXPAND
    });
    let mut reader = decoder.read_info().map_err(|e| png_err(&e))?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| ImageError::Unsupported("PNG is too large".to_string()))?;
    let mut buf = vec![0u8; size];
    let frame = reader.next_frame(&mut buf).map_err(|e| png_err(&e))?;
    buf.truncate(frame.line_size * frame.height as usize);
    let info = reader.info();

    let dpi = info.pixel_dims.and_then(|d| {
        (d.unit == png::Unit::Meter && d.xppu > 0 && d.yppu > 0)
            .then(|| (f64::from(d.xppu) * 0.0254, f64::from(d.yppu) * 0.0254))
    });
    let icc_raw = info.icc_profile.as_ref().map(|p| p.to_vec());
    let exif_orientation = info
        .exif_metadata
        .as_ref()
        .and_then(|e| exif_tags(e).orientation);
    let (width, height) = (frame.width, frame.height);
    let (w, h) = (width as usize, height as usize);

    let mut out = Embedded {
        width,
        height,
        data: Vec::new(),
        dct: false,
        bits: 8,
        color: ImageColor::Rgb,
        icc: None,
        palette: None,
        decode: None,
        smask: None,
        dpi,
        orientation: orientation(exif_orientation),
    };
    let depth = match frame.bit_depth {
        png::BitDepth::One => 1,
        png::BitDepth::Two => 2,
        png::BitDepth::Four => 4,
        png::BitDepth::Eight => 8,
        png::BitDepth::Sixteen => 16,
    };

    if indexed {
        let palette = info
            .palette
            .as_ref()
            .ok_or_else(|| ImageError::Damaged("PNG: palette image without PLTE".to_string()))?
            .to_vec();
        let indices = if depth == 8 {
            buf
        } else {
            unpack_samples(&buf, w, h, depth)
        };
        let entries = 1usize << depth;
        let mut padded = palette;
        padded.resize(entries * 3, 0);
        let alpha = info.trns.as_ref().map(|t| t.to_vec());
        out.smask = alpha.map(|t| {
            indices
                .iter()
                .map(|&i| t.get(usize::from(i)).copied().unwrap_or(255))
                .collect()
        });
        out.icc = icc_raw.filter(|p| icc_matches(p, 3));
        if out.icc.is_some() {
            // Expand to RGB so the profile can be attached.
            out.data = indices
                .iter()
                .flat_map(|&i| {
                    let at = usize::from(i) * 3;
                    padded[at..at + 3].iter().copied()
                })
                .collect();
        } else {
            out.data = indices;
            out.palette = Some(padded);
        }
        return Ok(out);
    }

    let (channels, color) = match frame.color_type {
        png::ColorType::Grayscale => (1, ImageColor::Gray),
        png::ColorType::GrayscaleAlpha => (2, ImageColor::Gray),
        png::ColorType::Rgb => (3, ImageColor::Rgb),
        png::ColorType::Rgba => (4, ImageColor::Rgb),
        png::ColorType::Indexed => {
            return Err(ImageError::Damaged(
                "PNG: unexpected indexed output".to_string(),
            ));
        }
    };
    out.color = color;
    out.bits = if depth == 16 { 16 } else { 8 };
    let color_channels = components(color);
    if channels > color_channels {
        let (c, a) = split_alpha(&buf, channels, usize::from(out.bits) / 8);
        out.data = c;
        out.smask = Some(a);
    } else {
        out.data = buf;
    }
    out.icc = icc_raw.filter(|p| icc_matches(p, color_channels));
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// TIFF

fn tiff_err(e: &tiff::TiffError) -> ImageError {
    match e {
        tiff::TiffError::UnsupportedError(u) => ImageError::Unsupported(format!("TIFF: {u}")),
        tiff::TiffError::LimitsExceeded => {
            ImageError::Unsupported("TIFF exceeds decoder limits".to_string())
        }
        tiff::TiffError::IoError(io) => ImageError::Damaged(format!("TIFF: {io}")),
        other => ImageError::Damaged(format!("TIFF: {other}")),
    }
}

fn tiff_rational(value: &tiff::decoder::ifd::Value) -> Option<f64> {
    use tiff::decoder::ifd::Value;
    #[allow(deprecated)]
    match value {
        Value::Rational(n, d) if *d != 0 => Some(f64::from(*n) / f64::from(*d)),
        Value::Float(f) => Some(f64::from(*f)),
        Value::Double(f) => Some(*f),
        Value::Unsigned(u) => Some(f64::from(*u)),
        Value::Short(u) => Some(f64::from(*u)),
        _ => None,
    }
}

fn decode_tiff(bytes: &[u8]) -> Result<Embedded, ImageError> {
    use tiff::ColorType as Ct;
    use tiff::decoder::{Decoder, DecodingResult};
    use tiff::tags::Tag;

    let mut limits = tiff::decoder::Limits::default();
    limits.decoding_buffer_size = MAX_DECODED_BYTES;
    limits.intermediate_buffer_size = MAX_DECODED_BYTES;
    // Embedded ICC profiles can be larger than the default 1 MiB per tag value.
    limits.ifd_value_size = 64 << 20;
    let mut dec = Decoder::new(Cursor::new(bytes))
        .map_err(|e| tiff_err(&e))?
        .with_limits(limits);
    let (width, height) = dec.dimensions().map_err(|e| tiff_err(&e))?;
    let ct = dec.colortype().map_err(|e| tiff_err(&e))?;

    let (color, depth, alpha) = match ct {
        Ct::Gray(d @ (1 | 2 | 4 | 8 | 16)) => (ImageColor::Gray, d, false),
        Ct::RGB(d @ (8 | 16)) => (ImageColor::Rgb, d, false),
        Ct::RGBA(d @ (8 | 16)) => (ImageColor::Rgb, d, true),
        Ct::CMYK(d @ (8 | 16)) => (ImageColor::Cmyk, d, false),
        Ct::CMYKA(d @ (8 | 16)) => (ImageColor::Cmyk, d, true),
        Ct::Lab(_) => {
            return Err(ImageError::Unsupported("TIFF with Lab colours".to_string()));
        }
        other => {
            return Err(ImageError::Unsupported(format!(
                "TIFF colour layout {other:?}"
            )));
        }
    };
    if let Ok(Some(ink_set)) = dec.find_tag_unsigned::<u16>(Tag::Unknown(332))
        && color == ImageColor::Cmyk
        && ink_set != 1
    {
        return Err(ImageError::Unsupported(
            "TIFF with a non-CMYK ink set".to_string(),
        ));
    }
    if alpha {
        let extra = dec
            .find_tag_unsigned_vec::<u16>(Tag::ExtraSamples)
            .map_err(|e| tiff_err(&e))?
            .unwrap_or_default();
        if extra.first() == Some(&1) {
            return Err(ImageError::Unsupported(
                "TIFF with associated (pre-multiplied) alpha".to_string(),
            ));
        }
    }

    let dpi = {
        let x = dec.find_tag(Tag::XResolution).ok().flatten();
        let y = dec.find_tag(Tag::YResolution).ok().flatten();
        let unit = dec
            .find_tag_unsigned::<u16>(Tag::ResolutionUnit)
            .ok()
            .flatten()
            .unwrap_or(2);
        let scale = match unit {
            2 => 1.0,
            3 => 2.54,
            _ => 0.0,
        };
        match (
            x.as_ref().and_then(tiff_rational),
            y.as_ref().and_then(tiff_rational),
        ) {
            (Some(x), Some(y)) if scale > 0.0 && x > 0.0 && y > 0.0 => Some((x * scale, y * scale)),
            _ => None,
        }
    };
    let tiff_orientation = dec
        .find_tag_unsigned::<u16>(Tag::Orientation)
        .ok()
        .flatten()
        .map(u32::from);
    let icc_raw = match dec.find_tag(Tag::Unknown(34675)) {
        Ok(Some(_)) => dec.get_tag_u8_vec(Tag::Unknown(34675)).ok(),
        _ => None,
    };

    let samples = components(color) + usize::from(alpha);
    let raw: Vec<u8> = match dec.read_image().map_err(|e| tiff_err(&e))? {
        DecodingResult::U8(v) if depth <= 8 => v,
        DecodingResult::U16(v) if depth == 16 => v.iter().flat_map(|s| s.to_be_bytes()).collect(),
        _ => {
            return Err(ImageError::Unsupported(
                "TIFF sample format other than unsigned integers".to_string(),
            ));
        }
    };
    let bytes_per_sample = if depth == 16 { 2 } else { 1 };
    let row_bits = width as usize * samples * usize::from(depth);
    let expected = row_bits.div_ceil(8) * height as usize;
    if raw.len() != expected {
        return Err(ImageError::Unsupported(
            "TIFF with extra samples that are not alpha".to_string(),
        ));
    }
    let (data, smask) = if alpha {
        let (c, a) = split_alpha(&raw, samples, bytes_per_sample);
        (c, Some(a))
    } else {
        (raw, None)
    };
    let n = components(color);
    Ok(Embedded {
        width,
        height,
        data,
        dct: false,
        bits: depth,
        color,
        icc: icc_raw.filter(|p| icc_matches(p, n)),
        palette: None,
        decode: None,
        smask,
        dpi,
        orientation: orientation(tiff_orientation),
    })
}
