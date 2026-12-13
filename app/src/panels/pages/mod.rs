// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel "Pages" (`docs/specs/ui/panels-core.md` 3).

use egui::Context;
use spork_model::SourceId;
use spork_session::DocId;

/// Shows the pages of one source: the filter of the pages panel is set to it (spec 2.4).
pub fn show_source(_ctx: &Context, _doc: DocId, _source: SourceId) {}
