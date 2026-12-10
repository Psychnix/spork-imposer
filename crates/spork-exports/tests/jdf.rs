// SPDX-License-Identifier: GPL-3.0-or-later

//! JDF 1.7 export: golden files, counter-checks against the model, determinism and gaps.

mod common;
mod scan;

use scan::{El, nums};
use spork_exports::{ExportInput, jdf};
use spork_geom::{Rect, Transform};
use spork_model::imposed::PathSeg;

fn export(case: &common::Case) -> (Vec<u8>, Vec<String>) {
    let e = jdf::write(&case.input());
    let what = e.issues.iter().map(|i| i.args["what"].clone()).collect();
    (e.bytes, what)
}

fn resource<'a>(root: &'a El, name: &str, keys: &str) -> &'a El {
    root.kid("ResourcePool")
        .expect("ResourcePool")
        .kids_named(name)
        .find(|r| r.attr("PartIDKeys") == Some(keys))
        .unwrap_or_else(|| panic!("no {name} with keys {keys}"))
}

fn all_ids<'a>(el: &'a El, out: &mut Vec<&'a str>) {
    out.extend(el.attr("ID"));
    for k in &el.kids {
        all_ids(k, out);
    }
}

fn child<'a>(el: &'a El, name: &str, key: &str, value: &str) -> Option<&'a El> {
    el.kids_named(name).find(|k| k.attr(key) == Some(value))
}

#[test]
fn golden_files() {
    for case in common::cases() {
        let (bytes, _) = export(&case);
        common::check_golden(&format!("{}.jdf", case.name), &bytes);
    }
}

#[test]
fn writing_twice_gives_the_same_bytes() {
    for case in common::cases() {
        assert_eq!(export(&case).0, export(&case).0, "{}", case.name);
    }
}

#[test]
fn root_and_nodes() {
    for case in common::cases() {
        let root = scan::parse(&export(&case).0);
        assert_eq!(root.name, "JDF");
        assert_eq!(
            root.attr("xmlns"),
            Some("http://www.CIP4.org/JDFSchema_1_1"),
            "{}",
            case.name
        );
        assert_eq!(root.attr("Type"), Some("ProcessGroup"));
        assert_eq!(root.attr("Version"), Some("1.7"));
        assert_eq!(root.attr("MaxVersion"), Some("1.7"));
        assert_eq!(root.attr("JobID"), Some("A-2026-0042"));
        assert_eq!(root.attr("JobPartID"), Some("P0"));
        assert_eq!(root.attr("Status"), Some("Waiting"));
        let created = &root.kid("AuditPool").expect("AuditPool").kids[0];
        assert_eq!(created.attr("AgentName"), Some("Spork Imposer"));
        assert_eq!(created.attr("AgentVersion"), Some("0.0.0-test"));
        assert_eq!(created.attr("TimeStamp"), Some("2026-12-09T16:30:00+01:00"));

        // Every id is unique and every link points at a resource.
        let mut ids = Vec::new();
        all_ids(&root, &mut ids);
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), total, "{}: duplicate ids", case.name);
        let pool: Vec<&str> = root
            .kid("ResourcePool")
            .expect("pool")
            .kids
            .iter()
            .filter_map(|e| e.attr("ID"))
            .collect();
        let nodes: Vec<&El> = root.kids_named("JDF").collect();
        let types: Vec<_> = nodes
            .iter()
            .map(|n| n.attr("Type").expect("Type"))
            .collect();
        assert_eq!(types[0], "Combined");
        assert_eq!(nodes[0].attr("Types"), Some("Stripping Imposition"));
        for node in &nodes {
            for link in &node.kid("ResourceLinkPool").expect("links").kids {
                let target = link.attr("rRef").expect("rRef");
                assert!(pool.contains(&target), "{}: dangling {target}", case.name);
            }
        }
        let has_folding = types.contains(&"Folding");
        assert_eq!(
            has_folding,
            matches!(case.name, "saddle-16" | "perfect-sections"),
            "{}",
            case.name
        );
        assert!(types.contains(&"Cutting"), "{}", case.name);
    }
}

