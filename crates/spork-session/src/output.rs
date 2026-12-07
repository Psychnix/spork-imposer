// SPDX-License-Identifier: GPL-3.0-or-later

//! Output of a job through the PDF worker (plan 6.4, ADR-0014).
//!
//! The app and the hotfolder service never write PDFs themselves: they hand a
//! [`ComposeRequest`] to the CLI as PDF worker and read its progress and result.

use std::collections::BTreeMap;

use spork_ipc::pdf::{Request as PdfRequest, Response as PdfResponse, SourcePassword};
use spork_ipc::{Password, Worker};
use spork_model::SourceId;
use spork_model::compose::{ComposeRequest, ComposeResult};

/// Writing the output in the worker failed.
#[derive(Debug, thiserror::Error)]
pub enum OutputError {
    /// Output files exist and the settings say to ask first; nothing was written.
    #[error("output files exist: {}", .0.join(", "))]
    FilesExist(Vec<String>),
    /// A source needs a password that was not given or is wrong.
    #[error("source {0} needs a password")]
    PasswordRequired(String),
    /// The caller cancelled; no file was written. The worker has ended.
    #[error("output cancelled")]
    Cancelled,
    /// The worker reported an error.
    #[error("output failed: {0}")]
    Failed(String),
    /// Starting or talking to the PDF worker failed, or it exited (crashed).
    #[error(transparent)]
    Worker(#[from] spork_ipc::Error),
    /// The request cannot be sent or the answer cannot be read.
    #[error("unexpected answer from the PDF worker: {0}")]
    Unexpected(String),
}

/// Writes the files of `request` in the PDF worker.
///
/// `progress` gets steps done and steps in all; returning `false` cancels: the worker stops
/// at the next page, removes what it had written and ends, and the call returns
/// [`OutputError::Cancelled`]. Start a new worker for the next request then. The worker
/// waits for the answer to the last call (`done == total`) before it replaces any
/// destination, so a cancel there still leaves every destination as it was.
///
/// # Errors
/// See [`OutputError`].
pub fn compose_in_worker(
    pdf: &mut Worker,
    request: &ComposeRequest,
    passwords: &BTreeMap<SourceId, String>,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<ComposeResult, OutputError> {
    let json =
        serde_json::to_string(request).map_err(|e| OutputError::Unexpected(e.to_string()))?;
    pdf.send(&PdfRequest::Compose {
        json,
        passwords: passwords
            .iter()
            .map(|(id, password)| SourcePassword {
                source: id.to_string(),
                password: Password(password.clone()),
            })
            .collect(),
    })?;
    let mut cancelled = false;
    loop {
        match pdf.receive::<PdfResponse>()? {
            PdfResponse::Progress { done, total } => {
                if !cancelled && !progress(done, total) {
                    pdf.cancel();
                    cancelled = true;
                }
            }
            PdfResponse::ReadyToCommit { done, total } => {
                if !cancelled && progress(done, total) {
                    pdf.send(&PdfRequest::Commit)?;
                } else if !cancelled {
                    pdf.cancel();
                    cancelled = true;
                }
            }
            PdfResponse::Composed { json } => {
                return serde_json::from_str(&json)
                    .map_err(|e| OutputError::Unexpected(e.to_string()));
            }
            PdfResponse::FilesExist { files } => return Err(OutputError::FilesExist(files)),
            PdfResponse::SourcePasswordRequired { source } => {
                return Err(OutputError::PasswordRequired(source));
            }
            PdfResponse::Cancelled => return Err(OutputError::Cancelled),
            PdfResponse::Failed { message } => return Err(OutputError::Failed(message)),
            other => return Err(OutputError::Unexpected(format!("{other:?}"))),
        }
    }
}
