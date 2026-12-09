// SPDX-License-Identifier: GPL-3.0-or-later

//! XJDF 2.1 and 2.2 export: golden files, counter-checks against the model, determinism, gaps
//! and the package.

mod common;
mod scan;

use scan::{El, nums};
use spork_exports::xjdf;
use spork_model::output::JdfVersion;

const VERSIONS: [(JdfVersion, &str); 2] =
    [(JdfVersion::Xjdf21, "2.1"), (JdfVersion::Xjdf22, "2.2")];

fn export(case: &common::Case, version: JdfVersion) -> (Vec<u8>, Vec<String>) {
    let e = xjdf::write(&case.input(), version);
    let what = e.issues.iter().map(|i| i.args["what"].clone()).collect();
    (e.bytes, what)
}

/// The `ResourceSet` with this name and usage (and details, when several share the name).
fn set<'a>(root: &'a El, name: &str, usage: &str, details: Option<&str>) -> &'a El {
    root.kids_named("ResourceSet")
        .find(|s| {
            s.attr("Name") == Some(name)
                && s.attr("Usage") == Some(usage)
                && (details.is_none() || s.attr("DescriptiveName") == details)
        })
        .unwrap_or_else(|| panic!("no ResourceSet {name} {usage}"))
}

/// The resource of a set whose `Part` has these attributes.
fn by_part<'a>(set: &'a El, wanted: &[(&str, &str)]) -> Option<&'a El> {
    set.kids_named("Resource").find(|r| {
        let part = r.kid("Part").expect("Part");
        wanted.iter().all(|(k, v)| part.attr(k) == Some(*v))
    })
}

fn all_ids<'a>(el: &'a El, out: &mut Vec<&'a str>) {
    out.extend(el.attr("ID"));
    for k in &el.kids {
        all_ids(k, out);
    }
}

#[test]
fn golden_files() {
    for case in common::cases() {
        for (version, name) in VERSIONS {
            let (bytes, _) = export(&case, version);
            common::check_golden(&format!("{}-{name}.xjdf", case.name), &bytes);
        }
    }
}

#[test]
fn writing_twice_gives_the_same_bytes() {
    for case in common::cases() {
        for (version, _) in VERSIONS {
            assert_eq!(export(&case, version).0, export(&case, version).0);
        }
    }
}

#[test]
fn the_two_versions_differ_only_in_the_version_attribute() {
    for case in common::cases() {
        let a = String::from_utf8(export(&case, JdfVersion::Xjdf21).0).expect("utf-8");
        let b = String::from_utf8(export(&case, JdfVersion::Xjdf22).0).expect("utf-8");
        assert_eq!(a.replace("Version=\"2.1\"", "Version=\"2.2\""), b);
    }
}

#[test]
fn jdf_17_through_the_xjdf_entry_point_is_the_jdf_file() {
    let case = common::case("gang");
    assert_eq!(
        xjdf::write(&case.input(), JdfVersion::Jdf17).bytes,
        spork_exports::jdf::write(&case.input()).bytes
    );
}

#[test]
fn root_header_and_ids() {
    for case in common::cases() {
        for (version, name) in VERSIONS {
            let root = scan::parse(&export(&case, version).0);
            assert_eq!(root.name, "XJDF");
            assert_eq!(
                root.attr("xmlns"),
                Some("http://www.CIP4.org/JDFSchema_2_0")
            );
            assert_eq!(root.attr("Version"), Some(name));
            assert_eq!(root.attr("JobID"), Some("A-2026-0042"));
            assert_eq!(root.attr("JobPartID"), Some("P0"));
            let types = root.attr("Types").expect("Types");
            assert!(types.starts_with("Imposition"));
            assert_eq!(
                types.contains("Folding"),
                matches!(case.name, "saddle-16" | "perfect-sections")
            );
            assert!(types.contains("Cutting"));
            let header = &root
                .kid("AuditPool")
                .expect("pool")
                .kid("AuditCreated")
                .expect("created")
                .kids[0];
            assert_eq!(header.name, "Header");
            assert_eq!(header.attr("AgentName"), Some("Spork Imposer"));
            assert_eq!(header.attr("AgentVersion"), Some("0.0.0-test"));
            assert_eq!(header.attr("Time"), Some("2026-12-09T16:30:00+01:00"));
            assert!(header.attr("DeviceID").is_some());

            let mut ids = Vec::new();
            all_ids(&root, &mut ids);
            let total = ids.len();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), total, "{}: duplicate ids", case.name);
            // PaperRef points at a resource.
            for layout in root.descendants("Layout") {
                if let Some(r) = layout.attr("PaperRef") {
                    assert!(ids.contains(&r), "{}: dangling {r}", case.name);
                }
            }
        }
    }
}

