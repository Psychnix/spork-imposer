// SPDX-License-Identifier: GPL-3.0-or-later

//! A minimal ZIP writer with stored entries for the XJDF package (spec section 4).
//!
//! Every entry is stored without compression (method 0). The writer sets the UTF-8 name flag
//! (bit 11), writes no extra fields and no comments, and uses fixed attributes, so the same
//! entries and the same time give the same bytes. There is no ZIP64: an entry of 4 GiB or more,
//! an archive that reaches 4 GiB, or more than 65 535 entries is an error.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::PathBuf;

use spork_expr::DateTime;
use spork_model::RenderContext;

/// One file of the archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipEntry {
    /// Name in the archive, `/` as separator.
    pub name: String,
    /// Content.
    pub source: ZipSource,
}

/// Where the content of an entry comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZipSource {
    /// Content in memory.
    Bytes(Vec<u8>),
    /// A file on disk. It is read once for CRC and size and once more while it is copied; it
    /// is never held in memory as a whole.
    File(PathBuf),
}

/// Size of the copy buffer for file entries.
const CHUNK: usize = 64 * 1024;
/// General purpose flag: names are UTF-8.
const FLAG_UTF8: u16 = 0x0800;
/// Version needed to extract and version made by (2.0, MS-DOS attributes).
const VERSION: u16 = 20;

struct Meta {
    name: Vec<u8>,
    crc: u32,
    size: u32,
    offset: u32,
}

/// Writes the archive. Entries keep the given order. The time stamp of all entries is
/// `context.now` in the time zone of the context, clamped to the range DOS can store
/// (1980 to 2107).
///
/// # Errors
/// Fails on I/O errors, on an empty or too long name, and when a limit of the classic ZIP
/// format (no ZIP64) is exceeded.
pub fn write<W: Write>(out: W, entries: &[ZipEntry], context: &RenderContext) -> io::Result<()> {
    if entries.len() > usize::from(u16::MAX) {
        return Err(invalid(format!(
            "too many entries for a ZIP file without ZIP64: {} (at most 65535)",
            entries.len()
        )));
    }
    let (dos_time, dos_date) = dos_time(context);
    let mut out = Counting {
        inner: out,
        count: 0,
    };
    let mut metas = Vec::with_capacity(entries.len());
    for entry in entries {
        let name = entry.name.as_bytes().to_vec();
        if name.is_empty() || name.len() > usize::from(u16::MAX) {
            return Err(invalid(format!("invalid entry name {:?}", entry.name)));
        }
        let offset = u32::try_from(out.count).map_err(|_| too_large("archive"))?;
        match &entry.source {
            ZipSource::Bytes(bytes) => {
                let size = u32::try_from(bytes.len()).map_err(|_| too_large(&entry.name))?;
                let crc = crc32fast::hash(bytes);
                local_header(&mut out, &name, crc, size, dos_time, dos_date)?;
                out.write_all(bytes)?;
                metas.push(Meta {
                    name,
                    crc,
                    size,
                    offset,
                });
            }
            ZipSource::File(path) => {
                let (crc, size) = crc_and_size(path, &entry.name)?;
                local_header(&mut out, &name, crc, size, dos_time, dos_date)?;
                let copied = copy_file(path, &mut out)?;
                if copied != u64::from(size) {
                    return Err(invalid(format!(
                        "{} changed while it was written",
                        path.display()
                    )));
                }
                metas.push(Meta {
                    name,
                    crc,
                    size,
                    offset,
                });
            }
        }
    }
    let directory_start = u32::try_from(out.count).map_err(|_| too_large("archive"))?;
    for m in &metas {
        central_header(&mut out, m, dos_time, dos_date)?;
    }
    let directory_size = u32::try_from(out.count - u64::from(directory_start))
        .map_err(|_| too_large("central directory"))?;
    let count = u16::try_from(metas.len()).expect("checked above");
    let mut end = Vec::with_capacity(22);
    end.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    end.extend_from_slice(&0_u16.to_le_bytes()); // this disk
    end.extend_from_slice(&0_u16.to_le_bytes()); // disk of the directory
    end.extend_from_slice(&count.to_le_bytes());
    end.extend_from_slice(&count.to_le_bytes());
    end.extend_from_slice(&directory_size.to_le_bytes());
    end.extend_from_slice(&directory_start.to_le_bytes());
    end.extend_from_slice(&0_u16.to_le_bytes()); // comment length
    out.write_all(&end)?;
    out.flush()
}

