// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel registry (spec `shell.md` 3.2): the stable ids of all panels, their titles, the zone
//! each one opens in and the least size it needs. The ids are written into the workspace files, so
//! they never change; a panel that no longer exists is removed when a file is read.

use egui::Vec2;

/// The stable id of a panel. In JSON it is the `snake_case` text of [`PanelId::as_str`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PanelId {
    // Core panels (`panels-core.md`).
    Sources,
    Pages,
    PagePreview,
    SheetStrip,
    Inspector,
    Structure,
    Library,
    Issues,
    History,
    Suggestions,
    Quickstart,
    Recent,
    DropArea,
    Examples,
    News,
    // Canvas (`canvas.md`).
    Canvas,
    // Domain panels (`panels-domain.md`).
    Marks,
    VariableData,
    FoldEditor,
    Fold3d,
    SignaturePlan,
    Creep,
    Gang,
    Tiling,
    CutPlan,
    Output,
    OutputPreview,
    Stats,
    Registration,
    Separations,
    // Shell.
    Tasks,
    Settings,
    Shortcuts,
    // Help (`files.md` 9).
    Diagnostics,
    ReportBug,
    // Automation (`hotfolder.md`).
    Hotfolders,
    RuleEditor,
    Queue,
    Log,
    CliGenerator,
}

/// Where a panel opens when the user asks for it (`window.panel`): the side of the main surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    /// Left of the main surface.
    Left,
    /// Right of the main surface.
    Right,
    /// Below the main surface.
    Bottom,
    /// In the main surface.
    Main,
}

impl Zone {
    /// The word a workspace file writes.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Bottom => "bottom",
            Self::Main => "main",
        }
    }

    /// The zone a workspace file names.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Left, Self::Right, Self::Bottom, Self::Main]
            .into_iter()
            .find(|zone| zone.as_str() == text)
    }
}

/// Every panel with its id text, in the order of `shell.md` 3.2.
pub const ALL: [(PanelId, &str); 40] = [
    (PanelId::Sources, "sources"),
    (PanelId::Pages, "pages"),
    (PanelId::PagePreview, "page_preview"),
    (PanelId::SheetStrip, "sheet_strip"),
    (PanelId::Inspector, "inspector"),
    (PanelId::Structure, "structure"),
    (PanelId::Library, "library"),
    (PanelId::Issues, "issues"),
    (PanelId::History, "history"),
    (PanelId::Suggestions, "suggestions"),
    (PanelId::Quickstart, "quickstart"),
    (PanelId::Recent, "recent"),
    (PanelId::DropArea, "drop_area"),
    (PanelId::Examples, "examples"),
    (PanelId::News, "news"),
    (PanelId::Canvas, "canvas"),
    (PanelId::Marks, "marks"),
    (PanelId::VariableData, "variable_data"),
    (PanelId::FoldEditor, "fold_editor"),
    (PanelId::Fold3d, "fold_3d"),
    (PanelId::SignaturePlan, "signature_plan"),
    (PanelId::Creep, "creep"),
    (PanelId::Gang, "gang"),
    (PanelId::Tiling, "tiling"),
    (PanelId::CutPlan, "cut_plan"),
    (PanelId::Output, "output"),
    (PanelId::OutputPreview, "output_preview"),
    (PanelId::Stats, "stats"),
    (PanelId::Registration, "registration"),
    (PanelId::Separations, "separations"),
    (PanelId::Tasks, "tasks"),
    (PanelId::Settings, "settings"),
    (PanelId::Shortcuts, "shortcuts"),
    (PanelId::Diagnostics, "diagnostics"),
    (PanelId::ReportBug, "report_bug"),
    (PanelId::Hotfolders, "hotfolders"),
    (PanelId::RuleEditor, "rule_editor"),
    (PanelId::Queue, "queue"),
    (PanelId::Log, "log"),
    (PanelId::CliGenerator, "cli_generator"),
];

