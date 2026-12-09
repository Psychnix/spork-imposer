// SPDX-License-Identifier: GPL-3.0-or-later

//! The fold simulation against the JDF pagination catalog (plan 9.2 invariant 4).
//!
//! The catalog (`fixtures/folds/jdf-catalog.json`, transcribed from the drawings of the JDF
//! specification) gives for each fold scheme the page numbers on the unfolded sheet and the
//! direction their heads point, but not the folds. For every entry this test searches fold
//! sequences over and under at every panel boundary and checks that one of them, simulated
//! with the spine on the left, gives exactly the catalog's pagination. The page numbers fix
//! the leaf and face of every panel in the folded packet, which cuts the search after each
//! fold (see [`consistent`]). For the built-in fold
//! schemes it checks that their catalog name (`jdf_name`) is the entry their simulation
//! matches.
//!
//! Conventions. The catalog counts rows from the top and draws the back as seen through the
//! sheet from the front (the page behind each front page, numbers not mirrored); head is the
//! direction the top of the page points. The simulation counts rows from the bottom and views
//! the back after turning the sheet over its vertical axis; `R0` has the head at the top,
//! `R90` at the right. So catalog row `r` is simulation row `rows − 1 − r`, the page behind
//! front cell (c, row) is back cell (cols − 1 − c, row), and turning over the vertical axis
//! swaps left and right heads.

use std::collections::BTreeMap;
use std::path::PathBuf;

use spork_engine::fold::{FoldLayout, SpineSide, simulate};
use spork_geom::Quadrant;
use spork_library::Library;
use spork_model::common::Grid;
use spork_model::marks::{Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme};
use spork_model::{Asset, AssetId, AssetKind};

