// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;
use std::time::{Duration, Instant};

use spork_automation::Finding;
use spork_automation::config::{self, Done};
use spork_automation::control::ConfigText;

use super::*;

const TEXT: &str = r#"# The shop.
schema_version = 1

# Flyers.
[[hotfolder]]
name = "flyer"
input_dir = "/hot/flyer/in"
template = "template.flat-nup"
output_dir = "/hot/flyer/out"
done = "delete"
error_dir = "/hot/flyer/error"
"#;

fn base(toml: &str, hash: &str) -> ConfigText {
    ConfigText {
        toml: toml.to_owned(),
        hash: hash.to_owned(),
        base_dir: None,
    }
}

fn rules() -> Rules {
    Rules::read(base(TEXT, "h1")).expect("readable")
}

#[test]
fn a_fresh_draft_has_no_changes_and_an_unreadable_file_gives_none() {
    let rules = rules();
    assert_eq!(rules.entries.len(), 1);
    assert!(!rules.dirty());
    assert_eq!(rules.text().expect("text"), TEXT);
    assert!(Rules::read(base("schema_version = ", "h")).is_none());
}

#[test]
fn an_edit_makes_the_draft_dirty_and_is_checked_after_the_delay() {
    let mut rules = rules();
    let start = Instant::now();
    rules.chosen = Some(0);
    rules.edit(start).expect("chosen").input_dir = PathBuf::from("/hot/other");
    assert!(rules.dirty());
    assert_eq!(rules.due(start + Duration::from_millis(100)), None);
    let text = rules.due(start + CHECK_DELAY).expect("due after the delay");
    assert!(text.contains("/hot/other"));
    assert!(text.contains("# Flyers."));
    assert_eq!(rules.due(start + CHECK_DELAY * 2), None, "asked once");

    rules.checked = Some((text, Vec::new()));
    rules.changed(start + CHECK_DELAY * 3);
    assert_eq!(
        rules.due(start + CHECK_DELAY * 5),
        None,
        "the same text is not checked twice"
    );
}

#[test]
fn new_and_duplicate_take_free_names_and_choose_the_new_entry() {
    let mut rules = rules();
    let now = Instant::now();
    assert_eq!(rules.add(now), Some(1));
    assert_eq!(rules.entries[1].config.name, "hotfolder");
    assert_eq!(rules.entries[1].origin, None);
    assert_eq!(rules.add(now), Some(2));
    assert_eq!(rules.entries[2].config.name, "hotfolder-2");
    assert_eq!(rules.duplicate(0, now), Some(1));
    assert_eq!(rules.entries[1].config.name, "flyer-copy");
    assert_eq!(rules.entries[1].config.done, Done::Delete);
    assert_eq!(rules.chosen, Some(1));
    assert_eq!(rules.duplicate(0, now), Some(1));
    assert_eq!(rules.entries[1].config.name, "flyer-copy-2");

    let long = "a".repeat(40);
    rules.entries[0].config.name.clone_from(&long);
    rules.duplicate(0, now);
    assert_eq!(rules.entries[1].config.name.chars().count(), 40);
    let names: Vec<&str> = rules
        .entries
        .iter()
        .map(|e| e.config.name.as_str())
        .collect();
    let mut unique = names.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(names.len(), unique.len(), "{names:?}");
}

#[test]
fn a_new_hot_folder_has_the_defaults_and_is_reported_until_it_is_filled_in() {
    let blank = HotfolderConfig::blank("new");
    assert!(blank.enabled);
    assert!(blank.sidecar);
    assert_eq!(blank.concurrency, 1);
    let mut rules = rules();
    rules.add(Instant::now());
    let text = rules.text().expect("text");
    let parsed = config::parse(&text).expect("the draft reads");
    assert_eq!(
        parsed.hotfolders[1],
        HotfolderConfig::blank(&parsed.hotfolders[1].name)
    );
}

#[test]
fn delete_writes_the_saved_file_without_the_hot_folder_and_keeps_the_draft() {
    let mut rules = rules();
    let now = Instant::now();
    rules.add(now);
    let text = rules.without("flyer").expect("text");
    assert!(config::parse(&text).expect("reads").hotfolders.is_empty());
    assert!(text.starts_with("# The shop."));
    rules.chosen = Some(1);
    rules.remove(0);
    assert_eq!(rules.chosen, Some(0));
    assert_eq!(rules.entries[0].config.name, "hotfolder");
    rules.remove(0);
    assert_eq!(rules.chosen, None);
}

