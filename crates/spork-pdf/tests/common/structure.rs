// SPDX-License-Identifier: GPL-3.0-or-later

//! Structure assertions on written PDFs (plan 9.1, "PDF-Struktur"): the object tree as qpdf
//! sees it, read from its JSON (`Analyzer::structure_json`), plus checks that every output
//! must pass.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;
use spork_qpdf::{Analyzer, check_file};

/// The objects of a PDF and its trailer.
pub struct PdfTree {
    objects: BTreeMap<String, Value>,
    trailer: Value,
}

impl PdfTree {
    /// Reads `path`; panics if qpdf cannot.
    pub fn open(path: &Path) -> Self {
        let json = Analyzer::open(path, None)
            .and_then(|mut doc| doc.structure_json())
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let value: Value = serde_json::from_str(&json).expect("qpdf JSON");
        let mut objects = BTreeMap::new();
        let mut trailer = Value::Null;
        let parts = value["qpdf"].as_array().expect("qpdf array");
        for (key, entry) in parts[1].as_object().expect("objects") {
            if key == "trailer" {
                trailer = entry["value"].clone();
            } else if let Some(id) = key.strip_prefix("obj:") {
                let body = if let Some(stream) = entry.get("stream") {
                    stream["dict"].clone()
                } else {
                    entry["value"].clone()
                };
                objects.insert(id.to_owned(), body);
            }
        }
        Self { objects, trailer }
    }

    /// The trailer dictionary.
    pub fn trailer(&self) -> &Value {
        &self.trailer
    }

    /// The value itself, or the object it refers to (a stream gives its dictionary).
    pub fn resolve<'a>(&'a self, value: &'a Value) -> &'a Value {
        match value.as_str() {
            Some(s) if s.ends_with(" R") => self.objects.get(s).unwrap_or(&Value::Null),
            _ => value,
        }
    }

    /// `dict[key]`, resolved; `None` if missing.
    pub fn get<'a>(&'a self, dict: &'a Value, key: &str) -> Option<&'a Value> {
        let value = self.resolve(dict).get(key)?;
        Some(self.resolve(value))
    }

    /// The document catalog.
    pub fn root(&self) -> &Value {
        self.get(&self.trailer, "/Root").expect("/Root")
    }

    /// The document information dictionary, if any.
    pub fn info(&self) -> Option<&Value> {
        self.get(&self.trailer, "/Info")
    }

    /// The page dictionaries in order (inherited keys are not filled in).
    pub fn pages(&self) -> Vec<&Value> {
        let mut out = Vec::new();
        let mut stack = vec![self.get(self.root(), "/Pages").expect("/Pages")];
        while let Some(node) = stack.pop() {
            if let Some(kids) = self.get(node, "/Kids").and_then(Value::as_array) {
                stack.extend(kids.iter().rev().map(|k| self.resolve(k)));
            } else {
                out.push(node);
            }
        }
        out
    }

    /// Every object, resolved: dictionaries of streams included.
    pub fn objects(&self) -> impl Iterator<Item = &Value> {
        self.objects.values()
    }
}

