// SPDX-License-Identifier: GPL-3.0-or-later

//! What the commands that need the shell send to the session (`docs/specs/ui/commands.md`
//! 15 no. 5), through a [`MockSession`] shell.

use egui::accesskit::{Role, Toggled};
use egui::output::OutputCommand;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use spork_geom::{Length, Side};
use spork_i18n::Lang;
use spork_model::analysis::{PageMeta, SourceMeta};
use spork_model::job::{PageKind, PartKind};
use spork_model::layout::{SheetSizeSpec, SlotKey};
use spork_model::{Asset, AssetId, AssetKind, AssetRef, EntityPath, Job, PageId, PartId, SourceId};
use spork_session::{
    AssetInfo, Command, DataExport, DocId, Exchange, LibraryLayer, PageLocations, PagePlace, Proof,
    Recording, Request, Response, SelectMode, SelectionItem, Settings, Slice, SliceData, TaskSpec,
    ViewChange, ViewState,
};

use super::settings_tests::{Probe, rig_in_workspace_without, rig_on, rig_on_docs};
use super::tests::{doc, recording, recording_with_layout, toggled};
use super::*;
use crate::commands::condition::{Condition, Kind as Selected};
use crate::commands::dispatch;
use crate::commands::registry;
use crate::shell::files::Kind;

const PART: u128 = 3;
const PAGE_0: u128 = 1000;
const PAGE_1: u128 = 1001;

fn page(n: u128) -> PageId {
    PageId(uuid::Uuid::from_u128(n))
}

fn part() -> PartId {
    PartId(uuid::Uuid::from_u128(PART))
}

fn booklet() -> (Harness<'static, Shell>, Probe) {
    let rec = recording_with_layout("booklet-saddle-16");
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    h.run_steps(8);
    probe.clear();
    (h, probe)
}

fn job_of(rec: &Recording) -> (u64, Job) {
    rec.exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                revision,
                data: SliceData::Job { job },
            }) => Some((*revision, (**job).clone())),
            _ => None,
        })
        .expect("a job slice")
}

fn run(h: &mut Harness<'static, Shell>, id: &str, args: Option<Value>) {
    let ctx = h.ctx.clone();
    let call = match args {
        Some(args) => Invocation::with(id, args),
        None => Invocation::new(id),
    };
    h.state_mut().run(&ctx, &call);
    h.run_steps(10);
}

fn select(h: &mut Harness<'static, Shell>, probe: &Probe, items: Vec<SelectionItem>) {
    let mut view = h
        .state()
        .connection
        .state()
        .view(DocId(1))
        .cloned()
        .unwrap_or_else(ViewState::default);
    view.selection = items;
    probe.view_changed(DocId(1), view);
    h.run_steps(12);
    probe.clear();
}

fn select_pages(h: &mut Harness<'static, Shell>, probe: &Probe, pages: &[u128]) {
    let items = pages
        .iter()
        .map(|&n| SelectionItem::Page { id: page(n) })
        .collect();
    select(h, probe, items);
}

fn commands(probe: &Probe) -> Vec<Command> {
    probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::Dispatch { command, .. } => Some(command),
            _ => None,
        })
        .collect()
}

fn begun(probe: &Probe) -> Vec<String> {
    probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::BeginTx { label, .. } => label.map(|l| l.key),
            _ => None,
        })
        .collect()
}

fn started(probe: &Probe) -> Vec<TaskSpec> {
    probe
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::StartTask { task } => Some(*task),
            _ => None,
        })
        .collect()
}

#[test]
fn files_are_added_to_the_part_of_the_selected_page() {
    let (mut h, probe) = booklet();
    select_pages(&mut h, &probe, &[PAGE_0]);
    for (command, at, behind) in [
        ("pages.add", Some(1), Some(page(PAGE_0))),
        ("file.add_sources", None, None),
    ] {
        probe.clear();
        h.state().files.script.answer(Some("/in/a.pdf"));
        run(&mut h, command, None);
        let tasks = started(&probe);
        let [
            TaskSpec::AddSources {
                files,
                part: to,
                at: place,
                after,
                ..
            },
        ] = tasks.as_slice()
        else {
            panic!("{command}: {tasks:?}");
        };
        assert_eq!(files, &["/in/a.pdf"], "{command}");
        assert_eq!((*to, *place), (Some(part()), at), "{command}");
        assert_eq!(*after, behind, "{command}");
    }
}

#[test]
fn the_links_are_checked_and_a_source_is_replaced() {
    let (mut h, probe) = booklet();
    run(&mut h, "file.check_links", None);
    assert!(
        probe
            .requests()
            .contains(&Request::CheckSources { doc: DocId(1) })
    );
    let source = SourceId(uuid::Uuid::from_u128(1));
    select(&mut h, &probe, vec![SelectionItem::Source { id: source }]);
    h.state().files.script.answer(Some("/in/new.pdf"));
    run(&mut h, "file.replace_source", None);
    let tasks = started(&probe);
    assert!(
        matches!(
            tasks.as_slice(),
            [TaskSpec::ReplaceSource { source: s, file, .. }]
                if *s == source && file == "/in/new.pdf"
        ),
        "{tasks:?}"
    );
}

#[test]
fn a_blank_page_goes_behind_the_selected_one() {
    let (mut h, probe) = booklet();
    select_pages(&mut h, &probe, &[PAGE_1]);
    run(&mut h, "pages.insert_blank", None);
    assert_eq!(begun(&probe), ["history-add-pages"]);
    let sent = commands(&probe);
    let [
        Command::AddPages {
            pages,
            part: to,
            at,
        },
        Command::MovePages {
            pages: moved,
            to: place,
        },
    ] = sent.as_slice()
    else {
        panic!("{sent:?}");
    };
    assert_eq!(pages[0].kind, PageKind::Blank);
    assert_eq!((*to, *at), (Some(part()), Some(2)));
    assert_eq!((moved.as_slice(), *place), (&[pages[0].id][..], 2));
}

#[test]
fn copies_of_pages_stand_behind_their_originals() {
    let (mut h, probe) = booklet();
    select_pages(&mut h, &probe, &[PAGE_0, PAGE_1]);
    run(&mut h, "pages.duplicate", None);
    assert_eq!(begun(&probe), ["history-duplicate-pages"]);
    let sent = commands(&probe);
    let [
        Command::AddPages { at: first, .. },
        Command::MovePages { to: one, .. },
        Command::AddPages { at: second, .. },
        Command::MovePages { to: two, .. },
    ] = sent.as_slice()
    else {
        panic!("{sent:?}");
    };
    // The first copy at 1, so the second original is at 2 and its copy at 3.
    assert_eq!((*first, *one), (Some(1), 1));
    assert_eq!((*second, *two), (Some(3), 3));
}

