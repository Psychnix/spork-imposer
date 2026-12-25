// SPDX-License-Identifier: GPL-3.0-or-later

//! What the panel "Variable Daten" works out without drawing (`docs/specs/ui/panels-domain.md`
//! 3): the state of the data source, which layouts may be bound to it, which marks use a field,
//! which records to ask for, and the requests the actions send.

use std::collections::BTreeMap;

use serde_json::Value;
use spork_model::layout::{Generator, Layout, WorkStyle};
use spork_model::marks::{MarkAnchor, MarkDef, MarkDefRef, RepeatRule, SlotAnchor};
use spork_model::{DataFormat, DataSource, Issue, IssueCode, IssueLoc, LayoutId};
use spork_session::{Command, DocId, Request, RpcError, Slice, SliceData, TaskId};

use crate::session::{Entry, SliceState, SliceStore, Task, TaskStatus};

/// Records in one request of the table: the table asks for whole pages, so that the slices the
/// store keeps are the same however the view moved. It is also the slice the inspector reads the
/// field names from (`start: 0`), which one request then serves for both.
pub const PAGE: u64 = 20;

/// The most records one request may ask for (`spork-session`: `MAX_RECORDS`).
pub const MAX_PER_REQUEST: u32 = 1_000;

/// The reiter of the panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    /// The file, its format, the selection and the binding to layouts.
    #[default]
    Source,
    /// The fields and where they are used.
    Fields,
    /// The records as a table.
    Records,
    /// The check of the records.
    Check,
}

impl Tab {
    /// All of them in the order of the row.
    pub const ALL: [Self; 4] = [Self::Source, Self::Fields, Self::Records, Self::Check];

    /// The Fluent key of the title.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Source => "panel-variable-data-tab-source",
            Self::Fields => "panel-variable-data-tab-fields",
            Self::Records => "panel-variable-data-tab-records",
            Self::Check => "panel-variable-data-tab-check",
        }
    }

    /// The next tab (or the previous one), going round.
    #[must_use]
    pub fn step(self, forward: bool) -> Self {
        let at = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        let n = Self::ALL.len();
        Self::ALL[if forward {
            (at + 1) % n
        } else {
            (at + n - 1) % n
        }]
    }
}

/// The records of one page, as the session answered them.
#[derive(Clone, Copy, Debug)]
pub struct Page<'a> {
    /// The names of the fields.
    pub fields: &'a [String],
    /// Index of the first record.
    pub start: u64,
    /// One text per field and record.
    pub records: &'a [Vec<String>],
    /// Records in the file.
    pub total: u64,
}

/// The slice of the page `k` (numbered from 0).
#[must_use]
pub fn page_slice(k: u64) -> Slice {
    Slice::Records {
        start: k * PAGE,
        #[allow(
            clippy::cast_possible_truncation,
            reason = "PAGE is far below u32::MAX"
        )]
        count: PAGE as u32,
    }
}

/// The data of a records slice, once it has arrived.
#[must_use]
pub fn page_of(entry: &Entry) -> Option<Page<'_>> {
    // A page the session refused last (`no-data` after the source changed) is not shown, even
    // if an older answer is still kept.
    if matches!(entry.state, SliceState::Error(_)) {
        return None;
    }
    match entry.data.as_ref()? {
        SliceData::Records {
            fields,
            start,
            records,
            total,
        } => Some(Page {
            fields,
            start: *start,
            records,
            total: *total,
        }),
        _ => None,
    }
}

/// The page `k` of the store.
#[must_use]
pub fn page_in(store: &SliceStore, k: u64) -> Option<Page<'_>> {
    page_of(store.get(&page_slice(k))?)
}

/// The pages to ask for when the rows `first..end` are in view: those, and one page before and
/// after them. `total` is the number of records, `None` while it is not known (then only the
/// first page is asked for, which tells it).
#[must_use]
pub fn wanted_pages(first: u64, end: u64, total: Option<u64>) -> Vec<u64> {
    let Some(total) = total else {
        return vec![0];
    };
    if total == 0 {
        return vec![0];
    }
    let last = (total - 1) / PAGE;
    let from = (first / PAGE).saturating_sub(1).min(last);
    let to = (end.saturating_sub(1) / PAGE + 1).min(last);
    (from..=to).collect()
}

