// SPDX-License-Identifier: GPL-3.0-or-later

//! Library assets (plan 4.7) and their snapshots in the job.

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use spork_expr::PageRange;
use spork_geom::{Insets, Length, Size};

use crate::common::{AssetId, Grain, PartId, PropertyPath};
use crate::job::{Job, ProductKind};
use crate::layout::{DuplexOffset, Generator, PlateSetup, SignaturePlan};
use crate::marks::{FoldScheme, MarkDef, MarkDefRef, MarkKind};
use crate::output::{ExportSettings, OutputSettings};

/// Version of the library asset format written by this build.
pub const ASSET_SCHEMA_VERSION: u32 = 1;

/// A printing press.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Press {
    /// Id.
    pub id: AssetId,
    /// Name.
    pub name: String,
    /// Manufacturer.
    #[serde(default)]
    pub manufacturer: String,
    /// Offset, digital or wide format.
    pub kind: PressKind,
    /// Smallest sheet.
    pub min_sheet: Size<Length>,
    /// Largest sheet.
    pub max_sheet: Size<Length>,
    /// Plate (offset).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plate: Option<PlateSetup>,
    /// Gripper margin.
    #[serde(default)]
    pub gripper: Length,
    /// Margins the press cannot print.
    #[serde(default)]
    pub non_printable: Insets<Length>,
    /// Prints both sides in one pass.
    #[serde(default)]
    pub perfector: bool,
    /// Printing units.
    #[serde(default = "four")]
    pub units: u32,
    /// Ink zones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ink_zones: Option<InkZones>,
    /// Default duplex registration correction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back_registration: Option<DuplexOffset>,
    /// How the sheet turns for duplex.
    #[serde(default)]
    pub duplex_turn: DuplexTurn,
    /// Costs for planning.
    #[serde(default)]
    pub costs: PressCosts,
    /// Spoilage.
    #[serde(default)]
    pub waste: Waste,
}

fn four() -> u32 {
    4
}

/// Kind of press.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PressKind {
    /// Sheet-fed offset.
    #[default]
    Offset,
    /// Digital (toner, inkjet).
    Digital,
    /// Wide format.
    WideFormat,
}

/// Ink zones of an offset press.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InkZones {
    /// Number of zones.
    pub count: u32,
    /// Width of one zone.
    pub width: Length,
}

/// How the sheet turns in duplex printing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DuplexTurn {
    /// Over the long edge.
    #[default]
    LongEdge,
    /// Over the short edge.
    ShortEdge,
}

/// Costs of a press; all optional for normalized scores.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PressCosts {
    /// Make-ready per form.
    pub setup_per_form: f64,
    /// Per plate.
    pub per_plate: f64,
    /// Per impression or click.
    pub per_impression: f64,
}

/// Spoilage: fixed sheets plus a percentage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Waste {
    /// Fixed sheets.
    pub fixed: u32,
    /// Percent of the run.
    pub percent: f64,
}

/// A paper.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Paper {
    /// Id.
    pub id: AssetId,
    /// Name.
    pub name: String,
    /// Sheet size, if a sheet paper.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Size<Length>>,
    /// Grain direction.
    #[serde(default)]
    pub grain: Grain,
    /// Grammage in g/m².
    pub weight_gsm: f64,
    /// Thickness, for creep and spine width.
    pub thickness: PaperThickness,
    /// Coating.
    #[serde(default)]
    pub coating: Coating,
    /// Price per 1000 sheets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_per_1000: Option<f64>,
}

/// Thickness of a paper.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PaperThickness {
    /// Measured thickness in micrometres.
    Micrometers {
        /// Thickness in µm.
        um: f64,
    },
    /// Volume factor (thickness in µm = grammage × volume).
    Volume {
        /// Volume, e.g. 1.0 for coated, 1.3 for uncoated paper.
        factor: f64,
    },
}

impl PaperThickness {
    /// Thickness of one leaf in points.
    #[must_use]
    pub fn leaf_pt(self, weight_gsm: f64) -> f64 {
        let um = match self {
            Self::Micrometers { um } => um,
            Self::Volume { factor } => weight_gsm * factor,
        };
        Length::mm(um / 1000.0).to_pt()
    }
}

/// Coating of a paper.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Coating {
    /// Coated.
    #[default]
    Coated,
    /// Uncoated.
    Uncoated,
}

/// A named sheet size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SheetFormat {
    /// Id.
    pub id: AssetId,
    /// Name.
    pub name: String,
    /// Size, short side first.
    pub size: Size<Length>,
}

/// A set of marks applied together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkSet {
    /// Id.
    pub id: AssetId,
    /// Name.
    pub name: String,
    /// The marks.
    pub marks: Vec<MarkDefRef>,
}