#[test]
fn the_selected_pages_are_reversed_in_their_part_and_removed() {
    let (mut h, probe) = booklet();
    select_pages(&mut h, &probe, &[PAGE_0, PAGE_1]);
    run(&mut h, "pages.reverse", None);
    assert_eq!(begun(&probe), ["history-reverse-pages"]);
    let sent = commands(&probe);
    let [Command::SetPartPages { pages, .. }] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    assert_eq!(pages[..3], [page(PAGE_1), page(PAGE_0), page(PAGE_0 + 2)]);
    probe.clear();
    run(&mut h, "pages.delete", None);
    assert_eq!(
        commands(&probe),
        [Command::RemovePages {
            ids: vec![page(PAGE_0), page(PAGE_1)]
        }]
    );
}

#[test]
fn pages_move_to_another_part_and_a_cover_is_added() {
    let (mut h, probe) = booklet();
    let (revision, mut job) = job_of(&recording("booklet-saddle-16"));
    let cover = PartId(uuid::Uuid::from_u128(4));
    let mut second = job.products.iter().next().expect("a product").parts[0].clone();
    second.id = cover;
    second.pages = Default::default();
    let mut product = job.products.iter().next().expect("a product").clone();
    product.parts.push_back(second);
    job.products = std::iter::once(product).collect();
    probe.answer_job_with(revision, job);
    select_pages(&mut h, &probe, &[PAGE_0]);
    run(&mut h, "pages.assign_part", Some(json!({ "part": cover })));
    assert_eq!(begun(&probe), ["history-assign-part"]);
    let sent = commands(&probe);
    let [
        Command::SetPartPages { part: from, pages },
        Command::SetPartPages {
            part: to,
            pages: moved,
        },
    ] = sent.as_slice()
    else {
        panic!("{sent:?}");
    };
    assert_eq!((*from, pages.len()), (part(), 15));
    assert_eq!((*to, moved.as_slice()), (cover, &[page(PAGE_0)][..]));

    probe.clear();
    run(&mut h, "job.add_part.cover", None);
    let sent = commands(&probe);
    let [Command::AddPart { part: added, .. }] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    assert_eq!(added.kind, PartKind::Cover);
}

#[test]
fn the_sheet_commands_write_the_setup_of_the_active_layout() {
    let (mut h, probe) = booklet();
    let pointer = |probe: &Probe| -> Vec<(String, Value)> {
        commands(probe)
            .into_iter()
            .filter_map(|c| match c {
                Command::SetProperty { path, value } => Some((path.pointer, value)),
                _ => None,
            })
            .collect()
    };
    run(&mut h, "sheet.orientation", None);
    assert_eq!(
        pointer(&probe),
        [("/sheet/orientation".to_owned(), json!("portrait"))]
    );
    probe.clear();
    run(&mut h, "sheet.format.from_layout", None);
    let sent = pointer(&probe);
    assert_eq!(sent[0].0, "/sheet/sheet_size");
    assert_eq!(sent[0].1["kind"], "from_layout");
    probe.clear();
    probe.hold_assets(true);
    run(
        &mut h,
        "sheet.format",
        Some(json!({ "format": "sheet.70x100" })),
    );
    probe.answer_assets();
    h.run_steps(10);
    let sent = pointer(&probe);
    assert_eq!(sent[0].0, "/sheet/sheet_size", "{:?}", probe.requests());
    assert_eq!(sent[0].1["kind"], "fixed");
    probe.clear();
    run(&mut h, "sheet.work_style.work_and_turn", None);
    assert_eq!(
        pointer(&probe),
        [("/sheet/work_style".to_owned(), json!("work_and_turn"))]
    );
    probe.clear();
    run(&mut h, "sheet.reset_overrides", None);
    assert!(
        matches!(
            commands(&probe).as_slice(),
            [Command::ClearSlotOverrides { slots: None, .. }]
        ),
        "{:?}",
        probe.requests()
    );
}

#[test]
fn proofs_and_data_exports_go_to_the_chosen_file() {
    let (mut h, probe) = booklet();
    for (command, proof) in [
        ("file.export_proof.reader", Proof::Reader),
        ("file.export_proof.scheme", Proof::Scheme),
        ("file.export_proof.dummy", Proof::Dummy),
    ] {
        probe.clear();
        h.state().files.script.answer(Some("/out/proof"));
        run(&mut h, command, None);
        assert_eq!(
            started(&probe),
            [TaskSpec::ExportProof {
                doc: DocId(1),
                proof,
                file: "/out/proof.pdf".to_owned()
            }],
            "{command}"
        );
    }
    for (command, format, extension) in [
        ("file.export_data.report", DataExport::Report, "pdf"),
        ("file.export_data.jdf", DataExport::Jdf, "jdf"),
        ("file.export_data.xjdf", DataExport::Xjdf, "xjdf"),
        ("file.export_data.ppf", DataExport::Ppf, "ppf"),
        ("file.export_data.cut_dxf", DataExport::CutDxf, "dxf"),
        ("file.export_data.cut_svg", DataExport::CutSvg, "svg"),
        ("file.export_data.cut_csv", DataExport::CutCsv, "csv"),
        ("file.export_data.xjdf_zip", DataExport::XjdfZip, "zip"),
        ("file.export_data.cut_plan", DataExport::CutPlan, "pdf"),
        (
            "file.export_data.report_html",
            DataExport::ReportHtml,
            "html",
        ),
    ] {
        probe.clear();
        h.state().files.script.answer(Some("/out/data"));
        run(&mut h, command, None);
        // CIP3 and SVG cut data may give several files: they go into a folder.
        let several = matches!(format, DataExport::Ppf | DataExport::CutSvg);
        let asked = h.state().files.script.asked();
        let kind = asked.last().expect("a dialog").kind;
        let (expected, target) = if several {
            (Kind::Folder, "/out/data".to_owned())
        } else {
            (Kind::SaveData(extension), format!("/out/data.{extension}"))
        };
        assert_eq!(kind, expected, "{command}");
        assert_eq!(
            started(&probe),
            [TaskSpec::ExportData {
                doc: DocId(1),
                formats: vec![format],
                dir: target
            }],
            "{command}"
        );
    }
}

/// The text the last frames copied to the clipboard.
fn copied(h: &mut Harness<'static, Shell>) -> Option<String> {
    for _ in 0..4 {
        h.step();
        let found = h
            .output()
            .platform_output
            .commands
            .iter()
            .find_map(|c| match c {
                OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            });
        if found.is_some() {
            return found;
        }
    }
    None
}

