// SPDX-License-Identifier: GPL-3.0-or-later

//! Output and export settings of a job.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use spork_expr::Template;

use crate::common::AssetId;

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
        }
    }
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
