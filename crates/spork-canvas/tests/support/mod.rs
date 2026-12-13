// SPDX-License-Identifier: GPL-3.0-or-later

//! Jobs for the canvas tests, imposed by the engine.

#![allow(dead_code)]

#[path = "../../../spork-engine/tests/common/mod.rs"]
pub mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::TestJob;
use spork_canvas::Scene;
use spork_canvas::arrange::{Arrangement, SideMode};
use spork_canvas::gesture::Context;
use spork_canvas::hit::ItemId;
use spork_canvas::snap::SnapSettings;
use spork_canvas::viewport::{ScreenPoint, ScreenSize, Viewport};
use spork_geom::{Length, Point, Quadrant, Rotation, Side, Size};
use spork_model::common::LengthRect;
use spork_model::common::{Count, Grain, Grid, MarkId, SlotId};
use spork_model::job::Binding;
use spork_model::layout::{
    BackPattern, BlockContent, Collect, FillLastSheet, Generator, Pattern, SignaturePlan,
    SlotContent, SlotDef, SlotRotation, Spacing, StripCellParams, WorkStyle,
};
use spork_model::marks::{Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme};
use spork_model::{AssetId, ImposedSheet};
use spork_session::{DocId, SelectionItem, Tool, Units};

pub fn mm(v: f64) -> Length {
    Length::mm(v)
}

/// Four A6 slots, 2×2, 6 mm between columns and 8 mm between rows, on 320 × 450 mm.
pub fn grid_2x2() -> TestJob {
    TestJob::new(4, (105.0, 148.0), 3.0).layout(
        Generator::StepRepeat {
            rows: Count::Fixed(2),
            cols: Count::Fixed(2),
            slot_size: Size::new(mm(105.0), mm(148.0)),
            rotation: SlotRotation::default(),
            spacing: Spacing::Gutters {
                h: mm(6.0),
                v: mm(8.0),
            },
            row_heights: None,
            col_widths: None,
            front: Pattern::Sequence { copies_per_page: 1 },
            back: BackPattern::None,
            fill_last_sheet: FillLastSheet::Blank,
        },
        (320.0, 450.0),
        WorkStyle::Simplex,
    )
}

/// A slot of free montage in millimetres, showing the page that is assigned `index`-th.
pub fn manual_slot(n: u128, (x0, y0, x1, y1): (f64, f64, f64, f64), index: u32) -> SlotDef {
    SlotDef {
        id: SlotId(uuid::Uuid::from_u128(0x5100 + n)),
        trim_rect: LengthRect {
            x0: mm(x0),
            y0: mm(y0),
            x1: mm(x1),
            y1: mm(y1),
        },
        rotation: Rotation::Quadrant(Quadrant::R0),
        bleed: Default::default(),
        content: SlotContent::Assigned { index },
        crop_marks: Default::default(),
        label: None,
    }
}

/// Free montage on 420 × 300 mm: three slots of 90 × 50 mm in a row (10, 110 and 210 mm from
/// the left, 10 mm from the bottom) and one above the middle one; 6 mm between columns and
/// 8 mm between rows.
pub fn manual_row() -> TestJob {
    let mut t = TestJob::new(4, (90.0, 50.0), 0.0).layout(
        Generator::Manual {
            slots: vec![
                manual_slot(0, (10.0, 10.0, 100.0, 60.0), 0),
                manual_slot(1, (110.0, 10.0, 200.0, 60.0), 1),
                manual_slot(2, (210.0, 10.0, 300.0, 60.0), 2),
                manual_slot(3, (110.0, 100.0, 200.0, 150.0), 3),
            ],
        },
        (420.0, 300.0),
        WorkStyle::Simplex,
    );
    let gutters = &mut t.last_layout().gutters;
    gutters.between_columns = mm(6.0);
    gutters.between_rows = mm(8.0);
    t
}

fn half(axis: FoldAxis, which: FoldPart) -> Fold {
    Fold {
        axis,
        at: FoldPosition::Fraction { value: 0.5 },
        direction: FoldDirection::Under,
        which,
    }
}

/// A 16-page scheme of 4 × 2 cells: folded crosswise three times.
pub fn f16() -> FoldScheme {
    use FoldAxis::{H, V};
    use FoldPart::{First, Second};
    FoldScheme {
        id: AssetId::new("fold.f16").expect("id"),
        name: "f16".into(),
        pages: 16,
        grid: Grid { cols: 4, rows: 2 },
        folds: vec![half(V, First), half(H, Second), half(V, First)],
        panels: vec![],
        spine_fold_index: None,
        jdf_name: None,
    }
}

