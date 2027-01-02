// SPDX-License-Identifier: GPL-3.0-or-later

//! The items of list commands (spec `commands.md` 1): recent files, UI scales and, as their
//! milestones arrive, formats, mark sets, parts, workspaces and panels. A list without items shows
//! a greyed placeholder in the menu and no hit in the palette.

use serde_json::json;
use spork_model::AssetKind;
use spork_session::{DocId, Settings};

use super::invocation::ListItem;
use crate::panels::suggestions::model::parts;
use crate::panels::{self, PanelId};
use crate::session::State;
use crate::texts::Texts;
use crate::workspaces::Entry;

/// The scales offered by `view.ui_scale` (`settings.ui_scale` allows 0.8 to 2.0).
pub const UI_SCALES: [f64; 7] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 2.0];

/// What lists are made from.
#[derive(Clone, Copy, Debug)]
pub struct ListSource<'a> {
    /// The program settings.
    pub settings: &'a Settings,
    /// The texts of the interface, for the titles of workspaces and panels.
    pub texts: &'a Texts,
    /// The active workspace.
    pub workspace: &'a str,
    /// The workspaces that can be chosen, in the order of the rows.
    pub workspaces: &'a [Entry],
    /// The panels that are open.
    pub panels: &'a [PanelId],
    /// What the app holds, for the parts of the job and the sheet formats.
    pub state: Option<&'a State>,
    /// The active document.
    pub doc: Option<DocId>,
}

impl<'a> ListSource<'a> {
    /// A source without an active workspace and without open panels.
    #[must_use]
    pub fn new(settings: &'a Settings, texts: &'a Texts) -> Self {
        Self {
            settings,
            texts,
            workspace: "",
            workspaces: &[],
            panels: &[],
            state: None,
            doc: None,
        }
    }

    /// The items of the list command `id`; empty for unknown ids and lists that nothing fills yet.
    #[must_use]
    pub fn items(&self, id: &str) -> Vec<ListItem> {
        match id {
            "file.open_recent" => self
                .settings
                .recent_files
                .iter()
                .map(|path| ListItem {
                    label: file_name(path),
                    args: json!({ "path": path }),
                    checked: false,
                })
                .collect(),
            "view.ui_scale" => UI_SCALES
                .iter()
                .map(|scale| ListItem {
                    label: format!("{} %", (scale * 100.0).round()),
                    args: json!({ "scale": scale }),
                    checked: (self.settings.ui_scale - scale).abs() < 0.005,
                })
                .collect(),
            "window.workspace" => self
                .workspaces
                .iter()
                .map(|w| ListItem {
                    label: w.title.clone(),
                    args: json!({ "id": w.id }),
                    checked: self.workspace == w.id,
                })
                .collect(),
            "window.panel" => panels::ALL
                .iter()
                .map(|(panel, id)| ListItem {
                    label: self.texts.get(&panel.title_key()),
                    args: json!({ "panel": id }),
                    checked: self.panels.contains(panel),
                })
                .collect(),
            "pages.assign_part" => self
                .state
                .zip(self.doc)
                .and_then(|(state, doc)| state.store_of(doc))
                .map_or_else(Vec::new, |store| {
                    parts(store)
                        .into_iter()
                        .map(|(part, label)| ListItem {
                            label,
                            args: json!({ "part": part }),
                            checked: false,
                        })
                        .collect()
                }),
            "sheet.format" => self
                .state
                .and_then(|state| state.assets_of(AssetKind::SheetFormat))
                .map_or_else(Vec::new, |assets| {
                    assets
                        .iter()
                        .filter(|a| !a.hidden)
                        .map(|a| ListItem {
                            label: self.texts.library_name(
                                a.layer,
                                a.reference.id.as_str(),
                                &a.name,
                            ),
                            args: json!({ "format": a.reference.id.as_str() }),
                            checked: false,
                        })
                        .collect()
                }),
            _ => Vec::new(),
        }
    }
}

/// The last part of a path, for a menu.
fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_files_show_their_file_name_and_keep_the_path() {
        let settings = Settings {
            recent_files: vec![
                "/jobs/a/Katalog.sporkjob".into(),
                "C:\\x\\y.sporkjob".into(),
            ],
            ..Settings::default()
        };
        let texts = Texts::new(spork_i18n::Lang::En);
        let items = ListSource::new(&settings, &texts).items("file.open_recent");
        assert_eq!(items[0].label, "Katalog.sporkjob");
        assert_eq!(items[0].args["path"], "/jobs/a/Katalog.sporkjob");
        assert_eq!(items[1].label, "y.sporkjob");
    }

    #[test]
    fn the_current_ui_scale_is_checked() {
        let settings = Settings {
            ui_scale: 1.25,
            ..Settings::default()
        };
        let texts = Texts::new(spork_i18n::Lang::En);
        let items = ListSource::new(&settings, &texts).items("view.ui_scale");
        let on: Vec<_> = items
            .iter()
            .filter(|i| i.checked)
            .map(|i| i.label.as_str())
            .collect();
        assert_eq!(on, ["125 %"]);
        assert_eq!(items.len(), UI_SCALES.len());
    }

    #[test]
    fn lists_without_a_source_are_empty() {
        let settings = Settings::default();
        let texts = Texts::new(spork_i18n::Lang::En);
        let src = ListSource::new(&settings, &texts);
        for id in ["sheet.format", "marks.apply_set", "nothing"] {
            assert!(src.items(id).is_empty(), "{id}");
        }
    }

    #[test]
    fn the_workspaces_and_panels_are_listed_with_the_active_ones_checked() {
        let settings = Settings::default();
        let texts = Texts::new(spork_i18n::Lang::De);
        let entries: Vec<Entry> = crate::workspaces::STANDARD
            .iter()
            .map(|w| Entry {
                id: w.id.to_owned(),
                title: texts.get(w.title),
            })
            .collect();
        let src = ListSource {
            workspace: "impose",
            workspaces: &entries,
            panels: &[PanelId::Tasks],
            ..ListSource::new(&settings, &texts)
        };
        let workspaces = src.items("window.workspace");
        assert_eq!(workspaces.len(), crate::workspaces::STANDARD.len());
        let on: Vec<_> = workspaces.iter().filter(|i| i.checked).collect();
        assert_eq!(on.len(), 1);
        assert_eq!(on[0].args["id"], "impose");
        assert_eq!(on[0].label, "Ausschießen");
        let panels = src.items("window.panel");
        assert_eq!(panels.len(), panels::ALL.len(), "every panel is listed");
        let open: Vec<_> = panels.iter().filter(|i| i.checked).collect();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].args["panel"], "tasks");
    }
}
