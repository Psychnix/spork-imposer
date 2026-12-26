// SPDX-License-Identifier: GPL-3.0-or-later

//! `gen-examples`: the example jobs complete with their source files
//! (`docs/specs/ui/files.md` 7.3 and 8.1). The jobs are committed in
//! `resources/examples/<name>/job.spork`; the PDFs are not, they are made by the generator of
//! the fixtures, byte-identical on every run.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::gen_fixtures::{Fixture, Layout, build_pdf, mm_page, repeat};

/// Command line options of `gen-examples`.
#[derive(Debug, clap::Args)]
pub struct Args {
    /// Output directory, one folder per example.
    #[arg(long)]
    out: PathBuf,
}

/// The pages of the source of each example. The file is `sources/<name>.pdf`.
fn sources() -> Vec<Fixture> {
    let page =
        |format, w, h, bleed, count| repeat(&mm_page(format, w, h, bleed, Layout::Bleed), count);
    vec![
        Fixture {
            name: "brochure-a5",
            pages: page("A5 148x210mm", 148.0, 210.0, 3.0, 16),
        },
        Fixture {
            name: "business-cards",
            pages: page("Business card 85x55mm", 85.0, 55.0, 2.0, 2),
        },
        Fixture {
            name: "folded-flyer",
            // The open sheet, front and back: three panels of 99 mm on each side.
            pages: page("Flyer open 297x210mm", 297.0, 210.0, 3.0, 2),
        },
    ]
}

/// Writes every example into `out`.
fn write(out: &Path) -> Result<(), String> {
    let committed = crate::workspace_root().join("resources").join("examples");
    for fixture in sources() {
        let dir = out.join(fixture.name);
        let pdfs = dir.join("sources");
        fs::create_dir_all(&pdfs).map_err(|e| format!("{}: {e}", pdfs.display()))?;
        let pdf = pdfs.join(format!("{}.pdf", fixture.name));
        fs::write(&pdf, build_pdf(&fixture)).map_err(|e| format!("{}: {e}", pdf.display()))?;
        let from = committed.join(fixture.name).join("job.spork");
        let to = dir.join("job.spork");
        // Writing into the folder of the repository, the job is there already.
        let same = fs::canonicalize(&from).ok() == fs::canonicalize(&to).ok() && to.exists();
        if !same {
            fs::copy(&from, &to).map_err(|e| format!("{}: {e}", from.display()))?;
        }
    }
    Ok(())
}

