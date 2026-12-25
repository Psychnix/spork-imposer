// SPDX-License-Identifier: GPL-3.0-or-later

//! Job packages (`.sporkpack`, spec `session-rpc` 10b and `ui/files.md` 5): writing a job with
//! its files and presets into one ZIP file, and reading such a file safely.
//!
//! The bytes of a package depend only on what goes into it: the order of the entries, their
//! times, modes and compression are fixed.
//!
//! A package comes from someone else. [`check_archive`] looks at the whole directory of an
//! archive before anything is written, and [`CheckedArchive::extract`] counts the bytes it
//! really reads.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use spork_model::library::JobTemplate;
use spork_model::marks::{MarkDef, MarkDefRef, MarkKind};
use spork_model::{
    Asset, AssetFile, AssetId, AssetKind, AssetRef, Job, load_asset, load_job, load_template,
    to_file_string,
};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter};

use crate::document::SessionError;
use crate::rpc::{MissingFiles, RpcError};
use crate::session::{data_file, source_file};
use crate::tasks::{Cancel, task_error};

/// Most entries of an archive that is read.
pub const MAX_ENTRIES: usize = 100_000;
/// Most an entry may grow when it is unpacked.
pub const MAX_RATIO: u64 = 1_000;

const FORMAT: &str = "sporkpack";
const VERSION: u32 = 1;
const MANIFEST: &str = "manifest.json";
const JOB: &str = "job.spork";
const STEP: &str = "task-step-pack";
const CHUNK: usize = 1 << 20;
/// Most a manifest, job or preset of a package may hold; they are read into memory.
const MAX_JSON: u64 = 256 << 20;
/// Deflate level of the JSON entries.
const LEVEL: i64 = 6;

/// What a package brought with it, in the answer to `open`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackOpened {
    /// Folder the package was unpacked into.
    pub dir: String,
    /// The presets it brought, for `import_asset`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub presets: Vec<PackPreset>,
    /// Entries of the archive that the manifest does not name; they were not unpacked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
}

/// A preset of an unpacked package.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackPreset {
    /// Its asset file.
    pub file: String,
    /// Kind and id.
    pub reference: AssetRef,
}

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    format: String,
    version: u32,
    app: String,
    job: String,
    files: Vec<ManifestFile>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ManifestFile {
    path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<u64>,
    role: Role,
    #[serde(rename = "ref")]
    reference: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    missing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Role {
    Source,
    Data,
    Mark,
    Library,
}

/// Whether a path names a package.
#[must_use]
pub fn is_pack(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(FORMAT))
}

fn io_at(path: &Path) -> impl Fn(io::Error) -> SessionError + '_ {
    move |source| SessionError::Io {
        path: path.to_path_buf(),
        source,
    }
}

fn invalid(reason: impl Into<String>) -> SessionError {
    SessionError::PackInvalid(reason.into())
}

/// `path` with `.part` appended.
fn part_of(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

/// The name of the kind of a preset, as in JSON.
fn kind_name(kind: AssetKind) -> &'static str {
    match kind {
        AssetKind::Press => "press",
        AssetKind::Paper => "paper",
        AssetKind::SheetFormat => "sheet_format",
        AssetKind::FoldScheme => "fold_scheme",
        AssetKind::MarkDef => "mark_def",
        AssetKind::MarkSet => "mark_set",
        AssetKind::OutputProfile => "output_profile",
    }
}

// ---------------------------------------------------------------------------------------------
// Paths of mark files.

/// Calls `f` with the file of an image or PDF mark.
fn def_path(
    def: &mut MarkDef,
    reference: &str,
    f: &mut dyn FnMut(&mut String, &str) -> Result<(), SessionError>,
) -> Result<(), SessionError> {
    match &mut def.kind {
        MarkKind::Image { path, .. } if !path.is_empty() => f(path, reference),
        MarkKind::PdfMark { source, .. } if !source.is_empty() => f(source, reference),
        _ => Ok(()),
    }
}

