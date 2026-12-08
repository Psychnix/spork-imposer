// SPDX-License-Identifier: GPL-3.0-or-later

//! Variable data (Spec VDP 3–6): binding, pieces and counters, record variables, the field
//! check and the marking of variable marks.

mod common;

use std::sync::Arc;

use common::{TestJob, id};
use serde_json::json;
use spork_engine::{Records, Table};
use spork_geom::{Length, Point, Side, Size};
use spork_model::common::{Axis, Count, MarkId};
use spork_model::imposed::{MarkGeom, PlacedMark};
use spork_model::layout::{
    BackPattern, BlankSlots, DuplexMode, FillLastSheet, Generator, NUpOrder, Pattern, SlotKey,
    SlotOverride, SlotRotation, Spacing, StackOrder, WorkStyle,
};
use spork_model::marks::{MarkDef, MarkDefRef, MarkInstance};
use spork_model::{DataFormat, DataSource, ImposedJob, ImposedSheet, IssueCode, IssueLoc, Surface};

fn mm(v: f64) -> Length {
    Length::mm(v)
}

fn cut(rows: u32, cols: u32, items: u32, duplex: bool) -> Generator {
    Generator::CutStack {
        rows,
        cols,
        slot_size: Size::new(mm(90.0), mm(50.0)),
        stack_order: StackOrder::RowMajor,
        max_stack: None,
        blank_slots: BlankSlots::AtEnd,
        duplex,
        // Variable data replaces these.
        copies: 7,
        items_per_slot: items,
        sequential_lanes: 0,
        lane_axis: Axis::Rows,
    }
}

fn nup(rows: u32, cols: u32, order: NUpOrder) -> Generator {
    Generator::NUpSequential {
        rows,
        cols,
        slot_size: Size::new(mm(90.0), mm(50.0)),
        order,
        copies_per_page: 7,
        fill_last_sheet: FillLastSheet::Blank,
        duplex_mode: DuplexMode::Off,
    }
}

/// `n` records with the fields `Name` and `Zusatz` (empty for every third).
fn table(n: usize) -> Table {
    Table {
        fields: vec!["Name".into(), "Zusatz".into(), "Ort mit Leerzeichen".into()],
        rows: (1..=n)
            .map(|i| {
                vec![
                    format!("Name {i}"),
                    if i % 3 == 0 {
                        String::new()
                    } else {
                        format!("Zusatz {i}")
                    },
                    format!("Ort {i}"),
                ]
            })
            .collect(),
    }
}