#[derive(Clone)]
struct Entry {
    id: String,
    pages: u32,
    cols: u32,
    rows: u32,
    front: Vec<Vec<Cell>>,
    back: Vec<Vec<Cell>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cell {
    folio: u32,
    head: Head,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Head {
    Up,
    Right,
    Down,
    Left,
}

impl Head {
    fn parse(text: &str) -> Self {
        match text {
            "up" => Self::Up,
            "right" => Self::Right,
            "down" => Self::Down,
            "left" => Self::Left,
            other => panic!("unknown head {other}"),
        }
    }

    fn of(q: Quadrant) -> Self {
        match q {
            Quadrant::R0 => Self::Up,
            Quadrant::R90 => Self::Right,
            Quadrant::R180 => Self::Down,
            Quadrant::R270 => Self::Left,
        }
    }

    /// The same head seen after turning the sheet over its vertical axis.
    fn turned_over(self) -> Self {
        match self {
            Self::Right => Self::Left,
            Self::Left => Self::Right,
            other => other,
        }
    }
}

/// Entries the catalog marks as not supported; their drawings show folds the catalog itself
/// does not define as one scheme.
const UNSUPPORTED: [&str; 3] = ["F6-3", "F6-6", "F6-7"];

fn catalog() -> Vec<Entry> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/folds/jdf-catalog.json");
    let text = std::fs::read_to_string(&path).expect("read the catalog");
    let value: serde_json::Value = serde_json::from_str(&text).expect("parse the catalog");
    let number = |v: &serde_json::Value| u32::try_from(v.as_u64().expect("number")).expect("u32");
    let grid = |v: &serde_json::Value| -> Vec<Vec<Cell>> {
        v.as_array()
            .expect("rows")
            .iter()
            .map(|row| {
                row.as_array()
                    .expect("cells")
                    .iter()
                    .map(|c| Cell {
                        folio: number(&c["folio"]),
                        head: Head::parse(c["head"].as_str().expect("head")),
                    })
                    .collect()
            })
            .collect()
    };
    value["schemes"]
        .as_array()
        .expect("schemes")
        .iter()
        .map(|e| Entry {
            id: e["id"].as_str().expect("id").to_owned(),
            pages: number(&e["pages"]),
            cols: number(&e["cols"]),
            rows: number(&e["rows"]),
            front: grid(&e["front"]),
            back: grid(&e["back"]),
        })
        .collect()
}

/// The simulated pagination in the catalog's view: front and back, rows from the top.
fn as_catalog(layout: &FoldLayout) -> (Vec<Vec<Cell>>, Vec<Vec<Cell>>) {
    let Grid { cols, rows } = layout.grid;
    let mut front = Vec::new();
    let mut back = Vec::new();
    for r in 0..rows {
        let row = rows - 1 - r;
        let mut f = Vec::new();
        let mut b = Vec::new();
        for c in 0..cols {
            let cell = layout.front_at(c, row);
            f.push(Cell {
                folio: cell.folio,
                head: Head::of(cell.head),
            });
            let cell = layout.back_at(cols - 1 - c, row);
            b.push(Cell {
                folio: cell.folio,
                head: Head::of(cell.head).turned_over(),
            });
        }
        front.push(f);
        back.push(b);
    }
    (front, back)
}

fn matches(layout: &FoldLayout, entry: &Entry) -> bool {
    if layout.grid.cols != entry.cols || layout.grid.rows != entry.rows {
        return false;
    }
    let (front, back) = as_catalog(layout);
    front == entry.front && back == entry.back
}

fn scheme(cols: u32, rows: u32, folds: Vec<Fold>, spine: Option<u32>) -> FoldScheme {
    FoldScheme {
        id: AssetId::new("fold.search").expect("id"),
        name: "search".into(),
        pages: 2 * cols * rows,
        grid: Grid { cols, rows },
        folds,
        panels: vec![],
        spine_fold_index: spine,
        jdf_name: None,
    }
}

/// Where each panel ends in the folded packet, read from the catalog: the simulation numbers
/// leaf `k` (from the top) with pages `2k + 1` above and `2k + 2` below, so the folios of a
/// panel give its leaf, and an even front folio means the front faces down. Indexed like the
/// simulation, `row * cols + col` with rows from the bottom. `None` when the folios of a
/// panel are no such pair.
fn target(entry: &Entry) -> Option<Vec<(u32, bool)>> {
    let mut out = Vec::new();
    for row in 0..entry.rows {
        let r = (entry.rows - 1 - row) as usize;
        for c in 0..entry.cols as usize {
            let (front, back) = (entry.front[r][c].folio, entry.back[r][c].folio);
            let leaf = (front.min(back).checked_sub(1)?) / 2;
            if front.max(back) != front.min(back) + 1 || front.min(back) % 2 != 1 {
                return None;
            }
            out.push((leaf, front % 2 == 0));
        }
    }
    Some(out)
}

/// A panel while folding, as the simulation moves it: position, layer (higher is on top) and
/// whether its front faces down.
#[derive(Clone, Copy, Debug)]
struct Panel {
    x: i32,
    y: i32,
    z: i64,
    flipped: bool,
}

/// One fold on the panels, with the rules of `spork_engine::fold::simulate_stack`: the moving
/// part is mirrored at the boundary `p`, turned over and laid over or under the rest in
/// reverse order; then the packet is moved back to the origin.
fn fold_panels(
    panels: &[Panel],
    axis: FoldAxis,
    p: i32,
    which: FoldPart,
    direction: FoldDirection,
) -> Vec<Panel> {
    let coord = |c: &Panel| match axis {
        FoldAxis::V => c.x,
        FoldAxis::H => c.y,
    };
    let moves = |c: &Panel| match which {
        FoldPart::First => coord(c) < p,
        FoldPart::Second => coord(c) >= p,
    };
    let range = |moving: bool| {
        panels
            .iter()
            .filter(|c| moves(c) == moving)
            .fold((i64::MIN, i64::MAX), |(t, b), c| (t.max(c.z), b.min(c.z)))
    };
    let (top_still, bottom_still) = range(false);
    let (top_moving, bottom_moving) = range(true);
    let mut out: Vec<Panel> = panels
        .iter()
        .map(|c| {
            if !moves(c) {
                return *c;
            }
            let mut m = *c;
            match axis {
                FoldAxis::V => m.x = 2 * p - 1 - m.x,
                FoldAxis::H => m.y = 2 * p - 1 - m.y,
            }
            m.flipped = !m.flipped;
            m.z = match direction {
                FoldDirection::Over => top_still + 1 + (top_moving - c.z),
                FoldDirection::Under => bottom_still - 1 - (c.z - bottom_moving),
            };
            m
        })
        .collect();
    let min_x = out.iter().map(|c| c.x).min().unwrap_or(0);
    let min_y = out.iter().map(|c| c.y).min().unwrap_or(0);
    for c in &mut out {
        c.x -= min_x;
        c.y -= min_y;
    }
    out
}

/// Whether the packet can still fold into the target: later folds move whole stacks, each
/// time reversing them and turning them over, so every stack must hold consecutive leaves,
/// in order from the top and with the target faces, or all reversed and all turned.
fn consistent(panels: &[Panel], target: &[(u32, bool)]) -> bool {
    // Per position: layer, target leaf, and whether the panel faces the other way than in the
    // target.
    type Stack = Vec<(i64, u32, bool)>;
    let mut stacks: BTreeMap<(i32, i32), Stack> = BTreeMap::new();
    for (i, c) in panels.iter().enumerate() {
        let (leaf, flipped) = target[i];
        stacks
            .entry((c.x, c.y))
            .or_default()
            .push((c.z, leaf, c.flipped != flipped));
    }
    stacks.values_mut().all(|stack| {
        stack.sort_by_key(|&(z, _, _)| std::cmp::Reverse(z));
        let turned = stack[0].2;
        stack.iter().all(|&(_, _, t)| t == turned)
            && stack.windows(2).all(|w| {
                if turned {
                    w[1].1 + 1 == w[0].1
                } else {
                    w[0].1 + 1 == w[1].1
                }
            })
    })
}

/// Searches fold sequences on the entry's sheet until the packet is one stack, each fold at a
/// boundary of the current packet, over or under, either part moving, keeping only packets
/// that can still give the catalog's leaves ([`consistent`]). A complete sequence is
/// simulated with each fold as spine fold, the last first; returns the first that gives the
/// catalog pagination.
fn search(entry: &Entry) -> Option<Vec<Fold>> {
    fn step(
        entry: &Entry,
        target: &[(u32, bool)],
        panels: &[Panel],
        folds: &mut Vec<Fold>,
    ) -> Option<Vec<Fold>> {
        let w = panels.iter().map(|c| c.x).max().unwrap_or(0) + 1;
        let h = panels.iter().map(|c| c.y).max().unwrap_or(0) + 1;
        if w == 1 && h == 1 {
            let n = u32::try_from(folds.len()).expect("few folds");
            for spine in (0..n).rev() {
                let s = scheme(entry.cols, entry.rows, folds.clone(), Some(spine));
                if simulate(&s, SpineSide::Left).is_ok_and(|layout| matches(&layout, entry)) {
                    return Some(folds.clone());
                }
            }
            return None;
        }
        for (axis, n) in [(FoldAxis::V, w), (FoldAxis::H, h)] {
            for k in 1..n {
                for which in [FoldPart::First, FoldPart::Second] {
                    for direction in [FoldDirection::Under, FoldDirection::Over] {
                        let next = fold_panels(panels, axis, k, which, direction);
                        if !consistent(&next, target) {
                            continue;
                        }
                        folds.push(Fold {
                            axis,
                            at: FoldPosition::Fraction {
                                value: f64::from(k) / f64::from(n),
                            },
                            direction,
                            which,
                        });
                        let hit = step(entry, target, &next, folds);
                        folds.pop();
                        if hit.is_some() {
                            return hit;
                        }
                    }
                }
            }
        }
        None
    }
    let target = target(entry)?;
    let to_i32 = |n: u32| i32::try_from(n).expect("small grid");
    let panels: Vec<Panel> = (0..entry.rows)
        .flat_map(|r| (0..entry.cols).map(move |c| (c, r)))
        .map(|(c, r)| Panel {
            x: to_i32(c),
            y: to_i32(r),
            z: 0,
            flipped: false,
        })
        .collect();
    if entry.cols * entry.rows == 1 {
        let s = scheme(1, 1, Vec::new(), None);
        return simulate(&s, SpineSide::Left)
            .is_ok_and(|layout| matches(&layout, entry))
            .then(Vec::new);
    }
    step(entry, &target, &panels, &mut Vec::new())
}

/// The catalog entries whose pagination the simulation of `scheme` gives, with the sheet laid
/// as the catalog draws it. Only then is the name right in an export: JDF gives the
/// orientation of a catalog scheme on the sheet relative to the catalog drawing.
fn catalog_matches<'a>(scheme: &FoldScheme, entries: &'a [Entry]) -> Vec<&'a str> {
    let Ok(layout) = simulate(scheme, SpineSide::Left) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter(|e| e.pages == scheme.pages && matches(&layout, e))
        .map(|e| e.id.as_str())
        .collect()
}

