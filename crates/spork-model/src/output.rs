// SPDX-License-Identifier: GPL-3.0-or-later

//! Output and export settings of a job.

use crate::common::{AssetId, LengthRect};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use spork_expr::Template;

/// PDF output.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct OutputSettings {
    /// Profile the settings came from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<AssetId>,
    /// PDF standard.
    pub standard: PdfStandard,
    /// File name template, e.g. `"{job.name}_{layout.name}.pdf"`.
    pub file_name: Template,
    /// How the output is split into files.
    pub split: SplitMode,
    /// Marks on their own optional content group.
    pub marks_layer: bool,
    /// Output intent profile name (PDF/X).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_intent: Option<String>,
    /// Backgrounds and variable data as separate files (plan 5.17).
    pub separate_variable_data: bool,
    // Fields added after the v1 files were frozen are written only when they differ from
    // their default, so v1 files keep their canonical bytes.
    /// Order of the sheets in the output.
    #[serde(skip_serializing_if = "is_default")]
    pub sheet_order: SheetOrder,
    /// What happens when an output file exists already.
    #[serde(skip_serializing_if = "is_default")]
    pub on_conflict: FileConflict,
    /// Orientation of the output pages.
    #[serde(skip_serializing_if = "is_default")]
    pub orientation: OutputOrientation,
    /// Extra turn of the back sides; `None` derives it from the duplex turn of the press.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub back_rotation: Option<BackRotation>,
    /// What the MediaBox of an output page covers.
    #[serde(skip_serializing_if = "is_default")]
    pub media: OutputMedia,
    /// What the TrimBox of an output page covers.
    #[serde(skip_serializing_if = "is_default")]
    pub trim_box: TrimBoxChoice,
    /// Write a BleedBox: the TrimBox plus the bleed of all placed pages.
    #[serde(skip_serializing_if = "is_true")]
    pub bleed_box: bool,
    /// Clip source pages to their CropBox instead of their MediaBox.
    #[serde(skip_serializing_if = "is_default")]
    pub clip_to_crop_box: bool,
    /// Draw printable annotations of the sources into the page content; otherwise they are
    /// dropped.
    #[serde(skip_serializing_if = "is_default")]
    pub flatten_annotations: bool,
    /// Pack objects into object streams for smaller files; never for PDF/X-1a.
    #[serde(skip_serializing_if = "is_true")]
    pub object_streams: bool,
    /// Linearize the files ("fast web view").
    #[serde(skip_serializing_if = "is_default")]
    pub linearize: bool,
    /// Name the pages, e.g. "Bogen 1 Vorderseite".
    #[serde(skip_serializing_if = "is_true")]
    pub page_labels: bool,
    /// Fixed marks the variable-data file of a split output draws as well.
    #[serde(skip_serializing_if = "is_default")]
    pub variable_marks: VariableMarks,
}

impl Default for OutputSettings {
    fn default() -> Self {
        Self {
            profile: None,
            standard: PdfStandard::PdfX4,
            file_name: Template::parse("{job.name}.pdf").unwrap_or_else(|_| unreachable!()),
            split: SplitMode::Single,
            marks_layer: true,
            output_intent: None,
            separate_variable_data: false,
            sheet_order: SheetOrder::Ascending,
            on_conflict: FileConflict::Overwrite,
            orientation: OutputOrientation::AsSheet,
            back_rotation: None,
            media: OutputMedia::Paper,
            trim_box: TrimBoxChoice::Sheet,
            bleed_box: true,
            clip_to_crop_box: false,
            flatten_annotations: false,
            object_streams: true,
            linearize: false,
            page_labels: true,
            variable_marks: VariableMarks::Crop,
        }
    }
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_true(value: &bool) -> bool {
    *value
}

/// PDF standard of the output.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PdfStandard {
    /// PDF/X-4.
    #[default]
    PdfX4,
    /// PDF/X-1a.
    PdfX1a,
    /// PDF 1.7 without PDF/X labelling.
    Pdf17,
}

/// How output is split into files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SplitMode {
    /// One file.
    #[default]
    Single,
    /// One file per layout.
    PerLayout,
    /// One file per sheet.
    PerSheet,
    /// One file per sheet side.
    PerSide,
    /// One file per `count` sheets.
    Sheets {
        /// Sheets per file, at least 1.
        count: u32,
    },
    /// One file with all fronts, one with all backs.
    FrontsAndBacks,
    /// A variable-data layout starts a new file after the sheets of `count` records; every
    /// other layout gives a file of its own (spec `vdp` 7).
    Records {
        /// Records per file, at least 1.
        count: u64,
    },
}

