// SPDX-License-Identifier: GPL-3.0-or-later

//! Protocol of the PDF worker `spork __worker pdf` (ADR-0014).
//!
//! The CLI does all qpdf work; app and hotfolder service send it requests through this
//! protocol. M1 carries only what the spike needs; M3 and M6 extend it.

use serde::{Deserialize, Serialize};

use crate::Protocol;

/// Protocol name and version of the PDF worker.
pub const PROTOCOL: Protocol = Protocol {
    name: "pdf",
    version: 1,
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
    /// The request was carried out.
    Done,
    /// The request failed; the worker keeps running.
    Failed {
        /// Technical error message.
        message: String,
    },
}
