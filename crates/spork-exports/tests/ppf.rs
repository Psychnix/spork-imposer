// SPDX-License-Identifier: GPL-3.0-or-later

//! CIP3 PPF 3.0: golden files, structure checks written independently of the writer,
//! string escaping and determinism.

mod common;

use std::collections::BTreeSet;

use common::{Case, cases, check_golden};
use spork_exports::ppf;
use spork_exports::{ExportInput, names};
use spork_model::imposed::ImposedSheet;

const STEM: &str = "job";

/// The two lines that identify a PPF file and the third one of PPF 3.0 that marks it as
/// binary: `%` and the bytes 226, 227, 207 and 211.
const HEADER: &[u8] = b"%!PS-Adobe-3.0\n%%CIP3-File Version 3.0\n%\xE2\xE3\xCF\xD3\n";

/// The file after its header, which every file must begin with.
fn text(bytes: &[u8]) -> String {
    let body = bytes.strip_prefix(HEADER).expect("PPF 3.0 header");
    String::from_utf8(body.to_vec()).expect("UTF-8 after the header")
}

/// The numbers of an array `[ … ]`.
fn numbers(array: &str) -> Vec<f64> {
    array
        .strip_prefix('[')
        .and_then(|a| a.strip_suffix(']'))
        .expect("array")
        .split_whitespace()
        .map(|n| n.parse().expect("number"))
        .collect()
}

/// The numbers of the array defined as `key`: lines `/key [ … ] def`.
fn array_of(file: &str, key: &str) -> Vec<Vec<f64>> {
    let prefix = format!("/{key} ");
    file.lines()
        .filter_map(|l| l.strip_prefix(&prefix))
        .map(|rest| numbers(rest.strip_suffix(" def").expect("definition")))
        .collect()
}

/// A fold procedure as the file defines it: `/name << … >> def`.
#[derive(Debug)]
struct Procedure {
    name: String,
    sheet_in: Vec<f64>,
    /// `(travel, from, to)` per step.
    steps: Vec<(f64, String, String)>,
}

/// The fold procedures of `file`, in file order.
fn procedures(file: &str) -> Vec<Procedure> {
    let mut out = Vec::new();
    let mut lines = file.lines();
    while let Some(line) = lines.next() {
        let Some(name) = line.strip_prefix('/').and_then(|l| l.strip_suffix(" <<")) else {
            continue;
        };
        let mut sheet_in = Vec::new();
        let mut steps = Vec::new();
        for entry in lines.by_ref() {
            if entry == ">> def" {
                break;
            }
            if let Some(rest) = entry.strip_prefix("  /CIP3FoldSheetIn ") {
                sheet_in = numbers(rest);
            } else if let Some(rest) = entry.strip_prefix("  /CIP3FoldProc [ ") {
                let words: Vec<&str> = rest
                    .strip_suffix(" ]")
                    .expect("steps")
                    .split_whitespace()
                    .collect();
                assert_eq!(words.len() % 4, 0, "{entry}");
                for w in words.chunks(4) {
                    assert!(matches!(w[1], "/Front" | "/Left"), "{entry}");
                    assert!(matches!(w[2], "/Up" | "/Down"), "{entry}");
                    assert_eq!(w[3], "Fold", "{entry}");
                    steps.push((
                        w[0].parse().expect("travel"),
                        w[1].to_owned(),
                        w[2].to_owned(),
                    ));
                }
            } else {
                assert!(
                    entry.starts_with("  /CIP3FoldDescription ("),
                    "unexpected entry {entry}"
                );
            }
        }
        out.push(Procedure {
            name: name.to_owned(),
            sheet_in,
            steps,
        });
    }
    out
}

/// The text of a PostScript string as PPF reads it: escapes resolved, UTF-16 after the byte
/// order mark, any other string as single bytes.
fn decode(string: &str) -> String {
    let inner = string
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .expect("string");
    let mut bytes = Vec::new();
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            bytes.push(u8::try_from(c).expect("one byte"));
            continue;
        }
        let next = chars.next().expect("escape");
        if next.is_digit(8) {
            let mut code = next.to_digit(8).expect("octal");
            for _ in 0..2 {
                code = code * 8 + chars.next().and_then(|d| d.to_digit(8)).expect("octal");
            }
            bytes.push(u8::try_from(code).expect("byte"));
        } else {
            bytes.push(u8::try_from(next).expect("one byte"));
        }
    }
    match bytes.strip_prefix(&[0xFE, 0xFF]) {
        Some(utf16) => {
            let units: Vec<u16> = utf16
                .chunks(2)
                .map(|p| u16::from_be_bytes([p[0], p[1]]))
                .collect();
            String::from_utf16(&units).expect("UTF-16")
        }
        None => bytes.into_iter().map(char::from).collect(),
    }
}

