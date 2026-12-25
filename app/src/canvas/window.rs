// SPDX-License-Identifier: GPL-3.0-or-later

//! What one window of the canvas owns (spec `canvas.md` 12, second row): the view mode, the
//! side mode that goes beyond front and back, the overlays, the snap switches. The session owns
//! the rest of the view (selection, active sheet and side, tool); zoom and position live in the
//! viewport of the window ([`super::Canvas`]).
//!
//! The commands `view.mode.*`, `view.overlay.*`, `view.overlay_preset.*`, `view.side.*`,
//! `view.snap.*` and `view.zoom_*` change this state ([`Change`]); the menus read it back for
//! their check marks.

use serde_json::{Value, json};
use spork_canvas::SideMode;
use spork_canvas::dimension::{Edge, Kind};
use spork_canvas::place::Reference;
use spork_canvas::snap::SnapSettings;
use spork_geom::{Length, Side};
use spork_model::layout::GuideOrientation;
use spork_session::Units;
use spork_session::defaults::Art;

/// What the canvas shows (spec 2, `view.mode.<name>`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    /// The active sheet.
    #[default]
    Sheet,
    /// All sheets as a grid.
    Overview,
    /// The pages in reading order.
    Reader,
    /// The sheet as a wireframe with page numbers.
    Scheme,
    /// The sheet as the output file shows it.
    OutputPreview,
    /// Placeholder until the separation worker exists.
    Separations,
}

impl Mode {
    /// All modes; the key `1` to `6` of each is its position plus one.
    pub const ALL: [Self; 6] = [
        Self::Sheet,
        Self::Overview,
        Self::Reader,
        Self::Scheme,
        Self::OutputPreview,
        Self::Separations,
    ];

    /// The word of `view.mode.<name>`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sheet => "sheet",
            Self::Overview => "overview",
            Self::Reader => "reader",
            Self::Scheme => "scheme",
            Self::OutputPreview => "output_preview",
            Self::Separations => "separations",
        }
    }

    /// The mode a command word names.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == name)
    }

    /// The Fluent key of the mode in the header's list.
    #[must_use]
    pub fn text_key(self) -> String {
        format!("canvas-mode-{}", self.name().replace('_', "-"))
    }

    /// The modes that show one sheet and so have sides, rulers and gestures.
    #[must_use]
    pub const fn shows_a_sheet(self) -> bool {
        matches!(self, Self::Sheet | Self::Scheme | Self::OutputPreview)
    }
}

/// Which sides are shown beyond "the active side" (`view.side.side_by_side`,
/// `view.side.see_through`; spec 12 first bullet).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pair {
    /// One side: the active side of the session.
    #[default]
    Single,
    /// Front and back at the same scale.
    SideBySide,
    /// The front with the back faintly behind it.
    SeeThrough,
}

impl Pair {
    /// The word the saved state of a window uses (`view.side.<name>` for the two pairs).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::SideBySide => "side_by_side",
            Self::SeeThrough => "see_through",
        }
    }

    /// The pair a saved word names.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Single, Self::SideBySide, Self::SeeThrough]
            .into_iter()
            .find(|p| p.name() == name)
    }

    /// The side mode of the canvas core for the side the session shows.
    #[must_use]
    pub const fn side_mode(self, active: Side) -> SideMode {
        match (self, active) {
            (Self::SideBySide, _) => SideMode::SideBySide,
            (Self::SeeThrough, _) => SideMode::SeeThrough,
            (Self::Single, Side::Front) => SideMode::Front,
            (Self::Single, Side::Back) => SideMode::Back,
        }
    }
}

/// One overlay (spec 4.1, `view.overlay.<name>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Overlay {
    /// Page images; off is the wireframe.
    Thumbnails,
    /// Folio and source page at the foot of each slot.
    Folios,
    /// Outline of the bleed.
    Bleed,
    /// Dimensions of gutters, margins and selected slots.
    Dimensions,
    /// Cut lines.
    CutLines,
    /// Fold lines.
    FoldLines,
    /// Marks.
    Marks,
    /// Printable area and plate.
    Printable,
    /// Gripper margin.
    Gripper,
    /// Grain arrow.
    Grain,
    /// Creep arrows.
    Creep,
    /// Head triangle.
    Head,
    /// Rulers.
    Rulers,
    /// Guides.
    Guides,
    /// Grid over the paper.
    Grid,
    /// Check badges.
    Issues,
    /// Mini navigator.
    Navigator,
}

