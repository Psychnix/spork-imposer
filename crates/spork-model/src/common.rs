// SPDX-License-Identifier: GPL-3.0-or-later

//! Identifiers, id generation, library references and small shared types.

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use spork_geom::Length;
use uuid::Uuid;

/// Persistent vector with structural sharing: cheap snapshots for undo (plan 4.9).
pub type List<T> = imbl::Vector<T>;

macro_rules! id_type {
    ($(#[$doc:meta] $name:ident),* $(,)?) => {$(
        #[$doc]
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
        )]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        impl From<Uuid> for $name {
            fn from(id: Uuid) -> Self {
                Self(id)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    )*};
}

id_type!(
    /// Identifies a job.
    JobId,
    /// Identifies a source document.
    SourceId,
    /// Identifies a logical page.
    PageId,
    /// Identifies a product.
    ProductId,
    /// Identifies a product part.
    PartId,
    /// Identifies a layout.
    LayoutId,
    /// Identifies a slot of a manual layout.
    SlotId,
    /// Identifies a mark instance in a layout.
    MarkId,
    /// Identifies an item of a gang layout.
    GangItemId,
);

/// Hands out ids. Interactive sessions use time-ordered UUID v7; headless runs (CLI, hotfolder)
/// derive them from the template and the input so that the same input gives the same ids
/// (plan 4.1, ADR-0016).
pub trait IdGen {
    /// The next id.
    fn next_uuid(&mut self) -> Uuid;

    /// The next id as a typed id.
    fn next_id<T: From<Uuid>>(&mut self) -> T
    where
        Self: Sized,
    {
        T::from(self.next_uuid())
    }
}

/// Deterministic ids: BLAKE3 of a seed and a counter, as UUID v8.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeededIdGen {
    seed: [u8; 32],
    counter: u64,
}

impl SeededIdGen {
    /// Seeds from the template id and a hash of the input.
    #[must_use]
    pub fn new(template_id: &str, input_hash: &[u8]) -> Self {
        let mut hasher = blake3::Hasher::new_derive_key("spork-imposer id seed v1");
        hasher.update(&(template_id.len() as u64).to_le_bytes());
        hasher.update(template_id.as_bytes());
        hasher.update(input_hash);
        Self {
            seed: *hasher.finalize().as_bytes(),
            counter: 0,
        }
    }
}

impl IdGen for SeededIdGen {
    fn next_uuid(&mut self) -> Uuid {
        let mut hasher = blake3::Hasher::new_keyed(&self.seed);
        hasher.update(&self.counter.to_le_bytes());
        self.counter += 1;
        let mut bytes = [0u8; 16];
        bytes.copy_from_slice(&hasher.finalize().as_bytes()[..16]);
        Uuid::new_v8(bytes)
    }
}

/// Identifies a library asset (press, paper, fold scheme …): lowercase ASCII letters, digits
/// and `.`, `_`, `-`, starting with a letter or digit, at most 128 characters. Built-in ids stay
/// stable across versions (plan 4.7).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AssetId(String);

impl AssetId {
    /// Checks and wraps an id.
    ///
    /// # Errors
    /// A message if the text is not a valid asset id.
    pub fn new(id: impl Into<String>) -> Result<Self, String> {
        let id = id.into();
        let valid = !id.is_empty()
            && id.len() <= 128
            && id
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            && id.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
            });
        if valid {
            Ok(Self(id))
        } else {
            Err(format!("invalid asset id {id:?}"))
        }
    }

    /// The id text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for AssetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for AssetId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for AssetId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for AssetId {
    fn schema_name() -> Cow<'static, str> {
        "AssetId".into()
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "description": "Id of a library asset, e.g. \"press.offset-70x100\".",
            "pattern": "^[a-z0-9][a-z0-9._-]{0,127}$"
        })
    }
}

/// A count that the engine may choose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Count {
    /// The engine decides.
    #[default]
    Auto,
    /// Exactly this many (at least 1).
    Fixed(u32),
}

impl Serialize for Count {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Auto => serializer.serialize_str("auto"),
            Self::Fixed(n) => serializer.serialize_u32(*n),
        }
    }
}