#[test]
fn the_command_line_is_copied_and_the_schema_written() {
    let (mut h, _) = booklet();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run(&ctx, &Invocation::new("automation.copy_cli"));
    // With the user and the host the export of the app writes into the marks (plan 8.2).
    let mut line = r#"spork impose "/jobs/booklet.spork" -o "/jobs""#.to_owned();
    for (flag, value) in [
        ("user", crate::platform::user_name()),
        ("host", crate::platform::host_name()),
    ] {
        if !value.is_empty() {
            line.push_str(&format!(
                " --{flag} {}",
                crate::automation::cli::quote(&value, cfg!(windows))
            ));
        }
    }
    assert_eq!(copied(&mut h), Some(line));
    let dir = tempfile::tempdir().expect("a folder");
    let file = dir.path().join("job.json");
    h.state().files.script.answer(file.to_str());
    run(&mut h, "automation.export_job_schema", None);
    let written = std::fs::read_to_string(&file).expect("the schema");
    assert_eq!(
        written.trim_end(),
        spork_model::schema::SchemaKind::Job.text().trim_end()
    );
}

#[test]
fn the_panels_run_the_buttons_their_commands_stand_for() {
    let (mut h, _) = booklet();
    run(&mut h, "panel.output.choose_dir", None);
    let asked = h.state().files.script.asked();
    assert_eq!(asked.last().map(|a| a.kind), Some(Kind::Folder));

    run(&mut h, "panel.output.save_profile", None);
    assert!(
        h.query_all_by_label("Save as preset").next().is_some(),
        "the form of the new preset"
    );

    // The job has no file yet, so there is no folder to open.
    let (mut unsaved, _) = rig_on_docs(
        recording("export"),
        Lang::En,
        Settings::default(),
        &[doc(1, None, false, false)],
    );
    unsaved.run_steps(8);
    run(&mut unsaved, "panel.output.reveal", None);
    let told = unsaved.state().toasts().items();
    assert!(
        told.iter().any(|t| t.text.contains("No output folder")),
        "{told:?}"
    );

    // The job of the gang panel has a gang layout.
    let rec = recording_with_layout("gang-mixed");
    let (mut h, _) = rig_on(rec, Lang::En, Settings::default());
    h.run_steps(8);
    run(&mut h, "panel.gang.add_product", None);
    assert!(h.query_all_by_label("Create").next().is_some());
    // The button is always there; what the command opens is the list under it, with the one
    // product of the job that has no item yet.
    let free = |h: &Harness<'static, Shell>| {
        h.query_all_by_role_and_label(Role::Button, "Produkt")
            .count()
    };
    let before = free(&h);
    run(&mut h, "panel.gang.add_item", None);
    assert_eq!(free(&h), before + 1);

    let rec = recording_with_layout("cards-step-repeat");
    let (mut h, probe2) = rig_on(rec, Lang::En, Settings::default());
    h.run_steps(8);
    probe2.clear();
    run(&mut h, "panel.cut_plan.show_in_canvas", None);
    h.run_steps(16);
    assert!(
        probe2.requests().iter().any(|r| matches!(
            r,
            Request::UpdateView {
                change: ViewChange::Show { .. },
                ..
            }
        )),
        "{:?}",
        probe2.requests()
    );
}

#[test]
fn the_menu_lists_the_sheet_formats_and_parts() {
    let mut rec = recording_with_layout("booklet-saddle-16");
    let sheet = AssetInfo {
        reference: AssetRef::new(
            AssetKind::SheetFormat,
            AssetId::new("sheet.70x100").expect("an id"),
        ),
        layer: LibraryLayer::Builtin,
        name: "70 × 100".to_owned(),
        hidden: false,
        writable: false,
    };
    rec.exchanges.push(Exchange {
        request: Request::ListAssets {
            kind: AssetKind::SheetFormat,
            query: None,
            layer: None,
        },
        result: Ok(Response::Assets { items: vec![sheet] }),
        events: Vec::new(),
    });
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    h.run_steps(8);
    select_pages(&mut h, &probe, &[PAGE_0]);
    h.run_steps(4);
    let shell = h.state();
    let texts = Texts::new(Lang::En);
    let source = ListSource {
        state: Some(shell.connection.state()),
        doc: Some(DocId(1)),
        ..ListSource::new(&shell.connection.state().settings, &texts)
    };
    let parts = source.items("pages.assign_part");
    assert_eq!(parts.len(), 1, "{parts:?}");
    assert_eq!(parts[0].args, json!({ "part": part() }));
    let formats = source.items("sheet.format");
    assert_eq!(formats.len(), 1, "{formats:?}");
    assert_eq!(formats[0].args, json!({ "format": "sheet.70x100" }));
}

#[test]
fn a_command_that_asks_for_an_inspector_tab_keeps_it_with_a_slot_selected() {
    for (command, tab) in [("sheet.press_paper", "Sheet"), ("sheet.plate", "Sheet")] {
        let rec = recording_with_layout("booklet-saddle-16");
        // No inspector yet, so it has not seen the selection when the command opens it.
        let (mut h, probe) = rig_in_workspace_without(rec, "imposition", &[PanelId::Inspector]);
        h.run_steps(8);
        select(&mut h, &probe, vec![slot(0)]);
        run(&mut h, command, None);
        assert_eq!(
            toggled(&h, Role::Tab, tab),
            Some(Toggled::True),
            "{command}"
        );
    }
}

fn slot(index: u32) -> SelectionItem {
    let (_, job) = job_of(&recording("booklet-saddle-16"));
    SelectionItem::Slot {
        layout: job.layouts.iter().next().expect("a layout").id,
        sheet: 0,
        slot: SlotKey {
            side: Side::Front,
            index,
        },
    }
}

/// The page the front of the first sheet shows in the slot `index`.
fn page_in_slot(rec: &Recording, index: u32) -> PageId {
    rec.exchanges
        .iter()
        .find_map(|e| match &e.result {
            Ok(Response::Slice {
                data: SliceData::Sheet { sheet, .. },
                ..
            }) if sheet.id.index == 0 => sheet
                .front
                .placements
                .iter()
                .find(|p| p.slot.index == index)
                .and_then(|p| p.logical_page),
            _ => None,
        })
        .expect("a page in the slot")
}