/// The text of a cell of the table (`None` while its page is not there).
#[must_use]
pub fn cell(store: &SliceStore, row: u64, column: usize) -> Option<&str> {
    let page = page_in(store, row / PAGE)?;
    page.records
        .get(usize::try_from(row.checked_sub(page.start)?).ok()?)?
        .get(column)
        .map(String::as_str)
}

/// Where the data source of the job stands.
#[derive(Debug)]
pub enum Phase<'a> {
    /// The job has none.
    NoSource,
    /// It has one that `open_data` has not read.
    NotOpened,
    /// `open_data` runs, or the first records are on their way.
    Reading {
        /// The Fluent key of the step, when the task told it.
        step: Option<&'a str>,
        /// The share done, when known.
        fraction: Option<f32>,
    },
    /// The file could not be read.
    Failed(&'a RpcError),
    /// The records can be asked for.
    Opened(Page<'a>),
}

/// The state of the data source: from the job, the last task `open_data` of the document and the
/// first page of records (which is asked for whenever the job has a source: the answer
/// `no-data` tells that nothing was read yet).
#[must_use]
pub fn phase<'a>(
    data: Option<&DataSource>,
    task: Option<&'a Task>,
    first_page: Option<&'a Entry>,
) -> Phase<'a> {
    if data.is_none() {
        return Phase::NoSource;
    }
    if let Some(task) = task {
        match &task.status {
            TaskStatus::Running => {
                return Phase::Reading {
                    step: (!task.step.is_empty()).then_some(task.step.as_str()),
                    fraction: task.fraction(),
                };
            }
            TaskStatus::Failed(error) => return Phase::Failed(error),
            _ => {}
        }
    }
    let Some(entry) = first_page else {
        return Phase::Reading {
            step: None,
            fraction: None,
        };
    };
    if let Some(page) = page_of(entry) {
        return Phase::Opened(page);
    }
    match &entry.state {
        SliceState::Error(error) if error.code == "no-data" => Phase::NotOpened,
        SliceState::Error(error) => Phase::Failed(error),
        _ => Phase::Reading {
            step: None,
            fraction: None,
        },
    }
}

/// The task `open_data` of the document that is the newest: a running one, else the last that
/// finished. A finished task that read another source than `data` (`reads` keeps the source of
/// each) is left out: its failure is not that of the source the job names now.
#[must_use]
pub fn last_open<'a>(
    tasks: &'a crate::session::TaskStore,
    reads: &BTreeMap<TaskId, DataSource>,
    doc: DocId,
    data: Option<&DataSource>,
) -> Option<&'a Task> {
    tasks
        .ordered()
        .into_iter()
        .find(|t| t.kind == "open_data" && t.doc == Some(doc))
        .filter(|t| t.is_running() || reads.get(&t.id).is_none_or(|read| Some(read) == data))
}

/// Why a layout cannot be bound to the data (`docs/specs/vdp.md` 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Only cut and stack and continuous n-up carry records.
    Generator,
    /// Work and turn and work and tumble print each position twice from one form.
    WorkStyle,
    /// A hidden slot would leave out its records on every sheet.
    HiddenSlots,
    /// The job has no data source.
    NoSource,
}

impl Reason {
    /// The Fluent key of the text.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Generator => "panel-variable-data-why-generator",
            Self::WorkStyle => "panel-variable-data-why-work-style",
            Self::HiddenSlots => "panel-variable-data-why-hidden",
            Self::NoSource => "panel-variable-data-why-source",
        }
    }
}

/// Whether the layout may be bound to the data; else why not. Switching the binding off is
/// always allowed, whatever the layout looks like now.
///
/// # Errors
/// The first reason that holds.
pub fn can_bind(layout: &Layout, has_source: bool) -> Result<(), Reason> {
    if !matches!(
        layout.generator,
        Generator::CutStack { .. } | Generator::NUpSequential { .. }
    ) {
        return Err(Reason::Generator);
    }
    if matches!(
        layout.sheet.work_style,
        WorkStyle::WorkAndTurn | WorkStyle::WorkAndTumble
    ) {
        return Err(Reason::WorkStyle);
    }
    if layout.overrides.iter().any(|o| o.hidden) {
        return Err(Reason::HiddenSlots);
    }
    if !has_source {
        return Err(Reason::NoSource);
    }
    Ok(())
}

