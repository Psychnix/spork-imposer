// SPDX-License-Identifier: GPL-3.0-or-later

//! Commands of the spike and the search of the command palette (7.1, principle 7).

/// What a command does. The toolkit front ends execute it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Fit the sheet into the view.
    ZoomFit,
    /// Zoom to 100 %.
    Zoom100,
    /// Select the next placement.
    SelectNext,
    /// Select the previous placement.
    SelectPrevious,
    /// Clear the selection.
    SelectNone,
    /// Open or focus the second window.
    OpenSecondWindow,
    /// Move the keyboard focus to the gutter field (a setting found by the palette).
    FocusGutter,
    /// Switch between dark and light theme.
    ToggleTheme,
    /// Set the UI scale (100–200 %).
    UiScale(u16),
    /// Start the pan/zoom measurement.
    StartBenchmark,
    /// Show or hide a panel.
    TogglePanel(Panel),
}

/// The three docked panels of the spike.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Panel {
    /// Page list (left).
    Pages,
    /// Sheet view (centre).
    Sheet,
    /// Inspector (right).
    Inspector,
}

impl Panel {
    /// All panels in display order.
    pub const ALL: [Self; 3] = [Self::Pages, Self::Sheet, Self::Inspector];

    /// German title, also the accessible name of the panel.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Pages => "Seiten",
            Self::Sheet => "Bogen",
            Self::Inspector => "Inspector",
        }
    }
}

/// A registered command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    /// Stable identifier.
    pub id: &'static str,
    /// German title shown in the palette.
    pub title: &'static str,
    /// Further search words.
    pub keywords: &'static str,
    /// Shortcut text, if any.
    pub shortcut: Option<&'static str>,
    /// What it does.
    pub action: Action,
}

/// All commands of the spike.
pub const COMMANDS: &[Command] = &[
    Command {
        id: "view.zoom_fit",
        title: "Ansicht: Bogen einpassen",
        keywords: "zoom fit ganz",
        shortcut: Some("Strg+0"),
        action: Action::ZoomFit,
    },
    Command {
        id: "view.zoom_100",
        title: "Ansicht: Zoom 100 %",
        keywords: "zoom originalgröße",
        shortcut: Some("Strg+1"),
        action: Action::Zoom100,
    },
    Command {
        id: "select.next",
        title: "Auswahl: nächster Nutzen",
        keywords: "weiter select next",
        shortcut: Some("Tab"),
        action: Action::SelectNext,
    },
    Command {
        id: "select.previous",
        title: "Auswahl: vorheriger Nutzen",
        keywords: "zurück select previous",
        shortcut: Some("Umschalt+Tab"),
        action: Action::SelectPrevious,
    },
    Command {
        id: "select.none",
        title: "Auswahl aufheben",
        keywords: "deselect nichts",
        shortcut: Some("Esc"),
        action: Action::SelectNone,
    },
    Command {
        id: "window.second",
        title: "Fenster: zweites Fenster öffnen",
        keywords: "monitor popout lösen",
        shortcut: None,
        action: Action::OpenSecondWindow,
    },
    Command {
        id: "setting.gutter",
        title: "Einstellung: Bundsteg",
        keywords: "steg abstand gutter",
        shortcut: None,
        action: Action::FocusGutter,
    },
    Command {
        id: "view.theme",
        title: "Thema: Hell/Dunkel umschalten",
        keywords: "theme dark light farbe",
        shortcut: None,
        action: Action::ToggleTheme,
    },
    Command {
        id: "view.scale_100",
        title: "UI-Skalierung: 100 %",
        keywords: "scale hidpi größe",
        shortcut: None,
        action: Action::UiScale(100),
    },
    Command {
        id: "view.scale_150",
        title: "UI-Skalierung: 150 %",
        keywords: "scale hidpi größe",
        shortcut: None,
        action: Action::UiScale(150),
    },
    Command {
        id: "view.scale_200",
        title: "UI-Skalierung: 200 %",
        keywords: "scale hidpi größe",
        shortcut: None,
        action: Action::UiScale(200),
    },
    Command {
        id: "spike.benchmark",
        title: "Messung: Pan und Zoom (5 s)",
        keywords: "benchmark fps bildrate",
        shortcut: Some("F9"),
        action: Action::StartBenchmark,
    },
    Command {
        id: "panel.pages",
        title: "Panel: Seiten ein/aus",
        keywords: "panel pages liste",
        shortcut: None,
        action: Action::TogglePanel(Panel::Pages),
    },
    Command {
        id: "panel.inspector",
        title: "Panel: Inspector ein/aus",
        keywords: "panel eigenschaften",
        shortcut: None,
        action: Action::TogglePanel(Panel::Inspector),
    },
];

/// Commands matching `query`, best first. Every query character must appear in order in
/// title or keywords (case-insensitive); word starts and runs score higher. An empty query
/// lists all commands in registry order.
#[must_use]
pub fn search(query: &str) -> Vec<&'static Command> {
    let query: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    if query.is_empty() {
        return COMMANDS.iter().collect();
    }
    let mut hits: Vec<(u32, usize, &'static Command)> = COMMANDS
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let title = score(&query, c.title).map(|s| s + 10);
            let best = title.max(score(&query, c.keywords))?;
            Some((best, i, c))
        })
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    hits.into_iter().map(|(_, _, c)| c).collect()
}

/// Subsequence score of `query` in `text`, or `None` if it does not match.
fn score(query: &[char], text: &str) -> Option<u32> {
    let text: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    let mut total = 0_u32;
    let mut pos = 0;
    let mut previous: Option<usize> = None;
    for &q in query {
        let found = (pos..text.len()).find(|&i| text[i] == q)?;
        let word_start = found == 0 || !text[found - 1].is_alphanumeric();
        total += 1;
        if word_start {
            total += 8;
        }
        if previous.is_some_and(|p| p + 1 == found) {
            total += 5;
        }
        previous = Some(found);
        pos = found + 1;
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique() {
        let mut ids: Vec<_> = COMMANDS.iter().map(|c| c.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), COMMANDS.len());
    }

    #[test]
    fn finds_settings_and_commands() {
        assert_eq!(search("bundsteg")[0].action, Action::FocusGutter);
        assert_eq!(search("Bund")[0].action, Action::FocusGutter);
        assert_eq!(
            search("zweites fenster")[0].action,
            Action::OpenSecondWindow
        );
        assert_eq!(search("einpassen")[0].action, Action::ZoomFit);
        assert_eq!(search("150")[0].action, Action::UiScale(150));
        assert!(search("xyzq").is_empty());
        assert_eq!(search("").len(), COMMANDS.len());
    }
}