/// Calls `f` with every mark file of a preset.
fn asset_paths(
    asset: &mut Asset,
    prefix: &str,
    f: &mut dyn FnMut(&mut String, &str) -> Result<(), SessionError>,
) -> Result<(), SessionError> {
    match asset {
        Asset::MarkDef(def) => def_path(def, prefix, f),
        Asset::MarkSet(set) => {
            for (k, mark) in set.marks.iter_mut().enumerate() {
                if let MarkDefRef::Inline { def } = mark {
                    def_path(def, &format!("{prefix}/marks/{k}"), f)?;
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Calls `f` with every mark file of a job: the marks of its layouts, what they override, and
/// the embedded presets.
fn job_paths(
    job: &mut Job,
    f: &mut dyn FnMut(&mut String, &str) -> Result<(), SessionError>,
) -> Result<(), SessionError> {
    for (i, layout) in job.layouts.iter_mut().enumerate() {
        for (j, mark) in layout.marks.iter_mut().enumerate() {
            let reference = format!("/layouts/{i}/marks/{j}");
            if let MarkDefRef::Inline { def } = &mut mark.def {
                def_path(def, &reference, f)?;
            }
            if let Some(kind) = mark.overrides.get_mut("kind") {
                for field in ["path", "source"] {
                    if let Some(serde_json::Value::String(path)) = kind.get_mut(field)
                        && !path.is_empty()
                    {
                        f(path, &reference)?;
                    }
                }
            }
        }
    }
    for (id, def) in &mut job.overrides.mark_defs {
        def_path(def, &format!("/library/mark_def/{id}"), f)?;
    }
    for (id, set) in &mut job.overrides.mark_sets {
        for (k, mark) in set.marks.iter_mut().enumerate() {
            if let MarkDefRef::Inline { def } = mark {
                def_path(def, &format!("/library/mark_set/{id}/marks/{k}"), f)?;
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Writing.

/// A file of the package.
struct Planned {
    name: String,
    file: PathBuf,
    role: Role,
    reference: String,
}

/// The names given out so far.
#[derive(Default)]
struct Names {
    /// Package path by folder and resolved file: a file used in two roles goes into both
    /// folders, since the reader keeps each role to its own folder.
    by_file: BTreeMap<(String, PathBuf), String>,
    /// Package paths in lower case: the receiver's disk may not tell the cases apart.
    taken: BTreeSet<String>,
    files: Vec<Planned>,
}

impl Names {
    /// The package path of `file`; the same file is packed once per folder.
    fn add(
        &mut self,
        folder: &str,
        written: &str,
        file: PathBuf,
        role: Role,
        reference: &str,
    ) -> String {
        let key = (
            folder.to_owned(),
            fs::canonicalize(&file).unwrap_or_else(|_| file.clone()),
        );
        if let Some(name) = self.by_file.get(&key) {
            return name.clone();
        }
        // A path from another system may use either separator.
        let base = written.rsplit(['/', '\\']).next().unwrap_or_default();
        let base = safe_name(base);
        let (stem, ext) = split_name(&base);
        let mut name = format!("{folder}/{base}");
        let mut n = 2;
        while !self.taken.insert(name.to_lowercase()) {
            name = format!("{folder}/{stem}-{n}{ext}");
            n += 1;
        }
        self.by_file.insert(key, name.clone());
        self.files.push(Planned {
            name: name.clone(),
            file,
            role,
            reference: reference.to_owned(),
        });
        name
    }
}

/// The package path of a preset: IDs that clean to the same file name (`custom`, `custom.`)
/// get `-2`, `-3` …; the ID itself stays in the preset and in the manifest.
fn library_name(taken: &mut BTreeSet<String>, kind: &str, id: &str) -> String {
    let base = safe_name(id);
    let mut name = format!("library/{kind}/{base}.json");
    let mut n = 2;
    while !taken.insert(name.to_lowercase()) {
        name = format!("library/{kind}/{base}-{n}.json");
        n += 1;
    }
    name
}

/// Stem and extension (with its dot) of a file name.
fn split_name(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(at) if at > 0 => name.split_at(at),
        _ => (name, ""),
    }
}

/// A file name every system can write: what the reader refuses is replaced.
fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "\\/:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut cleaned = cleaned.trim_end_matches(['.', ' ']).to_owned();
    if cleaned.is_empty() {
        "file".clone_into(&mut cleaned);
    }
    if is_reserved(&cleaned) {
        cleaned.insert(0, '_');
    }
    // Room for a number behind the name.
    const MOST: usize = 240;
    if cleaned.len() > MOST {
        let (stem, ext) = split_name(&cleaned);
        let ext = if ext.len() > 32 { "" } else { ext };
        let mut end = MOST - ext.len();
        while !stem.is_char_boundary(end.min(stem.len())) {
            end -= 1;
        }
        cleaned = format!("{}{ext}", &stem[..end.min(stem.len())]);
    }
    cleaned
}

/// Whether Windows keeps this name for a device, with or without an extension.
fn is_reserved(component: &str) -> bool {
    let stem = component
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}

/// The mark file as the export finds it: as written, and if that is relative, next to the job.
fn mark_file(path: &str, base: Option<&Path>) -> PathBuf {
    let written = PathBuf::from(path);
    if written.is_relative()
        && let Some(base) = base
    {
        let beside = base.join(&written);
        if beside.exists() {
            return beside;
        }
    }
    written
}

fn cancelled() -> RpcError {
    task_error("cancelled", "the task was cancelled")
}

fn failed(error: &SessionError) -> RpcError {
    let mut out = task_error(error.code(), error.to_string());
    if let SessionError::SourceMissing(files) = error {
        out.missing = Some(Box::new(MissingFiles(files.clone())));
    }
    out
}

/// Reads `from` to its end in chunks and passes them to `to`; answers size and SHA-256.
fn copy_hashed(
    from: &mut dyn Read,
    mut to: impl FnMut(&[u8]) -> io::Result<()>,
    mut step: impl FnMut(u64),
    cancel: &Cancel,
) -> Result<(u64, String), Option<io::Error>> {
    let mut hash = Sha256::new();
    let mut size = 0;
    let mut chunk = vec![0; CHUNK];
    loop {
        if cancel.is_cancelled() {
            return Err(None);
        }
        let read = from.read(&mut chunk).map_err(Some)?;
        if read == 0 {
            break;
        }
        hash.update(&chunk[..read]);
        to(&chunk[..read]).map_err(Some)?;
        size += read as u64;
        step(read as u64);
    }
    Ok((size, hex(&hash.finalize())))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn options(method: CompressionMethod, size: u64) -> SimpleFileOptions {
    let options = SimpleFileOptions::default()
        .compression_method(method)
        .last_modified_time(DateTime::default())
        .unix_permissions(0o644)
        .large_file(size >= u64::from(u32::MAX));
    if method == CompressionMethod::Deflated {
        options.compression_level(Some(LEVEL))
    } else {
        options
    }
}

/// What the entries of a package hold, in their order behind manifest and job.
enum Body {
    File(PathBuf, u64, String),
    Json(Vec<u8>),
}

/// Writes the package of `job` to `target`: into `<target>.part`, renamed at the end. `base`
/// is the folder of the job file.
pub(crate) fn write(
    mut job: Job,
    base: Option<&Path>,
    target: &Path,
    allow_missing: bool,
    progress: &mut dyn FnMut(u64, u64, &'static str),
    cancel: &Cancel,
) -> Result<(), RpcError> {
    let mut names = Names::default();
    for source in &mut job.sources {
        let file = source_file(source, base);
        let name = names.add(
            "sources",
            &file.display().to_string(),
            file.clone(),
            Role::Source,
            &source.id.to_string(),
        );
        source.path_abs.clone_from(&name);
        source.path_rel = Some(name);
    }
    if let Some(data) = &mut job.data {
        let file = data_file(data, base);
        let name = names.add(
            "data",
            &file.display().to_string(),
            file.clone(),
            Role::Data,
            "data",
        );
        data.path_abs.clone_from(&name);
        data.path_rel = Some(name);
    }
    job_paths(&mut job, &mut |path, reference| {
        let file = mark_file(path, base);
        *path = names.add("marks", path, file, Role::Mark, reference);
        Ok(())
    })
    .map_err(|e| failed(&e))?;

    let mut planned = names.files;
    let missing: Vec<String> = planned
        .iter()
        .filter(|p| !p.file.is_file())
        .map(|p| p.file.display().to_string())
        .collect();
    if !missing.is_empty() && !allow_missing {
        return Err(failed(&SessionError::SourceMissing(missing)));
    }

    // Sizes first, for the progress: half of it is hashing, half is writing.
    let total: u64 = planned
        .iter()
        .filter_map(|p| fs::metadata(&p.file).ok())
        .filter(fs::Metadata::is_file)
        .map(|m| m.len())
        .sum();
    let mut done = 0;
    let mut step = |n: u64| {
        done += n;
        progress((done / 2).min(total), total, STEP);
    };
    step(0);

    let mut entries: Vec<(String, Body)> = Vec::new();
    let mut files = Vec::new();
    for planned in planned.drain(..) {
        let mut listed = ManifestFile {
            path: planned.name.clone(),
            sha256: None,
            size: None,
            role: planned.role,
            reference: planned.reference,
            missing: true,
        };
        if planned.file.is_file() {
            let io = |e| failed(&io_at(&planned.file)(e));
            let mut from = File::open(&planned.file).map_err(io)?;
            let (size, sha) = copy_hashed(&mut from, |_| Ok(()), &mut step, cancel)
                .map_err(|e| e.map_or_else(cancelled, io))?;
            listed.sha256 = Some(sha.clone());
            listed.size = Some(size);
            listed.missing = false;
            entries.push((planned.name, Body::File(planned.file, size, sha)));
        }
        files.push(listed);
    }
    let mut library = BTreeSet::new();
    for reference in job.overrides.refs() {
        let Some(asset) = job.overrides.get(&reference) else {
            continue;
        };
        let kind = kind_name(reference.kind);
        let name = library_name(&mut library, kind, reference.id.as_str());
        let bytes = to_file_string(&AssetFile::new(asset)).into_bytes();
        files.push(ManifestFile {
            path: name.clone(),
            sha256: Some(sha256(&bytes)),
            size: Some(bytes.len() as u64),
            role: Role::Library,
            reference: format!("{kind}/{}", reference.id),
            missing: false,
        });
        entries.push((name, Body::Json(bytes)));
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let manifest = to_file_string(&Manifest {
        format: FORMAT.to_owned(),
        version: VERSION,
        app: env!("CARGO_PKG_VERSION").to_owned(),
        job: JOB.to_owned(),
        files,
    });
    let job = to_file_string(&job);
    let mut all = vec![
        (MANIFEST.to_owned(), Body::Json(manifest.into_bytes())),
        (JOB.to_owned(), Body::Json(job.into_bytes())),
    ];
    all.append(&mut entries);

    let (part, out) = fresh_part(target).map_err(|e| failed(&io_at(target)(e)))?;
    let result = write_zip(&part, out, all, &mut step, cancel).and_then(|()| {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        fs::rename(&part, target).map_err(|e| failed(&io_at(target)(e)))
    });
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

/// A temporary file next to `target` that this writer alone owns: `<target>.part`, or
/// `<target>.2.part` … when another task writes the same target at the same time.
fn fresh_part(target: &Path) -> io::Result<(PathBuf, File)> {
    let mut n = 1_u32;
    loop {
        let part = if n == 1 {
            part_of(target)
        } else {
            let mut name = target.as_os_str().to_owned();
            name.push(format!(".{n}.part"));
            PathBuf::from(name)
        };
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part)
        {
            Ok(file) => return Ok((part, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && n < 1000 => n += 1,
            Err(e) => return Err(e),
        }
    }
}

fn write_zip(
    part: &Path,
    out: File,
    entries: Vec<(String, Body)>,
    step: &mut dyn FnMut(u64),
    cancel: &Cancel,
) -> Result<(), RpcError> {
    let io = |e| failed(&io_at(part)(e));
    let zip_io = |e: zip::result::ZipError| io(io::Error::other(e));
    let mut zip = ZipWriter::new(out);
    for (name, body) in entries {
        match body {
            Body::Json(bytes) => {
                let options = options(CompressionMethod::Deflated, bytes.len() as u64);
                zip.start_file(name, options).map_err(zip_io)?;
                zip.write_all(&bytes).map_err(io)?;
            }
            Body::File(file, size, sha) => {
                zip.start_file(name, options(CompressionMethod::Stored, size))
                    .map_err(zip_io)?;
                let mut from = File::open(&file).map_err(|e| failed(&io_at(&file)(e)))?;
                let written =
                    copy_hashed(&mut from, |chunk| zip.write_all(chunk), &mut *step, cancel)
                        .map_err(|e| e.map_or_else(cancelled, io))?;
                if written != (size, sha) {
                    return Err(task_error(
                        "task-failed",
                        format!("{} changed while it was packed", file.display()),
                    ));
                }
            }
        }
    }
    let file = zip.finish().map_err(zip_io)?;
    file.sync_all().map_err(io)
}

// ---------------------------------------------------------------------------------------------
// Reading.

/// An entry of a checked archive.
#[derive(Clone, Copy, Debug)]
pub struct ArchiveEntry {
    index: usize,
    /// Size the directory of the archive names.
    pub size: u64,
    compressed: u64,
    /// A folder.
    pub is_dir: bool,
}

/// An archive whose directory passed the rules of `ui/files.md` 5.3.
#[derive(Debug)]
pub struct CheckedArchive {
    archive: ZipArchive<File>,
    entries: BTreeMap<String, ArchiveEntry>,
}

/// Whether `name` may be unpacked: relative, `/` only, no `.` or `..`, nothing a system reads
/// as a drive, a device or another folder.
///
/// # Errors
/// With the rule the name breaks.
pub fn check_name(name: &str) -> Result<(), String> {
    let bad = |why: &str| Err(format!("{name:?}: {why}"));
    if name.is_empty() || name.contains('\0') {
        return bad("no name");
    }
    if name.contains('\\') {
        return bad("a backslash");
    }
    if name.starts_with('/') {
        return bad("an absolute path");
    }
    for component in name.split('/') {
        // Windows drops dots and spaces at the end of a name.
        if component.trim_end_matches(['.', ' ']).is_empty() {
            return bad("an empty, `.` or `..` component");
        }
        // A drive letter replaces the folder a path is joined to; other colons name streams.
        if component.contains(':') {
            return bad("a drive letter or a colon");
        }
        if component.len() > 255 {
            return bad("a component longer than 255 bytes");
        }
        if is_reserved(component) {
            return bad("a reserved name");
        }
    }
    Ok(())
}

/// Opens a ZIP file and checks its whole directory: names, no links or devices, at most
/// [`MAX_ENTRIES`] entries. Nothing is unpacked.
///
/// # Errors
/// `io` when the file cannot be read, `pack-invalid` for everything else.
pub fn check_archive(path: &Path) -> Result<CheckedArchive, SessionError> {
    let file = File::open(path).map_err(io_at(path))?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| invalid(format!("not a ZIP archive: {e}")))?;
    if archive.len() > MAX_ENTRIES {
        return Err(invalid("more than 100000 entries"));
    }
    let mut entries = BTreeMap::new();
    for index in 0..archive.len() {
        let entry = archive
            .by_index_raw(index)
            .map_err(|e| invalid(e.to_string()))?;
        let name = std::str::from_utf8(entry.name_raw())
            .map_err(|_| invalid("a name that is not UTF-8"))?;
        let is_dir = name.ends_with('/');
        check_name(name.strip_suffix('/').unwrap_or(name)).map_err(invalid)?;
        // The type bits of a Unix mode: none, a file or a folder.
        let kind = entry.unix_mode().unwrap_or(0) & 0o170_000;
        if !matches!(kind, 0 | 0o100_000 | 0o040_000) {
            return Err(invalid(format!("{name:?} is a link or a device")));
        }
        let known = ArchiveEntry {
            index,
            size: entry.size(),
            compressed: entry.compressed_size(),
            is_dir,
        };
        if entries.insert(name.to_owned(), known).is_some() {
            return Err(invalid(format!("{name:?} is there twice")));
        }
    }
    Ok(CheckedArchive { archive, entries })
}

impl CheckedArchive {
    /// The entries by name.
    #[must_use]
    pub fn entries(&self) -> &BTreeMap<String, ArchiveEntry> {
        &self.entries
    }

    /// Unpacks an entry into `to`, counting the bytes that are really read. More than `most`,
    /// or more than [`MAX_RATIO`] times the compressed size, stops it. Answers size and
    /// SHA-256.
    ///
    /// # Errors
    /// `pack-invalid` for a missing or damaged entry or one that is too large, `io` when
    /// writing fails.
    pub fn extract(
        &mut self,
        name: &str,
        most: u64,
        to: &mut dyn Write,
        path: &Path,
    ) -> Result<(u64, String), SessionError> {
        let entry = *self
            .entries
            .get(name)
            .filter(|e| !e.is_dir)
            .ok_or_else(|| invalid(format!("{name:?} is not in the archive")))?;
        let most = most.min(entry.compressed.saturating_mul(MAX_RATIO));
        let damaged = |e: &dyn std::fmt::Display| invalid(format!("{name:?}: {e}"));
        let mut from = self
            .archive
            .by_index(entry.index)
            .map_err(|e| damaged(&e))?;
        let mut hash = Sha256::new();
        let mut size = 0_u64;
        let mut chunk = vec![0; CHUNK];
        loop {
            let read = from.read(&mut chunk).map_err(|e| damaged(&e))?;
            if read == 0 {
                break;
            }
            size += read as u64;
            if size > most {
                return Err(invalid(format!("{name:?} is larger than it says")));
            }
            hash.update(&chunk[..read]);
            to.write_all(&chunk[..read]).map_err(io_at(path))?;
        }
        Ok((size, hex(&hash.finalize())))
    }

    fn read(&mut self, name: &str) -> Result<String, SessionError> {
        let mut bytes = Vec::new();
        self.extract(name, MAX_JSON, &mut bytes, Path::new(name))?;
        String::from_utf8(bytes).map_err(|_| invalid(format!("{name:?} is not text")))
    }
}

/// The manifest, checked against the rules of the format and the archive.
fn manifest(archive: &mut CheckedArchive) -> Result<Manifest, SessionError> {
    let manifest: Manifest = serde_json::from_str(&archive.read(MANIFEST)?)
        .map_err(|e| invalid(format!("manifest.json: {e}")))?;
    if manifest.format != FORMAT || manifest.version != VERSION {
        return Err(invalid("not a package of version 1"));
    }
    if manifest.job != JOB || !archive.entries.get(JOB).is_some_and(|e| !e.is_dir) {
        return Err(invalid("job.spork is missing"));
    }
    let mut seen: BTreeSet<String> = [MANIFEST.to_owned(), JOB.to_owned()].into();
    for file in &manifest.files {
        check_name(&file.path).map_err(invalid)?;
        if !seen.insert(file.path.to_lowercase()) {
            return Err(invalid(format!("{:?} is listed twice", file.path)));
        }
        if file.missing {
            continue;
        }
        // Presets are read whole into memory: the same bound as the job.
        if file.role == Role::Library && file.size.is_some_and(|size| size > MAX_JSON) {
            return Err(invalid(format!(
                "{:?} is too large for a preset",
                file.path
            )));
        }
        if file.sha256.is_none() || file.size.is_none() {
            return Err(invalid(format!("{:?} has no checksum or size", file.path)));
        }
        if !archive.entries.get(&file.path).is_some_and(|e| !e.is_dir) {
            return Err(invalid(format!("{:?} is not in the archive", file.path)));
        }
    }
    // No file may be the folder of another one.
    for path in &seen {
        let mut parent = path.as_str();
        while let Some((up, _)) = parent.rsplit_once('/') {
            if seen.contains(up) {
                return Err(invalid(format!("{up:?} is a file and a folder")));
            }
            parent = up;
        }
    }
    Ok(manifest)
}

/// An unpacked package.
pub(crate) struct Unpacked {
    /// The job file.
    pub job: PathBuf,
    pub opened: PackOpened,
}

fn is_free(dir: &Path) -> bool {
    match fs::symlink_metadata(dir) {
        Err(e) => e.kind() == io::ErrorKind::NotFound,
        Ok(meta) => meta.is_dir() && fs::read_dir(dir).is_ok_and(|mut d| d.next().is_none()),
    }
}

/// The folder a package goes to.
fn target_of(pack: &Path, unpack_to: Option<&Path>) -> Result<PathBuf, SessionError> {
    if let Some(dir) = unpack_to {
        let dir = std::path::absolute(dir).map_err(io_at(dir))?;
        if !is_free(&dir) {
            return Err(io_at(&dir)(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "the folder is not empty",
            )));
        }
        return Ok(dir);
    }
    let parent = pack.parent().unwrap_or(Path::new("."));
    let name = pack
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut target = parent.join(&name);
    let mut n = 2;
    while !is_free(&target) || fs::symlink_metadata(part_of(&target)).is_ok() {
        target = parent.join(format!("{name} ({n})"));
        n += 1;
    }
    Ok(target)
}

/// Checks a package, unpacks it and writes the paths of its new place into its job and
/// presets. Nothing stays behind when it fails.
pub(crate) fn open(pack: &Path, unpack_to: Option<&Path>) -> Result<Unpacked, SessionError> {
    let mut archive = check_archive(pack)?;
    let manifest = manifest(&mut archive)?;
    let target = target_of(pack, unpack_to)?;
    let part = part_of(&target);
    fs::create_dir_all(part.parent().unwrap_or(Path::new("."))).map_err(io_at(&part))?;
    // Fails for a folder that is there: it is not ours to fill or to remove.
    fs::create_dir(&part).map_err(io_at(&part))?;
    let result = unpack(&mut archive, &manifest, &part, &target);
    let result = result.and_then(|mut opened| {
        // An empty folder may be in the way.
        if target.is_dir() {
            fs::remove_dir(&target).map_err(io_at(&target))?;
        }
        fs::rename(&part, &target).map_err(io_at(&target))?;
        opened.dir = target.display().to_string();
        Ok(Unpacked {
            job: target.join(JOB),
            opened,
        })
    });
    if result.is_err() {
        let _ = fs::remove_dir_all(&part);
    }
    result
}

/// The file of `name` in the folder `root`, with its parent folders made.
fn place(root: &Path, name: &str) -> Result<PathBuf, SessionError> {
    let path = name.split('/').fold(root.to_path_buf(), |p, c| p.join(c));
    let parent = path.parent().unwrap_or(root);
    fs::create_dir_all(parent).map_err(io_at(parent))?;
    let real = fs::canonicalize(parent).map_err(io_at(parent))?;
    if !real.starts_with(root) {
        return Err(invalid(format!("{name:?} leaves the folder")));
    }
    Ok(path)
}

fn create(path: &Path) -> Result<File, SessionError> {
    File::options()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io_at(path))
}

/// The path in the new place of a path in the package.
fn moved(path: &str, folder: &str, target: &Path) -> Result<String, SessionError> {
    check_name(path).map_err(invalid)?;
    if path
        .split_once('/')
        .is_none_or(|(first, _)| first != folder)
    {
        return Err(invalid(format!("{path:?} does not lie in {folder}/")));
    }
    Ok(path
        .split('/')
        .fold(target.to_path_buf(), |p, c| p.join(c))
        .display()
        .to_string())
}

fn unpack(
    archive: &mut CheckedArchive,
    manifest: &Manifest,
    part: &Path,
    target: &Path,
) -> Result<PackOpened, SessionError> {
    let root = fs::canonicalize(part).map_err(io_at(part))?;
    for file in &manifest.files {
        let (false, Some(size), Some(sha)) = (file.missing, file.size, &file.sha256) else {
            continue;
        };
        let path = place(&root, &file.path)?;
        let mut to = create(&path)?;
        let written = archive.extract(&file.path, size, &mut to, &path)?;
        if written.0 != size || !written.1.eq_ignore_ascii_case(sha) {
            return Err(invalid(format!("{:?} does not match", file.path)));
        }
    }

    let text = archive.read(JOB)?;
    let mut job = load_job(&text)
        .map_err(|e| invalid(format!("job.spork: {e}")))?
        .doc;
    for source in &mut job.sources {
        let rel = source.path_rel.as_deref().unwrap_or_default();
        source.path_abs = moved(rel, "sources", target)?;
    }
    if let Some(data) = &mut job.data {
        let rel = data.path_rel.as_deref().unwrap_or_default();
        data.path_abs = moved(rel, "data", target)?;
    }
    let mut marks = |path: &mut String, _: &str| {
        *path = moved(path, "marks", target)?;
        Ok(())
    };
    job_paths(&mut job, &mut marks)?;
    let path = place(&root, JOB)?;
    create(&path)?
        .write_all(to_file_string(&job).as_bytes())
        .map_err(io_at(&path))?;

    let mut presets = Vec::new();
    for file in &manifest.files {
        if file.role != Role::Library || file.missing {
            continue;
        }
        let path = place(&root, &file.path)?;
        let text = fs::read_to_string(&path).map_err(io_at(&path))?;
        let mut asset = load_asset(&text)
            .map_err(|e| invalid(format!("{}: {e}", file.path)))?
            .doc
            .asset;
        asset_paths(&mut asset, "", &mut marks)?;
        let reference = asset.asset_ref();
        fs::write(&path, to_file_string(&AssetFile::new(asset))).map_err(io_at(&path))?;
        presets.push(PackPreset {
            file: file
                .path
                .split('/')
                .fold(target.to_path_buf(), |p, c| p.join(c))
                .display()
                .to_string(),
            reference,
        });
    }

    let listed: BTreeSet<&str> = manifest.files.iter().map(|f| f.path.as_str()).collect();
    let skipped = archive
        .entries
        .keys()
        .filter(|name| *name != MANIFEST && *name != JOB && !listed.contains(name.as_str()))
        .cloned()
        .collect();
    Ok(PackOpened {
        dir: String::new(),
        presets,
        skipped,
    })
}

// ---------------------------------------------------------------------------------------------
// Single asset files (`import_asset`, `export_asset`).

/// The content of an asset file.
pub(crate) enum ImportedFile {
    Asset(Box<Asset>),
    Template(Box<JobTemplate>),
}

/// Reads and checks an asset file as loading the library does.
pub(crate) fn read_asset_file(file: &Path) -> Result<ImportedFile, SessionError> {
    let meta = fs::metadata(file).map_err(io_at(file))?;
    if meta.len() > MAX_JSON {
        return Err(io_at(file)(io::Error::other("the file is too large")));
    }
    let text = fs::read_to_string(file).map_err(io_at(file))?;
    let template = file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("spork-template"));
    Ok(if template {
        ImportedFile::Template(Box::new(load_template(&text)?.doc))
    } else {
        ImportedFile::Asset(Box::new(load_asset(&text)?.doc.asset))
    })
}

/// Gives an asset another id.
pub(crate) fn set_asset_id(asset: &mut Asset, id: AssetId) {
    match asset {
        Asset::Press(a) => a.id = id,
        Asset::Paper(a) => a.id = id,
        Asset::SheetFormat(a) => a.id = id,
        Asset::FoldScheme(a) => a.id = id,
        Asset::MarkDef(a) => a.id = id,
        Asset::MarkSet(a) => a.id = id,
        Asset::OutputProfile(a) => a.id = id,
    }
}

/// Writes an asset as a library file, atomically.
pub(crate) fn write_asset_file(asset: &Asset, file: &Path) -> Result<(), SessionError> {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let tmp = file.with_file_name(format!(".{name}.tmp"));
    let text = to_file_string(&AssetFile::new(asset.clone()));
    fs::write(&tmp, text).map_err(io_at(&tmp))?;
    fs::rename(&tmp, file).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        io_at(file)(e)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_safe_and_the_reader_accepts_them() {
        for name in [
            "a.pdf",
            "CON",
            "com1.pdf",
            "a:b\\c?.pdf",
            "..",
            "x. ",
            &"ü".repeat(200),
        ] {
            let safe = safe_name(name);
            assert_eq!(check_name(&safe), Ok(()), "{name:?} -> {safe:?}");
        }
        assert_eq!(safe_name("a.pdf"), "a.pdf");
        assert_eq!(safe_name("nul.pdf"), "_nul.pdf");
    }

    #[test]
    fn names_that_leave_the_folder_are_refused() {
        for name in [
            "../x", "/abs", "C:\\x", "C:/x", "a/C:x", "a\\..\\b", "a/../b", "./a", "a//b",
            "a/.. /b", "LPT9.txt", "a/aux", "", "a\0b",
        ] {
            assert!(check_name(name).is_err(), "{name:?}");
        }
        for name in ["a", "sources/a b.pdf", "com0", "console.pdf", "..a"] {
            assert_eq!(check_name(name), Ok(()), "{name:?}");
        }
    }

    #[test]
    fn ids_that_clean_to_one_file_name_get_their_own_entries() {
        let mut taken = BTreeSet::new();
        let names: Vec<String> = ["custom", "custom.", "custom"]
            .iter()
            .map(|id| library_name(&mut taken, "mark_set", id))
            .collect();
        assert_eq!(
            names,
            [
                "library/mark_set/custom.json",
                "library/mark_set/custom-2.json",
                "library/mark_set/custom-3.json",
            ]
        );
        assert_eq!(
            library_name(&mut taken, "paper", "custom"),
            "library/paper/custom.json"
        );
    }
}
