// SPDX-License-Identifier: GPL-3.0-or-later

//! The sample data of the gallery, taken from a recording of `fixtures/mock-session`: the name
//! of the job, its sources and the number of pages. No engine and no worker run.

use spork_session::{MockSession, Recording, Request, Response, Slice, SliceData};

use crate::inspector::fields::AssetItem;

/// The recordings the gallery can show, by name.
pub const RECORDINGS: [(&str, &str); 2] = [
    (
        "empty",
        include_str!("../../../fixtures/mock-session/empty.json"),
    ),
    (
        "booklet-saddle-16",
        include_str!("../../../fixtures/mock-session/booklet-saddle-16.json"),
    ),
];

/// What a recording gives the components to show.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    /// The name of the recording.
    pub recording: &'static str,
    /// The name of the job (empty without a job).
    pub job_name: String,
    /// The file names of the sources.
    pub sources: Vec<String>,
    /// The pages of the first source (16 without one, so the number fields have a range).
    pub page_count: u32,
    /// Presets to pick from.
    pub presets: Vec<AssetItem>,
    /// Spot colours of the sources.
    pub spot_names: Vec<String>,
}

impl Sample {
    /// The sample of the recording `index` of [`RECORDINGS`].
    ///
    /// # Panics
    /// When a recording that is part of the program does not read (a test finds that).
    #[must_use]
    pub fn load(index: usize) -> Self {
        let (name, text) = RECORDINGS[index.min(RECORDINGS.len() - 1)];
        let recording = recording(text);
        let mut sample = Self {
            recording: name,
            job_name: String::new(),
            sources: Vec::new(),
            page_count: 16,
            presets: presets(),
            spot_names: vec!["PANTONE 485 C".to_owned(), "Lack".to_owned()],
        };
        for exchange in &recording.exchanges {
            let Request::GetSlice { slice, .. } = &exchange.request else {
                continue;
            };
            let Ok(Response::Slice { data, .. }) = &exchange.result else {
                continue;
            };
            match (slice, data) {
                (Slice::Meta, SliceData::Meta { meta }) => {
                    meta.name.clone_into(&mut sample.job_name);
                }
                (Slice::Sources, SliceData::Sources { sources }) => {
                    sample.sources = sources
                        .iter()
                        .map(|s| {
                            std::path::Path::new(&s.path_abs)
                                .file_name()
                                .map_or_else(|| s.path_abs.clone(), |n| n.to_string_lossy().into())
                        })
                        .collect();
                    if let Some(first) = sources.first() {
                        sample.page_count = first.page_count.max(1);
                    }
                }
                _ => {}
            }
        }
        sample
    }

    /// The names of the sources as the page reference takes them (a source is always there, so
    /// the field shows its list).
    #[must_use]
    pub fn source_names(&self) -> Vec<&str> {
        if self.sources.is_empty() {
            vec!["—"]
        } else {
            self.sources.iter().map(String::as_str).collect()
        }
    }
}

fn recording(text: &str) -> Recording {
    // `MockSession::from_json` is what the shell reads; the recording is the same text.
    let _ = MockSession::from_json(text).expect("a recording of the gallery");
    serde_json::from_str(text).expect("a recording of the gallery")
}

fn presets() -> Vec<AssetItem> {
    [
        ("p-saddle", "Sattelheftung A5", true),
        ("p-perfect", "Klebebindung A4", false),
        ("p-cards", "Visitenkarten 85 × 55", false),
    ]
    .into_iter()
    .map(|(id, name, favourite)| AssetItem {
        id: id.to_owned(),
        name: name.to_owned(),
        favourite,
    })
    .collect()
}