#[test]
fn every_placed_page_appears_once_per_side_with_the_right_ord_and_geometry() {
    for case in common::cases() {
        let root = scan::parse(&export(&case).0);
        let layout = resource(&root, "Layout", "SignatureName SheetName Side");
        for sheet in &case.imposed.sheets {
            let sig = child(
                layout,
                "Layout",
                "SignatureName",
                &scan::signature_name(&case.job.job, &sheet.id),
            )
            .expect("signature");
            let sh = child(sig, "Layout", "SheetName", &scan::sheet_name(&sheet.id))
                .unwrap_or_else(|| panic!("{}: sheet", case.name));
            let paper = nums(sh.attr("SurfaceContentsBox").expect("box"));
            assert_eq!(paper.len(), 4);
            assert!(scan::close(paper[2], sheet.paper_rect.x1, 0.01));
            for (side, surface) in scan::sides(sheet) {
                let node = child(sh, "Layout", "Side", side).expect("side");
                let objects: Vec<&El> = node.kids_named("ContentObject").collect();
                let mut ords: Vec<u32> = objects
                    .iter()
                    .map(|o| o.attr("Ord").expect("Ord").parse().expect("int"))
                    .collect();
                ords.sort_unstable();
                let expected = scan::expected_ords(&case.job.job, surface);
                assert_eq!(ords, expected, "{} {} {side}", case.name, sheet.id.index);
                if matches!(case.name, "saddle-16" | "perfect-sections") {
                    let mut unique = ords.clone();
                    unique.dedup();
                    assert_eq!(unique, ords, "{}: a page is placed twice", case.name);
                }
                // Geometry of each object, in model order.
                let placed: Vec<_> = surface
                    .placements
                    .iter()
                    .filter(|p| p.source.is_some())
                    .collect();
                assert_eq!(placed.len(), objects.len());
                for (p, o) in placed.iter().zip(&objects) {
                    let ctm = nums(o.attr("CTM").expect("CTM"));
                    let want = p.ctm.to_array();
                    assert!(ctm.iter().zip(want).all(|(a, b)| scan::close(*a, b, 0.001)));
                    let trim_ctm = nums(o.attr("TrimCTM").expect("TrimCTM"));
                    let size = nums(o.attr("TrimSize").expect("TrimSize"));
                    scan::check_trim(&ctm, &trim_ctm, &size, p.trim_rect);
                    let clip = nums(o.attr("ClipBox").expect("ClipBox"));
                    let bounds = p.clip.bounds().expect("clip");
                    assert!(scan::close(clip[0], bounds.x0, 0.001));
                    assert!(scan::close(clip[3], bounds.y1, 0.001));
                }
            }
        }
    }
}

#[test]
fn saddle_trim_size_is_the_finished_a5_page_in_page_orientation() {
    let case = common::case("saddle-16");
    let root = scan::parse(&export(&case).0);
    let (w, h) = (148.0 * common::PT_PER_MM, 210.0 * common::PT_PER_MM);
    for o in root.descendants("ContentObject") {
        let size = nums(o.attr("TrimSize").expect("TrimSize"));
        assert!(
            scan::close(size[0], w, 0.01) && scan::close(size[1], h, 0.01),
            "{size:?}"
        );
    }
}

#[test]
fn cut_blocks_cover_every_finished_size_once() {
    for case in common::cases() {
        let root = scan::parse(&export(&case).0);
        let cutting = resource(&root, "CuttingParams", "SignatureName SheetName");
        for plan in &case.imposed.cut_plans {
            for key in &plan.sheets {
                let sheet = case
                    .imposed
                    .sheets
                    .iter()
                    .find(|s| s.id == *key)
                    .expect("sheet");
                let sig = child(
                    cutting,
                    "CuttingParams",
                    "SignatureName",
                    &scan::signature_name(&case.job.job, key),
                )
                .expect("signature");
                let sh = child(sig, "CuttingParams", "SheetName", &scan::sheet_name(key))
                    .expect("sheet partition");
                let found: Vec<[f64; 4]> = sh
                    .kids_named("CutBlock")
                    .map(|b| {
                        assert_eq!(b.attr("BlockType"), Some("CutBlock"));
                        let size = nums(b.attr("BlockSize").expect("size"));
                        let trf = nums(b.attr("BlockTrf").expect("trf"));
                        assert_eq!(&trf[..4], &[1.0, 0.0, 0.0, 1.0]);
                        [trf[4], trf[5], trf[4] + size[0], trf[5] + size[1]]
                    })
                    .collect();
                let names: Vec<&str> = sh
                    .kids_named("CutBlock")
                    .map(|b| b.attr("BlockName").expect("name"))
                    .collect();
                let want: Vec<String> = (1..=names.len()).map(|n| format!("B{n}")).collect();
                assert_eq!(names, want);
                let signature_layout = matches!(case.name, "saddle-16" | "perfect-sections");
                if signature_layout {
                    // One block per signature on the sheet; each block holds that many pages.
                    let sigs = case
                        .imposed
                        .signature_plan
                        .iter()
                        .filter(|s| s.sheet == *key)
                        .count();
                    assert_eq!(found.len(), sigs, "{}", case.name);
                } else {
                    scan::assert_covers_once(&scan::distinct_trims(&sheet.front), &found);
                }
                // The cuts of the plan, in order.
                let cuts: Vec<&El> = sh.kids_named("Cut").collect();
                assert_eq!(cuts.len(), plan.cuts.len(), "{}", case.name);
                for (c, model) in cuts.iter().zip(&plan.cuts) {
                    let start = nums(c.attr("StartPosition").expect("start"));
                    let path = nums(c.attr("WorkingPath").expect("path"));
                    assert!(scan::close(start[0], model.line.from.x, 0.001));
                    assert!(scan::close(start[1] + path[1], model.line.to.y, 0.002));
                }
            }
        }
    }
}