#[test]
fn every_placed_page_appears_once_per_side_with_the_right_ord_and_geometry() {
    for case in common::cases() {
        for (version, _) in VERSIONS {
            let root = scan::parse(&export(&case, version).0);
            let layouts = set(&root, "Layout", "Input", None);
            for sheet in &case.imposed.sheets {
                let sig = scan::signature_name(&case.job.job, &sheet.id);
                let name = scan::sheet_name(&sheet.id);
                for (side, surface) in scan::sides(sheet) {
                    let r = by_part(
                        layouts,
                        &[
                            ("BinderySignatureID", &sig),
                            ("SheetName", &name),
                            ("Side", side),
                        ],
                    )
                    .unwrap_or_else(|| panic!("{}: {sig} {name} {side}", case.name));
                    let layout = r.kid("Layout").expect("Layout");
                    let objects: Vec<&El> = layout
                        .kids_named("PlacedObject")
                        .filter(|o| o.kid("ContentObject").is_some())
                        .collect();
                    let mut ords: Vec<u32> = objects
                        .iter()
                        .map(|o| o.attr("Ord").expect("Ord").parse().expect("int"))
                        .collect();
                    ords.sort_unstable();
                    assert_eq!(ords, scan::expected_ords(&case.job.job, surface));
                    if matches!(case.name, "saddle-16" | "perfect-sections") {
                        let mut unique = ords.clone();
                        unique.dedup();
                        assert_eq!(unique, ords, "{}: a page is placed twice", case.name);
                    }
                    let placed: Vec<_> = surface
                        .placements
                        .iter()
                        .filter(|p| p.source.is_some())
                        .collect();
                    for (p, o) in placed.iter().zip(&objects) {
                        let ctm = nums(o.attr("CTM").expect("CTM"));
                        assert!(
                            ctm.iter()
                                .zip(p.ctm.to_array())
                                .all(|(a, b)| scan::close(*a, b, 0.001))
                        );
                        let trim_ctm = nums(o.attr("TrimCTM").expect("TrimCTM"));
                        let size = nums(o.attr("TrimSize").expect("TrimSize"));
                        scan::check_trim(&ctm, &trim_ctm, &size, p.trim_rect);
                        assert!(o.attr("ClipBox").is_some());
                    }
                    assert!(scan::close(
                        nums(layout.attr("SurfaceContentsBox").expect("box"))[2],
                        sheet.paper_rect.x1,
                        0.001
                    ));
                }
            }
        }
    }
}

