// SPDX-License-Identifier: GPL-3.0-or-later

//! Files of the command line and of further instances (`docs/specs/ui/files.md` 13, 13.1): each
//! goes the way of a file dropped on the window.

use std::sync::mpsc;

use egui::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spork_i18n::Lang;
use spork_session::{Request, Settings};

use super::settings_tests::{Probe, rig_on_docs};
use super::tests::booklet_recording;
use super::*;
use crate::instance::Wish;

fn empty() -> (Harness<'static, Shell>, Probe) {
    let (mut h, probe) = rig_on_docs(booklet_recording(), Lang::En, Settings::default(), &[]);
    h.run_steps(4);
    probe.clear();
    (h, probe)
}

fn open(h: &mut Harness<'static, Shell>, paths: &[&str]) {
    let paths = paths.iter().map(|p| (*p).to_owned()).collect();
    h.state_mut().open_files(paths);
    h.run_steps(8);
}

fn opened(probe: &Probe) -> Vec<String> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::Open { path, .. } => Some(path),
            _ => None,
        })
        .collect()
}

fn new_documents(probe: &Probe) -> usize {
    probe
        .requests()
        .iter()
        .filter(|r| matches!(r, Request::New { .. }))
        .count()
}

fn imports(probe: &Probe) -> Vec<String> {
    probe
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::ImportAsset { file, .. } => Some(file),
            _ => None,
        })
        .collect()
}

#[test]
fn jobs_are_opened_and_pdfs_and_images_make_one_new_document() {
    let (mut h, probe) = empty();
    open(
        &mut h,
        &["/in/a.spork", "/in/b.pdf", "/in/p.sporkpack", "/in/C.TIF"],
    );
    assert_eq!(opened(&probe), ["/in/a.spork", "/in/p.sporkpack"]);
    assert_eq!(new_documents(&probe), 1);
}

#[test]
fn another_file_type_is_told_and_opens_nothing() {
    let (mut h, probe) = empty();
    open(&mut h, &["/in/notes.txt"]);
    h.get_by_label_contains("File type not supported: notes.txt");
    assert_eq!(opened(&probe), Vec::<String>::new());
    assert_eq!(new_documents(&probe), 0);
}

#[test]
fn a_message_of_another_instance_opens_its_files() {
    let (mut h, probe) = empty();
    let (sender, receiver) = mpsc::channel();
    h.state_mut().opening.listen(receiver);
    sender
        .send(Wish {
            files: vec!["/in/a.spork".to_owned()],
            workspace: None,
        })
        .expect("sent");
    h.run_steps(8);
    assert_eq!(opened(&probe), ["/in/a.spork"]);
}

#[test]
fn a_message_that_asks_for_the_automation_workspace_shows_it_without_a_job() {
    let (mut h, _probe) = empty();
    let (sender, receiver) = mpsc::channel();
    h.state_mut().opening.listen(receiver);
    assert_eq!(h.state().workspace(), "start");
    sender
        .send(Wish {
            files: Vec::new(),
            workspace: Some("automation".to_owned()),
        })
        .expect("sent");
    h.run_steps(4);
    assert_eq!(h.state().workspace(), "automation");
    // A workspace that needs a job is not taken.
    h.state_mut().show_workspace("impose".to_owned());
    h.run_steps(4);
    assert_eq!(h.state().workspace(), "automation");
}

#[test]
fn a_template_file_shows_the_gallery_and_asks_before_it_is_imported() {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../resources/library/templates/template.flat-nup.spork-template"
    );
    for (button, imported) in [("Add", vec![file.to_owned()]), ("Cancel", Vec::new())] {
        let (mut h, probe) = empty();
        open(&mut h, &[file]);
        h.get_by_label_contains("Add to the library?");
        assert!(imports(&probe).is_empty(), "not without the answer");
        h.get_by_role_and_label(Role::Button, button).click();
        h.run_steps(8);
        assert_eq!(imports(&probe), imported);
    }
}

#[test]
fn a_job_that_comes_with_a_template_is_not_lost() {
    let (mut h, probe) = empty();
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../resources/library/templates/template.flat-nup.spork-template"
    );
    open(&mut h, &[file, "/in/a.spork"]);
    assert_eq!(opened(&probe), ["/in/a.spork"]);
}

#[test]
fn files_wait_while_a_question_is_open() {
    let (mut h, probe) = empty();
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../resources/library/templates/template.flat-nup.spork-template"
    );
    open(&mut h, &[file]);
    open(&mut h, &["/in/a.spork"]);
    assert_eq!(opened(&probe), Vec::<String>::new(), "the question is open");
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run_steps(8);
    assert_eq!(opened(&probe), ["/in/a.spork"]);
}

#[test]
fn pdfs_of_two_requests_that_waited_make_two_documents() {
    let (mut h, probe) = empty();
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../resources/library/templates/template.flat-nup.spork-template"
    );
    open(&mut h, &[file]);
    // Two further requests arrive while the question is open.
    open(&mut h, &["/in/a.pdf", "/in/b.pdf"]);
    open(&mut h, &["/in/c.pdf"]);
    assert_eq!(new_documents(&probe), 0, "the question is open");
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run_steps(8);
    assert_eq!(new_documents(&probe), 2);
}
