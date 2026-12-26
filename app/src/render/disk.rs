// SPDX-License-Identifier: GPL-3.0-or-later

//! The disk cache of the tile service (spec `ui/canvas` 3.3 and 3.6).
//!
//! Every image is one zstd-compressed file `<cache>/tiles/<sha[0..2]>/<sha>/<page>-<level>-<col>-<row>.zst`
//! holding the width, the height and the RGBA pixels. The index `<cache>/tiles/index.json`
//! remembers when each file was used last; it is written on request and rebuilt from the files
//! when it is missing or of another protocol version. The oldest images are dropped when the
//! limit is passed; those not used for `cache_max_age_days` go at the start of the program
//! ([`prune`]). With the limit 0 the folder is deleted and nothing is written.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use super::key::{PROTOCOL_VERSION, Sha, TileKey};

/// zstd level: tiles are mostly flat colour, so the fastest level is good enough.
const LEVEL: i32 = 1;

/// Largest decompressed image the cache accepts (a tile or a whole level-2 page image).
const MAX_DECODED: u64 = 64 * 1024 * 1024;

/// Pixels read back from the disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes, straight alpha, top row first.
    pub rgba: Vec<u8>,
}

/// The image of `key` in the cache below `cache_dir`, read directly: no index is opened and
/// nothing is deleted, so a reader beside the tile service (the thumbnails of the recent files)
/// leaves its bookkeeping alone.
#[must_use]
pub fn read_stored(cache_dir: &Path, key: &TileKey) -> Option<Stored> {
    let path = cache_dir
        .join("tiles")
        .join(key.prefix())
        .join(key.source.as_str())
        .join(format!("{}.zst", key.file_stem()));
    read_image(&path)
}

#[derive(Debug, Serialize, Deserialize)]
struct IndexFile {
    protocol: u32,
    entries: Vec<IndexEntry>,
}

#[derive(Debug, Serialize, Deserialize)]
struct IndexEntry {
    sha: String,
    page: u32,
    level: u8,
    col: u32,
    row: u32,
    bytes: u64,
    used: u64,
}

#[derive(Debug)]
struct Meta {
    bytes: u64,
    /// Unix seconds of the last use.
    used: u64,
    /// Order of the last use in this run.
    tick: u64,
}

#[derive(Debug)]
struct State {
    entries: HashMap<TileKey, Meta>,
    bytes: u64,
    limit: u64,
    tick: u64,
    dirty: bool,
}

/// The cache on the disk. Shared between threads.
#[derive(Debug)]
pub struct DiskCache {
    root: PathBuf,
    state: Mutex<State>,
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl DiskCache {
    /// Opens the cache below `cache_dir` (the folder `tiles` is created in it) with a limit of
    /// `limit_bytes`; `0` switches the cache off and removes what it holds.
    ///
    /// A cache that cannot be read or written does not fail: it holds nothing.
    #[must_use]
    pub fn open(cache_dir: &Path, limit_bytes: u64) -> Self {
        let root = cache_dir.join("tiles");
        let cache = Self {
            root,
            state: Mutex::new(State {
                entries: HashMap::new(),
                bytes: 0,
                limit: limit_bytes,
                tick: 0,
                dirty: false,
            }),
        };
        if limit_bytes == 0 {
            let _ = fs::remove_dir_all(&cache.root);
            return cache;
        }
        let _ = fs::create_dir_all(&cache.root);
        cache.load();
        cache
    }

    /// Whether the cache is switched off.
    #[must_use]
    pub fn is_off(&self) -> bool {
        self.lock().limit == 0
    }

    /// Bytes on the disk.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.lock().bytes
    }

