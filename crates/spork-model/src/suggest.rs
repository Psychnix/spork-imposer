// SPDX-License-Identifier: GPL-3.0-or-later

//! Layout suggestions and the cost model (plan 5.14, spec `engine-planung`): what the automatic
//! planning is asked for and what it answers.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use spork_geom::{Length, Size};

use crate::common::{AssetId, LayoutId, PartId};
use crate::layout::{Layout, WorkStyle};

/// What to plan and within which limits (spec `engine-planung` 1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SuggestRequest {
    /// The part to plan; its product is the one that owns it.
    pub part: PartId,
    /// Id of the suggested layout.
    pub layout: LayoutId,
    /// Allowed presses; empty: every press of the library.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub presses: Vec<AssetId>,
    /// Allowed sheet formats; empty: every sheet format of the library.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sheets: Vec<AssetId>,
    /// Allowed fold schemes; empty: every fold scheme of the library.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folds: Vec<AssetId>,
    /// Allowed work styles; empty: every one that suits the part.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub work_styles: Vec<WorkStyle>,
    /// Paper when the part names none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper: Option<AssetId>,
    /// Allow signatures whose spine runs across the grain.
    #[serde(default)]
    pub against_grain: bool,
    /// Limits of the folding machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<FolderLimits>,
    /// Weights and extra prices.
    #[serde(default)]
    pub costs: CostModel,
    /// How many suggestions at most.
    #[serde(default = "three")]
    pub top: u32,
}

fn three() -> u32 {
    3
}

impl SuggestRequest {
    /// A request for `part` with no limits beyond the library.
    #[must_use]
    pub fn new(part: PartId, layout: LayoutId) -> Self {
        Self {
            part,
            layout,
            presses: Vec::new(),
            sheets: Vec::new(),
            folds: Vec::new(),
            work_styles: Vec::new(),
            paper: None,
            against_grain: false,
            folder: None,
            costs: CostModel::default(),
            top: three(),
        }
    }

    /// Narrowed to the press, paper and work style of a template's layout, so that only sheet
    /// and scheme are chosen (`auto_layout`, plan 08).
    #[must_use]
    pub fn within(mut self, layout: &Layout) -> Self {
        if let Some(press) = &layout.sheet.press {
            self.presses = vec![press.clone()];
        }
        if let Some(paper) = &layout.sheet.paper {
            self.paper = Some(paper.clone());
        }
        self.work_styles = vec![layout.sheet.work_style];
        self
    }
}

/// What the folding machine can do.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FolderLimits {
    /// Largest sheet it takes, in either orientation.
    pub max_sheet: Size<Length>,
    /// Most folds of one signature or folded product.
    pub max_folds: u32,
}

/// Weights and the prices the library does not hold (spec `engine-planung` 6).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct CostModel {
    /// Weight of each part of the cost.
    pub weights: CostWeights,
    /// Price per square metre of paper, instead of the paper's price per 1000 sheets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paper_per_m2: Option<f64>,
    /// Price per folded sheet (one signature or folded product through the folding machine);
    /// without one folding counts only in points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub per_folded_sheet: Option<f64>,
    /// Price per guillotine cut of a lift; without one cutting counts only in points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub per_cut: Option<f64>,
    /// Sheets the guillotine cuts at once.
    pub sheets_per_lift: u32,
}

impl Default for CostModel {
    fn default() -> Self {
        Self {
            weights: CostWeights::default(),
            paper_per_m2: None,
            per_folded_sheet: None,
            per_cut: None,
            sheets_per_lift: 500,
        }
    }
}

/// Weight of each part of the cost; 0 leaves it out.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct CostWeights {
    /// Paper.
    pub paper: f64,
    /// Plates.
    pub plates: f64,
    /// Make-ready per form.
    pub forms: f64,
    /// Impressions (clicks).
    pub impressions: f64,
    /// Folding.
    pub folds: f64,
    /// Cutting.
    pub cuts: f64,
}

impl Default for CostWeights {
    fn default() -> Self {
        Self {
            paper: 1.0,
            plates: 1.0,
            forms: 1.0,
            impressions: 1.0,
            folds: 1.0,
            cuts: 1.0,
        }
    }
}