#[test]
fn run_list_surface_matches_the_outputs() {
    for case in common::cases() {
        let root = scan::parse(&export(&case).0);
        let runs = resource(&root, "RunList", "SignatureName SheetName Side");
        let mut seen = 0;
        for output in &case.outputs {
            for (page, (key, side)) in output.sides.iter().enumerate() {
                let name = match side {
                    spork_geom::Side::Front => "Front",
                    spork_geom::Side::Back => "Back",
                };
                let sig = child(
                    runs,
                    "RunList",
                    "SignatureName",
                    &scan::signature_name(&case.job.job, key),
                )
                .expect("signature");
                let sheet =
                    child(sig, "RunList", "SheetName", &scan::sheet_name(key)).expect("sheet");
                let leaf = child(sheet, "RunList", "Side", name).expect("side");
                assert_eq!(leaf.attr("Pages"), Some(page.to_string().as_str()));
                let file = leaf
                    .descendants("FileSpec")
                    .into_iter()
                    .next()
                    .expect("FileSpec");
                assert_eq!(file.attr("URL"), Some(output.url.as_str()));
                seen += 1;
            }
        }
        assert_eq!(runs.descendants("FileSpec").len(), seen, "{}", case.name);

        let documents = resource(&root, "RunList", "Run");
        assert_eq!(documents.kids.len(), case.job.job.sources.len());
        let leaf = &documents.kids[0];
        assert_eq!(leaf.attr("Run"), Some("R1"));
        let pages = case.job.job.sources[0].page_count.to_string();
        assert_eq!(leaf.attr("NPage"), Some(pages.as_str()));
        assert_eq!(
            leaf.descendants("FileSpec")[0].attr("URL"),
            Some("file:///test/source.pdf")
        );
    }
}

#[test]
fn missing_data_is_reported_not_fatal() {
    let whats = |name: &str| {
        let case = common::case(name);
        let mut what = export(&case).1;
        what.sort();
        what
    };
    assert_eq!(whats("tiles"), ["device", "media"]);
    assert_eq!(whats("gang"), ["device"]);
    assert_eq!(whats("saddle-16"), ["fold_catalog"]);
    assert_eq!(whats("perfect-sections"), ["fold_catalog"]);
    assert!(whats("cards-cut").is_empty());
}

#[test]
fn fold_catalog_is_written_when_known() {
    let case = common::case("perfect-sections");
    let root = scan::parse(&export(&case).0);
    let catalogs: Vec<&str> = root
        .descendants("BinderySignature")
        .into_iter()
        .filter_map(|b| b.attr("FoldCatalog"))
        .collect();
    assert_eq!(catalogs, ["F16-7"]);
    let folding = resource(&root, "FoldingParams", "SignatureName SheetName");
    let params = folding.descendants("FoldingParams");
    let known: Vec<&str> = params
        .iter()
        .filter_map(|f| f.attr("FoldCatalog"))
        .collect();
    assert_eq!(known, ["F16-7"]);
    // The schemes without a catalog name are described by their name.
    let described: Vec<&str> = params
        .iter()
        .filter(|f| f.attr("FoldCatalog").is_none() && f.attr("SheetName").is_some())
        .filter_map(|f| f.attr("DescriptiveName"))
        .collect();
    assert_eq!(described, ["fold.f8", "fold.f4"]);
}

#[test]
fn block_positions_of_signature_sheets_are_relative_to_the_paper() {
    let case = common::case("saddle-16");
    let root = scan::parse(&export(&case).0);
    let stripping = resource(&root, "StrippingParams", "SignatureName SheetName");
    let sheet = &case.imposed.sheets[0];
    let positions = stripping.descendants("Position");
    assert_eq!(positions.len(), 2);
    let r = nums(positions[0].attr("RelativeBox").expect("box"));
    // The block spans the four finished pages of the front.
    let mut bbox: Option<Rect> = None;
    for p in &sheet.front.placements {
        bbox = Some(bbox.map_or(p.trim_rect, |b| b.union(p.trim_rect)));
    }
    let b = bbox.expect("placements");
    let (pw, ph) = (sheet.paper_rect.width(), sheet.paper_rect.height());
    assert!(scan::close(r[0], b.x0 / pw, 1e-5));
    assert!(scan::close(r[3], b.y1 / ph, 1e-5));
    assert_eq!(positions[0].attr("Orientation"), Some("Rotate0"));
    let strip = stripping.descendants("StripCellParams");
    assert!(scan::close(
        nums(strip[0].attr("TrimHead").expect("head"))[0],
        3.0 * common::PT_PER_MM,
        0.001
    ));
}