/// A text string's value (`u:` or `b:` hex in UTF-16 or PDFDoc).
pub fn text(value: &Value) -> Option<String> {
    let s = value.as_str()?;
    if let Some(t) = s.strip_prefix("u:") {
        return Some(t.to_owned());
    }
    let hex = s.strip_prefix("b:")?;
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .filter_map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
        .collect();
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// A name without its slash.
pub fn name(value: &Value) -> Option<&str> {
    value.as_str()?.strip_prefix('/')
}

/// A rectangle `[llx lly urx ury]`, normalized.
pub fn rect(value: &Value) -> Option<[f64; 4]> {
    let a = value.as_array()?;
    let n: Vec<f64> = a.iter().filter_map(Value::as_f64).collect();
    (n.len() == 4).then(|| {
        [
            n[0].min(n[2]),
            n[1].min(n[3]),
            n[0].max(n[2]),
            n[1].max(n[3]),
        ]
    })
}

/// `inner` lies within `outer` (to 0.01 pt).
pub fn within(inner: [f64; 4], outer: [f64; 4]) -> bool {
    const EPS: f64 = 0.01;
    inner[0] >= outer[0] - EPS
        && inner[1] >= outer[1] - EPS
        && inner[2] <= outer[2] + EPS
        && inner[3] <= outer[3] + EPS
}

/// qpdf's check finds nothing (`qpdf --check`).
pub fn assert_qpdf_clean(path: &Path) {
    let report = check_file(path).expect("qpdf check");
    assert!(report.is_clean(), "{}: {}", path.display(), report.output);
}

/// What every output must have, whatever the standard: a clean qpdf check, a document id,
/// boxes nested media ⊇ bleed ⊇ trim on every page, no encryption.
pub fn assert_output_structure(path: &Path) -> PdfTree {
    assert_qpdf_clean(path);
    let tree = PdfTree::open(path);
    let id = tree.trailer().get("/ID").and_then(Value::as_array);
    assert!(id.is_some_and(|a| a.len() == 2), "document id");
    assert!(tree.trailer().get("/Encrypt").is_none(), "encrypted");
    for (i, page) in tree.pages().into_iter().enumerate() {
        let media = tree
            .get(page, "/MediaBox")
            .and_then(rect)
            .expect("MediaBox");
        let trim = tree.get(page, "/TrimBox").and_then(rect).expect("TrimBox");
        let bleed = tree.get(page, "/BleedBox").and_then(rect).unwrap_or(media);
        assert!(
            within(bleed, media),
            "page {}: BleedBox outside MediaBox",
            i + 1
        );
        assert!(
            within(trim, bleed),
            "page {}: TrimBox outside BleedBox",
            i + 1
        );
    }
    tree
}

/// The obligations of PDF/X-4 (ISO 15930-7) that show in the structure of a file Spork
/// Imposer labels: label in the information dictionary and the XMP metadata, `/Trapped`,
/// title and dates, exactly one `GTS_PDFX` output intent with an embedded profile, a trim box
/// on every page, every font embedded, PDF version at most 1.6, no encryption, no
/// JavaScript.
pub fn assert_pdfx4_structure(path: &Path) -> PdfTree {
    let tree = assert_output_structure(path);
    let info = tree.info().expect("information dictionary");
    assert_eq!(
        tree.get(info, "/GTS_PDFXVersion").and_then(text).as_deref(),
        Some("PDF/X-4")
    );
    let trapped = tree.get(info, "/Trapped").and_then(name);
    assert!(
        matches!(trapped, Some("True" | "False")),
        "/Trapped: {trapped:?}"
    );
    for key in ["/Title", "/CreationDate", "/ModDate"] {
        assert!(tree.get(info, key).and_then(text).is_some(), "{key}");
    }

    let root = tree.root();
    let metadata = tree.get(root, "/Metadata").expect("XMP metadata");
    assert_eq!(tree.get(metadata, "/Subtype").and_then(name), Some("XML"));
    let xmp = xmp_of(path);
    assert!(
        xmp.contains("<pdfxid:GTS_PDFXVersion>PDF/X-4</pdfxid:GTS_PDFXVersion>"),
        "XMP label"
    );

    let intents = tree
        .get(root, "/OutputIntents")
        .and_then(Value::as_array)
        .expect("/OutputIntents");
    let pdfx: Vec<_> = intents
        .iter()
        .map(|i| tree.resolve(i))
        .filter(|i| tree.get(i, "/S").and_then(name) == Some("GTS_PDFX"))
        .collect();
    assert_eq!(pdfx.len(), 1, "exactly one GTS_PDFX output intent");
    assert!(
        tree.get(pdfx[0], "/OutputConditionIdentifier")
            .and_then(text)
            .is_some_and(|s| !s.is_empty()),
        "/OutputConditionIdentifier"
    );
    let profile = tree
        .get(pdfx[0], "/DestOutputProfile")
        .expect("embedded profile");
    assert!(tree.get(profile, "/N").and_then(Value::as_i64).is_some());

    let version = Analyzer::open(path, None)
        .and_then(|mut d| d.scan_document())
        .expect("scan")
        .version;
    assert!(version.as_str() <= "1.6", "PDF version {version}");

    for object in tree.objects() {
        if tree.get(object, "/Type").and_then(name) == Some("FontDescriptor") {
            let embedded = ["/FontFile", "/FontFile2", "/FontFile3"]
                .iter()
                .any(|k| object.get(*k).is_some());
            assert!(embedded, "font not embedded: {object}");
        }
        assert!(object.get("/JS").is_none(), "JavaScript");
    }
    let names = tree.get(root, "/Names");
    assert!(
        names.is_none_or(|n| n.get("/JavaScript").is_none()),
        "JavaScript name tree"
    );
    tree
}

/// The XMP packet of `path` as text.
fn xmp_of(path: &Path) -> String {
    let data = std::fs::read(path).expect("read");
    let start = find(&data, b"<x:xmpmeta").expect("XMP packet in the file (uncompressed)");
    let end = find(&data[start..], b"</x:xmpmeta>").expect("XMP end") + start;
    String::from_utf8_lossy(&data[start..end]).into_owned()
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}