/// A job of `pages` pages with one layout, variable data on, and `records`.
fn vdp(pages: usize, generator: Generator, records: Option<Table>) -> TestJob {
    let mut t = TestJob::new(pages, (90.0, 50.0), 0.0).layout(
        generator,
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    t.last_layout().variable_data = true;
    t.job.data = Some(DataSource::new(
        "/daten/adressen.csv",
        DataFormat::delimited(),
    ));
    t.records = records.map(|r| Arc::new(r) as Arc<dyn Records>);
    t
}

fn def(v: serde_json::Value) -> MarkDef {
    serde_json::from_value(v).expect("mark definition")
}

/// Adds a text mark with `template` in the centre of each slot, for piece `piece`.
fn text(t: &mut TestJob, n: u128, template: &str, piece: u32) -> MarkId {
    let mark = MarkId(id(500 + n));
    t.last_layout().marks.push(MarkInstance {
        id: mark,
        def: MarkDefRef::Inline {
            def: Box::new(def(json!({
                "id": format!("test.text{n}"), "name": "Text",
                "kind": { "kind": "text", "template": template, "font": "Inter", "size": "6pt" },
                "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "center" } },
                "repeat": { "kind": "per_slot" }
            }))),
        },
        enabled: true,
        overrides: serde_json::Map::new(),
        piece,
    });
    mark
}

fn texts(m: &PlacedMark) -> Option<String> {
    match &m.geom {
        MarkGeom::Text { runs, .. } => Some(
            runs.iter()
                .map(|r| r.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        _ => None,
    }
}

/// The text marks of each placement of `side`, in slot order: the slot is the one whose trim
/// holds the text origin.
fn slot_texts(side: &Surface) -> Vec<Vec<String>> {
    side.placements
        .iter()
        .map(|p| {
            side.marks
                .iter()
                .filter(|m| match &m.geom {
                    MarkGeom::Text { ctm, .. } => {
                        p.trim_rect.contains_point(ctm.apply(Point::new(0.0, 0.0)))
                    }
                    _ => false,
                })
                .filter_map(texts)
                .collect()
        })
        .collect()
}

/// After cutting, the piles of `slots` stacked in this order: the texts of each piece.
fn stacked(job: &ImposedJob, slots: &[usize]) -> Vec<Vec<String>> {
    slots
        .iter()
        .flat_map(|&slot| {
            job.sheets.iter().filter_map(move |s| {
                let all = slot_texts(&s.front);
                s.front.placements[slot]
                    .logical_page
                    .map(|_| all[slot].clone())
            })
        })
        .collect()
}

fn issues_of(job: &ImposedJob, code: IssueCode) -> Vec<&spork_model::Issue> {
    job.issues.iter().filter(|i| i.code == code).collect()
}

fn arg<'a>(issue: &'a spork_model::Issue, name: &str) -> Option<&'a str> {
    issue.args.get(name).map(String::as_str)
}

#[test]
fn ten_records_on_two_by_two_follow_the_stack() {
    let mut t = vdp(1, cut(2, 2, 1, false), Some(table(10)));
    text(&mut t, 1, "{data.Name}", 1);
    let job = t.impose();
    assert!(
        issues_of(&job, IssueCode::InvalidValue).is_empty(),
        "{:?}",
        job.issues
    );
    // Four stacks of at most ⌈10 ÷ 4⌉ = 3 sheets.
    assert_eq!(job.sheets.len(), 3);
    let order: Vec<Vec<String>> = stacked(&job, &[0, 1, 2, 3]);
    let expected: Vec<Vec<String>> = (1..=10).map(|i| vec![format!("Name {i}")]).collect();
    assert_eq!(order, expected);
    for (s, yields) in job.sheets.iter().zip([4, 3, 3]) {
        assert_eq!((s.copies, s.run_length), (1, 1));
        assert_eq!(s.yield_per_sheet, yields);
    }
}

#[test]
fn pieces_of_a_slot_count_numbers_and_records() {
    // m = 3, N = 10: four items, the last with one record.
    let mut t = vdp(1, cut(1, 2, 3, false), Some(table(10)));
    for piece in 1..=3 {
        text(&mut t, u128::from(piece), "{record}:{counter}", piece);
    }
    let job = t.impose();
    assert_eq!(job.sheets.len(), 2);
    let order = stacked(&job, &[0, 1]);
    let mut expected: Vec<Vec<String>> = (0..4)
        .map(|p| (1..=3).map(|j| format!("{0}:{0}", p * 3 + j)).collect())
        .collect();
    // Pieces 11 and 12 have no record: their marks are left out without a finding.
    expected[3] = vec!["10:10".into()];
    assert_eq!(order, expected);
    assert!(
        issues_of(&job, IssueCode::InvalidValue).is_empty(),
        "{:?}",
        job.issues
    );
    assert_eq!(
        job.sheets
            .iter()
            .map(|s| s.yield_per_sheet)
            .collect::<Vec<_>>(),
        [6, 4]
    );
}

#[test]
fn pieces_count_without_variable_data_as_well() {
    let mut t = TestJob::new(4, (90.0, 50.0), 0.0).layout(
        cut(1, 2, 2, false),
        (320.0, 450.0),
        WorkStyle::Simplex,
    );
    if let Generator::CutStack { copies, .. } = &mut t.last_layout().generator {
        *copies = 1;
    }
    text(&mut t, 1, "{counter}", 1);
    text(&mut t, 2, "{counter}", 2);
    // A piece above the pieces per slot counts as the last.
    text(&mut t, 3, "{counter}!", 9);
    let job = t.impose();
    let order = stacked(&job, &[0, 1]);
    let expected: Vec<Vec<String>> = (0..4)
        .map(|p| {
            vec![
                format!("{}", 2 * p + 1),
                format!("{}", 2 * p + 2),
                format!("{}!", 2 * p + 2),
            ]
        })
        .collect();
    assert_eq!(order, expected);
}

#[test]
fn nup_records_follow_the_slot_order() {
    let mut t = vdp(1, nup(2, 2, NUpOrder::NCol), Some(table(6)));
    text(&mut t, 1, "{record}/{record.count}", 1);
    let job = t.impose();
    assert_eq!(job.sheets.len(), 2);
    let texts: Vec<Vec<Vec<String>>> = job.sheets.iter().map(|s| slot_texts(&s.front)).collect();
    let one = |s: &str| vec![s.to_owned()];
    // Column by column: slots 0, 2, 1, 3.
    assert_eq!(texts[0], [one("1/6"), one("3/6"), one("2/6"), one("4/6")]);
    assert_eq!(texts[1][0], one("5/6"));
    assert_eq!(texts[1][2], one("6/6"));
    assert_eq!(job.sheets[1].yield_per_sheet, 2);
}

#[test]
fn the_selection_and_bracketed_fields() {
    let mut t = vdp(1, cut(1, 1, 1, false), Some(table(10)));
    if let Some(data) = &mut t.job.data {
        data.first = 3;
        data.count = Some(4);
    }
    text(&mut t, 1, "{record} {data[\"Ort mit Leerzeichen\"]}", 1);
    let job = t.impose();
    let order = stacked(&job, &[0]);
    let expected: Vec<Vec<String>> = (3..=6).map(|i| vec![format!("{i} Ort {i}")]).collect();
    assert_eq!(order, expected);
}

#[test]
fn an_address_block_leaves_out_an_empty_line() {
    let mut t = vdp(1, cut(1, 1, 1, false), Some(table(3)));
    text(
        &mut t,
        1,
        "{data.Name}\n{if data.Zusatz != ''}{data.Zusatz}\n{end}{data[\"Ort mit Leerzeichen\"]}",
        1,
    );
    let job = t.impose();
    let order = stacked(&job, &[0]);
    assert_eq!(order[1], ["Name 2\nZusatz 2\nOrt 2"]);
    assert_eq!(order[2], ["Name 3\nOrt 3"]);
}

#[test]
fn only_one_unit_of_cut_and_stack_or_nup() {
    let step = Generator::StepRepeat {
        rows: Count::Fixed(2),
        cols: Count::Fixed(2),
        slot_size: Size::new(mm(90.0), mm(50.0)),
        rotation: SlotRotation::Fixed {
            rotation: spork_geom::Quadrant::R0,
        },
        spacing: Spacing::Gutters {
            h: Length::ZERO,
            v: Length::ZERO,
        },
        row_heights: None,
        col_widths: None,
        front: Pattern::SamePage,
        back: BackPattern::None,
        fill_last_sheet: FillLastSheet::Blank,
    };
    for (pages, generator, reason) in [
        (1, step, "generator"),
        (2, cut(2, 2, 1, false), "units"),
        (3, cut(2, 2, 1, true), "units"),
    ] {
        let job = vdp(pages, generator, Some(table(5))).impose();
        assert!(job.sheets.is_empty());
        let found = issues_of(&job, IssueCode::InvalidValue);
        assert_eq!(found.len(), 1, "{:?}", job.issues);
        assert_eq!(arg(found[0], "field"), Some("variable_data"));
        assert_eq!(arg(found[0], "reason"), Some(reason));
    }
    // A duplex pair is one unit.
    let mut t = vdp(2, cut(2, 2, 1, true), Some(table(5)));
    t.last_layout().sheet.work_style = WorkStyle::WorkAndBack;
    let job = t.impose();
    assert_eq!(job.sheets.len(), 2);
    assert!(job.sheets[0].back.is_some());
}

/// Work and turn or tumble prints each position twice from one form; both copies would carry
/// the same record.
#[test]
fn doubled_work_styles_are_refused() {
    for style in [WorkStyle::WorkAndTurn, WorkStyle::WorkAndTumble] {
        let mut t = vdp(1, nup(1, 2, NUpOrder::ZRow), Some(table(4)));
        t.last_layout().sheet.work_style = style;
        let job = t.impose();
        assert!(job.sheets.is_empty(), "{style:?}");
        let found = issues_of(&job, IssueCode::InvalidValue);
        assert_eq!(found.len(), 1, "{style:?}: {:?}", job.issues);
        assert_eq!(arg(found[0], "field"), Some("variable_data"));
        assert_eq!(arg(found[0], "reason"), Some("work_style"));
    }
    // Work and back prints every record once.
    let mut t = vdp(1, nup(1, 2, NUpOrder::ZRow), Some(table(4)));
    t.last_layout().sheet.work_style = WorkStyle::WorkAndBack;
    let job = t.impose();
    assert_eq!(job.sheets.len(), 2);
    assert!(job.sheets.iter().all(|s| s.yield_per_sheet == 2));
}

/// A hidden slot would leave out the records of its position on every sheet: four records on
/// 2 × 2 with one slot hidden would give three pieces. Front and back pages form one unit.
#[test]
fn hidden_slots_are_refused() {
    for side in [Side::Front, Side::Back] {
        let mut t = vdp(2, cut(2, 2, 1, true), Some(table(4)));
        t.last_layout().sheet.work_style = WorkStyle::WorkAndBack;
        t.last_layout().overrides.push(SlotOverride {
            slot: SlotKey { side, index: 1 },
            offset: Point::new(Length::ZERO, Length::ZERO),
            rotation: None,
            hidden: true,
        });
        let job = t.impose();
        assert!(job.sheets.is_empty(), "{side:?}");
        let found = issues_of(&job, IssueCode::InvalidValue);
        assert_eq!(found.len(), 1, "{side:?}: {:?}", job.issues);
        assert_eq!(arg(found[0], "field"), Some("variable_data"));
        assert_eq!(arg(found[0], "reason"), Some("hidden_slots"));
    }
    // A shift alone keeps every record.
    let mut t = vdp(2, cut(2, 2, 1, true), Some(table(4)));
    t.last_layout().sheet.work_style = WorkStyle::WorkAndBack;
    t.last_layout().overrides.push(SlotOverride {
        slot: SlotKey {
            side: Side::Front,
            index: 1,
        },
        offset: Point::new(Length::mm(1.0), Length::ZERO),
        rotation: None,
        hidden: false,
    });
    let job = t.impose();
    assert_eq!(job.sheets.len(), 1);
    assert_eq!(job.sheets[0].yield_per_sheet, 4);
}

#[test]
fn without_records_the_layout_stays_empty() {
    let mut t = vdp(1, cut(2, 2, 1, false), None);
    let job = t.impose();
    assert!(job.sheets.is_empty());
    let missing = issues_of(&job, IssueCode::SourceMissing);
    assert_eq!(missing.len(), 1);
    assert_eq!(arg(missing[0], "path"), Some("/daten/adressen.csv"));
    t.job.data = None;
    let job = t.impose();
    let invalid = issues_of(&job, IssueCode::InvalidValue);
    assert_eq!(invalid.len(), 1);
    assert_eq!(arg(invalid[0], "field"), Some("data"));
    // No records selected: empty, without a finding.
    let job = vdp(1, cut(2, 2, 1, false), Some(table(0))).impose();
    assert!(
        job.sheets.is_empty() && job.issues.is_empty(),
        "{:?}",
        job.issues
    );
}

#[test]
fn an_unknown_field_is_reported_once_and_its_mark_left_out() {
    let mut t = vdp(1, cut(2, 2, 1, false), Some(table(10)));
    let bad = text(&mut t, 1, "{data.Fehlt} {data.Name}", 1);
    text(&mut t, 2, "{data.Name}", 1);
    let job = t.impose();
    let found = issues_of(&job, IssueCode::InvalidValue);
    assert_eq!(found.len(), 1, "{:?}", job.issues);
    assert_eq!(arg(found[0], "field"), Some("data"));
    assert_eq!(arg(found[0], "name"), Some("Fehlt"));
    assert_eq!(
        found[0].location,
        IssueLoc::Mark {
            layout: t.job.layouts[0].id,
            id: bad
        }
    );
    let all: Vec<String> = job
        .sheets
        .iter()
        .flat_map(|s| s.front.marks.iter().filter_map(texts))
        .collect();
    assert_eq!(all.len(), 10);
    assert!(all.iter().all(|s| s.starts_with("Name ")));
}

#[test]
fn variable_marks_are_marked() {
    let mut t = vdp(1, cut(1, 2, 1, false), Some(table(4)));
    text(&mut t, 1, "{data.Name}", 1);
    text(&mut t, 2, "{layout.name}", 1);
    text(&mut t, 3, "{counter}", 1);
    t.last_layout().marks.push(MarkInstance {
        id: MarkId(id(600)),
        def: MarkDefRef::Inline {
            def: Box::new(def(json!({
                "id": "test.crop", "name": "Schnitt",
                "kind": { "kind": "crop", "length": "3mm", "offset": "2mm", "width": "0.25pt" },
                "anchor": { "kind": "slot", "at": { "kind": "corner_each" } },
                "repeat": { "kind": "per_slot" },
                "visibility": { "condition": "record > 1" }
            }))),
        },
        enabled: true,
        overrides: serde_json::Map::new(),
        piece: 1,
    });
    let job = t.impose();
    let sheet: &ImposedSheet = &job.sheets[0];
    let marks = &sheet.front.marks;
    let variable = |m: &PlacedMark| (texts(m), m.variable);
    let flags: Vec<(Option<String>, bool)> = marks.iter().map(variable).collect();
    assert!(flags.contains(&(Some("Name 1".into()), true)));
    assert!(flags.contains(&(Some("Layout 0".into()), false)));
    assert!(flags.contains(&(Some("1".into()), true)));
    // The crop marks depend on the record through their condition.
    assert!(flags.contains(&(None, true)), "{flags:?}");
}

/// Records that cannot read one record.
struct Broken(Table);

impl Records for Broken {
    fn fields(&self) -> &[String] {
        self.0.fields()
    }
    fn len(&self) -> u64 {
        self.0.len()
    }
    fn record(&self, index: u64) -> Result<Vec<String>, String> {
        if index == 1 {
            Err("gone".into())
        } else {
            self.0.record(index)
        }
    }
}

#[test]
fn a_record_that_cannot_be_read_is_reported() {
    let mut t = vdp(1, cut(1, 1, 1, false), None);
    t.records = Some(Arc::new(Broken(table(3))));
    text(&mut t, 1, "{data.Name}", 1);
    let job = t.impose();
    let missing = issues_of(&job, IssueCode::SourceMissing);
    assert_eq!(missing.len(), 1);
    assert_eq!(arg(missing[0], "reason"), Some("gone"));
    assert_eq!(
        stacked(&job, &[0]),
        [vec!["Name 1".to_owned()], vec![], vec!["Name 3".to_owned()]]
    );
}

#[test]
fn records_split_the_output_by_the_pieces_of_the_first_sheet() {
    use spork_engine::output::{PressOutput, plan_output};
    use spork_model::compose::FileContent;
    use spork_model::output::{OutputSettings, SplitMode};

    // Ten records on 2 × 2: sheets of 4, 4 and 2 pieces.
    let t = vdp(1, nup(2, 2, NUpOrder::ZRow), Some(table(10)));
    let plan = t.plan();
    let outlines = plan.outlines();
    let yields: Vec<u32> = outlines.iter().map(|o| o.yield_per_sheet).collect();
    assert_eq!(yields, [4, 4, 2]);
    assert!(outlines.iter().all(|o| o.variable));
    let mut settings = OutputSettings {
        split: SplitMode::Records { count: 8 },
        ..OutputSettings::default()
    };
    let sheets = |settings: &OutputSettings| -> Vec<Vec<u32>> {
        plan_output(&outlines, settings, &|_| PressOutput::default())
            .iter()
            .map(|f| f.pages.iter().map(|p| p.sheet).collect())
            .collect()
    };
    assert_eq!(sheets(&settings), [vec![0, 1], vec![2]]);
    settings.split = SplitMode::Records { count: 5 };
    assert_eq!(sheets(&settings), [vec![0, 1], vec![2]]);
    settings.split = SplitMode::Records { count: 4 };
    assert_eq!(sheets(&settings), [vec![0], vec![1], vec![2]]);
    // Background and variable data of each file.
    settings.separate_variable_data = true;
    let contents: Vec<(Vec<u32>, FileContent)> =
        plan_output(&outlines, &settings, &|_| PressOutput::default())
            .iter()
            .map(|f| (f.pages.iter().map(|p| p.sheet).collect(), f.key.content))
            .collect();
    assert_eq!(contents.len(), 6);
    assert_eq!(contents[2], (vec![1], FileContent::Background));
    assert_eq!(contents[3], (vec![1], FileContent::Variable));
}