#[test]
fn every_catalog_entry_is_reachable_by_folds() {
    let entries = catalog();
    let mut missing = Vec::new();
    let mut found = BTreeMap::new();
    for entry in &entries {
        if UNSUPPORTED.contains(&entry.id.as_str()) {
            continue;
        }
        match search(entry) {
            Some(f) => {
                found.insert(entry.id.clone(), f.len());
            }
            None => missing.push(entry.id.clone()),
        }
    }
    assert!(
        missing.is_empty(),
        "no fold sequence gives the catalog pagination of {} entries: {missing:?} (found {})",
        missing.len(),
        found.len()
    );
}

#[test]
fn built_in_fold_schemes_carry_their_catalog_name() {
    let entries = catalog();
    let library = Library::builtin();
    let mut wrong = Vec::new();
    for asset in library.list(AssetKind::FoldScheme) {
        let Asset::FoldScheme(scheme) = &asset.doc else {
            continue;
        };
        let hits = catalog_matches(scheme, &entries);
        let ok = match &scheme.jdf_name {
            Some(name) => hits.contains(&name.as_str()),
            // Without a name the simulation must not single out one entry.
            None => hits.len() != 1,
        };
        if !ok {
            wrong.push(format!(
                "{}: jdf_name {:?}, simulation matches {hits:?}",
                scheme.id, scheme.jdf_name
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