#[test]
fn a_newer_file_replaces_a_clean_draft_and_is_noted_for_a_dirty_one() {
    let mut slot = Some(rules());
    slot.as_mut().expect("draft").chosen = Some(0);
    let newer = TEXT.replace("/hot/flyer/in", "/hot/flyer/new");
    Rules::adopt(&mut slot, base(&newer, "h2"));
    let draft = slot.as_ref().expect("draft");
    assert_eq!(draft.base.hash, "h2");
    assert_eq!(
        draft.entries[0].config.input_dir,
        PathBuf::from("/hot/flyer/new")
    );
    assert_eq!(draft.chosen, Some(0), "stays chosen by name");
    assert!(draft.newer.is_none());

    slot.as_mut().expect("draft").add(Instant::now());
    Rules::adopt(&mut slot, base(TEXT, "h3"));
    let draft = slot.as_ref().expect("draft");
    assert_eq!(draft.base.hash, "h2", "the draft keeps its base");
    assert_eq!(draft.entries.len(), 2);
    assert_eq!(draft.newer.as_ref().map(|n| n.hash.as_str()), Some("h3"));

    let mut keep = slot.clone();
    keep.as_mut().expect("draft").keep(Instant::now());
    let kept = keep.as_ref().expect("draft");
    assert_eq!(kept.base.hash, "h3", "saved over the newer file next time");
    assert_eq!(kept.entries.len(), 2);

    Rules::discard(&mut slot);
    let discarded = slot.as_ref().expect("draft");
    assert_eq!(discarded.base.hash, "h3", "the newest saved state");
    assert_eq!(discarded.entries.len(), 1);
    assert!(!discarded.dirty());
}

#[test]
fn a_saved_draft_follows_the_saved_text_and_a_delete_keeps_the_other_changes() {
    let two = format!(
        "{TEXT}\n[[hotfolder]]\nname = \"booklet\"\ninput_dir = \"/b/in\"\ntemplate = \"t\"\n\
         output_dir = \"/b/out\"\ndone = \"delete\"\nerror_dir = \"/b/error\"\n"
    );
    let mut rules = Rules::read(base(&two, "h1")).expect("readable");
    let now = Instant::now();
    rules.chosen = Some(1);
    rules.edit(now).expect("chosen").input_dir = PathBuf::from("/b/new");
    let without = rules.without("flyer").expect("text");
    rules.saved(without.clone(), "h2".to_owned(), Vec::new(), Some("flyer"));
    assert_eq!(rules.base.toml, without);
    assert_eq!(rules.entries.len(), 1);
    assert_eq!(rules.entries[0].origin, Some(0));
    assert_eq!(rules.chosen, Some(0));
    assert_eq!(rules.entries[0].config.input_dir, PathBuf::from("/b/new"));
    assert!(rules.dirty(), "the edit is still a draft");

    let text = rules.text().expect("text");
    rules.saved(
        text.clone(),
        "h3".to_owned(),
        vec![Finding::new("W_HF_X")],
        None,
    );
    assert!(!rules.dirty());
    assert_eq!(rules.chosen_name(), Some("booklet"));
    assert_eq!(rules.findings().len(), 1);
}

#[test]
fn findings_belong_to_the_field_and_the_fields_below_it() {
    let mut rules = rules();
    rules.chosen = Some(0);
    let at = |field: &str| {
        Finding::new("E_HF_CONFIG_DIR")
            .hotfolder("flyer")
            .field(field)
    };
    rules.checked = Some((
        String::new(),
        vec![
            at("params.bleed"),
            at("post_actions[1]"),
            at("params_extra"),
            Finding::new("E_HF_CONFIG_DIR")
                .hotfolder("other")
                .field("params"),
        ],
    ));
    assert_eq!(rules.field_findings("params").count(), 1);
    assert_eq!(rules.field_findings("post_actions").count(), 1);
    assert_eq!(rules.field_findings("input_dir").count(), 0);
}

#[test]
fn the_draft_takes_no_changes_while_a_save_is_on_its_way() {
    let now = Instant::now();
    let mut rules = rules();
    rules.chosen = Some(0);
    rules.saving = true;
    let before = rules.entries.clone();
    assert!(rules.edit(now).is_none());
    assert_eq!(rules.add(now), None);
    assert_eq!(rules.duplicate(0, now), None);
    let mut changed = rules.entries[0].config.clone();
    changed.input_dir = PathBuf::from("/elsewhere");
    rules.replace(0, changed, now);
    rules.set_dir(Dir::Output, PathBuf::from("/elsewhere"), now);
    assert_eq!(rules.entries, before);
    assert!(!rules.dirty());
    assert!(rules.changed_at.is_none());
}