#[test]
fn selected_slots_stand_for_their_pages() {
    let rec = recording("booklet-saddle-16");
    let pages = [page_in_slot(&rec, 0), page_in_slot(&rec, 1)];
    let (mut h, probe) = booklet();
    select(&mut h, &probe, vec![slot(0), slot(1)]);
    run(&mut h, "pages.reverse", None);
    let sent = commands(&probe);
    let [Command::SetPartPages { pages: after, .. }] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    // Only the two pages change their places.
    let (_, job) = job_of(&rec);
    let before: Vec<PageId> = job.products.iter().next().expect("a product").parts[0]
        .pages
        .iter()
        .copied()
        .collect();
    let changed: Vec<PageId> = before
        .iter()
        .zip(after)
        .filter(|(a, b)| a != b)
        .map(|(a, _)| *a)
        .collect();
    assert_eq!(changed.len(), 2, "{after:?}");
    assert!(changed.iter().all(|p| pages.contains(p)), "{changed:?}");

    // A slot without a known page reverses nothing, not the whole part.
    probe.clear();
    select(&mut h, &probe, vec![slot(99)]);
    run(&mut h, "pages.reverse", None);
    assert!(commands(&probe).is_empty(), "{:?}", probe.requests());
}

#[test]
fn new_pages_go_behind_the_page_that_stands_last_in_the_part() {
    let (mut h, probe) = booklet();
    let (revision, mut job) = job_of(&recording("booklet-saddle-16"));
    let mut product = job.products.iter().next().expect("a product").clone();
    product.parts[0].pages = product.parts[0].pages.iter().rev().copied().collect();
    job.products = std::iter::once(product).collect();
    probe.answer_job_with(revision, job);
    // In the reversed part page 0 stands behind page 1.
    select_pages(&mut h, &probe, &[PAGE_0, PAGE_1]);
    run(&mut h, "pages.insert_blank", None);
    let sent = commands(&probe);
    let [Command::AddPages { at, .. }, Command::MovePages { to, .. }] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    // Behind page 0, which is last in the part and first in the pool.
    assert_eq!((*at, *to), (Some(16), 1));
}

#[test]
fn pages_turn_by_quarters_and_make_a_new_part() {
    let (mut h, probe) = booklet();
    select_pages(&mut h, &probe, &[PAGE_0]);
    for (command, degrees) in [
        ("pages.rotate.cw", 90),
        ("pages.rotate.r180", 180),
        ("pages.rotate.ccw", 270),
    ] {
        probe.clear();
        run(&mut h, command, None);
        let sent = commands(&probe);
        let [Command::SetProperty { path, value }] = sent.as_slice() else {
            panic!("{command}: {sent:?}");
        };
        assert_eq!(path.pointer, "/adjust/rotate");
        assert_eq!(*value, json!(degrees), "{command}");
    }
    probe.clear();
    run(&mut h, "pages.assign_part.new", None);
    assert_eq!(begun(&probe), ["history-assign-part"]);
    let sent = commands(&probe);
    let [
        Command::SetPartPages { pages: left, .. },
        Command::AddPart { part: added, .. },
    ] = sent.as_slice()
    else {
        panic!("{sent:?}");
    };
    assert_eq!(left.len(), 15);
    assert_eq!(added.kind, PartKind::Custom);
    assert_eq!(
        added.pages.iter().copied().collect::<Vec<_>>(),
        [page(PAGE_0)]
    );
}

#[test]
fn page_commands_on_selected_slots_work_on_their_pages() {
    let rec = recording("booklet-saddle-16");
    let pages = [page_in_slot(&rec, 0), page_in_slot(&rec, 1)];
    let (mut h, probe) = booklet();
    select(&mut h, &probe, vec![slot(0), slot(1)]);
    for (command, pointer) in [
        ("pages.rotate.cw", "/adjust/rotate"),
        ("pages.scale.fit", "/adjust/scale"),
        ("pages.bleed.mirror", "/adjust/bleed_source"),
    ] {
        probe.clear();
        run(&mut h, command, None);
        let mut named: Vec<PageId> = commands(&probe)
            .into_iter()
            .map(|c| match c {
                Command::SetProperty { path, .. } if path.pointer == pointer => match path.target {
                    EntityPath::Page { id } => id,
                    other => panic!("{command}: {other:?}"),
                },
                other => panic!("{command}: {other:?}"),
            })
            .collect();
        named.sort_by_key(|id| id.0);
        let mut expected = pages.to_vec();
        expected.sort_by_key(|id| id.0);
        assert_eq!(named, expected, "{command}");
    }
    // A slot without a known page: refused as before.
    select(&mut h, &probe, vec![slot(99)]);
    run(&mut h, "pages.rotate.cw", None);
    assert!(commands(&probe).is_empty(), "{:?}", probe.requests());
}

#[test]
fn menu_and_palette_judge_page_commands_by_the_pages_of_the_slots() {
    let rotate = registry::get("pages.rotate.cw").expect("a command");
    let (mut h, probe) = booklet();
    for (index, enabled) in [(0, true), (99, false)] {
        select(&mut h, &probe, vec![slot(index)]);
        let ctx = h.ctx.clone();
        let shell = h.state();
        let facts = shell.facts(&ctx);
        // The menu bar and the palette ask this.
        let status = dispatch::status_in(rotate, shell.connection.state(), shell.active, &facts);
        assert_eq!(status.is_ok(), enabled, "slot {index}: {status:?}");
    }
}

#[test]
fn a_collapsed_profile_section_opens_for_the_commands_of_its_header() {
    let (mut h, _) = booklet();
    run(&mut h, "window.panel", Some(json!({ "panel": "output" })));
    h.run_steps(16);
    let section = "Profile";
    h.get_by_role_and_label(Role::DisclosureTriangle, section)
        .click_accesskit();
    h.run_steps(30);
    let preset = |h: &Harness<'static, Shell>| h.query_all_by_label("Preset").next().is_some();
    assert!(!preset(&h), "the section is collapsed");
    let form = "Save as preset";
    assert!(h.query_all_by_label(form).next().is_none());
    run(&mut h, "panel.output.save_profile", None);
    h.run_steps(30);
    assert!(h.query_all_by_label(form).next().is_some());
}

/// `commands.md` 6: every command that asks for selected pages takes those of selected slots.
#[test]
fn every_page_command_takes_the_pages_of_selected_slots() {
    let asks = |c: &Condition| {
        matches!(
            c,
            Condition::Sel(Selected::Page) | Condition::Sel1(Selected::Page)
        )
    };
    let commands: Vec<_> = registry::all()
        .iter()
        .filter(|spec| dispatch::implemented(spec.target()) && spec.when.iter().any(asks))
        .collect();
    for id in [
        "pages.duplicate",
        "pages.delete",
        "pages.assign_part",
        "pages.assign_part.new",
        "pages.edit_boxes",
        "pages.rotate.cw",
        "pages.scale.fit",
        "pages.bleed.mirror",
    ] {
        assert!(commands.iter().any(|spec| spec.id == id), "{id}");
    }
    let (mut h, probe) = booklet();
    for (index, enabled) in [(0, true), (99, false)] {
        select(&mut h, &probe, vec![slot(index)]);
        let ctx = h.ctx.clone();
        let shell = h.state();
        let facts = shell.facts(&ctx);
        for spec in &commands {
            let status = dispatch::status_in(spec, shell.connection.state(), shell.active, &facts);
            assert_eq!(
                status.is_ok(),
                enabled,
                "{} slot {index}: {status:?}",
                spec.id
            );
        }
    }
}

