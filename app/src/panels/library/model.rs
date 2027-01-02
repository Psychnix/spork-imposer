// SPDX-License-Identifier: GPL-3.0-or-later

//! What the Bibliothek panel decides without drawing (`docs/specs/ui/panels-core.md` 7): which
//! entries a tab shows and in which order, the id of a copy, what applying an asset changes, and
//! the fields of the editor.

use crate::texts::Texts;
use serde_json::{Map, Value, json};
use spork_model::common::{EntityPath, PropertyPath};
use spork_model::{Asset, AssetId, AssetKind, AssetRef, LayoutId, PartId, ProductId};
use spork_session::{AssetInfo, Command, DocId, Label, LibraryLayer, Request};

/// The tabs in their order; `None` is the template gallery.
pub const TABS: [Option<AssetKind>; 8] = [
    None,
    Some(AssetKind::Press),
    Some(AssetKind::Paper),
    Some(AssetKind::SheetFormat),
    Some(AssetKind::FoldScheme),
    Some(AssetKind::MarkDef),
    Some(AssetKind::MarkSet),
    Some(AssetKind::OutputProfile),
];

/// The Fluent key of the title of a tab.
#[must_use]
pub fn tab_key(tab: Option<AssetKind>) -> &'static str {
    match tab {
        None => "panel-library-tab-templates",
        Some(AssetKind::Press) => "panel-library-tab-presses",
        Some(AssetKind::Paper) => "panel-library-tab-papers",
        Some(AssetKind::SheetFormat) => "panel-library-tab-sheet-formats",
        Some(AssetKind::FoldScheme) => "panel-library-tab-fold-schemes",
        Some(AssetKind::MarkDef) => "panel-library-tab-marks",
        Some(AssetKind::MarkSet) => "panel-library-tab-mark-sets",
        Some(AssetKind::OutputProfile) => "panel-library-tab-output-profiles",
    }
}

/// The Fluent key of the name of one asset of a kind (the "Art" of the accessible name).
#[must_use]
pub fn kind_key(kind: AssetKind) -> &'static str {
    match kind {
        AssetKind::Press => "panel-library-kind-press",
        AssetKind::Paper => "panel-library-kind-paper",
        AssetKind::SheetFormat => "panel-library-kind-sheet-format",
        AssetKind::FoldScheme => "panel-library-kind-fold-scheme",
        AssetKind::MarkDef => "panel-library-kind-mark",
        AssetKind::MarkSet => "panel-library-kind-mark-set",
        AssetKind::OutputProfile => "panel-library-kind-output-profile",
    }
}

/// The Fluent key of the name of a layer; a team folder takes its position as `n`.
#[must_use]
pub fn layer_key(layer: LibraryLayer) -> &'static str {
    match layer {
        LibraryLayer::Builtin => "panel-library-layer-builtin",
        LibraryLayer::Team(_) => "panel-library-layer-team",
        LibraryLayer::User => "panel-library-layer-user",
    }
}

/// Which layers the list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LayerFilter {
    /// Every layer.
    #[default]
    All,
    /// The assets shipped with the program.
    Builtin,
    /// The team folders.
    Team,
    /// The user's folder.
    User,
}

impl LayerFilter {
    /// The choices in the order of the list.
    pub const ALL: [Self; 4] = [Self::All, Self::Builtin, Self::Team, Self::User];

    /// The Fluent key of the choice.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::All => "panel-library-layer-all",
            Self::Builtin => "panel-library-layer-builtin",
            Self::Team => "panel-library-layer-teams",
            Self::User => "panel-library-layer-user",
        }
    }

    /// Whether an asset of `layer` passes.
    #[must_use]
    pub fn admits(self, layer: LibraryLayer) -> bool {
        match self {
            Self::All => true,
            Self::Builtin => layer == LibraryLayer::Builtin,
            Self::Team => matches!(layer, LibraryLayer::Team(_)),
            Self::User => layer == LibraryLayer::User,
        }
    }
}