/// The value of the attribute `key` in `file`: the text between `/key ` and ` def`.
fn value_of<'f>(file: &'f str, key: &str) -> &'f str {
    let prefix = format!("/{key} ");
    file.lines()
        .find_map(|l| l.strip_prefix(&prefix))
        .and_then(|rest| rest.strip_suffix(" def"))
        .unwrap_or_else(|| panic!("{key} missing"))
}

#[test]
fn golden() {
    for case in cases() {
        let files = ppf::files(&case.input(), STEM);
        let (name, export) = &files[0];
        assert_eq!(*name, format!("{STEM}-L1-S1.ppf"));
        check_golden(&format!("{}-L1-S1.ppf", case.name), &export.bytes);
    }
}

#[test]
fn files_are_named_per_sheet() {
    for case in cases() {
        let files = ppf::files(&case.input(), STEM);
        assert_eq!(files.len(), case.imposed.sheets.len(), "{}", case.name);
        let names: BTreeSet<_> = files.iter().map(|(n, _)| n.clone()).collect();
        assert_eq!(names.len(), files.len(), "unique names");
        for ((name, _), sheet) in files.iter().zip(&case.imposed.sheets) {
            assert_eq!(
                *name,
                format!(
                    "{STEM}-{}-{}.ppf",
                    names::signature_name(&case.job.job, sheet.id.layout),
                    names::sheet_name(&sheet.id)
                )
            );
        }
    }
}

#[test]
fn structure_follows_the_rules_of_ppf() {
    for case in cases() {
        for (name, export) in ppf::files(&case.input(), STEM) {
            let file = text(&export.bytes);
            assert!(file.ends_with("%%CIP3EndOfFile\n"), "{name}");
            assert!(!file.contains('\r'));
            // No raw byte beyond ASCII after the header.
            assert!(file.is_ascii(), "{name}");
            // The structure tree: a sheet with a front and at most a back; cut data and fold
            // procedures only in the front.
            let mut stack: Vec<String> = Vec::new();
            for line in file.lines() {
                if let Some(rest) = line.strip_prefix("CIP3Begin") {
                    let parent = stack.last().map(String::as_str);
                    let allowed = match rest {
                        "Sheet" => parent.is_none(),
                        "Front" | "Back" => parent == Some("Sheet"),
                        "CutData" | "FoldProcedures" => parent == Some("Front"),
                        "CutBlock" => matches!(parent, Some("CutData" | "CutBlock")),
                        _ => false,
                    };
                    assert!(allowed, "{name}: {rest} in {parent:?}");
                    stack.push(rest.to_owned());
                } else if let Some(rest) = line.strip_prefix("CIP3End") {
                    assert_eq!(stack.pop().as_deref(), Some(rest), "{name}");
                }
            }
            assert!(stack.is_empty(), "{name}: {stack:?}");
            assert_eq!(file.matches("CIP3BeginSheet\n").count(), 1);
            assert_eq!(file.matches("CIP3BeginFront\n").count(), 1);
            assert!(file.matches("CIP3BeginBack\n").count() <= 1);

            // Every other line defines an attribute with `def`, each key once per scope and
            // before the first substructure of its scope; a fold procedure is a dictionary
            // whose keys appear once.
            struct Scope {
                keys: BTreeSet<String>,
                nested: bool,
            }
            let mut scopes = vec![Scope {
                keys: BTreeSet::new(),
                nested: false,
            }];
            let mut dict: Option<BTreeSet<String>> = None;
            for line in file.lines() {
                if let Some(keys) = dict.as_mut() {
                    if line == ">> def" {
                        dict = None;
                    } else {
                        let key = line
                            .strip_prefix("  /")
                            .and_then(|rest| rest.split_whitespace().next())
                            .unwrap_or_else(|| panic!("{name}: not an entry: {line}"));
                        assert!(keys.insert(key.to_owned()), "{name}: {key} twice");
                    }
                } else if line.starts_with("CIP3Begin") {
                    scopes.last_mut().expect("scope").nested = true;
                    scopes.push(Scope {
                        keys: BTreeSet::new(),
                        nested: false,
                    });
                } else if line.starts_with("CIP3End") {
                    scopes.pop();
                } else if line == "%%CIP3EndOfFile" {
                    break;
                } else if let Some(proc_name) =
                    line.strip_prefix('/').and_then(|l| l.strip_suffix(" <<"))
                {
                    let scope = scopes.last_mut().expect("scope");
                    assert!(
                        scope.keys.insert(proc_name.to_owned()),
                        "{name}: {proc_name}"
                    );
                    dict = Some(BTreeSet::new());
                } else {
                    let key = line
                        .strip_prefix("/CIP3")
                        .and_then(|rest| line.strip_suffix(" def").map(|_| rest))
                        .and_then(|rest| rest.split_whitespace().next())
                        .unwrap_or_else(|| panic!("{name}: not a definition: {line}"));
                    let scope = scopes.last_mut().expect("scope");
                    assert!(!scope.nested, "{name}: {key} after a substructure");
                    assert!(scope.keys.insert(key.to_owned()), "{name}: {key} twice");
                }
            }
            assert!(dict.is_none(), "{name}: open dictionary");

            // Required attributes of the sheet, and the separations as PPF names them.
            for key in [
                "CIP3AdmJobName",
                "CIP3AdmPSExtent",
                "CIP3AdmSeparationNames",
            ] {
                value_of(&file, key);
            }
            assert!(
                !file.contains("CIP3AdmMake"),
                "{name}: not an exposure device"
            );
            let created = decode(value_of(&file, "CIP3AdmCreationTime"));
            assert!(
                created.starts_with("D:") && created.len() == 23,
                "{created}"
            );

            // Every block refers to a procedure the file defines, and every procedure is used.
            let defined: BTreeSet<String> = procedures(&file).into_iter().map(|p| p.name).collect();
            let used: BTreeSet<String> = file
                .lines()
                .filter_map(|l| l.strip_prefix("/CIP3BlockFoldingProcedure /"))
                .map(|l| l.strip_suffix(" def").expect("definition").to_owned())
                .collect();
            assert_eq!(defined, used, "{name}");
        }
    }
}