/// Order of the sheets in the output.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SheetOrder {
    /// First sheet first.
    #[default]
    Ascending,
    /// Last sheet first.
    Descending,
    /// First sheet first, each with its back before its front.
    BacksFirst,
}

/// Fixed marks that the variable-data file of a split output draws besides the variable ones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VariableMarks {
    /// None: the file holds the variable marks alone.
    None,
    /// The crop marks, so that each piece can be checked against its trim.
    #[default]
    Crop,
    /// Every mark of the background as well.
    All,
}

/// What happens when an output file exists already.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileConflict {
    /// Replace the file.
    #[default]
    Overwrite,
    /// Write `name-2.pdf`, `name-3.pdf` … instead.
    Number,
    /// Stop and ask; headless runs fail.
    Ask,
}

/// Orientation of the output pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OutputOrientation {
    /// As the sheet lies in the layout.
    #[default]
    AsSheet,
    /// Upright: landscape sheets are turned a quarter clockwise.
    Portrait,
    /// Wide: portrait sheets are turned a quarter clockwise.
    Landscape,
}

/// Extra turn of the back sides in the output.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BackRotation {
    /// None.
    #[default]
    R0,
    /// Half a turn.
    R180,
}

/// What the MediaBox of an output page covers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OutputMedia {
    /// The paper.
    #[default]
    Paper,
    /// The plate, for computer-to-plate. Sheets without a plate use the paper.
    Plate,
}

/// What the TrimBox of an output page covers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TrimBoxChoice {
    /// The paper.
    #[default]
    Sheet,
    /// The outer edges of all placed pages (trim, without bleed).
    Block,
    /// A rectangle relative to the lower left corner of the paper.
    Custom {
        /// The rectangle.
        rect: LengthRect,
    },
}

/// Exports besides the PDF.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ExportSettings {
    /// JDF or XJDF.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jdf: Option<JdfExport>,
    /// CIP3 PPF.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cip3: Option<FileExport>,
    /// Cut data for guillotines and plotters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cut_data: Option<CutDataExport>,
    /// Job report.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<FileExport>,
}

/// JDF or XJDF export.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JdfExport {
    /// Version.
    pub version: JdfVersion,
    /// File name template.
    pub file_name: Template,
}

/// JDF and XJDF versions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum JdfVersion {
    /// JDF 1.7.
    Jdf17,
    /// XJDF 2.1.
    Xjdf21,
    /// XJDF 2.2.
    #[default]
    Xjdf22,
}

/// An export that only needs a file name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileExport {
    /// File name template.
    pub file_name: Template,
}

/// Cut data export.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CutDataExport {
    /// Target format.
    pub format: CutDataFormat,
    /// File name template.
    pub file_name: Template,
}

/// Formats of cut data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CutDataFormat {
    /// Cut lines as a PDF layer.
    #[default]
    PdfLayer,
    /// DXF.
    Dxf,
    /// SVG.
    Svg,
}

#[cfg(test)]
mod tests {
    use spork_geom::Length;

    use super::*;

    #[test]
    fn options_added_later_are_written_only_when_set() {
        let text = serde_json::to_string(&OutputSettings::default()).unwrap();
        assert!(!text.contains("sheet_order") && !text.contains("bleed_box"));

        let settings = OutputSettings {
            split: SplitMode::Sheets { count: 4 },
            sheet_order: SheetOrder::BacksFirst,
            on_conflict: FileConflict::Number,
            orientation: OutputOrientation::Landscape,
            back_rotation: Some(BackRotation::R180),
            media: OutputMedia::Plate,
            trim_box: TrimBoxChoice::Custom {
                rect: LengthRect {
                    x0: Length::ZERO,
                    y0: Length::ZERO,
                    x1: Length::pt(100.0),
                    y1: Length::pt(50.0),
                },
            },
            bleed_box: false,
            clip_to_crop_box: true,
            flatten_annotations: true,
            object_streams: false,
            linearize: true,
            page_labels: false,
            ..OutputSettings::default()
        };
        let text = serde_json::to_string(&settings).unwrap();
        assert!(text.contains(r#""split":{"sheets":{"count":4}}"#), "{text}");
        let back: OutputSettings = serde_json::from_str(&text).unwrap();
        assert_eq!(back, settings);
    }
}