/// Output settings saved under a name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutputProfile {
    /// Id.
    pub id: AssetId,
    /// Name.
    pub name: String,
    /// PDF output.
    #[serde(default)]
    pub output: OutputSettings,
    /// Further exports.
    #[serde(default)]
    pub exports: ExportSettings,
}

/// A job template: a job without sources, with parameters and input mapping.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JobTemplate {
    /// Version of the template format.
    pub schema_version: u32,
    /// Id.
    pub id: AssetId,
    /// Name.
    pub name: String,
    /// The job; its sources and pages are empty.
    pub job: Job,
    /// Values filled in when the template is applied.
    #[serde(default)]
    pub parameters: Vec<TemplateParameter>,
    /// How incoming files and pages are distributed to parts.
    #[serde(default)]
    pub input_mapping: InputMapping,
    /// Let automatic planning choose sheet and scheme within the template's limits.
    #[serde(default)]
    pub auto_layout: bool,
    /// Preview image, PNG as base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_png: Option<String>,
}

/// A template parameter, bound to one or more fields.
///
/// Values apply in this order of precedence: CLI `--set`, sidecar file, file name variables,
/// default of the template.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TemplateParameter {
    /// Name for `--set name=value` and sidecar files.
    #[schemars(regex(pattern = r"^[a-z][a-z0-9_]*$"))]
    pub name: String,
    /// Label in the user interface.
    pub label: String,
    /// Kind of value.
    pub kind: ParamKind,
    /// Default value.
    pub default: serde_json::Value,
    /// Lowest value (numbers and lengths).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<serde_json::Value>,
    /// Highest value (numbers and lengths).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<serde_json::Value>,
    /// Allowed values (choices).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<serde_json::Value>,
    /// Fields that receive the value.
    pub bindings: Vec<PropertyPath>,
}

/// Kind of a template parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ParamKind {
    /// A length such as `"3mm"`.
    Length,
    /// A number.
    Number,
    /// A whole number.
    Integer,
    /// Text.
    Text,
    /// True or false.
    Bool,
    /// One of `choices`.
    Choice,
    /// A library asset id.
    Asset,
}

/// Rules that distribute incoming files and pages to parts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InputMapping {
    /// Rules in order; the first match wins. Without a match a page goes to the first part.
    #[serde(default)]
    pub rules: Vec<InputRule>,
}

/// One input rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InputRule {
    /// Target part.
    pub part: PartId,
    /// What the rule matches.
    pub matcher: InputMatcher,
}

/// What an input rule matches.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum InputMatcher {
    /// File name pattern with `*` and `?`, e.g. `"*_cover.pdf"` (ASCII case ignored).
    FilePattern {
        /// The pattern.
        pattern: String,
    },
    /// Pages by range expression over all incoming pages, e.g. `"1-2, (n-1)-n"`.
    PageRange {
        /// The range.
        range: PageRange,
    },
    /// Pages of a trimmed size.
    PageSize {
        /// Size.
        size: Size<Length>,
        /// Allowed difference per side.
        tolerance: Length,
    },
}

/// Copies of the library assets a job uses (plan 4.7), in id order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct LibrarySnapshots {
    /// Presses.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub presses: BTreeMap<AssetId, Press>,
    /// Papers.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub papers: BTreeMap<AssetId, Paper>,
    /// Sheet formats.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub sheet_formats: BTreeMap<AssetId, SheetFormat>,
    /// Fold schemes.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub fold_schemes: BTreeMap<AssetId, FoldScheme>,
    /// Mark definitions.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub mark_defs: BTreeMap<AssetId, MarkDef>,
    /// Mark sets.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub mark_sets: BTreeMap<AssetId, MarkSet>,
    /// Output profiles.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub output_profiles: BTreeMap<AssetId, OutputProfile>,
}

impl LibrarySnapshots {
    /// Whether a snapshot of the asset is embedded.
    #[must_use]
    pub fn contains(&self, r: &AssetRef) -> bool {
        let id = &r.id;
        match r.kind {
            AssetKind::Press => self.presses.contains_key(id),
            AssetKind::Paper => self.papers.contains_key(id),
            AssetKind::SheetFormat => self.sheet_formats.contains_key(id),
            AssetKind::FoldScheme => self.fold_schemes.contains_key(id),
            AssetKind::MarkDef => self.mark_defs.contains_key(id),
            AssetKind::MarkSet => self.mark_sets.contains_key(id),
            AssetKind::OutputProfile => self.output_profiles.contains_key(id),
        }
    }