/// The answer of the automatic planning.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Suggestions {
    /// Whether there are suggestions, and why not.
    pub status: SuggestStatus,
    /// The suggestions, best first.
    pub list: Vec<Suggestion>,
    /// Money or points.
    pub basis: CostBasis,
    /// Candidates planned.
    pub candidates: u32,
    /// Candidates that kept every hard rule in planning.
    pub valid: u32,
}

/// Whether the planning found suggestions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SuggestStatus {
    /// At least one suggestion.
    Ok,
    /// The part is not in the job.
    UnknownPart,
    /// The planning does not handle this kind of part (spirals, head binding …).
    Unsupported,
    /// No candidate keeps every hard rule.
    NoneValid,
}

impl SuggestStatus {
    /// Every state.
    pub const ALL: [SuggestStatus; 4] = [
        SuggestStatus::Ok,
        SuggestStatus::UnknownPart,
        SuggestStatus::Unsupported,
        SuggestStatus::NoneValid,
    ];

    /// The state as written in files, e.g. `"none_valid"`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            SuggestStatus::Ok => "ok",
            SuggestStatus::UnknownPart => "unknown_part",
            SuggestStatus::Unsupported => "unsupported",
            SuggestStatus::NoneValid => "none_valid",
        }
    }

    /// The Fluent id of its text, e.g. `"suggest-status-none-valid"`.
    #[must_use]
    pub fn message_id(self) -> String {
        format!("suggest-status-{}", self.as_str().replace('_', "-"))
    }
}

/// What the cost is counted in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CostBasis {
    /// Prices of paper and presses.
    Money,
    /// Normalized points.
    #[default]
    Points,
}

impl CostBasis {
    /// The Fluent id of its name, e.g. `"suggest-basis-points"`.
    #[must_use]
    pub fn message_id(self) -> &'static str {
        match self {
            CostBasis::Money => "suggest-basis-money",
            CostBasis::Points => "suggest-basis-points",
        }
    }
}

/// A suggested layout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Suggestion {
    /// The layout to take over.
    pub layout: Layout,
    /// Sheet format of the library the sheet comes from; `None` for the paper's own sheet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet_format: Option<AssetId>,
    /// Key figures.
    pub figures: SuggestFigures,
    /// Cost in money; `None` when the basis is points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    /// Value the suggestions are ranked by: money or points.
    pub score: f64,
    /// Cost index: 100 is the best suggestion.
    pub index: u32,
    /// Why this one.
    pub reason: SuggestReason,
}

/// Key figures of a suggestion (spec `engine-planung` 5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SuggestFigures {
    /// Different sheets.
    pub sheets: u32,
    /// Press sheets: the run lengths with spoilage, summed.
    pub paper: u64,
    /// Area of the press sheets in square metres.
    pub paper_area: f64,
    /// Forms (plate sets).
    pub forms: u32,
    /// Plates on offset presses.
    pub plates: u32,
    /// The colours behind the plates are estimated, not given by the part.
    pub plates_estimated: bool,
    /// Printed sides (clicks).
    pub impressions: u64,
    /// Copies of signatures or folded products to fold.
    pub folded_sheets: u64,
    /// Folds over all copies.
    pub fold_steps: u64,
    /// Guillotine cuts over all lifts.
    pub cuts: u64,
    /// Share of the paper covered by trimmed pages, 0 to 1.
    pub utilization: f64,
    /// Blank pages added.
    pub blank_pages: u32,
    /// Signatures.
    pub signatures: u32,
}

/// Why a suggestion is shown (spec `engine-planung` 8).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SuggestReason {
    /// The figure it wins in.
    pub kind: ReasonKind,
    /// Its own value.
    pub value: f64,
    /// The best value of the other suggestions.
    pub other: f64,
}

/// The figure a suggestion wins in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReasonKind {
    /// The only valid suggestion.
    Only,
    /// Fewer press sheets.
    Paper,
    /// Fewer forms.
    Forms,
    /// Fewer plates.
    Plates,
    /// Better use of the paper.
    Utilization,
    /// Fewer blank pages.
    Blanks,
    /// Fewer folded sheets.
    Folds,
    /// Fewer cuts.
    Cuts,
    /// The best suggestion by the cost model as a whole, better in no single figure.
    Overall,
    /// Better in no figure, on another press than the best suggestion.
    OtherPress,
    /// Better in no figure, on another sheet than the best suggestion.
    OtherSheet,
    /// Better in no figure, with another fold scheme than the best suggestion.
    OtherScheme,
    /// Better in no figure, with another work style than the best suggestion.
    OtherWorkStyle,
}

