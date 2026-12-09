// SPDX-License-Identifier: GPL-3.0-or-later

//! PDF analysis and composition. Linked only by the CLI, never by the app or the service.

pub mod analyze;
pub mod compose;
pub mod drawing;
pub mod fonts;
pub mod image;
pub mod marks;
pub mod spike;
pub mod writer;
