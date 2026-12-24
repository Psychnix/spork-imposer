// SPDX-License-Identifier: GPL-3.0-or-later

//! The cross tests of `docs/specs/ui/panels-domain.md` 16.3. The lists of panels, actions and
//! history texts are read from the spec itself.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use spork_i18n::Lang;
use spork_session::Settings;

use crate::commands::keymap::{Keymap, Os, Preset};
use crate::commands::lists::ListSource;
use crate::commands::palette::{HitEnv, Query, command_hits, search};
use crate::commands::registry;
use crate::panels::registry::PanelId;
use crate::texts::Texts;

/// Actions of the spec that the registry does not hold, with the reason.
const NOT_REGISTERED: &[(&str, &str)] = &[
    (
        "panel.variable_data.insert_field",
        "not built: inserting a field into the last template field (engine backlog)",
    ),
    (
        "panel.variable_data.goto_record",
        "engine gap PD5 (`locate_record`)",
    ),
    (
        "panel.creep.calibrate",
        "engine gap PD9 (`creep_calibrate`)",
    ),
    (
        "panel.gang.add_item",
        "not reachable yet: a button of the panel, no command",
    ),
    (
        "panel.gang.add_product",
        "not reachable yet: a button of the panel, no command",
    ),
    (
        "panel.cut_plan.show_in_canvas",
        "not reachable yet: a button of the panel, no command",
    ),
    (
        "panel.output.apply_profile",
        "not reachable yet: a control of the panel, no command",
    ),
    (
        "panel.output.save_profile",
        "not reachable yet: a control of the panel, no command",
    ),
    (
        "panel.output.update_profile",
        "not reachable yet: a control of the panel, no command",
    ),
    (
        "panel.output.choose_dir",
        "not reachable yet: a button of the panel, no command",
    ),
    (
        "panel.output.reveal",
        "not reachable yet: not a command of the registry",
    ),
];

fn spec() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/specs/ui/panels-domain.md");
    std::fs::read_to_string(path).expect("the spec of the domain panels")
}

/// The text of the section that starts with the heading `### {number} `.
fn section<'a>(spec: &'a str, number: &str) -> &'a str {
    let start = spec
        .find(&format!("### {number} "))
        .unwrap_or_else(|| panic!("no section {number}"));
    let body = &spec[start + 4..];
    let end = body.find("\n##").unwrap_or(body.len());
    &body[..end]
}

/// The texts between backticks.
fn quoted(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .flat_map(|line| line.split('`').skip(1).step_by(2))
}

#[test]
fn panel_ids_registered() {
    let spec = spec();
    let ids: Vec<&str> = section(&spec, "1.1")
        .lines()
        .filter(|line| line.starts_with("| `") && !line.starts_with("| `PanelId`"))
        .filter_map(|line| line.split('|').nth(1))
        .flat_map(quoted)
        .collect();
    assert_eq!(ids.len(), 14, "{ids:?}");
    for id in ids {
        let panel = PanelId::parse(id).unwrap_or_else(|| panic!("{id} is not in the registry"));
        // The anchor of `F1` is made from the id; the manual it points into is not written yet.
        assert_eq!(
            panel.help_anchor(),
            format!("panel-{}", id.replace('_', "-"))
        );
        for lang in Lang::ALL {
            let texts = Texts::new(lang);
            let key = panel.title_key();
            assert!(texts.has(&key), "{lang}: {key}");
            assert!(!texts.get(&key).trim().is_empty(), "{lang}: {key} is empty");
        }
    }
}

/// Every `panel.<id>.<action>` of the spec; "`panel.x.a` / `.b`" names two.
fn actions(spec: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in spec.lines() {
        let mut prefix: Option<String> = None;
        for word in quoted(line) {
            let is_name =
                |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_lowercase() || c == '_');
            let parts: Vec<&str> = word.split('.').collect();
            match parts.as_slice() {
                ["panel", id, action] if is_name(id) && is_name(action) => {
                    prefix = Some(format!("panel.{id}."));
                    out.insert(word.to_owned());
                }
                ["", action] if is_name(action) => {
                    if let Some(prefix) = &prefix {
                        out.insert(format!("{prefix}{action}"));
                    }
                }
                _ => {}
            }
        }
    }
    out
}

