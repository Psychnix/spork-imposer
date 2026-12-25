// SPDX-License-Identifier: GPL-3.0-or-later

//! The areas of the window that `F6` walks through (`docs/specs/ui/shell.md` 3.5): title bar,
//! document row, workspace row, tool options, tool bar, left dock, main area, right dock, bottom
//! dock, status bar and the messages.
//!
//! Every area that is on the screen registers a place in each frame: where it is and which widget
//! takes the keyboard focus when `F6` enters it. The rows and the tool bar register an invisible
//! landmark ([`landmark`]) that takes the focus; the docks name the tab of their first group. `F6`
//! then finds the area that has the focus now by the place of the focused widget and moves on to
//! the next one that is on the screen.

use egui::{Context, Id, Rect, Role, Sense, Stroke, Ui, WidgetInfo};

use crate::design;
use crate::design::Tokens;
use crate::design::tokens::radius;
use crate::panels::Zone;
use crate::texts::Texts;

/// An area, in the order of the cycle of `F6`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Area {
    /// The card "Wiederherstellung" of the start workspace, while it is there (`files.md` 3.4).
    Recovery,
    /// The title bar with the menu.
    Title,
    /// The row of the document tabs.
    Documents,
    /// The row of the workspaces.
    Workspaces,
    /// The tool options.
    ToolOptions,
    /// The tool bar.
    Toolbar,
    /// The dock left of the main area.
    Left,
    /// The main area.
    Main,
    /// The dock right of the main area.
    Right,
    /// The dock below the main area.
    Bottom,
    /// The status bar.
    Status,
    /// The messages (toasts).
    Toasts,
}

impl Area {
    /// All areas in the order of the cycle.
    pub const ALL: [Area; 12] = [
        Area::Recovery,
        Area::Title,
        Area::Documents,
        Area::Workspaces,
        Area::ToolOptions,
        Area::Toolbar,
        Area::Left,
        Area::Main,
        Area::Right,
        Area::Bottom,
        Area::Status,
        Area::Toasts,
    ];

    /// The name in the interface, for the screen reader.
    #[must_use]
    pub fn label_key(self) -> &'static str {
        match self {
            Area::Recovery => "ui-recovery-title",
            Area::Title => "ui-area-title",
            Area::Documents => "ui-area-documents",
            Area::Workspaces => "ui-area-workspaces",
            Area::ToolOptions => "ui-area-tool-options",
            Area::Toolbar => "ui-area-toolbar",
            Area::Left => "ui-area-left",
            Area::Main => "ui-area-main",
            Area::Right => "ui-area-right",
            Area::Bottom => "ui-area-bottom",
            Area::Status => "ui-area-status",
            Area::Toasts => "ui-area-toasts",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Area::Recovery => "recovery",
            Area::Title => "title",
            Area::Documents => "documents",
            Area::Workspaces => "workspaces",
            Area::ToolOptions => "tool-options",
            Area::Toolbar => "toolbar",
            Area::Left => "left",
            Area::Main => "main",
            Area::Right => "right",
            Area::Bottom => "bottom",
            Area::Status => "status",
            Area::Toasts => "toasts",
        }
    }
}

impl From<Zone> for Area {
    fn from(zone: Zone) -> Self {
        match zone {
            Zone::Left => Area::Left,
            Zone::Right => Area::Right,
            Zone::Bottom => Area::Bottom,
            Zone::Main => Area::Main,
        }
    }
}

/// The id of the landmark of an area.
#[must_use]
pub fn landmark_id(area: Area) -> Id {
    Id::unique(("shell-area", area.name()))
}

/// One area on the screen in this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    /// Which area.
    pub area: Area,
    /// Where it is.
    pub rect: Rect,
    /// The widget that takes the focus when `F6` enters the area.
    pub focus: Id,
}

/// The areas that are on the screen, as one frame drew them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Areas {
    found: Vec<Found>,
}

impl Areas {
    /// Notes an area of this frame.
    pub fn push(&mut self, found: Found) {
        self.found.push(found);
    }

    /// Notes the areas of a dock: one place for each group, the focus goes to the first group.
    pub fn extend(&mut self, found: impl IntoIterator<Item = Found>) {
        self.found.extend(found);
    }

    /// The areas that are on the screen, once each, in the order of the cycle.
    #[must_use]
    pub fn present(&self) -> Vec<Area> {
        Area::ALL
            .into_iter()
            .filter(|a| self.found.iter().any(|f| f.area == *a))
            .collect()
    }

    /// The area of the widget that has the keyboard focus; `None` when nothing has it or it is in
    /// none of the areas (a menu, say).
    #[must_use]
    pub fn current(&self, ctx: &Context) -> Option<Area> {
        let focused = ctx.memory(egui::Memory::focused)?;
        // The widget `F6` gave the focus to.
        if let Some(found) = self.found.iter().find(|f| f.focus == focused) {
            return Some(found.area);
        }
        // Any other widget: the smallest area that holds it (the messages lie over the docks).
        let at = ctx.read_response(focused)?.rect.center();
        self.found
            .iter()
            .filter(|f| f.rect.contains(at))
            .min_by(|a, b| a.rect.area().total_cmp(&b.rect.area()))
            .map(|f| f.area)
    }

