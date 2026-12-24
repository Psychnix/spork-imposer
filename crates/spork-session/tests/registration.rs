// SPDX-License-Identifier: GPL-3.0-or-later

//! The output file list (slice `output_files`), the registration test sheet and the
//! calibration of the duplex registration (`calibrate_registration`) through the session.

#[path = "../../spork-engine/tests/common/mod.rs"]
mod common;

use std::sync::Arc;

use common::{TestJob, layout_id};
use spork_engine::output::SheetOutline;
use spork_engine::registration::{MeasurePoint, Reading};
use spork_expr::Template;
use spork_geom::{Length, Point, Size, Transform};
use spork_library::{Library, embed_snapshots};
use spork_model::analysis::{ANALYSIS_VERSION, PreflightReport, SourceAnalysis};
use spork_model::layout::{
    DuplexMode, DuplexOffset, FillLastSheet, Generator, NUpOrder, WorkStyle,
};
use spork_model::output::SplitMode;
use spork_model::{AssetId, Job, RenderContext};
use spork_session::{
    Command, DocId, Identity, RegistrationPoint, RegistrationReading, Request, Response, Session,
    Slice, SliceData, registration_sheet,
};

const MM: f64 = 72.0 / 25.4;

/// Four A5 pages, duplex pairs, one up on a digital press sheet: two sheets with a back.
fn duplex() -> TestJob {
    let mut t = TestJob::new(4, (148.0, 210.0), 3.0).layout(
        Generator::NUpSequential {
            rows: 1,
            cols: 1,
            slot_size: Size::new(Length::mm(154.0), Length::mm(216.0)),
            order: NUpOrder::ZRow,
            copies_per_page: 1,
            fill_last_sheet: FillLastSheet::Blank,
            duplex_mode: DuplexMode::DuplexPairs,
        },
        (320.0, 450.0),
        WorkStyle::WorkAndBack,
    );
    t.job.meta.name = "karten".into();
    t.last_layout().sheet.press = Some(AssetId::new("press.digital-32x45").unwrap());
    // The presets the job holds: the engine of the test and `registration_sheet` read them.
    let mut embedded = t.job.clone();
    assert!(embed_snapshots(&mut embedded, &Library::builtin()).is_empty());
    t.job = embedded;
    t.library = t.job.overrides.clone();
    t
}

fn session(t: &TestJob) -> (Session, DocId) {
    let mut s = Session::new(Arc::new(Library::builtin()), Identity::default())
        .with_context(RenderContext::default);
    for (id, meta) in &t.sources {
        s.add_analysis(SourceAnalysis {
            version: ANALYSIS_VERSION,
            sha256: t.job.source(*id).unwrap().sha256.clone(),
            size: 1,
            meta: meta.clone(),
            report: PreflightReport::default(),
        });
    }
    let Response::Opened { doc, .. } = s
        .handle(Request::New {
            name: String::new(),
        })
        .unwrap()
    else {
        panic!("not opened");
    };
    let mut job = t.job.clone();
    job.id = s.document(doc).unwrap().job().id;
    s.handle(Request::Dispatch {
        doc,
        command: Command::ReplaceJob { job: Box::new(job) },
        if_revision: None,
    })
    .unwrap();
    s.settle();
    (s, doc)
}

fn output_files(s: &mut Session, doc: DocId, dir: Option<&str>) -> Vec<spork_session::OutputFile> {
    let Response::Slice {
        data: SliceData::OutputFiles { files },
        ..
    } = s
        .handle(Request::GetSlice {
            doc,
            slice: Slice::OutputFiles {
                dir: dir.map(str::to_owned),
            },
        })
        .unwrap()
    else {
        panic!("not the output files");
    };
    files
}

