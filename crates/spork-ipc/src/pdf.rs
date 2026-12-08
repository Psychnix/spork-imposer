// SPDX-License-Identifier: GPL-3.0-or-later

//! Protocol of the PDF worker `spork __worker pdf` (ADR-0014).
//!
//! The CLI does all qpdf work; app and hotfolder service send it requests through this
//! protocol. Long requests send [`Response::Progress`] frames before their answer. To cancel,
//! the parent closes the worker's stdin ([`crate::Worker::cancel`]): analysis and output stop
//! at the next page and answer [`Response::Cancelled`]; an output leaves no file behind.
//! An output asks with [`Response::ReadyToCommit`] before it replaces any destination and
//! goes on only on [`Request::Commit`].
//!
//! [`Request::ComposeStream`] sends the output without its sheets: the worker asks for each
//! sheet with [`Response::NeedSheet`], the parent answers with [`Request::Sheet`] (spec `vdp`
//! 8). Closing stdin instead cancels as above.

use serde::{Deserialize, Serialize};

use crate::{Password, Protocol};

/// Protocol name and version of the PDF worker.
pub const PROTOCOL: Protocol = Protocol {
    name: "pdf",
    version: 5,
};

/// A request to the PDF worker. Paths are UTF-8 (qpdf requires that on every system).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    /// Liveness check.
    Ping,
    /// Number of pages of a PDF.
    PageCount {
        /// Source file.
        path: String,
    },
    /// Structural analysis of a source (plan 6.2), answered by [`Response::Analysis`].
    Analyze {
        /// Source file.
        path: String,
        /// User password, tried only if the file cannot be opened without one.
        password: Option<Password>,
        /// Resolution in dpi for images that name none; `None` means 300.
        fallback_dpi: Option<u32>,
    },
    /// Writes the output files of a job (plan 6.4), answered by [`Response::Composed`].
    Compose {
        /// A `spork_model::compose::ComposeRequest` as JSON (see [`Response::Analysis`]).
        json: String,
        /// User passwords of encrypted sources.
        passwords: Vec<SourcePassword>,
    },
    /// Like [`Request::Compose`], but the request carries no sheets and a header for every
    /// file (`ComposeFile.header`); the worker asks for the sheets with
    /// [`Response::NeedSheet`]. Answered by [`Response::Composed`].
    ComposeStream {
        /// A `spork_model::compose::ComposeRequest` as JSON, without sheets.
        json: String,
        /// User passwords of encrypted sources.
        passwords: Vec<SourcePassword>,
    },
    /// Answer to [`Response::NeedSheet`].
    Sheet {
        /// The sheet asked for, a `spork_model::ImposedSheet` as JSON; `None` if the parent
        /// has no such sheet, which ends the output with [`Response::Failed`].
        json: Option<String>,
    },
    /// Answer to [`Response::ReadyToCommit`]: replace the destinations. To cancel instead,
    /// close stdin.
    Commit,
    /// M1 spike: pages 1 and 2 of `source` side by side with bleed on one sheet.
    ImposeSpike {
        /// Source with at least two pages.
        source: String,
        /// Output file.
        output: String,
    },
}

/// The user password of one source of a [`Request::Compose`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcePassword {
    /// Source id as in the request.
    pub source: String,
    /// Password.
    pub password: Password,
}

/// The PDF worker's answer to one [`Request`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Response {
    /// Answer to [`Request::Ping`].
    Pong,
    /// Answer to [`Request::PageCount`].
    PageCount {
        /// Number of pages.
        pages: u64,
    },
    /// Intermediate frame of a long request: `done` of `total` steps.
    Progress {
        /// Steps done.
        done: u64,
        /// Steps in all.
        total: u64,
    },
    /// Last progress frame of [`Request::Compose`]: every file is complete next to its
    /// destination and none is replaced yet. The worker waits for [`Request::Commit`]; if the
    /// parent closes stdin instead, it removes the files and answers [`Response::Cancelled`].
    ReadyToCommit {
        /// Steps done, equal to `total`.
        done: u64,
        /// Steps in all.
        total: u64,
    },
    /// Frame of [`Request::ComposeStream`]: the worker needs sheet `index` and waits for
    /// [`Request::Sheet`]. It asks in the order of the pages and keeps only the last sheet,
    /// so a sheet needed again is asked for again.
    NeedSheet {
        /// Index of the sheet, as in the pages of the files.
        index: u32,
    },
    /// Answer to [`Request::Analyze`]: a `spork_model::analysis::SourceAnalysis` as JSON.
    ///
    /// JSON because the model types use serde features that postcard cannot read (optional
    /// fields left out); the analysis cache stores the same JSON.
    Analysis {
        /// The analysis.
        json: String,
    },
    /// The file needs a password that was not given or is wrong.
    PasswordRequired {
        /// Technical detail.
        message: String,
    },
    /// Answer to [`Request::Compose`]: a `spork_model::compose::ComposeResult` as JSON.
    Composed {
        /// The result: files written, PDF/X label, findings.
        json: String,
    },
    /// Output files exist and the settings say to ask first; nothing was written.
    FilesExist {
        /// The existing files.
        files: Vec<String>,
    },
    /// A source of [`Request::Compose`] needs a password that was not given or is wrong.
    SourcePasswordRequired {
        /// Source id.
        source: String,
    },
    /// The parent cancelled the request; an output wrote no file.
    Cancelled,
    /// The request was carried out.
    Done,
    /// The request failed; the worker keeps running.
    Failed {
        /// Technical error message.
        message: String,
    },
}