#[test]
fn panel_actions_in_palette() {
    let actions = actions(&spec());
    assert!(actions.len() > 25, "{actions:?}");
    assert!(actions.contains("panel.marks.move_down"), "{actions:?}");
    for (action, _) in NOT_REGISTERED {
        assert!(actions.contains(*action), "{action} is not in the spec");
        assert!(
            registry::get(action).is_none(),
            "{action} is registered now, take it off the list"
        );
    }
    let settings = Settings::default();
    let mut failures = Vec::new();
    for lang in Lang::ALL {
        let other = if lang == Lang::De { Lang::En } else { Lang::De };
        let (texts, other) = (Texts::new(lang), Texts::new(other));
        let keymap = Keymap::preset(Preset::Standard, Os::Linux);
        let hits = command_hits(&HitEnv {
            texts: &texts,
            other: &other,
            keymap: &keymap,
            status: &|_| Ok(()),
            lists: ListSource::new(&settings, &texts),
        });
        for action in &actions {
            if NOT_REGISTERED.iter().any(|(id, _)| id == action) {
                continue;
            }
            let Some(command) = registry::get(action) else {
                failures.push(format!("{action} is not registered"));
                continue;
            };
            let title = texts.get(&command.title_key());
            let found = search(
                &hits,
                &Query {
                    text: &title,
                    pinned: &[],
                    recents: &[],
                },
            );
            if !found.iter().any(|&i| hits[i].call.id == *action) {
                failures.push(format!("{lang}: \"{title}\" does not find {action}"));
            }
        }
    }
    for (action, reason) in NOT_REGISTERED {
        eprintln!("not in the palette: {action}: {reason}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn labels_exist() {
    let spec = spec();
    let keys: BTreeSet<&str> = quoted(section(&spec, "1.3"))
        .filter_map(|word| word.split_whitespace().next())
        .filter(|word| word.starts_with("history-"))
        .collect();
    assert_eq!(keys.len(), 14, "{keys:?}");
    for key in keys {
        assert!(
            spork_session::LABEL_KEYS.contains(&key),
            "{key} is not in LABEL_KEYS"
        );
        for lang in Lang::ALL {
            assert!(Texts::new(lang).has(key), "{lang}: {key}");
        }
    }
}

/// The `.rs` files below `path` that are not test files.
fn sources(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_dir() {
        if path.file_name().is_some_and(|name| name == "tests") {
            return;
        }
        for entry in std::fs::read_dir(path).expect("a folder of sources") {
            sources(&entry.expect("an entry").path(), out);
        }
    } else if let Some(name) = path.file_name().and_then(|name| name.to_str())
        && name.ends_with(".rs")
        && !name.ends_with("tests.rs")
    {
        out.push(path.to_owned());
    }
}

#[test]
fn no_direct_reads() {
    // The panels of the spec; the output preview lives in `output/`.
    let panels = [
        "marks",
        "variable_data",
        "fold_editor",
        "fold_3d",
        "signature_plan",
        "creep",
        "gang",
        "tiling",
        "cut_plan",
        "output",
        "stats",
        "registration",
        "separations.rs",
    ];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/panels");
    let mut failures = Vec::new();
    for panel in panels {
        let path = root.join(panel);
        assert!(path.exists(), "{} is missing", path.display());
        let mut files = Vec::new();
        sources(&path, &mut files);
        assert!(!files.is_empty(), "{panel} has no sources");
        for file in files {
            let text = std::fs::read_to_string(&file).expect("a source file");
            for (n, line) in text
                .lines()
                .take_while(|line| line.trim() != "#[cfg(test)]")
                .enumerate()
            {
                let grouped = line.contains("use std::{") && line.contains("fs");
                if line.contains("std::fs") || grouped {
                    failures.push(format!("{}:{}: {}", file.display(), n + 1, line.trim()));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
