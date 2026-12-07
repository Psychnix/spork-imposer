// SPDX-License-Identifier: GPL-3.0-or-later

//! Render diff (plan 9.1): a rendered page is compared with its baseline in
//! `tests/snapshots/<name>.png` by structural similarity (SSIM over 8 × 8 blocks of the
//! luminance) and by the share of pixels that differ strongly. Small differences of
//! anti-aliasing between systems pass; a moved, missing or recoloured object does not.
//!
//! Policy via `SPORK_SNAPSHOTS`, as for the interface snapshots: unset or `lenient` writes
//! `<name>.new.png` and `<name>.diff.png` next to the baseline, prints `WARNING: snapshot
//! differs` and passes, and writes a missing baseline; `require` fails on a difference or a
//! missing baseline; `update` rewrites the baseline.

#![allow(dead_code)]

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use spork_render::Image;

/// Lowest mean SSIM that still passes.
const MIN_SSIM: f64 = 0.98;
/// A pixel differs strongly when a channel is off by more than this.
const STRONG: u8 = 48;
/// Largest share of strongly differing pixels that still passes.
const MAX_STRONG: f64 = 0.002;

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots")
}

fn policy() -> String {
    std::env::var("SPORK_SNAPSHOTS").unwrap_or_default()
}

/// How far two images are apart.
#[derive(Debug, Clone, Copy)]
pub struct Difference {
    /// Mean SSIM of the luminance, 1 for equal images.
    pub ssim: f64,
    /// Share of pixels with a channel off by more than [`STRONG`].
    pub strong: f64,
}

impl Difference {
    /// Within the tolerance.
    pub fn passes(self) -> bool {
        self.ssim >= MIN_SSIM && self.strong <= MAX_STRONG
    }
}

/// Compares `image` with the baseline `name` and applies the policy.
pub fn compare(name: &str, image: &Image) {
    let baseline = dir().join(format!("{name}.png"));
    let policy = policy();
    if policy == "update" {
        write_png(&baseline, image);
        return;
    }
    let Some(old) = read_png(&baseline) else {
        assert!(
            policy != "require",
            "baseline {} missing; create it with SPORK_SNAPSHOTS=update",
            baseline.display()
        );
        write_png(&baseline, image);
        println!(
            "WARNING: snapshot differs: baseline {} was missing and has been written",
            baseline.display()
        );
        return;
    };
    let difference = if (old.width, old.height) == (image.width, image.height) {
        difference(&old, image)
    } else {
        Difference {
            ssim: 0.0,
            strong: 1.0,
        }
    };
    if difference.passes() {
        return;
    }
    let new = dir().join(format!("{name}.new.png"));
    let diff = dir().join(format!("{name}.diff.png"));
    write_png(&new, image);
    if (old.width, old.height) == (image.width, image.height) {
        write_png(&diff, &diff_image(&old, image));
    }
    let message = format!(
        "render of {name} differs from its baseline: SSIM {:.4} (at least {MIN_SSIM}), \
         {:.3} % of the pixels strongly (at most {:.1} %); see {}",
        difference.ssim,
        difference.strong * 100.0,
        MAX_STRONG * 100.0,
        diff.display()
    );
    assert!(policy != "require", "{message}");
    println!("WARNING: snapshot differs: {message}");
}

/// SSIM and share of strongly differing pixels of two images of the same size.
pub fn difference(a: &Image, b: &Image) -> Difference {
    let (w, h) = (a.width as usize, a.height as usize);
    let luma = |img: &Image| -> Vec<f64> {
        img.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| {
                let l = 0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2]);
                let alpha = f64::from(p[3]) / 255.0;
                l * alpha + 255.0 * (1.0 - alpha)
            })
            .collect()
    };
    let (la, lb) = (luma(a), luma(b));
    let (c1, c2) = ((0.01 * 255.0_f64).powi(2), (0.03 * 255.0_f64).powi(2));
    let mut total = 0.0;
    let mut blocks = 0_u32;
    for by in (0..h).step_by(8) {
        for bx in (0..w).step_by(8) {
            let cells: Vec<usize> = (by..(by + 8).min(h))
                .flat_map(|y| (bx..(bx + 8).min(w)).map(move |x| y * w + x))
                .collect();
            let n = cells.len() as f64;
            let mean = |l: &[f64]| cells.iter().map(|&i| l[i]).sum::<f64>() / n;
            let (ma, mb) = (mean(&la), mean(&lb));
            let (mut va, mut vb, mut cov) = (0.0, 0.0, 0.0);
            for &i in &cells {
                let (da, db) = (la[i] - ma, lb[i] - mb);
                va += da * da;
                vb += db * db;
                cov += da * db;
            }
            let (va, vb, cov) = (va / n, vb / n, cov / n);
            total += ((2.0 * ma * mb + c1) * (2.0 * cov + c2))
                / ((ma * ma + mb * mb + c1) * (va + vb + c2));
            blocks += 1;
        }
    }
    let strong = a
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.rgba.as_chunks::<4>().0.iter())
        .filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > STRONG))
        .count();
    Difference {
        ssim: if blocks == 0 {
            1.0
        } else {
            total / f64::from(blocks)
        },
        strong: strong as f64 / (w * h).max(1) as f64,
    }
}

/// The new image faded, strongly differing pixels in red.
fn diff_image(old: &Image, new: &Image) -> Image {
    let rgba = old
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(new.rgba.as_chunks::<4>().0.iter())
        .flat_map(|(p, q)| {
            if p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > STRONG) {
                [255, 0, 0, 255]
            } else {
                let l = (u16::from(q[0]) + u16::from(q[1]) + u16::from(q[2])) / 3;
                #[allow(clippy::cast_possible_truncation)]
                let faded = (191 + l / 4) as u8;
                [faded, faded, faded, 255]
            }
        })
        .collect();
    Image {
        width: new.width,
        height: new.height,
        rgba,
    }
}

fn write_png(path: &Path, image: &Image) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("snapshot folder");
    }
    let file = File::create(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut encoder = png::Encoder::new(BufWriter::new(file), image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::High);
    let mut writer = encoder.write_header().expect("png header");
    writer.write_image_data(&image.rgba).expect("png data");
}

fn read_png(path: &Path) -> Option<Image> {
    let file = File::open(path).ok()?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().expect("png");
    let mut buf = vec![0; reader.output_buffer_size().expect("png size")];
    let info = reader.next_frame(&mut buf).expect("png frame");
    buf.truncate(info.buffer_size());
    assert_eq!(
        info.color_type,
        png::ColorType::Rgba,
        "{}: baseline must be RGBA",
        path.display()
    );
    Some(Image {
        width: info.width,
        height: info.height,
        rgba: buf,
    })
}
