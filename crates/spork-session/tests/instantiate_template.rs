// SPDX-License-Identifier: GPL-3.0-or-later

//! Applying a template to the open document (`docs/specs/ui/commands.md` 14 L2): the session
//! makes the job from the sources and pages of the document; the client adopts it with
//! `replace_job` inside one transaction.

#[path = "../../spork-engine/tests/common/mod.rs"]
mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use common::TestJob;
use spork_geom::{Length, Size};
use spork_library::Library;
use spork_model::analysis::{ANALYSIS_VERSION, PreflightReport, SourceAnalysis};
use spork_model::job::PageKind;
use spork_model::layout::Generator;
use spork_model::{AssetId, Job, RenderContext};
use spork_session::{Command, DocId, Identity, Request, Response, Session};

fn open(t: &TestJob, analysed: bool) -> (Session, DocId) {
    open_in(t, analysed, Library::builtin())
}

fn open_in(t: &TestJob, analysed: bool, library: Library) -> (Session, DocId) {
    let mut s =
        Session::new(Arc::new(library), Identity::default()).with_context(RenderContext::default);
    if analysed {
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
    job.meta.name = "Mein Auftrag".to_owned();
    job.meta.customer = "Kundin".to_owned();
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

fn template(id: &str) -> AssetId {
    AssetId::new(id).unwrap()
}

fn apply(
    s: &mut Session,
    doc: DocId,
    id: &str,
    params: &[(&str, &str)],
) -> Result<Job, spork_session::RpcError> {
    let params: BTreeMap<String, String> = params
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    match s.handle(Request::InstantiateTemplate {
        doc,
        template: template(id),
        params,
    })? {
        Response::Job { job, .. } => Ok(*job),
        other => panic!("unexpected {other:?}"),
    }
}

fn eight_pages() -> TestJob {
    TestJob::new(8, (85.0, 55.0), 3.0)
}

#[test]
fn the_job_has_the_identity_sources_and_pages_of_the_document_and_the_layouts_of_the_template() {
    let t = eight_pages();
    let (mut s, doc) = open(&t, true);
    let before = Arc::clone(s.document(doc).unwrap().job());
    let revision = s.document(doc).unwrap().revision();

    let job = apply(&mut s, doc, "template.flat-nup", &[]).unwrap();
    assert_eq!(job.id, before.id, "replace_job keeps the id");
    assert_eq!(job.sources.len(), before.sources.len());
    assert_eq!(job.sources[0].sha256, before.sources[0].sha256);
    assert_eq!(job.sources[0].path_abs, before.sources[0].path_abs);
    assert_eq!(job.pages.len(), 8, "every page of the source");
    let in_parts: usize = job
        .products
        .iter()
        .flat_map(|p| p.parts.iter())
        .map(|p| p.pages.len())
        .sum();
    assert_eq!(
        in_parts, 8,
        "the template's input mapping puts them in parts"
    );
    assert!(
        !job.layouts.is_empty(),
        "the layouts come from the template"
    );

    // The answer changes nothing in the document.
    assert_eq!(s.document(doc).unwrap().revision(), revision);
    assert_eq!(**s.document(doc).unwrap().job(), *before);
}

#[test]
fn the_name_and_customer_stay_unless_a_value_of_the_template_writes_them() {
    let t = eight_pages();
    let (mut s, doc) = open(&t, true);
    let job = apply(&mut s, doc, "template.flat-nup", &[]).unwrap();
    assert_eq!(job.meta.name, "Mein Auftrag");
    assert_eq!(job.meta.customer, "Kundin");
}

#[test]
fn the_values_of_the_template_apply() {
    let t = eight_pages();
    let (mut s, doc) = open(&t, true);
    let slot = |job: &Job| match &job.layouts[0].generator {
        Generator::NUpSequential { slot_size, .. } | Generator::StepRepeat { slot_size, .. } => {
            *slot_size
        }
        other => panic!("{other:?}"),
    };
    let default = slot(&apply(&mut s, doc, "template.flat-nup", &[]).unwrap());
    assert_eq!(default, Size::new(Length::mm(85.0), Length::mm(55.0)));
    let a5 = slot(
        &apply(
            &mut s,
            doc,
            "template.flat-nup",
            &[("finished", "148mm x 210mm")],
        )
        .unwrap(),
    );
    assert_eq!(a5, Size::new(Length::mm(148.0), Length::mm(210.0)));
}

#[test]
fn the_same_call_gives_the_same_job() {
    let t = eight_pages();
    let (mut s, doc) = open(&t, true);
    let a = apply(&mut s, doc, "template.flat-nup", &[]).unwrap();
    let b = apply(&mut s, doc, "template.flat-nup", &[]).unwrap();
    assert_eq!(a, b);
}

#[test]
fn the_client_adopts_the_job_as_one_step_that_undo_takes_back() {
    let t = eight_pages();
    let (mut s, doc) = open(&t, true);
    let before = Arc::clone(s.document(doc).unwrap().job());
    let job = apply(&mut s, doc, "template.flat-nup", &[]).unwrap();
    let steps = |s: &mut Session| match s.handle(Request::GetHistory { doc }).unwrap() {
        Response::History { items, .. } => {
            items.into_iter().map(|i| i.label.key).collect::<Vec<_>>()
        }
        other => panic!("unexpected {other:?}"),
    };
    let n = steps(&mut s).len();

    s.handle(Request::BeginTx {
        doc,
        label: Some(spork_session::Label::new("history-apply-template")),
        if_revision: None,
    })
    .unwrap();
    s.handle(Request::Dispatch {
        doc,
        command: Command::ReplaceJob {
            job: Box::new(job.clone()),
        },
        if_revision: None,
    })
    .unwrap();
    s.handle(Request::CommitTx { doc }).unwrap();
    let keys = steps(&mut s);
    assert_eq!(keys.len(), n + 1);
    assert_eq!(keys.last().unwrap(), "history-apply-template");
    assert_eq!(**s.document(doc).unwrap().job(), job);

    s.handle(Request::Undo { doc }).unwrap();
    assert_eq!(**s.document(doc).unwrap().job(), *before);
}

#[test]
fn unknown_templates_values_and_unanalysed_sources_are_refused() {
    let t = eight_pages();
    let (mut s, doc) = open(&t, true);
    assert_eq!(
        apply(&mut s, doc, "template.none", &[]).unwrap_err().code,
        "no-such-asset"
    );
    assert_eq!(
        apply(&mut s, doc, "template.flat-nup", &[("nope", "1")])
            .unwrap_err()
            .code,
        "template-failed"
    );
    assert_eq!(
        apply(
            &mut s,
            doc,
            "template.flat-nup",
            &[("finished", "1mm x 1mm")]
        )
        .unwrap_err()
        .code,
        "template-failed"
    );

    let (mut s, doc) = open(&t, false);
    assert_eq!(
        apply(&mut s, doc, "template.flat-nup", &[])
            .unwrap_err()
            .code,
        "no-analysis"
    );
}

/// The work done on the pages of the open document before a template is applied.
fn worked_on() -> (Session, DocId, TestJob) {
    let t = eight_pages();
    let (mut s, doc) = open(&t, true);
    let tx = |s: &mut Session, command: Command| {
        s.handle(Request::Dispatch {
            doc,
            command,
            if_revision: None,
        })
        .unwrap();
    };
    // Page 3 is deleted, page 5 turned and labelled, a blank sits after page 6.
    tx(
        &mut s,
        Command::RemovePages {
            ids: vec![common::page_id(2)],
        },
    );
    let page = |n: usize, pointer: &str, value: serde_json::Value| Command::SetProperty {
        path: spork_model::common::PropertyPath {
            target: spork_model::common::EntityPath::Page {
                id: common::page_id(n),
            },
            pointer: pointer.to_owned(),
        },
        value,
    };
    tx(&mut s, page(4, "/adjust/rotate", serde_json::json!(90)));
    tx(&mut s, page(4, "/label", serde_json::json!("Umschlag")));
    let blank = spork_model::job::LogicalPage {
        id: common::page_id(99),
        kind: PageKind::Blank,
        label: None,
        adjust: spork_model::job::PageAdjust::default(),
    };
    tx(
        &mut s,
        Command::AddPages {
            pages: vec![blank],
            part: Some(common::part_id()),
            at: Some(6),
        },
    );
    s.settle();
    s.take_events();
    (s, doc, t)
}

#[test]
fn deleted_pages_blanks_and_adjustments_of_the_document_stay_when_a_template_is_applied() {
    let (mut s, doc, _t) = worked_on();
    let before = Arc::clone(s.document(doc).unwrap().job());
    let job = apply(&mut s, doc, "template.flat-nup", &[]).unwrap();

    // The pages are the ones of the document: seven of the source and the blank.
    assert_eq!(job.pages.len(), 8, "{:?}", job.pages);
    assert_eq!(
        job.pages.iter().map(|p| p.id).collect::<Vec<_>>(),
        before.pages.iter().map(|p| p.id).collect::<Vec<_>>()
    );
    assert!(
        job.pages.iter().all(|p| p.id != common::page_id(2)),
        "the deleted page does not come back"
    );
    let turned = job
        .pages
        .iter()
        .find(|p| p.id == common::page_id(4))
        .unwrap();
    assert_eq!(turned.label.as_deref(), Some("Umschlag"));
    assert_ne!(turned.adjust, spork_model::job::PageAdjust::default());
    // The parts of the template hold them in the order of the document.
    let in_parts: Vec<_> = job
        .products
        .iter()
        .flat_map(|p| p.parts.iter())
        .flat_map(|p| p.pages.iter().copied())
        .collect();
    assert_eq!(
        in_parts,
        before.products[0].parts[0]
            .pages
            .iter()
            .copied()
            .collect::<Vec<_>>()
    );
}

#[test]
fn the_sources_of_the_document_keep_their_ids_when_a_template_is_applied() {
    let (mut s, doc, _t) = worked_on();
    let before = Arc::clone(s.document(doc).unwrap().job());
    let job = apply(&mut s, doc, "template.flat-nup", &[]).unwrap();
    assert_eq!(job.sources, before.sources);
}

#[test]
fn a_value_of_the_template_for_a_meta_field_writes_it_even_when_it_equals_the_templates_own() {
    let user = tempfile::tempdir().unwrap();
    let library = Library::load(&spork_library::LibraryDirs {
        team: Vec::new(),
        user: Some(user.path().to_owned()),
    });
    let t = eight_pages();
    let (mut s, doc) = open_in(&t, true, library);
    let customer = |s: &mut Session, value: &str| {
        s.handle(Request::Dispatch {
            doc,
            command: Command::SetProperty {
                path: spork_model::common::PropertyPath {
                    target: spork_model::common::EntityPath::Job,
                    pointer: "/meta/customer".to_owned(),
                },
                value: serde_json::json!(value),
            },
            if_revision: None,
        })
        .unwrap();
    };
    // A template whose customer is empty and that asks for the customer by a value.
    customer(&mut s, "");
    s.handle(Request::SaveTemplate {
        doc,
        id: template("template.kunde"),
        name: "Kunde".into(),
        parameters: vec![spork_model::library::TemplateParameter {
            name: "customer".into(),
            label: "Kunde".into(),
            kind: spork_model::library::ParamKind::Text,
            default: serde_json::json!(""),
            min: None,
            max: None,
            choices: Vec::new(),
            bindings: vec![spork_model::common::PropertyPath {
                target: spork_model::common::EntityPath::Job,
                pointer: "/meta/customer".to_owned(),
            }],
        }],
        layer: spork_session::LibraryLayer::User,
    })
    .unwrap();
    customer(&mut s, "Kundin");

    // The value clears the customer, although it is the one the template has.
    let job = apply(&mut s, doc, "template.kunde", &[("customer", "")]).unwrap();
    assert_eq!(job.meta.customer, "");
    // A field no value of the template binds stays.
    assert_eq!(job.meta.name, "Mein Auftrag");
    let job = apply(&mut s, doc, "template.kunde", &[("customer", "Neu AG")]).unwrap();
    assert_eq!(job.meta.customer, "Neu AG");
}

/// The answer names the revision the job was made from; a replacement guarded with it is refused
/// once the document has changed in between, so that change is not lost.
#[test]
fn a_replacement_guarded_by_the_answers_revision_is_refused_after_another_change() {
    let t = eight_pages();
    let (mut s, doc) = open(&t, true);
    let Response::Job { job, revision } = s
        .handle(Request::InstantiateTemplate {
            doc,
            template: template("template.flat-nup"),
            params: BTreeMap::new(),
        })
        .unwrap()
    else {
        panic!("no job");
    };
    assert_eq!(revision, s.document(doc).unwrap().revision());
    s.handle(Request::Dispatch {
        doc,
        command: Command::SetProperty {
            path: spork_model::common::PropertyPath {
                target: spork_model::common::EntityPath::Job,
                pointer: "/meta/customer".to_owned(),
            },
            value: serde_json::json!("Andere"),
        },
        if_revision: None,
    })
    .unwrap();
    let refused = s
        .handle(Request::BeginTx {
            doc,
            label: None,
            if_revision: Some(revision),
        })
        .unwrap_err();
    assert_eq!(refused.code, "stale");
    s.handle(Request::Dispatch {
        doc,
        command: Command::ReplaceJob { job },
        if_revision: Some(revision),
    })
    .unwrap_err();
    assert_eq!(s.document(doc).unwrap().job().meta.customer, "Andere");
}
