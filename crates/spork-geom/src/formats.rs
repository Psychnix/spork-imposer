// SPDX-License-Identifier: GPL-3.0-or-later

//! Catalog of standard formats (plan 4.2). The values live in `data/formats.json`, not in code.

use std::sync::OnceLock;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Length, Size};

/// Family of a format; the user interface groups and names them by this.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FormatGroup {
    /// ISO 216 A series.
    IsoA,
    /// ISO 216 B series.
    IsoB,
    /// ISO 269 C series and envelopes such as DL.
    IsoC,
    /// ISO 217 RA series (untrimmed sheets).
    IsoRa,
    /// ISO 217 SRA series (untrimmed sheets with bleed allowance).
    IsoSra,
    /// North American paper sizes (Letter, Legal, Tabloid …).
    Us,
    /// ANSI/ASME Y14.1 sizes A–E.
    Ansi,
    /// JIS P 0138 B series.
    JisB,
    /// Business cards and ID-1 cards.
    BusinessCard,
    /// Common press sheets for offset printing.
    OffsetSheet,
    /// Common sheets for digital presses.
    DigitalSheet,
}

/// One standard format, stored with the short side as width.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Format {
    /// Identifier, lowercase ASCII letters, digits and `_`, starting with a letter; usable in
    /// expressions (`a4.w`).
    pub id: String,
    /// Label in the user interface; the same in every language.
    pub name: String,
    /// Family.
    pub group: FormatGroup,
    /// Short side.
    pub width: Length,
    /// Long side.
    pub height: Length,
    /// Other names for search and lookup (any case), e.g. `"13x19in"`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
}

impl Format {
    /// Width and height as entered.
    #[must_use]
    pub fn size(&self) -> Size<Length> {
        Size::new(self.width, self.height)
    }

    /// Whether `name` is the id or an alias, ignoring ASCII case.
    #[must_use]
    pub fn matches(&self, name: &str) -> bool {
        self.id.eq_ignore_ascii_case(name)
            || self.aliases.iter().any(|a| a.eq_ignore_ascii_case(name))
    }
}

/// The catalog file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FormatCatalog {
    /// Formats in display order.
    pub formats: Vec<Format>,
}

impl FormatCatalog {
    /// The format with this id or alias, ignoring ASCII case.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Format> {
        self.formats.iter().find(|f| f.matches(name))
    }

    /// The formats of one family, in display order.
    pub fn group(&self, group: FormatGroup) -> impl Iterator<Item = &Format> {
        self.formats.iter().filter(move |f| f.group == group)
    }
}

/// The built-in catalog.
///
/// # Panics
/// If `data/formats.json` is malformed; a unit test guards against that.
#[must_use]
pub fn catalog() -> &'static FormatCatalog {
    static CATALOG: OnceLock<FormatCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("../data/formats.json"))
            .expect("built-in format catalog must parse")
    })
}
