// SPDX-License-Identifier: GPL-3.0-or-later

//! The state of the prototype: field values with undo, selection, canvas, quick start, tasks.

use std::collections::{BTreeMap, BTreeSet};

use egui::{Pos2, Vec2};
use spike_core::units::{PT_PER_MM, Unit, eval_length, format_length};

use crate::geometry::{self, Geometry};
use crate::model::{Ctx, FieldId, Prov, Region, Selection, SideView, Tool, Workspace};
use crate::palette::Palette;
use crate::panels::PanelId;
use crate::sample::{self, CheckTarget, FIELDS, FieldSpec, Kind, Product};
use crate::texts;
use crate::tokens::Theme;

/// Current value of one stateful field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldState {
    /// Last accepted value.
    pub committed: String,
    /// Text in the input (may be invalid).
    pub buffer: String,
    /// Current provenance.
    pub prov: Prov,
    /// Error message of the last input.
    pub error: Option<String>,
}

/// One undo step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// A field changed.
    Field {
        /// Which field.
        id: FieldId,
        /// Value and provenance before.
        before: (String, Prov),
        /// Value and provenance after.
        after: (String, Prov),
    },
    /// The rotation of page 32 was reset.
    PageRotation(bool),
}

/// Looks up the spec of a stateful field.
#[must_use]
pub fn spec(id: FieldId) -> Option<&'static FieldSpec> {
    FIELDS.iter().find(|f| (f.ctx, f.label) == id)
}

/// Maximum of a length field in mm.
fn max_mm(id: FieldId) -> f64 {
    if id.1 == "Anschnitt" { 20.0 } else { 100.0 }
}

/// All field values and the undo history.
#[derive(Debug, Clone)]
pub struct Fields {
    map: BTreeMap<FieldId, FieldState>,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// Page 32 is still rotated in its source.
    pub page32_rotated: bool,
}

impl Default for Fields {
    fn default() -> Self {
        let map = FIELDS
            .iter()
            .map(|f| {
                (
                    (f.ctx, f.label),
                    FieldState {
                        committed: f.value.to_owned(),
                        buffer: f.value.to_owned(),
                        prov: f.prov,
                        error: None,
                    },
                )
            })
            .collect();
        Self {
            map,
            undo: Vec::new(),
            redo: Vec::new(),
            page32_rotated: true,
        }
    }
}

impl Fields {
    /// State of a field.
    ///
    /// # Panics
    /// If `id` is not in the sample field table.
    #[must_use]
    pub fn get(&self, id: FieldId) -> &FieldState {
        &self.map[&id]
    }

    /// Mutable state (the input buffer is edited directly).
    ///
    /// # Panics
    /// If `id` is not in the sample field table.
    pub fn get_mut(&mut self, id: FieldId) -> &mut FieldState {
        self.map.get_mut(&id).expect("known field")
    }

    /// Value of a length field in mm.
    #[must_use]
    pub fn mm(&self, id: FieldId) -> f32 {
        eval_length(&self.get(id).committed, Unit::Mm).map_or(0.0, |pt| (pt / PT_PER_MM) as f32)
    }