/// Pieces that must be covered: the distinct front trims with source or folio.
fn trims(sheet: &ImposedSheet) -> Vec<[f64; 4]> {
    let mut out: Vec<[f64; 4]> = Vec::new();
    for p in &sheet.front.placements {
        if p.source.is_some() || p.folio.is_some() {
            let r = p.trim_rect;
            let r = [r.x0, r.y0, r.x1, r.y1];
            if !out.contains(&r) {
                out.push(r);
            }
        }
    }
    out
}

fn blocks_of(file: &str) -> Vec<[f64; 4]> {
    let trf = array_of(file, "CIP3BlockTrf");
    let size = array_of(file, "CIP3BlockSize");
    assert_eq!(trf.len(), size.len());
    trf.iter()
        .zip(&size)
        .map(|(t, s)| {
            assert_eq!(t[..4], [1.0, 0.0, 0.0, 1.0]);
            [t[4], t[5], t[4] + s[0], t[5] + s[1]]
        })
        .collect()
}

#[test]
fn cut_blocks_cover_every_piece_exactly_once() {
    for case in cases() {
        for ((name, export), sheet) in ppf::files(&case.input(), STEM)
            .iter()
            .zip(&case.imposed.sheets)
        {
            let file = text(&export.bytes);
            let blocks = blocks_of(&file);
            let pieces = trims(sheet);
            let signatures = case
                .imposed
                .signature_plan
                .iter()
                .filter(|s| s.sheet == sheet.id)
                .count();
            assert_eq!(
                file.matches("CIP3BeginCutBlock\n").count(),
                blocks.len(),
                "{name}"
            );
            if signatures > 0 {
                assert_eq!(blocks.len(), signatures, "{}: {name}", case.name);
            } else {
                assert_eq!(blocks.len(), pieces.len(), "{}: {name}", case.name);
            }
            let near = |a: f64, b: f64| (a - b).abs() <= 0.001;
            for piece in &pieces {
                let hits = blocks
                    .iter()
                    .filter(|b| {
                        b[0] <= piece[0] + 0.001
                            && b[1] <= piece[1] + 0.001
                            && b[2] >= piece[2] - 0.001
                            && b[3] >= piece[3] - 0.001
                    })
                    .count();
                assert_eq!(hits, 1, "{}: {name}: piece {piece:?}", case.name);
                if signatures == 0 {
                    assert!(
                        blocks.iter().any(|b| (0..4).all(|i| near(b[i], piece[i]))),
                        "{name}: {piece:?}"
                    );
                }
            }
            assert_eq!(
                file.matches("/CIP3BlockElementType /CutElement def\n")
                    .count(),
                blocks.len()
            );
            assert_eq!(
                file.matches("/CIP3BlockType /CutBlock def\n").count(),
                blocks.len()
            );
        }
    }
}

