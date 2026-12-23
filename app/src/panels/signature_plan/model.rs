// SPDX-License-Identifier: GPL-3.0-or-later

//! What the panel "Signaturplan" shows and sends (`docs/specs/ui/panels-domain.md` 6), without
//! drawing: the rows of the table per part, the spines, the positions of blank pages and the
//! requests of the actions.

use serde_json::{Value, json};
use spork_model::imposed::{SheetKey, SigInfo, SpineInfo};
use spork_model::layout::{BlankPlacement, Generator, Layout, SignaturePlan};
use spork_model::{AssetId, EntityPath, Job, LayoutId, PageId, PartId, ProductId, PropertyPath};
use spork_session::{Command, DocId, Label, Request};

/// The history text of the plan and the blank pages.
pub const LABEL: &str = "history-edit-signature-plan";

/// A row of the table: one signature.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Its number in the part, from 1.
    pub number: u32,
    /// The sheet it is printed on.
    pub sheet: SheetKey,
    /// The fold scheme.
    pub scheme: Option<AssetId>,
    /// The first and the last page number it holds (numbers in the part, from 1); `None` when it
    /// holds only blank pages.
    pub pages: Option<(u32, u32)>,
    /// How many blank pages were added to it.
    pub blanks: usize,
    /// It is smaller than the largest signature of the part.
    pub small: bool,
    /// Creep shift of the outermost and the innermost leaf, in points.
    pub creep: [f64; 2],
}

/// The signatures of a part.
#[derive(Clone, Debug, PartialEq)]
pub struct PartRows {
    /// The part.
    pub part: PartId,
    /// Its name.
    pub name: String,
    /// The signatures in binding order.
    pub rows: Vec<Row>,
}

/// The signatures of the parts of `layout`, part by part in the order they first appear.
#[must_use]
pub fn rows(signatures: &[SigInfo], job: &Job, layout: LayoutId) -> Vec<PartRows> {
    let mut out: Vec<PartRows> = Vec::new();
    for sig in signatures.iter().filter(|s| s.sheet.layout == layout) {
        let at = match out.iter().position(|p| p.part == sig.part) {
            Some(at) => at,
            None => {
                let name = job
                    .part(sig.part)
                    .map(|(_, part)| part.name.clone())
                    .unwrap_or_default();
                out.push(PartRows {
                    part: sig.part,
                    name,
                    rows: Vec::new(),
                });
                out.len() - 1
            }
        };
        let numbers = job.part(sig.part).map(|(_, part)| &part.pages);
        let number = |id: &PageId| {
            numbers
                .and_then(|pages| pages.iter().position(|p| p == id))
                .and_then(|i| u32::try_from(i + 1).ok())
        };
        let held: Vec<u32> = sig.pages.iter().flatten().filter_map(number).collect();
        out[at].rows.push(Row {
            number: sig.index + 1,
            sheet: sig.sheet,
            scheme: sig.fold_scheme.clone(),
            pages: held.iter().min().copied().zip(held.iter().max().copied()),
            blanks: sig.pages.iter().filter(|p| p.is_none()).count(),
            small: false,
            creep: sig.creep_range,
        });
    }
    for part in &mut out {
        let largest = signatures
            .iter()
            .filter(|s| s.part == part.part && s.sheet.layout == layout)
            .map(|s| s.pages.len())
            .max()
            .unwrap_or(0);
        let sizes: Vec<usize> = signatures
            .iter()
            .filter(|s| s.part == part.part && s.sheet.layout == layout)
            .map(|s| s.pages.len())
            .collect();
        for (row, size) in part.rows.iter_mut().zip(sizes) {
            row.small = size < largest;
        }
    }
    out
}

/// The spines of the products that have a part on `layout`. A layout without a list of parts
/// takes every part of the job, as the engine does.
#[must_use]
pub fn spines<'a>(spines: &'a [SpineInfo], job: &Job, layout: &Layout) -> Vec<&'a SpineInfo> {
    let products: Vec<ProductId> = job
        .products
        .iter()
        .filter(|p| {
            layout.parts.is_empty() || p.parts.iter().any(|part| layout.parts.contains(&part.id))
        })
        .map(|p| p.id)
        .collect();
    spines
        .iter()
        .filter(|s| products.contains(&s.product))
        .collect()
}

/// The page numbers of a list of blank positions ("4, 8"): whole numbers from 1, apart by commas,
/// semicolons or spaces. `None` for anything else, and for an empty list.
#[must_use]
pub fn positions(text: &str) -> Option<Vec<u32>> {
    let numbers: Option<Vec<u32>> = text
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<u32>().ok().filter(|n| *n >= 1))
        .collect();
    numbers.filter(|n| !n.is_empty())
}

