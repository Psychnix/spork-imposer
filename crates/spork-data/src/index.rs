// SPDX-License-Identifier: GPL-3.0-or-later

//! Delimited text: detection of separator, the record index and reading single records.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use csv::{ByteRecord, ReaderBuilder};
use encoding_rs::{CoderResult, Encoding};
use spork_model::Delimiter;
use tempfile::TempPath;

use crate::DataError;

const BUFFER: usize = 64 * 1024;

/// How the bytes of a field become text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Text {
    /// UTF-8; invalid bytes are replaced.
    Utf8,
    /// UTF-8 set by the operator; invalid bytes are an error.
    StrictUtf8,
    /// UTF-8 if the whole file is valid UTF-8, else Windows-1252.
    Detect,
    /// A single-byte encoding.
    Single(&'static Encoding),
}

impl Text {
    fn decode(self, bytes: &[u8]) -> String {
        match self {
            Self::Single(encoding) => encoding.decode_without_bom_handling(bytes).0.into_owned(),
            Self::Utf8 | Self::StrictUtf8 | Self::Detect => {
                String::from_utf8_lossy(bytes).into_owned()
            }
        }
    }
}

/// Why a record cannot be read.
#[derive(Debug)]
pub(crate) enum ReadError {
    Io(io::Error),
    NoRecord,
}

/// Where the records of a delimited text start.
#[derive(Debug)]
pub(crate) struct Index {
    /// Byte offset of each record, then the end of the last one.
    offsets: Vec<u64>,
    /// Columns before this one are empty in every row.
    first_column: usize,
    /// Number of fields.
    width: usize,
    delimiter: u8,
    text: Text,
}

impl Index {
    /// Reads the text from `start` once: header texts, record offsets and the resolved text
    /// decoding (never `Detect`).
    pub(crate) fn build(
        path: &Path,
        file: &mut File,
        start: u64,
        delimiter: u8,
        text: Text,
        header: bool,
    ) -> Result<(Self, Vec<String>), DataError> {
        file.seek(SeekFrom::Start(start))
            .map_err(|e| DataError::io(path, e))?;
        let mut reader =
            reader(delimiter).from_reader(BufReader::with_capacity(BUFFER, &mut *file));
        let mut record = ByteRecord::new();
        let mut offsets = Vec::new();
        let mut header_record: Option<ByteRecord> = None;
        let mut columns: Option<(usize, usize)> = None;
        let mut utf8 = true;
        loop {
            let before = reader.position().byte();
            match reader.read_byte_record(&mut record) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => return Err(csv_error(path, e)),
            }
            let Some(first) = record.iter().position(|f| !f.is_empty()) else {
                continue;
            };
            let last = record.iter().rposition(|f| !f.is_empty()).unwrap_or(first);
            columns = Some(columns.map_or((first, last), |(a, b)| (a.min(first), b.max(last))));
            if utf8 && !matches!(text, Text::Single(_)) {
                utf8 = record.iter().all(|f| std::str::from_utf8(f).is_ok());
            }
            if header && header_record.is_none() {
                header_record = Some(record.clone());
                continue;
            }
            let at = record.position().map_or(before, csv::Position::byte);
            offsets.push(start + at);
        }
        offsets.push(start + reader.position().byte());
        let text = match text {
            Text::StrictUtf8 if !utf8 => return Err(DataError::InvalidUtf8(path.to_owned())),
            Text::Detect if !utf8 => Text::Single(encoding_rs::WINDOWS_1252),
            Text::Detect | Text::StrictUtf8 => Text::Utf8,
            other => other,
        };
        let (first_column, width) = columns.map_or((0, 0), |(a, b)| (a, b - a + 1));
        let names = header_record.map_or_else(Vec::new, |r| {
            r.iter()
                .skip(first_column)
                .map(|f| text.decode(f))
                .collect()
        });
        Ok((
            Self {
                offsets,
                first_column,
                width,
                delimiter,
                text,
            },
            names,
        ))
    }

    /// Number of records.
    pub(crate) fn len(&self) -> u64 {
        self.offsets.len().saturating_sub(1) as u64
    }

    /// Number of fields.
    pub(crate) fn width(&self) -> usize {
        self.width
    }

    /// The text the fields were decoded with.
    pub(crate) fn text(&self) -> Text {
        self.text
    }

    /// Reads record `index` from `file`.
    pub(crate) fn record(&self, file: &mut File, index: u64) -> Result<Vec<String>, ReadError> {
        let i = usize::try_from(index)
            .ok()
            .filter(|i| i + 1 < self.offsets.len())
            .ok_or(ReadError::NoRecord)?;
        let (from, to) = (self.offsets[i], self.offsets[i + 1]);
        let len = usize::try_from(to.saturating_sub(from))
            .map_err(|_| ReadError::Io(io::Error::other("record too long")))?;
        let mut bytes = vec![0; len];
        file.seek(SeekFrom::Start(from)).map_err(ReadError::Io)?;
        file.read_exact(&mut bytes).map_err(ReadError::Io)?;
        let mut record = ByteRecord::new();
        reader(self.delimiter)
            .from_reader(bytes.as_slice())
            .read_byte_record(&mut record)
            .map_err(|e| ReadError::Io(io::Error::other(e.to_string())))?;
        Ok((0..self.width)
            .map(|c| {
                record
                    .get(self.first_column + c)
                    .map_or_else(String::new, |f| self.text.decode(f))
            })
            .collect())
    }
}