/// The findings of the engine about the binding of a layout to the data: the missing source,
/// and a value of `variable_data` or `data` it refused.
#[must_use]
pub fn binding_findings(issues: &[Issue], layout: LayoutId) -> Vec<&Issue> {
    issues
        .iter()
        .filter(|issue| {
            matches!(issue.location, IssueLoc::Layout { id } if id == layout)
                && (issue.code == IssueCode::SourceMissing
                    || (issue.code == IssueCode::InvalidValue
                        && matches!(
                            issue.args.get("field").map(String::as_str),
                            Some("variable_data" | "data")
                        )))
        })
        .collect()
}

// --- fields --------------------------------------------------------------------------------

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether `text` names the field: `data.<Feld>` or `data["<Feld>"]`, not as part of a longer
/// name (`metadata.x`, `data.name2` for the field `name`).
#[must_use]
pub fn mentions(text: &str, field: &str) -> bool {
    if field.is_empty() {
        return false;
    }
    let dotted = format!("data.{field}");
    let mut from = 0;
    while let Some(at) = text[from..].find(&dotted) {
        let start = from + at;
        let end = start + dotted.len();
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        if !before.is_some_and(word_char) && !after.is_some_and(word_char) {
            return true;
        }
        from = start + text[start..].chars().next().map_or(1, char::len_utf8);
    }
    let quoted = format!("data[\"{}\"]", quoted(field));
    let mut from = 0;
    while let Some(at) = text[from..].find(&quoted) {
        let start = from + at;
        if !text[..start].chars().next_back().is_some_and(word_char) {
            return true;
        }
        from = start + 1;
    }
    false
}

fn value_mentions(value: &Value, field: &str) -> bool {
    match value {
        Value::String(text) => mentions(text, field),
        Value::Array(items) => items.iter().any(|v| value_mentions(v, field)),
        Value::Object(map) => map.values().any(|v| value_mentions(v, field)),
        _ => false,
    }
}

/// Whether the (effective) definition of a mark uses the field in its template, its condition
/// or its shift: any text of the definition besides its id and name.
#[must_use]
pub fn uses_field(def: &MarkDef, field: &str) -> bool {
    let Ok(Value::Object(map)) = serde_json::to_value(def) else {
        return false;
    };
    map.iter()
        .filter(|(key, _)| !matches!(key.as_str(), "id" | "name"))
        .any(|(_, value)| value_mentions(value, field))
}

/// `field` inside double quotes of the expression language: `\\`, `\"` and `\n` are its
/// escapes.
fn quoted(field: &str) -> String {
    let mut quoted = String::with_capacity(field.len());
    for c in field.chars() {
        match c {
            '\\' => quoted.push_str("\\\\"),
            '"' => quoted.push_str("\\\""),
            '\n' => quoted.push_str("\\n"),
            c => quoted.push(c),
        }
    }
    quoted
}

/// The text of a template that shows the field.
#[must_use]
pub fn field_template(field: &str) -> String {
    // A name after the dot follows the rule of the expression language: a letter or `_` first,
    // then letters, digits and `_`. Its keywords cannot stand there.
    let plain = field
        .chars()
        .next()
        .is_some_and(|c| c == '_' || c.is_alphabetic())
        && field.chars().all(word_char)
        && !matches!(field, "true" | "false" | "and" | "or" | "not");
    if plain {
        format!("{{data.{field}}}")
    } else {
        format!("{{data[\"{}\"]}}", quoted(field))
    }
}

/// The definition of the mark "text with this field": an inline text at the centre of each
/// slot, once per slot. `None` when the template does not parse.
#[must_use]
pub fn text_mark(field: &str) -> Option<MarkDefRef> {
    let MarkDefRef::Inline { mut def } =
        spork_session::defaults::text(&field_template(field), 8.0)?
    else {
        return None;
    };
    def.name = field.to_owned();
    def.anchor = MarkAnchor::Slot {
        at: SlotAnchor::Point {
            anchor: spork_geom::Anchor9::Center,
        },
        offset: spork_geom::Point::default(),
    };
    def.repeat = RepeatRule::PerSlot;
    Some(MarkDefRef::Inline { def })
}

// --- requests ------------------------------------------------------------------------------

/// `set_property` of a field of the job.
#[must_use]
pub fn set_job(doc: DocId, pointer: &str, value: Value) -> Request {
    Request::Dispatch {
        doc,
        command: Command::SetProperty {
            path: spork_model::PropertyPath {
                target: spork_model::EntityPath::Job,
                pointer: pointer.to_owned(),
            },
            value,
        },
        if_revision: None,
    }
}