impl PanelId {
    /// The id as written in JSON and in `window.panel { panel }`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        ALL.iter()
            .find(|(panel, _)| *panel == self)
            .map_or("", |(_, text)| text)
    }

    /// The panel with this id text.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        ALL.iter()
            .find(|(_, id)| *id == text)
            .map(|(panel, _)| *panel)
    }

    /// The Fluent id of the title: `panel-<id>-title`, the id with hyphens (`panel-page-preview-title`).
    #[must_use]
    pub fn title_key(self) -> String {
        format!("panel-{}-title", self.as_str().replace('_', "-"))
    }

    /// The zone the panel opens in.
    #[must_use]
    pub fn home(self) -> Zone {
        use PanelId::{
            Canvas, CliGenerator, Creep, CutPlan, Diagnostics, DropArea, Examples, Fold3d,
            FoldEditor, Gang, History, Hotfolders, Inspector, Issues, Library, Log, Marks, News,
            Output, OutputPreview, PagePreview, Pages, Queue, Quickstart, Recent, Registration,
            ReportBug, RuleEditor, Separations, Settings, SheetStrip, Shortcuts, SignaturePlan,
            Sources, Stats, Structure, Suggestions, Tasks, Tiling, VariableData,
        };
        match self {
            Sources | Pages | Structure | Recent | Marks | Hotfolders => Zone::Left,
            Inspector | Library | Issues | History | Suggestions | Examples | News | Fold3d
            | Gang | Tiling | Output | Registration | RuleEditor | Shortcuts | Diagnostics
            | ReportBug => Zone::Right,
            PagePreview | SheetStrip | VariableData | SignaturePlan | Creep | CutPlan | Stats
            | Separations | Tasks | Log | CliGenerator => Zone::Bottom,
            Canvas | Quickstart | DropArea | FoldEditor | OutputPreview | Queue | Settings => {
                Zone::Main
            }
        }
    }

    /// The least size of the panel's body in points (`shell.md` 3.1: a dock is at least 200 wide,
    /// the bottom dock at least 120 high, the main surface at least 320 wide).
    #[must_use]
    pub fn min_size(self) -> Vec2 {
        match self.home() {
            Zone::Main => Vec2::new(320.0, 200.0),
            Zone::Left | Zone::Right => Vec2::new(200.0, 120.0),
            Zone::Bottom => Vec2::new(200.0, 120.0),
        }
    }

    /// The anchor in the manual for `F1` on the panel.
    #[must_use]
    pub fn help_anchor(self) -> String {
        format!("panel-{}", self.as_str().replace('_', "-"))
    }

    /// Whether the panel has its real content yet. The others show a note until the milestone that
    /// builds them (M9, M10, M12).
    #[must_use]
    pub fn implemented(self) -> bool {
        matches!(
            self,
            PanelId::Tasks
                | PanelId::Settings
                | PanelId::Sources
                | PanelId::Pages
                | PanelId::PagePreview
                | PanelId::DropArea
                | PanelId::Quickstart
                | PanelId::Suggestions
                | PanelId::Issues
                | PanelId::Library
                | PanelId::Marks
                | PanelId::Diagnostics
                | PanelId::ReportBug
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spork_i18n::Lang;

    use crate::texts::Texts;

    #[test]
    fn the_zones_round_trip_through_their_words() {
        for zone in [Zone::Left, Zone::Right, Zone::Bottom, Zone::Main] {
            assert_eq!(Zone::parse(zone.as_str()), Some(zone));
        }
        assert_eq!(Zone::parse("sideways"), None);
    }

    #[test]
    fn ids_round_trip_and_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for (panel, text) in ALL {
            assert_eq!(panel.as_str(), text);
            assert_eq!(PanelId::parse(text), Some(panel));
            assert!(seen.insert(text), "{text} twice");
        }
        assert_eq!(PanelId::parse("nope"), None);
        assert_eq!(PanelId::parse(""), None);
    }

    #[test]
    fn every_panel_has_a_title_in_both_languages() {
        for lang in Lang::ALL {
            let texts = Texts::new(lang);
            for (panel, _) in ALL {
                assert!(
                    texts.has(&panel.title_key()),
                    "{lang}: {}",
                    panel.title_key()
                );
            }
        }
    }

    #[test]
    fn the_shell_specs_ids_are_there() {
        // The ids of `shell.md` 3.2, written out once more so a rename shows up here.
        for id in [
            "sources",
            "pages",
            "page_preview",
            "sheet_strip",
            "inspector",
            "structure",
            "library",
            "issues",
            "history",
            "suggestions",
            "quickstart",
            "recent",
            "drop_area",
            "examples",
            "news",
            "canvas",
            "marks",
            "variable_data",
            "fold_editor",
            "fold_3d",
            "signature_plan",
            "creep",
            "gang",
            "tiling",
            "cut_plan",
            "output",
            "output_preview",
            "stats",
            "registration",
            "separations",
            "tasks",
            "settings",
            "shortcuts",
            "diagnostics",
            "report_bug",
            "hotfolders",
            "rule_editor",
            "queue",
            "log",
            "cli_generator",
        ] {
            assert!(PanelId::parse(id).is_some(), "{id}");
        }
        assert_eq!(ALL.len(), 40);
    }

    #[test]
    fn title_keys_use_hyphens() {
        assert_eq!(PanelId::PagePreview.title_key(), "panel-page-preview-title");
        assert_eq!(PanelId::Fold3d.title_key(), "panel-fold-3d-title");
        assert_eq!(PanelId::Tasks.title_key(), "panel-tasks-title");
    }
}