impl Overlay {
    /// All overlays in the order of the table in spec 4.1.
    pub const ALL: [Self; 17] = [
        Self::Thumbnails,
        Self::Folios,
        Self::Bleed,
        Self::Dimensions,
        Self::CutLines,
        Self::FoldLines,
        Self::Marks,
        Self::Printable,
        Self::Gripper,
        Self::Grain,
        Self::Creep,
        Self::Head,
        Self::Rulers,
        Self::Guides,
        Self::Grid,
        Self::Issues,
        Self::Navigator,
    ];

    /// The word of `view.overlay.<name>`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Thumbnails => "thumbnails",
            Self::Folios => "folios",
            Self::Bleed => "bleed",
            Self::Dimensions => "dimensions",
            Self::CutLines => "cut_lines",
            Self::FoldLines => "fold_lines",
            Self::Marks => "marks",
            Self::Printable => "printable",
            Self::Gripper => "gripper",
            Self::Grain => "grain",
            Self::Creep => "creep",
            Self::Head => "head",
            Self::Rulers => "rulers",
            Self::Guides => "guides",
            Self::Grid => "grid",
            Self::Issues => "issues",
            Self::Navigator => "navigator",
        }
    }

    /// The overlay a command word names.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|o| o.name() == name)
    }

    const fn bit(self) -> u32 {
        1 << (self as u32)
    }
}

/// A set of overlays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Overlays(u32);

impl Overlays {
    /// No overlay.
    pub const NONE: Self = Self(0);

    /// The overlays of a preset (spec 4.2).
    #[must_use]
    pub fn preset(preset: Preset) -> Self {
        use Overlay::{
            Bleed, CutLines, Dimensions, FoldLines, Folios, Gripper, Guides, Head, Issues, Marks,
            Navigator, Printable, Rulers, Thumbnails,
        };
        let minimal = [Thumbnails, Marks, Guides, Rulers];
        let standard = [
            Folios, Bleed, CutLines, FoldLines, Printable, Gripper, Head, Issues, Dimensions,
            Navigator,
        ];
        match preset {
            Preset::Minimal => minimal.into_iter().collect(),
            Preset::Standard => minimal.into_iter().chain(standard).collect(),
            Preset::All => Overlay::ALL.into_iter().collect(),
        }
    }

    /// Whether `overlay` is in the set.
    #[must_use]
    pub const fn contains(self, overlay: Overlay) -> bool {
        self.0 & overlay.bit() != 0
    }

    /// Puts `overlay` in or takes it out.
    pub fn set(&mut self, overlay: Overlay, on: bool) {
        if on {
            self.0 |= overlay.bit();
        } else {
            self.0 &= !overlay.bit();
        }
    }

    /// Switches `overlay`.
    pub fn toggle(&mut self, overlay: Overlay) {
        self.0 ^= overlay.bit();
    }

    /// The preset this set equals, if any (spec 4.2: otherwise the header says "Own").
    #[must_use]
    pub fn matching_preset(self) -> Option<Preset> {
        Preset::ALL.into_iter().find(|&p| Self::preset(p) == self)
    }
}

impl FromIterator<Overlay> for Overlays {
    fn from_iter<T: IntoIterator<Item = Overlay>>(iter: T) -> Self {
        let mut set = Self::NONE;
        for overlay in iter {
            set.set(overlay, true);
        }
        set
    }
}

/// A preset of overlays (spec 4.2, `view.overlay_preset.<name>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    /// Thumbnails, marks, guides, rulers.
    Minimal,
    /// The default.
    Standard,
    /// Everything.
    All,
}

impl Preset {
    /// The presets in the order of the list.
    pub const ALL: [Self; 3] = [Self::Minimal, Self::Standard, Self::All];