    /// The embedded snapshot of an asset.
    #[must_use]
    pub fn get(&self, r: &AssetRef) -> Option<Asset> {
        let id = &r.id;
        match r.kind {
            AssetKind::Press => self.presses.get(id).cloned().map(Asset::Press),
            AssetKind::Paper => self.papers.get(id).cloned().map(Asset::Paper),
            AssetKind::SheetFormat => self.sheet_formats.get(id).cloned().map(Asset::SheetFormat),
            AssetKind::FoldScheme => self.fold_schemes.get(id).cloned().map(Asset::FoldScheme),
            AssetKind::MarkDef => self
                .mark_defs
                .get(id)
                .cloned()
                .map(|d| Asset::MarkDef(Box::new(d))),
            AssetKind::MarkSet => self.mark_sets.get(id).cloned().map(Asset::MarkSet),
            AssetKind::OutputProfile => self
                .output_profiles
                .get(id)
                .cloned()
                .map(Asset::OutputProfile),
        }
    }

    /// Embeds a snapshot, replacing one with the same id.
    pub fn insert(&mut self, asset: Asset) {
        match asset {
            Asset::Press(a) => drop(self.presses.insert(a.id.clone(), a)),
            Asset::Paper(a) => drop(self.papers.insert(a.id.clone(), a)),
            Asset::SheetFormat(a) => drop(self.sheet_formats.insert(a.id.clone(), a)),
            Asset::FoldScheme(a) => drop(self.fold_schemes.insert(a.id.clone(), a)),
            Asset::MarkDef(a) => drop(self.mark_defs.insert(a.id.clone(), *a)),
            Asset::MarkSet(a) => drop(self.mark_sets.insert(a.id.clone(), a)),
            Asset::OutputProfile(a) => drop(self.output_profiles.insert(a.id.clone(), a)),
        }
    }

    /// References of all embedded snapshots, in order.
    #[must_use]
    pub fn refs(&self) -> BTreeSet<AssetRef> {
        let mut out = BTreeSet::new();
        let mut add = |kind, ids: &mut dyn Iterator<Item = &AssetId>| {
            out.extend(ids.map(|id| AssetRef::new(kind, id.clone())));
        };
        add(AssetKind::Press, &mut self.presses.keys());
        add(AssetKind::Paper, &mut self.papers.keys());
        add(AssetKind::SheetFormat, &mut self.sheet_formats.keys());
        add(AssetKind::FoldScheme, &mut self.fold_schemes.keys());
        add(AssetKind::MarkDef, &mut self.mark_defs.keys());
        add(AssetKind::MarkSet, &mut self.mark_sets.keys());
        add(AssetKind::OutputProfile, &mut self.output_profiles.keys());
        out
    }
}

/// Kind of a library asset.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    /// Press.
    Press,
    /// Paper.
    Paper,
    /// Sheet format.
    SheetFormat,
    /// Fold scheme.
    FoldScheme,
    /// Mark definition.
    MarkDef,
    /// Mark set.
    MarkSet,
    /// Output profile.
    OutputProfile,
}

/// Reference to a library asset.
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct AssetRef {
    /// Kind.
    pub kind: AssetKind,
    /// Id.
    pub id: AssetId,
}

impl AssetRef {
    /// A reference.
    #[must_use]
    pub fn new(kind: AssetKind, id: AssetId) -> Self {
        Self { kind, id }
    }
}

/// A library asset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Asset {
    /// Press.
    Press(Press),
    /// Paper.
    Paper(Paper),
    /// Sheet format.
    SheetFormat(SheetFormat),
    /// Fold scheme.
    FoldScheme(FoldScheme),
    /// Mark definition.
    MarkDef(Box<MarkDef>),
    /// Mark set.
    MarkSet(MarkSet),
    /// Output profile.
    OutputProfile(OutputProfile),
}

impl Asset {
    /// Reference to this asset.
    #[must_use]
    pub fn asset_ref(&self) -> AssetRef {
        let (kind, id) = match self {
            Asset::Press(a) => (AssetKind::Press, &a.id),
            Asset::Paper(a) => (AssetKind::Paper, &a.id),
            Asset::SheetFormat(a) => (AssetKind::SheetFormat, &a.id),
            Asset::FoldScheme(a) => (AssetKind::FoldScheme, &a.id),
            Asset::MarkDef(a) => (AssetKind::MarkDef, &a.id),
            Asset::MarkSet(a) => (AssetKind::MarkSet, &a.id),
            Asset::OutputProfile(a) => (AssetKind::OutputProfile, &a.id),
        };
        AssetRef::new(kind, id.clone())
    }

