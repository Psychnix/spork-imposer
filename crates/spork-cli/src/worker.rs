// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork __worker pdf`: answers PDF requests from app or service (ADR-0014).
//! stdout carries protocol frames only; diagnostics go to stderr.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

use spork_ipc::pdf::{PROTOCOL, Request, Response, SourcePassword};
use spork_ipc::{Emitter, Password, Reply, serve_streaming};
use spork_model::compose::ComposeRequest;
use spork_model::{ImposedSheet, SourceId};
use spork_pdf::analyze::{AnalyzeError, analyze_with};
use spork_pdf::compose::{ComposeError, compose, compose_stream};
use spork_pdf::image::ImageOptions;
use spork_pdf::spike;
use spork_qpdf::Composer;

/// QR payload of the spike sheet.
const SPIKE_PAYLOAD: &str = "SPORK1;doc=spike;p=1;n=1";

pub fn run(kind: &str) -> ExitCode {
    if kind != PROTOCOL.name {
        eprintln!("spork __worker: unknown worker kind `{kind}`");
        return ExitCode::from(2);
    }
    let program = format!("spork {}", env!("CARGO_PKG_VERSION"));
    match serve_streaming(PROTOCOL, &program, |request, emitter| {
        Reply::Continue(handle(request, emitter))
    }) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("spork __worker: {e}");
            ExitCode::FAILURE
        }
    }
}

fn handle(request: Request, emitter: &mut Emitter<'_, Request, Response>) -> Response {
    let result = match request {
        Request::Ping => Ok(Response::Pong),
        Request::PageCount { path } => page_count(Path::new(&path)).map_err(|e| e.to_string()),
        Request::Analyze {
            path,
            password,
            fallback_dpi,
        } => {
            return analysis(Path::new(&path), password.as_ref(), fallback_dpi, emitter);
        }
        Request::Compose { json, passwords } => return output(json, passwords, false, emitter),
        Request::ComposeStream { json, passwords } => {
            return output(json, passwords, true, emitter);
        }
        Request::Sheet { .. } => Err("sheet without a streamed output".to_owned()),
        Request::Commit => Err("commit without a running output".to_owned()),
        Request::ImposeSpike { source, output } => {
            spike::impose_two_up_with_qr(Path::new(&source), Path::new(&output), SPIKE_PAYLOAD)
                .map(|_| Response::Done)
                .map_err(|e| e.to_string())
        }
    };
    result.unwrap_or_else(|message| Response::Failed { message })
}

fn page_count(path: &Path) -> spork_qpdf::Result<Response> {
    let mut composer = Composer::new()?;
    let source = composer.open_source(path)?;
    let pages = composer.page_count(source)?;
    Ok(Response::PageCount {
        pages: pages as u64,
    })
}

/// Analyses a source, sending a progress frame per page.
fn analysis(
    path: &Path,
    password: Option<&Password>,
    fallback_dpi: Option<u32>,
    emitter: &mut Emitter<'_, Request, Response>,
) -> Response {
    let mut image = ImageOptions::default();
    if let Some(dpi) = fallback_dpi.filter(|&d| d > 0) {
        image.fallback_dpi = f64::from(dpi);
    }
    let mut progress = |done: usize, total: usize| {
        // A failed frame means the parent has gone: stop working.
        emitter
            .emit(&Response::Progress {
                done: done as u64,
                total: total as u64,
            })
            .is_ok()
            && !emitter.cancelled()
    };
    match analyze_with(path, password.map(|p| p.0.as_str()), &image, &mut progress) {
        Ok(analysis) => match serde_json::to_string(&analysis) {
            Ok(json) => Response::Analysis { json },
            Err(e) => Response::Failed {
                message: e.to_string(),
            },
        },
        Err(AnalyzeError::Pdf(spork_qpdf::Error::Password(message))) => {
            Response::PasswordRequired { message }
        }
        Err(AnalyzeError::Cancelled) => Response::Cancelled,
        Err(e) => Response::Failed {
            message: e.to_string(),
        },
    }
}

/// Writes the output files of a job, sending a progress frame per page and file. `streamed`
/// asks the parent for each sheet instead of taking them from the request.
fn output(
    json: String,
    passwords: Vec<SourcePassword>,
    streamed: bool,
    emitter: &mut Emitter<'_, Request, Response>,
) -> Response {
    let request: ComposeRequest = match serde_json::from_str(&json) {
        Ok(request) => request,
        Err(e) => {
            return Response::Failed {
                message: format!("compose request: {e}"),
            };
        }
    };
    // The text of a long streamed request is as large as its page list.
    drop(json);
    let mut by_source = BTreeMap::new();
    for SourcePassword { source, password } in passwords {
        match serde_json::from_value::<SourceId>(serde_json::Value::String(source.clone())) {
            Ok(id) => {
                by_source.insert(id, password.0);
            }
            Err(_) => {
                return Response::Failed {
                    message: format!("password for unknown source id {source}"),
                };
            }
        }
    }
    // Progress and sheet requests both talk to the parent, one at a time.
    let emitter = RefCell::new(emitter);
    let mut progress = |done: u64, total: u64| {
        let mut emitter = emitter.borrow_mut();
        if done == total {
            // The last step: every file is complete and no destination replaced yet. Go on
            // only when the parent says so, so that a cancel on this frame still holds.
            return matches!(
                emitter.ask(&Response::ReadyToCommit { done, total }),
                Ok(Some(Request::Commit))
            );
        }
        emitter.emit(&Response::Progress { done, total }).is_ok() && !emitter.cancelled()
    };
    let result = if streamed {
        let mut fetch = |index: u32| sheet(&mut emitter.borrow_mut(), index);
        compose_stream(&request, &by_source, &mut fetch, &mut progress)
    } else {
        compose(&request, &by_source, &mut progress)
    };
    match result {
        Ok(result) => match serde_json::to_string(&result) {
            Ok(json) => Response::Composed { json },
            Err(e) => Response::Failed {
                message: e.to_string(),
            },
        },
        Err(ComposeError::FilesExist(files)) => Response::FilesExist { files },
        Err(ComposeError::Password(id)) => Response::SourcePasswordRequired {
            source: id.to_string(),
        },
        Err(ComposeError::Cancelled) => Response::Cancelled,
        Err(e) => Response::Failed {
            message: e.to_string(),
        },
    }
}

/// Asks the parent for sheet `index`. A closed stdin or a broken pipe cancels the output.
fn sheet(
    emitter: &mut Emitter<'_, Request, Response>,
    index: u32,
) -> Result<ImposedSheet, ComposeError> {
    match emitter.ask(&Response::NeedSheet { index }) {
        Ok(Some(Request::Sheet { json: Some(json) })) => serde_json::from_str(&json)
            .map_err(|e| ComposeError::Missing(format!("readable sheet {index}: {e}"))),
        Ok(Some(Request::Sheet { json: None })) => {
            Err(ComposeError::Missing(format!("sheet {index}")))
        }
        Ok(Some(_)) => Err(ComposeError::Missing(format!(
            "sheet {index}: the parent sent another request"
        ))),
        Ok(None) | Err(_) => Err(ComposeError::Cancelled),
    }
}
