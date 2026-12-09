// SPDX-License-Identifier: GPL-3.0-or-later

//! Data sources of variable data (Spec VDP 2): CSV, TSV and XLSX tables.
//!
//! [`DataSet::open`] reads the file once, takes the field names and remembers where each record
//! starts (8 bytes per record). [`DataSet::record`] then reads one record at a time, so a table
//! of any length costs little memory. UTF-16 text and spreadsheets are first written to a
//! temporary UTF-8 file that is deleted with the data set.

mod index;
mod spreadsheet;

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use spork_model::{DataFormat, Delimiter, TextEncoding};
use tempfile::TempPath;

use crate::index::{Index, Text};

/// Why a data source cannot be read.
#[derive(Debug, thiserror::Error)]
pub enum DataError {
    /// The file is missing or cannot be read.
    #[error("cannot read {path}: {source}")]
    Io {
        /// The file.
        path: PathBuf,
        /// The cause.
        source: io::Error,
    },
    /// The spreadsheet has no sheet of this name (empty: no sheet at all).
    #[error("the spreadsheet has no sheet {0:?}")]
    SheetMissing(String),
    /// The text is not valid UTF-8 although UTF-8 was set.
    #[error("{0} is not valid UTF-8")]
    InvalidUtf8(PathBuf),
    /// The file is not a readable table.
    #[error("cannot read {path}: {message}")]
    Format {
        /// The file.
        path: PathBuf,
        /// What went wrong.
        message: String,
    },
    /// The record index is past the end.
    #[error("there is no record {0}")]
    NoRecord(u64),
}

impl DataError {
    fn io(path: &Path, source: io::Error) -> Self {
        Self::Io {
            path: path.to_owned(),
            source,
        }
    }

    fn format(path: &Path, message: impl std::fmt::Display) -> Self {
        Self::Format {
            path: path.to_owned(),
            message: message.to_string(),
        }
    }
}

/// An opened table: field names and records read on demand.
#[derive(Debug)]
pub struct DataSet {
    path: PathBuf,
    fields: Vec<String>,
    index: Index,
    file: Mutex<File>,
    encoding: TextEncoding,
    delimiter: Option<Delimiter>,
    /// The temporary UTF-8 copy the records are read from, deleted on drop.
    _copy: Option<TempPath>,
}

impl DataSet {
    /// Opens the table at `path`.
    ///
    /// # Errors
    /// [`DataError`] if the file is missing or unreadable, the sheet is missing, or the text is
    /// not valid UTF-8 although UTF-8 was set.
    pub fn open(path: &Path, format: &DataFormat) -> Result<Self, DataError> {
        match format {
            DataFormat::Delimited {
                delimiter,
                encoding,
                header,
            } => Self::open_delimited(path, *delimiter, *encoding, *header),
            DataFormat::Spreadsheet { sheet, header } => {
                let (mut file, copy) = spreadsheet::to_text(path, sheet.as_deref())?;
                let (index, names) = Index::build(path, &mut file, 0, b',', Text::Utf8, *header)?;
                Ok(Self::new(
                    path,
                    file,
                    index,
                    &names,
                    TextEncoding::Utf8,
                    None,
                    Some(copy),
                ))
            }
        }
    }

    fn open_delimited(
        path: &Path,
        delimiter: Delimiter,
        encoding: TextEncoding,
        header: bool,
    ) -> Result<Self, DataError> {
        let io = |e| DataError::io(path, e);
        let mut file = File::open(path).map_err(io)?;
        let mut bom = [0u8; 3];
        let read = read_up_to(&mut file, &mut bom).map_err(io)?;
        let bom = &bom[..read];
        let le = bom.starts_with(&[0xFF, 0xFE]);
        let be = bom.starts_with(&[0xFE, 0xFF]);
        let utf16 = match encoding {
            TextEncoding::Utf16le => Some((encoding_rs::UTF_16LE, le)),
            TextEncoding::Utf16be => Some((encoding_rs::UTF_16BE, be)),
            TextEncoding::Auto if le => Some((encoding_rs::UTF_16LE, true)),
            TextEncoding::Auto if be => Some((encoding_rs::UTF_16BE, true)),
            _ => None,
        };
        let utf8_bom = bom.starts_with(&[0xEF, 0xBB, 0xBF]);
        let (mut file, start, text, copy) = match (utf16, encoding) {
            (Some((from, bom)), _) => {
                let (file, copy) =
                    index::transcode(path, &mut file, from, if bom { 2 } else { 0 })?;
                (file, 0, Text::Utf8, Some(copy))
            }
            (None, TextEncoding::Utf8) => {
                (file, if utf8_bom { 3 } else { 0 }, Text::StrictUtf8, None)
            }
            (None, TextEncoding::Windows1252) => {
                (file, 0, Text::Single(encoding_rs::WINDOWS_1252), None)
            }
            (None, TextEncoding::Iso8859_15) => {
                (file, 0, Text::Single(encoding_rs::ISO_8859_15), None)
            }
            (None, _) if utf8_bom => (file, 3, Text::Utf8, None),
            (None, _) => (file, 0, Text::Detect, None),
        };
        let (byte, found) = match delimiter.byte() {
            Some(byte) => (byte, Some(delimiter)),
            None => match index::detect_delimiter(&mut file, start).map_err(io)? {
                Some(found) => (found.byte().unwrap_or(b','), Some(found)),
                None => (index::unused_byte(&mut file, start).map_err(io)?, None),
            },
        };
        let (index, names) = Index::build(path, &mut file, start, byte, text, header)?;
        let encoding = match (utf16, index.text()) {
            (Some((from, _)), _) if from == encoding_rs::UTF_16BE => TextEncoding::Utf16be,
            (Some(_), _) => TextEncoding::Utf16le,
            (None, Text::Single(e)) if e == encoding_rs::ISO_8859_15 => TextEncoding::Iso8859_15,
            (None, Text::Single(_)) => TextEncoding::Windows1252,
            (None, _) => TextEncoding::Utf8,
        };
        Ok(Self::new(path, file, index, &names, encoding, found, copy))
    }

