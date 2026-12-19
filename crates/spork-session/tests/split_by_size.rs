// SPDX-License-Identifier: GPL-3.0-or-later

//! "One layout per size" (`docs/specs/ui/panels-core.md` 1.3 PC1): the fix of the finding
//! `I_MIXED_PAGE_SIZES`. The session asks the engine for the split and applies it as one step.

#[path = "../../spork-engine/tests/common/mod.rs"]
mod common;

use std::sync::Arc;

use common::{MM, SOURCE, TestJob, id, layout_id};
use spork_geom::{Length, Rect, Size};
use spork_library::Library;
use spork_model::analysis::{ANALYSIS_VERSION, PreflightReport, SourceAnalysis};
use spork_model::layout::{AssignRule, DuplexMode, FillLastSheet, Generator, NUpOrder, WorkStyle};
use spork_model::{IssueCode, RenderContext, SourceId};
use spork_session::{Command, DocId, Identity, Request, Response, Session, Slice, SliceData};

const A4: (f64, f64) = (210.0, 297.0);
const A5: (f64, f64) = (148.0, 210.0);

fn nup(rows: u32, cols: u32, (w, h): (f64, f64)) -> Generator {
    Generator::NUpSequential {
        rows,
        cols,
        slot_size: Size::new(Length::mm(w), Length::mm(h)),
        order: NUpOrder::ZRow,
        copies_per_page: 1,
        fill_last_sheet: FillLastSheet::Blank,
        duplex_mode: DuplexMode::Off,
    }
}

/// Gives source page `page` (0-based) the trimmed size `size_mm` with 3 mm of bleed.
fn resize(t: &mut TestJob, page: usize, size_mm: (f64, f64)) {
    let (w, h) = (size_mm.0 * MM, size_mm.1 * MM);
    let b = 3.0 * MM;
    let meta = t.sources.get_mut(&SourceId(id(SOURCE))).unwrap();
    let boxes = &mut meta.pages[page].boxes;
    boxes.media = Rect::new(0.0, 0.0, w + 2.0 * b, h + 2.0 * b);
    boxes.bleed = Some(boxes.media);
    boxes.trim = Some(Rect::new(b, b, b + w, b + h));
}

/// Six pages, the third and fifth A5, the rest A4, on a 2-up layout for A4.
fn mixed() -> TestJob {
    let mut t = TestJob::new(6, A4, 3.0).layout(nup(1, 2, A4), (450.0, 320.0), WorkStyle::Simplex);
    resize(&mut t, 2, A5);
    resize(&mut t, 4, A5);
    t
}

fn open(t: &TestJob) -> (Session, DocId) {
    let mut s = Session::new(Arc::new(Library::builtin()), Identity::default())
        .with_context(RenderContext::default);
    for (id, meta) in &t.sources {
        let sha = t.job.source(*id).unwrap().sha256.clone();
        s.add_analysis(SourceAnalysis {
            version: ANALYSIS_VERSION,
            sha256: sha,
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
    s.take_events();
    (s, doc)
}

fn split(s: &mut Session, doc: DocId, layout: u32) -> Result<Response, spork_session::RpcError> {
    s.handle(Request::SplitLayoutBySize {
        doc,
        layout: layout_id(layout.into()),
        if_revision: None,
    })
}

fn issues(s: &mut Session, doc: DocId) -> Vec<IssueCode> {
    s.settle();
    match s
        .handle(Request::GetSlice {
            doc,
            slice: Slice::Issues,
        })
        .unwrap()
    {
        Response::Slice {
            data: SliceData::Issues { issues, hidden: 0 },
            ..
        } => issues.into_iter().map(|i| i.code).collect(),
        other => panic!("unexpected {other:?}"),
    }
}

fn history(s: &mut Session, doc: DocId) -> Vec<String> {
    match s.handle(Request::GetHistory { doc }).unwrap() {
        Response::History { items, .. } => items.into_iter().map(|i| i.label.key).collect(),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn a_layout_with_two_sizes_becomes_two_layouts_in_one_step() {
    let t = mixed();
    let (mut s, doc) = open(&t);
    assert!(issues(&mut s, doc).contains(&IssueCode::MixedPageSizes));
    let before = Arc::clone(s.document(doc).unwrap().job());
    let steps = history(&mut s, doc).len();

    let Response::Done { revision } = split(&mut s, doc, 0).unwrap() else {
        panic!("not done");
    };
    assert_eq!(revision, s.document(doc).unwrap().revision());
    assert_eq!(
        history(&mut s, doc).len(),
        steps + 1,
        "one step of the history, however many commands"
    );

    let job = Arc::clone(s.document(doc).unwrap().job());
    assert_eq!(job.layouts.len(), 2);
    // The first keeps the identity and the place, the copy follows right behind it.
    assert_eq!(job.layouts[0].id, layout_id(0));
    assert_ne!(job.layouts[1].id, layout_id(0));
    assert_eq!(job.layouts[1].name, "Layout 0 (148 × 210 mm)");
    for l in &job.layouts {
        assert!(
            matches!(l.assignment.rules.as_slice(), [AssignRule::PageSize { .. }]),
            "{:?}",
            l.assignment.rules
        );
    }
    assert_eq!(
        history(&mut s, doc).last().unwrap(),
        "history-split-by-size"
    );
    let codes = issues(&mut s, doc);
    assert!(
        !codes.contains(&IssueCode::MixedPageSizes)
            && !codes.contains(&IssueCode::PageSizeMismatch),
        "{codes:?}"
    );

    // One undo brings the single layout back, exactly as it was.
    s.handle(Request::Undo { doc }).unwrap();
    assert_eq!(
        s.document(doc).unwrap().job().layouts,
        before.layouts,
        "undo restores the layout"
    );
}

#[test]
fn the_other_layouts_keep_their_places() {
    let mut t = mixed();
    t = t.layout(nup(2, 2, A5), (450.0, 320.0), WorkStyle::Simplex);
    let (mut s, doc) = open(&t);
    let Response::Done { .. } = split(&mut s, doc, 0).unwrap() else {
        panic!("not done");
    };
    let job = s.document(doc).unwrap().job();
    let ids: Vec<_> = job.layouts.iter().map(|l| l.id).collect();
    assert_eq!(ids.len(), 3);
    assert_eq!(ids[0], layout_id(0));
    assert_eq!(
        ids[2],
        layout_id(1),
        "the copy goes behind the original only"
    );
}

#[test]
fn a_layout_of_one_size_cannot_be_split() {
    let t = TestJob::new(4, A4, 3.0).layout(nup(1, 2, A4), (450.0, 320.0), WorkStyle::Simplex);
    let (mut s, doc) = open(&t);
    let r0 = s.document(doc).unwrap().revision();
    let refused = split(&mut s, doc, 0).unwrap_err();
    assert_eq!(refused.code, "nothing-to-split");
    assert_eq!(s.document(doc).unwrap().revision(), r0);
    assert!(
        history(&mut s, doc)
            .iter()
            .all(|k| k != "history-split-by-size")
    );
}

#[test]
fn an_unknown_layout_and_a_stale_revision_are_refused() {
    let t = mixed();
    let (mut s, doc) = open(&t);
    assert_eq!(split(&mut s, doc, 9).unwrap_err().code, "command-failed");
    let r0 = s.document(doc).unwrap().revision();
    let stale = s
        .handle(Request::SplitLayoutBySize {
            doc,
            layout: layout_id(0),
            if_revision: Some(r0 + 5),
        })
        .unwrap_err();
    assert_eq!(stale.code, "stale");
    assert_eq!(s.document(doc).unwrap().job().layouts.len(), 1);
}