/// The list of blank positions as the field shows it.
#[must_use]
pub fn positions_text(positions: &[u32]) -> String {
    positions
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The fields of the signature generator of a layout.
#[derive(Clone, Copy, Debug)]
pub struct Plan<'a> {
    /// The scheme of the layout.
    pub scheme: &'a AssetId,
    /// The plan.
    pub plan: &'a SignaturePlan,
    /// The blank pages.
    pub blanks: &'a BlankPlacement,
    /// Gathering or inserting.
    pub collect: spork_model::layout::Collect,
    /// Sheets per section.
    pub sheets_per_section: spork_model::common::Count,
}

/// The plan of `layout`; `None` when it is no signature layout.
#[must_use]
pub fn plan_of(layout: &Layout) -> Option<Plan<'_>> {
    match &layout.generator {
        Generator::Signature {
            scheme,
            signature_plan,
            blanks,
            collect,
            sheets_per_section,
            ..
        } => Some(Plan {
            scheme,
            plan: signature_plan,
            blanks,
            collect: *collect,
            sheets_per_section: *sheets_per_section,
        }),
        _ => None,
    }
}

// --- requests ---------------------------------------------------------------------------------

fn set(layout: LayoutId, pointer: &str, value: Value) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target: EntityPath::Layout { id: layout },
            pointer: pointer.to_owned(),
        },
        value,
    }
}

/// One change as a step with the history text of the plan, guarded by `revision`.
fn step(doc: DocId, command: Command, revision: u64) -> Vec<Request> {
    vec![
        Request::BeginTx {
            doc,
            label: Some(Label::new(LABEL)),
            if_revision: Some(revision),
        },
        Request::Dispatch {
            doc,
            command,
            if_revision: None,
        },
        Request::CommitTx { doc },
    ]
}

/// "Fest": the schemes of the table in order, so that the result stays the same.
#[must_use]
pub fn to_manual(doc: DocId, layout: LayoutId, schemes: &[AssetId], revision: u64) -> Vec<Request> {
    let value = json!({ "kind": "manual", "schemes": schemes });
    step(
        doc,
        set(layout, "/generator/signature_plan", value),
        revision,
    )
}

/// "Automatisch": no further schemes, small signatures where the engine puts them, the standard
/// weights.
#[must_use]
pub fn to_auto(doc: DocId, layout: LayoutId, revision: u64) -> Vec<Request> {
    let weights = spork_model::layout::PlanWeights::default();
    let value = json!({
        "kind": "auto",
        "schemes": [],
        "small": "auto",
        "weights": weights,
    });
    step(
        doc,
        set(layout, "/generator/signature_plan", value),
        revision,
    )
}

/// A field of the plan changed: the whole plan is written.
#[must_use]
pub fn set_plan(doc: DocId, layout: LayoutId, plan: &SignaturePlan, revision: u64) -> Vec<Request> {
    let value = serde_json::to_value(plan).unwrap_or(Value::Null);
    step(
        doc,
        set(layout, "/generator/signature_plan", value),
        revision,
    )
}

/// The blank pages changed: the whole object is written.
#[must_use]
pub fn set_blanks(
    doc: DocId,
    layout: LayoutId,
    blanks: &BlankPlacement,
    revision: u64,
) -> Vec<Request> {
    let value = serde_json::to_value(blanks).unwrap_or(Value::Null);
    step(doc, set(layout, "/generator/blanks", value), revision)
}

/// Gathering, sheets per section: one command with the standard text.
#[must_use]
pub fn set_field(doc: DocId, layout: LayoutId, pointer: &str, value: Value) -> Request {
    Request::Dispatch {
        doc,
        command: set(layout, pointer, value),
        if_revision: None,
    }
}

/// The schemes of the table in order, for "Fest".
#[must_use]
pub fn table_schemes(parts: &[PartRows], fallback: &AssetId) -> Vec<AssetId> {
    parts
        .iter()
        .flat_map(|p| p.rows.iter())
        .map(|row| row.scheme.clone().unwrap_or_else(|| fallback.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_take_numbers_apart_by_commas() {
        assert_eq!(positions("4, 8"), Some(vec![4, 8]));
        assert_eq!(positions("4;8 12"), Some(vec![4, 8, 12]));
        assert_eq!(positions("4, x"), None);
        assert_eq!(positions("0"), None);
        assert_eq!(positions("  "), None);
        assert_eq!(positions_text(&[4, 8]), "4, 8");
    }

    #[test]
    fn auto_sends_the_standard_plan() {
        let layout = LayoutId(uuid::Uuid::from_u128(100));
        let requests = to_auto(DocId(1), layout, 3);
        let Request::Dispatch {
            command: Command::SetProperty { value, .. },
            ..
        } = &requests[1]
        else {
            panic!("a set_property");
        };
        assert_eq!(
            value,
            &json!({
                "kind": "auto",
                "schemes": [],
                "small": "auto",
                "weights": { "blanks": 4, "forms": 2, "signatures": 1, "small": 1 },
            })
        );
        let plan: SignaturePlan = serde_json::from_value(value.clone()).expect("a plan");
        assert_eq!(plan, SignaturePlan::default());
    }
}
