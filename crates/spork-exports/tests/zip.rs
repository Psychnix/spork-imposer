// SPDX-License-Identifier: GPL-3.0-or-later

//! ZIP writer: a round trip through a small reader written for this test, DOS time, limits and
//! a check with the Python `zipfile` module when Python is installed.

use spork_exports::zip::{self, ZipEntry, ZipSource};
use spork_model::RenderContext;

/// 2026-12-09T15:30:00Z, which is 16:30:00 at +01:00 (the local time the ZIP stores).
fn context() -> RenderContext {
    RenderContext {
        now: 1_796_830_200,
        utc_offset_minutes: 60,
        user: String::new(),
        host: String::new(),
    }
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// What the reader finds for one entry.
#[derive(Debug, PartialEq, Eq)]
struct Found {
    name: String,
    data: Vec<u8>,
    time: u16,
    date: u16,
    flags: u16,
    method: u16,
}

/// Reads an archive through the central directory and checks it against the local headers
/// and the CRCs.
fn read(zip: &[u8]) -> Vec<Found> {
    // End of central directory record: last 22 bytes (no comment).
    let end = zip.len() - 22;
    assert_eq!(u32_at(zip, end), 0x0605_4b50);
    assert_eq!(u16_at(zip, end + 4), 0);
    assert_eq!(u16_at(zip, end + 6), 0);
    let count = usize::from(u16_at(zip, end + 8));
    assert_eq!(usize::from(u16_at(zip, end + 10)), count);
    let dir_size = u32_at(zip, end + 12) as usize;
    let dir_start = u32_at(zip, end + 16) as usize;
    assert_eq!(u16_at(zip, end + 20), 0, "no archive comment");
    assert_eq!(
        dir_start + dir_size,
        end,
        "directory ends at the end record"
    );

    let mut found = Vec::new();
    let mut pos = dir_start;
    for _ in 0..count {
        assert_eq!(u32_at(zip, pos), 0x0201_4b50);
        let flags = u16_at(zip, pos + 8);
        let method = u16_at(zip, pos + 10);
        let time = u16_at(zip, pos + 12);
        let date = u16_at(zip, pos + 14);
        let crc = u32_at(zip, pos + 16);
        let csize = u32_at(zip, pos + 20) as usize;
        let usize_ = u32_at(zip, pos + 24) as usize;
        let name_len = usize::from(u16_at(zip, pos + 28));
        assert_eq!(u16_at(zip, pos + 30), 0, "no extra field");
        assert_eq!(u16_at(zip, pos + 32), 0, "no comment");
        assert_eq!(u32_at(zip, pos + 38), 0, "fixed attributes");
        let offset = u32_at(zip, pos + 42) as usize;
        let name = std::str::from_utf8(&zip[pos + 46..pos + 46 + name_len]).expect("name");
        assert_eq!(csize, usize_);

        // The local header repeats the data.
        assert_eq!(u32_at(zip, offset), 0x0403_4b50);
        assert_eq!(u16_at(zip, offset + 6), flags);
        assert_eq!(u16_at(zip, offset + 8), method);
        assert_eq!(u16_at(zip, offset + 10), time);
        assert_eq!(u16_at(zip, offset + 12), date);
        assert_eq!(u32_at(zip, offset + 14), crc);
        assert_eq!(u32_at(zip, offset + 18) as usize, csize);
        assert_eq!(u32_at(zip, offset + 22) as usize, usize_);
        assert_eq!(usize::from(u16_at(zip, offset + 26)), name_len);
        assert_eq!(u16_at(zip, offset + 28), 0);
        assert_eq!(&zip[offset + 30..offset + 30 + name_len], name.as_bytes());
        let data = zip[offset + 30 + name_len..offset + 30 + name_len + csize].to_vec();
        assert_eq!(crc32fast::hash(&data), crc, "{name}: CRC");
        found.push(Found {
            name: name.to_owned(),
            data,
            time,
            date,
            flags,
            method,
        });
        pos += 46 + name_len;
    }
    assert_eq!(pos, end, "all directory entries read");
    found
}

fn bytes_entry(name: &str, data: &[u8]) -> ZipEntry {
    ZipEntry {
        name: name.into(),
        source: ZipSource::Bytes(data.to_vec()),
    }
}

#[test]
fn round_trip_with_byte_and_file_entries_in_the_given_order() {
    let dir = tempfile::tempdir().expect("tempdir");
    let big: Vec<u8> = (0..300_000_u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect();
    let file = dir.path().join("sheet.pdf");
    std::fs::write(&file, &big).expect("write file");
    let empty = dir.path().join("empty.bin");
    std::fs::write(&empty, b"").expect("write empty");
    let entries = vec![
        bytes_entry("job.xjdf", b"<XJDF/>\n"),
        ZipEntry {
            name: "sheet.pdf".into(),
            source: ZipSource::File(file),
        },
        bytes_entry("Übersicht/Größe.txt", "Maße 5 × 7".as_bytes()),
        ZipEntry {
            name: "empty.bin".into(),
            source: ZipSource::File(empty),
        },
        bytes_entry("zero", b""),
    ];
    let mut out = Vec::new();
    zip::write(&mut out, &entries, &context()).expect("write");
    let found = read(&out);
    let names: Vec<&str> = found.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "job.xjdf",
            "sheet.pdf",
            "Übersicht/Größe.txt",
            "empty.bin",
            "zero"
        ]
    );
    assert_eq!(found[0].data, b"<XJDF/>\n");
    assert_eq!(found[1].data, big);
    assert_eq!(found[2].data, "Maße 5 × 7".as_bytes());
    assert!(found[3].data.is_empty() && found[4].data.is_empty());
    for f in &found {
        assert_eq!(f.method, 0, "stored");
        assert_eq!(f.flags, 0x0800, "UTF-8 names, nothing else");
    }
    // Same input, same bytes.
    let mut again = Vec::new();
    zip::write(&mut again, &entries, &context()).expect("write");
    assert_eq!(out, again);
}

