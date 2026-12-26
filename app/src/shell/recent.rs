// SPDX-License-Identifier: GPL-3.0-or-later

//! The thumbnails of the files opened last (`docs/specs/ui/files.md` 2.3 and 8.1):
//! `<cache>/recent/<16 hex of the blake3 of the path>.png`. They are drawn without a window from
//! the first sheet and the page images of the lowest level in the tile cache: white paper, the
//! frames of the slots and in them the pages, light grey where an image is missing.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use spork_geom::{Point, Rect};
use spork_model::analysis::SourceMeta;
use spork_model::job::{SourceDoc, SourceKind};
use spork_model::{ImposedSheet, SourceId};

use crate::render::disk::{Stored, read_stored};
use crate::render::key::{Sha, TileKey};

/// The largest width of a thumbnail in pixels.
pub const MAX_WIDTH: u32 = 320;
/// The largest height.
pub const MAX_HEIGHT: u32 = 200;

/// Grey of a page without an image.
const MISSING: [u8; 3] = [224, 224, 224];
/// Grey of the frame of a slot.
const FRAME: [u8; 3] = [150, 150, 150];

/// The folder of the thumbnails in the cache folder `cache`.
#[must_use]
pub fn folder(cache: &Path) -> PathBuf {
    cache.join("recent")
}

/// The thumbnail of the job file `job` (its canonical path).
#[must_use]
pub fn path(cache: &Path, job: &str) -> PathBuf {
    let hash = blake3::hash(job.as_bytes()).to_hex();
    folder(cache).join(format!("{}.png", &hash[..16]))
}

/// An image, four bytes per pixel, the top row first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thumbnail {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

impl Thumbnail {
    fn put(&mut self, x: u32, y: u32, colour: [u8; 3]) {
        if x < self.width && y < self.height {
            let at = (y as usize * self.width as usize + x as usize) * 4;
            self.rgba[at..at + 3].copy_from_slice(&colour);
        }
    }

    /// Writes the image as a PNG, atomically.
    ///
    /// # Errors
    /// When the folder or the file cannot be written.
    pub fn write(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().map_err(io::Error::other)?;
            writer
                .write_image_data(&self.rgba)
                .map_err(io::Error::other)?;
        }
        let part = path.with_extension("part");
        fs::write(&part, bytes)?;
        fs::rename(&part, path)
    }

    /// Reads a PNG written by [`Self::write`]; `None` for anything else.
    #[must_use]
    pub fn read(path: &Path) -> Option<Self> {
        let file = io::BufReader::new(fs::File::open(path).ok()?);
        let mut reader = png::Decoder::new(file).read_info().ok()?;
        let info = reader.info();
        if info.width > MAX_WIDTH || info.height > MAX_HEIGHT {
            return None;
        }
        let mut rgba = vec![0; reader.output_buffer_size()?];
        let frame = reader.next_frame(&mut rgba).ok()?;
        (frame.color_type == png::ColorType::Rgba && frame.bit_depth == png::BitDepth::Eight).then(
            || {
                rgba.truncate(frame.buffer_size());
                Self {
                    width: frame.width,
                    height: frame.height,
                    rgba,
                }
            },
        )
    }
}

/// The page image of `page` of the file with the checksum `sha`, the smallest there is in one of
/// the caches.
fn page_image(caches: &[PathBuf], sha: &str, page: u32) -> Option<Stored> {
    let sha = Sha::new(sha)?;
    (0..=1).find_map(|level| {
        let key = TileKey::new(sha.clone(), page, level, 0, 0);
        caches.iter().find_map(|cache| read_stored(cache, &key))
    })
}

/// What a thumbnail is drawn from.
#[derive(Clone, Copy, Debug)]
pub struct Input<'a> {
    /// The first sheet of the first layout; its front is drawn.
    pub sheet: &'a ImposedSheet,
    /// The sources of the job.
    pub sources: &'a [SourceDoc],
    /// The page boxes of the sources that have been analysed.
    pub metas: &'a HashMap<SourceId, SourceMeta>,
    /// Folders that hold a tile cache (`tiles/` below them).
    pub caches: &'a [PathBuf],
}