/// `set_property` of a field of a layout.
#[must_use]
pub fn set_layout(doc: DocId, layout: LayoutId, pointer: &str, value: Value) -> Request {
    Request::Dispatch {
        doc,
        command: Command::SetProperty {
            path: spork_model::PropertyPath {
                target: spork_model::EntityPath::Layout { id: layout },
                pointer: pointer.to_owned(),
            },
            value,
        },
        if_revision: None,
    }
}

/// The format of a file by its name: `.xlsx` is a spreadsheet, everything else delimited text
/// with the separator and the encoding found out when it is read.
#[must_use]
pub fn format_of(path: &str) -> DataFormat {
    let xlsx = std::path::Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("xlsx"));
    if xlsx {
        DataFormat::spreadsheet()
    } else {
        DataFormat::delimited()
    }
}

/// The value of `set_property` Job `/data` for a file chosen by the user.
#[must_use]
pub fn source_value(path: &str) -> Value {
    serde_json::to_value(DataSource::new(path, format_of(path))).unwrap_or(Value::Null)
}

/// The wire name of a value of an enumeration, as the pointer `/data/format/…` takes it.
#[must_use]
pub fn wire<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// The texts of a record for a screen reader: "Datensatz 7: Anna, Hamburg".
#[must_use]
pub fn row_values(store: &SliceStore, row: u64, fields: usize) -> Option<String> {
    let page = page_in(store, row / PAGE)?;
    let record = page
        .records
        .get(usize::try_from(row.checked_sub(page.start)?).ok()?)?;
    Some(
        record
            .iter()
            .take(fields)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", "),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_is_found_in_both_spellings_and_not_inside_longer_names() {
        assert!(mentions("{data.Name}\n{data.Ort}", "Name"));
        assert!(mentions("{data.Name}\n{data.Ort}", "Ort"));
        assert!(mentions("x {data[\"Stra\u{df}e\"]}", "Stra\u{df}e"));
        assert!(mentions("data.Name == \"a\"", "Name"));
        assert!(!mentions("{data.Names}", "Name"));
        assert!(!mentions("{metadata.Name}", "Name"));
        assert!(!mentions("{data.Name2}", "Name"));
        assert!(!mentions("{job.name}", "Name"));
        assert!(!mentions("{data[\"Name 2\"]}", "Name"));
        // A later place counts when the first is part of a longer name.
        assert!(mentions("{data.Name2} {data.Name}", "Name"));
    }

    #[test]
    fn pages_around_the_view_are_asked_for_and_never_beyond_the_file() {
        // Nothing known yet: the first page tells the number of records.
        assert_eq!(wanted_pages(0, 10, None), vec![0]);
        assert_eq!(wanted_pages(0, 0, Some(0)), vec![0]);
        // The first screen and one page after it.
        assert_eq!(wanted_pages(0, 15, Some(10_000)), vec![0, 1]);
        // Rows 4000 to 4015: the page before and the page after.
        assert_eq!(
            wanted_pages(4_000, 4_015, Some(10_000)),
            vec![199, 200, 201]
        );
        // The end of the file.
        let last = (10_000 - 1) / PAGE;
        assert_eq!(
            *wanted_pages(9_990, 10_000, Some(10_000)).last().unwrap(),
            last
        );
        // A short file.
        assert_eq!(wanted_pages(0, 5, Some(5)), vec![0]);
        // Every request is far below the limit of the session.
        assert!(PAGE <= u64::from(MAX_PER_REQUEST));
    }

    #[test]
    fn the_format_follows_the_extension() {
        assert_eq!(format_of("/a/b.xlsx"), DataFormat::spreadsheet());
        assert_eq!(format_of("/a/b.XLSX"), DataFormat::spreadsheet());
        assert_eq!(format_of("/a/b.csv"), DataFormat::delimited());
        assert_eq!(format_of("/a/b.tsv"), DataFormat::delimited());
        assert_eq!(format_of("/a/b"), DataFormat::delimited());
        let value = source_value("/a/b.csv");
        assert_eq!(value["path_abs"], "/a/b.csv");
        assert_eq!(value["format"]["kind"], "delimited");
    }

    #[test]
    fn the_template_of_a_field_uses_the_brackets_when_the_name_needs_them() {
        assert_eq!(field_template("Name"), "{data.Name}");
        assert_eq!(field_template("Stra\u{df}e"), "{data.Stra\u{df}e}");
        assert_eq!(field_template("Name 2"), "{data[\"Name 2\"]}");
        assert_eq!(field_template("2nd"), "{data[\"2nd\"]}");
        assert_eq!(field_template("a\"b\\c"), "{data[\"a\\\"b\\\\c\"]}");
    }

    #[test]
    fn the_template_of_a_field_names_that_field_whatever_its_name_holds() {
        for field in [
            "Name",
            "Name 2",
            "Zoll \"",
            "C:\\Pfad",
            "zwei\nZeilen",
            "{x}",
            "'",
            "true",
            "false",
            "and",
            "or",
            "not",
            "True",
            "\u{b2}nd Zeile",
            "\u{b2}nd",
            "\u{2460}Name",
            "\u{663}x",
            "_intern",
        ] {
            let template = spork_expr::Template::parse(&field_template(field))
                .unwrap_or_else(|e| panic!("{field:?}: {e:?}"));
            assert_eq!(
                template.variables(),
                vec![["data".to_owned(), field.to_owned()].as_slice()],
                "{field:?}"
            );
            let Some(MarkDefRef::Inline { def }) = text_mark(field) else {
                panic!("{field:?}: no mark");
            };
            assert!(uses_field(&def, field), "{field:?} is listed as used");
        }
    }

    #[test]
    fn the_text_mark_is_per_slot_in_the_middle_and_names_the_field() {
        let Some(MarkDefRef::Inline { def }) = text_mark("Name") else {
            panic!("an inline mark");
        };
        assert_eq!(def.name, "Name");
        assert_eq!(def.repeat, RepeatRule::PerSlot);
        assert!(matches!(
            def.anchor,
            MarkAnchor::Slot {
                at: SlotAnchor::Point {
                    anchor: spork_geom::Anchor9::Center
                },
                ..
            }
        ));
        assert!(uses_field(&def, "Name"));
        assert!(!uses_field(&def, "Ort"));
        assert!(text_mark("Name 2").is_some());
    }

    #[test]
    fn a_page_the_session_refused_last_is_no_longer_shown() {
        let t0 = std::time::Instant::now();
        let mut store = SliceStore::new();
        let first = page_slice(0);
        store.want(&first, t0);
        store.apply(
            &first,
            Ok((
                1,
                SliceData::Records {
                    fields: vec!["Name".into()],
                    start: 0,
                    records: vec![vec!["B".into()]],
                    total: 1,
                },
            )),
        );
        let source = DataSource::new("a.csv", DataFormat::delimited());
        assert!(matches!(
            phase(Some(&source), None, store.get(&first)),
            Phase::Opened(_)
        ));
        // The source changed back (undo): the session says the records are not read.
        store.refresh_records();
        store.apply(
            &first,
            Err(RpcError {
                code: "no-data".into(),
                message: String::new(),
                holder: None,
                missing: None,
            }),
        );
        assert!(page_in(&store, 0).is_none());
        assert!(matches!(
            phase(Some(&source), None, store.get(&first)),
            Phase::NotOpened
        ));
    }

    #[test]
    fn a_failed_read_belongs_to_the_source_it_read() {
        let doc = DocId(1);
        let a = DataSource::new("a.csv", DataFormat::delimited());
        let b = DataSource::new("b.csv", DataFormat::delimited());
        let mut tasks = crate::session::TaskStore::new();
        let mut reads = BTreeMap::new();
        tasks.started(TaskId(4), spork_session::TaskSpec::OpenData { doc });
        reads.insert(TaskId(4), b.clone());
        // While it runs it is shown whatever the job names.
        assert!(last_open(&tasks, &reads, doc, Some(&a)).is_some());
        tasks.finished(
            TaskId(4),
            spork_session::TaskOutcome::Failed {
                error: RpcError {
                    code: "task-failed".into(),
                    message: String::new(),
                    holder: None,
                    missing: None,
                },
            },
        );
        assert!(last_open(&tasks, &reads, doc, Some(&b)).is_some());
        // Undo went back to the first source: the failure of the second is not its own.
        assert!(last_open(&tasks, &reads, doc, Some(&a)).is_none());
        // A task whose source is not known is shown as before.
        assert!(last_open(&tasks, &BTreeMap::new(), doc, Some(&a)).is_some());
    }

    #[test]
    fn tabs_go_round() {
        assert_eq!(Tab::Source.step(true), Tab::Fields);
        assert_eq!(Tab::Check.step(true), Tab::Source);
        assert_eq!(Tab::Source.step(false), Tab::Check);
    }
}