    /// Whether anything can be undone.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether anything can be redone.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn base_prov(spec: &FieldSpec) -> Prov {
        if spec.prov == Prov::Manual {
            Prov::Computed
        } else {
            spec.prov
        }
    }

    /// Validates `text` for the field and returns the normalised value.
    ///
    /// # Errors
    /// A German message for the user when the text is not valid.
    pub fn validate(id: FieldId, text: &str) -> Result<String, String> {
        let Some(spec) = spec(id) else {
            return Ok(text.to_owned());
        };
        match spec.kind {
            Kind::Length => {
                let pt = eval_length(text, Unit::Mm).map_err(|e| e.to_string())?;
                let mm = pt / PT_PER_MM;
                if !(0.0..=max_mm(id) + 1e-9).contains(&mm) {
                    return Err(texts::range_error(id.1, max_mm(id)));
                }
                Ok(format_length(pt, Unit::Mm))
            }
            Kind::Choice(options) => options
                .iter()
                .find(|o| **o == text)
                .map(|o| (*o).to_owned())
                .ok_or_else(|| texts::UNKNOWN_CHOICE.to_owned()),
            Kind::Readout => Ok(text.to_owned()),
        }
    }

    /// Commits the buffer of a field. On an error the message stays on the field and the
    /// committed value is kept.
    pub fn commit(&mut self, id: FieldId) {
        let Some(spec) = spec(id) else { return };
        let buffer = self.get(id).buffer.clone();
        match Self::validate(id, &buffer) {
            Err(message) => self.get_mut(id).error = Some(message),
            Ok(value) => {
                let calc = Self::validate(id, spec.calc).unwrap_or_else(|_| spec.calc.to_owned());
                let before = {
                    let s = self.get(id);
                    (s.committed.clone(), s.prov)
                };
                let prov = if value == calc {
                    Self::base_prov(spec)
                } else {
                    Prov::Manual
                };
                let state = self.get_mut(id);
                state.error = None;
                state.buffer.clone_from(&value);
                state.committed.clone_from(&value);
                state.prov = prov;
                let after = (value, prov);
                if before != after {
                    self.push(Edit::Field { id, before, after });
                }
            }
        }
    }

    /// Resets a manually overridden field to its computed value (an undo step).
    pub fn reset(&mut self, id: FieldId) {
        if let Some(spec) = spec(id) {
            self.get_mut(id).buffer = spec.calc.to_owned();
            self.commit(id);
        }
    }

    /// Reverts the text buffer to the committed value and clears the error.
    pub fn revert(&mut self, id: FieldId) {
        let s = self.get_mut(id);
        s.buffer.clone_from(&s.committed);
        s.error = None;
    }

    /// Resets the rotation of page 32.
    pub fn reset_page_rotation(&mut self) {
        if self.page32_rotated {
            self.page32_rotated = false;
            self.push(Edit::PageRotation(true));
        }
    }

    fn push(&mut self, edit: Edit) {
        self.undo.push(edit);
        self.redo.clear();
    }

    fn apply(&mut self, edit: &Edit, forward: bool) {
        match edit {
            Edit::Field { id, before, after } => {
                let (text, prov) = if forward { after } else { before };
                let s = self.get_mut(*id);
                s.committed.clone_from(text);
                s.buffer.clone_from(text);
                s.prov = *prov;
                s.error = None;
            }
            Edit::PageRotation(_) => self.page32_rotated = !forward,
        }
    }

    /// Undoes the last step. Returns whether something was undone.
    pub fn undo(&mut self) -> bool {
        let Some(edit) = self.undo.pop() else {
            return false;
        };
        self.apply(&edit, false);
        self.redo.push(edit);
        true
    }

    /// Redoes the last undone step.
    pub fn redo(&mut self) -> bool {
        let Some(edit) = self.redo.pop() else {
            return false;
        };
        self.apply(&edit, true);
        self.undo.push(edit);
        true
    }
}

/// Commands the UI can raise; executed once per frame by the app.
#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    /// Switch workspace.
    Workspace(Workspace),
    /// Toggle dark/light.
    ToggleTheme,
    /// Start the export task.
    Export,
    /// Undo.
    Undo,
    /// Redo.
    Redo,
    /// Fit the canvas to the window.
    ZoomFit,
    /// Show a panel (switches the workspace when needed).
    ShowPanel(PanelId),
    /// Show the inspector in the sheet context and focus a field.
    FocusField(FieldId),
    /// Select a sheet.
    SelectSheet(usize),
    /// Step through the sheets.
    StepSheet(isize),
    /// Open the empty start page for a new job.
    NewJob,
    /// Open a recent file.
    OpenRecent(usize),
    /// Show a check message's place.
    Jump(CheckTarget),
    /// Open the palette.
    OpenPalette,
    /// Choose the canvas side view.
    Side(SideView),
    /// Take over the sample job (quick start result).
    Adopt,
}

