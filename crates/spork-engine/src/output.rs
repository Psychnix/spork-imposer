// SPDX-License-Identifier: GPL-3.0-or-later

//! Which output files a job gives and which sheet sides they hold, in which order and turn
//! (plan 6.4, "Ausgabevarianten").

use spork_geom::{Quadrant, Side, Size};
use spork_model::compose::ComposePage;
use spork_model::layout::{DuplexOffset, WorkStyle};
use spork_model::library::{DuplexTurn, Press, PressKind};
use spork_model::output::{BackRotation, OutputMedia, OutputOrientation, SheetOrder, SplitMode};
use spork_model::{ImposedJob, ImposedSheet, Job, LayoutId, LibrarySnapshots, SheetKey};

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

/// The press values for the output of `sheet`: the press of its layout's sheet setup from
/// `library`, the correction of the sheet setup before that of the press (spec
/// `engine-passer` 3). A sheet without layout gives neither; a layout without press only the
/// correction of its sheet setup.
#[must_use]
pub fn press_output(job: &Job, library: &LibrarySnapshots, sheet: &ImposedSheet) -> PressOutput {
    let Some(layout) = job.layouts.iter().find(|l| l.id == sheet.id.layout) else {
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

/// Plans the output files of `job`.
///
/// Every sheet gives its front and, if it has a back form, its back (sheets turned or tumbled
/// with one form give only the front). The order follows `settings.sheet_order`, the split
/// `settings.split`. A job without sheets gives no files.
///
/// Turns: the output orientation turns the front a quarter clockwise where needed. For
/// presses with plates each side is turned the same way. A duplex digital press receives the
/// back physically consistent with the front (the opposite turn) and half a turn more where
/// its turning edge differs from the axis the engine turned the back about; the setting
/// `back_rotation` replaces that half turn.
#[must_use]
pub fn plan_output(
    job: &ImposedJob,
    settings: &spork_model::output::OutputSettings,
    press: &dyn Fn(&ImposedSheet) -> PressOutput,
) -> Vec<PlannedFile> {
    let mut order: Vec<usize> = (0..job.sheets.len()).collect();
    if settings.sheet_order == SheetOrder::Descending {
        order.reverse();
    }
    let backs_first = settings.sheet_order == SheetOrder::BacksFirst;
    // Pages of each sheet, in output order.
    let sheets: Vec<(usize, Vec<ComposePage>)> = order
        .into_iter()
        .map(|i| {
            let sheet = &job.sheets[i];
            let mut pages = sides(i, sheet, settings, press(sheet));
            if backs_first {
                pages.reverse();
            }
            (i, pages)
        })
        .collect();

    let groups: Vec<Vec<ComposePage>> = match settings.split {
        SplitMode::Single => vec![sheets.into_iter().flat_map(|(_, p)| p).collect()],
        SplitMode::PerSheet => sheets.into_iter().map(|(_, p)| p).collect(),
        SplitMode::PerSide => sheets
            .into_iter()
            .flat_map(|(_, p)| p)
            .map(|p| vec![p])
            .collect(),
        SplitMode::Sheets { count } => sheets
            .chunks(usize::try_from(count.max(1)).unwrap_or(usize::MAX))
            .map(|chunk| chunk.iter().flat_map(|(_, p)| p.iter().cloned()).collect())
            .collect(),
        SplitMode::PerLayout => {
            let mut groups: Vec<(LayoutId, Vec<ComposePage>)> = Vec::new();
            for (i, pages) in sheets {
                let layout = job.sheets[i].id.layout;
                match groups.iter_mut().find(|(l, _)| *l == layout) {
                    Some((_, group)) => group.extend(pages),
                    None => groups.push((layout, pages)),
                }
            }
            groups.into_iter().map(|(_, p)| p).collect()
        }
        SplitMode::FrontsAndBacks => {
            let all: Vec<ComposePage> = sheets.into_iter().flat_map(|(_, p)| p).collect();
            let (fronts, backs) = all.into_iter().partition(|p| p.side == Side::Front);
            vec![fronts, backs]
        }
    };

    groups
        .into_iter()
        .filter(|pages| !pages.is_empty())
        .zip(0u32..)
        .map(|(pages, index)| PlannedFile {
            key: key(job, index, &pages),
            pages,
        })
        .collect()
}

/// Front and back page of a sheet.
fn sides(
    index: usize,
    sheet: &ImposedSheet,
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
    if sheet.back.is_some() {
        pages.push(ComposePage {
            sheet: sheet_index,
            side: Side::Back,
            turn: back_turn(front, sheet.work_style, size, settings.back_rotation, press),
            registration: press.back_registration,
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

fn key(job: &ImposedJob, index: u32, pages: &[ComposePage]) -> FileKey {
    let first = &pages[0];
    let sheet_of = |p: &ComposePage| {
        usize::try_from(p.sheet)
            .ok()
            .and_then(|i| job.sheets.get(i))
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
    }
}

#[cfg(test)]
mod tests {
    use spork_geom::Rect;
    use spork_model::imposed::Surface;
    use spork_model::output::OutputSettings;

    use super::*;

    fn layout(n: u128) -> LayoutId {
        LayoutId(uuid::Uuid::from_u128(n))
    }

    fn sheet(layout_n: u128, index: u32, back: bool, w: f64, h: f64) -> ImposedSheet {
        ImposedSheet {
            id: SheetKey {
                layout: layout(layout_n),
                index,
            },
            part: None,
            index_in_part: index,
            copies: 1,
            work_style: if back {
                WorkStyle::WorkAndBack
            } else {
                WorkStyle::Simplex
            },
            paper_rect: Rect::new(0.0, 0.0, w, h),
            plate_rect: None,
            printable_rect: Rect::new(0.0, 0.0, w, h),
            front: Surface::default(),
            back: back.then(Surface::default),
            yield_per_sheet: 1,
            run_length: 1,
        }
    }

    fn job() -> ImposedJob {
        ImposedJob {
            sheets: vec![
                sheet(1, 0, true, 300.0, 200.0),
                sheet(1, 1, false, 300.0, 200.0),
                sheet(2, 0, true, 300.0, 200.0),
            ],
            ..ImposedJob::default()
        }
    }

    fn offset(_: &ImposedSheet) -> PressOutput {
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

        assert!(plan_output(&ImposedJob::default(), &s, &offset).is_empty());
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
            }
        );
    }

    fn turns(
        settings: &OutputSettings,
        press: PressOutput,
        w: f64,
        h: f64,
    ) -> (Quadrant, Quadrant) {
        let job = ImposedJob {
            sheets: vec![sheet(1, 0, true, w, h)],
            ..ImposedJob::default()
        };
        let files = plan_output(&job, settings, &|_| press);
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
            Some(DuplexOffset::default())
        );
    }
}