#[test]
fn a_freely_rotated_page_loses_trim_data_and_is_noted() {
    let case = common::case("cards-cut");
    let mut imposed = case.imposed.clone();
    // 30 degrees.
    let (s, c) = (0.5, 0.866_025_403_784_438_6);
    imposed.sheets[0].front.placements[0].ctm = Transform {
        a: c,
        b: s,
        c: -s,
        d: c,
        e: 100.0,
        f: 100.0,
    };
    let input = ExportInput {
        imposed: &imposed,
        ..case.input()
    };
    let export = jdf::write(&input);
    let what: Vec<_> = export
        .issues
        .iter()
        .map(|i| i.args["what"].as_str())
        .collect();
    assert!(what.contains(&"free_rotation"), "{what:?}");
    let root = scan::parse(&export.bytes);
    let first = root.descendants("ContentObject")[0];
    assert!(first.attr("CTM").is_some());
    assert!(first.attr("TrimCTM").is_none() && first.attr("TrimSize").is_none());
}

#[test]
fn source_urls_are_percent_encoded() {
    let case = common::case("cards-cut");
    let mut job = case.job.job.clone();
    {
        let doc = job.sources.iter_mut().next().expect("source");
        doc.path_abs = "C:\\Druck Daten\\ü#1%.pdf".into();
        doc.path_rel = None;
    }
    let input = ExportInput {
        job: &job,
        ..case.input()
    };
    let root = scan::parse(&jdf::write(&input).bytes);
    assert_eq!(
        root.descendants("FileSpec")[0].attr("URL"),
        Some("file:///C:/Druck%20Daten/%C3%BC%231%25.pdf")
    );
    {
        let doc = job.sources.iter_mut().next().expect("source");
        doc.path_rel = Some("sub dir/a?.pdf".into());
    }
    let input = ExportInput {
        job: &job,
        ..case.input()
    };
    let root = scan::parse(&jdf::write(&input).bytes);
    assert_eq!(
        root.descendants("FileSpec")[0].attr("URL"),
        Some("sub%20dir/a%3F.pdf")
    );
}

#[test]
fn cut_marks_are_written_for_crop_marks_only() {
    let case = common::case("cards-cut");
    let root = scan::parse(&export(&case).0);
    assert!(root.descendants("MarkObject").is_empty());

    let mut imposed = case.imposed.clone();
    let sheet = &mut imposed.sheets[0];
    let mark = spork_model::imposed::PlacedMark {
        origin: spork_model::imposed::MarkOrigin::RegistrationTest,
        layer: None,
        overprint: false,
        above_content: false,
        knockout: None,
        clip: None,
        geom: spork_model::imposed::MarkGeom::Path {
            path: spork_model::imposed::Path(vec![PathSeg::Close]),
            stroke: None,
            fill: false,
            color: spork_model::marks::MarkColor::Registration { tint: 1.0 },
        },
        variable: false,
        crop: true,
        bounds: None,
    };
    sheet.front.marks.push(mark);
    let input = ExportInput {
        imposed: &imposed,
        ..case.input()
    };
    let root = scan::parse(&jdf::write(&input).bytes);
    let objects = root.descendants("MarkObject");
    assert_eq!(objects.len(), 1);
    let marks = objects[0].kids_named("CutMark").count();
    // 21 cards in a grid: every corner position of each kind once.
    let corners = sheet_corner_count(&imposed.sheets[0].front);
    assert_eq!(marks, corners);
    assert!(marks > 4);
}

/// Distinct (kind, corner) pairs of the finished sizes, counted independently.
fn sheet_corner_count(surface: &spork_model::imposed::Surface) -> usize {
    let mut seen = Vec::new();
    for p in surface.placements.iter().filter(|p| p.source.is_some()) {
        let r = p.trim_rect;
        for (kind, x, y) in [
            (0, r.x0, r.y0),
            (1, r.x1, r.y0),
            (2, r.x0, r.y1),
            (3, r.x1, r.y1),
        ] {
            let key = (
                kind,
                (x * 1000.0).round() as i64,
                (y * 1000.0).round() as i64,
            );
            if !seen.contains(&key) {
                seen.push(key);
            }
        }
    }
    seen.len()
}
