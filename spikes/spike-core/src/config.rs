// SPDX-License-Identifier: GPL-3.0-or-later

//! Command line of the spike programs and where they find worker, PDFium and test PDF.
//!
//! Lookup order: explicit option, next to the program (as the CI packs it), the source
//! checkout the program was built from (`target/`, `vendor/pdfium/`, `fixtures/generated/`).

use std::path::{Path, PathBuf};

use crate::thumbs::Sources;

/// Options of a spike program.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Worker, PDFium, PDF.
    pub sources: Sources,
    /// Run the pan/zoom drive once all thumbnails are loaded, print the result and exit.
    pub bench: bool,
    /// Length of the drive in seconds.
    pub bench_seconds: f64,
    /// Number of thumbnails (placements).
    pub count: usize,
    /// Largest thumbnail edge in pixels.
    pub edge: u32,
}

/// Usage text.
pub const USAGE: &str = "Optionen: [--bench] [--seconds <s>] [--pdf <datei>] [--worker <programm>] [--pdfium <bibliothek>] [--edge <px>]";

impl Config {
    /// Parses the process arguments.
    ///
    /// # Errors
    /// On unknown options or missing values; the text includes [`USAGE`].
    pub fn from_args() -> Result<Self, String> {
        Self::parse(std::env::args().skip(1))
    }

    /// Parses `args` (without the program name).
    ///
    /// # Errors
    /// On unknown options or missing values.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut pdf = None;
        let mut worker = None;
        let mut pdfium = None;
        let mut bench = false;
        let mut bench_seconds = 5.0;
        let mut edge = 256;
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let mut value = || {
                args.next()
                    .ok_or_else(|| format!("{arg}: Wert fehlt. {USAGE}"))
            };
            match arg.as_str() {
                "--bench" => bench = true,
                "--seconds" => {
                    bench_seconds = value()?
                        .parse()
                        .map_err(|_| format!("--seconds: keine Zahl. {USAGE}"))?;
                }
                "--edge" => {
                    edge = value()?
                        .parse()
                        .map_err(|_| format!("--edge: keine Zahl. {USAGE}"))?;
                }
                "--pdf" => pdf = Some(PathBuf::from(value()?)),
                "--worker" => worker = Some(PathBuf::from(value()?)),
                "--pdfium" => pdfium = Some(PathBuf::from(value()?)),
                _ => return Err(format!("Unbekannte Option {arg}. {USAGE}")),
            }
        }
        let here = program_dir();
        let worker = worker.unwrap_or_else(|| {
            here.join(format!(
                "spork-render-worker{}",
                std::env::consts::EXE_SUFFIX
            ))
        });
        let pdfium = pdfium.or_else(|| {
            let beside = here.join(spork_render::pdfium::library_file_name());
            if beside.is_file() {
                return Some(beside);
            }
            spork_render::pdfium::dev_library(&checkout()).filter(|p| p.is_file())
        });
        let pdf = pdf.unwrap_or_else(|| {
            let beside = here.join("book-1024.pdf");
            if beside.is_file() {
                beside
            } else {
                checkout().join("fixtures/generated/book-1024.pdf")
            }
        });
        Ok(Self {
            sources: Sources {
                worker,
                pdfium,
                pdf,
            },
            bench,
            bench_seconds,
            count: crate::session::PLACEMENTS,
            edge,
        })
    }
}

fn program_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default()
}

/// The source checkout this crate was compiled in (may not exist on other machines).
fn checkout() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_options() {
        let args = [
            "--bench",
            "--seconds",
            "2",
            "--pdf",
            "x.pdf",
            "--edge",
            "128",
        ];
        let c = Config::parse(args.map(String::from)).unwrap();
        assert!(c.bench);
        assert!((c.bench_seconds - 2.0).abs() < 1e-9);
        assert_eq!(c.sources.pdf, PathBuf::from("x.pdf"));
        assert_eq!(c.edge, 128);
        assert!(Config::parse(["--nope".to_owned()]).is_err());
        assert!(Config::parse(["--pdf".to_owned()]).is_err());
    }
}