/// Analysis of the quick start source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Analysis {
    /// Nothing chosen yet.
    Idle,
    /// Running since this time (seconds).
    Running(f64),
    /// Finished.
    Done,
}

/// Quick start wizard state (spec section 4.1).
#[derive(Debug, Clone)]
pub struct QuickStart {
    /// Current step 0..3.
    pub step: usize,
    /// Source analysis.
    pub analysis: Analysis,
    /// Chosen product.
    pub product: Product,
    /// Trim size text.
    pub format: String,
    /// Page count text.
    pub pages: String,
    /// Binding text.
    pub binding: String,
    /// Press index.
    pub press: usize,
    /// Paper index.
    pub paper: usize,
    /// Chosen proposal.
    pub proposal: usize,
}

impl Default for QuickStart {
    fn default() -> Self {
        Self {
            step: 0,
            analysis: Analysis::Idle,
            product: Product::Brochure,
            format: "148 × 210 mm".to_owned(),
            pages: "32".to_owned(),
            binding: "Rückstich".to_owned(),
            press: 0,
            paper: 0,
            proposal: 0,
        }
    }
}

/// A background task.
#[derive(Debug, Clone)]
pub struct Task {
    /// Title.
    pub title: String,
    /// Start time (seconds).
    pub started: f64,
    /// Duration of the fake run in seconds.
    pub duration: f64,
}

impl Task {
    /// Progress 0..=1 at `now`.
    #[must_use]
    pub fn progress(&self, now: f64) -> f32 {
        (((now - self.started) / self.duration).clamp(0.0, 1.0)) as f32
    }
}

/// Which dimension chain is being edited inline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dim {
    /// Bundsteg.
    Spine,
    /// Seitensteg.
    Side,
    /// Kopfsteg.
    Head,
}

impl Dim {
    /// The inspector field behind the chain.
    #[must_use]
    pub fn field(self) -> FieldId {
        (
            Ctx::Sheet,
            match self {
                Self::Spine => "Bundsteg",
                Self::Side => "Seitensteg",
                Self::Head => "Kopfsteg",
            },
        )
    }
}

/// Canvas camera and interaction state.
#[derive(Debug, Clone)]
pub struct CanvasState {
    /// Screen points per mm.
    pub zoom: f32,
    /// Content position (mm) at the centre of the view.
    pub center: Vec2,
    /// Fit on the next frame.
    pub fit: bool,
    /// Shown side(s).
    pub side: SideView,
    /// Active tool.
    pub tool: Tool,
    /// Pointer position over the sheet in mm.
    pub hover_mm: Option<Pos2>,
    /// Dimension chain with inline input.
    pub dim_edit: Option<(Dim, String)>,
    /// Snap to marks and edges.
    pub snap: bool,
    /// Zoom in percent as last drawn (status bar).
    pub zoom_percent: u32,
    /// Index of the unit shown in the tool options.
    pub unit: usize,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            center: Vec2::ZERO,
            fit: true,
            side: SideView::Front,
            tool: Tool::Select,
            hover_mm: None,
            dim_edit: None,
            snap: true,
            zoom_percent: 100,
            unit: 0,
        }
    }
}

