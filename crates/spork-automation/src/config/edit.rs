// SPDX-License-Identifier: GPL-3.0-or-later

//! Writes edited hot folders back into the text of `hotfolders.toml` (spec `hotfolder` 12.2).
//!
//! The rest of the file stays as it is: comments, the `[service]` table and every hot folder
//! that did not change keep their text. A changed or new hot folder is written as one table
//! with inline values, so that no sub-table of it can end up below another hot folder.

use toml_edit::{ArrayOfTables, DocumentMut, Item, Table};

use super::{HotfolderConfig, parse, syntax};
use crate::finding::Finding;

/// One hot folder of an edited configuration.
#[derive(Clone, Debug, PartialEq)]
pub struct Edited {
    /// Its place among the `[[hotfolder]]` tables of the text it was read from; `None` for a
    /// new one.
    pub origin: Option<usize>,
    /// Its fields now.
    pub config: HotfolderConfig,
}

/// The text with its hot folders replaced by `hotfolders`, in that order.
///
/// # Errors
/// `E_HF_CONFIG_SYNTAX` if `text` cannot be read, or if the written text would not read back
/// as the same hot folders.
pub fn write_hotfolders(text: &str, hotfolders: &[Edited]) -> Result<String, Finding> {
    let before = parse(text)?.hotfolders;
    let mut document: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| syntax(e.message(), 0, 0))?;
    let old = document
        .get("hotfolder")
        .and_then(Item::as_array_of_tables)
        .cloned()
        .unwrap_or_default();
    let mut tables = ArrayOfTables::new();
    for edited in hotfolders {
        let kept = edited
            .origin
            .filter(|&at| before.get(at) == Some(&edited.config))
            .and_then(|at| old.get(at));
        tables.push(match kept {
            Some(table) => table.clone(),
            None => {
                let mut table = table_of(&edited.config)?;
                // The comment above a changed hot folder stays with it.
                if let Some(old) = edited.origin.and_then(|at| old.get(at)) {
                    *table.decor_mut() = old.decor().clone();
                }
                table
            }
        });
    }
    if tables.is_empty() {
        document.remove("hotfolder");
    } else {
        document.insert("hotfolder", Item::ArrayOfTables(tables));
    }
    let written = document.to_string();
    let after = parse(&written)?.hotfolders;
    if after.iter().ne(hotfolders.iter().map(|e| &e.config)) {
        return Err(syntax("the edited hot folders do not read back", 0, 0));
    }
    Ok(written)
}

/// The keys of a hot folder in the order of spec 3.2.
const ORDER: [&str; 23] = [
    "name",
    "enabled",
    "input_dir",
    "template",
    "params",
    "profile",
    "output_dir",
    "output_pattern",
    "done",
    "error_dir",
    "mode",
    "stability",
    "filter",
    "filename_vars",
    "sidecar",
    "data",
    "concurrency",
    "timeout_minutes",
    "memory_mb",
    "max_file_mb",
    "polling_only",
    "post_actions",
    "on_error",
];

/// One hot folder as a table whose values are all inline, in the order of [`ORDER`].
fn table_of(config: &HotfolderConfig) -> Result<Table, Finding> {
    let text = toml::to_string(config).map_err(|e| syntax(&e.to_string(), 0, 0))?;
    let mut document: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| syntax(e.message(), 0, 0))?;
    let mut table = Table::new();
    for key in ORDER {
        let Some(item) = document.remove(key) else {
            continue;
        };
        let value = item
            .into_value()
            .map_err(|_| syntax("a value cannot be written inline", 0, 0))?;
        table.insert(key, Item::Value(value));
    }
    if let Some((key, _)) = document.iter().next() {
        return Err(syntax(&format!("unexpected key {key}"), 0, 0));
    }
    table.fmt();
    Ok(table)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::config::{Action, Done, Mode};

    const TEXT: &str = r#"# The hot folders of the print shop.
schema_version = 1

[service]
retention_days = 14 # two weeks