pub fn run(args: &Args) -> ExitCode {
    match write(&args.out) {
        Ok(()) => {
            println!("examples written to {}", args.out.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("gen-examples: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use sha2::{Digest, Sha256};
    use spork_library::Library;
    use spork_model::Severity;
    use spork_model::job::SourceStatus;
    use spork_session::{
        Identity, ProcessWorkers, Request, Response, Session, Slice, SliceData, TaskSpec, Workers,
    };

    use super::*;

    /// The committed jobs name exactly the files the generator writes, by path relative to the
    /// job, size and checksum, and no file of this machine.
    #[test]
    fn the_committed_jobs_match_the_generated_sources() {
        for fixture in sources() {
            let job = crate::workspace_root()
                .join("resources/examples")
                .join(fixture.name)
                .join("job.spork");
            let text = fs::read_to_string(&job).expect("the committed job");
            let value: serde_json::Value = serde_json::from_str(&text).expect("JSON");
            let listed = value["sources"].as_array().expect("sources");
            assert_eq!(listed.len(), 1, "{}", fixture.name);
            let relative = format!("sources/{}.pdf", fixture.name);
            assert_eq!(listed[0]["path_rel"], relative.as_str());
            assert_eq!(listed[0]["path_abs"], relative.as_str());
            let pdf = build_pdf(&fixture);
            assert_eq!(listed[0]["size"], pdf.len() as u64, "{}", fixture.name);
            let sha: String = Sha256::digest(&pdf)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            assert_eq!(listed[0]["sha256"], sha.as_str(), "{}", fixture.name);
        }
    }

    #[test]
    fn two_runs_write_the_same_files() {
        let dir = tempfile::tempdir().expect("a folder");
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        write(&a).expect("written");
        write(&b).expect("written");
        for fixture in sources() {
            for file in [
                "job.spork".to_owned(),
                format!("sources/{}.pdf", fixture.name),
            ] {
                let one = fs::read(a.join(fixture.name).join(&file)).expect("a file");
                let two = fs::read(b.join(fixture.name).join(&file)).expect("a file");
                assert_eq!(one, two, "{file}");
            }
        }
    }

    /// The `spork` program of the build: the session starts it to read PDFs.
    fn spork() -> PathBuf {
        let exe = std::env::current_exe().expect("the test binary");
        let name = format!("spork{}", std::env::consts::EXE_SUFFIX);
        exe.ancestors()
            .skip(1)
            .map(|dir| dir.join(&name))
            .find(|path| path.is_file())
            .unwrap_or_else(|| exe.with_file_name(&name))
    }

    /// Each example opens in a real session with real workers, its sources are unchanged and
    /// its layout has sheets.
    #[test]
    fn every_example_opens_and_imposes_in_a_session() {
        let spork = spork();
        if !spork.is_file() {
            let reason = format!("needs {}", spork.display());
            assert!(
                !std::env::var("SPORK_REQUIRE_FIXTURES").is_ok_and(|v| v == "1"),
                "{reason}"
            );
            println!("SKIPPED: {reason}");
            return;
        }
        let dir = tempfile::tempdir().expect("a folder");
        write(dir.path()).expect("written");
        for fixture in sources() {
            let workers = ProcessWorkers {
                cli: spork.clone(),
                render: None,
                pdfium: None,
            };
            let mut session = Session::new(Arc::new(Library::builtin()), Identity::default())
                .with_workers(Arc::new(workers) as Arc<dyn Workers>);
            let path = dir.path().join(fixture.name).join("job.spork");
            let Ok(Response::Opened { doc, .. }) = session.handle(Request::Open {
                path: path.display().to_string(),
                read_only: true,
                take_over_lock: false,
                unpack_to: None,
            }) else {
                panic!("{}: does not open", fixture.name);
            };
            // What the app does after opening the copy of an example.
            session
                .handle(Request::StartTask {
                    task: Box::new(TaskSpec::AnalyzeSources { doc }),
                })
                .expect("started");
            assert!(session.wait_for_tasks(Duration::from_secs(120)));
            let Ok(Response::Slice {
                data: SliceData::Sources { sources },
                ..
            }) = session.handle(Request::GetSlice {
                doc,
                slice: Slice::Sources,
            })
            else {
                panic!("{}: no sources", fixture.name);
            };
            assert!(
                sources.iter().all(|s| s.status == SourceStatus::Ok),
                "{}: {sources:?}",
                fixture.name
            );
            let imposed = session.handle(Request::GetSlice {
                doc,
                slice: Slice::Imposed { layout: None },
            });
            let Ok(Response::Slice {
                data: SliceData::Imposed { sheets, .. },
                ..
            }) = imposed
            else {
                panic!("{}: not imposed: {imposed:?}", fixture.name);
            };
            assert!(!sheets.is_empty(), "{}: no sheets", fixture.name);
            let layout = sheets[0].id.layout;
            let sheet = session.handle(Request::GetSlice {
                doc,
                slice: Slice::Sheet { layout, index: 0 },
            });
            let Ok(Response::Slice {
                data: SliceData::Sheet { sheet, issues },
                ..
            }) = sheet
            else {
                panic!("{}: no sheet: {sheet:?}", fixture.name);
            };
            assert!(
                sheet.front.placements.iter().any(|p| p.source.is_some()),
                "{}: an empty sheet",
                fixture.name
            );
            let errors: Vec<_> = issues
                .iter()
                .filter(|i| i.severity == Severity::Error)
                .collect();
            assert!(errors.is_empty(), "{}: {errors:?}", fixture.name);
        }
    }
}