#[test]
fn page_commands_from_slots_name_the_pages_of_the_slots() {
    let rec = recording("booklet-saddle-16");
    // Slot 1 shows page 1; slot 0 the last page, which assigning would leave in place.
    let target = page_in_slot(&rec, 1);
    let (mut h, probe) = booklet();
    select(&mut h, &probe, vec![slot(1)]);
    run(&mut h, "pages.delete", None);
    assert_eq!(
        commands(&probe),
        [Command::RemovePages { ids: vec![target] }]
    );
    probe.clear();
    run(&mut h, "pages.assign_part", Some(json!({ "part": part() })));
    let sent = commands(&probe);
    let [Command::SetPartPages { pages, .. }] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    assert_eq!(pages.last(), Some(&target), "{pages:?}");
    probe.clear();
    run(&mut h, "pages.duplicate", None);
    let (_, job) = job_of(&rec);
    let original = job.pages.iter().find(|p| p.id == target).expect("the page");
    let copied = commands(&probe)
        .into_iter()
        .any(|c| matches!(&c, Command::AddPages { pages, .. } if pages[0].kind == original.kind));
    assert!(copied, "{:?}", probe.requests());
    probe.clear();
    run(&mut h, "pages.edit_boxes", None);
    assert!(
        probe.requests().contains(&Request::UpdateView {
            doc: DocId(1),
            change: ViewChange::Select {
                items: vec![SelectionItem::Page { id: target }],
                mode: SelectMode::Replace,
            },
        }),
        "{:?}",
        probe.requests()
    );
}

/// The job of the recording `export` names a changed profile of the user's library.
fn changed_user_profile() -> Recording {
    let mut rec = recording("export");
    let id = AssetId::new("user.output.house").expect("an id");
    let (_, job) = job_of(&rec);
    let profile = crate::panels::output::model::profile_of(&job, id.clone(), "House");
    let reference = AssetRef::new(AssetKind::OutputProfile, id.clone());
    for exchange in &mut rec.exchanges {
        if let Ok(Response::Slice {
            data: SliceData::Job { job },
            ..
        }) = &mut exchange.result
        {
            job.output.profile = Some(id.clone());
            job.output.standard = spork_model::output::PdfStandard::Pdf17;
        }
    }
    let list = Request::ListAssets {
        kind: AssetKind::OutputProfile,
        query: None,
        layer: None,
    };
    let get = Request::GetAsset {
        reference: reference.clone(),
    };
    rec.exchanges
        .retain(|e| e.request != list && e.request != get);
    let info = AssetInfo {
        reference,
        layer: LibraryLayer::User,
        name: "House".to_owned(),
        hidden: false,
        writable: true,
    };
    rec.exchanges.push(Exchange {
        request: list,
        result: Ok(Response::Assets { items: vec![info] }),
        events: Vec::new(),
    });
    rec.exchanges.push(Exchange {
        request: get,
        result: Ok(Response::Asset {
            asset: Box::new(Asset::OutputProfile(profile)),
            layer: LibraryLayer::User,
        }),
        events: Vec::new(),
    });
    rec
}

#[test]
fn a_read_only_job_does_not_write_the_profile_of_the_library() {
    for read_only in [false, true] {
        let docs = [doc(1, None, false, read_only)];
        let (mut h, probe) =
            rig_on_docs(changed_user_profile(), Lang::En, Settings::default(), &docs);
        h.state_mut().active = Some(DocId(1));
        h.run_steps(8);
        run(&mut h, "window.panel", Some(json!({ "panel": "output" })));
        h.run_steps(16);
        probe.clear();

        let ctx = h.ctx.clone();
        let update = registry::get("panel.output.update_profile").expect("a command");
        let facts = h.state().facts(&ctx);
        assert_eq!(dispatch::status(update, &facts).is_ok(), !read_only);
        // The panel refuses too, should a request reach it another way.
        crate::panels::output::request(
            &ctx,
            DocId(1),
            crate::panels::output::OutputOp::UpdateProfile,
        );
        h.run_steps(16);
        let written = probe
            .requests()
            .iter()
            .any(|r| matches!(r, Request::SaveAsset { .. }));
        assert_eq!(
            written,
            !read_only,
            "read only {read_only}: {:?}",
            probe.requests()
        );
    }
}

/// The booklet with a second product, which holds the pages from the ninth on.
fn two_products() -> (u64, Job, spork_model::ProductId) {
    let (revision, mut job) = job_of(&recording("booklet-saddle-16"));
    let mut first = job.products.iter().next().expect("a product").clone();
    let mut second = first.clone();
    second.id = spork_model::ProductId(uuid::Uuid::from_u128(20));
    second.parts[0].id = PartId(uuid::Uuid::from_u128(21));
    let all = first.parts[0].pages.clone();
    second.parts[0].pages = all.iter().skip(8).copied().collect();
    first.parts[0].pages = all.iter().take(8).copied().collect();
    let id = second.id;
    job.products = [first, second].into_iter().collect();
    (revision, job, id)
}

/// `commands.md` 5: the part goes to the product of the selection, found as the inspector does.
#[test]
fn a_part_goes_to_the_product_of_the_selected_page_or_slot() {
    let (revision, job, second) = two_products();
    let part = job.products.iter().nth(1).expect("two").parts[0].id;
    let rec = recording("booklet-saddle-16");
    // Slot 0 shows the last page, which the second product holds.
    let in_slot = page_in_slot(&rec, 0);
    assert!(
        job.products.iter().nth(1).expect("two").parts[0]
            .pages
            .iter()
            .any(|p| *p == in_slot)
    );
    for (what, item) in [
        (
            "page",
            SelectionItem::Page {
                id: page(PAGE_0 + 8),
            },
        ),
        ("slot", slot(0)),
        ("part", SelectionItem::Part { id: part }),
        ("product", SelectionItem::Product { id: second }),
    ] {
        let (mut h, probe) = booklet();
        probe.answer_job_with(revision, job.clone());
        select(&mut h, &probe, vec![item]);
        run(&mut h, "job.add_part.cover", None);
        let sent = commands(&probe);
        let [Command::AddPart { product, .. }] = sent.as_slice() else {
            panic!("{what}: {sent:?}");
        };
        assert_eq!(*product, second, "{what}");
    }
}

