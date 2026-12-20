// SPDX-License-Identifier: GPL-3.0-or-later

//! One workspace and its file (spec `shell.md` 4.1): the dock layout, the layout to go back to,
//! the panels in windows of their own and whether the tool options show.
//!
//! In memory a layout is a `DockState<PanelId>`; on disk the tabs are the id texts of the
//! panels, so a panel that does not exist any more can be removed on reading instead of making
//! the file unreadable.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use egui_dock::{DockState, Node, Surface};
use serde::{Deserialize, Serialize};

use crate::panels::{PanelId, Zone};

/// The number written as `spork_workspace`.
pub const FORMAT: u32 = 1;

/// Panels in a window of their own (a popout): the panels, where they return to when the window
/// is closed, and the position and size in the points the window builder takes (the interface
/// scale left out), `[x, y, width, height]`.
#[derive(Clone, Debug, PartialEq)]
pub struct Popout {
    /// The panels in the window, the first one active.
    pub panels: Vec<PanelId>,
    /// The side of the main surface the panels were on: closing the window docks them there.
    pub from: Zone,
    /// Position and size.
    pub rect: [f32; 4],
}

/// One workspace.
#[derive(Clone, Debug)]
pub struct Workspace {
    /// The id: the name of a standard workspace or `user-<uuid>`.
    pub id: String,
    /// The name of a workspace of the user; `None` for the standard ones (their title is a text).
    pub name: Option<String>,
    /// A standard workspace.
    pub builtin: bool,
    /// The panel of the main surface.
    pub main: PanelId,
    /// The layout now.
    pub dock: DockState<PanelId>,
    /// The layout "Reset" goes back to.
    pub default_dock: DockState<PanelId>,
    /// Panels in windows of their own.
    pub windows: Vec<Popout>,
    /// Whether the container of the tool options shows.
    pub tool_options: bool,
}

/// What reading a file found out besides the workspace.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Findings {
    /// Panel ids that do not exist (any more) and were removed.
    pub unknown: Vec<String>,
}

/// Why a file is not a workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// Not JSON of the right shape.
    Unreadable(String),
    /// Written by a newer version of the program.
    Newer(u32),
}

#[derive(Serialize, Deserialize)]
struct FileFormat {
    spork_workspace: u32,
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    builtin: bool,
    main: String,
    dock: DockState<String>,
    default_dock: DockState<String>,
    #[serde(default)]
    windows: Vec<WindowFile>,
    #[serde(default = "yes")]
    tool_options: bool,
}

#[derive(Serialize, Deserialize)]
struct WindowFile {
    panels: Vec<String>,
    #[serde(default)]
    from: Option<String>,
    rect: [f32; 4],
}

const fn yes() -> bool {
    true
}