    /// Number of images.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lock().entries.len()
    }

    /// Whether the cache holds nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lock().entries.is_empty()
    }

    /// Whether `key` is on the disk.
    #[must_use]
    pub fn contains(&self, key: &TileKey) -> bool {
        self.lock().entries.contains_key(key)
    }

    /// Changes the limit and drops the oldest images above it; `0` empties and switches off.
    /// A cache that was off and is switched on reads what the folder holds, as one that is
    /// opened with a limit does.
    pub fn set_limit(&self, limit_bytes: u64) {
        let (was_off, doomed) = {
            let mut state = self.lock();
            let was_off = state.limit == 0;
            state.limit = limit_bytes;
            state.dirty = true;
            let doomed = if limit_bytes == 0 {
                state.bytes = 0;
                state.entries.drain().map(|(k, _)| k).collect()
            } else {
                Self::evict(&mut state, None)
            };
            (was_off, doomed)
        };
        for key in doomed {
            let _ = fs::remove_file(self.path(&key));
        }
        if limit_bytes == 0 {
            // Also what no entry knows of (the index, images written by another window).
            let _ = fs::remove_dir_all(&self.root);
        } else if was_off {
            let _ = fs::create_dir_all(&self.root);
            self.load();
        }
    }

    /// Reads the image of `key`. A file that is damaged is deleted and counts as missing.
    #[must_use]
    pub fn get(&self, key: &TileKey) -> Option<Stored> {
        if !self.contains(key) {
            return None;
        }
        let path = self.path(key);
        match read_image(&path) {
            Some(stored) => {
                let mut state = self.lock();
                state.tick += 1;
                let tick = state.tick;
                if let Some(meta) = state.entries.get_mut(key) {
                    meta.used = unix_now();
                    meta.tick = tick;
                    state.dirty = true;
                }
                Some(stored)
            }
            None => {
                self.forget(key);
                let _ = fs::remove_file(path);
                None
            }
        }
    }

    /// Writes the image of `key` and drops the oldest ones when the limit is passed. A failure
    /// to write is not an error: the image is just not cached.
    pub fn put(&self, key: &TileKey, width: u32, height: u32, rgba: &[u8]) {
        if self.is_off() || rgba.len() != width as usize * height as usize * 4 {
            return;
        }
        let mut raw = Vec::with_capacity(rgba.len() + 8);
        raw.extend_from_slice(&width.to_le_bytes());
        raw.extend_from_slice(&height.to_le_bytes());
        raw.extend_from_slice(rgba);
        let Ok(packed) = zstd::bulk::compress(&raw, LEVEL) else {
            return;
        };
        let path = self.path(key);
        if write_atomically(&path, &packed).is_err() {
            return;
        }
        let doomed = {
            let mut state = self.lock();
            // Switched off while the image was written.
            if state.limit == 0 {
                let _ = fs::remove_file(&path);
                return;
            }
            state.tick += 1;
            let meta = Meta {
                bytes: packed.len() as u64,
                used: unix_now(),
                tick: state.tick,
            };
            if let Some(old) = state.entries.insert(key.clone(), meta) {
                state.bytes -= old.bytes;
            }
            state.bytes += packed.len() as u64;
            state.dirty = true;
            Self::evict(&mut state, Some(key))
        };
        for old in doomed {
            let _ = fs::remove_file(self.path(&old));
        }
    }

    /// Deletes every image and the index.
    pub fn clear(&self) {
        {
            let mut state = self.lock();
            state.entries.clear();
            state.bytes = 0;
            state.dirty = false;
        }
        let _ = fs::remove_dir_all(&self.root);
        let _ = fs::create_dir_all(&self.root);
    }

    /// Writes the index when something changed since the last time.
    pub fn save_index(&self) {
        let file = {
            let mut state = self.lock();
            if !state.dirty || state.limit == 0 {
                return;
            }
            state.dirty = false;
            let mut entries: Vec<IndexEntry> = state
                .entries
                .iter()
                .map(|(key, meta)| IndexEntry {
                    sha: key.source.as_str().to_owned(),
                    page: key.page,
                    level: key.level,
                    col: key.col,
                    row: key.row,
                    bytes: meta.bytes,
                    used: meta.used,
                })
                .collect();
            entries.sort_by(|a, b| {
                (&a.sha, a.page, a.level, a.col, a.row)
                    .cmp(&(&b.sha, b.page, b.level, b.col, b.row))
            });
            IndexFile {
                protocol: PROTOCOL_VERSION,
                entries,
            }
        };
        if let Ok(json) = serde_json::to_vec(&file) {
            let _ = write_atomically(&self.root.join("index.json"), &json);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn forget(&self, key: &TileKey) {
        let mut state = self.lock();
        if let Some(meta) = state.entries.remove(key) {
            state.bytes -= meta.bytes;
            state.dirty = true;
        }
    }

    fn path(&self, key: &TileKey) -> PathBuf {
        self.root
            .join(key.prefix())
            .join(key.source.as_str())
            .join(format!("{}.zst", key.file_stem()))
    }

    /// Removes the least recently used entries until the limit holds, except `keep`; returns
    /// the keys whose files are to be deleted.
    fn evict(state: &mut State, keep: Option<&TileKey>) -> Vec<TileKey> {
        let mut doomed = Vec::new();
        if state.bytes <= state.limit {
            return doomed;
        }
        let mut order: Vec<(u64, TileKey)> = state
            .entries
            .iter()
            .filter(|(key, _)| Some(*key) != keep)
            .map(|(key, meta)| (meta.tick, key.clone()))
            .collect();
        order.sort();
        for (_, key) in order {
            if state.bytes <= state.limit {
                break;
            }
            if let Some(meta) = state.entries.remove(&key) {
                state.bytes -= meta.bytes;
                doomed.push(key);
            }
        }
        doomed
    }

    /// Reads the index (or the files when there is none).
    fn load(&self) {
        let index = fs::read(self.root.join("index.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<IndexFile>(&bytes).ok());
        // Whether the folders were walked already, so they are not walked a second time.
        let mut scanned = false;
        let mut found: Vec<(TileKey, u64, u64)> = match index {
            Some(file) if file.protocol == PROTOCOL_VERSION => file
                .entries
                .into_iter()
                .filter_map(|e| {
                    let key = TileKey::new(Sha::new(&e.sha)?, e.page, e.level, e.col, e.row);
                    Some((key, e.bytes, e.used))
                })
                .collect(),
            Some(_) => {
                // Pixels of another protocol version are not reused.
                let _ = fs::remove_dir_all(&self.root);
                let _ = fs::create_dir_all(&self.root);
                self.lock().dirty = true;
                return;
            }
            None => {
                scanned = true;
                self.scan()
            }
        };
        // Files the index does not know (written after it was saved, or after a crash) count
        // too, otherwise they would stay on the disk for ever. This holds for an index that
        // lists nothing as well: it is what is left after everything expired.
        if !scanned {
            let known: HashSet<TileKey> = found.iter().map(|(key, _, _)| key.clone()).collect();
            found.extend(
                self.scan()
                    .into_iter()
                    .filter(|(key, _, _)| !known.contains(key)),
            );
        }
        found.sort_by_key(|(_, _, used)| *used);
        let mut state = self.lock();
        for (key, bytes, used) in found {
            let path = self.path(&key);
            // A file that was deleted behind our back is not an entry.
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            let bytes = if bytes == 0 { meta.len() } else { bytes };
            state.tick += 1;
            let tick = state.tick;
            state.bytes += bytes;
            state.entries.insert(key, Meta { bytes, used, tick });
        }
        let evicted = Self::evict(&mut state, None);
        if !evicted.is_empty() {
            state.dirty = true;
        }
        let doomed: Vec<PathBuf> = evicted.iter().map(|k| self.path(k)).collect();
        drop(state);
        for path in doomed {
            let _ = fs::remove_file(path);
        }
    }

    /// Finds the images by walking the folders; the time of the last use is the modification
    /// time of the file.
    fn scan(&self) -> Vec<(TileKey, u64, u64)> {
        let mut found = Vec::new();
        let Ok(prefixes) = fs::read_dir(&self.root) else {
            return found;
        };
        for prefix in prefixes.flatten() {
            let Ok(sources) = fs::read_dir(prefix.path()) else {
                continue;
            };
            for source in sources.flatten() {
                let Some(sha) = source.file_name().to_str().and_then(Sha::new) else {
                    continue;
                };
                let Ok(files) = fs::read_dir(source.path()) else {
                    continue;
                };
                for file in files.flatten() {
                    let name = file.file_name();
                    let Some(stem) = name.to_str().and_then(|n| n.strip_suffix(".zst")) else {
                        continue;
                    };
                    let parts: Vec<&str> = stem.split('-').collect();
                    let [page, level, col, row] = parts.as_slice() else {
                        continue;
                    };
                    let (Ok(page), Ok(level), Ok(col), Ok(row)) = (
                        page.parse::<u32>(),
                        level.parse::<u8>(),
                        col.parse::<u32>(),
                        row.parse::<u32>(),
                    ) else {
                        continue;
                    };
                    let Ok(meta) = file.metadata() else { continue };
                    let used = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs());
                    found.push((
                        TileKey::new(sha.clone(), page, level, col, row),
                        meta.len(),
                        used,
                    ));
                }
            }
        }
        found
    }
}

/// Removes the images below `cache_dir` that were not used for more than `days` before `now`
/// (Unix seconds); `0` days keeps them. The last use is taken from the index, and for an image
/// the index does not know from the time of its file. What cannot be read or removed stays; a
/// tile service that is open treats a removed file as missing.
pub fn prune(cache_dir: &Path, days: u32, now: u64) {
    if days == 0 {
        return;
    }
    let cache = DiskCache {
        root: cache_dir.join("tiles"),
        state: Mutex::new(State {
            entries: HashMap::new(),
            bytes: 0,
            limit: 0,
            tick: 0,
            dirty: false,
        }),
    };
    let used: HashMap<TileKey, u64> = fs::read(cache.root.join("index.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<IndexFile>(&bytes).ok())
        .filter(|file| file.protocol == PROTOCOL_VERSION)
        .map(|file| {
            file.entries
                .into_iter()
                .filter_map(|e| {
                    let key = TileKey::new(Sha::new(&e.sha)?, e.page, e.level, e.col, e.row);
                    Some((key, e.used))
                })
                .collect()
        })
        .unwrap_or_default();
    let limit = u64::from(days) * 24 * 3600;
    for (key, _, written) in cache.scan() {
        let last = used.get(&key).copied().unwrap_or(written);
        if now.saturating_sub(last) > limit {
            let _ = fs::remove_file(cache.path(&key));
        }
    }
}

/// Writes next to the target and renames, so a reader never sees half a file.
fn write_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, bytes)?;
    fs::rename(&temporary, path).inspect_err(|_| {
        let _ = fs::remove_file(&temporary);
    })
}

fn read_image(path: &Path) -> Option<Stored> {
    let file = fs::File::open(path).ok()?;
    let mut decoder = zstd::stream::read::Decoder::new(file).ok()?;
    let mut raw = Vec::new();
    decoder
        .by_ref()
        .take(MAX_DECODED + 1)
        .read_to_end(&mut raw)
        .ok()?;
    if raw.len() < 8 || raw.len() as u64 > MAX_DECODED {
        return None;
    }
    let width = u32::from_le_bytes(raw[0..4].try_into().ok()?);
    let height = u32::from_le_bytes(raw[4..8].try_into().ok()?);
    let rgba = raw.split_off(8);
    (rgba.len() == width as usize * height as usize * 4).then_some(Stored {
        width,
        height,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    fn key(page: u32) -> TileKey {
        TileKey::new(Sha::new(&"ab".repeat(32)).expect("sha"), page, 3, 1, 2)
    }

    /// Noise that does not compress, `n` bytes.
    fn noise(seed: u64, n: usize) -> Vec<u8> {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x.to_le_bytes()[3]
            })
            .collect()
    }

    #[test]
    fn an_image_comes_back_as_it_went_in() {
        let dir = tempfile::tempdir().expect("dir");
        let cache = DiskCache::open(dir.path(), 8 * MB);
        let rgba = noise(1, 16 * 8 * 4);
        assert!(cache.get(&key(0)).is_none());
        cache.put(&key(0), 16, 8, &rgba);
        assert!(cache.contains(&key(0)));
        let stored = cache.get(&key(0)).expect("stored");
        assert_eq!((stored.width, stored.height), (16, 8));
        assert_eq!(stored.rgba, rgba);
        // The file is where the spec says, compressed.
        let sha = "ab".repeat(32);
        let file = dir.path().join("tiles/ab").join(&sha).join("0-3-1-2.zst");
        assert!(file.is_file(), "{}", file.display());
        // A flat tile is far smaller than its pixels.
        cache.put(&key(1), 512, 512, &vec![255; 512 * 512 * 4]);
        assert!(cache.bytes() < 20_000, "{}", cache.bytes());
    }

    #[test]
    fn the_limit_drops_the_images_used_longest_ago() {
        let dir = tempfile::tempdir().expect("dir");
        // 1 MB limit; noise of 300 000 bytes does not shrink, so three fit and four do not.
        let cache = DiskCache::open(dir.path(), MB);
        let image = |seed| noise(seed, 300_000);
        for page in 0..3 {
            cache.put(&key(page), 300, 250, &image(page.into()));
        }
        assert_eq!(cache.len(), 3);
        // Page 0 is read again, so page 1 is the oldest now.
        assert!(cache.get(&key(0)).is_some());
        cache.put(&key(3), 300, 250, &image(3));
        assert!(cache.bytes() <= MB, "{}", cache.bytes());
        assert!(cache.contains(&key(0)) && cache.contains(&key(3)));
        assert!(!cache.contains(&key(1)), "the oldest is gone");
        let sha = "ab".repeat(32);
        assert!(
            !dir.path()
                .join("tiles/ab")
                .join(&sha)
                .join("1-3-1-2.zst")
                .exists()
        );
        // The image just written stays even when it alone is over the limit.
        cache.put(&key(9), 700, 500, &noise(9, 700 * 500 * 4));
        assert!(cache.contains(&key(9)));
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn the_index_brings_the_images_back_in_the_next_run() {
        let dir = tempfile::tempdir().expect("dir");
        {
            let cache = DiskCache::open(dir.path(), 8 * MB);
            cache.put(&key(0), 4, 4, &noise(1, 64));
            cache.put(&key(1), 4, 4, &noise(2, 64));
            cache.save_index();
            assert!(dir.path().join("tiles/index.json").is_file());
        }
        let cache = DiskCache::open(dir.path(), 8 * MB);
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.get(&key(1)).expect("stored").rgba, noise(2, 64));
        // Without the index the files are found by walking the folders.
        fs::remove_file(dir.path().join("tiles/index.json")).expect("remove");
        let again = DiskCache::open(dir.path(), 8 * MB);
        assert_eq!(again.len(), 2);
        assert_eq!(again.bytes(), cache.bytes());
    }

    #[test]
    fn an_image_written_after_the_index_is_found_in_the_next_run() {
        let dir = tempfile::tempdir().expect("dir");
        let cache = DiskCache::open(dir.path(), 8 * MB);
        cache.put(&key(0), 4, 4, &noise(1, 64));
        cache.save_index();
        cache.put(&key(1), 4, 4, &noise(2, 64));
        drop(cache);
        let again = DiskCache::open(dir.path(), 8 * MB);
        assert!(again.contains(&key(0)) && again.contains(&key(1)));
        assert_eq!(again.get(&key(1)).expect("stored").rgba, noise(2, 64));
    }

    #[test]
    fn an_image_written_after_an_empty_index_is_found_in_the_next_run() {
        let dir = tempfile::tempdir().expect("dir");
        // What the cache leaves behind when everything in it was pruned and nothing was added
        // before the next index was saved.
        let first = DiskCache::open(dir.path(), 8 * MB);
        first.put(&key(0), 4, 4, &noise(1, 64));
        first.save_index();
        drop(first);
        prune(dir.path(), 30, unix_now() + 31 * 24 * 3600);
        let empty = DiskCache::open(dir.path(), 8 * MB);
        assert!(empty.is_empty());
        empty.put(&key(9), 4, 4, &noise(9, 64));
        empty.clear();
        empty.save_index();
        // An image arrives, then the process dies before the index is saved again.
        empty.put(&key(1), 4, 4, &noise(2, 64));
        drop(empty);
        let again = DiskCache::open(dir.path(), 8 * MB);
        assert!(again.contains(&key(1)));
        assert_eq!(again.get(&key(1)).expect("stored").rgba, noise(2, 64));
    }

    #[test]
    fn pruning_removes_what_was_not_used_for_the_given_days() {
        let dir = tempfile::tempdir().expect("dir");
        let cache = DiskCache::open(dir.path(), 8 * MB);
        cache.put(&key(0), 4, 4, &noise(1, 64));
        cache.save_index();
        // Not in the index: the time of the file counts.
        cache.put(&key(1), 4, 4, &noise(2, 64));
        drop(cache);
        let used = unix_now();
        let file = |page: u32| {
            dir.path()
                .join("tiles/ab")
                .join("ab".repeat(32))
                .join(format!("{page}-3-1-2.zst"))
        };
        // Opening does not prune.
        assert_eq!(DiskCache::open(dir.path(), 8 * MB).len(), 2);
        prune(dir.path(), 30, used + 29 * 24 * 3600);
        assert!(file(0).is_file() && file(1).is_file());
        prune(dir.path(), 0, used + 400 * 24 * 3600);
        assert!(file(0).is_file() && file(1).is_file());
        prune(dir.path(), 30, used + 31 * 24 * 3600);
        assert!(!file(0).exists() && !file(1).exists());
        assert!(DiskCache::open(dir.path(), 8 * MB).is_empty());
    }

    #[test]
    fn a_cache_switched_off_leaves_no_file() {
        let dir = tempfile::tempdir().expect("dir");
        let cache = DiskCache::open(dir.path(), 8 * MB);
        cache.put(&key(0), 4, 4, &noise(1, 64));
        cache.save_index();
        let off = DiskCache::open(dir.path(), 0);
        assert!(!dir.path().join("tiles").exists());
        off.put(&key(1), 4, 4, &noise(2, 64));
        assert!(!dir.path().join("tiles").exists());
    }

    #[test]
    fn pixels_of_another_protocol_version_are_not_reused() {
        let dir = tempfile::tempdir().expect("dir");
        let cache = DiskCache::open(dir.path(), 8 * MB);
        cache.put(&key(0), 4, 4, &noise(1, 64));
        cache.save_index();
        let path = dir.path().join("tiles/index.json");
        let text = fs::read_to_string(&path).expect("index");
        let old = text.replace(
            &format!("\"protocol\":{PROTOCOL_VERSION}"),
            &format!("\"protocol\":{}", PROTOCOL_VERSION - 1),
        );
        assert_ne!(text, old);
        fs::write(&path, old).expect("write");
        let reopened = DiskCache::open(dir.path(), 8 * MB);
        assert!(reopened.is_empty());
        assert!(!reopened.contains(&key(0)));
    }

    #[test]
    fn a_damaged_file_is_dropped_and_off_means_off() {
        let dir = tempfile::tempdir().expect("dir");
        let cache = DiskCache::open(dir.path(), 8 * MB);
        cache.put(&key(0), 4, 4, &noise(1, 64));
        let sha = "ab".repeat(32);
        let file = dir.path().join("tiles/ab").join(&sha).join("0-3-1-2.zst");
        fs::write(&file, b"not zstd").expect("damage");
        assert!(cache.get(&key(0)).is_none());
        assert!(cache.is_empty());
        assert!(!file.exists());
        // Pixels that do not match the size are refused before they are written.
        cache.put(&key(1), 4, 4, &[0; 10]);
        assert!(cache.is_empty());

        let off = DiskCache::open(dir.path(), 0);
        assert!(off.is_off());
        off.put(&key(2), 4, 4, &noise(3, 64));
        assert!(off.is_empty() && off.get(&key(2)).is_none());
        // Clearing removes everything.
        cache.put(&key(3), 4, 4, &noise(4, 64));
        cache.clear();
        assert!(cache.is_empty());
        assert!(!dir.path().join("tiles/ab").join(&sha).exists());
    }

    #[test]
    fn a_cache_that_was_off_finds_its_images_when_it_is_switched_on() {
        let dir = tempfile::tempdir().expect("dir");
        // Off from the start (the folder is deleted then), another window fills it later.
        let cache = DiskCache::open(dir.path(), 0);
        let first = DiskCache::open(dir.path(), 4 * MB);
        for page in 0..3 {
            first.put(&key(page), 300, 250, &noise(page.into(), 300_000));
        }
        first.save_index();
        let bytes = first.bytes();
        assert!(cache.is_off() && cache.is_empty());
        cache.set_limit(4 * MB);
        assert!(!cache.is_off());
        assert_eq!(cache.len(), 3);
        assert_eq!(cache.bytes(), bytes);
        assert!(cache.contains(&key(0)) && cache.contains(&key(2)));
        // What is put now counts against the limit with what was found: the oldest goes.
        cache.set_limit(bytes);
        cache.put(&key(9), 300, 250, &noise(9, 300_000));
        assert!(cache.contains(&key(9)) && !cache.contains(&key(0)));
        assert!(cache.len() <= 3, "{}", cache.len());
    }

    #[test]
    fn lowering_the_limit_drops_images_at_once() {
        let dir = tempfile::tempdir().expect("dir");
        let cache = DiskCache::open(dir.path(), 4 * MB);
        for page in 0..4 {
            cache.put(&key(page), 300, 250, &noise(page.into(), 300_000));
        }
        assert_eq!(cache.len(), 4);
        cache.set_limit(MB);
        assert!(cache.bytes() <= MB);
        assert!(!cache.contains(&key(0)) && cache.contains(&key(3)));
        cache.set_limit(0);
        assert!(cache.is_empty() && cache.is_off());
    }
}