/// The "active part" of `pages.reverse` is the selected one.
#[test]
fn the_selected_part_is_the_one_reversed() {
    let (revision, job, _) = two_products();
    let part = job.products.iter().nth(1).expect("two").parts[0].id;
    let (mut h, probe) = booklet();
    probe.answer_job_with(revision, job);
    select(&mut h, &probe, vec![SelectionItem::Part { id: part }]);
    run(&mut h, "pages.reverse", None);
    let sent = commands(&probe);
    let [Command::SetPartPages { part: reversed, .. }] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    assert_eq!(*reversed, part);
}

#[test]
fn slots_of_another_layout_do_not_clear_all_overrides_of_the_shown_one() {
    let (mut h, probe) = booklet();
    let other = spork_model::LayoutId(uuid::Uuid::from_u128(99));
    let key = SlotKey {
        side: Side::Front,
        index: 0,
    };
    let item = SelectionItem::Slot {
        layout: other,
        sheet: 0,
        slot: key,
    };
    select(&mut h, &probe, vec![item]);
    run(&mut h, "sheet.reset_overrides", None);
    assert_eq!(
        commands(&probe),
        [Command::ClearSlotOverrides {
            layout: other,
            slots: Some(vec![key])
        }]
    );
}

/// A page of no part: the blank page and the copy land right behind it in the pool.
#[test]
fn behind_a_page_of_no_part_means_behind_it_in_the_pool() {
    let (revision, mut job) = job_of(&recording("booklet-saddle-16"));
    let mut product = job.products.iter().next().expect("a product").clone();
    product.parts[0].pages = product.parts[0]
        .pages
        .iter()
        .copied()
        .filter(|p| *p != page(PAGE_1))
        .collect();
    job.products = std::iter::once(product).collect();
    for command in ["pages.insert_blank", "pages.duplicate"] {
        let (mut h, probe) = booklet();
        probe.answer_job_with(revision, job.clone());
        select_pages(&mut h, &probe, &[PAGE_1]);
        run(&mut h, command, None);
        let mut after = job.clone();
        for sent in commands(&probe) {
            sent.apply(&mut after).expect("applies");
        }
        let pool: Vec<PageId> = after.pages.iter().map(|p| p.id).collect();
        let at = pool.iter().position(|p| *p == page(PAGE_1)).expect("there");
        assert_eq!(pool.len(), 17, "{command}");
        assert!(
            job.pages.iter().all(|p| p.id != pool[at + 1]),
            "{command}: the new page is not behind the selected one"
        );
        assert_eq!(after.products, job.products, "{command}: in no part");
    }
}

/// Commands that change the job are not to be had for a read-only one.
#[test]
fn the_wired_commands_that_change_the_job_need_a_writable_one() {
    let changing = dispatch_ids([
        "file.add_sources",
        "file.replace_source",
        "pages.add",
        "pages.insert_blank",
        "pages.duplicate",
        "pages.delete",
        "pages.reverse",
        "pages.assign_part",
        "pages.assign_part.new",
        "pages.rotate.cw",
        "pages.rotate.ccw",
        "pages.rotate.r180",
        "sheet.reset_overrides",
        "sheet.format",
        "sheet.orientation",
        "sheet.format.from_layout",
        "sheet.work_style.simplex",
        "job.add_part.cover",
        "job.add_part.body",
        "panel.gang.add_item",
        "panel.gang.add_product",
        "panel.output.apply_profile",
        "panel.output.save_profile",
        "panel.output.update_profile",
    ]);
    for spec in changing {
        assert!(
            spec.edits || spec.when.contains(&Condition::Writable),
            "{} runs on a read-only job",
            spec.id
        );
    }
}

fn dispatch_ids<const N: usize>(ids: [&str; N]) -> Vec<&'static CommandSpec> {
    ids.iter()
        .map(|id| registry::get(id).expect("a command"))
        .collect()
}

/// The first place of each of `pages` on the sheets of the recording, as `locate_pages` gives
/// it, added to the recording as the answer to that request.
fn record_places(rec: &mut Recording, pages: &[u128]) {
    let (revision, _) = job_of(rec);
    let places = pages
        .iter()
        .map(|&n| {
            let found = rec.exchanges.iter().find_map(|e| {
                let (
                    Request::GetSlice {
                        slice: Slice::Sheet { layout, index },
                        ..
                    },
                    Ok(Response::Slice {
                        data: SliceData::Sheet { sheet, .. },
                        ..
                    }),
                ) = (&e.request, &e.result)
                else {
                    return None;
                };
                std::iter::once(&sheet.front)
                    .chain(sheet.back.as_ref())
                    .flat_map(|surface| surface.placements.iter())
                    .find(|p| p.logical_page == Some(page(n)))
                    .map(|p| PagePlace {
                        layout: *layout,
                        sheet: *index,
                        slot: p.slot,
                    })
            });
            PageLocations {
                page: page(n),
                places: found.into_iter().collect(),
            }
        })
        .collect();
    rec.exchanges.push(Exchange {
        request: Request::LocatePages {
            doc: DocId(1),
            pages: pages.iter().map(|&n| page(n)).collect(),
        },
        result: Ok(Response::PageLocations {
            revision,
            pages: places,
        }),
        events: Vec::new(),
    });
}

/// The analysis of the source of the booklet: A5 pages, upright.
fn record_analysis(rec: &mut Recording) {
    let (revision, job) = job_of(rec);
    let source = job.sources.iter().next().expect("a source").id;
    let page = PageMeta {
        boxes: spork_geom::PageBoxes::media_only(spork_geom::Rect::new(0.0, 0.0, 419.53, 595.28)),
        spot_colors: Vec::new(),
        objects: None,
    };
    rec.exchanges.push(Exchange {
        request: Request::GetSlice {
            doc: DocId(1),
            slice: Slice::Analysis { source },
        },
        result: Ok(Response::Slice {
            revision,
            data: SliceData::Analysis {
                source,
                meta: Box::new(SourceMeta {
                    pdf_version: "1.7".into(),
                    pages: vec![page; job.pages.len()],
                    spot_colors: Vec::new(),
                    spot_alternates: Vec::new(),
                    image: None,
                }),
                report: Box::default(),
            },
        }),
        events: Vec::new(),
    });
}

/// Every slot of the recorded sheets with its width and height swapped.
fn lay_slots_across(rec: &mut Recording) {
    for exchange in &mut rec.exchanges {
        let Ok(Response::Slice {
            data: SliceData::Sheet { sheet, .. },
            ..
        }) = &mut exchange.result
        else {
            continue;
        };
        let back = sheet.back.iter_mut();
        for surface in std::iter::once(&mut sheet.front).chain(back) {
            for p in &mut surface.placements {
                let r = p.trim_rect;
                p.trim_rect =
                    spork_geom::Rect::new(r.x0, r.y0, r.x0 + r.height(), r.y0 + r.width());
            }
        }
    }
}