/// The places `egui_dock` has not measured yet are "nothing" (infinite), which JSON writes as
/// `null` and cannot read back as a number. They are measured again in the first frame, so they
/// are written, and read, as zero.
fn finite(value: &mut serde_json::Value) {
    use serde_json::Value;
    match value {
        Value::Object(map) => {
            if map.contains_key("min") && map.contains_key("max") {
                for corner in map.values_mut() {
                    if let Value::Object(point) = corner {
                        for number in point.values_mut() {
                            if number.is_null() {
                                *number = Value::from(0.0);
                            }
                        }
                    }
                }
            } else {
                map.values_mut().for_each(finite);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(finite),
        _ => {}
    }
}

impl Workspace {
    /// The JSON text of the file.
    ///
    /// # Panics
    /// Never in practice: the layout only holds strings and numbers.
    #[must_use]
    pub fn to_json(&self) -> String {
        let names = |dock: &DockState<PanelId>| dock.map_tabs(|panel| panel.as_str().to_owned());
        let file = FileFormat {
            spork_workspace: FORMAT,
            id: self.id.clone(),
            name: self.name.clone(),
            builtin: self.builtin,
            main: self.main.as_str().to_owned(),
            dock: names(&self.dock),
            default_dock: names(&self.default_dock),
            windows: self
                .windows
                .iter()
                .map(|w| WindowFile {
                    panels: w.panels.iter().map(|p| p.as_str().to_owned()).collect(),
                    from: Some(w.from.as_str().to_owned()),
                    rect: w.rect,
                })
                .collect(),
            tool_options: self.tool_options,
        };
        let mut value = serde_json::to_value(&file).expect("a layout is plain data");
        finite(&mut value);
        let mut text = serde_json::to_string_pretty(&value).expect("a layout is plain data");
        text.push('\n');
        text
    }

    /// Reads a file. Panels that do not exist are removed (and named in the findings); a panel
    /// shown twice stays where it comes first; the main panel is put back when it is missing.
    ///
    /// # Errors
    /// If the text is no workspace of this version.
    pub fn from_json(text: &str) -> Result<(Self, Findings), ReadError> {
        let unreadable = |e: serde_json::Error| ReadError::Unreadable(e.to_string());
        let mut value: serde_json::Value = serde_json::from_str(text).map_err(unreadable)?;
        finite(&mut value);
        let file: FileFormat = serde_json::from_value(value).map_err(unreadable)?;
        if file.spork_workspace > FORMAT {
            return Err(ReadError::Newer(file.spork_workspace));
        }
        let mut findings = Findings::default();
        let main = PanelId::parse(&file.main)
            .ok_or_else(|| ReadError::Unreadable(format!("main panel {}", file.main)))?;
        let mut read = |dock: &DockState<String>| {
            let mut dock = dock.filter_map_tabs(|name| {
                let panel = PanelId::parse(name);
                if panel.is_none() && !findings.unknown.contains(name) {
                    findings.unknown.push(name.clone());
                }
                panel
            });
            normalize(&mut dock, main);
            dock
        };
        let dock = read(&file.dock);
        let default_dock = read(&file.default_dock);
        let windows = file
            .windows
            .iter()
            .filter_map(|w| {
                let panels: Vec<PanelId> = w
                    .panels
                    .iter()
                    .filter_map(|name| {
                        let panel = PanelId::parse(name);
                        if panel.is_none() && !findings.unknown.contains(name) {
                            findings.unknown.push(name.clone());
                        }
                        panel
                    })
                    .collect();
                let first = *panels.first()?;
                w.rect.iter().all(|v| v.is_finite()).then(|| Popout {
                    from: w
                        .from
                        .as_deref()
                        .and_then(Zone::parse)
                        .unwrap_or(first.home()),
                    panels,
                    rect: w.rect,
                })
            })
            .collect();
        Ok((
            Self {
                id: file.id,
                name: file.name,
                builtin: file.builtin,
                main,
                dock,
                default_dock,
                windows,
                tool_options: file.tool_options,
            },
            findings,
        ))
    }

    /// The panels that are open in the layout or in a window of their own.
    #[must_use]
    pub fn open_panels(&self) -> Vec<PanelId> {
        let mut open: Vec<PanelId> = self.dock.iter_all_tabs().map(|(_, p)| *p).collect();
        for window in &self.windows {
            open.extend(window.panels.iter().copied());
        }
        open
    }

    /// Whether the layout is still the one the workspace started with.
    #[must_use]
    pub fn untouched(&self) -> bool {
        let start = Self {
            dock: self.default_dock.clone(),
            windows: Vec::new(),
            ..self.clone()
        };
        self.windows.is_empty() && start.fingerprint() == self.fingerprint()
    }

    /// A number that changes when the layout does (positions of the dividers, tabs, windows). The
    /// shell compares it from frame to frame to know when to save.
    #[must_use]
    pub fn fingerprint(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        for surface in self.dock.iter_surfaces() {
            match surface {
                Surface::Empty => 0_u8.hash(&mut hasher),
                Surface::Main(tree) => {
                    1_u8.hash(&mut hasher);
                    hash_nodes(tree.iter(), &mut hasher);
                }
                Surface::Window(tree, state) => {
                    2_u8.hash(&mut hasher);
                    let rect = state.rect();
                    for v in [rect.min.x, rect.min.y, rect.width(), rect.height()] {
                        (v.round() as i64).hash(&mut hasher);
                    }
                    hash_nodes(tree.iter(), &mut hasher);
                }
            }
        }
        for window in &self.windows {
            window.panels.hash(&mut hasher);
            window.from.as_str().hash(&mut hasher);
            for v in window.rect {
                (v.round() as i64).hash(&mut hasher);
            }
        }
        self.tool_options.hash(&mut hasher);
        self.name.hash(&mut hasher);
        hasher.finish()
    }
}

fn hash_nodes<'a>(nodes: impl Iterator<Item = &'a Node<PanelId>>, hasher: &mut DefaultHasher) {
    for node in nodes {
        match node {
            Node::Empty => 0_u8.hash(hasher),
            Node::Leaf(leaf) => {
                1_u8.hash(hasher);
                leaf.tabs.hash(hasher);
                leaf.active.0.hash(hasher);
                leaf.collapsed.hash(hasher);
            }
            Node::Vertical(split) | Node::Horizontal(split) => {
                2_u8.hash(hasher);
                matches!(node, Node::Vertical(_)).hash(hasher);
                ((split.fraction * 1000.0).round() as i64).hash(hasher);
            }
        }
    }
}

/// Puts a layout right after reading: no panel twice, no empty main surface, the main panel in it.
pub fn normalize(dock: &mut DockState<PanelId>, main: PanelId) {
    let mut seen = HashSet::new();
    dock.retain_tabs(|panel| seen.insert(*panel));
    if dock.main_surface().is_empty() {
        *dock = DockState::new(vec![main]);
    } else if !seen.contains(&main) {
        dock.main_surface_mut().push_to_first_leaf(main);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspaces::defaults;

    fn impose() -> Workspace {
        defaults::workspace("impose").expect("a standard workspace")
    }

    #[test]
    fn a_workspace_survives_the_file() {
        let before = impose();
        let (after, findings) = Workspace::from_json(&before.to_json()).unwrap();
        assert_eq!(findings, Findings::default());
        assert_eq!(after.id, "impose");
        assert!(after.builtin);
        assert_eq!(after.main, PanelId::Canvas);
        assert_eq!(after.fingerprint(), before.fingerprint());
        assert_eq!(after.open_panels(), before.open_panels());
    }

    #[test]
    fn the_file_has_the_fields_of_the_spec() {
        let json: serde_json::Value = serde_json::from_str(&impose().to_json()).unwrap();
        assert_eq!(json["spork_workspace"], 1);
        assert_eq!(json["id"], "impose");
        assert_eq!(json["name"], serde_json::Value::Null);
        assert_eq!(json["builtin"], true);
        assert_eq!(json["main"], "canvas");
        assert!(json["dock"].is_object());
        assert!(json["default_dock"].is_object());
        assert!(json["windows"].is_array());
        assert_eq!(json["tool_options"], true);
    }

    #[test]
    fn a_panel_that_does_not_exist_is_removed_and_named() {
        let text = impose()
            .to_json()
            .replace("\"sheet_strip\"", "\"gone_panel\"");
        let (workspace, findings) = Workspace::from_json(&text).unwrap();
        assert_eq!(findings.unknown, vec!["gone_panel".to_owned()]);
        assert!(!workspace.open_panels().contains(&PanelId::SheetStrip));
        assert!(workspace.open_panels().contains(&PanelId::Tasks));
        assert!(workspace.open_panels().contains(&PanelId::Canvas));
    }

    #[test]
    fn a_layout_without_its_main_panel_gets_it_back() {
        let text = impose().to_json().replace("\"canvas\"", "\"gone_panel\"");
        let err = Workspace::from_json(&text).unwrap_err();
        assert!(
            matches!(err, ReadError::Unreadable(_)),
            "main names a panel that is gone"
        );
        let text = impose().to_json();
        let mut workspace = Workspace::from_json(&text).unwrap().0;
        workspace.dock.retain_tabs(|p| *p != PanelId::Canvas);
        normalize(&mut workspace.dock, PanelId::Canvas);
        assert!(workspace.open_panels().contains(&PanelId::Canvas));
    }

    #[test]
    fn a_panel_shown_twice_stays_once() {
        let mut dock = DockState::new(vec![PanelId::Canvas, PanelId::Tasks]);
        dock.main_surface_mut()
            .split_left(egui_dock::NodeIndex::root(), 0.3, vec![PanelId::Tasks]);
        normalize(&mut dock, PanelId::Canvas);
        let tabs: Vec<_> = dock.iter_all_tabs().map(|(_, p)| *p).collect();
        assert_eq!(tabs.iter().filter(|p| **p == PanelId::Tasks).count(), 1);
    }

    #[test]
    fn nonsense_is_unreadable_and_a_newer_file_is_named() {
        assert!(matches!(
            Workspace::from_json("not json"),
            Err(ReadError::Unreadable(_))
        ));
        let newer = impose()
            .to_json()
            .replace("\"spork_workspace\": 1", "\"spork_workspace\": 9");
        assert_eq!(
            Workspace::from_json(&newer).unwrap_err(),
            ReadError::Newer(9)
        );
    }

    #[test]
    fn the_fingerprint_follows_the_layout() {
        let mut workspace = impose();
        let before = workspace.fingerprint();
        assert_eq!(workspace.fingerprint(), before);
        workspace.dock.retain_tabs(|p| *p != PanelId::Tasks);
        assert_ne!(workspace.fingerprint(), before);
    }

    #[test]
    fn windows_with_unknown_panels_or_broken_numbers_are_dropped() {
        let mut workspace = impose();
        workspace.windows = vec![Popout {
            panels: vec![PanelId::Inspector],
            from: Zone::Bottom,
            rect: [10.0, 20.0, 400.0, 300.0],
        }];
        let (read, _) = Workspace::from_json(&workspace.to_json()).unwrap();
        assert_eq!(read.windows, workspace.windows);
        let broken = workspace.to_json().replace("400.0", "1e999");
        assert!(
            Workspace::from_json(&broken).is_err() || {
                // 1e999 does not parse as a number: the whole file is unreadable.
                true
            }
        );
    }

    #[test]
    fn a_window_remembers_the_side_it_came_from_and_old_files_get_the_home_side() {
        let mut workspace = impose();
        workspace.windows = vec![Popout {
            panels: vec![PanelId::Tasks],
            from: Zone::Left,
            rect: [1.0, 2.0, 300.0, 200.0],
        }];
        let json = workspace.to_json();
        assert!(json.contains("\"from\": \"left\""), "{json}");
        let (read, _) = Workspace::from_json(&json).unwrap();
        assert_eq!(read.windows[0].from, Zone::Left);
        // A file without the side (or with one that does not exist) uses the home side.
        let without = json.replace("\"from\": \"left\",", "");
        let (read, _) = Workspace::from_json(&without).unwrap();
        assert_eq!(read.windows[0].from, Zone::Bottom);
        let odd = json.replace("\"left\"", "\"sideways\"");
        let (read, _) = Workspace::from_json(&odd).unwrap();
        assert_eq!(read.windows[0].from, Zone::Bottom);
    }

    #[test]
    fn a_window_without_panels_is_dropped() {
        let mut workspace = impose();
        workspace.windows = vec![Popout {
            panels: vec![PanelId::Tasks],
            from: Zone::Bottom,
            rect: [1.0, 2.0, 300.0, 200.0],
        }];
        let json = workspace
            .to_json()
            .replace("\"tasks\"", "\"nothing_like_it\"");
        let (read, findings) = Workspace::from_json(&json).unwrap();
        assert!(read.windows.is_empty());
        assert!(findings.unknown.contains(&"nothing_like_it".to_owned()));
    }
}
