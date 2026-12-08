// SPDX-License-Identifier: GPL-3.0-or-later

//! Reading data sources (Spec VDP 2 and 9).

use std::io::Write;
use std::path::PathBuf;

use spork_data::{DataError, DataSet};
use spork_model::data::Records;
use spork_model::{DataFormat, Delimiter, TextEncoding};
use tempfile::TempDir;

const FIELDS: [&str; 3] = ["Name", "Straße", "Betrag"];

fn records() -> Vec<Vec<String>> {
    [
        ["Müller, Hans", "Hauptstraße 1", "5 €"],
        ["Ölberg; Anna", "Weg \"A\"\nHinterhaus", "12,50 €"],
        ["Zoë|Ärger", "", "0"],
    ]
    .iter()
    .map(|r| r.iter().map(|s| (*s).to_owned()).collect())
    .collect()
}

/// The table as text with `separator`, quoting every field.
fn table(separator: &str, newline: &str) -> String {
    let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let mut text = FIELDS.map(quote).join(separator);
    for record in records() {
        text.push_str(newline);
        let fields: Vec<String> = record.iter().map(|f| quote(f)).collect();
        text.push_str(&fields.join(separator));
    }
    text.push_str(newline);
    text
}

fn write(dir: &TempDir, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn utf16(text: &str, little: bool, bom: bool) -> Vec<u8> {
    let mut bytes = Vec::new();
    let units = (if bom { "\u{feff}" } else { "" })
        .encode_utf16()
        .chain(text.encode_utf16());
    for unit in units {
        bytes.extend(if little {
            unit.to_le_bytes()
        } else {
            unit.to_be_bytes()
        });
    }
    bytes
}

fn single(text: &str, encoding: &'static encoding_rs::Encoding) -> Vec<u8> {
    let (bytes, _, unmappable) = encoding.encode(text);
    assert!(!unmappable);
    bytes.into_owned()
}

fn all(set: &DataSet) -> Vec<Vec<String>> {
    (0..set.len()).map(|i| set.record(i).unwrap()).collect()
}

fn auto() -> DataFormat {
    DataFormat::delimited()
}

fn fixed(delimiter: Delimiter, encoding: TextEncoding, header: bool) -> DataFormat {
    DataFormat::Delimited {
        delimiter,
        encoding,
        header,
    }
}

#[test]
fn the_same_table_in_every_encoding_and_separator_reads_the_same() {
    let dir = tempfile::tempdir().unwrap();
    for (separator, delimiter) in [
        (",", Delimiter::Comma),
        (";", Delimiter::Semicolon),
        ("\t", Delimiter::Tab),
        ("|", Delimiter::Pipe),
    ] {
        for newline in ["\n", "\r\n"] {
            let text = table(separator, newline);
            let files: Vec<(Vec<u8>, TextEncoding)> = vec![
                (text.clone().into_bytes(), TextEncoding::Utf8),
                (
                    [b"\xEF\xBB\xBF".as_slice(), text.as_bytes()].concat(),
                    TextEncoding::Utf8,
                ),
                (utf16(&text, true, true), TextEncoding::Utf16le),
                (utf16(&text, false, true), TextEncoding::Utf16be),
                (
                    single(&text, encoding_rs::WINDOWS_1252),
                    TextEncoding::Windows1252,
                ),
            ];
            for (n, (bytes, encoding)) in files.iter().enumerate() {
                let path = write(&dir, &format!("t{n}.csv"), bytes);
                let set = DataSet::open(&path, &auto()).unwrap();
                let case = format!("{delimiter:?} {newline:?} {encoding:?}");
                assert_eq!(set.fields(), FIELDS, "{case}");
                assert_eq!(all(&set), records(), "{case}");
                assert_eq!(set.encoding(), *encoding, "{case}");
                assert_eq!(set.delimiter(), Some(delimiter), "{case}");
            }
        }
    }
}

#[test]
fn fixed_encodings_and_separators() {
    let dir = tempfile::tempdir().unwrap();
    let text = table(";", "\n");
    let cases = [
        (utf16(&text, true, false), TextEncoding::Utf16le),
        (utf16(&text, false, false), TextEncoding::Utf16be),
        (utf16(&text, true, true), TextEncoding::Utf16le),
        (
            single(&text, encoding_rs::ISO_8859_15),
            TextEncoding::Iso8859_15,
        ),
        (
            single(&text, encoding_rs::WINDOWS_1252),
            TextEncoding::Windows1252,
        ),
        (
            [b"\xEF\xBB\xBF".as_slice(), text.as_bytes()].concat(),
            TextEncoding::Utf8,
        ),
    ];
    for (bytes, encoding) in cases {
        let path = write(&dir, "fixed.csv", &bytes);
        let set = DataSet::open(&path, &fixed(Delimiter::Semicolon, encoding, true)).unwrap();
        assert_eq!(set.fields(), FIELDS, "{encoding:?}");
        assert_eq!(all(&set), records(), "{encoding:?}");
    }
}

#[test]
fn invalid_utf8_is_an_error_only_when_utf8_is_set() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir, "latin.csv", b"Ort\nK\xF6ln\n");
    let set = DataSet::open(&path, &auto()).unwrap();
    assert_eq!(set.encoding(), TextEncoding::Windows1252);
    assert_eq!(set.record(0).unwrap(), ["Köln"]);
    let error = DataSet::open(&path, &fixed(Delimiter::Auto, TextEncoding::Utf8, true));
    assert!(matches!(error, Err(DataError::InvalidUtf8(_))), "{error:?}");
}

