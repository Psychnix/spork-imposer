// SPDX-License-Identifier: GPL-3.0-or-later

//! The panels of the shell (spec `shell.md` 3; one folder per panel). The registry names all of
//! them ([`registry`]); the tasks panel and the settings page belong to M7, the others come with M9, M10 and M12 and
//! show a note until then.

pub mod cli_generator;
pub mod creep;
pub mod cut_plan;
pub mod diagnostics;
pub mod examples;
pub mod fold_3d;
pub mod fold_editor;
pub mod frame;
pub mod gang;
pub mod history;
pub mod hotfolders;
pub mod inspector;
pub mod issues;
pub mod library;
pub mod log;
pub mod marks;
pub mod output;
pub mod page_preview;
pub mod pages;
pub mod queue;
pub mod quickstart;
pub mod recent;
pub mod recovery;
pub mod registration;
pub mod registry;
pub mod report_bug;
pub mod rule_editor;
pub mod separations;
pub mod settings;
pub mod sheet_strip;
pub mod signature_plan;
pub mod sources;
pub mod stats;
pub mod structure;
pub mod suggestions;
pub mod tasks;
pub mod tiling;
pub mod variable_data;

pub use registry::{ALL, PanelId, Zone};