#[test]
fn cut_blocks_cover_every_finished_size_once() {
    for case in common::cases() {
        let root = scan::parse(&export(&case, JdfVersion::Xjdf22).0);
        let blocks = set(&root, "CuttingParams", "Input", Some("Blocks"));
        let cuts = set(&root, "CuttingParams", "Input", Some("Cuts"));
        for plan in &case.imposed.cut_plans {
            for key in &plan.sheets {
                let sheet = case
                    .imposed
                    .sheets
                    .iter()
                    .find(|s| s.id == *key)
                    .expect("sheet");
                let parts = [
                    (
                        "BinderySignatureID",
                        scan::signature_name(&case.job.job, key),
                    ),
                    ("SheetName", scan::sheet_name(key)),
                ];
                let wanted: Vec<(&str, &str)> =
                    parts.iter().map(|(k, v)| (*k, v.as_str())).collect();
                let params = by_part(blocks, &wanted)
                    .expect("blocks")
                    .kid("CuttingParams")
                    .expect("CuttingParams");
                let found: Vec<[f64; 4]> = params
                    .kids_named("CutBlock")
                    .map(|b| {
                        let v = nums(b.attr("Box").expect("Box"));
                        [v[0], v[1], v[2], v[3]]
                    })
                    .collect();
                if matches!(case.name, "saddle-16" | "perfect-sections") {
                    let sigs = case
                        .imposed
                        .signature_plan
                        .iter()
                        .filter(|s| s.sheet == *key)
                        .count();
                    assert_eq!(found.len(), sigs);
                } else {
                    scan::assert_covers_once(&scan::distinct_trims(&sheet.front), &found);
                }
                let params = by_part(cuts, &wanted)
                    .expect("cuts")
                    .kid("CuttingParams")
                    .expect("CuttingParams");
                assert_eq!(params.kids_named("Cut").count(), plan.cuts.len());
            }
        }
    }
}

#[test]
fn run_list_surface_matches_the_outputs() {
    for case in common::cases() {
        let root = scan::parse(&export(&case, JdfVersion::Xjdf21).0);
        let runs = set(&root, "RunList", "Output", None);
        let mut seen = 0;
        for output in &case.outputs {
            for (page, (key, side)) in output.sides.iter().enumerate() {
                let side = match side {
                    spork_geom::Side::Front => "Front",
                    spork_geom::Side::Back => "Back",
                };
                let sig = scan::signature_name(&case.job.job, key);
                let name = scan::sheet_name(key);
                let r = by_part(
                    runs,
                    &[
                        ("BinderySignatureID", &sig),
                        ("SheetName", &name),
                        ("Side", side),
                    ],
                )
                .expect("resource");
                let list = r.kid("RunList").expect("RunList");
                let want = format!("{page} {page}");
                assert_eq!(list.attr("Pages"), Some(want.as_str()));
                assert_eq!(
                    list.kid("FileSpec").expect("FileSpec").attr("URL"),
                    Some(output.url.as_str())
                );
                seen += 1;
            }
        }
        assert_eq!(runs.kids_named("Resource").count(), seen);

        let documents = set(&root, "RunList", "Input", None);
        assert_eq!(documents.attr("ProcessUsage"), Some("Document"));
        let first = &documents.kids[0];
        assert_eq!(first.kid("Part").expect("Part").attr("Run"), Some("R1"));
        let list = first.kid("RunList").expect("RunList");
        let pages = case.job.job.sources[0].page_count.to_string();
        assert_eq!(list.attr("NPage"), Some(pages.as_str()));
        assert_eq!(
            list.kid("FileSpec").expect("FileSpec").attr("URL"),
            Some("file:///test/source.pdf")
        );
    }
}

#[test]
fn missing_data_is_reported_not_fatal() {
    for (version, _) in VERSIONS {
        let whats = |name: &str| {
            let mut what = export(&common::case(name), version).1;
            what.sort();
            what
        };
        assert_eq!(whats("tiles"), ["device", "media"]);
        assert_eq!(whats("gang"), ["device"]);
        assert_eq!(whats("saddle-16"), ["fold_catalog"]);
        assert_eq!(whats("perfect-sections"), ["fold_catalog"]);
        assert!(whats("cards-cut").is_empty());
    }
}

#[test]
fn fold_catalog_is_written_when_known() {
    let case = common::case("perfect-sections");
    let root = scan::parse(&export(&case, JdfVersion::Xjdf22).0);
    let catalogs: Vec<&str> = root
        .descendants("BinderySignature")
        .into_iter()
        .filter_map(|b| b.attr("FoldCatalog"))
        .collect();
    assert_eq!(catalogs, ["F16-7"]);
    let folding = set(&root, "FoldingParams", "Input", None);
    let known: Vec<&str> = folding
        .descendants("FoldingParams")
        .into_iter()
        .filter_map(|f| f.attr("FoldCatalog"))
        .collect();
    assert_eq!(known, ["F16-7"]);
    let described: Vec<&str> = folding
        .kids_named("Resource")
        .filter(|r| {
            r.kid("FoldingParams")
                .expect("params")
                .attr("FoldCatalog")
                .is_none()
        })
        .filter_map(|r| r.attr("DescriptiveName"))
        .collect();
    assert_eq!(described, ["fold.f8", "fold.f4"]);
}