fn rotation(command: &Command) -> (PageId, Value) {
    let Command::SetProperty { path, value } = command else {
        panic!("set_property: {command:?}");
    };
    assert_eq!(path.pointer, "/adjust/rotate");
    let EntityPath::Page { id } = path.target else {
        panic!("a page: {path:?}");
    };
    (id, value.clone())
}

#[test]
fn auto_rotation_turns_the_pages_that_lie_across_their_slots_and_sets_the_others_upright() {
    for across in [true, false] {
        let mut rec = recording_with_layout("booklet-saddle-16");
        if across {
            lay_slots_across(&mut rec);
        }
        record_places(&mut rec, &[PAGE_0, PAGE_1]);
        record_analysis(&mut rec);
        let (revision, mut job) = job_of(&rec);
        // The first page is turned already.
        let mut first = job.pages[0].clone();
        first.adjust.rotate = spork_geom::Quadrant::R90;
        job.pages.set(0, first);
        let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
        h.run_steps(8);
        probe.answer_job_with(revision, job);
        select_pages(&mut h, &probe, &[PAGE_0, PAGE_1]);
        run(&mut h, "pages.rotate.auto", None);
        let turned: Vec<(PageId, Value)> = commands(&probe).iter().map(rotation).collect();
        if across {
            // The first one is as it should be, the second goes right: one command alone.
            assert_eq!(turned, [(page(PAGE_1), json!(90))]);
        } else {
            assert_eq!(turned, [(page(PAGE_0), json!(0))]);
        }
        assert!(begun(&probe).is_empty());
    }
}

#[test]
fn auto_rotation_of_several_pages_is_one_step_and_pages_without_a_slot_stay() {
    let mut rec = recording_with_layout("booklet-saddle-16");
    lay_slots_across(&mut rec);
    record_places(&mut rec, &[PAGE_0, PAGE_1]);
    record_analysis(&mut rec);
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    h.run_steps(8);
    select_pages(&mut h, &probe, &[PAGE_0, PAGE_1]);
    run(&mut h, "pages.rotate.auto", None);
    let turned: Vec<(PageId, Value)> = commands(&probe).iter().map(rotation).collect();
    assert_eq!(
        turned,
        [(page(PAGE_0), json!(90)), (page(PAGE_1), json!(90))]
    );
    let requests = probe.requests();
    let at = |wanted: fn(&Request) -> bool| requests.iter().position(wanted).expect("sent");
    assert!(
        at(|r| matches!(r, Request::BeginTx { .. }))
            < at(|r| matches!(r, Request::Dispatch { .. }))
    );
    assert!(
        at(|r| matches!(r, Request::CommitTx { .. }))
            > at(|r| matches!(r, Request::Dispatch { .. }))
    );

    let mut rec = recording_with_layout("booklet-saddle-16");
    lay_slots_across(&mut rec);
    let (revision, _) = job_of(&rec);
    rec.exchanges.push(Exchange {
        request: Request::LocatePages {
            doc: DocId(1),
            pages: vec![page(PAGE_0)],
        },
        result: Ok(Response::PageLocations {
            revision,
            pages: vec![PageLocations {
                page: page(PAGE_0),
                places: Vec::new(),
            }],
        }),
        events: Vec::new(),
    });
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    h.run_steps(8);
    select_pages(&mut h, &probe, &[PAGE_0]);
    run(&mut h, "pages.rotate.auto", None);
    assert_eq!(commands(&probe), []);
}

