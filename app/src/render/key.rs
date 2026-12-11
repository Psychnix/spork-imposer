// SPDX-License-Identifier: GPL-3.0-or-later

//! Keys of the tile service (spec `ui/canvas` 3.3).

use std::sync::Arc;

/// The protocol version the cached pixels were rendered with; a worker of another version may
/// render differently, so the caches keep versions apart.
pub const PROTOCOL_VERSION: u32 = spork_render::PROTOCOL.version;

/// SHA-256 of a source file as 64 lower-case hex digits. Cheap to clone.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Sha(Arc<str>);

impl Sha {
    /// A checksum from its hex form; `None` when it is not 64 hex digits.
    #[must_use]
    pub fn new(hex: &str) -> Option<Self> {
        (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| Self(hex.to_ascii_lowercase().into()))
    }

    /// The hex digits.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One image of the cache: a whole page image or a tile of it.
///
/// The key does not hold the protocol version; the caches are emptied when it changes.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileKey {
    /// The source file.
    pub source: Sha,
    /// Page index from 0.
    pub page: u32,
    /// Level of detail (`render::level`).
    pub level: u8,
    /// Tile column; 0 for a whole page image.
    pub col: u32,
    /// Tile row; 0 for a whole page image.
    pub row: u32,
}

impl TileKey {
    /// The whole page image of `level` (levels 0 to 2) or the tile `(col, row)` above it.
    #[must_use]
    pub fn new(source: Sha, page: u32, level: u8, col: u32, row: u32) -> Self {
        Self {
            source,
            page,
            level,
            col,
            row,
        }
    }

    /// The file name below the folder of the source on the disk (`<page>-<level>-<col>-<row>`).
    #[must_use]
    pub fn file_stem(&self) -> String {
        format!("{}-{}-{}-{}", self.page, self.level, self.col, self.row)
    }

    /// The first two digits of the checksum, the name of the folder the sources are grouped in.
    #[must_use]
    pub fn prefix(&self) -> &str {
        &self.source.as_str()[..2]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checksum_is_64_hex_digits() {
        let hex = "ab".repeat(32);
        assert_eq!(Sha::new(&hex).expect("sha").as_str(), hex);
        assert_eq!(
            Sha::new(&"AB".repeat(32)).expect("upper case"),
            Sha::new(&hex).expect("sha")
        );
        assert!(Sha::new("abc").is_none());
        assert!(Sha::new(&"zz".repeat(32)).is_none());
    }

    #[test]
    fn the_key_changes_with_the_checksum_page_level_and_tile() {
        let a = Sha::new(&"ab".repeat(32)).expect("sha");
        let b = Sha::new(&"cd".repeat(32)).expect("sha");
        let key = TileKey::new(a.clone(), 3, 4, 5, 6);
        assert_eq!(key.file_stem(), "3-4-5-6");
        assert_eq!(key.prefix(), "ab");
        for other in [
            TileKey::new(b, 3, 4, 5, 6),
            TileKey::new(a.clone(), 4, 4, 5, 6),
            TileKey::new(a.clone(), 3, 5, 5, 6),
            TileKey::new(a.clone(), 3, 4, 6, 6),
            TileKey::new(a, 3, 4, 5, 7),
        ] {
            assert_ne!(key, other);
        }
    }
}