/// DOS time and date of the context, clamped to 1980-01-01 00:00:00 .. 2107-12-31 23:59:58.
fn dos_time(context: &RenderContext) -> (u16, u16) {
    let t = DateTime::from_unix(context.now, context.utc_offset_minutes);
    let (year, month, day, hour, minute, second) = if t.year < 1980 {
        (1980, 1, 1, 0, 0, 0)
    } else if t.year > 2107 {
        (2107, 12, 31, 23, 59, 58)
    } else {
        (t.year, t.month, t.day, t.hour, t.minute, t.second)
    };
    let year = u16::try_from(year - 1980).unwrap_or(0);
    let time = (u16::from(hour) << 11) | (u16::from(minute) << 5) | u16::from(second / 2);
    let date = (year << 9) | (u16::from(month) << 5) | u16::from(day);
    (time, date)
}

fn local_header<W: Write>(
    out: &mut W,
    name: &[u8],
    crc: u32,
    size: u32,
    time: u16,
    date: u16,
) -> io::Result<()> {
    let mut h = Vec::with_capacity(30 + name.len());
    h.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
    h.extend_from_slice(&VERSION.to_le_bytes());
    h.extend_from_slice(&FLAG_UTF8.to_le_bytes());
    h.extend_from_slice(&0_u16.to_le_bytes()); // method: stored
    h.extend_from_slice(&time.to_le_bytes());
    h.extend_from_slice(&date.to_le_bytes());
    h.extend_from_slice(&crc.to_le_bytes());
    h.extend_from_slice(&size.to_le_bytes()); // compressed size
    h.extend_from_slice(&size.to_le_bytes()); // uncompressed size
    h.extend_from_slice(&u16::try_from(name.len()).expect("checked").to_le_bytes());
    h.extend_from_slice(&0_u16.to_le_bytes()); // extra field length
    h.extend_from_slice(name);
    out.write_all(&h)
}

fn central_header<W: Write>(out: &mut W, m: &Meta, time: u16, date: u16) -> io::Result<()> {
    let mut h = Vec::with_capacity(46 + m.name.len());
    h.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
    h.extend_from_slice(&VERSION.to_le_bytes()); // version made by
    h.extend_from_slice(&VERSION.to_le_bytes()); // version needed
    h.extend_from_slice(&FLAG_UTF8.to_le_bytes());
    h.extend_from_slice(&0_u16.to_le_bytes()); // method: stored
    h.extend_from_slice(&time.to_le_bytes());
    h.extend_from_slice(&date.to_le_bytes());
    h.extend_from_slice(&m.crc.to_le_bytes());
    h.extend_from_slice(&m.size.to_le_bytes());
    h.extend_from_slice(&m.size.to_le_bytes());
    h.extend_from_slice(&u16::try_from(m.name.len()).expect("checked").to_le_bytes());
    h.extend_from_slice(&0_u16.to_le_bytes()); // extra field length
    h.extend_from_slice(&0_u16.to_le_bytes()); // comment length
    h.extend_from_slice(&0_u16.to_le_bytes()); // disk number
    h.extend_from_slice(&0_u16.to_le_bytes()); // internal attributes
    h.extend_from_slice(&0_u32.to_le_bytes()); // external attributes
    h.extend_from_slice(&m.offset.to_le_bytes());
    h.extend_from_slice(&m.name);
    out.write_all(&h)
}

/// CRC-32 and size of a file, read in chunks.
fn crc_and_size(path: &PathBuf, name: &str) -> io::Result<(u32, u32)> {
    let mut file = File::open(path).map_err(|e| with_path(&e, path))?;
    let length = file.metadata().map_err(|e| with_path(&e, path))?.len();
    if length > u64::from(u32::MAX) {
        return Err(too_large(name));
    }
    let mut hasher = crc32fast::Hasher::new();
    let mut buffer = vec![0_u8; CHUNK];
    let mut size: u64 = 0;
    loop {
        let n = file.read(&mut buffer).map_err(|e| with_path(&e, path))?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
        size += n as u64;
        if size > u64::from(u32::MAX) {
            return Err(too_large(name));
        }
    }
    Ok((hasher.finalize(), u32::try_from(size).expect("checked")))
}

fn copy_file<W: Write>(path: &PathBuf, out: &mut W) -> io::Result<u64> {
    let mut file = File::open(path).map_err(|e| with_path(&e, path))?;
    let mut buffer = vec![0_u8; CHUNK];
    let mut total: u64 = 0;
    loop {
        let n = file.read(&mut buffer).map_err(|e| with_path(&e, path))?;
        if n == 0 {
            return Ok(total);
        }
        out.write_all(&buffer[..n])?;
        total += n as u64;
    }
}

fn with_path(e: &io::Error, path: &std::path::Path) -> io::Error {
    io::Error::new(e.kind(), format!("{}: {e}", path.display()))
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn too_large(what: &str) -> io::Error {
    invalid(format!(
        "{what} is too large for a ZIP file without ZIP64 (limit 4 GiB - 1)"
    ))
}

/// Counts the bytes written.
struct Counting<W> {
    inner: W,
    count: u64,
}

impl<W: Write> Write for Counting<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.count += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}