#[test]
fn separator_detection_counts_the_first_line_outside_quotes() {
    let dir = tempfile::tempdir().unwrap();
    let read = |text: &str| {
        let path = write(&dir, "d.csv", text.as_bytes());
        let set = DataSet::open(&path, &auto()).unwrap();
        (set.delimiter(), set.fields().to_vec(), all(&set))
    };
    // Commas inside quotes do not count.
    let (d, f, _) = read("\"a,b,c\";x\n1;2\n");
    assert_eq!(d, Some(Delimiter::Semicolon));
    assert_eq!(f, ["a,b,c", "x"]);
    // Ties go to tab, semicolon, comma, pipe in this order.
    assert_eq!(read("a,b;c\n").0, Some(Delimiter::Semicolon));
    assert_eq!(read("a|b,c\n").0, Some(Delimiter::Comma));
    assert_eq!(read("a|b\tc\n").0, Some(Delimiter::Tab));
    // Leading empty lines are skipped.
    assert_eq!(read("\n\r\na|b|c,d\n").0, Some(Delimiter::Pipe));
    // No separator in the first line: every line is one field, even with commas later.
    let (d, f, r) = read("Adresse\nHauptstr. 1, Köln\n\"Weg 2; Bonn\"\n");
    assert_eq!(d, None);
    assert_eq!(f, ["Adresse"]);
    assert_eq!(r, [["Hauptstr. 1, Köln"], ["Weg 2; Bonn"]]);
}

#[test]
fn empty_rows_missing_fields_and_columns() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        &dir,
        "e.csv",
        b",Name,,Ort,\n\n,,,,\n,Anna\n\n,Ben,x,Bonn,,\n,,,,,,y\n",
    );
    let set = DataSet::open(&path, &auto()).unwrap();
    // The empty first column is dropped; the fields reach the last column with a value.
    assert_eq!(set.fields(), ["Name", "B", "Ort", "D", "E", "F"]);
    assert_eq!(set.len(), 3);
    assert_eq!(set.record(0).unwrap(), ["Anna", "", "", "", "", ""]);
    assert_eq!(set.record(1).unwrap(), ["Ben", "x", "Bonn", "", "", ""]);
    assert_eq!(set.record(2).unwrap(), ["", "", "", "", "", "y"]);
}

#[test]
fn without_header_the_fields_are_column_letters() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir, "n.csv", b"1;2\n3;4;5\n");
    let set = DataSet::open(&path, &fixed(Delimiter::Auto, TextEncoding::Auto, false)).unwrap();
    assert_eq!(set.fields(), ["A", "B", "C"]);
    assert_eq!(all(&set), [["1", "2", ""], ["3", "4", "5"]]);
    let path = write(&dir, "h.csv", b" Name ;;Name;A\nx\n");
    let set = DataSet::open(&path, &auto()).unwrap();
    assert_eq!(set.fields(), ["Name", "B", "C", "A"]);
}

