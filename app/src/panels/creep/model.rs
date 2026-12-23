// SPDX-License-Identifier: GPL-3.0-or-later

//! What the panel "Bundzuwachs" shows and sends (`docs/specs/ui/panels-domain.md` 7), without
//! drawing: the requests of the actions, the list of values per depth, the paper of the layout
//! and the outer and inner shift of each signature (the interim table until `creep_details`).

use serde_json::Value;
use spork_geom::Length;
use spork_model::imposed::SigInfo;
use spork_model::layout::{CreepAmount, CreepMethod, Layout};
use spork_model::{AssetId, EntityPath, Job, PropertyPath};
use spork_session::{Command, DocId, Label, Request};

/// The history text of method, kind of amount and table values.
pub const LABEL: &str = "history-edit-creep";

fn set(layout: &Layout, pointer: &str, value: Value) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target: EntityPath::Layout { id: layout.id },
            pointer: pointer.to_owned(),
        },
        value,
    }
}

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

/// Method and zero leaf: the whole object.
#[must_use]
pub fn set_method(
    doc: DocId,
    layout: &Layout,
    method: &CreepMethod,
    revision: u64,
) -> Vec<Request> {
    let value = serde_json::to_value(method).unwrap_or(Value::Null);
    step(doc, set(layout, "/creep/method", value), revision)
}

/// The kind of the amount: the whole object.
#[must_use]
pub fn set_amount(
    doc: DocId,
    layout: &Layout,
    amount: &CreepAmount,
    revision: u64,
) -> Vec<Request> {
    let value = serde_json::to_value(amount).unwrap_or(Value::Null);
    step(doc, set(layout, "/creep/amount", value), revision)
}

/// A value of the table: the whole list.
#[must_use]
pub fn set_per_leaf(
    doc: DocId,
    layout: &Layout,
    per_leaf: &[Length],
    revision: u64,
) -> Vec<Request> {
    let value = serde_json::to_value(per_leaf).unwrap_or(Value::Null);
    step(doc, set(layout, "/creep/amount/per_leaf", value), revision)
}

/// Factor or model of `from_paper`: one command with the standard text.
#[must_use]
pub fn set_field(doc: DocId, layout: &Layout, pointer: &str, value: Value) -> Request {
    Request::Dispatch {
        doc,
        command: set(layout, pointer, value),
        if_revision: None,
    }
}

/// The list with `value` at `depth` (from 1, from the outside). A depth beyond the end fills the
/// depths between with the last value (deeper leaves take the last one anyway).
#[must_use]
pub fn with_value(per_leaf: &[Length], depth: usize, value: Length) -> Vec<Length> {
    let mut next = per_leaf.to_vec();
    let at = depth.saturating_sub(1);
    let fill = next.last().copied().unwrap_or(value);
    while next.len() < at {
        next.push(fill);
    }
    if at < next.len() {
        next[at] = value;
    } else {
        next.push(value);
    }
    next
}

/// The paper of the layout: of its sheet, else of its first part that names one. A layout
/// without a list of parts takes every part of the job, as the engine does.
#[must_use]
pub fn paper_of(job: &Job, layout: &Layout) -> Option<AssetId> {
    layout.sheet.paper.clone().or_else(|| {
        if layout.parts.is_empty() {
            job.products
                .iter()
                .flat_map(|p| p.parts.iter())
                .find_map(|part| part.paper.clone())
        } else {
            layout
                .parts
                .iter()
                .find_map(|id| job.part(*id).and_then(|(_, part)| part.paper.clone()))
        }
    })
}

/// A row of the interim table: the outer and inner shift of a signature (`creep_range`).
#[derive(Clone, Debug, PartialEq)]
pub struct RangeRow {
    /// The name of the part.
    pub part: String,
    /// The number of the signature in its part, from 1.
    pub number: u32,
    /// The number of the sheet, from 1.
    pub sheet: u32,
    /// Shift of the outermost leaf, in points.
    pub outside: f64,
    /// Shift of the innermost leaf, in points.
    pub inside: f64,
}

/// The signatures of `layout` with their outer and inner shift.
#[must_use]
pub fn range_rows(signatures: &[SigInfo], job: &Job, layout: &Layout) -> Vec<RangeRow> {
    signatures
        .iter()
        .filter(|s| s.sheet.layout == layout.id)
        .map(|s| RangeRow {
            part: job
                .part(s.part)
                .map(|(_, part)| part.name.clone())
                .unwrap_or_default(),
            number: s.index + 1,
            sheet: s.sheet.index + 1,
            outside: s.creep_range[0],
            inside: s.creep_range[1],
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_beyond_the_end_fills_with_the_last() {
        let list = [Length::mm(0.1), Length::mm(0.2)];
        assert_eq!(
            with_value(&list, 4, Length::mm(0.5)),
            vec![
                Length::mm(0.1),
                Length::mm(0.2),
                Length::mm(0.2),
                Length::mm(0.5)
            ]
        );
        assert_eq!(
            with_value(&list, 1, Length::mm(0.3)),
            vec![Length::mm(0.3), Length::mm(0.2)]
        );
        assert_eq!(with_value(&[], 1, Length::mm(0.3)), vec![Length::mm(0.3)]);
    }
}
