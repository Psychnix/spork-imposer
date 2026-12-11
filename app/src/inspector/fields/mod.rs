// SPDX-License-Identifier: GPL-3.0-or-later

//! The field components (`shell.md` 12.2). Every component sits in the same [`row`]: label,
//! origin symbol, input, unit, message. The components return what the user did as an event;
//! they never talk to the session themselves. The caller sends `set_property` with the revision
//! of its slice (`README` 3.3).

pub mod choice;
pub mod number;
pub mod row;
pub mod text;

pub use choice::{
    Anchor9Field, AssetField, AssetItem, Choice, Segment, Segmented, Select, Switch,
    anchor_name_key,
};
pub use number::{DragPhase, Event as NumberEvent, NumberField, NumberKind, Value};
pub use row::{Ctx, Level, Message, Origin, Row, RowOut};
pub use text::{TextEvent, TextField, TextKind};

#[cfg(test)]
mod choice_tests;
#[cfg(test)]
mod number_tests;
#[cfg(test)]
mod text_tests;
