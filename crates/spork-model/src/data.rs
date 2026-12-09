// SPDX-License-Identifier: GPL-3.0-or-later

//! The data source of variable data (Spec VDP 2).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A table whose records fill the pieces of variable-data layouts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DataSource {
    /// Absolute path when last saved.
    pub path_abs: String,
    /// Path relative to the job file, if on the same drive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_rel: Option<String>,
    /// How the file is read.
    pub format: DataFormat,
    /// First record used, counted from 1 in the file.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    #[schemars(range(min = 1))]
    pub first: u64,
    /// Number of records used; `None` uses all from `first` on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
}

impl DataSource {
    /// A source that reads all records of the file at `path`.
    #[must_use]
    pub fn new(path: impl Into<String>, format: DataFormat) -> Self {
        Self {
            path_abs: path.into(),
            path_rel: None,
            format,
            first: 1,
            count: None,
        }
    }

    /// The range of records used, as 0-based indices into the `total` records of the file.
    #[must_use]
    pub fn selection(&self, total: u64) -> std::ops::Range<u64> {
        let start = self.first.max(1) - 1;
        let start = start.min(total);
        let end = match self.count {
            Some(count) => start.saturating_add(count).min(total),
            None => total,
        };
        start..end
    }
}

/// File format of a data source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DataFormat {
    /// Text with one record per line (CSV, TSV).
    Delimited {
        /// Field separator.
        #[serde(default, skip_serializing_if = "is_default")]
        delimiter: Delimiter,
        /// Character encoding.
        #[serde(default, skip_serializing_if = "is_default")]
        encoding: TextEncoding,
        /// Whether the first line names the fields.
        #[serde(default = "yes", skip_serializing_if = "is_true")]
        header: bool,
    },
    /// Spreadsheet (XLSX).
    Spreadsheet {
        /// Name of the sheet; `None` reads the first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sheet: Option<String>,
        /// Whether the first row names the fields.
        #[serde(default = "yes", skip_serializing_if = "is_true")]
        header: bool,
    },
}

impl DataFormat {
    /// Delimited text with detected separator and encoding and a header line.
    #[must_use]
    pub fn delimited() -> Self {
        Self::Delimited {
            delimiter: Delimiter::Auto,
            encoding: TextEncoding::Auto,
            header: true,
        }
    }

    /// The first sheet of a spreadsheet with a header row.
    #[must_use]
    pub fn spreadsheet() -> Self {
        Self::Spreadsheet {
            sheet: None,
            header: true,
        }
    }

    /// Whether the first record names the fields.
    #[must_use]
    pub fn header(&self) -> bool {
        match self {
            Self::Delimited { header, .. } | Self::Spreadsheet { header, .. } => *header,
        }
    }
}

/// Field separator of delimited text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Delimiter {
    /// The most frequent of tab, semicolon, comma and pipe in the first line.
    #[default]
    Auto,
    /// `,`
    Comma,
    /// `;`
    Semicolon,
    /// Tab.
    Tab,
    /// `|`
    Pipe,
}

impl Delimiter {
    /// The byte of a fixed separator; `None` for `Auto`.
    #[must_use]
    pub fn byte(self) -> Option<u8> {
        match self {
            Self::Auto => None,
            Self::Comma => Some(b','),
            Self::Semicolon => Some(b';'),
            Self::Tab => Some(b'\t'),
            Self::Pipe => Some(b'|'),
        }
    }
}

/// Character encoding of delimited text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TextEncoding {
    /// A byte order mark decides; else UTF-8 if the file is valid UTF-8, else Windows-1252.
    #[default]
    Auto,
    /// UTF-8.
    Utf8,
    /// UTF-16, little endian.
    Utf16le,
    /// UTF-16, big endian.
    Utf16be,
    /// Windows-1252.
    Windows1252,
    /// ISO 8859-15.
    #[serde(rename = "iso8859_15")]
    Iso8859_15,
}

fn one() -> u64 {
    1
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde predicate signature"
)]
fn is_one(value: &u64) -> bool {
    *value == 1
}

fn yes() -> bool {
    true
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde predicate signature"
)]
fn is_true(value: &bool) -> bool {
    *value
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// The records of a data source, read one at a time so that long tables need not be held in
/// memory.
pub trait Records: Send + Sync {
    /// The field names, unique, in column order.
    fn fields(&self) -> &[String];
    /// Number of records in the file.
    fn len(&self) -> u64;
    /// Whether the file has no records.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Record `index` (from 0 in the file): one text per field.
    ///
    /// # Errors
    /// Why the record cannot be read, as text for the finding.
    fn record(&self, index: u64) -> Result<Vec<String>, String>;
}

/// Records held in memory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// Field names.
    pub fields: Vec<String>,
    /// Records, each with one text per field.
    pub rows: Vec<Vec<String>>,
}

impl Records for Table {
    fn fields(&self) -> &[String] {
        &self.fields
    }

    fn len(&self) -> u64 {
        self.rows.len() as u64
    }

    fn record(&self, index: u64) -> Result<Vec<String>, String> {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.rows.get(i))
            .cloned()
            .ok_or_else(|| format!("there is no record {index}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_not_written() {
        let source = DataSource::new("/data/addresses.csv", DataFormat::delimited());
        let text = serde_json::to_string(&source).unwrap();
        assert_eq!(
            text,
            r#"{"path_abs":"/data/addresses.csv","format":{"kind":"delimited"}}"#
        );
        assert_eq!(serde_json::from_str::<DataSource>(&text).unwrap(), source);
    }

    #[test]
    fn set_values_round_trip() {
        let source = DataSource {
            path_abs: "/data/list.xlsx".into(),
            path_rel: Some("list.xlsx".into()),
            format: DataFormat::Spreadsheet {
                sheet: Some("Mai".into()),
                header: false,
            },
            first: 3,
            count: Some(10),
        };
        let text = serde_json::to_string(&source).unwrap();
        assert_eq!(serde_json::from_str::<DataSource>(&text).unwrap(), source);
        let csv = DataFormat::Delimited {
            delimiter: Delimiter::Semicolon,
            encoding: TextEncoding::Iso8859_15,
            header: true,
        };
        assert_eq!(
            serde_json::to_string(&csv).unwrap(),
            r#"{"kind":"delimited","delimiter":"semicolon","encoding":"iso8859_15"}"#
        );
    }

    #[test]
    fn selection_is_clamped_to_the_file() {
        let mut source = DataSource::new("a.csv", DataFormat::delimited());
        assert_eq!(source.selection(10), 0..10);
        source.first = 3;
        assert_eq!(source.selection(10), 2..10);
        source.count = Some(4);
        assert_eq!(source.selection(10), 2..6);
        source.count = Some(40);
        assert_eq!(source.selection(10), 2..10);
        source.first = 12;
        assert_eq!(source.selection(10), 10..10);
        source.first = 0;
        source.count = Some(u64::MAX);
        assert_eq!(source.selection(10), 0..10);
    }
}