#[test]
fn a_delete_takes_out_the_entry_of_the_saved_hot_folder_even_when_renamed() {
    let two = format!(
        "{TEXT}\n[[hotfolder]]\nname = \"booklet\"\ninput_dir = \"/b/in\"\ntemplate = \"t\"\n\
         output_dir = \"/b/out\"\ndone = \"delete\"\nerror_dir = \"/b/error\"\n"
    );
    let mut rules = Rules::read(base(&two, "h1")).expect("readable");
    let now = Instant::now();
    // "flyer" is renamed in the draft, and "booklet" takes over its old name.
    rules.chosen = Some(0);
    rules.edit(now).expect("chosen").name = "poster".to_owned();
    rules.chosen = Some(1);
    rules.edit(now).expect("chosen").name = "flyer".to_owned();
    let without = rules.without("flyer").expect("text");
    rules.saved(without, "h2".to_owned(), Vec::new(), Some("flyer"));
    let names: Vec<&str> = rules
        .entries
        .iter()
        .map(|e| e.config.name.as_str())
        .collect();
    assert_eq!(
        names,
        ["flyer"],
        "the renamed entry of the deleted one is gone"
    );
    assert_eq!(rules.entries[0].origin, Some(0));
    assert_eq!(rules.entries[0].config.input_dir, PathBuf::from("/b/in"));
}

#[test]
fn the_list_finds_a_saved_hot_folder_by_its_place_in_the_file_even_when_renamed() {
    let two = format!(
        "{TEXT}\n[[hotfolder]]\nname = \"booklet\"\ninput_dir = \"/b/in\"\ntemplate = \"t\"\n\
         output_dir = \"/b/out\"\ndone = \"delete\"\nerror_dir = \"/b/error\"\n"
    );
    let mut rules = Rules::read(base(&two, "h1")).expect("readable");
    let now = Instant::now();
    // "flyer" is renamed in the draft, and "booklet" takes over its old name.
    rules.chosen = Some(0);
    rules.edit(now).expect("chosen").name = "poster".to_owned();
    rules.chosen = Some(1);
    rules.edit(now).expect("chosen").name = "flyer".to_owned();
    assert_eq!(
        rules.saved_position("flyer"),
        Some(0),
        "the saved flyer is now poster"
    );
    assert_eq!(rules.saved_position("booklet"), Some(1));
    assert_eq!(rules.saved_position("poster"), None, "not a saved name");
}

#[test]
fn the_chosen_entry_keeps_its_saved_name_for_the_service() {
    let mut rules = Rules::read(base(TEXT, "h1")).expect("readable");
    let now = Instant::now();
    rules.chosen = Some(0);
    rules.edit(now).expect("chosen").name = "poster".to_owned();
    assert_eq!(rules.chosen_saved_name().as_deref(), Some("flyer"));
    let new = rules.add(now).expect("added");
    rules.chosen = Some(new);
    assert_eq!(
        rules.chosen_saved_name(),
        None,
        "a new entry is not known yet"
    );
}

#[test]
fn keeping_the_draft_finds_the_saved_hot_folders_again_in_the_newer_file() {
    let booklet = "\n[[hotfolder]]\nname = \"booklet\"\ninput_dir = \"/b/in\"\ntemplate = \"t\"\n\
         output_dir = \"/b/out\"\ndone = \"delete\"\nerror_dir = \"/b/error\"\n";
    let mut slot = Rules::read(base(&format!("{TEXT}{booklet}"), "h1"));
    let now = Instant::now();
    let rules = slot.as_mut().expect("readable");
    rules.chosen = Some(0);
    rules.edit(now).expect("chosen").input_dir = PathBuf::from("/f/mine");
    // Elsewhere the order of the two hot folders changed.
    let (head, flyer) = TEXT.split_at(TEXT.find("# Flyers.").expect("flyer table"));
    let swapped = format!("{head}{}\n{flyer}", booklet.trim_start());
    Rules::adopt(&mut slot, base(&swapped, "h2"));
    let rules = slot.as_mut().expect("kept");
    rules.keep(now);
    let origins: Vec<_> = rules.entries.iter().map(|e| e.origin).collect();
    assert_eq!(
        origins,
        [Some(1), Some(0)],
        "flyer is second in the newer file"
    );
    assert_eq!(rules.saved_position("booklet"), Some(1));
    assert_eq!(rules.saved_position("flyer"), Some(0));
}

#[test]
fn a_file_test_holds_only_while_the_saved_settings_of_its_hot_folder_stay() {
    let mut rules = Rules::read(base(TEXT, "h1")).expect("readable");
    rules.test = Some(("flyer".to_owned(), Err("refused".to_owned())));
    // A save that leaves the flyer as it was keeps the result.
    let same = TEXT.replace("# The shop.", "# The shop, renamed.");
    rules.saved(same.clone(), "h2".to_owned(), Vec::new(), None);
    assert!(rules.test.is_some(), "the flyer did not change");
    // A save that changes the flyer's template drops it.
    let changed = same.replace("template.flat-nup", "template.booklet");
    rules.saved(changed, "h3".to_owned(), Vec::new(), None);
    assert!(
        rules.test.is_none(),
        "the result was made with the old template"
    );
}

