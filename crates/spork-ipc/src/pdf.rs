// SPDX-License-Identifier: GPL-3.0-or-later

//! Protocol of the PDF worker `spork __worker pdf` (ADR-0014).
//!
//! The CLI does all qpdf work; app and hotfolder service send it requests through this
//! protocol. Long requests send [`Response::Progress`] frames before their answer; to cancel,
//! the parent ends the worker.

use serde::{Deserialize, Serialize};

use crate::{Password, Protocol};

/// Protocol name and version of the PDF worker.
pub const PROTOCOL: Protocol = Protocol {
    name: "pdf",
    version: 2,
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
    /// M1 spike: pages 1 and 2 of `source` side by side with bleed on one sheet.
    ImposeSpike {
        /// Source with at least two pages.
        source: String,
        /// Output file.
        output: String,
    },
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
    /// The request was carried out.
    Done,
    /// The request failed; the worker keeps running.
    Failed {
        /// Technical error message.
        message: String,
    },
}
