// SPDX-License-Identifier: GPL-3.0-or-later

//! Which output files a job gives and which sheet sides they hold, in which order and turn
//! (plan 6.4, "Ausgabevarianten").

use std::collections::{BTreeMap, BTreeSet};

use spork_expr::{DateTime, EvalOptions, MapContext, Template, Value};
use spork_geom::{Quadrant, Rect, Side, Size};
use spork_model::compose::{ComposePage, FileContent};
use spork_model::layout::{DuplexOffset, WorkStyle};
use spork_model::library::{DuplexTurn, Press, PressKind};
use spork_model::output::{BackRotation, OutputMedia, OutputOrientation, SheetOrder, SplitMode};
use spork_model::{
    ImposedJob, ImposedSheet, Job, LayoutId, LibrarySnapshots, PartId, RenderContext, SheetKey,
};

/// One planned output file. The caller renders its name from [`FileKey`] and adds the page
/// labels.
#[derive(Clone, Debug, PartialEq)]
pub struct PlannedFile {
    /// What the file stands for.
    pub key: FileKey,
    /// Its pages in order; `label` is `None`.
    pub pages: Vec<ComposePage>,
}

/// What a file of a split output stands for, for the file name template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileKey {
    /// Position among the files, from 0.
    pub index: u32,
    /// Layout of every sheet in the file, if they share one.
    pub layout: Option<LayoutId>,
    /// The sheet, if the file holds only one.
    pub sheet: Option<SheetKey>,
    /// The side, if every page in the file shows the same side.
    pub side: Option<Side>,
    /// What the pages show of their sides (spec `vdp` 7).
    pub content: FileContent,
}

/// What the output needs to know about the press of a sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PressOutput {
    /// How a duplex digital press turns the sheet; `None` for presses that print each side
    /// from a plate of its own.
    pub duplex_turn: Option<DuplexTurn>,
    /// Registration correction of the back side (plan 5.15).
    pub back_registration: Option<DuplexOffset>,
}

impl PressOutput {
    /// The values of `press`, with the correction `sheet` of a sheet setup before the press
    /// default. Only presses without plates turn the back (spec `engine-passer` 3).
    #[must_use]
    pub fn of(press: &Press, sheet: Option<DuplexOffset>) -> Self {
        Self {
            duplex_turn: (press.kind != PressKind::Offset).then_some(press.duplex_turn),
            back_registration: sheet.or(press.back_registration),
        }
    }
}

/// The press values for the output of the sheets of `layout`: the press of its sheet setup
/// from `library`, the correction of the sheet setup before that of the press (spec
/// `engine-passer` 3). A layout the job lacks gives neither; a layout without press only the
/// correction of its sheet setup.
#[must_use]
pub fn press_output(job: &Job, library: &LibrarySnapshots, layout: LayoutId) -> PressOutput {
    let Some(layout) = job.layouts.iter().find(|l| l.id == layout) else {
        return PressOutput::default();
    };
    let setup = &layout.sheet;
    match setup.press.as_ref().and_then(|id| library.presses.get(id)) {
        Some(press) => PressOutput::of(press, setup.back_registration),
        None => PressOutput {
            duplex_turn: None,
            back_registration: setup.back_registration,
        },
    }
}

/// What a sheet list shows of a sheet; known before the sheet is placed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetHead {
    /// Outline.
    pub outline: SheetOutline,
    /// Part; `None` for gang sheets with several parts.
    pub part: Option<PartId>,
    /// Index within the part, starting at 0.
    pub index_in_part: u32,
    /// How many identical sheets are printed.
    pub copies: u64,
    /// Sheets to print including waste.
    pub run_length: u64,
}

