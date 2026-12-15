// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn id() -> LayoutId {
    LayoutId::from(uuid::Uuid::now_v7())
}

fn key(revision: u64) -> Key {
    Key {
        part: PartId::from(uuid::Uuid::now_v7()),
        revision,
        library: 0,
        press: None,
        paper: None,
    }
}

#[test]
fn the_first_look_starts_a_computation_at_once() {
    let mut watch = Watch::default();
    let k = key(1);
    let fresh = id();
    let todo = watch.drive(0.0, &k, None, fresh);
    assert_eq!(todo.start, Some((k.clone(), fresh)));
    assert_eq!(todo.cancel, None);
    assert!(!watch.outdated(&k));
    // The same inputs later start nothing.
    let again = watch.drive(5.0, &k, Some(&Seen::Pending), id());
    assert_eq!(again, Todo::default());
}

#[test]
fn a_change_waits_for_the_debounce_cancels_once_and_starts_again() {
    let mut watch = Watch::default();
    let first = key(1);
    let fresh = id();
    watch.drive(0.0, &first, None, fresh);
    let task = TaskId(9);
    let running = Seen::Running(task);

    let changed = Key {
        press: Some(AssetId::new("press.offset-64x90").expect("an id")),
        ..first.clone()
    };
    let at_once = watch.drive(1.0, &changed, Some(&running), id());
    assert_eq!(
        at_once.cancel,
        Some(task),
        "the old computation is cancelled"
    );
    assert_eq!(at_once.start, None, "the inputs have to stand still first");
    assert!(watch.outdated(&changed), "the cards turn pale");

    let waiting = watch.drive(1.3, &changed, Some(&running), id());
    assert_eq!(waiting, Todo::default(), "cancelled once, not again");

    let next = id();
    let later = watch.drive(1.5, &changed, Some(&running), next);
    assert_eq!(later.start, Some((changed.clone(), next)));
    assert!(!watch.outdated(&changed));
    assert_eq!(watch.run.as_ref().map(|r| r.layout), Some(next));
}

#[test]
fn a_change_of_the_library_outdates_the_answer_and_starts_again() {
    let mut watch = Watch::default();
    let first = key(1);
    watch.drive(0.0, &first, None, id());
    let task = TaskId(4);
    let running = Seen::Running(task);

    let changed = Key {
        library: 1,
        ..first
    };
    let at_once = watch.drive(1.0, &changed, Some(&running), id());
    assert!(watch.outdated(&changed), "the cards turn pale");
    assert_eq!(at_once.cancel, Some(task));
    let next = id();
    let later = watch.drive(1.6, &changed, Some(&running), next);
    assert_eq!(later.start, Some((changed.clone(), next)));
}

#[test]
fn the_known_revision_is_the_newer_of_the_list_and_the_store() {
    let mut store = SliceStore::new();
    store.job_changed(7, &spork_session::Changes::default());
    assert_eq!(
        known_revision(5, &store),
        7,
        "the event is ahead of the list"
    );
    assert_eq!(
        known_revision(9, &store),
        9,
        "the list is ahead of the store"
    );
}

#[test]
fn inputs_that_go_back_cancel_the_wait() {
    let mut watch = Watch::default();
    let first = key(1);
    watch.drive(0.0, &first, None, id());
    let changed = Key {
        revision: 2,
        ..first.clone()
    };
    watch.drive(1.0, &changed, None, id());
    assert!(watch.changed.is_some());
    let back = watch.drive(1.2, &first, None, id());
    assert_eq!(back, Todo::default());
    assert!(watch.changed.is_none());
    assert!(!watch.outdated(&first));
}

#[test]
fn inputs_that_go_back_after_the_cancel_start_the_computation_again() {
    let mut watch = Watch::default();
    let first = key(1);
    watch.drive(0.0, &first, None, id());
    let task = TaskId(4);
    let running = Seen::Running(task);
    let changed = Key {
        revision: 2,
        ..first.clone()
    };
    let cancel = watch.drive(1.0, &changed, Some(&running), id());
    assert_eq!(cancel.cancel, Some(task));
    // Before the pause is over the inputs are those of the cancelled computation again.
    let fresh = id();
    let back = watch.drive(1.2, &first, Some(&Seen::Cancelled), fresh);
    assert_eq!(
        back.start,
        Some((first.clone(), fresh)),
        "the cancelled answer will never come: compute again"
    );
    assert!(!watch.outdated(&first));
    // And only once.
    let again = watch.drive(1.4, &first, Some(&Seen::Pending), id());
    assert_eq!(again, Todo::default());
}

#[test]
fn a_change_without_a_running_task_cancels_nothing() {
    let mut watch = Watch::default();
    let first = key(1);
    watch.drive(0.0, &first, None, id());
    let changed = Key {
        revision: 2,
        ..first
    };
    let todo = watch.drive(2.0, &changed, Some(&Seen::Cancelled), id());
    assert_eq!(todo.cancel, None);
    let todo = watch.drive(2.6, &changed, Some(&Seen::Cancelled), id());
    assert!(todo.start.is_some());
}

#[test]
fn restarting_keeps_the_inputs_and_takes_a_new_layout_id() {
    let mut watch = Watch::default();
    let k = key(1);
    let first = id();
    watch.drive(0.0, &k, None, first);
    watch.selected = 2;
    let second = id();
    let todo = watch.restart(&k, second);
    assert_eq!(todo.start, Some((k, second)));
    assert_eq!(watch.selected, 0);
    assert_eq!(watch.run.as_ref().map(|r| r.layout), Some(second));
}

#[test]
fn the_request_carries_press_paper_and_the_part() {
    let press = AssetId::new("press.digital-32x45").expect("an id");
    let paper = AssetId::new("paper.coated-135").expect("an id");
    let k = Key {
        press: Some(press.clone()),
        paper: Some(paper.clone()),
        ..key(3)
    };
    let layout = id();
    let request = k.request(layout);
    assert_eq!(request.part, k.part);
    assert_eq!(request.layout, layout);
    assert_eq!(request.presses, vec![press]);
    assert_eq!(request.paper, Some(paper));
    assert_eq!(request.top, 3);
    let open = key(3).request(layout);
    assert!(open.presses.is_empty() && open.paper.is_none());
}

#[test]
fn a_task_result_that_is_no_list_of_suggestions_is_not_read() {
    assert!(read(&serde_json::json!({"nothing": true})).is_none());
    let empty = serde_json::json!({
        "status": "none_valid", "list": [], "basis": "points", "candidates": 4, "valid": 0
    });
    let read = read(&empty).expect("a list");
    assert!(read.list.is_empty());
    assert_eq!(read.candidates, 4);
}

#[test]
fn a_finished_computation_stays_known_when_the_task_list_forgets_it() {
    let mut watch = Watch::default();
    let k = key(1);
    watch.drive(0.0, &k, None, id());
    assert_eq!(watch.resolve(Seen::Pending), Seen::Pending);
    assert_eq!(watch.resolve(Seen::Failed), Seen::Failed);
    // The list was cleared: the panel still knows how the computation ended.
    assert_eq!(watch.resolve(Seen::Pending), Seen::Failed);
    // A computation that was started anew does not inherit the old outcome.
    watch.restart(&k, id());
    assert_eq!(watch.resolve(Seen::Pending), Seen::Pending);
}
