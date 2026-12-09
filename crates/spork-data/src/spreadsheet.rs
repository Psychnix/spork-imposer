// SPDX-License-Identifier: GPL-3.0-or-later

//! Spreadsheets (XLSX): cells to text, written once to a temporary UTF-8 table.

use std::fs::File;
use std::io::{BufReader, BufWriter, Seek, SeekFrom};
use std::path::Path;

use calamine::{DataRef, ExcelDateTime, Reader, Xlsx, XlsxError};
use tempfile::TempPath;

use crate::DataError;

/// Writes the rows of `sheet` (the first sheet if `None`) with a value as comma-separated
/// UTF-8 text to a temporary file.
pub(crate) fn to_text(path: &Path, sheet: Option<&str>) -> Result<(File, TempPath), DataError> {
    let error = |e: XlsxError| match e {
        XlsxError::Io(e) => DataError::io(path, e),
        other => DataError::format(path, other),
    };
    let mut book: Xlsx<BufReader<File>> = calamine::open_workbook(path).map_err(error)?;
    let names = book.sheet_names();
    let name = match sheet {
        Some(wanted) => names
            .into_iter()
            .find(|n| n == wanted)
            .ok_or_else(|| DataError::SheetMissing(wanted.to_owned()))?,
        None => names
            .into_iter()
            .next()
            .ok_or_else(|| DataError::SheetMissing(String::new()))?,
    };
    let (mut out, temp) = tempfile::NamedTempFile::new()
        .map_err(|e| DataError::io(path, e))?
        .into_parts();
    let write = |e: csv::Error| DataError::format(path, e);
    {
        let mut writer = csv::WriterBuilder::new()
            .flexible(true)
            .from_writer(BufWriter::new(&mut out));
        let mut cells = book.worksheet_cells_reader(&name).map_err(error)?;
        let mut row: Vec<String> = Vec::new();
        let mut current = None;
        while let Some(cell) = cells.next_cell().map_err(error)? {
            let (r, c) = cell.get_position();
            if current != Some(r) {
                if !row.is_empty() {
                    writer.write_record(&row).map_err(write)?;
                    row.clear();
                }
                current = Some(r);
            }
            let text = cell_text(cell.get_value());
            if text.is_empty() {
                continue;
            }
            let c = usize::try_from(c).unwrap_or(usize::MAX - 1);
            if row.len() <= c {
                row.resize(c + 1, String::new());
            }
            row[c] = text;
        }
        if !row.is_empty() {
            writer.write_record(&row).map_err(write)?;
        }
        writer.flush().map_err(|e| DataError::io(path, e))?;
    }
    out.seek(SeekFrom::Start(0))
        .map_err(|e| DataError::io(path, e))?;
    Ok((out, temp))
}

/// The text of a cell (Spec VDP 2).
fn cell_text(value: &DataRef<'_>) -> String {
    match value {
        DataRef::Int(i) => i.to_string(),
        DataRef::Float(f) => number(*f),
        DataRef::String(s) | DataRef::DateTimeIso(s) | DataRef::DurationIso(s) => s.clone(),
        DataRef::SharedString(s) => (*s).to_owned(),
        DataRef::Bool(true) => "TRUE".into(),
        DataRef::Bool(false) => "FALSE".into(),
        DataRef::DateTime(d) => date_time(d),
        DataRef::Error(_) | DataRef::Empty => String::new(),
    }
}

/// Shortest text that reads back as `f`, without a fraction for whole numbers.
fn number(f: f64) -> String {
    if f == 0.0 {
        return "0".into();
    }
    format!("{f}")
}

/// `YYYY-MM-DD`, with a time `YYYY-MM-DDThh:mm:ss`; a time of day alone `hh:mm:ss`, a duration
/// `h:mm:ss`.
fn date_time(d: &ExcelDateTime) -> String {
    let serial = d.as_f64();
    if d.is_duration() {
        // Whole seconds; Excel stores durations as fractions of days.
        #[allow(
            clippy::cast_possible_truncation,
            reason = "durations stay far below i64"
        )]
        let seconds = (serial * 86_400.0).round() as i64;
        let sign = if seconds < 0 { "-" } else { "" };
        let s = seconds.unsigned_abs();
        return format!("{sign}{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60);
    }
    let (year, month, day, hour, minute, second, _) = d.to_ymd_hms_milli();
    if (0.0..1.0).contains(&serial) {
        format!("{hour:02}:{minute:02}:{second:02}")
    } else if hour == 0 && minute == 0 && second == 0 {
        format!("{year:04}-{month:02}-{day:02}")
    } else {
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}")
    }
}

#[cfg(test)]
mod tests {
    use calamine::ExcelDateTimeType;

    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(number(3.0), "3");
        assert_eq!(number(-0.0), "0");
        assert_eq!(number(2.5), "2.5");
        assert_eq!(number(0.1 + 0.2), "0.30000000000000004");
        assert_eq!(number(1e21), "1000000000000000000000");
        assert_eq!(cell_text(&DataRef::Int(-12)), "-12");
        assert_eq!(cell_text(&DataRef::Bool(true)), "TRUE");
        assert_eq!(cell_text(&DataRef::Empty), "");
    }

    #[test]
    fn dates_and_times() {
        let date = |v| date_time(&ExcelDateTime::new(v, ExcelDateTimeType::DateTime, false));
        assert_eq!(date(45943.0), "2025-10-13");
        assert_eq!(date(45943.5), "2025-10-13T12:00:00");
        assert_eq!(date(0.75), "18:00:00");
        let duration = |v| date_time(&ExcelDateTime::new(v, ExcelDateTimeType::TimeDelta, false));
        assert_eq!(duration(1.5), "36:00:00");
        assert_eq!(duration(-0.25), "-6:00:00");
    }
}