    /// The word of `view.overlay_preset.<name>`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Minimal => "minimal",
            Self::Standard => "standard",
            Self::All => "all",
        }
    }

    /// The preset a command word names.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }
}

/// A snap switch (`view.snap.<name>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snap {
    /// Guides.
    Guides,
    /// Trim and bleed edges of other slots.
    Slots,
    /// Paper edges.
    Paper,
    /// Centres.
    Centres,
    /// The printable area.
    Printable,
}

impl Snap {
    /// The switch a command word names.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "guides" => Some(Self::Guides),
            "slots" => Some(Self::Slots),
            "paper" => Some(Self::Paper),
            "centres" => Some(Self::Centres),
            "printable" => Some(Self::Printable),
            _ => None,
        }
    }
}

/// A zoom command (`view.zoom_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zoom {
    /// The next step in.
    In,
    /// The next step out.
    Out,
    /// Fit the whole arrangement.
    Fit,
    /// 100 %.
    Actual,
    /// Fit the selection (the selected slots and marks).
    Selection,
    /// Fit one mark of the shown sheet, whatever the selection holds: the panel "Marken" asks for
    /// it together with the selection, which the session confirms only a moment later.
    Mark(spork_model::MarkId),
}

/// What the commands on the guides of the layout do (they need the sheet, so the canvas does
/// them with its next frame).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuideOp {
    /// Lock all guides, or unlock them when all are locked already.
    Lock,
    /// Delete all guides that are not locked.
    Clear,
}

/// Where the context menu of the block puts the block (spec `ui/canvas` 9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// In the middle of the printable area.
    Center,
    /// At the gripper edge.
    Gripper,
    /// At the side lay.
    SideLay,
}

/// What a command of a context menu does: it names the item the menu was opened on, so it needs
/// the sheet, and the canvas does it with its next frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemOp {
    /// Lock the guide with this index, or unlock it when it is locked.
    LockGuide(usize),
    /// Delete the guide with this index.
    DeleteGuide(usize),
    /// Put the block of slots there.
    AlignBlock(Align),
    /// Open the field of a dimension (`canvas.edit_value`).
    EditValue(Side, Kind),
    /// The two selected slots swap their pages (`sheet.slots.swap`).
    SwapSlots,
}

/// What a `view.*` command asks of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Show another view mode.
    Mode(Mode),
    /// Switch one overlay.
    Overlay(Overlay),
    /// Switch one overlay on (it stays on when it is).
    Reveal(Overlay),
    /// Take the overlays of a preset.
    Preset(Preset),
    /// Switch between one side and the pair: the same pair again goes back to one side.
    Pair(Pair),
    /// Show one side again (front or back chosen).
    Single,
    /// Switch a snap target.
    Snap(Snap),
    /// Change the zoom.
    Zoom(Zoom),
    /// Do something to all guides of the layout.
    Guides(GuideOp),
    /// Do something to the item a context menu was opened on.
    Item(ItemOp),
}

/// The snap tolerance the field takes, in pixels (spec 6.1).
pub const TOLERANCE: (f64, f64) = (2.0, 20.0);

/// What the commands `sheet.align.*` align to (spec 6.1, "Bezug").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlignTo {
    /// The bounding box of the selected trimmed sizes.
    #[default]
    Selection,
    /// The paper.
    Sheet,
    /// The printable area.
    Printable,
}

impl AlignTo {
    /// In the order of the list.
    pub const ALL: [Self; 3] = [Self::Selection, Self::Sheet, Self::Printable];

    /// The Fluent key of its name.
    #[must_use]
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Selection => "canvas-align-selection",
            Self::Sheet => "canvas-align-sheet",
            Self::Printable => "canvas-align-printable",
        }
    }
}