#[test]
fn records_are_read_one_at_a_time_in_any_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut text = String::from("Nr;Text\n");
    for i in 0..10_000 {
        if i % 7 == 0 {
            text.push_str(&format!("{i};\"Zeile\n{i}; \"\"zitiert\"\"\"\r\n"));
        } else {
            text.push_str(&format!("{i};Text {i}\n"));
        }
    }
    let path = write(&dir, "big.csv", text.as_bytes());
    let set = DataSet::open(&path, &auto()).unwrap();
    assert_eq!(set.len(), 10_000);
    for i in [9_999u64, 0, 7, 4_242, 4_243, 1] {
        let expected = if i % 7 == 0 {
            format!("Zeile\n{i}; \"zitiert\"")
        } else {
            format!("Text {i}")
        };
        assert_eq!(set.record(i).unwrap(), [i.to_string(), expected]);
    }
    assert!(matches!(
        set.record(10_000),
        Err(DataError::NoRecord(10_000))
    ));
    assert_eq!(set.preview(2).unwrap().len(), 2);
    assert_eq!(set.preview(20_000).unwrap().len(), 10_000);

    // The same through the trait the engine reads records with.
    let records: &dyn Records = &set;
    assert_eq!(records.fields(), ["Nr", "Text"]);
    assert_eq!(records.len(), 10_000);
    assert_eq!(records.record(1).unwrap(), ["1", "Text 1"]);
    assert_eq!(
        records.record(10_000).unwrap_err(),
        "there is no record 10000"
    );
}

#[test]
fn a_missing_file_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fehlt.csv");
    assert!(matches!(
        DataSet::open(&path, &auto()),
        Err(DataError::Io { .. })
    ));
    assert!(matches!(
        DataSet::open(&path, &DataFormat::spreadsheet()),
        Err(DataError::Io { .. })
    ));
}

#[test]
fn an_empty_file_has_no_fields_and_no_records() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir, "leer.csv", b"");
    let set = DataSet::open(&path, &auto()).unwrap();
    assert!(set.fields().is_empty());
    assert!(set.is_empty());
}

// --- Spreadsheets -------------------------------------------------------------------------

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A workbook with a cover sheet `Deckblatt` and the sheet `Adressen`.
fn workbook(dir: &TempDir) -> PathBuf {
    let sheet = |rows: &str| {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="{MAIN}"><sheetData>{rows}</sheetData></worksheet>"#
        )
    };
    let cover = sheet(r#"<row r="1"><c r="A1" t="inlineStr"><is><t>Deckblatt</t></is></c></row>"#);
    // Column A stays empty; row 1 and row 4 are empty.
    let data = sheet(concat!(
        r#"<row r="2"><c r="B2" t="s"><v>0</v></c><c r="C2" t="inlineStr"><is><t>Betrag</t></is></c>"#,
        r#"<c r="D2" t="inlineStr"><is><t>Datum</t></is></c><c r="E2" t="inlineStr"><is><t>Zeit</t></is></c>"#,
        r#"<c r="F2" t="inlineStr"><is><t>Aktiv</t></is></c><c r="G2" t="inlineStr"><is><t>Formel</t></is></c>"#,
        r#"<c r="H2" t="inlineStr"><is><t>Fehler</t></is></c></row>"#,
        r#"<row r="3"><c r="B3" t="s"><v>1</v></c><c r="C3"><v>42</v></c><c r="D3" s="1"><v>45943</v></c>"#,
        r#"<c r="E3" s="2"><v>45943.5</v></c><c r="F3" t="b"><v>1</v></c><c r="G3"><f>C3*2</f><v>84</v></c>"#,
        r#"<c r="H3" t="e"><v>#DIV/0!</v></c></row>"#,
        r#"<row r="4"><c r="B4" t="inlineStr"><is><t></t></is></c></row>"#,
        r#"<row r="5"><c r="B5" t="inlineStr"><is><t>Zeile
zwei</t></is></c><c r="C5"><v>2.5</v></c><c r="F5" t="b"><v>0</v></c>"#,
        r#"<c r="G5" t="str"><f>"a"&amp;"b"</f><v>ab</v></c></row>"#,
    ));
    let files = [
        (
            "[Content_Types].xml",
            concat!(
                r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">"#,
                r#"<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>"#,
                r#"<Default Extension="xml" ContentType="application/xml"/>"#,
                r#"<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>"#,
                r#"<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#,
                r#"<Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#,
                r#"<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>"#,
                r#"<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>"#,
                r#"</Types>"#
            )
            .to_owned(),
        ),
        (
            "_rels/.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets><sheet name="Deckblatt" sheetId="1" r:id="rId1"/><sheet name="Adressen" sheetId="2" r:id="rId2"/></sheets></workbook>"#
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL}/worksheet" Target="worksheets/sheet2.xml"/><Relationship Id="rId3" Type="{REL}/styles" Target="styles.xml"/><Relationship Id="rId4" Type="{REL}/sharedStrings" Target="sharedStrings.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/styles.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><styleSheet xmlns="{MAIN}"><cellXfs count="3"><xf numFmtId="0"/><xf numFmtId="14" applyNumberFormat="1"/><xf numFmtId="22" applyNumberFormat="1"/></cellXfs></styleSheet>"#
            ),
        ),
        (
            "xl/sharedStrings.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><sst xmlns="{MAIN}" count="2" uniqueCount="2"><si><t>Name</t></si><si><t>Müller, Hans</t></si></sst>"#
            ),
        ),
        ("xl/worksheets/sheet1.xml", cover),
        ("xl/worksheets/sheet2.xml", data),
    ];
    let path = dir.path().join("liste.xlsx");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, content) in files {
        zip.start_file(name, options).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    path
}

