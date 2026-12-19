// SPDX-License-Identifier: GPL-3.0-or-later

//! The field components (`shell.md` 12.2). Every component sits in the same [`row`]: label,
//! origin symbol, input, unit, message. The components return what the user did as an event;
//! they never talk to the session themselves. The caller sends `set_property` with the revision
//! of its slice (`README` 3.3).

pub mod choice;
pub mod color;
pub mod group;
pub mod list;
pub mod number;
pub mod refs;
pub mod row;
pub mod text;

pub use choice::{
    Anchor9Field, AssetField, AssetItem, Choice, Segment, Segmented, Select, Switch,
    anchor_name_key, combo,
};
pub use color::{ColorEvent, ColorField, Kind as ColorKind, swatch};
pub use group::{GroupEvent, How, LinkedInsets, PointField, SizeField};
pub use list::{ListEvent, ListField, TagsField};
pub use number::{DragPhase, Event as NumberEvent, NumberField, NumberKind, Value};
pub use refs::{PageDrag, PageRefEvent, PageRefField, PresetEvent, PresetHeader};
pub use row::{Ctx, Level, Menu, Message, Origin, Row, RowOut};
pub use text::{TextEvent, TextField, TextKind};

#[cfg(test)]
mod choice_tests;
#[cfg(test)]
mod color_tests;
#[cfg(test)]
mod group_tests;
#[cfg(test)]
mod list_tests;
#[cfg(test)]
mod number_tests;
#[cfg(test)]
mod refs_tests;
#[cfg(test)]
mod row_tests;
#[cfg(test)]
mod text_tests;