    /// Where `F6` (`forward`) or `Shift+F6` goes from `from`: the next area that is on the screen,
    /// round the ring. Without a current area `F6` enters at the first and `Shift+F6` at the last.
    #[must_use]
    pub fn step(&self, from: Option<Area>, forward: bool) -> Option<Found> {
        let present = self.present();
        if present.is_empty() {
            return None;
        }
        let at = from.and_then(|a| present.iter().position(|p| *p == a));
        let to = match (at, forward) {
            (None, true) => 0,
            (None, false) => present.len() - 1,
            (Some(i), true) => (i + 1) % present.len(),
            (Some(i), false) => (i + present.len() - 1) % present.len(),
        };
        let area = present[to];
        self.found.iter().find(|f| f.area == area).copied()
    }
}

/// Registers the landmark of an area as the first widget of its panel: it covers the area, takes
/// the keyboard focus for `F6` and shows a focus ring round the area while it has it. It does not
/// take mouse events, so the widgets of the panel work as before.
pub fn landmark(ui: &mut Ui, area: Area, texts: &Texts, t: &Tokens) -> Found {
    let rect = ui.max_rect();
    let id = landmark_id(area);
    let response = ui.interact(rect, id, Sense::focusable_noninteractive());
    let label = texts.get(area.label_key());
    response.widget_info(|| WidgetInfo::labeled(Role::Region, true, &label));
    if response.has_focus() {
        ring(ui, rect, t);
    }
    Found {
        area,
        rect,
        focus: id,
    }
}

/// The ring round an area that has the keyboard focus.
pub fn ring(ui: &Ui, rect: Rect, t: &Tokens) {
    let width = design::current_appearance(ui.ctx()).look.focus_width();
    ui.painter().rect_stroke(
        rect.shrink(width * 0.5),
        radius::FIELD,
        Stroke::new(width, t.accent),
        egui::StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use egui::{Pos2, Vec2};

    use super::*;

    fn found(area: Area, x: f32) -> Found {
        Found {
            area,
            rect: Rect::from_min_size(Pos2::new(x, 0.0), Vec2::splat(10.0)),
            focus: landmark_id(area),
        }
    }

    fn some() -> Areas {
        let mut areas = Areas::default();
        // Drawn in any order, listed in the order of the cycle.
        for (area, x) in [
            (Area::Status, 90.0),
            (Area::Title, 0.0),
            (Area::Main, 40.0),
            (Area::Right, 60.0),
        ] {
            areas.push(found(area, x));
        }
        areas
    }

    #[test]
    fn the_areas_come_in_the_order_of_the_cycle() {
        assert_eq!(
            some().present(),
            [Area::Title, Area::Main, Area::Right, Area::Status]
        );
        // The order is the one of the enum, and `ALL` lists every area once.
        let mut sorted = Area::ALL;
        sorted.sort();
        assert_eq!(sorted, Area::ALL);
        let names: std::collections::HashSet<_> = Area::ALL.iter().map(|a| a.name()).collect();
        assert_eq!(names.len(), Area::ALL.len());
    }

    #[test]
    fn f6_goes_to_the_next_area_that_is_on_the_screen_and_round_the_ring() {
        let areas = some();
        let to = |from, forward| areas.step(from, forward).map(|f| f.area);
        assert_eq!(to(Some(Area::Title), true), Some(Area::Main));
        assert_eq!(to(Some(Area::Main), true), Some(Area::Right));
        assert_eq!(
            to(Some(Area::Status), true),
            Some(Area::Title),
            "round the ring"
        );
        assert_eq!(to(Some(Area::Title), false), Some(Area::Status));
        assert_eq!(to(Some(Area::Right), false), Some(Area::Main));
    }

    #[test]
    fn without_a_current_area_f6_enters_at_the_first_and_shift_f6_at_the_last() {
        let areas = some();
        assert_eq!(areas.step(None, true).map(|f| f.area), Some(Area::Title));
        assert_eq!(areas.step(None, false).map(|f| f.area), Some(Area::Status));
        // An area that is not on the screen (a hidden dock) counts as none.
        assert_eq!(
            areas.step(Some(Area::Left), true).map(|f| f.area),
            Some(Area::Title)
        );
    }

    #[test]
    fn no_areas_no_step() {
        assert_eq!(Areas::default().step(None, true), None);
    }

    #[test]
    fn every_area_has_a_text_in_both_languages() {
        for lang in spork_i18n::Lang::ALL {
            let texts = Texts::new(lang);
            for area in Area::ALL {
                assert!(texts.has(area.label_key()), "{lang}: {}", area.label_key());
            }
        }
    }
}