impl ReasonKind {
    /// Every reason.
    pub const ALL: [ReasonKind; 13] = [
        ReasonKind::Only,
        ReasonKind::Paper,
        ReasonKind::Forms,
        ReasonKind::Plates,
        ReasonKind::Utilization,
        ReasonKind::Blanks,
        ReasonKind::Folds,
        ReasonKind::Cuts,
        ReasonKind::Overall,
        ReasonKind::OtherPress,
        ReasonKind::OtherSheet,
        ReasonKind::OtherScheme,
        ReasonKind::OtherWorkStyle,
    ];

    /// The reason as written in files, e.g. `"other_press"`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            ReasonKind::Only => "only",
            ReasonKind::Paper => "paper",
            ReasonKind::Forms => "forms",
            ReasonKind::Plates => "plates",
            ReasonKind::Utilization => "utilization",
            ReasonKind::Blanks => "blanks",
            ReasonKind::Folds => "folds",
            ReasonKind::Cuts => "cuts",
            ReasonKind::Overall => "overall",
            ReasonKind::OtherPress => "other_press",
            ReasonKind::OtherSheet => "other_sheet",
            ReasonKind::OtherScheme => "other_scheme",
            ReasonKind::OtherWorkStyle => "other_work_style",
        }
    }

    /// The Fluent id of its text, e.g. `"suggest-reason-other-press"`.
    #[must_use]
    pub fn message_id(self) -> String {
        format!("suggest-reason-{}", self.as_str().replace('_', "-"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Generator;
    use uuid::Uuid;

    #[test]
    fn within_takes_press_paper_and_work_style_of_the_template() {
        let id = |s: &str| AssetId::new(s).unwrap();
        let mut layout = Layout::new(
            LayoutId(Uuid::from_u128(1)),
            "Vorlage",
            Generator::Manual { slots: Vec::new() },
        );
        layout.sheet.press = Some(id("press.offset-52x74"));
        layout.sheet.paper = Some(id("paper.coated-135"));
        layout.sheet.work_style = WorkStyle::WorkAndTurn;
        let r = SuggestRequest::new(PartId(Uuid::from_u128(2)), LayoutId(Uuid::from_u128(3)))
            .within(&layout);
        assert_eq!(r.presses, vec![id("press.offset-52x74")]);
        assert_eq!(r.paper, Some(id("paper.coated-135")));
        assert_eq!(r.work_styles, vec![WorkStyle::WorkAndTurn]);
        // Without press and paper only the work style narrows.
        layout.sheet.press = None;
        layout.sheet.paper = None;
        let r = SuggestRequest::new(PartId(Uuid::from_u128(2)), LayoutId(Uuid::from_u128(3)))
            .within(&layout);
        assert!(r.presses.is_empty() && r.paper.is_none());
        assert_eq!(r.top, 3);
    }

    #[test]
    fn names_are_those_of_the_files() {
        let name = |v: serde_json::Value| v.as_str().unwrap().to_owned();
        for kind in ReasonKind::ALL {
            assert_eq!(name(serde_json::to_value(kind).unwrap()), kind.as_str());
        }
        for status in SuggestStatus::ALL {
            assert_eq!(name(serde_json::to_value(status).unwrap()), status.as_str());
        }
        assert_eq!(
            ReasonKind::OtherWorkStyle.message_id(),
            "suggest-reason-other-work-style"
        );
        assert_eq!(
            SuggestStatus::NoneValid.message_id(),
            "suggest-status-none-valid"
        );
    }

    #[test]
    fn requests_read_with_defaults() {
        let r: SuggestRequest = serde_json::from_str(
            r#"{"part": "00000000-0000-0000-0000-000000000002",
                "layout": "00000000-0000-0000-0000-000000000003"}"#,
        )
        .unwrap();
        assert_eq!(r.top, 3);
        assert_eq!(r.costs.sheets_per_lift, 500);
        assert_eq!(r.costs.weights.paper, 1.0);
        let back: SuggestRequest =
            serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(back, r);
    }
}