/// What output planning needs of a sheet; known before the sheet is placed (spec `vdp` 7).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetOutline {
    /// Address.
    pub id: SheetKey,
    /// Work style.
    pub work_style: WorkStyle,
    /// The paper.
    pub paper_rect: Rect,
    /// The plate, if the press has plates.
    pub plate_rect: Option<Rect>,
    /// The sheet has a back form of its own.
    pub back: bool,
    /// Copies of the product per sheet; on variable data the pieces with a record.
    pub yield_per_sheet: u32,
    /// The sheet's layout is bound to variable data.
    pub variable: bool,
}

impl SheetOutline {
    /// The outline of a placed sheet; `variable` tells whether its layout is bound to
    /// variable data.
    #[must_use]
    pub fn of(sheet: &ImposedSheet, variable: bool) -> Self {
        Self {
            id: sheet.id,
            work_style: sheet.work_style,
            paper_rect: sheet.paper_rect,
            plate_rect: sheet.plate_rect,
            back: sheet.back.is_some(),
            yield_per_sheet: sheet.yield_per_sheet,
            variable,
        }
    }
}

/// The outlines of the sheets of `imposed`, the job `job` imposed.
#[must_use]
pub fn outlines(job: &Job, imposed: &ImposedJob) -> Vec<SheetOutline> {
    let variable: BTreeSet<LayoutId> = job
        .layouts
        .iter()
        .filter(|l| l.variable_data)
        .map(|l| l.id)
        .collect();
    imposed
        .sheets
        .iter()
        .map(|s| SheetOutline::of(s, variable.contains(&s.id.layout)))
        .collect()
}

