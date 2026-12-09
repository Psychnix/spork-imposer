// SPDX-License-Identifier: GPL-3.0-or-later

//! Output of a job through the PDF worker (plan 6.4, ADR-0014).
//!
//! The app and the hotfolder service never write PDFs themselves: they hand a
//! [`ComposeRequest`] to the CLI as PDF worker and read its progress and result. Long jobs
//! send the request without sheets and hand them over one at a time when the worker asks
//! ([`compose_stream_in_worker`], spec `vdp` 8).

use std::collections::BTreeMap;

use serde::Serialize;
use spork_ipc::pdf::{Request as PdfRequest, Response as PdfResponse, SourcePassword};
use spork_ipc::{Password, Worker};
use spork_model::compose::{
    ComposeFile, ComposeRequest, ComposeResult, ComposeSource, IntentProfile,
};
use spork_model::job::RenderContext;
use spork_model::output::OutputSettings;
use spork_model::{ImposedSheet, SourceId};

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
    /// The worker asked for a sheet the caller does not have; nothing was written.
    #[error("the output needs sheet {0}, which the job does not have")]
    MissingSheet(u32),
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
        passwords: source_passwords(passwords),
    })?;
    answer(pdf, None, progress)
}

/// Writes the files of `request` in the PDF worker like [`compose_in_worker`], but sends the
/// request without its sheets and hands over each sheet when the worker asks for it, from
/// `sheet` (spec `vdp` 8). Every file of `request` needs its header (`ComposeFile.header`);
/// its sheets are not sent. `sheet` returns `None` for a sheet the job does not have: the
/// worker then stops without writing and the call returns [`OutputError::MissingSheet`].
///
/// The worker asks in the order of the pages and keeps only the last sheet, so `sheet` may
/// be called for the same index more than once.
///
/// # Errors
/// See [`OutputError`].
pub fn compose_stream_in_worker(
    pdf: &mut Worker,
    request: &ComposeRequest,
    passwords: &BTreeMap<SourceId, String>,
    sheet: &mut dyn FnMut(u32) -> Option<ImposedSheet>,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<ComposeResult, OutputError> {
    let json = serde_json::to_string(&WithoutSheets::of(request))
        .map_err(|e| OutputError::Unexpected(e.to_string()))?;
    pdf.send(&PdfRequest::ComposeStream {
        json,
        passwords: source_passwords(passwords),
    })?;
    answer(pdf, Some(sheet), progress)
}

/// A [`ComposeRequest`] that serializes with no sheets, without copying the request.
#[derive(Serialize)]
struct WithoutSheets<'a> {
    title: &'a str,
    producer: &'a str,
    context: &'a RenderContext,
    settings: &'a OutputSettings,
    sources: &'a [ComposeSource],
    sheets: [ImposedSheet; 0],
    files: &'a [ComposeFile],
    output_intent: &'a Option<IntentProfile>,
    cut_layer: bool,
}

impl<'a> WithoutSheets<'a> {
    fn of(request: &'a ComposeRequest) -> Self {
        // No `..`: a new field of the request must be added here as well.
        let ComposeRequest {
            title,
            producer,
            context,
            settings,
            sources,
            sheets: _,
            files,
            output_intent,
            cut_layer,
        } = request;
        Self {
            title,
            producer,
            context,
            settings,
            sources,
            sheets: [],
            files,
            output_intent,
            cut_layer: *cut_layer,
        }
    }
}

fn source_passwords(passwords: &BTreeMap<SourceId, String>) -> Vec<SourcePassword> {
    passwords
        .iter()
        .map(|(id, password)| SourcePassword {
            source: id.to_string(),
            password: Password(password.clone()),
        })
        .collect()
}

/// Reads the worker's frames up to its answer, handing over sheets and asking `progress`.
fn answer(
    pdf: &mut Worker,
    mut sheet: Option<&mut dyn FnMut(u32) -> Option<ImposedSheet>>,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<ComposeResult, OutputError> {
    let mut cancelled = false;
    let mut missing = None;
    loop {
        match pdf.receive::<PdfResponse>()? {
            PdfResponse::NeedSheet { index } => {
                if cancelled {
                    continue;
                }
                let Some(sheet) = sheet.as_mut() else {
                    return Err(OutputError::Unexpected(format!(
                        "NeedSheet {{ index: {index} }}"
                    )));
                };
                match sheet(index) {
                    Some(found) => {
                        let json = serde_json::to_string(&found)
                            .map_err(|e| OutputError::Unexpected(e.to_string()))?;
                        pdf.send(&PdfRequest::Sheet { json: Some(json) })?;
                    }
                    None => {
                        // The worker stops with an error and removes what it had written.
                        missing = Some(index);
                        pdf.send(&PdfRequest::Sheet { json: None })?;
                    }
                }
            }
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
            PdfResponse::Failed { message } => {
                return Err(missing.map_or(OutputError::Failed(message), OutputError::MissingSheet));
            }
            other => return Err(OutputError::Unexpected(format!("{other:?}"))),
        }
    }
}