#[test]
fn a_file_test_holds_only_while_a_newer_file_keeps_its_settings() {
    let mut slot = Rules::read(base(TEXT, "h1"));
    slot.as_mut().expect("readable").test = Some(("flyer".to_owned(), Err("refused".to_owned())));
    let same = TEXT.replace("# The shop.", "# The shop, renamed.");
    Rules::adopt(&mut slot, base(&same, "h2"));
    assert!(
        slot.as_ref().expect("read").test.is_some(),
        "the flyer did not change"
    );
    let changed = same.replace("template.flat-nup", "template.booklet");
    Rules::adopt(&mut slot, base(&changed, "h3"));
    assert!(
        slot.as_ref().expect("read").test.is_none(),
        "another client changed the template"
    );
    // Keeping a draft over a newer file checks the same.
    let rules = slot.as_mut().expect("read");
    rules.test = Some(("flyer".to_owned(), Err("refused".to_owned())));
    rules.newer = Some(base(TEXT, "h4"));
    rules.keep(Instant::now());
    assert!(rules.test.is_none(), "the newer file has another template");
}

#[test]
fn the_service_values_belong_to_the_draft() {
    let mut rules = rules();
    let now = Instant::now();
    let mut service = rules.service.clone();
    service.poll_seconds = 2.5;
    rules.replace_service(service.clone(), now);
    assert!(rules.dirty());
    assert_eq!(rules.changed_at, Some(now), "the change is checked");
    let text = rules.text().expect("text");
    assert!(text.contains("[service]\npoll_seconds = 2.5\n"), "{text}");
    assert!(text.contains("# Flyers."), "{text}");
    assert_eq!(config::parse(&text).expect("read back").service, service);

    rules.set_dir(Dir::State, PathBuf::from("/var/spork"), now);
    assert_eq!(rules.service.state_dir, PathBuf::from("/var/spork"));

    let mut slot = Some(rules);
    Rules::discard(&mut slot);
    let rules = slot.expect("draft");
    assert!(!rules.dirty(), "discard drops the service changes as well");
    assert_eq!(rules.service, ServiceConfig::default());
}

#[test]
fn the_service_takes_no_changes_while_a_save_is_on_its_way() {
    let mut rules = rules();
    rules.saving = true;
    let mut service = rules.service.clone();
    service.retention_days = 3;
    rules.replace_service(service, Instant::now());
    rules.set_dir(Dir::State, PathBuf::from("/var/spork"), Instant::now());
    assert_eq!(rules.service, ServiceConfig::default());
}

#[test]
fn the_service_page_stays_open_until_a_hot_folder_is_chosen() {
    let mut rules = rules();
    rules.service_page = true;
    let mut slot = Some(rules);
    Rules::adopt(&mut slot, base(TEXT, "h2"));
    let mut rules = slot.expect("draft");
    assert!(rules.service_page, "a file read again keeps the page");
    rules.choose(Some(0));
    assert!(!rules.service_page);
    assert_eq!(rules.chosen, Some(0));
    rules.service_page = true;
    rules.add(Instant::now());
    assert!(!rules.service_page, "a new hot folder is shown");
}

#[test]
fn a_target_folder_of_an_action_comes_from_the_dialog() {
    let mut rules = rules();
    let now = Instant::now();
    rules.chosen = Some(0);
    let config = rules.edit(now).expect("chosen");
    config.post_actions = vec![Action::Copy {
        to: PathBuf::new(),
        subdir: None,
    }];
    config.on_error = vec![Action::Chain {
        hotfolder: "other".to_owned(),
    }];
    rules.set_dir(
        Dir::ActionTo(ActionList::Post, 0),
        PathBuf::from("/archive"),
        now,
    );
    rules.set_dir(
        Dir::ActionTo(ActionList::Error, 0),
        PathBuf::from("/nowhere"),
        now,
    );
    rules.set_dir(
        Dir::ActionTo(ActionList::Post, 4),
        PathBuf::from("/nowhere"),
        now,
    );
    let config = &rules.entries[0].config;
    assert_eq!(
        config.post_actions,
        vec![Action::Copy {
            to: PathBuf::from("/archive"),
            subdir: None,
        }]
    );
    assert_eq!(
        config.on_error,
        vec![Action::Chain {
            hotfolder: "other".to_owned(),
        }],
        "an action without a folder stays as it was"
    );
}
