// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the caches lie and how large they are (`docs/specs/ui/files.md` 10).

use std::fs;
use std::path::{Path, PathBuf};

use crate::texts::Texts;

/// The folder below the cache folder with the tile cache of the thumbnails of the panels.
pub const PANEL_TILES: &str = "panels";

/// The folders of the tiles below the cache folder `cache`: the one of the canvas and the one of
/// the thumbnails of the panels.
#[must_use]
pub fn tile_folders(cache: &Path) -> [PathBuf; 2] {
    [cache.join("tiles"), cache.join(PANEL_TILES).join("tiles")]
}

/// The folder of the session's analysis cache.
#[must_use]
pub fn analysis_folder(cache: &Path) -> PathBuf {
    cache.join("analysis")
}

/// Bytes of the files in `folder` and below; symbolic links are not followed, what cannot be
/// read counts nothing.
#[must_use]
pub fn size_of(folder: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(folder) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.metadata() {
            Ok(meta) if meta.is_dir() => size_of(&entry.path()),
            Ok(meta) if meta.is_file() => meta.len(),
            _ => 0,
        })
        .sum()
}

/// The sizes of the caches: tiles, analyses, thumbnails of the recent files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sizes {
    /// Tiles of the canvas and of the panels.
    pub tiles: u64,
    /// Analyses of the session.
    pub analysis: u64,
    /// Thumbnails of the recent files.
    pub recent: u64,
}

/// Measures the caches below `cache`; reads the file system, so not for the thread of the window.
#[must_use]
pub fn measure(cache: &Path) -> Sizes {
    Sizes {
        tiles: tile_folders(cache).iter().map(|f| size_of(f)).sum(),
        analysis: size_of(&analysis_folder(cache)),
        recent: size_of(&crate::shell::recent::folder(cache)),
    }
}

/// `bytes` in MB (10⁶ bytes): one decimal below 10 MB, else a whole number.
#[must_use]
pub fn megabytes(texts: &Texts, bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let mb = bytes as f64 / 1_000_000.0;
    if mb < 10.0 {
        let text = format!("{mb:.1}");
        if texts.lang() == spork_i18n::Lang::De {
            text.replace('.', ",")
        } else {
            text
        }
    } else {
        format!("{mb:.0}")
    }
}

#[cfg(test)]
mod tests {
    use spork_i18n::Lang;

    use super::*;

    #[test]
    fn megabytes_have_one_decimal_below_ten() {
        let (de, en) = (Texts::new(Lang::De), Texts::new(Lang::En));
        assert_eq!(megabytes(&en, 0), "0.0");
        assert_eq!(megabytes(&de, 1_250_000), "1,2");
        assert_eq!(megabytes(&en, 9_900_000), "9.9");
        assert_eq!(megabytes(&en, 10_400_000), "10");
        assert_eq!(megabytes(&de, 2_147_483_648), "2147");
    }

    #[test]
    fn the_size_counts_every_file_below_the_folder() {
        let dir = tempfile::tempdir().expect("a folder");
        let cache = dir.path();
        let [tiles, panel_tiles] = tile_folders(cache);
        for (folder, bytes) in [
            (tiles.join("ab/cd"), 3),
            (panel_tiles, 4),
            (analysis_folder(cache), 5),
            (crate::shell::recent::folder(cache), 6),
        ] {
            fs::create_dir_all(&folder).expect("made");
            fs::write(folder.join("x"), vec![0; bytes]).expect("written");
        }
        assert_eq!(
            measure(cache),
            Sizes {
                tiles: 7,
                analysis: 5,
                recent: 6
            }
        );
        assert_eq!(size_of(&cache.join("nothing")), 0);
    }
}