/// What the options of the tools hold (spec 6): the values belong to the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Tools {
    /// The kind of mark the tool Mark places (6.5).
    pub mark: Art,
    /// The box the marks of the tools Mark and Text hang on (6.5, 6.8).
    pub reference: Reference,
    /// The text the tool Text places (6.8).
    pub text: String,
    /// Its size in points (6.8).
    pub text_size: f64,
    /// The direction of the guides of the tool Guide: a press gives this one, with `Shift` the
    /// other (6.6).
    pub guide: GuideOrientation,
    /// The unit of the tool Measure; the unit of the settings while there is none (6.7).
    pub measure_unit: Option<Units>,
    /// What `sheet.align.*` aligns to (6.1).
    pub align: AlignTo,
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            mark: Art::Registration,
            reference: Reference::Sheet,
            text: "{job.name}".to_owned(),
            text_size: 8.0,
            guide: GuideOrientation::Vertical,
            measure_unit: None,
            align: AlignTo::default(),
        }
    }
}

/// What the options of the tools ask the window for.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// The kind of mark of the tool Mark.
    Mark(Art),
    /// The box of the marks.
    Reference(Reference),
    /// What `sheet.align.*` aligns to.
    Align(AlignTo),
    /// The text of the tool Text.
    Text(String),
    /// The size of that text in points.
    TextSize(f64),
    /// The direction of the guides.
    Guide(GuideOrientation),
    /// The unit of the tool Measure.
    MeasureUnit(Option<Units>),
    /// The tolerance of the snapping in pixels.
    Tolerance(f64),
    /// Slots in the way give way.
    PushNeighbours(bool),
    /// Add a guide at this ruler coordinate: the canvas does it with its next frame, which
    /// knows the sheet.
    AddGuide(Length),
}

/// The state of one canvas window.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowView {
    /// View mode.
    pub mode: Mode,
    /// Sides beyond the active one.
    pub pair: Pair,
    /// Overlays.
    pub overlays: Overlays,
    /// Snap targets and tolerance.
    pub snap: SnapSettings,
    /// Slots in the way give way (spec 6.1); off by default.
    pub push_neighbours: bool,
    /// What the options of the tools hold.
    pub tools: Tools,
}

impl Default for WindowView {
    fn default() -> Self {
        Self {
            mode: Mode::Sheet,
            pair: Pair::Single,
            overlays: Overlays::preset(Preset::Standard),
            snap: SnapSettings::default(),
            push_neighbours: false,
            tools: Tools::default(),
        }
    }
}

impl WindowView {
    /// Applies what an option of a tool asks for. A guide to add is not the window's to make:
    /// it is handed back to the caller.
    #[must_use]
    pub fn edit(&mut self, edit: Edit) -> Option<Length> {
        match edit {
            // Only a kind that can hang on a box of the sheet is placed by a click.
            Edit::Mark(art) if art.on_a_box() => self.tools.mark = art,
            Edit::Mark(_) => {}
            Edit::Reference(reference) => self.tools.reference = reference,
            Edit::Align(to) => self.tools.align = to,
            Edit::Text(text) => self.tools.text = text,
            Edit::TextSize(size) => self.tools.text_size = size,
            Edit::Guide(orientation) => self.tools.guide = orientation,
            Edit::MeasureUnit(unit) => self.tools.measure_unit = unit,
            Edit::Tolerance(px) => self.snap.tolerance_px = px.clamp(TOLERANCE.0, TOLERANCE.1),
            Edit::PushNeighbours(on) => self.push_neighbours = on,
            Edit::AddGuide(position) => return Some(position),
        }
        None
    }

    /// Applies a change that is not about the zoom (the zoom lives in the viewport).
    pub fn apply(&mut self, change: Change) {
        match change {
            Change::Mode(mode) => self.mode = mode,
            Change::Overlay(overlay) => self.overlays.toggle(overlay),
            Change::Reveal(overlay) => self.overlays.set(overlay, true),
            Change::Preset(preset) => self.overlays = Overlays::preset(preset),
            Change::Pair(pair) => {
                self.pair = if self.pair == pair {
                    Pair::Single
                } else {
                    pair
                };
            }
            Change::Single => self.pair = Pair::Single,
            Change::Snap(snap) => {
                let flag = match snap {
                    Snap::Guides => &mut self.snap.guides,
                    Snap::Slots => &mut self.snap.slots,
                    Snap::Paper => &mut self.snap.paper,
                    Snap::Centres => &mut self.snap.centres,
                    Snap::Printable => &mut self.snap.printable,
                };
                *flag = !*flag;
            }
            Change::Zoom(_) | Change::Guides(_) | Change::Item(_) => {}
        }
    }