#[test]
fn administrative_data_and_sides() {
    let all = cases();
    let find = |n: &str| -> &Case { all.iter().find(|c| c.name == n).expect("case") };

    let saddle = find("saddle-16");
    let first = &saddle.imposed.sheets[0];
    let file = text(&ppf::sheet(&saddle.input(), &first.id).bytes);
    assert!(file.contains("/CIP3AdmJobName (Test saddle-16) def\n"));
    assert!(file.contains("/CIP3AdmJobCode (A-2026-0042) def\n"));
    assert!(file.contains("/CIP3AdmCustomer (Testkunde) def\n"));
    assert!(file.contains("/CIP3AdmSoftware (Spork Imposer 0.0.0-test) def\n"));
    assert!(file.contains("/CIP3AdmCreationTime (D:20261209163000+01'00') def\n"));
    assert!(file.contains("/CIP3AdmSheetName (L1-S1) def\n"));
    assert!(file.contains("/CIP3AdmPaperThickness 0.1 mm def\n"));
    assert!(file.contains("/CIP3AdmPaperGrammage 115 def\n"));
    assert!(file.contains(&format!("/CIP3AdmPrintVolume {} def\n", first.run_length)));
    assert!(file.contains("/CIP3AdmSeparationNames [ (Cyan) (Magenta) (Yellow) (Black) ] def\n"));
    // Work and back: both sides, no previews; the back carries nothing of its own.
    assert!(first.back.is_some());
    assert!(file.contains("CIP3EndFront\nCIP3BeginBack\nCIP3EndBack\nCIP3EndSheet\n"));
    assert!(!file.to_lowercase().contains("preview"));
    // One procedure with the two folds of the 8-page scheme, which the block refers to: the
    // block is halved across (a horizontal line, from the left edge of PPF, the lower one) and
    // then along (a vertical line, from the front edge, the left one), both times at the
    // middle of the packet.
    let procs = procedures(&file);
    assert_eq!(procs.len(), 1);
    let block = &array_of(&file, "CIP3BlockSize")[0];
    assert_eq!(procs[0].sheet_in, *block);
    assert_eq!(
        value_of(&file, "CIP3BlockFoldingProcedure"),
        format!("/{}", procs[0].name)
    );
    let steps = &procs[0].steps;
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].1, "/Left");
    assert!((steps[0].0 - block[1] / 2.0).abs() <= 0.001, "{steps:?}");
    assert_eq!(steps[1].1, "/Front");
    assert!((steps[1].0 - block[0] / 2.0).abs() <= 0.001, "{steps:?}");
    for key in ["CIP3AdmPaperExtent", "CIP3AdmPSExtent"] {
        let extent = array_of(&file, key);
        let r = first.paper_rect;
        assert_eq!(extent.len(), 1);
        for (got, want) in extent[0].iter().zip([r.width(), r.height()]) {
            assert!((got - want).abs() <= 0.0005, "{key}: {got} vs {want}");
        }
    }

    // Sheets with different fold schemes get their own folds, named after the scheme.
    let sections = find("perfect-sections");
    for sheet in &sections.imposed.sheets {
        let file = text(&ppf::sheet(&sections.input(), &sheet.id).bytes);
        let sig = sections
            .imposed
            .signature_plan
            .iter()
            .find(|s| s.sheet == sheet.id)
            .expect("signature");
        let scheme = &sections.job.library.fold_schemes[sig.fold_scheme.as_ref().expect("scheme")];
        let procs = procedures(&file);
        assert_eq!(procs.len(), 1, "{}", scheme.id);
        assert_eq!(procs[0].name, scheme.id.as_str());
        assert_eq!(procs[0].steps.len(), scheme.folds.len(), "{}", scheme.id);
    }

    // Cards: no folds, one block per card, simplex.
    let cards = find("cards-cut");
    let file = text(&ppf::sheet(&cards.input(), &cards.imposed.sheets[0].id).bytes);
    assert!(!file.contains("CIP3BeginFoldProcedures"));
    assert!(!file.contains("CIP3BlockFoldingProcedure"));
    assert!(!file.contains("CIP3BeginBack"));
}