/// Characters no file name may hold on the supported systems.
const FORBIDDEN: &[char] = &['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// The name of the output file `key` from the file name template (spec `cli` 6).
///
/// Variables: `job.name`, `job.number`, `customer`, `layout` and `layout.name`, `part.name`
/// (the first part of the layout), `sheet.index` (from 1, if the file holds only one sheet,
/// else 0), `side` (`front`, `back`, or empty), `date` and `time` from `context`, `user`,
/// `counter` (the index of the file + 1) and `content` (`all`, `background`, `variable`).
/// Variables that do not apply are empty. Characters no file name may hold
/// (`/ \ : * ? " < > |` and control characters) become `_`.
///
/// A template that does not render (unknown variable, bad format) gives the name of the job
/// with `.pdf`; so does a result without any usable character. The caller makes names unique
/// and handles files that exist.
#[must_use]
pub fn file_name(template: &Template, key: &FileKey, job: &Job, context: &RenderContext) -> String {
    let text = |s: &str| Value::Str(s.to_owned());
    let layout = key
        .layout
        .and_then(|id| job.layouts.iter().find(|l| l.id == id));
    let part = layout
        .and_then(|l| l.parts.first())
        .and_then(|&id| job.part(id))
        .map(|(_, part)| part.name.as_str());
    let now = DateTime::from_unix(context.now, context.utc_offset_minutes);
    let mut vars = MapContext::new();
    vars.set("job.name", text(&job.meta.name))
        .set("job.number", text(&job.meta.order_number))
        .set("customer", text(&job.meta.customer))
        .set("layout", text(layout.map_or("", |l| l.name.as_str())))
        .set("layout.name", text(layout.map_or("", |l| l.name.as_str())))
        .set("part.name", text(part.unwrap_or("")))
        .set(
            "sheet.index",
            Value::Number(key.sheet.map_or(0.0, |s| f64::from(s.index) + 1.0)),
        )
        .set(
            "side",
            text(match key.side {
                Some(Side::Front) => "front",
                Some(Side::Back) => "back",
                None => "",
            }),
        )
        .set("date", Value::DateTime(now))
        .set("time", text(&now.format("%H:%M").unwrap_or_default()))
        .set("user", text(&context.user))
        .set("counter", Value::Number(f64::from(key.index) + 1.0))
        .set(
            "content",
            text(match key.content {
                FileContent::All => "all",
                FileContent::Background => "background",
                FileContent::Variable => "variable",
            }),
        );
    // A name without anything but dots, spaces, underscores and the extension is no name.
    let unusable = |name: &str| {
        let stem = name
            .strip_suffix(".pdf")
            .or_else(|| name.strip_suffix(".PDF"))
            .unwrap_or(name);
        stem.trim_matches(['.', ' ', '_']).is_empty()
    };
    let fallback = || clean(&format!("{}.pdf", job.meta.name));
    let rendered = template
        .render(&vars, &EvalOptions::default())
        .map_or_else(|_| fallback(), |name| clean(&name));
    if !unusable(&rendered) {
        return rendered;
    }
    let name = fallback();
    if unusable(&name) {
        "output.pdf".to_owned()
    } else {
        name
    }
}

/// Replaces the characters a file name cannot hold.
fn clean(name: &str) -> String {
    name.chars()
        .map(|c| {
            if FORBIDDEN.contains(&c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect()
}

/// Plans the output files of the sheets `sheets`.
///
/// Every sheet gives its front and, if it has a back form, its back (sheets turned or tumbled
/// with one form give only the front). The order follows `settings.sheet_order`, the split
/// `settings.split`. With `settings.separate_variable_data` every file becomes two, its
/// background and its variable data (spec `vdp` 7). No sheets give no files.
///
/// Turns: the output orientation turns the front a quarter clockwise where needed. For
/// presses with plates each side is turned the same way. A duplex digital press receives the
/// back physically consistent with the front (the opposite turn) and half a turn more where
/// its turning edge differs from the axis the engine turned the back about; the setting
/// `back_rotation` replaces that half turn.
#[must_use]
pub fn plan_output(
    sheets: &[SheetOutline],
    settings: &spork_model::output::OutputSettings,
    press: &dyn Fn(&SheetOutline) -> PressOutput,
) -> Vec<PlannedFile> {
    let mut order: Vec<usize> = (0..sheets.len()).collect();
    if settings.sheet_order == SheetOrder::Descending {
        order.reverse();
    }
    let backs_first = settings.sheet_order == SheetOrder::BacksFirst;
    // Pages of each sheet, in output order, made as the groups take them: with many sheets
    // the pages are not held twice.
    let paged = order.into_iter().map(|i| {
        let sheet = &sheets[i];
        let mut pages = sides(i, sheet, settings, press(sheet));
        if backs_first {
            pages.reverse();
        }
        (i, pages)
    });

    let groups: Vec<Vec<ComposePage>> = match settings.split {
        SplitMode::Single => vec![paged.flat_map(|(_, p)| p).collect()],
        SplitMode::PerSheet => paged.map(|(_, p)| p).collect(),
        SplitMode::PerSide => paged.flat_map(|(_, p)| p).map(|p| vec![p]).collect(),
        SplitMode::Sheets { count } => {
            let count = usize::try_from(count.max(1)).unwrap_or(usize::MAX);
            let mut groups: Vec<Vec<ComposePage>> = Vec::new();
            for (n, (_, pages)) in paged.enumerate() {
                if n % count == 0 {
                    groups.push(pages);
                } else if let Some(group) = groups.last_mut() {
                    group.extend(pages);
                }
            }
            groups
        }
        SplitMode::PerLayout => grouped(paged, |i| (sheets[i].id.layout, 0)),
        SplitMode::Records { count } => {
            let per_file = sheets_per_file(sheets, count);
            grouped(paged, |i| {
                let s = &sheets[i];
                let block = per_file.get(&s.id.layout).map_or(0, |&n| s.id.index / n);
                (s.id.layout, block)
            })
        }
        SplitMode::FrontsAndBacks => {
            let (fronts, backs) = paged
                .flat_map(|(_, p)| p)
                .partition(|p| p.side == Side::Front);
            vec![fronts, backs]
        }
    };

    let (last, before) = if settings.separate_variable_data {
        (FileContent::Variable, &[FileContent::Background][..])
    } else {
        (FileContent::All, &[][..])
    };
    let mut files = Vec::new();
    for mut pages in groups.into_iter().filter(|pages| !pages.is_empty()) {
        // The pages stay with the request for the whole output; growth room would too.
        pages.shrink_to_fit();
        for &content in before {
            files.push((pages.clone(), content));
        }
        files.push((pages, last));
    }
    files
        .into_iter()
        .zip(0u32..)
        .map(|((pages, content), index)| PlannedFile {
            key: key(sheets, index, &pages, content),
            pages,
        })
        .collect()
}

/// Groups the pages of the sheets by `group_of` their index, in the order each group first
/// occurs.
fn grouped(
    paged: impl IntoIterator<Item = (usize, Vec<ComposePage>)>,
    group_of: impl Fn(usize) -> (LayoutId, u32),
) -> Vec<Vec<ComposePage>> {
    let mut position: BTreeMap<(LayoutId, u32), usize> = BTreeMap::new();
    let mut groups: Vec<Vec<ComposePage>> = Vec::new();
    for (i, pages) in paged {
        let next = groups.len();
        let at = *position.entry(group_of(i)).or_insert(next);
        if at == next {
            groups.push(pages);
        } else {
            groups[at].extend(pages);
        }
    }
    groups
}

/// Sheets per file of each variable-data layout when every file takes `count` records: as
/// many sheets as hold them, with the pieces of the layout's first sheet (spec `vdp` 7).
fn sheets_per_file(sheets: &[SheetOutline], count: u64) -> BTreeMap<LayoutId, u32> {
    let mut first: BTreeMap<LayoutId, &SheetOutline> = BTreeMap::new();
    for s in sheets.iter().filter(|s| s.variable) {
        first
            .entry(s.id.layout)
            .and_modify(|f| {
                if s.id.index < f.id.index {
                    *f = s;
                }
            })
            .or_insert(s);
    }
    first
        .into_iter()
        .map(|(layout, s)| {
            let pieces = u64::from(s.yield_per_sheet.max(1));
            let n = count.max(1).div_ceil(pieces);
            (layout, u32::try_from(n).unwrap_or(u32::MAX))
        })
        .collect()
}

/// Front and back page of a sheet.
fn sides(
    index: usize,
    sheet: &SheetOutline,
    settings: &spork_model::output::OutputSettings,
    press: PressOutput,
) -> Vec<ComposePage> {
    let sheet_index = u32::try_from(index).unwrap_or(u32::MAX);
    let media = match (settings.media, sheet.plate_rect) {
        (OutputMedia::Plate, Some(plate)) => plate,
        _ => sheet.paper_rect,
    };
    let size = Size::new(media.width(), media.height());
    let front = match settings.orientation {
        OutputOrientation::AsSheet => Quadrant::R0,
        OutputOrientation::Portrait if size.w > size.h => Quadrant::R90,
        OutputOrientation::Landscape if size.h > size.w => Quadrant::R90,
        OutputOrientation::Portrait | OutputOrientation::Landscape => Quadrant::R0,
    };
    let mut pages = vec![ComposePage {
        sheet: sheet_index,
        side: Side::Front,
        turn: front,
        registration: None,
        label: None,
    }];
    if sheet.back {
        pages.push(ComposePage {
            sheet: sheet_index,
            side: Side::Back,
            turn: back_turn(front, sheet.work_style, size, settings.back_rotation, press),
            registration: press.back_registration.map(Box::new),
            label: None,
        });
    }
    pages
}

/// Turn of the back side; see [`plan_output`].
fn back_turn(
    front: Quadrant,
    style: WorkStyle,
    sheet: Size,
    setting: Option<BackRotation>,
    press: PressOutput,
) -> Quadrant {
    let half = |turn: bool| if turn { Quadrant::R180 } else { Quadrant::R0 };
    let Some(duplex) = press.duplex_turn else {
        let extra = setting.is_some_and(|r| r == BackRotation::R180);
        return front.then(half(extra));
    };
    let extra = match setting {
        Some(rotation) => rotation == BackRotation::R180,
        None => {
            // The engine turns a sheet-wise back about the vertical axis of the sheet, a
            // perfected back about the horizontal one (plan 5.5).
            let engine_vertical = (style != WorkStyle::Perfecting) != front.is_sideways();
            let page = front.rotate_size(sheet);
            let portrait = page.h >= page.w;
            let press_vertical = match duplex {
                DuplexTurn::LongEdge => portrait,
                DuplexTurn::ShortEdge => !portrait,
            };
            engine_vertical != press_vertical
        }
    };
    front.inverse().then(half(extra))
}

fn key(
    sheets: &[SheetOutline],
    index: u32,
    pages: &[ComposePage],
    content: FileContent,
) -> FileKey {
    let first = &pages[0];
    let sheet_of = |p: &ComposePage| {
        usize::try_from(p.sheet)
            .ok()
            .and_then(|i| sheets.get(i))
            .map(|s| s.id)
    };
    let first_sheet = sheet_of(first);
    let one_sheet = pages.iter().all(|p| p.sheet == first.sheet);
    let layout = first_sheet.map(|s| s.layout).filter(|&l| {
        pages
            .iter()
            .all(|p| sheet_of(p).is_some_and(|s| s.layout == l))
    });
    FileKey {
        index,
        layout,
        sheet: first_sheet.filter(|_| one_sheet),
        side: pages
            .iter()
            .all(|p| p.side == first.side)
            .then_some(first.side),
        content,
    }
}

#[cfg(test)]
mod tests {
    use spork_model::output::OutputSettings;

    use super::*;

    fn layout(n: u128) -> LayoutId {
        LayoutId(uuid::Uuid::from_u128(n))
    }

    fn sheet(layout_n: u128, index: u32, back: bool, w: f64, h: f64) -> SheetOutline {
        SheetOutline {
            id: SheetKey {
                layout: layout(layout_n),
                index,
            },
            work_style: if back {
                WorkStyle::WorkAndBack
            } else {
                WorkStyle::Simplex
            },
            paper_rect: Rect::new(0.0, 0.0, w, h),
            plate_rect: None,
            back,
            yield_per_sheet: 1,
            variable: false,
        }
    }

    fn job() -> Vec<SheetOutline> {
        vec![
            sheet(1, 0, true, 300.0, 200.0),
            sheet(1, 1, false, 300.0, 200.0),
            sheet(2, 0, true, 300.0, 200.0),
        ]
    }

    fn offset(_: &SheetOutline) -> PressOutput {
        PressOutput::default()
    }

    fn pages(files: &[PlannedFile]) -> Vec<Vec<(u32, Side)>> {
        files
            .iter()
            .map(|f| f.pages.iter().map(|p| (p.sheet, p.side)).collect())
            .collect()
    }

    fn plan(settings: &OutputSettings) -> Vec<PlannedFile> {
        plan_output(&job(), settings, &offset)
    }

    use Side::{Back as B, Front as F};

    #[test]
    fn order_and_split() {
        let mut s = OutputSettings::default();
        assert_eq!(
            pages(&plan(&s)),
            [vec![(0, F), (0, B), (1, F), (2, F), (2, B)]]
        );
        s.sheet_order = SheetOrder::Descending;
        assert_eq!(
            pages(&plan(&s)),
            [vec![(2, F), (2, B), (1, F), (0, F), (0, B)]]
        );
        s.sheet_order = SheetOrder::BacksFirst;
        assert_eq!(
            pages(&plan(&s)),
            [vec![(0, B), (0, F), (1, F), (2, B), (2, F)]]
        );

        s.sheet_order = SheetOrder::Ascending;
        s.split = SplitMode::PerSheet;
        assert_eq!(
            pages(&plan(&s)),
            [vec![(0, F), (0, B)], vec![(1, F)], vec![(2, F), (2, B)]]
        );
        s.split = SplitMode::PerSide;
        assert_eq!(plan(&s).len(), 5);
        s.split = SplitMode::Sheets { count: 2 };
        assert_eq!(
            pages(&plan(&s)),
            [vec![(0, F), (0, B), (1, F)], vec![(2, F), (2, B)]]
        );
        s.split = SplitMode::PerLayout;
        let files = plan(&s);
        assert_eq!(
            pages(&files),
            [vec![(0, F), (0, B), (1, F)], vec![(2, F), (2, B)]]
        );
        assert_eq!(files[0].key.layout, Some(layout(1)));
        assert_eq!(files[0].key.sheet, None);
        assert_eq!(files[1].key.layout, Some(layout(2)));
        s.split = SplitMode::FrontsAndBacks;
        let files = plan(&s);
        assert_eq!(
            pages(&files),
            [vec![(0, F), (1, F), (2, F)], vec![(0, B), (2, B)]]
        );
        assert_eq!(files[1].key.side, Some(B));
        assert_eq!(files[1].key.index, 1);
        assert_eq!(files[0].key.layout, None);

        assert!(plan_output(&[], &s, &offset).is_empty());
    }

    #[test]
    fn keys_name_what_a_file_holds() {
        let s = OutputSettings {
            split: SplitMode::PerSide,
            ..OutputSettings::default()
        };
        let files = plan(&s);
        assert_eq!(
            files[1].key,
            FileKey {
                index: 1,
                layout: Some(layout(1)),
                sheet: Some(SheetKey {
                    layout: layout(1),
                    index: 0
                }),
                side: Some(B),
                content: FileContent::All,
            }
        );
    }

    fn turns(
        settings: &OutputSettings,
        press: PressOutput,
        w: f64,
        h: f64,
    ) -> (Quadrant, Quadrant) {
        let files = plan_output(&[sheet(1, 0, true, w, h)], settings, &|_| press);
        (files[0].pages[0].turn, files[0].pages[1].turn)
    }

    #[test]
    fn plates_turn_both_sides_alike() {
        let mut s = OutputSettings {
            orientation: OutputOrientation::Portrait,
            ..OutputSettings::default()
        };
        let plates = PressOutput::default();
        assert_eq!(
            turns(&s, plates, 300.0, 200.0),
            (Quadrant::R90, Quadrant::R90)
        );
        assert_eq!(
            turns(&s, plates, 200.0, 300.0),
            (Quadrant::R0, Quadrant::R0)
        );
        s.orientation = OutputOrientation::Landscape;
        assert_eq!(
            turns(&s, plates, 200.0, 300.0),
            (Quadrant::R90, Quadrant::R90)
        );
        s.back_rotation = Some(BackRotation::R180);
        assert_eq!(
            turns(&s, plates, 200.0, 300.0),
            (Quadrant::R90, Quadrant::R270)
        );
    }

    #[test]
    fn duplex_backs_follow_the_turning_edge() {
        let mut s = OutputSettings::default();
        let long = PressOutput {
            duplex_turn: Some(DuplexTurn::LongEdge),
            back_registration: Some(DuplexOffset::default()),
        };
        let short = PressOutput {
            duplex_turn: Some(DuplexTurn::ShortEdge),
            ..long
        };
        // Portrait sheet: the long edge is the vertical axis the engine turned about.
        assert_eq!(turns(&s, long, 200.0, 300.0), (Quadrant::R0, Quadrant::R0));
        assert_eq!(
            turns(&s, short, 200.0, 300.0),
            (Quadrant::R0, Quadrant::R180)
        );
        // Landscape sheet: the long edge is horizontal.
        assert_eq!(
            turns(&s, long, 300.0, 200.0),
            (Quadrant::R0, Quadrant::R180)
        );
        assert_eq!(turns(&s, short, 300.0, 200.0), (Quadrant::R0, Quadrant::R0));
        // Turned upright: the sheet's vertical axis now lies across the page, which is
        // portrait, so a long-edge press turns about the other axis.
        s.orientation = OutputOrientation::Portrait;
        assert_eq!(
            turns(&s, long, 300.0, 200.0),
            (Quadrant::R90, Quadrant::R90)
        );
        assert_eq!(
            turns(&s, short, 300.0, 200.0),
            (Quadrant::R90, Quadrant::R270)
        );
        // The setting replaces the derived half turn.
        s.back_rotation = Some(BackRotation::R0);
        assert_eq!(
            turns(&s, long, 300.0, 200.0),
            (Quadrant::R90, Quadrant::R270)
        );

        let files = plan_output(&job(), &OutputSettings::default(), &|_| long);
        assert_eq!(files[0].pages[0].registration, None);
        assert_eq!(
            files[0].pages[1].registration,
            Some(Box::new(DuplexOffset::default()))
        );
    }

    /// Two variable-data layouts of 4 and 3 pieces per sheet and a plain one between them.
    fn records_job() -> Vec<SheetOutline> {
        let vdp = |l: u128, index: u32, pieces: u32| SheetOutline {
            yield_per_sheet: pieces,
            variable: true,
            ..sheet(l, index, false, 300.0, 200.0)
        };
        vec![
            vdp(1, 0, 4),
            vdp(1, 1, 4),
            vdp(1, 2, 4),
            vdp(1, 3, 1),
            sheet(2, 0, true, 300.0, 200.0),
            sheet(2, 1, true, 300.0, 200.0),
            vdp(3, 0, 3),
            vdp(3, 1, 2),
        ]
    }

    #[test]
    fn records_split_each_variable_layout_after_its_sheets_of_count_records() {
        let mut s = OutputSettings {
            split: SplitMode::Records { count: 6 },
            ..OutputSettings::default()
        };
        let sheets_of = |files: &[PlannedFile]| -> Vec<Vec<u32>> {
            files
                .iter()
                .map(|f| {
                    let mut v: Vec<u32> = f.pages.iter().map(|p| p.sheet).collect();
                    v.dedup();
                    v
                })
                .collect()
        };
        // ⌈6 ÷ 4⌉ = 2 sheets per file in layout 1, ⌈6 ÷ 3⌉ = 2 in layout 3; layout 2 whole.
        let files = plan_output(&records_job(), &s, &offset);
        assert_eq!(
            sheets_of(&files),
            [vec![0, 1], vec![2, 3], vec![4, 5], vec![6, 7]]
        );
        assert_eq!(files[1].key.layout, Some(layout(1)));
        assert_eq!(files[2].key.layout, Some(layout(2)));
        // Fewer records than pieces on a sheet: one sheet per file.
        s.split = SplitMode::Records { count: 1 };
        assert_eq!(plan_output(&records_job(), &s, &offset).len(), 4 + 1 + 2);
        // Descending keeps the same record blocks, last first.
        s.split = SplitMode::Records { count: 8 };
        s.sheet_order = SheetOrder::Descending;
        assert_eq!(
            sheets_of(&plan_output(&records_job(), &s, &offset)),
            [vec![7, 6], vec![5, 4], vec![3, 2], vec![1, 0]]
        );
        // A count of 0 counts as 1.
        s.split = SplitMode::Records { count: 0 };
        s.sheet_order = SheetOrder::Ascending;
        assert_eq!(plan_output(&records_job(), &s, &offset).len(), 7);
    }

    #[test]
    fn separate_variable_data_doubles_every_file() {
        let s = OutputSettings {
            split: SplitMode::PerLayout,
            separate_variable_data: true,
            ..OutputSettings::default()
        };
        let files = plan(&s);
        assert_eq!(
            pages(&files),
            [
                vec![(0, F), (0, B), (1, F)],
                vec![(0, F), (0, B), (1, F)],
                vec![(2, F), (2, B)],
                vec![(2, F), (2, B)],
            ]
        );
        let keys: Vec<(u32, FileContent)> =
            files.iter().map(|f| (f.key.index, f.key.content)).collect();
        assert_eq!(
            keys,
            [
                (0, FileContent::Background),
                (1, FileContent::Variable),
                (2, FileContent::Background),
                (3, FileContent::Variable),
            ]
        );
        assert_eq!(files[3].key.layout, Some(layout(2)));
    }
}

#[cfg(test)]
mod file_name_tests {
    use spork_expr::Template;
    use spork_model::job::{PartKind, Product, ProductKind, ProductPart};
    use spork_model::{Generator, JobId, Layout, PartId, ProductId};

    use super::*;

    fn id(n: u128) -> uuid::Uuid {
        uuid::Uuid::from_u128(n)
    }

    fn job() -> Job {
        let mut job = Job::new(JobId(id(1)));
        job.meta.name = "Prospekt".into();
        job.meta.order_number = "A-17".into();
        job.meta.customer = "Muster".into();
        let mut product = Product::new(ProductId(id(2)), "Prospekt", ProductKind::Flat);
        product
            .parts
            .push_back(ProductPart::new(PartId(id(3)), "Inhalt", PartKind::Body));
        job.products.push_back(product);
        let mut layout = Layout::new(
            LayoutId(id(4)),
            "Bogen",
            Generator::Manual { slots: Vec::new() },
        );
        layout.parts = vec![PartId(id(3))];
        job.layouts.push_back(layout);
        job
    }

    fn key() -> FileKey {
        FileKey {
            index: 2,
            layout: Some(LayoutId(id(4))),
            sheet: Some(SheetKey {
                layout: LayoutId(id(4)),
                index: 6,
            }),
            side: Some(Side::Back),
            content: FileContent::Variable,
        }
    }

    fn context() -> RenderContext {
        RenderContext {
            // 2026-12-09 13:30:00 UTC, one hour east.
            now: 1_796_823_000,
            utc_offset_minutes: 60,
            user: "ab".into(),
            host: String::new(),
        }
    }

    fn name(template: &str, key: &FileKey, job: &Job) -> String {
        file_name(&Template::parse(template).unwrap(), key, job, &context())
    }

    #[test]
    fn variables_fill_in() {
        let job = job();
        assert_eq!(
            name(
                "{job.number}_{job.name}_{customer}_{layout}_{layout.name}_{part.name}.pdf",
                &key(),
                &job
            ),
            "A-17_Prospekt_Muster_Bogen_Bogen_Inhalt.pdf"
        );
        assert_eq!(
            name(
                "{sheet.index:02}-{side}-{content}-{counter}-{date:%Y-%m-%d}-{time}-{user}.pdf",
                &key(),
                &job
            ),
            "07-back-variable-3-2026-12-09-14_30-ab.pdf"
        );
    }

    #[test]
    fn forbidden_characters_become_underscores() {
        let mut job = job();
        job.meta.name = "a/b\\c:d*e?f\"g<h>i|j\tk".into();
        assert_eq!(
            name("{job.name}.pdf", &key(), &job),
            "a_b_c_d_e_f_g_h_i_j_k.pdf"
        );
    }

    #[test]
    fn missing_values_are_empty_and_bad_templates_fall_back() {
        let job = job();
        let bare = FileKey {
            index: 0,
            layout: None,
            sheet: None,
            side: None,
            content: FileContent::All,
        };
        assert_eq!(
            name(
                "{job.name}[{layout}|{part.name}|{side}|{sheet.index}]",
                &bare,
                &job
            ),
            "Prospekt[___0]"
        );
        // An unknown variable and a template of nothing usable give the name of the job.
        assert_eq!(name("{gibt.es.nicht}.pdf", &key(), &job), "Prospekt.pdf");
        assert_eq!(name("{layout}", &bare, &job), "Prospekt.pdf");
        let mut unnamed = job.clone();
        unnamed.meta.name = String::new();
        assert_eq!(name("{layout}", &bare, &unnamed), "output.pdf");
    }
}
