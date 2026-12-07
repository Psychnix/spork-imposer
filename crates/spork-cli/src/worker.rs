// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork __worker pdf`: answers PDF requests from app or service (ADR-0014).
//! stdout carries protocol frames only; diagnostics go to stderr.

use std::path::Path;
use std::process::ExitCode;

use spork_ipc::pdf::{PROTOCOL, Request, Response};
use spork_ipc::{Reply, serve};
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
    match serve(PROTOCOL, &program, |request| {
        Reply::Continue(handle(request))
    }) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("spork __worker: {e}");
            ExitCode::FAILURE
        }
    }
}

fn handle(request: Request) -> Response {
    let result = match request {
        Request::Ping => Ok(Response::Pong),
        Request::PageCount { path } => page_count(Path::new(&path)).map_err(|e| e.to_string()),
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
