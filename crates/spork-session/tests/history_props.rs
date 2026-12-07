// SPDX-License-Identifier: GPL-3.0-or-later

//! Property test: undo, redo, jumps and transactions behave like a simple list of states.

use std::sync::Arc;

use proptest::prelude::*;
use serde_json::json;
use spork_model::common::EntityPath;
use spork_model::job::{PageAdjust, PageKind};
use spork_model::{Job, LogicalPage, PageId, PropertyPath};
use spork_session::{Command, DocId, Document, HistoryLimits};
use uuid::Uuid;

#[derive(Clone, Debug)]
enum Op {
    SetName(u8),
    AddBlank,
    RemoveFirstPage,
    Undo,
    Redo,
    Goto(usize),
    Gesture(Vec<u8>, bool),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        any::<u8>().prop_map(Op::SetName),
        Just(Op::AddBlank),
        Just(Op::RemoveFirstPage),
        Just(Op::Undo),
        Just(Op::Undo),
        Just(Op::Redo),
        (0usize..12).prop_map(Op::Goto),
        (prop::collection::vec(any::<u8>(), 0..4), any::<bool>())
            .prop_map(|(v, c)| Op::Gesture(v, c)),
    ]
}

fn set_name(n: u8) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target: EntityPath::Job,
            pointer: "/meta/name".into(),
        },
        value: json!(format!("Name {n}")),
    }
}

/// The reference: all states in order and the current position.
struct Model {
    states: Vec<Job>,
    cursor: usize,
}

impl Model {
    fn current(&self) -> &Job {
        &self.states[self.cursor]
    }

    fn push(&mut self, job: Job) {
        self.states.truncate(self.cursor + 1);
        self.states.push(job);
        self.cursor += 1;
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn history_matches_a_list_of_states(ops in prop::collection::vec(op(), 0..40)) {
        let mut doc = Document::new(DocId(1), Job::new(Uuid::from_u128(1).into()), HistoryLimits::default());
        let mut model = Model { states: vec![(**doc.job()).clone()], cursor: 0 };
        let mut next_page = 100u128;
        for op in ops {
            let revision = doc.revision();
            let before = doc.job().clone();
            match op {
                Op::SetName(n) => {
                    doc.dispatch(set_name(n)).unwrap();
                    model.push((**doc.job()).clone());
                }
                Op::AddBlank => {
                    next_page += 1;
                    let page = LogicalPage {
                        id: PageId::from(Uuid::from_u128(next_page)),
                        kind: PageKind::Blank,
                        label: None,
                        adjust: PageAdjust::default(),
                    };
                    doc.dispatch(Command::AddPages { pages: vec![page], part: None, at: None }).unwrap();
                    model.push((**doc.job()).clone());
                }
                Op::RemoveFirstPage => {
                    let first = doc.job().pages.front().map(|p| p.id);
                    let result = doc.dispatch(Command::RemovePages { ids: first.into_iter().collect() });
                    prop_assert!(result.is_ok());
                    model.push((**doc.job()).clone());
                }
                Op::Undo => {
                    let moved = doc.undo().unwrap().is_some();
                    prop_assert_eq!(moved, model.cursor > 0);
                    model.cursor = model.cursor.saturating_sub(1);
                }
                Op::Redo => {
                    let moved = doc.redo().unwrap().is_some();
                    prop_assert_eq!(moved, model.cursor + 1 < model.states.len());
                    if moved { model.cursor += 1; }
                }
                Op::Goto(p) => {
                    let moved = doc.goto(p).unwrap().is_some();
                    prop_assert_eq!(moved, p < model.states.len() && p != model.cursor);
                    if moved { model.cursor = p; }
                }
                Op::Gesture(names, commit) => {
                    doc.begin_tx(None).unwrap();
                    for n in &names {
                        doc.dispatch(set_name(*n)).unwrap();
                    }
                    if commit {
                        doc.commit_tx().unwrap();
                        if **doc.job() != *model.current() {
                            model.push((**doc.job()).clone());
                        }
                    } else {
                        doc.cancel_tx().unwrap();
                        prop_assert!(*doc.job() == before);
                    }
                }
            }
            prop_assert_eq!(&**doc.job(), model.current());
            prop_assert_eq!(doc.history().cursor(), model.cursor);
            prop_assert_eq!(doc.history().len() + 1, model.states.len());
            if !Arc::ptr_eq(doc.job(), &before) {
                prop_assert!(doc.revision() > revision);
            }
        }
    }
}
