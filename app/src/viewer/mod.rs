// SPDX-License-Identifier: GPL-3.0-or-later

//! The spike-through viewer ("Durchstich-Viewer", M4): open a PDF, choose a template, look at the
//! sheets, export. No design: it exists to check the engine by eye. It stays as
//! `spork-app --viewer` (and `--check` for CI) until the app does what it does (M9).
//!
//! Usage: `spork-app --viewer [<pdf>] [--lang de|en] [--pdf-worker <spork>]
//! [--worker <render-worker>] [--pdfium <library>] [--check <pdf>]`. `--check` runs the whole
//! pipeline without a window.

mod app;
mod check;
mod export;
mod fonts;
mod job;
mod presets;
mod sheet_view;
mod texts;
mod workers;

use std::path::PathBuf;
use std::process::ExitCode;

use spork_i18n::Lang;

/// Command line.
#[derive(Debug, Default, PartialEq, Eq)]
struct Args {
    pdf: Option<PathBuf>,
    lang: Lang,
    pdf_worker: Option<PathBuf>,
    render_worker: Option<PathBuf>,
    pdfium: Option<PathBuf>,
    check: Option<PathBuf>,
}

const USAGE: &str = "Aufruf: spork-app --viewer [<pdf>] [--lang de|en] [--pdf-worker <spork>] [--worker <spork-render-worker>] [--pdfium <bibliothek>] [--check <pdf>]";

impl Args {
    fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut out = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let mut value = || {
                args.next()
                    .ok_or_else(|| format!("{arg}: Wert fehlt. {USAGE}"))
            };
            match arg.as_str() {
                "--lang" => {
                    let tag = value()?;
                    out.lang = Lang::from_tag(&tag)
                        .ok_or_else(|| format!("--lang {tag}: nur de oder en. {USAGE}"))?;
                }
                "--pdf-worker" => out.pdf_worker = Some(PathBuf::from(value()?)),
                "--worker" => out.render_worker = Some(PathBuf::from(value()?)),
                "--pdfium" => out.pdfium = Some(PathBuf::from(value()?)),
                "--check" => out.check = Some(PathBuf::from(value()?)),
                "--help" | "-h" => return Err(USAGE.to_owned()),
                other if other.starts_with("--") => {
                    return Err(format!("Unbekannte Option {other}. {USAGE}"));
                }
                _ if out.pdf.is_none() => out.pdf = Some(PathBuf::from(arg)),
                _ => return Err(format!("Nur eine PDF-Datei. {USAGE}")),
            }
        }
        Ok(out)
    }
}

struct Viewer(app::App);

impl eframe::App for Viewer {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.ui(ui);
    }
}

/// Runs the viewer with its command line (without `--viewer`).
pub fn run(args: impl IntoIterator<Item = String>) -> ExitCode {
    let args = match Args::parse(args) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(64);
        }
    };
    let paths = workers::Paths::discover(args.pdf_worker, args.render_worker, args.pdfium);
    if let Some(pdf) = &args.check {
        return check::run(&paths, pdf);
    }
    let texts = texts::Texts::new(args.lang);
    let title = texts.get("app-title");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(&title)
            .with_app_id("spork-imposer-viewer")
            .with_inner_size([1400.0, 900.0]),
        ..eframe::NativeOptions::default()
    };
    let pdf = args.pdf;
    let lang = args.lang;
    let result = eframe::run_native(
        &title,
        options,
        Box::new(move |cc| {
            fonts::install(&cc.egui_ctx);
            let mut app = app::App::new(cc.egui_ctx.clone(), lang, paths);
            if let Some(pdf) = pdf {
                app.open(&pdf);
            }
            Ok(Box::new(Viewer(app)))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!(
                "{}",
                texts.fmt("app-start-failed", &[("error", &e.to_string())])
            );
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Args, String> {
        Args::parse(args.iter().map(|a| (*a).to_owned()))
    }

    #[test]
    fn parses_the_options() {
        let args = parse(&[
            "x.pdf", "--lang", "en", "--pdfium", "lib", "--check", "y.pdf",
        ])
        .expect("valid");
        assert_eq!(args.pdf, Some(PathBuf::from("x.pdf")));
        assert_eq!(args.lang, Lang::En);
        assert_eq!(args.pdfium, Some(PathBuf::from("lib")));
        assert_eq!(args.check, Some(PathBuf::from("y.pdf")));
        assert!(parse(&["--nope"]).is_err());
        assert!(parse(&["--lang"]).is_err());
        assert!(parse(&["--lang", "fr"]).is_err());
        assert!(parse(&["a.pdf", "b.pdf"]).is_err());
    }
}