/// Draws the thumbnail; `None` when the sheet has no size.
#[must_use]
pub fn draw(input: &Input<'_>) -> Option<Thumbnail> {
    let paper = input.sheet.paper_rect;
    let (w, h) = (paper.width(), paper.height());
    if !(w > 0.0 && h > 0.0) {
        return None;
    }
    let scale = (f64::from(MAX_WIDTH) / w).min(f64::from(MAX_HEIGHT) / h);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let size = |v: f64, most: u32| ((v * scale).round() as u32).clamp(1, most);
    let (width, height) = (size(w, MAX_WIDTH), size(h, MAX_HEIGHT));
    let mut out = Thumbnail {
        width,
        height,
        rgba: vec![255; width as usize * height as usize * 4],
    };
    // Sheet coordinates have their origin at the bottom left, pixels at the top left.
    let sheet_at = |x: u32, y: u32| {
        Point::new(
            paper.x0 + (f64::from(x) + 0.5) / scale,
            paper.y1 - (f64::from(y) + 0.5) / scale,
        )
    };
    let pixels = |rect: Rect| {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let clamp = |v: f64, most: u32| v.round().clamp(0.0, f64::from(most)) as u32;
        (
            clamp((rect.x0 - paper.x0) * scale, width),
            clamp((paper.y1 - rect.y1) * scale, height),
            clamp((rect.x1 - paper.x0) * scale, width),
            clamp((paper.y1 - rect.y0) * scale, height),
        )
    };
    for placement in &input.sheet.front.placements {
        let (x0, y0, x1, y1) = pixels(placement.trim_rect);
        let page = placement.source.and_then(|at| {
            let doc = input.sources.iter().find(|s| s.id == at.source)?;
            let meta = input.metas.get(&at.source)?;
            let boxes = meta.pages.get(at.page_index as usize)?.boxes.effective();
            if doc.kind != SourceKind::Pdf {
                return None;
            }
            let image = page_image(input.caches, &doc.sha256, at.page_index)?;
            // Image coordinates of the page box, back from the sheet.
            let to_sheet = boxes.to_page.inverse()?.then(placement.ctm);
            Some((image, boxes.crop, to_sheet.inverse()?))
        });
        for y in y0..y1 {
            for x in x0..x1 {
                let colour = page.as_ref().and_then(|(image, crop, back)| {
                    let at = back.apply(sheet_at(x, y));
                    sample(
                        image,
                        (at.x - crop.x0) / crop.width(),
                        (crop.y1 - at.y) / crop.height(),
                    )
                });
                match (&page, colour) {
                    (_, Some(colour)) => out.put(x, y, colour),
                    // Outside the page image the paper shows.
                    (Some(_), None) => {}
                    (None, None) => out.put(x, y, MISSING),
                }
            }
        }
        for x in x0..x1 {
            out.put(x, y0, FRAME);
            out.put(x, y1.saturating_sub(1), FRAME);
        }
        for y in y0..y1 {
            out.put(x0, y, FRAME);
            out.put(x1.saturating_sub(1), y, FRAME);
        }
    }
    Some(out)
}

/// The pixel of `image` at the fractions `u`, `v` from its top left, over white.
fn sample(image: &Stored, u: f64, v: f64) -> Option<[u8; 3]> {
    if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (x, y) = (
        (u * f64::from(image.width)) as usize,
        (v * f64::from(image.height)) as usize,
    );
    let at = (y * image.width as usize + x) * 4;
    let [r, g, b, a] = image.rgba.get(at..at + 4)?.try_into().ok()?;
    let over = |c: u8| {
        #[allow(clippy::cast_possible_truncation)]
        let v = ((u16::from(c) * u16::from(a) + 255 * (255 - u16::from(a))) / 255) as u8;
        v
    };
    Some([over(r), over(g), over(b)])
}

/// Removes the thumbnail of `job`, if there is one.
pub fn remove(cache: &Path, job: &str) {
    let _ = fs::remove_file(path(cache, job));
}

/// Removes every thumbnail ("Clear list").
pub fn clear(cache: &Path) {
    let _ = fs::remove_dir_all(folder(cache));
}

/// Removes the thumbnails written longer than `days` ago; 0 keeps them (`cache_max_age_days`).
pub fn prune(cache: &Path, days: u32, now: SystemTime) {
    if days == 0 {
        return;
    }
    let limit = Duration::from_secs(u64::from(days) * 24 * 3600);
    let Ok(entries) = fs::read_dir(folder(cache)) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| now.duration_since(at).ok())
            .is_some_and(|age| age > limit);
        if old {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_16_hex_digits_of_the_path() {
        let cache = Path::new("/c");
        let at = path(cache, "/jobs/a.spork");
        assert_eq!(at.parent(), Some(folder(cache).as_path()));
        let name = at
            .file_stem()
            .expect("a name")
            .to_string_lossy()
            .into_owned();
        assert_eq!(name.len(), 16);
        assert!(name.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(at, path(cache, "/jobs/b.spork"));
    }

    #[test]
    fn a_png_comes_back_and_old_ones_are_pruned() {
        let dir = tempfile::tempdir().expect("a folder");
        let image = Thumbnail {
            width: 3,
            height: 2,
            rgba: vec![128; 24],
        };
        let at = path(dir.path(), "/a.spork");
        image.write(&at).expect("written");
        assert_eq!(Thumbnail::read(&at), Some(image));
        assert!(!at.with_extension("part").exists());
        let soon = SystemTime::now() + Duration::from_secs(3600);
        prune(dir.path(), 30, soon);
        assert!(at.is_file());
        prune(dir.path(), 0, soon + Duration::from_secs(400 * 24 * 3600));
        assert!(at.is_file());
        prune(dir.path(), 30, soon + Duration::from_secs(31 * 24 * 3600));
        assert!(!at.exists());
    }

    #[test]
    fn a_sample_over_white_keeps_the_colour_where_opaque() {
        let image = Stored {
            width: 2,
            height: 1,
            rgba: vec![10, 20, 30, 255, 0, 0, 0, 0],
        };
        assert_eq!(sample(&image, 0.1, 0.5), Some([10, 20, 30]));
        assert_eq!(sample(&image, 0.9, 0.5), Some([255, 255, 255]));
        assert_eq!(sample(&image, 1.0, 0.5), None);
    }
}