#[test]
fn a_catalog_name_the_schema_rejects_is_left_out_and_noted() {
    let case = common::case("perfect-sections");
    let mut library = case.job.library.clone();
    for scheme in library.fold_schemes.values_mut() {
        if scheme.jdf_name.is_some() {
            scheme.jdf_name = Some("Falz 16".into());
        }
    }
    let input = spork_exports::ExportInput {
        library: &library,
        ..case.input()
    };
    let e = xjdf::write(&input, JdfVersion::Xjdf22);
    let root = scan::parse(&e.bytes);
    assert!(
        root.descendants("BinderySignature")
            .iter()
            .all(|b| b.attr("FoldCatalog").is_none())
    );
    assert!(e.issues.iter().any(|i| i.args["what"] == "fold_catalog"));
}

#[test]
fn block_positions_are_in_the_layout() {
    let case = common::case("saddle-16");
    let root = scan::parse(&export(&case, JdfVersion::Xjdf22).0);
    let layouts = set(&root, "Layout", "Input", None);
    let r = by_part(
        layouts,
        &[
            ("BinderySignatureID", "L1"),
            ("SheetName", "S1"),
            ("Side", "Front"),
        ],
    )
    .expect("front");
    let positions: Vec<&El> = r
        .kid("Layout")
        .expect("Layout")
        .kids_named("Position")
        .collect();
    assert_eq!(positions.len(), 1);
    assert_eq!(positions[0].attr("BinderySignatureID"), Some("L1"));
    assert_eq!(positions[0].attr("BlockName"), Some("B1"));
    assert_eq!(positions[0].attr("Orientation"), Some("Rotate0"));
    let rel = nums(positions[0].attr("RelativeBox").expect("box"));
    assert!(rel.iter().all(|v| (0.0..=1.0).contains(v)));
}

#[test]
fn the_package_has_the_xjdf_first_then_the_pdfs() {
    let case = common::case("saddle-16");
    let dir = tempfile::tempdir().expect("tempdir");
    let pdf = dir.path().join("saddle-16.pdf");
    let content: Vec<u8> = (0..200_000_u32).map(|i| (i % 251) as u8).collect();
    std::fs::write(&pdf, &content).expect("write pdf");
    let mut zip = Vec::new();
    let issues = xjdf::package(
        &mut zip,
        &case.input(),
        JdfVersion::Xjdf22,
        "saddle-16.xjdf",
        &[("saddle-16.pdf".to_owned(), pdf)],
    )
    .expect("package");
    assert_eq!(issues.len(), 1);
    // Local header of the first entry: name and the XJDF bytes right behind it.
    assert_eq!(&zip[..4], b"PK\x03\x04");
    let name_len = usize::from(u16::from_le_bytes([zip[26], zip[27]]));
    assert_eq!(&zip[30..30 + name_len], b"saddle-16.xjdf");
    let xjdf = export(&case, JdfVersion::Xjdf22).0;
    assert_eq!(
        &zip[30 + name_len..30 + name_len + xjdf.len()],
        xjdf.as_slice()
    );
    // The PDF follows byte for byte.
    let after = 30 + name_len + xjdf.len();
    assert_eq!(&zip[after..after + 4], b"PK\x03\x04");
    let pdf_name = usize::from(u16::from_le_bytes([zip[after + 26], zip[after + 27]]));
    assert_eq!(&zip[after + 30..after + 30 + pdf_name], b"saddle-16.pdf");
    let start = after + 30 + pdf_name;
    assert_eq!(&zip[start..start + content.len()], content.as_slice());
}