/// The cell margins of the signature tests.
pub fn cell() -> StripCellParams {
    StripCellParams {
        trim_head: mm(3.0),
        trim_foot: mm(4.0),
        trim_face: mm(5.0),
        spine: mm(2.0),
        cut_gutter_h: mm(6.0),
        cut_gutter_v: mm(7.0),
        ..StripCellParams::default()
    }
}

/// 32 A5 pages in two 16-page signatures, one above the other on 720 × 1000 mm.
pub fn sig_16() -> TestJob {
    let scheme = f16();
    let mut t = TestJob::new(32, (148.0, 210.0), 3.0).layout(
        Generator::Signature {
            scheme: scheme.id.clone(),
            n_up: Grid { cols: 1, rows: 2 },
            block_content: BlockContent::Successive,
            collect: Collect::Gathering,
            sheets_per_section: Count::Auto,
            signature_plan: SignaturePlan::default(),
            blanks: Default::default(),
            cell: cell(),
        },
        (720.0, 1000.0),
        WorkStyle::WorkAndBack,
    );
    t.last_layout().sheet.grain = Grain::Long;
    t.library.fold_schemes.insert(scheme.id.clone(), scheme);
    t
}

/// The first sheet of a job.
pub fn first_sheet(t: &TestJob) -> ImposedSheet {
    let imposed = t.impose();
    imposed.sheets.into_iter().next().expect("a sheet")
}

/// The front scene of the first sheet with the layout's guides.
pub fn front_scene(t: &TestJob) -> Scene {
    let sheet = first_sheet(t);
    Scene::build(&sheet, Side::Front, &t.job.layouts[0].guides).expect("front")
}

/// Everything a gesture context borrows.
pub struct Fixture {
    pub job: TestJob,
    pub scenes: Vec<Scene>,
    pub arrangement: Arrangement,
    pub viewport: Viewport,
    pub selection: Vec<SelectionItem>,
    pub tool: Tool,
    pub marks: BTreeMap<MarkId, spork_model::marks::MarkAnchor>,
    pub revision: u64,
    /// Ids for copies dragged off with `Alt`.
    pub new_ids: Vec<SlotId>,
    /// The option "push neighbours".
    pub push: bool,
    /// The marks are drawn.
    pub marks_shown: bool,
    /// The guides are drawn.
    pub guides_shown: bool,
    /// Slots and marks the user locked.
    pub locked: BTreeSet<(Side, ItemId)>,
    /// The job was opened read-only.
    pub read_only: bool,
}

impl Fixture {
    /// The front of the first sheet of `job`, fitted into a 1200 × 900 px canvas.
    pub fn new(job: TestJob) -> Self {
        let scene = front_scene(&job);
        let size = ScreenSize::new(1200.0, 900.0);
        let arrangement = Arrangement::new(
            scene.paper,
            job.job.layouts[0].sheet.work_style,
            false,
            SideMode::Front,
            size,
            24.0,
        );
        let mut viewport = Viewport::new(size);
        viewport.fit(arrangement.bounds, 24.0);
        Self {
            job,
            scenes: vec![scene],
            arrangement,
            viewport,
            selection: Vec::new(),
            tool: Tool::Select,
            marks: BTreeMap::new(),
            revision: 7,
            new_ids: Vec::new(),
            push: false,
            marks_shown: true,
            guides_shown: true,
            locked: BTreeSet::new(),
            read_only: false,
        }
    }

    pub fn ctx(&self) -> Context<'_> {
        Context {
            doc: DocId(1),
            revision: self.revision,
            layout: &self.job.job.layouts[0],
            binding: Binding::default(),
            sheet: 0,
            scenes: &self.scenes,
            arrangement: &self.arrangement,
            viewport: &self.viewport,
            selection: &self.selection,
            tool: self.tool,
            units: Units::Mm,
            snap: SnapSettings::default(),
            mark_anchors: &self.marks,
            new_slot_ids: &self.new_ids,
            push_neighbours: self.push,
            marks_shown: self.marks_shown,
            guides_shown: self.guides_shown,
            locked: &self.locked,
            read_only: self.read_only,
        }
    }

    pub fn scene(&self) -> &Scene {
        &self.scenes[0]
    }

    /// The screen point of a sheet point of the front.
    pub fn screen(&self, p: Point) -> ScreenPoint {
        self.viewport.to_screen(p)
    }
}