impl<'de> Deserialize<'de> for Count {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Number(u32),
            Text(String),
        }
        match Raw::deserialize(deserializer)? {
            Raw::Number(n) if n >= 1 => Ok(Self::Fixed(n)),
            Raw::Text(t) if t == "auto" => Ok(Self::Auto),
            _ => Err(serde::de::Error::custom(
                "count must be \"auto\" or a number of at least 1",
            )),
        }
    }
}

impl JsonSchema for Count {
    fn schema_name() -> Cow<'static, str> {
        "Count".into()
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "\"auto\" or a number of at least 1.",
            "oneOf": [
                { "const": "auto" },
                { "type": "integer", "minimum": 1 }
            ]
        })
    }
}

/// A rectangle given as lengths (custom trim box, manual slots), origin bottom left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LengthRect {
    /// Left edge.
    pub x0: Length,
    /// Bottom edge.
    pub y0: Length,
    /// Right edge.
    pub x1: Length,
    /// Top edge.
    pub y1: Length,
}

impl LengthRect {
    /// The rectangle in points, normalized.
    #[must_use]
    pub fn to_pt(&self) -> spork_geom::Rect {
        spork_geom::Rect::new(
            self.x0.to_pt(),
            self.y0.to_pt(),
            self.x1.to_pt(),
            self.y1.to_pt(),
        )
    }
}

/// Columns and rows of a grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    /// Columns (at least 1).
    pub cols: u32,
    /// Rows (at least 1).
    pub rows: u32,
}

impl Default for Grid {
    fn default() -> Self {
        Self { cols: 1, rows: 1 }
    }
}

/// Portrait or landscape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    /// Short side horizontal.
    #[default]
    Portrait,
    /// Long side horizontal.
    Landscape,
}

/// Grain direction relative to the long side of the sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Grain {
    /// Parallel to the long side (Schmalbahn).
    #[default]
    Long,
    /// Parallel to the short side (Breitbahn).
    Short,
}

/// Which side the side lay is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SideLay {
    /// Left.
    #[default]
    Left,
    /// Right.
    Right,
}

/// Rows or columns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    /// Along rows.
    #[default]
    Rows,
    /// Along columns.
    Cols,
}

/// The entity a property path starts at (template parameters, `SetProperty`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EntityPath {
    /// The job itself.
    Job,
    /// A source document.
    Source {
        /// Its id.
        id: SourceId,
    },
    /// A logical page.
    Page {
        /// Its id.
        id: PageId,
    },
    /// A product.
    Product {
        /// Its id.
        id: ProductId,
    },
    /// A product part.
    Part {
        /// Its id.
        id: PartId,
    },
    /// A layout.
    Layout {
        /// Its id.
        id: LayoutId,
    },
    /// A mark instance in a layout.
    Mark {
        /// The layout.
        layout: LayoutId,
        /// The mark.
        id: MarkId,
    },
}

/// A field of an entity: the entity and a JSON pointer inside it (RFC 6901, e.g.
/// `"/sheet/gripper"`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PropertyPath {
    /// The entity.
    pub target: EntityPath,
    /// JSON pointer inside the entity; empty for the whole entity.
    pub pointer: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeded_ids_repeat_for_the_same_input() {
        let mut a = SeededIdGen::new("template.flyer", b"input");
        let mut b = SeededIdGen::new("template.flyer", b"input");
        let mut c = SeededIdGen::new("template.flyer", b"other");
        let first: PageId = a.next_id();
        assert_eq!(first, b.next_id());
        assert_ne!(first, c.next_id());
        assert_ne!(first, a.next_id::<PageId>());
        assert_eq!(first.0.get_version_num(), 8);
    }

    #[test]
    fn asset_ids_and_counts() {
        assert!(AssetId::new("press.offset-70x100").is_ok());
        assert!(AssetId::new("Press").is_err());
        assert!(AssetId::new("-x").is_err());
        assert!(AssetId::new("").is_err());
        assert_eq!(serde_json::to_string(&Count::Auto).unwrap(), "\"auto\"");
        assert_eq!(serde_json::from_str::<Count>("4").unwrap(), Count::Fixed(4));
        assert!(serde_json::from_str::<Count>("0").is_err());
        assert!(serde_json::from_str::<Count>("\"many\"").is_err());
    }
}
