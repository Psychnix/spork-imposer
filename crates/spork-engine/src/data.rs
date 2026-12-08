// SPDX-License-Identifier: GPL-3.0-or-later

//! Records of variable data (Spec VDP 3–5): the source the caller opens, the binding of a
//! layout to it, and the variables `data`, `record` and `record.count` of a piece.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use spork_expr::{Context, Value};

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

/// Shared records and the path of their file; two are equal when they are the same object.
#[derive(Clone)]
pub(crate) struct Source {
    pub records: Arc<dyn Records>,
    pub path: String,
}

impl fmt::Debug for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Source")
            .field("path", &self.path)
            .field("fields", &self.records.fields())
            .field("len", &self.records.len())
            .finish()
    }
}

impl PartialEq for Source {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.records, &other.records) && self.path == other.path
    }
}

/// How a variable-data layout uses the records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Binding {
    /// Index in the file of the first record used.
    pub first: u64,
    /// Records used (N).
    pub count: u64,
    /// Pieces per slot (m).
    pub items: u32,
}

impl Binding {
    /// Index in the file of the record of the piece with counter `c` (from 1), if it has one.
    pub fn record_of(&self, c: u64) -> Option<u64> {
        (1..=self.count).contains(&c).then(|| self.first + c - 1)
    }

    /// Counters of the pieces of a slot at run position `seq` (from 0).
    pub fn pieces(&self, seq: u64) -> impl Iterator<Item = u64> {
        let m = u64::from(self.items.max(1));
        (1..=m).map(move |j| seq * m + j)
    }

    /// Pieces with a record in a slot at run position `seq`.
    pub fn filled(&self, seq: u64) -> u32 {
        let n = self.pieces(seq).filter(|&c| c <= self.count).count();
        u32::try_from(n).unwrap_or(u32::MAX)
    }
}

/// The records of the pieces of one sheet.
#[derive(Debug)]
pub(crate) struct SheetData<'a> {
    /// Field names.
    pub fields: &'a [String],
    /// The binding of the sheet's layout.
    pub binding: Binding,
    /// Record of each piece counter on the sheet that has one.
    pub rows: BTreeMap<u64, Vec<String>>,
}

impl SheetData<'_> {
    /// The variables of the piece with counter `c`, if it has a record.
    pub fn vars(&self, c: u64) -> Option<RecordVars<'_>> {
        let row = self.rows.get(&c)?;
        Some(RecordVars {
            fields: self.fields,
            row,
            record: self.binding.record_of(c)? + 1,
            count: self.binding.count,
        })
    }
}

/// `data.<field>`, `record` and `record.count` of one piece.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RecordVars<'a> {
    fields: &'a [String],
    row: &'a [String],
    /// Number of the record in the file, from 1.
    record: u64,
    count: u64,
}

impl Context for RecordVars<'_> {
    #[allow(
        clippy::cast_precision_loss,
        reason = "record numbers stay far below 2^52"
    )]
    fn lookup(&self, path: &[String]) -> Option<Value> {
        match path {
            [root] if root == "record" => Some(Value::Number(self.record as f64)),
            [root, count] if root == "record" && count == "count" => {
                Some(Value::Number(self.count as f64))
            }
            [root, rest @ ..] if root == "data" && !rest.is_empty() => {
                let name = rest.join(".");
                let i = self.fields.iter().position(|f| *f == name)?;
                Some(Value::Str(self.row.get(i).cloned().unwrap_or_default()))
            }
            _ => None,
        }
    }
}

/// The field a variable path names, if it is a `data` path.
pub(crate) fn field(path: &[String]) -> Option<String> {
    match path {
        [root, rest @ ..] if root == "data" && !rest.is_empty() => Some(rest.join(".")),
        _ => None,
    }
}

/// Whether a variable path is one of the variables of a record.
pub(crate) fn is_record_var(path: &[String]) -> bool {
    path.first().is_some_and(|r| r == "data" || r == "record")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(p: &str) -> Vec<String> {
        p.split('.').map(str::to_owned).collect()
    }

    #[test]
    fn pieces_and_records() {
        let b = Binding {
            first: 4,
            count: 10,
            items: 3,
        };
        assert_eq!(b.pieces(0).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(b.pieces(3).collect::<Vec<_>>(), [10, 11, 12]);
        assert_eq!(b.filled(2), 3);
        assert_eq!(b.filled(3), 1);
        assert_eq!(b.filled(4), 0);
        assert_eq!(b.record_of(1), Some(4));
        assert_eq!(b.record_of(10), Some(13));
        assert_eq!(b.record_of(11), None);
        assert_eq!(b.record_of(0), None);
    }

    #[test]
    fn record_variables() {
        let fields = ["Name".to_owned(), "Ort, Land".to_owned(), "a.b".to_owned()];
        let row = ["Anna".to_owned(), "Bonn".to_owned(), "x".to_owned()];
        let vars = RecordVars {
            fields: &fields,
            row: &row,
            record: 7,
            count: 9,
        };
        assert_eq!(
            vars.lookup(&path("data.Name")),
            Some(Value::Str("Anna".into()))
        );
        assert_eq!(
            vars.lookup(&["data".to_owned(), "Ort, Land".to_owned()]),
            Some(Value::Str("Bonn".into()))
        );
        assert_eq!(vars.lookup(&path("data.a.b")), Some(Value::Str("x".into())));
        assert_eq!(vars.lookup(&path("record")), Some(Value::Number(7.0)));
        assert_eq!(vars.lookup(&path("record.count")), Some(Value::Number(9.0)));
        assert_eq!(vars.lookup(&path("data.Fehlt")), None);
        assert_eq!(vars.lookup(&path("data")), None);
        assert_eq!(field(&path("data.a.b")), Some("a.b".to_owned()));
        assert!(is_record_var(&path("record.count")));
        assert!(!is_record_var(&path("counter")));
    }

    #[test]
    fn a_table_gives_its_rows() {
        let table = Table {
            fields: vec!["A".into()],
            rows: vec![vec!["1".into()], vec!["2".into()]],
        };
        assert_eq!(table.len(), 2);
        assert_eq!(table.record(1).unwrap(), ["2"]);
        assert!(table.record(2).is_err());
    }
}