#[test]
fn spot_colours_of_the_placed_pages_follow_the_process_colours() {
    let mut case = common::case("saddle-16");
    let sheet = &case.imposed.sheets[0];
    let placed = sheet
        .front
        .placements
        .iter()
        .find_map(|p| p.source.as_ref())
        .copied()
        .expect("a placed page");
    let page = &mut case
        .job
        .sources
        .get_mut(&placed.source)
        .expect("source")
        .pages[placed.page_index as usize];
    page.spot_colors = vec![
        "Cyan".into(),
        "All".into(),
        "Pantone 123 C".into(),
        "Gold/Silber".into(),
        "Lackform".into(),
    ];
    let file = text(&ppf::sheet(&case.input(), &case.imposed.sheets[0].id).bytes);
    let names = value_of(&file, "CIP3AdmSeparationNames");
    assert_eq!(
        names,
        "[ (Cyan) (Magenta) (Yellow) (Black) (Gold-Silber) (Lackform) (Pantone 123 C) ]"
    );
    // A sheet without that page keeps the process colours.
    if let Some(other) = case.imposed.sheets.iter().find(|s| {
        std::iter::once(&s.front)
            .chain(s.back.as_ref())
            .all(|side| side.placements.iter().all(|p| p.source != Some(placed)))
    }) {
        let file = text(&ppf::sheet(&case.input(), &other.id).bytes);
        assert_eq!(
            value_of(&file, "CIP3AdmSeparationNames"),
            "[ (Cyan) (Magenta) (Yellow) (Black) ]"
        );
    }
}

#[test]
fn missing_paper_is_noted_and_left_out() {
    let all = cases();
    let tiles = all.iter().find(|c| c.name == "tiles").expect("tiles");
    let export = ppf::sheet(&tiles.input(), &tiles.imposed.sheets[0].id);
    let file = text(&export.bytes);
    assert!(!file.contains("CIP3AdmPaperThickness"));
    assert!(!file.contains("CIP3AdmPaperGrammage"));
    assert_eq!(export.issues.len(), 1);
    assert_eq!(export.issues[0].args["what"], "media");
    assert_eq!(export.issues[0].args["format"], "CIP3 PPF 3.0");
    // With paper nothing is missing.
    let saddle = all.iter().find(|c| c.name == "saddle-16").expect("saddle");
    assert!(
        ppf::sheet(&saddle.input(), &saddle.imposed.sheets[0].id)
            .issues
            .is_empty()
    );
}

#[test]
fn text_beyond_ascii_is_written_in_utf16() {
    let case = common::case("cards-cut");
    let mut job = case.job.job.clone();
    job.meta.name = "Größe (A) \\ Test €".into();
    job.meta.order_number = "A-1".into();
    let input = ExportInput {
        job: &job,
        ..case.input()
    };
    let file = text(&ppf::sheet(&input, &case.imposed.sheets[0].id).bytes);
    let name = value_of(&file, "CIP3AdmJobName");
    assert!(name.starts_with("(\\376\\377"), "{name}");
    assert_eq!(decode(name), "Größe (A) \\ Test €");
    // ASCII stays single bytes; an empty customer is left out.
    assert_eq!(value_of(&file, "CIP3AdmJobCode"), "(A-1)");
    let mut job = job.clone();
    job.meta.customer.clear();
    job.meta.order_number.clear();
    let input = ExportInput {
        job: &job,
        ..case.input()
    };
    let file = text(&ppf::sheet(&input, &case.imposed.sheets[0].id).bytes);
    assert!(!file.contains("CIP3AdmJobCode"));
    assert!(!file.contains("CIP3AdmCustomer"));
}

#[test]
fn unknown_sheet_gives_nothing() {
    let case = common::case("cards-cut");
    let mut key = case.imposed.sheets[0].id;
    key.index = 99;
    assert!(ppf::sheet(&case.input(), &key).bytes.is_empty());
}

#[test]
fn ppf_is_deterministic() {
    for case in cases() {
        let input = case.input();
        assert_eq!(ppf::files(&input, STEM), ppf::files(&input, STEM));
    }
}