    /// Whether the check mark of a `view.*` command is on (`id` is the command that runs, so
    /// the alias targets, not the aliases). `None` for a command without a window state.
    #[must_use]
    pub fn checked(&self, id: &str, active: Side) -> Option<bool> {
        if let Some(name) = id.strip_prefix("view.mode.") {
            return Mode::from_name(name).map(|m| self.mode == m);
        }
        if let Some(name) = id.strip_prefix("view.overlay.") {
            return Overlay::from_name(name).map(|o| self.overlays.contains(o));
        }
        if let Some(name) = id.strip_prefix("view.snap.") {
            return Snap::from_name(name).map(|s| match s {
                Snap::Guides => self.snap.guides,
                Snap::Slots => self.snap.slots,
                Snap::Paper => self.snap.paper,
                Snap::Centres => self.snap.centres,
                Snap::Printable => self.snap.printable,
            });
        }
        match id {
            "view.side.front" => Some(self.pair == Pair::Single && active == Side::Front),
            "view.side.back" => Some(self.pair == Pair::Single && active == Side::Back),
            "view.side.side_by_side" => Some(self.pair == Pair::SideBySide),
            "view.side.see_through" => Some(self.pair == Pair::SeeThrough),
            _ => None,
        }
    }
}

/// The change a `view.*` command makes to the window, by the id of the command that runs.
#[must_use]
pub fn change_of(id: &str) -> Option<Change> {
    if let Some(name) = id.strip_prefix("view.mode.") {
        return Mode::from_name(name).map(Change::Mode);
    }
    if let Some(name) = id.strip_prefix("view.overlay_preset.") {
        return Preset::from_name(name).map(Change::Preset);
    }
    if let Some(name) = id.strip_prefix("view.overlay.") {
        return Overlay::from_name(name).map(Change::Overlay);
    }
    if let Some(name) = id.strip_prefix("view.snap.") {
        return Snap::from_name(name).map(Change::Snap);
    }
    match id {
        "view.side.side_by_side" => Some(Change::Pair(Pair::SideBySide)),
        "view.side.see_through" => Some(Change::Pair(Pair::SeeThrough)),
        "view.zoom_in" => Some(Change::Zoom(Zoom::In)),
        "view.zoom_out" => Some(Change::Zoom(Zoom::Out)),
        "view.zoom_fit" => Some(Change::Zoom(Zoom::Fit)),
        "view.zoom_100" => Some(Change::Zoom(Zoom::Actual)),
        "view.zoom_selection" => Some(Change::Zoom(Zoom::Selection)),
        "view.guides.lock" => Some(Change::Guides(GuideOp::Lock)),
        "view.guides.clear" => Some(Change::Guides(GuideOp::Clear)),
        _ => None,
    }
}

/// The change a call of a context-menu command asks for: the commands that name the item they
/// work on in their arguments (`guide`, `side` with `kind` and `index` or `edge`). `None` for
/// every other command and for arguments that are missing or wrong.
#[must_use]
pub fn item_change(id: &str, args: Option<&Value>) -> Option<Change> {
    let number = |name: &str| {
        args?
            .get(name)?
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
    };
    let text = |name: &str| args?.get(name)?.as_str();
    let op = match id {
        "canvas.guide.lock" => ItemOp::LockGuide(number("guide")?),
        "canvas.guide.delete" => ItemOp::DeleteGuide(number("guide")?),
        "canvas.block.align.center" => ItemOp::AlignBlock(Align::Center),
        "canvas.block.align.gripper" => ItemOp::AlignBlock(Align::Gripper),
        "canvas.block.align.side_lay" => ItemOp::AlignBlock(Align::SideLay),
        "sheet.slots.swap" => ItemOp::SwapSlots,
        "canvas.edit_value" => {
            let side = match text("side")? {
                "front" => Side::Front,
                "back" => Side::Back,
                _ => return None,
            };
            let kind = match text("kind")? {
                "gutter" => Kind::Gutter(number("index")?),
                "margin" => Kind::Margin(match text("edge")? {
                    "left" => Edge::Left,
                    "right" => Edge::Right,
                    "bottom" => Edge::Bottom,
                    "top" => Edge::Top,
                    _ => return None,
                }),
                _ => return None,
            };
            ItemOp::EditValue(side, kind)
        }
        _ => return None,
    };
    Some(Change::Item(op))
}

