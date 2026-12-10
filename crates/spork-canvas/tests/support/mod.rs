// SPDX-License-Identifier: GPL-3.0-or-later

//! Jobs for the canvas tests, imposed by the engine.

#![allow(dead_code)]

#[path = "../../../spork-engine/tests/common/mod.rs"]
pub mod common;

use std::collections::BTreeMap;

use common::TestJob;
use spork_canvas::Scene;
use spork_canvas::arrange::{Arrangement, SideMode};
use spork_canvas::gesture::Context;
use spork_canvas::snap::SnapSettings;
use spork_canvas::viewport::{ScreenPoint, ScreenSize, Viewport};
use spork_geom::{Length, Point, Side, Size};
use spork_model::common::{Count, Grain, Grid, MarkId};
use spork_model::job::Binding;
use spork_model::layout::{
    BackPattern, BlockContent, Collect, FillLastSheet, Generator, Pattern, SignaturePlan,
    SlotRotation, Spacing, StripCellParams, WorkStyle,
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