fn reader(delimiter: u8) -> ReaderBuilder {
    let mut builder = ReaderBuilder::new();
    builder
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter);
    builder
}

fn csv_error(path: &Path, error: csv::Error) -> DataError {
    match error.into_kind() {
        csv::ErrorKind::Io(e) => DataError::io(path, e),
        other => DataError::format(path, format!("{other:?}")),
    }
}

/// The separator of the first non-empty line: the most frequent of tab, semicolon, comma and
/// pipe outside quotes, in this order on a tie; `None` if none occurs.
pub(crate) fn detect_delimiter(file: &mut File, start: u64) -> io::Result<Option<Delimiter>> {
    const ORDER: [(u8, Delimiter); 4] = [
        (b'\t', Delimiter::Tab),
        (b';', Delimiter::Semicolon),
        (b',', Delimiter::Comma),
        (b'|', Delimiter::Pipe),
    ];
    file.seek(SeekFrom::Start(start))?;
    let mut counts = [0usize; 4];
    let mut quoted = false;
    let mut content = false;
    for byte in BufReader::new(&mut *file).bytes() {
        let byte = byte?;
        if byte == b'"' {
            quoted = !quoted;
            content = true;
        } else if quoted {
        } else if byte == b'\n' || byte == b'\r' {
            if content {
                break;
            }
        } else {
            content = true;
            if let Some(i) = ORDER.iter().position(|(b, _)| *b == byte) {
                counts[i] += 1;
            }
        }
    }
    let most = counts.iter().copied().max().unwrap_or(0);
    Ok((most > 0).then(|| ORDER[counts.iter().position(|&c| c == most).unwrap_or(0)].1))
}

/// A control byte that does not occur in the file from `start` on: the separator that leaves
/// each line one field.
pub(crate) fn unused_byte(file: &mut File, start: u64) -> io::Result<u8> {
    file.seek(SeekFrom::Start(start))?;
    let mut seen = [false; 256];
    let mut buffer = vec![0; BUFFER];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        for &b in &buffer[..n] {
            seen[usize::from(b)] = true;
        }
    }
    Ok((0u8..0x20)
        .chain([0x7F])
        .filter(|b| !matches!(b, b'\t' | b'\n' | b'\r'))
        .find(|&b| !seen[usize::from(b)])
        .unwrap_or(0))
}

/// Writes the text of `file` from byte `skip` on, in `from`, to a temporary UTF-8 file.
pub(crate) fn transcode(
    path: &Path,
    file: &mut File,
    from: &'static Encoding,
    skip: u64,
) -> Result<(File, TempPath), DataError> {
    let (mut out, temp) = tempfile::NamedTempFile::new()
        .map_err(|e| DataError::io(path, e))?
        .into_parts();
    let io = |e| DataError::io(path, e);
    file.seek(SeekFrom::Start(skip)).map_err(io)?;
    let mut decoder = from.new_decoder_without_bom_handling();
    let mut input = vec![0; BUFFER];
    let mut output = vec![0; BUFFER];
    {
        let mut writer = BufWriter::new(&mut out);
        loop {
            let n = file.read(&mut input).map_err(io)?;
            let last = n == 0;
            let mut src = &input[..n];
            loop {
                let (result, read, written, _) = decoder.decode_to_utf8(src, &mut output, last);
                writer.write_all(&output[..written]).map_err(io)?;
                src = &src[read..];
                if result == CoderResult::InputEmpty {
                    break;
                }
            }
            if last {
                break;
            }
        }
        writer.flush().map_err(io)?;
    }
    out.seek(SeekFrom::Start(0)).map_err(io)?;
    Ok((out, temp))
}
