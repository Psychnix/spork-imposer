// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork __worker pdf`: answers PDF requests from app or service (ADR-0014).
//! stdout carries protocol frames only; diagnostics go to stderr.

use std::path::Path;
use std::process::ExitCode;

use spork_ipc::pdf::{PROTOCOL, Request, Response};
use spork_ipc::{Emitter, Password, Reply, serve_streaming};
use spork_pdf::analyze::{AnalyzeError, analyze_with};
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

fn handle(request: Request, emitter: &mut Emitter<'_, Response>) -> Response {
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
    emitter: &mut Emitter<'_, Response>,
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
        Err(e) => Response::Failed {
            message: e.to_string(),
        },
    }
}