/// What the head of the panel narrows the list to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// Text in the id or the name, case ignored.
    pub query: String,
    /// Layers.
    pub layer: LayerFilter,
    /// Only the favourites.
    pub favourites: bool,
}

/// The name of the entry as the interface shows it: a built-in one in the interface language.
#[must_use]
pub fn shown_name(texts: &Texts, item: &AssetInfo) -> String {
    texts.library_name(item.layer, item.reference.id.as_str(), &item.name)
}

/// Whether the asset is a favourite (in any of its layers).
#[must_use]
pub fn is_favourite(favourites: &[AssetRef], reference: &AssetRef) -> bool {
    favourites.contains(reference)
}

/// The entries of a tab that pass the filter: the favourites first, then the others, each in the
/// order of `list_assets` (7.3).
#[must_use]
pub fn entries<'a>(
    items: &'a [AssetInfo],
    favourites: &[AssetRef],
    filter: &Filter,
    texts: &Texts,
) -> Vec<&'a AssetInfo> {
    let query = filter.query.trim().to_lowercase();
    let passing: Vec<&AssetInfo> = items
        .iter()
        .filter(|item| filter.layer.admits(item.layer))
        .filter(|item| {
            query.is_empty()
                || item.reference.id.as_str().to_lowercase().contains(&query)
                || item.name.to_lowercase().contains(&query)
                || shown_name(texts, item).to_lowercase().contains(&query)
        })
        .filter(|item| !filter.favourites || is_favourite(favourites, &item.reference))
        .collect();
    let (mut first, rest): (Vec<_>, Vec<_>) = passing
        .into_iter()
        .partition(|item| is_favourite(favourites, &item.reference));
    first.extend(rest);
    first
}

/// The list of favourites with `reference` added (at the end) or taken out.
#[must_use]
pub fn toggle_favourite(favourites: &[AssetRef], reference: &AssetRef) -> Vec<AssetRef> {
    if favourites.contains(reference) {
        favourites
            .iter()
            .filter(|r| *r != reference)
            .cloned()
            .collect()
    } else {
        let mut list = favourites.to_vec();
        list.push(reference.clone());
        list
    }
}

/// The longest id the library takes.
const MAX_ID: usize = 128;

/// The id of a copy of `id`: `<id>-kopie`, then `<id>-kopie-2` and on, the first that no asset of
/// `taken` (the list of the kind in every layer) has (7.6). A long id is cut so that the copy
/// stays a valid id.
#[must_use]
pub fn copy_id(id: &AssetId, taken: &[AssetInfo]) -> AssetId {
    let used = |candidate: &str| {
        taken
            .iter()
            .any(|item| item.reference.id.as_str() == candidate)
    };
    let mut n = 1u32;
    loop {
        let suffix = if n == 1 {
            "-kopie".to_owned()
        } else {
            format!("-kopie-{n}")
        };
        let mut base = id.as_str().to_owned();
        base.truncate(MAX_ID.saturating_sub(suffix.len()));
        let candidate = format!("{base}{suffix}");
        if !used(&candidate)
            && let Ok(id) = AssetId::new(&candidate)
        {
            return id;
        }
        n += 1;
    }
}