#[test]
fn dos_time_comes_from_the_context() {
    let mut out = Vec::new();
    zip::write(&mut out, &[bytes_entry("a", b"x")], &context()).expect("write");
    let f = &read(&out)[0];
    // 16:30:00 -> (16 << 11) | (30 << 5) | 0; 2026-12-09 -> ((2026 - 1980) << 9) | (12 << 5) | 9.
    assert_eq!(f.time, (16 << 11) | (30 << 5));
    assert_eq!(f.date, (46 << 9) | (12 << 5) | 9);
}

#[test]
fn dos_time_is_clamped_and_seconds_are_halved() {
    let write_at = |now: i64| {
        let ctx = RenderContext {
            now,
            ..RenderContext::default()
        };
        let mut out = Vec::new();
        zip::write(&mut out, &[bytes_entry("a", b"x")], &ctx).expect("write");
        let f = read(&out).remove(0);
        (f.time, f.date)
    };
    // Before 1980: 1980-01-01 00:00:00.
    assert_eq!(write_at(0), (0, (1 << 5) | 1));
    // 2000-01-01T00:00:03Z: three seconds are stored as one two-second step.
    assert_eq!(write_at(946_684_803), (1, (20 << 9) | (1 << 5) | 1));
    // After 2107: 2107-12-31 23:59:58.
    let (time, date) = write_at(50_000_000_000);
    assert_eq!(time, (23 << 11) | (59 << 5) | 29);
    assert_eq!(date, (127 << 9) | (12 << 5) | 31);
}

#[test]
fn an_empty_archive_is_just_the_end_record() {
    let mut out = Vec::new();
    zip::write(&mut out, &[], &context()).expect("write");
    assert_eq!(out.len(), 22);
    assert!(read(&out).is_empty());
}

#[test]
fn limits_are_errors_with_a_clear_message() {
    let entries: Vec<ZipEntry> = (0..65_536)
        .map(|i| bytes_entry(&format!("f{i}"), b""))
        .collect();
    let err = zip::write(Vec::new(), &entries, &context()).expect_err("too many");
    assert!(err.to_string().contains("too many entries"), "{err}");

    let err = zip::write(Vec::new(), &[bytes_entry("", b"x")], &context()).expect_err("name");
    assert!(err.to_string().contains("invalid entry name"), "{err}");

    let missing = ZipEntry {
        name: "x".into(),
        source: ZipSource::File("/nonexistent/spork/none.pdf".into()),
    };
    let err = zip::write(Vec::new(), &[missing], &context()).expect_err("missing file");
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    assert!(err.to_string().contains("none.pdf"), "{err}");
}

#[test]
fn a_file_over_four_gibibytes_is_refused() {
    // A sparse file of 4 GiB: the writer must refuse it from its length, before it reads
    // anything. Skipped where sparse files are not supported.
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("huge.bin");
    let Ok(file) = std::fs::File::create(&path) else {
        return;
    };
    if file.set_len(1 << 32).is_err() {
        return;
    }
    drop(file);
    if std::fs::metadata(&path).map_or(true, |m| m.len() != 1 << 32) {
        return;
    }
    let entry = ZipEntry {
        name: "huge.bin".into(),
        source: ZipSource::File(path),
    };
    let err = zip::write(std::io::sink(), &[entry], &context()).expect_err("too large");
    assert!(err.to_string().contains("too large"), "{err}");
}

#[test]
fn python_zipfile_accepts_the_archive() {
    let python = ["python3", "python"].into_iter().find(|p| {
        std::process::Command::new(p)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    });
    let Some(python) = python else {
        eprintln!("SKIPPED: no python3");
        return;
    };
    let dir = tempfile::tempdir().expect("tempdir");
    let pdf = dir.path().join("a.pdf");
    std::fs::write(&pdf, vec![7_u8; 100_000]).expect("write");
    let entries = vec![
        bytes_entry("job.xjdf", b"<XJDF/>\n"),
        ZipEntry {
            name: "a.pdf".into(),
            source: ZipSource::File(pdf),
        },
        bytes_entry("Übersicht.txt", b"ok"),
    ];
    let zip_path = dir.path().join("out.zip");
    let file = std::fs::File::create(&zip_path).expect("create");
    zip::write(file, &entries, &context()).expect("write");
    let script = "import zipfile,sys\n\
                  z = zipfile.ZipFile(sys.argv[1])\n\
                  assert z.testzip() is None\n\
                  assert [i.filename for i in z.infolist()] == ['job.xjdf', 'a.pdf', 'Übersicht.txt']\n\
                  assert all(i.compress_type == 0 for i in z.infolist())\n\
                  assert z.infolist()[0].date_time == (2026, 12, 9, 16, 30, 0)\n";
    let out = std::process::Command::new(python)
        .arg("-I")
        .arg("-c")
        .arg(script)
        .arg(&zip_path)
        .output()
        .expect("run python");
    assert!(
        out.status.success(),
        "zipfile rejected the archive: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}
