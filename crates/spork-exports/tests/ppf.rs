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

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("UTF-8")
}

/// The numbers of the array defined as `key`: lines `/key [ … ] def`.
fn array_of(file: &str, key: &str) -> Vec<Vec<f64>> {
    let prefix = format!("/{key} [");
    file.lines()
        .filter_map(|l| l.strip_prefix(&prefix))
        .map(|rest| {
            let inner = rest.strip_suffix("] def").expect("array definition");
            inner
                .split_whitespace()
                .map(|n| n.parse().expect("number"))
                .collect()
        })
        .collect()
}

/// The fold triples `/From travel /To` of the procedure in `file`.
fn fold_ops(file: &str) -> Vec<(String, f64, String)> {
    let line = file
        .lines()
        .find_map(|l| l.strip_prefix("/CIP3FoldProc [ "))
        .and_then(|rest| rest.strip_suffix(" ] def"))
        .expect("fold procedure");
    let words: Vec<&str> = line.split_whitespace().collect();
    assert_eq!(words.len() % 3, 0, "{line}");
    words
        .chunks(3)
        .map(|w| {
            assert!(matches!(w[0], "/Left" | "/Front"), "{line}");
            assert!(matches!(w[2], "/Up" | "/Down"), "{line}");
            (
                w[0].to_owned(),
                w[1].parse().expect("travel"),
                w[2].to_owned(),
            )
        })
        .collect()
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
fn keywords_balance_and_framing_is_exact() {
    for case in cases() {
        for (name, export) in ppf::files(&case.input(), STEM) {
            let file = text(&export.bytes);
            assert!(
                file.starts_with("%!PS-Adobe-3.0\n%%CIP3-File Version 3.0\n"),
                "{name}"
            );
            assert!(file.ends_with("%%CIP3EndOfFile\n"), "{name}");
            assert!(!file.contains('\r'));
            let mut stack: Vec<String> = Vec::new();
            for line in file.lines() {
                if let Some(rest) = line.strip_prefix("CIP3Begin") {
                    stack.push(rest.to_owned());
                } else if let Some(rest) = line.strip_prefix("CIP3End") {
                    if rest == "OfFile" {
                        continue;
                    }
                    assert_eq!(stack.pop().as_deref(), Some(rest), "{name}");
                }
            }
            assert!(stack.is_empty(), "{name}: {stack:?}");
            // Every other line defines an attribute with `def`, each key once per scope.
            let mut scopes: Vec<BTreeSet<String>> = vec![BTreeSet::new()];
            for line in file.lines().skip(2) {
                if line.starts_with("CIP3Begin") {
                    scopes.push(BTreeSet::new());
                } else if line.starts_with("CIP3End") {
                    if line != "CIP3EndOfFile" {
                        scopes.pop();
                    }
                } else if line != "%%CIP3EndOfFile" {
                    let key = line
                        .strip_prefix("/CIP3")
                        .and_then(|rest| line.strip_suffix(" def").map(|_| rest))
                        .and_then(|rest| rest.split_whitespace().next())
                        .unwrap_or_else(|| panic!("{name}: not a definition: {line}"));
                    let scope = scopes.last_mut().expect("scope");
                    assert!(scope.insert(key.to_owned()), "{name}: {key} twice");
                }
            }
            assert_eq!(file.matches("CIP3BeginSheet\n").count(), 1);
            assert_eq!(file.matches("CIP3BeginFront\n").count(), 1);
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
                file.matches("/CIP3BlockElementType 1 def\n").count(),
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
    assert!(file.contains("/CIP3AdmMake (Spork Imposer) def\n"));
    assert!(file.contains("/CIP3AdmSoftware (Spork Imposer 0.0.0-test) def\n"));
    assert!(file.contains("/CIP3AdmCreationTime (2026-12-09T16:30:00+01:00) def\n"));
    assert!(file.contains("/CIP3AdmSheetName (L1-S1) def\n"));
    assert!(file.contains("/CIP3AdmPaperThickness 0.1 def\n"));
    assert!(file.contains("/CIP3AdmPaperGrammage 115 def\n"));
    assert!(file.contains(&format!("/CIP3AdmPrintVolume {} def\n", first.run_length)));
    // Work and back: both sides, no previews.
    assert!(first.back.is_some());
    assert!(file.contains("CIP3BeginBack\nCIP3EndBack\n"));
    assert!(file.contains("CIP3BeginFront\nCIP3EndFront\n"));
    assert!(!file.to_lowercase().contains("preview"));
    // One procedure with the two folds of the 8-page scheme: the block is halved across and
    // then along, both times at the middle of the packet.
    assert!(file.contains("CIP3BeginFoldProcedures\n"));
    let ops = fold_ops(&file);
    let block = &array_of(&file, "CIP3BlockSize")[0];
    assert_eq!(array_of(&file, "CIP3FoldSheetIn"), vec![block.clone()]);
    assert_eq!(ops.len(), 2);
    assert_eq!(ops[0].0, "/Front");
    assert!((ops[0].1 - block[1] / 2.0).abs() <= 0.001, "{ops:?}");
    assert_eq!(ops[1].0, "/Left");
    assert!((ops[1].1 - block[0] / 2.0).abs() <= 0.001, "{ops:?}");
    for key in ["CIP3AdmPaperExtent", "CIP3AdmPSExtent"] {
        let extent = array_of(&file, key);
        let r = first.paper_rect;
        assert_eq!(extent.len(), 1);
        for (got, want) in extent[0].iter().zip([r.width(), r.height()]) {
            assert!((got - want).abs() <= 0.0005, "{key}: {got} vs {want}");
        }
    }

    // Sheets with different fold schemes get their own folds.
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
        assert_eq!(file.matches("/CIP3FoldProc ").count(), 1, "{}", scheme.id);
        assert_eq!(fold_ops(&file).len(), scheme.folds.len(), "{}", scheme.id);
    }

    // Cards: no folds, one block per card, simplex.
    let cards = find("cards-cut");
    let file = text(&ppf::sheet(&cards.input(), &cards.imposed.sheets[0].id).bytes);
    assert!(!file.contains("CIP3BeginFoldProcedures"));
    assert!(!file.contains("CIP3BeginBack"));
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
fn special_characters_in_the_job_name_are_escaped() {
    let case = common::case("cards-cut");
    let mut job = case.job.job.clone();
    job.meta.name = "Größe (A) \\ Test".into();
    let input = ExportInput {
        job: &job,
        ..case.input()
    };
    let file = text(&ppf::sheet(&input, &case.imposed.sheets[0].id).bytes);
    assert!(
        file.contains("/CIP3AdmJobName (Gr\\303\\266\\303\\237e \\(A\\) \\\\ Test) def\n"),
        "{file}"
    );
    // No raw non-ASCII byte is left in the file.
    assert!(file.is_ascii());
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