#[test]
fn the_output_files_are_named_as_the_command_line_names_them() {
    let mut t = duplex();
    t.job.output.split = SplitMode::PerSheet;
    t.job.output.file_name = Template::parse("{job.name}-{sheet.index}.pdf").unwrap();
    let (mut s, doc) = session(&t);
    let files = output_files(&mut s, doc, None);
    assert_eq!(files.len(), 2);
    for (i, file) in files.iter().enumerate() {
        assert_eq!(file.name, format!("karten-{}.pdf", i + 1));
        assert_eq!(file.layout, Some(layout_id(0)));
        assert_eq!((file.sheets, file.pages), (1, 2), "front and back");
        assert!(!file.exists);
    }

    // The default: one file with every page.
    let t = duplex();
    let (mut s, doc) = session(&t);
    let files = output_files(&mut s, doc, None);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].name, "karten.pdf");
    assert_eq!(files[0].layout, Some(layout_id(0)));
    assert_eq!((files[0].sheets, files[0].pages), (2, 4));

    // A single side per file, repeated names numbered.
    let mut t = duplex();
    t.job.output.split = SplitMode::PerSide;
    let (mut s, doc) = session(&t);
    let names: Vec<String> = output_files(&mut s, doc, None)
        .into_iter()
        .map(|f| f.name)
        .collect();
    assert_eq!(
        names,
        ["karten.pdf", "karten-2.pdf", "karten-3.pdf", "karten-4.pdf"]
    );
}

#[test]
fn each_output_file_names_the_sheet_and_side_of_its_first_page() {
    // One side per file: front and back of sheet 1, then of sheet 2.
    let mut t = duplex();
    t.job.output.split = SplitMode::PerSide;
    let (mut s, doc) = session(&t);
    let first: Vec<(u32, spork_geom::Side)> = output_files(&mut s, doc, None)
        .iter()
        .map(|f| {
            let sheet = f.first_sheet.expect("a sheet");
            assert_eq!(sheet.layout, layout_id(0));
            (sheet.index, f.first_side.expect("a side"))
        })
        .collect();
    use spork_geom::Side::{Back, Front};
    assert_eq!(first, [(0, Front), (0, Back), (1, Front), (1, Back)]);
}

#[test]
fn existing_files_are_only_looked_for_in_the_folder_given() {
    let mut t = duplex();
    t.job.output.split = SplitMode::PerSheet;
    t.job.output.file_name = Template::parse("{job.name}-{sheet.index}.pdf").unwrap();
    let (mut s, doc) = session(&t);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("karten-2.pdf"), b"x").unwrap();
    let dir_text = dir.path().display().to_string();
    let exists: Vec<bool> = output_files(&mut s, doc, Some(&dir_text))
        .iter()
        .map(|f| f.exists)
        .collect();
    assert_eq!(exists, [false, true]);
    let without: Vec<bool> = output_files(&mut s, doc, None)
        .iter()
        .map(|f| f.exists)
        .collect();
    assert_eq!(without, [false, false]);
}

#[test]
fn the_output_files_follow_a_change_of_the_job() {
    let t = duplex();
    let (mut s, doc) = session(&t);
    assert_eq!(output_files(&mut s, doc, None).len(), 1);
    let mut job = s.document(doc).unwrap().job().as_ref().clone();
    job.output.split = SplitMode::PerSheet;
    s.handle(Request::Dispatch {
        doc,
        command: Command::ReplaceJob { job: Box::new(job) },
        if_revision: None,
    })
    .unwrap();
    s.settle();
    assert_eq!(output_files(&mut s, doc, None).len(), 2);
}

fn calibrate(
    s: &mut Session,
    doc: DocId,
    readings: Vec<RegistrationReading>,
) -> Result<(DuplexOffset, f64), spork_session::RpcError> {
    match s.handle(Request::CalibrateRegistration {
        doc,
        layout: layout_id(0),
        readings,
    })? {
        Response::Registration { offset, residual } => Ok((offset, residual)),
        other => panic!("{other:?}"),
    }
}

const POINTS: [RegistrationPoint; 5] = [
    RegistrationPoint::A,
    RegistrationPoint::B,
    RegistrationPoint::C,
    RegistrationPoint::D,
    RegistrationPoint::E,
];

fn reading(point: RegistrationPoint, x: f64, y: f64) -> RegistrationReading {
    RegistrationReading {
        point,
        x: Some(Length::mm(x)),
        y: Some(Length::mm(y)),
    }
}

fn mm_of(l: Length) -> f64 {
    l.to_pt() / MM
}

