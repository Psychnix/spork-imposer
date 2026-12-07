// SPDX-License-Identifier: GPL-3.0-or-later

//! Hand-written test PDFs: every object is spelled out, so a test shows exactly which PDF
//! structure it checks.

#![allow(dead_code)]

pub mod structure;

use std::fs;
use std::path::PathBuf;

/// A fresh, empty directory for one test.
pub fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

/// Collects numbered objects and writes them with a correct cross-reference table.
#[derive(Default)]
pub struct PdfBuilder {
    objects: Vec<Option<Vec<u8>>>,
}

impl PdfBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reserves an object number for an object written later with [`set`](Self::set).
    pub fn reserve(&mut self) -> usize {
        self.objects.push(None);
        self.objects.len()
    }

    /// Sets the body of a reserved object (`<< … >>`, `[ … ]` or a stream from [`stream_body`]).
    pub fn set(&mut self, number: usize, body: impl Into<Vec<u8>>) {
        self.objects[number - 1] = Some(body.into());
    }

    /// Adds an object and returns its number.
    pub fn add(&mut self, body: impl Into<Vec<u8>>) -> usize {
        let n = self.reserve();
        self.set(n, body);
        n
    }

    /// Adds a stream with the given dictionary entries (without `<<`/`>>`).
    pub fn stream(&mut self, dict: &str, data: &[u8]) -> usize {
        self.add(stream_body(dict, data))
    }

    /// The file: header with `version`, objects, cross-reference table, trailer.
    pub fn finish(&self, version: &str, root: usize, info: Option<usize>) -> Vec<u8> {
        let mut out = format!("%PDF-{version}\n%\u{e2}\u{e3}\u{cf}\u{d3}\n").into_bytes();
        let mut offsets = Vec::new();
        for (i, body) in self.objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(body.as_ref().expect("every reserved object is set"));
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n", self.objects.len() + 1).as_bytes());
        out.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets {
            out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        let info = info.map(|i| format!(" /Info {i} 0 R")).unwrap_or_default();
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root {root} 0 R{info} >>\nstartxref\n{xref}\n%%EOF\n",
                self.objects.len() + 1
            )
            .as_bytes(),
        );
        out
    }
}

/// A stream object body with its `/Length`.
pub fn stream_body(dict: &str, data: &[u8]) -> Vec<u8> {
    let mut out = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
    out.extend_from_slice(data);
    out.extend_from_slice(b"\nendstream");
    out
}

/// A minimal ICC profile header with a version 2 `desc` tag.
pub fn icc_profile(space: &[u8; 4], description: &str) -> Vec<u8> {
    let mut tag = b"desc\0\0\0\0".to_vec();
    tag.extend_from_slice(&u32::try_from(description.len() + 1).unwrap().to_be_bytes());
    tag.extend_from_slice(description.as_bytes());
    tag.push(0);
    let mut data = vec![0u8; 128];
    data[16..20].copy_from_slice(space);
    data.extend_from_slice(&1u32.to_be_bytes());
    data.extend_from_slice(b"desc");
    data.extend_from_slice(&144u32.to_be_bytes());
    data.extend_from_slice(&u32::try_from(tag.len()).unwrap().to_be_bytes());
    data.extend_from_slice(&tag);
    let size = u32::try_from(data.len()).unwrap();
    data[0..4].copy_from_slice(&size.to_be_bytes());
    data
}

/// A one-page document with the given page entries and content, for small tests.
pub fn one_page(version: &str, page_entries: &str, content: &[u8]) -> Vec<u8> {
    let mut pdf = PdfBuilder::new();
    let catalog = pdf.reserve();
    let pages = pdf.reserve();
    let contents = pdf.stream("", content);
    let page = pdf.add(format!(
        "<< /Type /Page /Parent {pages} 0 R /MediaBox [0 0 200 300] /Contents {contents} 0 R \
         /Resources << >> {page_entries} >>"
    ));
    pdf.set(catalog, format!("<< /Type /Catalog /Pages {pages} 0 R >>"));
    pdf.set(
        pages,
        format!("<< /Type /Pages /Kids [{page} 0 R] /Count 1 >>"),
    );
    pdf.finish(version, catalog, None)
}
