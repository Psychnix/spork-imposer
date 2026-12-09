// SPDX-License-Identifier: GPL-3.0-or-later

//! Our own PDF writer for the output pages, on top of a base written by qpdf (ADR-0021).
//!
//! qpdf writes the base: the forms of the placed pages and mark files, the output intent and
//! the layers of the sources, without object streams. [`PdfOut`] copies the objects of the
//! base unchanged and keeps their numbers, then writes page after page and at the end the
//! page tree, the catalog, the cross-reference table and the trailer. It keeps only where
//! each object starts; the content of a page leaves memory once it is written.
//!
//! The catalog, page tree and information dictionary of the base are not copied: the writer
//! writes its own under the same numbers.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use spork_qpdf::{BaseInfo, ObjRef};

/// Compression level of our own streams.
const FLATE_LEVEL: u8 = 6;

/// A PDF file being written.
pub struct PdfOut {
    file: BufWriter<File>,
    /// Bytes written so far.
    pos: u64,
    /// Hash of everything written, for the document id.
    hasher: blake3::Hasher,
    /// Where each object starts, by number; 0 while it is reserved or free (no object starts
    /// at 0: the header does).
    offsets: Vec<u64>,
}

impl std::fmt::Debug for PdfOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdfOut")
            .field("pos", &self.pos)
            .field("objects", &self.offsets.len())
            .finish_non_exhaustive()
    }
}

/// The objects of the base the writer replaces with its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BaseRoots {
    /// The catalog.
    pub root: ObjRef,
    /// The page tree.
    pub pages: ObjRef,
    /// The information dictionary.
    pub info: ObjRef,
}

impl PdfOut {
    /// Starts the file `path` with the header of PDF `version` and the objects of the base
    /// file `base` that qpdf described in `info`.
    ///
    /// # Errors
    /// If a file cannot be read or written, or the base is not as described.
    pub fn create(
        path: &Path,
        version: &str,
        base: &Path,
        info: &BaseInfo,
    ) -> io::Result<(Self, BaseRoots)> {
        let mut out = Self {
            file: BufWriter::new(File::create(path)?),
            pos: 0,
            hasher: blake3::Hasher::new(),
            offsets: vec![0],
        };
        out.put(format!("%PDF-{version}\n").as_bytes())?;
        // A comment of bytes above 127 marks the file as binary.
        out.put(b"%\xe2\xe3\xcf\xd3\n")?;

        let mut input = File::open(base)?;
        let end = startxref(&mut input)?;
        let mut objects: Vec<(u32, u64)> = info
            .objects
            .iter()
            .map(|o| Ok((number(o.id)?, o.offset)))
            .collect::<io::Result<_>>()?;
        objects.sort_by_key(|&(_, offset)| offset);
        let skip = [info.root.id, info.pages.id, info.info.id];
        let mut buffer = Vec::new();
        for (i, &(id, start)) in objects.iter().enumerate() {
            let stop = objects.get(i + 1).map_or(end, |&(_, next)| next);
            if stop < start {
                return Err(invalid("base objects overlap"));
            }
            if skip.contains(&i32::try_from(id).unwrap_or(-1)) {
                continue;
            }
            input.seek(SeekFrom::Start(start))?;
            buffer.clear();
            (&mut input).take(stop - start).read_to_end(&mut buffer)?;
            if !buffer.starts_with(format!("{id} 0 obj").as_bytes()) {
                return Err(invalid("base object does not start where qpdf said"));
            }
            out.mark(id)?;
            out.put(&buffer)?;
            if !buffer.ends_with(b"\n") {
                out.put(b"\n")?;
            }
        }
        let size = objects.iter().map(|&(id, _)| id + 1).max().unwrap_or(1);
        let size = usize::try_from(size).unwrap_or(usize::MAX);
        if out.offsets.len() < size {
            out.offsets.resize(size, 0);
        }
        let reuse =
            |r: ObjRef, out: &mut Self| -> ObjRef { if r.id > 0 { r } else { out.reserve() } };
        let roots = BaseRoots {
            root: reuse(info.root, &mut out),
            pages: reuse(info.pages, &mut out),
            info: reuse(info.info, &mut out),
        };
        Ok((out, roots))
    }

    /// Starts the file `path` with the header of PDF `version` and no base: the catalog, page
    /// tree and information dictionary are reserved (numbers 1 to 3) and written by the caller.
    ///
    /// # Errors
    /// If the file cannot be written.
    pub fn create_plain(path: &Path, version: &str) -> io::Result<(Self, BaseRoots)> {
        let mut out = Self {
            file: BufWriter::new(File::create(path)?),
            pos: 0,
            hasher: blake3::Hasher::new(),
            offsets: vec![0],
        };
        out.put(format!("%PDF-{version}\n").as_bytes())?;
        out.put(b"%\xe2\xe3\xcf\xd3\n")?;
        let roots = BaseRoots {
            root: out.reserve(),
            pages: out.reserve(),
            info: out.reserve(),
        };
        Ok((out, roots))
    }

    /// A new object number, written later with [`Self::write_object`].
    pub fn reserve(&mut self) -> ObjRef {
        let id = i32::try_from(self.offsets.len()).unwrap_or(i32::MAX);
        self.offsets.push(0);
        ObjRef { id, generation: 0 }
    }

    /// Writes a new object.
    ///
    /// # Errors
    /// If the file cannot be written.
    pub fn add_object(&mut self, body: &str) -> io::Result<ObjRef> {
        let object = self.reserve();
        self.write_object(object, body)?;
        Ok(object)
    }