#[test]
fn zero_readings_keep_the_correction_as_it_is() {
    let (mut s, doc) = session(&duplex());
    let readings = POINTS.iter().map(|&p| reading(p, 0.0, 0.0)).collect();
    let (offset, residual) = calibrate(&mut s, doc, readings).unwrap();
    assert!(mm_of(offset.dx).abs() < 1e-6, "{offset:?}");
    assert!(mm_of(offset.dy).abs() < 1e-6, "{offset:?}");
    assert!(offset.rotation.abs() < 1e-9, "{offset:?}");
    assert!((offset.scale_x - 1.0).abs() < 1e-9 && (offset.scale_y - 1.0).abs() < 1e-9);
    assert!(offset.shear.abs() < 1e-9);
    assert!(residual.abs() < 1e-9);
}

#[test]
fn a_constant_reading_gives_a_shift() {
    let (mut s, doc) = session(&duplex());
    let readings = POINTS.iter().map(|&p| reading(p, 0.5, -0.3)).collect();
    let (offset, residual) = calibrate(&mut s, doc, readings).unwrap();
    assert!(residual < 1e-6, "{residual}");
    let shift = (mm_of(offset.dx)).hypot(mm_of(offset.dy));
    assert!((shift - 0.5_f64.hypot(0.3)).abs() < 1e-6, "{offset:?}");
    assert!(offset.rotation.abs() < 1e-6 && (offset.scale_x - 1.0).abs() < 1e-9);
}

#[test]
fn too_few_readings_give_an_error() {
    let (mut s, doc) = session(&duplex());
    // X only at A, E and C, which lie on one line; Y everywhere.
    let readings = POINTS
        .iter()
        .map(|&p| RegistrationReading {
            point: p,
            x: matches!(
                p,
                RegistrationPoint::A | RegistrationPoint::E | RegistrationPoint::C
            )
            .then(|| Length::mm(0.1)),
            y: Some(Length::mm(0.1)),
        })
        .collect();
    let err = calibrate(&mut s, doc, readings).unwrap_err();
    assert_eq!(err.code, "too-few-readings");
    let err = calibrate(&mut s, doc, Vec::new()).unwrap_err();
    assert_eq!(err.code, "too-few-readings");
}

#[test]
fn a_layout_without_press_or_sheet_or_a_missing_document_has_its_own_error() {
    let mut t = duplex();
    t.last_layout().sheet.press = None;
    let (mut s, doc) = session(&t);
    let readings: Vec<_> = POINTS.iter().map(|&p| reading(p, 0.0, 0.0)).collect();
    assert_eq!(
        calibrate(&mut s, doc, readings.clone()).unwrap_err().code,
        "no-press"
    );
    let (mut s, _) = session(&duplex());
    assert_eq!(
        calibrate(&mut s, DocId(99), readings.clone())
            .unwrap_err()
            .code,
        "no-such-document"
    );
    // A layout the job does not have has no press either.
    let (mut s, doc) = session(&duplex());
    let err = s
        .handle(Request::CalibrateRegistration {
            doc,
            layout: layout_id(7),
            readings,
        })
        .unwrap_err();
    assert_eq!(err.code, "no-press");
}

#[test]
fn a_layout_without_sheet_or_with_a_small_one_gives_no_test_sheet() {
    let t = duplex();
    // No sheet: the outlines hold none of the layout.
    let err = registration_sheet(&t.job, layout_id(0), &[], ["", ""]).unwrap_err();
    assert_eq!(err.code(), "no-sheet");
    // A sheet whose printable area is below 80 mm.
    let mut outlines = t.plan().outlines();
    outlines[0].paper_rect = spork_geom::Rect::new(0.0, 0.0, 85.0 * MM, 450.0 * MM);
    let err = registration_sheet(&t.job, layout_id(0), &outlines, ["", ""]).unwrap_err();
    assert_eq!(err.code(), "test-sheet-too-small");
}