/// Everything the panels read and change.
#[derive(Debug)]
pub struct State {
    /// Theme.
    pub theme: Theme,
    /// Active workspace.
    pub workspace: Workspace,
    /// Active document tab.
    pub doc: usize,
    /// Selection.
    pub selection: Selection,
    /// Field values and history.
    pub fields: Fields,
    /// Collapsed state of inspector sections the user changed (`true` = open).
    pub sections: BTreeMap<(Ctx, &'static str), bool>,
    /// Section to open in the next frame.
    pub open_section: Option<(Ctx, &'static str)>,
    /// Provenance note shown below a field.
    pub shown_source: Option<FieldId>,
    /// Field that takes the keyboard focus in the next frame.
    pub focus_field: Option<FieldId>,
    /// Canvas.
    pub canvas: CanvasState,
    /// Preview size of the page grid (px).
    pub grid_size: f32,
    /// Quick start.
    pub quick: QuickStart,
    /// Palette.
    pub palette: Palette,
    /// Background tasks.
    pub tasks: Vec<Task>,
    /// Message in the task list after the last finished task.
    pub done_tasks: u32,
    /// Output: file name pattern.
    pub pattern: String,
    /// Output: data exports (JDF, cut data, report).
    pub exports: [bool; 3],
    /// Output: embed marks.
    pub embed_marks: bool,
    /// Output: sheet shown in the preview.
    pub preview_sheet: usize,
    /// Commands raised during this frame.
    pub cmds: Vec<Cmd>,
    /// Panel to activate in its dock in the next frame.
    pub activate: Option<PanelId>,
    /// Status line message (short-lived).
    pub notice: Option<String>,
    /// Regions that existed in the last frame, with their focus ids.
    pub regions_prev: Vec<(Region, egui::Id)>,
    /// Regions seen in this frame.
    pub regions_now: Vec<(Region, egui::Id)>,
    /// Region of the last F6 target.
    pub f6_region: Option<Region>,
    /// Pinned palette entries (by key).
    pub pinned: BTreeSet<String>,
    /// Number of the current time frame (seconds), set by the app each frame.
    pub now: f64,
    /// A text field had the focus at the end of the last frame.
    pub was_typing: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            workspace: Workspace::Impose,
            doc: 0,
            selection: Selection::default(),
            fields: Fields::default(),
            sections: BTreeMap::new(),
            open_section: None,
            shown_source: None,
            focus_field: None,
            canvas: CanvasState::default(),
            grid_size: 96.0,
            quick: QuickStart::default(),
            palette: Palette::default(),
            tasks: Vec::new(),
            done_tasks: 0,
            pattern: sample::FILE_PATTERN.to_owned(),
            exports: [true, false, true],
            embed_marks: true,
            preview_sheet: 0,
            cmds: Vec::new(),
            activate: None,
            notice: None,
            regions_prev: Vec::new(),
            regions_now: Vec::new(),
            f6_region: None,
            pinned: BTreeSet::new(),
            now: 0.0,
            was_typing: false,
        }
    }
}

impl State {
    /// Geometry of the sheet from the current inspector values.
    #[must_use]
    pub fn geometry(&self) -> Geometry {
        let f = &self.fields;
        geometry::compute(&geometry::Params {
            gripper: f.mm((Ctx::Sheet, "Greiferrand")),
            head_gap: f.mm((Ctx::Sheet, "Kopfsteg")),
            side_gap: f.mm((Ctx::Sheet, "Seitensteg")),
            spine_gap: f.mm((Ctx::Sheet, "Bundsteg")),
            bleed: f.mm((Ctx::Job, "Anschnitt")),
            top_left: f.get((Ctx::Sheet, "Ausrichtung")).committed == "Oben links",
        })
    }

    /// Bleed in mm.
    #[must_use]
    pub fn bleed(&self) -> f32 {
        self.fields.mm((Ctx::Job, "Anschnitt"))
    }

    /// Selects an imposed copy.
    pub fn select_cell(&mut self, sheet: usize, cell: usize) {
        self.selection.ctx = Ctx::Cell;
        self.selection.sheet = sheet;
        self.selection.cell = Some(cell);
        self.selection.page = sample::front_page(sheet, cell);
    }

    /// Selects a source page (page context); the canvas follows when the page is placed.
    pub fn select_page(&mut self, page: u8) {
        self.selection.ctx = Ctx::Page;
        self.selection.page = page;
        let sheet = sample::sheet_of_page(page);
        self.selection.sheet = sheet;
        self.selection.cell = sample::cell_of_page(sheet, page);
        // Show the side that carries the page; the view of both sides shows it already.
        if let Some(cell) = self.selection.cell
            && self.canvas.side != SideView::Both
        {
            self.canvas.side = if sample::front_page(sheet, cell) == page {
                SideView::Front
            } else {
                SideView::Back
            };
        }
    }