    /// Display name.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Asset::Press(a) => &a.name,
            Asset::Paper(a) => &a.name,
            Asset::SheetFormat(a) => &a.name,
            Asset::FoldScheme(a) => &a.name,
            Asset::MarkDef(a) => &a.name,
            Asset::MarkSet(a) => &a.name,
            Asset::OutputProfile(a) => &a.name,
        }
    }

    /// Other assets this asset uses directly.
    #[must_use]
    pub fn asset_refs(&self) -> BTreeSet<AssetRef> {
        let mut out = BTreeSet::new();
        match self {
            Asset::MarkDef(def) => mark_def_refs(def, &mut out),
            Asset::MarkSet(set) => mark_refs(&set.marks, &mut out),
            Asset::OutputProfile(p) => {
                if let Some(id) = &p.output.profile {
                    out.insert(AssetRef::new(AssetKind::OutputProfile, id.clone()));
                }
            }
            Asset::Press(_) | Asset::Paper(_) | Asset::SheetFormat(_) | Asset::FoldScheme(_) => {}
        }
        out
    }
}

/// A library asset file on disk: `{"schema_version": 1, "press": {…}}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AssetFile {
    /// Version of the asset format.
    pub schema_version: u32,
    /// The asset.
    #[serde(flatten)]
    pub asset: Asset,
}

impl AssetFile {
    /// Wraps an asset for writing in the current format.
    #[must_use]
    pub fn new(asset: Asset) -> Self {
        Self {
            schema_version: ASSET_SCHEMA_VERSION,
            asset,
        }
    }
}

fn mark_def_refs(def: &MarkDef, out: &mut BTreeSet<AssetRef>) {
    if let MarkKind::CutterRegistration { profile } = &def.kind {
        out.insert(AssetRef::new(AssetKind::MarkSet, profile.clone()));
    }
}

fn mark_refs<'a>(marks: impl IntoIterator<Item = &'a MarkDefRef>, out: &mut BTreeSet<AssetRef>) {
    for mark in marks {
        match mark {
            MarkDefRef::Library { id } => {
                out.insert(AssetRef::new(AssetKind::MarkDef, id.clone()));
            }
            MarkDefRef::Inline { def } => mark_def_refs(def, out),
        }
    }
}

impl Job {
    /// Library assets the job uses directly, in order. Assets used by these assets are not
    /// included; see [`Asset::asset_refs`].
    #[must_use]
    pub fn asset_refs(&self) -> BTreeSet<AssetRef> {
        let mut out = BTreeSet::new();
        let mut add = |kind, id: &AssetId| {
            out.insert(AssetRef::new(kind, id.clone()));
        };
        for id in &self.mark_sets {
            add(AssetKind::MarkSet, id);
        }
        if let Some(id) = &self.output.profile {
            add(AssetKind::OutputProfile, id);
        }
        for product in &self.products {
            if let ProductKind::Folded { fold } = &product.kind {
                add(AssetKind::FoldScheme, fold);
            }
            for part in &product.parts {
                if let Some(id) = &part.paper {
                    add(AssetKind::Paper, id);
                }
            }
        }
        for layout in &self.layouts {
            if let Some(id) = &layout.sheet.press {
                add(AssetKind::Press, id);
            }
            if let Some(id) = &layout.sheet.paper {
                add(AssetKind::Paper, id);
            }
            if let Generator::Signature {
                scheme,
                signature_plan,
                ..
            } = &layout.generator
            {
                add(AssetKind::FoldScheme, scheme);
                if let SignaturePlan::Manual { schemes } = signature_plan {
                    for id in schemes {
                        add(AssetKind::FoldScheme, id);
                    }
                }
            }
        }
        mark_refs(
            self.layouts
                .iter()
                .flat_map(|l| l.marks.iter().map(|m| &m.def)),
            &mut out,
        );
        out
    }
}

/// Matches a file name against a pattern with `*` and `?`, ignoring ASCII case.
#[must_use]
pub fn file_pattern_matches(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().map(|c| c.to_ascii_lowercase()).collect();
    let n: Vec<char> = name.chars().map(|c| c.to_ascii_lowercase()).collect();
    // Iterative wildcard matching with backtracking to the last `*`.
    let (mut i, mut j) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while j < n.len() {
        if i < p.len() && (p[i] == '?' || p[i] == n[j]) {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == '*' {
            star = Some((i, j));
            i += 1;
        } else if let Some((si, sj)) = star {
            i = si + 1;
            j = sj + 1;
            star = Some((si, sj + 1));
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_patterns() {
        assert!(file_pattern_matches("*_cover.pdf", "Katalog_COVER.PDF"));
        assert!(!file_pattern_matches("*_cover.pdf", "Katalog_inhalt.pdf"));
        assert!(file_pattern_matches("a?c*", "abcdef"));
        assert!(file_pattern_matches("*", ""));
        assert!(!file_pattern_matches("?", ""));
        assert!(file_pattern_matches("*a*b", "xaxxb"));
    }

    #[test]
    fn paper_thickness() {
        let coated = PaperThickness::Volume { factor: 1.0 };
        assert!((coated.leaf_pt(135.0) - Length::mm(0.135).to_pt()).abs() < 1e-12);
    }
}