# Flyers from the web shop.
[[hotfolder]]
name = "flyer"
input_dir = "/hot/flyer/in"
template = "template.flat-nup"
output_dir = "/hot/flyer/out"
done = "delete"
error_dir = "/hot/flyer/error"

[hotfolder.stability]
checks = 5

# Booklets.
[[hotfolder]]
name = "booklet"
input_dir = "/hot/booklet/in"
template = "template.booklet-saddle"
output_dir = "/hot/booklet/out"
done = { dir = "/hot/booklet/done" }
error_dir = "/hot/booklet/error"
"#;

    fn read() -> Vec<Edited> {
        parse(TEXT)
            .expect("parse")
            .hotfolders
            .into_iter()
            .enumerate()
            .map(|(at, config)| Edited {
                origin: Some(at),
                config,
            })
            .collect()
    }

    #[test]
    fn nothing_changed_writes_the_same_text() {
        assert_eq!(write_hotfolders(TEXT, &read()).expect("write"), TEXT);
    }

    #[test]
    fn a_changed_hot_folder_keeps_the_comments_and_the_others() {
        let mut edited = read();
        edited[0].config.input_dir = PathBuf::from("/hot/flyer/new");
        edited[0].config.mode = Mode::Batch {
            quiet_seconds: 30.0,
            group: Some("(?P<group>.+)-\\d+".to_owned()),
        };
        edited[0]
            .config
            .params
            .insert("bleed".to_owned(), "3mm".to_owned());
        edited[0].config.post_actions = vec![
            Action::Copy {
                to: PathBuf::from("/archive"),
                subdir: Some("{hotfolder}".to_owned()),
            },
            Action::Chain {
                hotfolder: "booklet".to_owned(),
            },
        ];
        let written = write_hotfolders(TEXT, &edited).expect("write");
        assert!(written.starts_with("# The hot folders of the print shop."));
        assert!(written.contains("retention_days = 14 # two weeks"));
        assert!(written.contains("# Booklets."));
        assert!(written.contains("# Flyers from the web shop.\n[[hotfolder]]\nname = \"flyer\""));
        assert!(
            written.contains("params = { bleed = \"3mm\" }"),
            "{written}"
        );
        assert!(written.contains(r#"done = { dir = "/hot/booklet/done" }"#));
        assert!(!written.contains("[hotfolder.stability]"), "{written}");
        let back = parse(&written).expect("parse");
        assert_eq!(back.service.retention_days, 14);
        assert_eq!(back.hotfolders[0], edited[0].config);
        assert_eq!(back.hotfolders[1], edited[1].config);
    }

    #[test]
    fn new_duplicated_reordered_and_removed_hot_folders() {
        let old = read();
        let mut copy = old[1].config.clone();
        copy.name = "booklet-copy".to_owned();
        copy.done = Done::Delete;
        let edited = vec![
            old[1].clone(),
            Edited {
                origin: None,
                config: copy.clone(),
            },
        ];
        let written = write_hotfolders(TEXT, &edited).expect("write");
        let back = parse(&written).expect("parse").hotfolders;
        assert_eq!(back, vec![old[1].config.clone(), copy]);
        assert!(written.contains("# Booklets."));
        assert!(!written.contains("flyer"));

        let none = write_hotfolders(TEXT, &[]).expect("write");
        assert!(parse(&none).expect("parse").hotfolders.is_empty());
        assert!(none.contains("retention_days = 14 # two weeks"));
    }

    #[test]
    fn a_new_hot_folder_in_an_empty_file() {
        let mut config = read()[0].config.clone();
        config.name = "first".to_owned();
        let written = write_hotfolders(
            "schema_version = 1\n",
            &[Edited {
                origin: None,
                config: config.clone(),
            }],
        )
        .expect("write");
        assert_eq!(parse(&written).expect("parse").hotfolders, vec![config]);
    }

    #[test]
    fn an_unreadable_text_is_refused() {
        let error = write_hotfolders("schema_version = ", &[]).expect_err("refused");
        assert_eq!(error.code, crate::finding::codes::CONFIG_SYNTAX);
    }
}