    /// Selects a sheet.
    pub fn select_sheet(&mut self, sheet: usize) {
        self.selection.ctx = Ctx::Sheet;
        self.selection.sheet = sheet.min(sample::SHEET_COUNT - 1);
        self.selection.cell = None;
    }

    /// Sets the inspector context from a tab or the path bar.
    pub fn set_ctx(&mut self, ctx: Ctx) {
        self.selection.ctx = ctx;
        if ctx == Ctx::Cell && self.selection.cell.is_none() {
            self.selection.cell = Some(0);
        }
    }

    /// Starts the export task.
    pub fn start_export(&mut self) {
        let n = self.output_files().len();
        self.tasks.push(Task {
            title: texts::export_task(n),
            started: self.now,
            duration: 3.0,
        });
    }

    /// File names the pattern produces for both sheets and sides.
    #[must_use]
    pub fn output_files(&self) -> Vec<String> {
        let mut names = Vec::new();
        for sheet in 1..=sample::SHEET_COUNT {
            for side in ["V", "R"] {
                let name = self
                    .pattern
                    .replace("{auftrag}", sample::JOB_FILE_NAME)
                    .replace("{bogen:02}", &format!("{sheet:02}"))
                    .replace("{bogen}", &sheet.to_string())
                    .replace("{seite}", side);
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUTTER: FieldId = (Ctx::Sheet, "Bundsteg");
    const HEAD: FieldId = (Ctx::Sheet, "Kopfsteg");

    #[test]
    fn selecting_a_page_shows_the_side_that_carries_it() {
        let mut st = State::default();
        assert_eq!(st.canvas.side, SideView::Front);
        // Pages 5 and 6 share imposed copy 0 of sheet 1: 5 on the front, 6 on the back.
        st.select_page(6);
        assert_eq!((st.selection.sheet, st.selection.cell), (0, Some(0)));
        assert_eq!(st.canvas.side, SideView::Back);
        st.select_page(5);
        assert_eq!(st.canvas.side, SideView::Front);
        st.canvas.side = SideView::Both;
        st.select_page(6);
        assert_eq!(st.canvas.side, SideView::Both);
    }

    #[test]
    fn expression_commits_and_marks_manual() {
        let mut f = Fields::default();
        assert_eq!(f.get(GUTTER).prov, Prov::Inherited);
        f.get_mut(GUTTER).buffer = "10mm + 2pt".to_owned();
        f.commit(GUTTER);
        assert!(f.get(GUTTER).error.is_none());
        assert_eq!(f.get(GUTTER).committed, "10,706 mm");
        assert_eq!(f.get(GUTTER).prov, Prov::Manual);
    }

    #[test]
    fn invalid_input_keeps_the_value_and_reports() {
        let mut f = Fields::default();
        f.get_mut(GUTTER).buffer = "2 furlong".to_owned();
        f.commit(GUTTER);
        assert!(f.get(GUTTER).error.is_some());
        assert_eq!(f.get(GUTTER).committed, "0 mm");
        f.get_mut(GUTTER).buffer = "500 mm".to_owned();
        f.commit(GUTTER);
        assert!(f.get(GUTTER).error.is_some());
    }

    #[test]
    fn reset_restores_computed_value_and_undo_redo_work() {
        let mut f = Fields::default();
        assert_eq!(f.get(HEAD).prov, Prov::Manual);
        f.reset(HEAD);
        assert_eq!(f.get(HEAD).committed, "10 mm");
        assert_eq!(f.get(HEAD).prov, Prov::Computed);
        assert!(f.undo());
        assert_eq!(f.get(HEAD).committed, "12 mm");
        assert_eq!(f.get(HEAD).prov, Prov::Manual);
        assert!(f.redo());
        assert_eq!(f.get(HEAD).committed, "10 mm");
    }
}