fn sheet(name: Option<&str>) -> DataFormat {
    DataFormat::Spreadsheet {
        sheet: name.map(str::to_owned),
        header: true,
    }
}

#[test]
fn spreadsheet_cells_become_text() {
    let dir = tempfile::tempdir().unwrap();
    let path = workbook(&dir);
    let set = DataSet::open(&path, &sheet(Some("Adressen"))).unwrap();
    assert_eq!(
        set.fields(),
        [
            "Name", "Betrag", "Datum", "Zeit", "Aktiv", "Formel", "Fehler"
        ]
    );
    assert_eq!(
        all(&set),
        [
            [
                "Müller, Hans",
                "42",
                "2025-10-13",
                "2025-10-13T12:00:00",
                "TRUE",
                "84",
                ""
            ],
            ["Zeile\nzwei", "2.5", "", "", "FALSE", "ab", ""],
        ]
    );
    assert_eq!(set.encoding(), TextEncoding::Utf8);
    assert_eq!(set.delimiter(), None);
}

#[test]
fn a_spreadsheet_reads_like_the_same_table_as_text() {
    let dir = tempfile::tempdir().unwrap();
    let xlsx = DataSet::open(&workbook(&dir), &sheet(Some("Adressen"))).unwrap();
    let text = concat!(
        ";Name;Betrag;Datum;Zeit;Aktiv;Formel;Fehler\n",
        ";Müller, Hans;42;2025-10-13;2025-10-13T12:00:00;TRUE;84;\n",
        "\n",
        ";\"Zeile\nzwei\";2.5;;;FALSE;ab\n",
    );
    let path = write(&dir, "liste.csv", text.as_bytes());
    let csv = DataSet::open(&path, &auto()).unwrap();
    assert_eq!(csv.fields(), xlsx.fields());
    assert_eq!(all(&csv), all(&xlsx));
}

#[test]
fn the_first_sheet_is_the_default_and_a_missing_sheet_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = workbook(&dir);
    let set = DataSet::open(&path, &sheet(None)).unwrap();
    assert_eq!(set.fields(), ["Deckblatt"]);
    assert!(set.is_empty());
    let error = DataSet::open(&path, &sheet(Some("Mai")));
    assert!(
        matches!(error, Err(DataError::SheetMissing(ref s)) if s == "Mai"),
        "{error:?}"
    );
    let not_xlsx = write(&dir, "kaputt.xlsx", b"no zip");
    assert!(matches!(
        DataSet::open(&not_xlsx, &sheet(None)),
        Err(DataError::Format { .. })
    ));
}
