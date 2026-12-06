// SPDX-License-Identifier: GPL-3.0-or-later

//! M1 toolkit spike (ADR-0017, result in ADR-013): the parts both prototypes share, so
//! that egui and Slint are measured on the same work.
//!
//! - [`units`]: length expressions for the number field,
//! - [`commands`]: command registry and palette search,
//! - [`session`]: state shared by all windows,
//! - [`sheet`]: geometry of the 8 × 8 sheet,
//! - [`thumbs`]: thumbnails from the render worker on a background thread,
//! - [`measure`]: time to first image, pan/zoom drive, frame statistics, report,
//! - [`config`]: command line and lookup of worker, PDFium and test PDF.
//!
//! Nothing here depends on a GUI toolkit or links PDFium (ADR-0014).

pub mod commands;
pub mod config;
pub mod measure;
pub mod session;
pub mod sheet;
pub mod thumbs;
pub mod units;