/// The arguments of `canvas.edit_value` for a dimension of a side: the way back of
/// [`item_change`]. `None` for the dimensions that are no gutter and no margin.
#[must_use]
pub fn edit_value_args(side: Side, kind: Kind) -> Option<Value> {
    let side = match side {
        Side::Front => "front",
        Side::Back => "back",
    };
    Some(match kind {
        Kind::Gutter(index) => json!({ "side": side, "kind": "gutter", "index": index }),
        Kind::Margin(edge) => {
            let edge = match edge {
                Edge::Left => "left",
                Edge::Right => "right",
                Edge::Bottom => "bottom",
                Edge::Top => "top",
            };
            json!({ "side": side, "kind": "margin", "edge": edge })
        }
        Kind::Width(_) | Kind::Height(_) => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_commands_of_a_context_menu_read_the_item_from_their_arguments() {
        let guide = json!({ "guide": 2 });
        assert_eq!(
            item_change("canvas.guide.lock", Some(&guide)),
            Some(Change::Item(ItemOp::LockGuide(2)))
        );
        assert_eq!(
            item_change("canvas.guide.delete", Some(&guide)),
            Some(Change::Item(ItemOp::DeleteGuide(2)))
        );
        // Without the guide there is nothing to lock.
        assert_eq!(item_change("canvas.guide.lock", None), None);
        assert_eq!(
            item_change("canvas.guide.lock", Some(&json!({ "guide": -1 }))),
            None
        );
        assert_eq!(
            item_change("canvas.block.align.side_lay", None),
            Some(Change::Item(ItemOp::AlignBlock(Align::SideLay)))
        );
        assert_eq!(
            item_change("sheet.slots.swap", None),
            Some(Change::Item(ItemOp::SwapSlots))
        );
        assert_eq!(item_change("view.zoom_in", None), None);
    }

    #[test]
    fn the_arguments_of_edit_value_make_the_dimension_again() {
        for (side, kind) in [
            (Side::Front, Kind::Gutter(3)),
            (Side::Back, Kind::Margin(Edge::Left)),
            (Side::Front, Kind::Margin(Edge::Top)),
        ] {
            let args = edit_value_args(side, kind).expect("arguments");
            assert_eq!(
                item_change("canvas.edit_value", Some(&args)),
                Some(Change::Item(ItemOp::EditValue(side, kind)))
            );
        }
        // A size of a slot is typed on its label, not asked for through the menu.
        assert_eq!(
            edit_value_args(
                Side::Front,
                Kind::Width(spork_model::layout::SlotKey {
                    side: Side::Front,
                    index: 0
                })
            ),
            None
        );
        assert_eq!(
            item_change("canvas.edit_value", Some(&json!({ "side": "front" }))),
            None
        );
    }

    #[test]
    fn the_standard_preset_is_the_default_and_the_others_nest() {
        let view = WindowView::default();
        assert_eq!(view.overlays.matching_preset(), Some(Preset::Standard));
        let minimal = Overlays::preset(Preset::Minimal);
        let standard = Overlays::preset(Preset::Standard);
        let all = Overlays::preset(Preset::All);
        for overlay in Overlay::ALL {
            assert!(!minimal.contains(overlay) || standard.contains(overlay));
            assert!(all.contains(overlay));
        }
        // Standard lists every overlay of spec 4.2 and leaves out exactly grain, creep, grid.
        let left_out: Vec<_> = Overlay::ALL
            .into_iter()
            .filter(|o| !standard.contains(*o))
            .collect();
        assert_eq!(left_out, [Overlay::Grain, Overlay::Creep, Overlay::Grid]);
        assert_eq!(minimal.matching_preset(), Some(Preset::Minimal));
        assert_eq!(all.matching_preset(), Some(Preset::All));
    }

    #[test]
    fn a_state_that_equals_no_preset_is_called_own() {
        let mut view = WindowView::default();
        view.apply(Change::Overlay(Overlay::Grid));
        assert_eq!(view.overlays.matching_preset(), None);
        view.apply(Change::Overlay(Overlay::Grid));
        assert_eq!(view.overlays.matching_preset(), Some(Preset::Standard));
    }

    #[test]
    fn names_round_trip() {
        for mode in Mode::ALL {
            assert_eq!(Mode::from_name(mode.name()), Some(mode));
        }
        for overlay in Overlay::ALL {
            assert_eq!(Overlay::from_name(overlay.name()), Some(overlay));
        }
        for preset in Preset::ALL {
            assert_eq!(Preset::from_name(preset.name()), Some(preset));
        }
        assert_eq!(Mode::from_name("3d"), None, "3D is no mode of the canvas");
        assert_eq!(Mode::OutputPreview.text_key(), "canvas-mode-output-preview");
    }

    #[test]
    fn the_pair_of_sides_toggles_and_front_or_back_end_it() {
        let mut view = WindowView::default();
        view.apply(Change::Pair(Pair::SideBySide));
        assert_eq!(view.pair.side_mode(Side::Front), SideMode::SideBySide);
        view.apply(Change::Pair(Pair::SeeThrough));
        assert_eq!(view.pair, Pair::SeeThrough);
        view.apply(Change::Pair(Pair::SeeThrough));
        assert_eq!(view.pair, Pair::Single);
        view.apply(Change::Pair(Pair::SideBySide));
        view.apply(Change::Single);
        assert_eq!(view.pair.side_mode(Side::Back), SideMode::Back);
        assert_eq!(view.pair.side_mode(Side::Front), SideMode::Front);
    }

    #[test]
    fn snap_switches_flip_one_target_each() {
        let mut view = WindowView::default();
        view.apply(Change::Snap(Snap::Paper));
        assert!(!view.snap.paper && view.snap.guides && view.snap.slots);
        view.apply(Change::Snap(Snap::Paper));
        assert!(view.snap.paper);
    }

    #[test]
    fn commands_map_to_changes_and_back_to_check_marks() {
        let view = WindowView::default();
        for (id, change) in [
            ("view.mode.scheme", Change::Mode(Mode::Scheme)),
            ("view.overlay.cut_lines", Change::Overlay(Overlay::CutLines)),
            ("view.overlay_preset.all", Change::Preset(Preset::All)),
            ("view.snap.centres", Change::Snap(Snap::Centres)),
            ("view.side.see_through", Change::Pair(Pair::SeeThrough)),
            ("view.zoom_selection", Change::Zoom(Zoom::Selection)),
        ] {
            assert_eq!(change_of(id), Some(change), "{id}");
        }
        assert_eq!(change_of("view.mode.3d"), None);
        assert_eq!(view.checked("view.mode.sheet", Side::Front), Some(true));
        assert_eq!(view.checked("view.mode.overview", Side::Front), Some(false));
        assert_eq!(view.checked("view.overlay.folios", Side::Front), Some(true));
        assert_eq!(view.checked("view.overlay.grid", Side::Front), Some(false));
        assert_eq!(view.checked("view.snap.guides", Side::Front), Some(true));
        assert_eq!(view.checked("view.side.front", Side::Front), Some(true));
        assert_eq!(view.checked("view.side.back", Side::Front), Some(false));
        assert_eq!(view.checked("view.zoom_in", Side::Front), None);
    }

    #[test]
    fn only_three_modes_show_a_sheet() {
        let sheets: Vec<_> = Mode::ALL
            .into_iter()
            .filter(|m| m.shows_a_sheet())
            .collect();
        assert_eq!(sheets, [Mode::Sheet, Mode::Scheme, Mode::OutputPreview]);
    }
}