/// The asset as JSON: one key, the kind, with the fields under it.
fn tagged(asset: &Asset) -> Option<(String, Map<String, Value>)> {
    match serde_json::to_value(asset).ok()? {
        Value::Object(outer) => {
            let (kind, inner) = outer.into_iter().next()?;
            match inner {
                Value::Object(fields) => Some((kind, fields)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The asset back from its kind and fields; the text of the error when the fields do not make
/// an asset.
fn untagged(kind: String, fields: Map<String, Value>) -> Result<Asset, String> {
    let mut outer = Map::new();
    outer.insert(kind, Value::Object(fields));
    serde_json::from_value(Value::Object(outer)).map_err(|e| e.to_string())
}

/// A copy of `asset` with another id and name.
#[must_use]
pub fn renamed(asset: &Asset, id: &AssetId, name: &str) -> Option<Asset> {
    let (kind, mut fields) = tagged(asset)?;
    fields.insert("id".into(), Value::String(id.as_str().to_owned()));
    fields.insert("name".into(), Value::String(name.to_owned()));
    untagged(kind, fields).ok()
}

/// A field of an asset in the editor.
#[derive(Clone, Debug, PartialEq)]
pub enum Field {
    /// A text, also a length with its unit (`"12mm"`).
    Text(String),
    /// A number.
    Number(f64),
    /// Yes or no.
    Switch(bool),
    /// A list or a group of values: shown, not edited here.
    Fixed(String),
}

/// The fields of an asset in the order of its type, without the id (it names the file and stays).
#[must_use]
pub fn fields(asset: &Asset) -> Vec<(String, Field)> {
    let Some((_, map)) = tagged(asset) else {
        return Vec::new();
    };
    map.into_iter()
        .filter(|(key, _)| key != "id")
        .map(|(key, value)| {
            let field = match value {
                Value::String(text) => Field::Text(text),
                Value::Number(n) => Field::Number(n.as_f64().unwrap_or_default()),
                Value::Bool(b) => Field::Switch(b),
                other => Field::Fixed(other.to_string()),
            };
            (key, field)
        })
        .collect()
}

/// `asset` with the edited fields; the text of the error when they do not make an asset of its
/// type (a length without a unit, a number where a text belongs).
pub fn edited(asset: &Asset, values: &[(String, Field)]) -> Result<Asset, String> {
    let (kind, mut map) = tagged(asset).ok_or_else(String::new)?;
    for (key, field) in values {
        let value = match field {
            Field::Text(text) => Value::String(text.clone()),
            Field::Number(n) => number(*n),
            Field::Switch(b) => Value::Bool(*b),
            Field::Fixed(_) => continue,
        };
        map.insert(key.clone(), value);
    }
    untagged(kind, map)
}

/// A number of the editor as JSON: a whole number as an integer, so that it fits a field of
/// whole numbers (`units: u32`) as well as one of decimals; else the decimal.
fn number(n: f64) -> Value {
    /// Whole numbers up to here are exact in an `f64`.
    const EXACT: f64 = 9_007_199_254_740_992.0;
    if n.fract() == 0.0 && n.abs() <= EXACT {
        // Exact: a whole number within ±2^53.
        #[allow(clippy::cast_possible_truncation)]
        let whole = n as i64;
        json!(whole)
    } else {
        json!(n)
    }
}

/// Where an asset is applied: the active layout and what is selected (7.4).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Target {
    /// The active layout.
    pub layout: Option<LayoutId>,
    /// The active layout makes folded signatures.
    pub signature: bool,
    /// The selected part.
    pub part: Option<PartId>,
    /// The selected product, when it is a folded product.
    pub folded: Option<ProductId>,
    /// The selected product or the active layout is still loading: whether a fold scheme goes to
    /// a folded product or a signature layout is not known yet.
    pub unknown: bool,
    /// The mark sets of the job and the revision they were read at.
    pub mark_sets: Option<(Vec<AssetId>, u64)>,
}

/// What applying an asset comes to.
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    /// These commands, each with the revision it depends on.
    Commands(Vec<(Command, Option<u64>)>),
    /// Nothing changes: the job has it already.
    Nothing,
    /// The asset does not fit what is shown or selected: "Hier nicht anwendbar".
    NotHere,
    /// The data the plan needs is not there yet (the list of mark sets of the job, the selected
    /// product or the active layout for a fold scheme).
    Waiting,
    /// A mark is placed by dragging it onto the sheet.
    DragOnly,
}

fn set(target: EntityPath, pointer: &str, value: Value) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target,
            pointer: pointer.to_owned(),
        },
        value,
    }
}

