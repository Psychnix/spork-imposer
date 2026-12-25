// SPDX-License-Identifier: GPL-3.0-or-later

//! The canvas core: coordinate spaces, arrangement of sheet sides, scene, hit test, snapping
//! and gestures that turn into session commands (spec `canvas`). It depends on no toolkit; the
//! app draws and feeds input events.

pub mod align;
pub mod arrange;
pub mod dimension;
pub mod gesture;
pub mod gutter;
pub mod hit;
pub mod menu;
pub mod payload;
pub mod place;
pub mod push;
pub mod ruler;
pub mod scene;
pub mod snap;
pub mod viewport;

pub use arrange::{Arrangement, Overview, Panel, SideMode};
pub use gutter::{Grab, GutterTarget, Param, binding_of, gutter_target};
pub use ruler::{Measure, Ruler, Tick, major_step, measure, ticks};
pub use scene::{EdgeRole, GuideView, Gutter, MarkView, Scene, SlotView};
pub use viewport::{ScreenPoint, ScreenSize, Viewport};
