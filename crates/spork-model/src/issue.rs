// SPDX-License-Identifier: GPL-3.0-or-later

//! Findings of validation and engine (plan 5.18). Texts live in `spork-i18n` under
//! `issue-<code in lowercase with dashes>`.

use std::collections::BTreeMap;
use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::common::{LayoutId, MarkId, PageId, PartId, ProductId, PropertyPath, SourceId};
use crate::layout::SlotKey;

/// How serious a finding is.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// For information.
    Info,
    /// Output is possible but probably wrong.
    Warning,
    /// Output is not possible.
    Error,
}

macro_rules! issue_codes {
    ($($variant:ident = $code:literal, $severity:ident;)*) => {
        /// Stable code of a finding. The prefix gives the default severity.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
        pub enum IssueCode {
            $(
                #[doc = $code]
                #[serde(rename = $code)]
                $variant,
            )*
        }

        impl IssueCode {
            /// All codes in declaration order.
            pub const ALL: &'static [IssueCode] = &[$(IssueCode::$variant),*];

            /// The code as written in files and logs, e.g. `"W_BLEED_MISSING"`.
            #[must_use]
            pub fn as_str(self) -> &'static str {
                match self {
                    $(IssueCode::$variant => $code,)*
                }
            }

            /// Default severity; users may change it in the settings.
            #[must_use]
            pub fn default_severity(self) -> Severity {
                match self {
                    $(IssueCode::$variant => Severity::$severity,)*
                }
            }
        }
    };
}

issue_codes! {
    // Engine (plan 5.18).
    SheetTooSmall = "E_SHEET_TOO_SMALL", Error;
    SlotOutsideSheet = "E_SLOT_OUTSIDE_SHEET", Error;
    SlotOverlap = "E_SLOT_OVERLAP", Error;
    SourceMissing = "E_SOURCE_MISSING", Error;
    SourceEncrypted = "E_SOURCE_ENCRYPTED", Error;
    PageIndexOutOfRange = "E_PAGE_INDEX_OUT_OF_RANGE", Error;
    SlotOutsidePrintable = "W_SLOT_OUTSIDE_PRINTABLE", Warning;
    BleedMissing = "W_BLEED_MISSING", Warning;
    BleedClippedByNeighbor = "W_BLEED_CLIPPED_BY_NEIGHBOR", Warning;
    PageSizeMismatch = "W_PAGE_SIZE_MISMATCH", Warning;
    Scaled = "W_SCALED", Warning;
    GrainDirection = "W_GRAIN_DIRECTION", Warning;
    MarkOverlapsContent = "W_MARK_OVERLAPS_CONTENT", Warning;
    MarkClipped = "W_MARK_CLIPPED", Warning;
    NotGuillotineCuttable = "W_NOT_GUILLOTINE_CUTTABLE", Warning;
    SpineWidthChanged = "W_SPINE_WIDTH_CHANGED", Warning;
    SpineWidthMismatch = "W_SPINE_WIDTH_MISMATCH", Warning;
    GangItemLeftOut = "W_GANG_ITEM_LEFT_OUT", Warning;
    ExportIncomplete = "W_EXPORT_INCOMPLETE", Warning;
    PdfxNotLabeled = "W_PDFX_NOT_LABELED", Warning;
    MixedOutputIntents = "W_MIXED_OUTPUT_INTENTS", Warning;
    LowResImage = "W_LOW_RES_IMAGE", Warning;
    RgbContent = "W_RGB_CONTENT", Warning;
    FontNotEmbedded = "W_FONT_NOT_EMBEDDED", Warning;
    FontSubstituted = "W_FONT_SUBSTITUTED", Warning;
    GlyphMissing = "W_GLYPH_MISSING", Warning;
    SpotNameConflict = "W_SPOT_NAME_CONFLICT", Warning;
    TransparencyForPdfx1a = "W_TRANSPARENCY_FOR_PDFX1A", Warning;
    BlanksAdded = "I_BLANKS_ADDED", Info;
    TrimboxFallback = "I_TRIMBOX_FALLBACK", Info;
    BleedGenerated = "I_BLEED_GENERATED", Info;
    CreepApplied = "I_CREEP_APPLIED", Info;
    SpreadsDetected = "I_SPREADS_DETECTED", Info;
    MixedPageSizes = "I_MIXED_PAGE_SIZES", Info;
    SourceProtected = "I_SOURCE_PROTECTED", Info;
    SourceRepaired = "I_SOURCE_REPAIRED", Info;
    ImageDpiAssumed = "I_IMAGE_DPI_ASSUMED", Info;
    // Validation of the job model.
    SchemaVersion = "E_SCHEMA_VERSION", Error;
    DuplicateId = "E_DUPLICATE_ID", Error;
    UnknownReference = "E_UNKNOWN_REFERENCE", Error;
    InvalidValue = "E_INVALID_VALUE", Error;
    InvalidExpression = "E_INVALID_EXPRESSION", Error;
    PresetMissing = "E_PRESET_MISSING", Error;
    PresetNotEmbedded = "W_PRESET_NOT_EMBEDDED", Warning;
    PresetChanged = "I_PRESET_CHANGED", Info;
    PageInSeveralParts = "W_PAGE_IN_SEVERAL_PARTS", Warning;
    PageUnused = "I_PAGE_UNUSED", Info;
}

impl IssueCode {
    /// The Fluent message id, e.g. `"issue-w-bleed-missing"`.
    #[must_use]
    pub fn message_id(self) -> String {
        format!(
            "issue-{}",
            self.as_str().to_ascii_lowercase().replace('_', "-")
        )
    }
}

impl fmt::Display for IssueCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A finding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Issue {
    /// How serious.
    pub severity: Severity,
    /// What.
    pub code: IssueCode,
    /// Values for the message text, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub args: BTreeMap<String, String>,
    /// Where.
    pub location: IssueLoc,
}

impl Issue {
    /// A finding with the default severity of its code.
    #[must_use]
    pub fn new(code: IssueCode, location: IssueLoc) -> Self {
        Self {
            severity: code.default_severity(),
            code,
            args: BTreeMap::new(),
            location,
        }
    }

    /// Adds a value for the message text.
    #[must_use]
    pub fn arg(mut self, name: &str, value: impl fmt::Display) -> Self {
        self.args.insert(name.to_owned(), value.to_string());
        self
    }
}

/// Where a finding applies; a click in the user interface jumps there.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum IssueLoc {
    /// The job as a whole.
    Job,
    /// A source.
    Source {
        /// Id.
        id: SourceId,
    },
    /// A logical page.
    Page {
        /// Id.
        id: PageId,
    },
    /// A product.
    Product {
        /// Id.
        id: ProductId,
    },
    /// A part.
    Part {
        /// Id.
        id: PartId,
    },
    /// A layout.
    Layout {
        /// Id.
        id: LayoutId,
    },
    /// A sheet of a layout.
    Sheet {
        /// Layout.
        layout: LayoutId,
        /// Sheet index in the layout, starting at 0.
        index: u32,
    },
    /// A slot on a sheet.
    Slot {
        /// Layout.
        layout: LayoutId,
        /// Sheet index.
        sheet: u32,
        /// Slot.
        slot: SlotKey,
    },
    /// A mark of a layout.
    Mark {
        /// Layout.
        layout: LayoutId,
        /// Mark.
        id: MarkId,
    },
    /// A field.
    Field {
        /// Path to the field.
        path: PropertyPath,
    },
}