    fn new(
        path: &Path,
        file: File,
        index: Index,
        header: &[String],
        encoding: TextEncoding,
        delimiter: Option<Delimiter>,
        copy: Option<TempPath>,
    ) -> Self {
        Self {
            path: path.to_owned(),
            fields: field_names(header, index.width()),
            index,
            file: Mutex::new(file),
            encoding,
            delimiter,
            _copy: copy,
        }
    }

    /// The field names, unique, in column order.
    #[must_use]
    pub fn fields(&self) -> &[String] {
        &self.fields
    }

    /// The number of records in the file (without the header and empty rows).
    #[must_use]
    pub fn len(&self) -> u64 {
        self.index.len()
    }

    /// Whether the file has no records.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The encoding the text was read in (`Utf8` for spreadsheets).
    #[must_use]
    pub fn encoding(&self) -> TextEncoding {
        self.encoding
    }

    /// The field separator; `None` for a spreadsheet, or if no separator was found and each
    /// line is one field.
    #[must_use]
    pub fn delimiter(&self) -> Option<Delimiter> {
        self.delimiter
    }

    /// Record `index` (from 0): one text per field.
    ///
    /// # Errors
    /// [`DataError::NoRecord`] past the end, [`DataError::Io`] if the file cannot be read any
    /// more.
    pub fn record(&self, index: u64) -> Result<Vec<String>, DataError> {
        let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        self.index.record(&mut file, index).map_err(|e| match e {
            index::ReadError::Io(e) => DataError::io(&self.path, e),
            index::ReadError::NoRecord => DataError::NoRecord(index),
        })
    }

    /// The first `n` records (fewer if the file has fewer).
    ///
    /// # Errors
    /// As [`DataSet::record`].
    pub fn preview(&self, n: u64) -> Result<Vec<Vec<String>>, DataError> {
        (0..n.min(self.len())).map(|i| self.record(i)).collect()
    }
}

/// The records for the engine: errors become the text of the finding.
impl spork_model::data::Records for DataSet {
    fn fields(&self) -> &[String] {
        DataSet::fields(self)
    }

    fn len(&self) -> u64 {
        DataSet::len(self)
    }

    fn record(&self, index: u64) -> Result<Vec<String>, String> {
        DataSet::record(self, index).map_err(|e| e.to_string())
    }
}

/// Field names from the header texts (empty without a header): trimmed, and a column letter
/// in place of an empty or repeated name.
fn field_names(header: &[String], width: usize) -> Vec<String> {
    let mut names: Vec<String> = Vec::with_capacity(width);
    for column in 0..width {
        let name = header.get(column).map_or("", |n| n.trim());
        let name = if name.is_empty() || names.iter().any(|n| n == name) {
            let letter = column_letter(column);
            let mut candidate = letter.clone();
            let mut n = 2;
            while names.contains(&candidate) {
                candidate = format!("{letter}_{n}");
                n += 1;
            }
            candidate
        } else {
            name.to_owned()
        };
        names.push(name);
    }
    names
}

/// `A`, `B`, …, `Z`, `AA`, … for column 0, 1, ….
fn column_letter(column: usize) -> String {
    let mut n = column + 1;
    let mut letters = Vec::new();
    while n > 0 {
        let rest = (n - 1) % 26;
        letters.push(b'A' + u8::try_from(rest).unwrap_or(0));
        n = (n - 1) / 26;
    }
    letters.reverse();
    String::from_utf8(letters).unwrap_or_default()
}

fn read_up_to(file: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut read = 0;
    while read < buf.len() {
        match file.read(&mut buf[read..])? {
            0 => break,
            n => read += n,
        }
    }
    file.seek(SeekFrom::Start(0))?;
    Ok(read)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_letters() {
        assert_eq!(column_letter(0), "A");
        assert_eq!(column_letter(25), "Z");
        assert_eq!(column_letter(26), "AA");
        assert_eq!(column_letter(27), "AB");
        assert_eq!(column_letter(701), "ZZ");
        assert_eq!(column_letter(702), "AAA");
    }

    #[test]
    fn names_are_trimmed_and_unique() {
        let header = ["  Name ", "", "Name", "A", "B"].map(String::from);
        assert_eq!(field_names(&header, 6), ["Name", "B", "C", "A", "E", "F"]);
        let header = ["B", ""].map(String::from);
        assert_eq!(field_names(&header, 2), ["B", "B_2"]);
        assert_eq!(field_names(&[], 3), ["A", "B", "C"]);
    }
}