fn splits(probe: &Probe) -> Vec<Vec<PageId>> {
    commands(probe)
        .into_iter()
        .filter_map(|c| match c {
            Command::SplitSpreads { pages } => {
                for split in &pages {
                    assert_ne!(split.left, split.right);
                    assert_ne!(split.left, split.page);
                }
                Some(pages.iter().map(|s| s.page).collect())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn splitting_shows_the_halves_and_sends_only_when_confirmed() {
    let (mut h, probe) = booklet();
    let status = |h: &Harness<'static, Shell>| {
        let shell = h.state();
        let facts = shell.facts(&h.ctx);
        let spec = registry::get("pages.split_spreads").expect("registered");
        dispatch::status_in(spec, shell.connection.state(), shell.active, &facts)
    };
    select(&mut h, &probe, Vec::new());
    assert_eq!(status(&h), Err("cmd-why-sel-page"));
    select_pages(&mut h, &probe, &[PAGE_0, PAGE_1]);
    assert_eq!(status(&h), Ok(()));

    run(&mut h, "pages.split_spreads", None);
    h.get_by_label("Split double pages");
    for label in [
        "Page 1, Left half",
        "Page 1, Right half",
        "Page 2, Left half",
        "Page 2, Right half",
    ] {
        h.get_by_label(label);
    }
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run_steps(8);
    assert!(h.query_by_label("Split double pages").is_none());
    assert_eq!(splits(&probe), Vec::<Vec<PageId>>::new());

    run(&mut h, "pages.split_spreads", None);
    h.key_press(egui::Key::Escape);
    h.run_steps(8);
    assert!(h.query_by_label("Split double pages").is_none());
    assert_eq!(splits(&probe), Vec::<Vec<PageId>>::new());

    run(&mut h, "pages.split_spreads", None);
    h.get_by_role_and_label(Role::Button, "Split").click();
    h.run_steps(8);
    assert_eq!(splits(&probe), [vec![page(PAGE_0), page(PAGE_1)]]);
    assert!(h.query_by_label("Split double pages").is_none());
}

/// The free montage with these slots of the front selected.
fn montage(slots: &[u32]) -> (Harness<'static, Shell>, Probe, Vec<spork_geom::Rect>) {
    let rec = recording_with_layout("manual-free");
    let (_, job) = job_of(&rec);
    let layout = job.layouts.iter().next().expect("a layout");
    let spork_model::layout::Generator::Manual { slots: defs } = &layout.generator else {
        panic!("a free montage");
    };
    let rects = defs.iter().map(|d| pt(d.trim_rect)).collect();
    let id = layout.id;
    let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
    h.run_steps(8);
    let items = slots
        .iter()
        .map(|&index| SelectionItem::Slot {
            layout: id,
            sheet: 0,
            slot: SlotKey {
                side: Side::Front,
                index,
            },
        })
        .collect();
    select(&mut h, &probe, items);
    (h, probe, rects)
}

fn pt(r: spork_model::common::LengthRect) -> spork_geom::Rect {
    spork_geom::Rect::new(r.x0.to_pt(), r.y0.to_pt(), r.x1.to_pt(), r.y1.to_pt())
}

/// The boxes the one `set_property` of the slots writes.
fn written(probe: &Probe) -> Vec<spork_geom::Rect> {
    let sent = commands(probe);
    let [Command::SetProperty { path, value }] = sent.as_slice() else {
        panic!("one set_property: {sent:?}");
    };
    assert_eq!(path.pointer, "/generator/slots");
    let defs: Vec<spork_model::layout::SlotDef> =
        serde_json::from_value(value.clone()).expect("slots");
    defs.iter().map(|d| pt(d.trim_rect)).collect()
}

#[test]
fn slots_are_aligned_to_the_selection_or_the_paper_in_one_step_of_their_own() {
    let (mut h, probe, before) = montage(&[0, 1]);
    run(&mut h, "sheet.align.left", None);
    assert_eq!(begun(&probe), ["history-align-slots"]);
    let after = written(&probe);
    let left = before[0].x0.min(before[1].x0);
    for i in [0, 1] {
        assert!((after[i].x0 - left).abs() < 0.01, "{after:?}");
        assert!((after[i].y0 - before[i].y0).abs() < 0.01);
    }
    assert_eq!(after[2..], before[2..], "the others stay");

    // The tool options of the window say what to align to.
    probe.clear();
    h.get_by_label("Relative to");
    h.state_mut()
        .canvas_of(DocId(1))
        .edit(canvas::window::Edit::Align(canvas::window::AlignTo::Sheet));
    run(&mut h, "sheet.align.left", None);
    let after = written(&probe);
    for i in [0, 1] {
        assert!(after[i].x0.abs() < 0.01, "on the paper edge: {after:?}");
    }
}

#[test]
fn too_few_slots_to_align_are_told_and_change_nothing() {
    let (mut h, probe, _) = montage(&[0, 1]);
    run(&mut h, "sheet.align.distribute_h", None);
    assert_eq!(commands(&probe), []);
}

/// The free montage on a sheet sized by the layout: the sheet shows the slots shifted by the
/// margins, and its printable area lies 5 mm inside the paper.
#[test]
fn aligning_to_the_paper_and_the_printable_area_allows_for_the_margins() {
    let (margin, edge) = (Length::mm(20.0), Length::mm(5.0).to_pt());
    for (to, on_paper) in [
        (canvas::window::AlignTo::Sheet, 0.0),
        (canvas::window::AlignTo::Printable, edge),
    ] {
        let mut rec = recording_with_layout("manual-free");
        let m = margin.to_pt();
        for exchange in &mut rec.exchanges {
            match &mut exchange.result {
                Ok(Response::Slice {
                    data: SliceData::Sheet { sheet, .. },
                    ..
                }) => {
                    for p in &mut sheet.front.placements {
                        p.trim_rect = p.trim_rect.translate(m, m);
                    }
                    let paper = sheet.paper_rect;
                    sheet.printable_rect = spork_geom::Rect::new(
                        paper.x0 + edge,
                        paper.y0 + edge,
                        paper.x1 - edge,
                        paper.y1 - edge,
                    );
                }
                Ok(Response::Slice {
                    data: SliceData::Job { job },
                    ..
                }) => {
                    let mut layout = job.layouts.iter().next().expect("a layout").clone();
                    layout.sheet.sheet_size = SheetSizeSpec::FromLayout {
                        margins: spork_geom::Insets {
                            left: margin,
                            right: margin,
                            top: margin,
                            bottom: margin,
                        },
                    };
                    job.layouts.set(0, layout);
                }
                _ => {}
            }
        }
        let (_, job) = job_of(&rec);
        let id = job.layouts.iter().next().expect("a layout").id;
        let (mut h, probe) = rig_on(rec, Lang::En, Settings::default());
        h.run_steps(8);
        let items = [0, 1]
            .map(|index| SelectionItem::Slot {
                layout: id,
                sheet: 0,
                slot: SlotKey {
                    side: Side::Front,
                    index,
                },
            })
            .to_vec();
        select(&mut h, &probe, items);
        h.state_mut()
            .canvas_of(DocId(1))
            .edit(canvas::window::Edit::Align(to));
        run(&mut h, "sheet.align.left", None);
        for r in &written(&probe)[..2] {
            // What the sheet shows: the definition plus the margin.
            assert!((r.x0 + m - on_paper).abs() < 0.01, "{to:?}: {r:?}");
        }
    }
}

/// Every slot of the recorded sheets as a slot of `w` by `h` turned freely by 90°.
fn turn_slots_freely(rec: &mut Recording, w: f64, h: f64) {
    for exchange in &mut rec.exchanges {
        let Ok(Response::Slice {
            data: SliceData::Sheet { sheet, .. },
            ..
        }) = &mut exchange.result
        else {
            continue;
        };
        let back = sheet.back.iter_mut();
        for surface in std::iter::once(&mut sheet.front).chain(back) {
            for p in &mut surface.placements {
                let c = p.trim_rect.center();
                let trim = spork_geom::Rect::new(
                    c.x - w / 2.0,
                    c.y - h / 2.0,
                    c.x + w / 2.0,
                    c.y + h / 2.0,
                );
                let about = spork_geom::Transform::translate(-c.x, -c.y)
                    .then(spork_geom::Transform::rotate_cw(90.0))
                    .then(spork_geom::Transform::translate(c.x, c.y));
                p.trim_rect = about.apply_rect(trim);
                p.clip = spork_model::imposed::Path::rect(trim).transformed(about);
                p.head = spork_geom::Quadrant::R0;
            }
        }
    }
}

#[test]
fn auto_rotation_takes_a_freely_turned_slot_before_its_turn() {
    // An upright A5 page: in a slot of its shape nothing changes, across it goes right.
    for (w, h, expected) in [
        (419.53, 595.28, Vec::new()),
        (595.28, 419.53, vec![(page(PAGE_0), json!(90))]),
    ] {
        let mut rec = recording_with_layout("booklet-saddle-16");
        turn_slots_freely(&mut rec, w, h);
        record_places(&mut rec, &[PAGE_0]);
        record_analysis(&mut rec);
        let (mut shell, probe) = rig_on(rec, Lang::En, Settings::default());
        shell.run_steps(8);
        select_pages(&mut shell, &probe, &[PAGE_0]);
        run(&mut shell, "pages.rotate.auto", None);
        let turned: Vec<(PageId, Value)> = commands(&probe).iter().map(rotation).collect();
        assert_eq!(turned, expected, "{w} by {h}");
    }
}