/// The readings the operator takes when the press prints the back output page shifted by
/// `error` (the engine tests' `simulate`).
fn simulate(job: &Job, error: Transform) -> Vec<Reading> {
    let t = duplex();
    let outlines: Vec<SheetOutline> = t.plan().outlines();
    let sheet = registration_sheet(job, layout_id(0), &outlines, ["", ""]).unwrap();
    let (imposed, back) = (sheet.sheet(), sheet.back());
    let paper = imposed.paper_rect;
    let size = Size::new(paper.width(), paper.height());
    let page = back.turn.rotate_size(size);
    // What the press prints: the correction in force first, then its own error.
    let old = back
        .registration
        .as_deref()
        .map_or(Transform::IDENTITY, |r| r.transform(page));
    let printed = old.then(error);
    let placed = Transform::quadrant_in_place(back.turn, size);
    let unplaced = placed.inverse().unwrap();
    let to_back = Transform::mirror_x(paper.x1);
    let seen = |l: Point| {
        let q = placed.apply(to_back.apply(l));
        to_back.apply(unplaced.apply(printed.apply(q)))
    };
    MeasurePoint::ALL
        .iter()
        .map(|&point| {
            let p = point.locate(imposed.printable_rect);
            let at_x = Point::new(p.x, p.y + 5.0 * MM);
            let at_y = Point::new(p.x + 5.0 * MM, p.y);
            Reading {
                point,
                x: Some(Length::mm((seen(at_x).x - at_x.x) / MM)),
                y: Some(Length::mm((seen(at_y).y - at_y.y) / MM)),
            }
        })
        .collect()
}

fn as_wire(readings: &[Reading]) -> Vec<RegistrationReading> {
    readings
        .iter()
        .map(|r| RegistrationReading {
            point: POINTS[MeasurePoint::ALL
                .iter()
                .position(|p| *p == r.point)
                .unwrap()],
            x: r.x,
            y: r.y,
        })
        .collect()
}

#[test]
fn the_calibrated_correction_cancels_the_press_error() {
    let t = duplex();
    let error = Transform::translate(0.8 * MM, -0.55 * MM);
    let (mut s, doc) = session(&t);
    let readings = simulate(&t.job, error);
    let (offset, residual) = calibrate(&mut s, doc, as_wire(&readings)).unwrap();
    assert!(residual < 1e-6, "{residual}");

    // Apply it to the layout and print again with the same physical error: nothing to read.
    let mut corrected = t.job.clone();
    corrected.layouts[0].sheet.back_registration = Some(offset);
    let again = simulate(&corrected, error);
    for r in &again {
        for v in [r.x.unwrap(), r.y.unwrap()] {
            assert!(mm_of(v).abs() < 1e-6, "{r:?}");
        }
    }
    // The session agrees: the new test sheet gives the same correction again.
    let mut job = s.document(doc).unwrap().job().as_ref().clone();
    job.layouts[0].sheet.back_registration = Some(offset);
    s.handle(Request::Dispatch {
        doc,
        command: Command::ReplaceJob { job: Box::new(job) },
        if_revision: None,
    })
    .unwrap();
    s.settle();
    let (second, residual) = calibrate(&mut s, doc, as_wire(&again)).unwrap();
    assert!(residual < 1e-6);
    assert!(
        (mm_of(second.dx) - mm_of(offset.dx)).abs() < 1e-6,
        "{second:?} {offset:?}"
    );
    assert!(
        (mm_of(second.dy) - mm_of(offset.dy)).abs() < 1e-6,
        "{second:?} {offset:?}"
    );
}

#[test]
fn the_output_files_are_named_with_the_time_of_the_next_export() {
    use std::sync::atomic::{AtomicI64, Ordering};
    let day = 86_400;
    let now = Arc::new(AtomicI64::new(0));
    let mut t = duplex();
    t.job.output.file_name = Template::parse("{job.name}-{date:%Y-%m-%d}.pdf").unwrap();
    let (s, doc) = session(&t);
    let clock = Arc::clone(&now);
    let mut s = s.with_context(move || RenderContext {
        now: clock.load(Ordering::SeqCst),
        ..RenderContext::default()
    });
    // A day after the job was opened, the list names the files an export writes today.
    now.store(day, Ordering::SeqCst);
    let files = output_files(&mut s, doc, None);
    assert_eq!(files[0].name, "karten-1970-01-02.pdf");
}