    /// Writes the reserved object `object`.
    ///
    /// # Errors
    /// If the file cannot be written or `object` is not reserved.
    pub fn write_object(&mut self, object: ObjRef, body: &str) -> io::Result<()> {
        let id = self.open(object)?;
        self.put(format!("{id} 0 obj\n{body}\nendobj\n").as_bytes())
    }

    /// Writes a new stream, compressed with Flate. `dict` is its dictionary without
    /// `/Length` and `/Filter`, e.g. `<< >>`.
    ///
    /// # Errors
    /// If the file cannot be written or `dict` is not a dictionary.
    pub fn add_stream(&mut self, dict: &str, data: &[u8]) -> io::Result<ObjRef> {
        let packed = miniz_oxide::deflate::compress_to_vec_zlib(data, FLATE_LEVEL);
        self.stream(dict, &packed, " /Filter /FlateDecode")
    }

    /// Writes a new stream as it is, e.g. XMP metadata that should stay readable.
    ///
    /// # Errors
    /// As [`Self::add_stream`].
    pub fn add_plain_stream(&mut self, dict: &str, data: &[u8]) -> io::Result<ObjRef> {
        self.stream(dict, data, "")
    }

    /// Finishes the file: cross-reference table and trailer with `root` and `info`. Every
    /// reserved object must be written by now.
    ///
    /// # Errors
    /// If the file cannot be written or an object is still missing.
    pub fn finish(mut self, roots: BaseRoots) -> io::Result<()> {
        if let Some(missing) = self.offsets.iter().skip(1).position(|&o| o == 0) {
            return Err(invalid(&format!(
                "object {} was never written",
                missing + 1
            )));
        }
        let xref = self.pos;
        let id: String = self.hasher.finalize().as_bytes()[..16]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        // Entry by entry: the table of a long file need not be held whole.
        let offsets = std::mem::take(&mut self.offsets);
        let mut line = format!("xref\n0 {}\n0000000000 65535 f\r\n", offsets.len());
        self.put(line.as_bytes())?;
        for offset in offsets.iter().skip(1) {
            line.clear();
            let _ = write!(line, "{offset:010} 00000 n\r\n");
            self.put(line.as_bytes())?;
        }
        line.clear();
        let _ = write!(
            line,
            "trailer\n<< /Size {} /Root {} /Info {} /ID [<{id}> <{id}>] >>\nstartxref\n{xref}\n%%EOF\n",
            offsets.len(),
            reference(roots.root),
            reference(roots.info),
        );
        self.put(line.as_bytes())?;
        self.file.flush()?;
        self.file.get_ref().sync_all()
    }

    fn stream(&mut self, dict: &str, data: &[u8], filter: &str) -> io::Result<ObjRef> {
        let inner = dict
            .trim()
            .strip_prefix("<<")
            .and_then(|d| d.strip_suffix(">>"))
            .ok_or_else(|| invalid("stream dictionary"))?;
        let object = self.reserve();
        let id = self.open(object)?;
        self.put(
            format!(
                "{id} 0 obj\n<< /Length {}{filter} {} >>\nstream\n",
                data.len(),
                inner.trim()
            )
            .as_bytes(),
        )?;
        self.put(data)?;
        self.put(b"\nendstream\nendobj\n")?;
        Ok(object)
    }

    /// Notes that `object` starts here; returns its number.
    fn open(&mut self, object: ObjRef) -> io::Result<u32> {
        let id = number(object.id)?;
        match self.offsets.get(id as usize) {
            Some(0) => {
                self.mark(id)?;
                Ok(id)
            }
            _ => Err(invalid(&format!("object {id} is not reserved"))),
        }
    }

    fn mark(&mut self, id: u32) -> io::Result<()> {
        let index = id as usize;
        if self.offsets.len() <= index {
            self.offsets.resize(index + 1, 0);
        }
        if self.offsets[index] != 0 {
            return Err(invalid(&format!("object {id} written twice")));
        }
        self.offsets[index] = self.pos;
        Ok(())
    }

    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file.write_all(bytes)?;
        self.hasher.update(bytes);
        self.pos += bytes.len() as u64;
        Ok(())
    }
}

/// `N 0 R`.
#[must_use]
pub fn reference(o: ObjRef) -> String {
    format!("{} {} R", o.id, o.generation)
}

fn number(id: i32) -> io::Result<u32> {
    u32::try_from(id)
        .ok()
        .filter(|&n| n > 0)
        .ok_or_else(|| invalid("object number"))
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("page writer: {what}"))
}

/// Where the cross-reference table of the PDF `file` starts.
fn startxref(file: &mut File) -> io::Result<u64> {
    let len = file.seek(SeekFrom::End(0))?;
    let tail = len.min(1024);
    file.seek(SeekFrom::Start(len - tail))?;
    let mut bytes = Vec::new();
    file.take(tail).read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    let at = text
        .rfind("startxref")
        .ok_or_else(|| invalid("base without startxref"))?;
    text[at + "startxref".len()..]
        .split_whitespace()
        .next()
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| invalid("base startxref"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startxref_is_read_from_the_tail() {
        let dir = std::env::temp_dir().join(format!("spork-writer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("tail.pdf");
        std::fs::write(
            &path,
            b"%PDF-1.4\nxref\n0 1\ntrailer\n<< >>\nstartxref\n9\n%%EOF\n",
        )
        .expect("write");
        let mut file = File::open(&path).expect("open");
        assert_eq!(startxref(&mut file).expect("startxref"), 9);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
