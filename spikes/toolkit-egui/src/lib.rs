// SPDX-License-Identifier: GPL-3.0-or-later

//! M1 toolkit spike, egui candidate (ADR-0017, result in ADR-013).
//!
//! The binary `spike-egui` is a thin shell around [`app::Shell`]; the tests drive the same
//! `Shell` through `egui_kittest` without a window and without the thumbnail loader.

pub mod app;
pub mod camera;
pub mod fonts;
pub mod number_field;
pub mod palette;
pub mod sheet_view;
pub mod texts;
pub mod textures;