fn value_of(value: &impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// The commands that apply `asset` to `target` (the table of 7.4).
#[must_use]
pub fn plan(asset: &Asset, target: &Target) -> Plan {
    let layout = target.layout.map(|id| EntityPath::Layout { id });
    let id = value_of(&asset.asset_ref().id);
    let commands = match asset {
        Asset::Press(press) => {
            let Some(layout) = layout else {
                return Plan::NotHere;
            };
            vec![
                set(layout.clone(), "/sheet/press", id),
                set(layout.clone(), "/sheet/gripper", value_of(&press.gripper)),
                set(layout, "/sheet/plate", value_of(&press.plate)),
            ]
        }
        Asset::Paper(paper) => {
            if let Some(part) = target.part {
                vec![set(EntityPath::Part { id: part }, "/paper", id)]
            } else if let Some(layout) = layout {
                vec![
                    set(layout.clone(), "/sheet/paper", id),
                    set(layout, "/sheet/grain", value_of(&paper.grain)),
                ]
            } else {
                return Plan::NotHere;
            }
        }
        Asset::SheetFormat(format) => {
            let Some(layout) = layout else {
                return Plan::NotHere;
            };
            vec![set(
                layout,
                "/sheet/sheet_size",
                json!({ "kind": "fixed", "size": value_of(&format.size) }),
            )]
        }
        Asset::FoldScheme(_) => {
            if let Some(product) = target.folded {
                vec![set(EntityPath::Product { id: product }, "/kind/fold", id)]
            } else if target.unknown {
                return Plan::Waiting;
            } else if let (Some(layout), true) = (layout, target.signature) {
                vec![set(layout, "/generator/scheme", id)]
            } else {
                return Plan::NotHere;
            }
        }
        Asset::MarkDef(_) => return Plan::DragOnly,
        Asset::MarkSet(set_) => {
            let Some((sets, revision)) = &target.mark_sets else {
                return Plan::Waiting;
            };
            if sets.contains(&set_.id) {
                return Plan::Nothing;
            }
            let mut list = sets.clone();
            list.push(set_.id.clone());
            return Plan::Commands(vec![(
                set(EntityPath::Job, "/mark_sets", value_of(&list)),
                Some(*revision),
            )]);
        }
        // A profile brings its settings, not only its name: the job's output (naming the profile)
        // and exports, as an export with this profile would use them.
        Asset::OutputProfile(profile) => {
            let mut output = profile.output.clone();
            output.profile = Some(profile.id.clone());
            vec![
                set(EntityPath::Job, "/output", value_of(&output)),
                set(EntityPath::Job, "/exports", value_of(&profile.exports)),
            ]
        }
    };
    Plan::Commands(commands.into_iter().map(|c| (c, None)).collect())
}

/// The requests of an application: one transaction `history-apply-asset { name }` (7.4).
#[must_use]
pub fn chain(doc: DocId, name: &str, commands: Vec<(Command, Option<u64>)>) -> Vec<Request> {
    let mut label = Label::new("history-apply-asset");
    label.args.insert("name".into(), name.to_owned());
    let mut requests = vec![Request::BeginTx {
        doc,
        label: Some(label),
        if_revision: None,
    }];
    requests.extend(
        commands
            .into_iter()
            .map(|(command, if_revision)| Request::Dispatch {
                doc,
                command,
                if_revision,
            }),
    );
    requests.push(Request::CommitTx { doc });
    requests
}

/// The asset that takes effect once the entry `item` is deleted: the next one with the same id
/// in the list, which `list_assets` sorts from the highest layer down.
#[must_use]
pub fn revealed<'a>(items: &'a [AssetInfo], item: &AssetInfo) -> Option<&'a AssetInfo> {
    let at = items.iter().position(|i| i == item)?;
    items[at + 1..]
        .iter()
        .find(|i| i.reference == item.reference)
}

/// The accessible name of an entry: "<Name>, <Art>, <Ebene>, Favorit, verdeckt" (7.7).
#[must_use]
pub fn access_name(
    name: &str,
    kind: &str,
    layer: &str,
    favourite: Option<&str>,
    hidden: Option<&str>,
) -> String {
    let mut parts = vec![name, kind, layer];
    parts.extend(favourite);
    parts.extend(hidden);
    parts.join(", ")
}

#[cfg(test)]
#[path = "model/tests.rs"]
mod tests;
