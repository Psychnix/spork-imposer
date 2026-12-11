// SPDX-License-Identifier: GPL-3.0-or-later

//! Placing with a click (spec `ui/canvas` 5.2): a mark or a text with the tools Mark and Text,
//! a guide with the tool Guide when the pointer is not dragged.
//!
//! The reference of a mark is a rectangle of the sheet side (the paper, the plate, the printable
//! area or the block of slots). The click lies in one of its nine parts; the anchor point is
//! that part's point and the offset the distance from it to the click, pointing inward.

use serde_json::{Map, Value};
use spork_geom::{Anchor9, Length, Point, Rect, Side};
use spork_model::layout::{BlockAlignment, Generator, Guide, GuideOrientation};
use spork_model::marks::{AnchorAt, MarkAnchor, MarkDefRef, MarkInstance};
use spork_model::{EntityPath, LayoutId, MarkId, PropertyPath};
use spork_session::{Command, DocId, Label, Request, SelectMode, SelectionItem};

use crate::arrange::Panel;
use crate::gesture::{Context, Effect, Hint, inward};
use crate::scene::Scene;
use crate::viewport::ScreenPoint;

/// The rectangle a mark placed by a click hangs on (`ui/canvas` 6.5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Reference {
    /// The paper of the sheet.
    #[default]
    Sheet,
    /// The plate.
    Plate,
    /// The printable area.
    PrintableArea,
    /// The block of slots.
    Block,
}

impl Reference {
    /// All references in the order of the tool options.
    pub const ALL: [Self; 4] = [Self::Sheet, Self::Plate, Self::PrintableArea, Self::Block];

    /// The rectangle on `scene`; `None` where the side has none (no plate, no block).
    #[must_use]
    pub fn rect(self, scene: &Scene) -> Option<Rect> {
        match self {
            Self::Sheet => Some(scene.paper),
            Self::Plate => scene.plate,
            Self::PrintableArea => Some(scene.printable),
            Self::Block => scene.form,
        }
    }

    fn anchor(self, at: AnchorAt) -> MarkAnchor {
        match self {
            Self::Sheet => MarkAnchor::Sheet(at),
            Self::Plate => MarkAnchor::Plate(at),
            Self::PrintableArea => MarkAnchor::PrintableArea(at),
            Self::Block => MarkAnchor::LayoutBlock(at),
        }
    }

    /// The name of the reference in the texts (`canvas-reference-<name>`).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Sheet => "sheet",
            Self::Plate => "plate",
            Self::PrintableArea => "printable",
            Self::Block => "block",
        }
    }
}

/// The ninth of `rect` that holds `p`; a point outside counts for the nearest ninth.
#[must_use]
pub fn ninth(rect: Rect, p: Point) -> Anchor9 {
    let part = |value: f64, from: f64, size: f64| -> usize {
        if size <= 0.0 {
            return 1;
        }
        // Truncation is the point: the third the value falls into, clamped to the ends.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let third = (((value - from) / size) * 3.0).floor().clamp(0.0, 2.0) as usize;
        third
    };
    let column = part(p.x, rect.x0, rect.width());
    // The sheet's y axis points up: the highest third is the top row.
    let row = part(p.y, rect.y0, rect.height());
    match (column, row) {
        (0, 2) => Anchor9::TopLeft,
        (1, 2) => Anchor9::Top,
        (2, 2) => Anchor9::TopRight,
        (0, 1) => Anchor9::Left,
        (1, 1) => Anchor9::Center,
        (2, 1) => Anchor9::Right,
        (0, 0) => Anchor9::BottomLeft,
        (1, 0) => Anchor9::Bottom,
        _ => Anchor9::BottomRight,
    }
}

/// The anchor a click at `p` (sheet point) gives a mark: the ninth of the reference, and the
/// distance from its point to the click, inward and rounded as a drag of a mark rounds it.
/// `None` when the side has no such reference.
#[must_use]
pub fn anchor_at(
    ctx: &Context<'_>,
    scene: &Scene,
    reference: Reference,
    p: Point,
) -> Option<MarkAnchor> {
    let rect = reference.rect(scene)?;
    let anchor = ninth(rect, p);
    let point = anchor.point_on(rect);
    let (sx, sy) = inward(anchor);
    let offset = Point::new(
        ctx.length(ctx.round(sx * (p.x - point.x))),
        ctx.length(ctx.round(sy * (p.y - point.y))),
    );
    Some(reference.anchor(AnchorAt { anchor, offset }))
}

/// The side and the sheet point under `at`, where a click may place something: not on a faded
/// side.
fn target(ctx: &Context<'_>, at: ScreenPoint) -> Option<(Panel, Point)> {
    let (panel, p) = ctx.locate(at)?;
    (!panel.faded).then_some((panel, p))
}

/// A click of the tool Mark or Text at `at`: adds `def` as a new mark `id`, anchored at the
/// click, and selects it. `overrides` are the members the instance starts with besides its
/// anchor. Nothing happens off the sheet, on a faded side or where the reference does not exist.
#[must_use]
pub fn click_mark(
    ctx: &Context<'_>,
    at: ScreenPoint,
    reference: Reference,
    def: MarkDefRef,
    id: MarkId,
    overrides: Map<String, Value>,
) -> Vec<Effect> {
    let Some((panel, p)) = target(ctx, at) else {
        return Vec::new();
    };
    let Some(anchor) = ctx
        .scene(panel.side)
        .and_then(|scene| anchor_at(ctx, scene, reference, p))
    else {
        return Vec::new();
    };
    if ctx.read_only {
        return vec![Effect::Hint(Hint::ReadOnly)];
    }
    let mut overrides = overrides;
    overrides.insert(
        "anchor".to_owned(),
        serde_json::to_value(anchor).unwrap_or(Value::Null),
    );
    let mark = MarkInstance {
        id,
        def,
        enabled: true,
        overrides,
        piece: 1,
    };
    vec![
        Effect::Request(Request::Dispatch {
            doc: ctx.doc,
            command: Command::AddMark {
                layout: ctx.layout.id,
                mark,
            },
            if_revision: Some(ctx.revision),
        }),
        ctx.select(
            vec![SelectionItem::Mark {
                layout: ctx.layout.id,
                id,
            }],
            SelectMode::Replace,
        ),
    ]
}

/// The pointer of the tool Guide was let go without moving: a guide lies at the click, in one
/// step of the history.
#[must_use]
pub(crate) fn click_guide(
    ctx: &Context<'_>,
    panel: Panel,
    p: Point,
    orientation: GuideOrientation,
) -> Vec<Effect> {
    let Some(scene) = ctx.scene(panel.side) else {
        return Vec::new();
    };
    let (value, origin) = match orientation {
        GuideOrientation::Vertical => (p.x, scene.paper.x0),
        GuideOrientation::Horizontal => (p.y, scene.paper.y0),
    };
    add_guide(ctx, orientation, ctx.length(ctx.round(value - origin)))
}

/// A guide at `position` from the left (vertical) or bottom (horizontal) edge of the paper, in
/// one step of the history: the way without the pointer (the position field of the tool).
#[must_use]
pub fn add_guide(
    ctx: &Context<'_>,
    orientation: GuideOrientation,
    position: Length,
) -> Vec<Effect> {
    let mut guides = ctx.layout.guides.clone();
    guides.push(Guide {
        orientation,
        position,
        locked: false,
    });
    set_guides(ctx, &guides)
}

/// The guides of the layout replaced by `guides`, in one step of the history. The `dispatch`
/// has the revision of the `begin_tx`: when that was refused as stale, so is this, and the
/// guides are not written over a change that was not seen.
#[must_use]
pub fn set_guides(ctx: &Context<'_>, guides: &[Guide]) -> Vec<Effect> {
    if ctx.read_only {
        return vec![Effect::Hint(Hint::ReadOnly)];
    }
    guide_requests(ctx.doc, ctx.revision, ctx.layout.id, guides)
        .into_iter()
        .map(Effect::Request)
        .collect()
}

/// The requests that replace the guides of `layout` by `guides` in one step of the history.
/// They concern the layout alone, not a sheet or a side, so a view that shows no sheet can send
/// them as well; `revision` is the one the guides were read at.
#[must_use]
pub fn guide_requests(
    doc: DocId,
    revision: u64,
    layout: LayoutId,
    guides: &[Guide],
) -> Vec<Request> {
    vec![
        Request::BeginTx {
            doc,
            label: Some(Label::new("history-guide")),
            if_revision: Some(revision),
        },
        Request::Dispatch {
            doc,
            command: Command::SetProperty {
                path: PropertyPath {
                    target: EntityPath::Layout { id: layout },
                    pointer: "/guides".to_owned(),
                },
                value: serde_json::to_value(guides).unwrap_or(Value::Null),
            },
            if_revision: Some(revision),
        },
        Request::CommitTx { doc },
    ]
}

/// The guide with this index locked, or unlocked again when it was locked, in one step of the
/// history. Nothing happens for an index the layout does not have.
#[must_use]
pub fn lock_guide(ctx: &Context<'_>, index: usize) -> Vec<Effect> {
    let mut guides = ctx.layout.guides.clone();
    let Some(guide) = guides.get_mut(index) else {
        return Vec::new();
    };
    guide.locked = !guide.locked;
    set_guides(ctx, &guides)
}

/// The guide with this index deleted, in one step of the history. A locked guide cannot be
/// deleted (it is unlocked first), and an index the layout does not have names nothing.
#[must_use]
pub fn delete_guide(ctx: &Context<'_>, index: usize) -> Vec<Effect> {
    let mut guides = ctx.layout.guides.clone();
    if guides.get(index).is_none_or(|g| g.locked) {
        return Vec::new();
    }
    guides.remove(index);
    set_guides(ctx, &guides)
}

/// The block of slots put where `alignment` says (centred, at the gripper, at the side lay),
/// in one step of the history. Nothing happens where the block cannot be moved (spec 8.2) or
/// already sits there.
#[must_use]
pub fn align_block(ctx: &Context<'_>, alignment: BlockAlignment) -> Vec<Effect> {
    if !ctx.block_movable(Side::Front) || ctx.layout.alignment == alignment {
        return Vec::new();
    }
    if ctx.read_only {
        return vec![Effect::Hint(Hint::ReadOnly)];
    }
    vec![
        Effect::Request(Request::BeginTx {
            doc: ctx.doc,
            label: Some(Label::new("history-move-block")),
            if_revision: Some(ctx.revision),
        }),
        Effect::Request(Request::Dispatch {
            doc: ctx.doc,
            command: ctx.layout_property(
                "/alignment",
                serde_json::to_value(alignment).unwrap_or(Value::Null),
            ),
            if_revision: Some(ctx.revision),
        }),
        Effect::Request(Request::CommitTx { doc: ctx.doc }),
    ]
}

/// The two selected slots of one side swap their pages (`sheet.slots.swap`, spec `ui/canvas` 11:
/// the command for what the tool Assign does by dragging). Nothing happens unless exactly two
/// slots of the sheet shown are selected; a ganged or tiled sheet has no pages to swap.
#[must_use]
pub fn swap_selected(ctx: &Context<'_>) -> Vec<Effect> {
    let on = |side| ctx.selected_slots(side);
    let (front, back) = (on(Side::Front), on(Side::Back));
    let [a, b] = match (front.as_slice(), back.as_slice()) {
        ([a, b], []) | ([], [a, b]) => [*a, *b],
        _ => return Vec::new(),
    };
    if matches!(
        ctx.layout.generator,
        Generator::Gang { .. } | Generator::Tiling { .. }
    ) {
        return vec![Effect::Hint(Hint::AssignImpossible)];
    }
    if ctx.read_only {
        return vec![Effect::Hint(Hint::ReadOnly)];
    }
    vec![Effect::Swap {
        layout: ctx.layout.id,
        sheet: ctx.sheet,
        a,
        b,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guides_of_a_layout_are_set_in_one_transaction_that_names_the_layout() {
        let layout = LayoutId::from(uuid::Uuid::from_u128(7));
        let guides = [Guide {
            orientation: GuideOrientation::Vertical,
            position: Length::mm(115.0),
            locked: true,
        }];
        let requests = guide_requests(DocId(3), 12, layout, &guides);
        let [begin, dispatch, commit] = requests.as_slice() else {
            panic!("{requests:?}");
        };
        assert_eq!(
            begin,
            &Request::BeginTx {
                doc: DocId(3),
                label: Some(Label::new("history-guide")),
                if_revision: Some(12),
            }
        );
        let Request::Dispatch {
            doc,
            command: Command::SetProperty { path, value },
            if_revision,
        } = dispatch
        else {
            panic!("{dispatch:?}");
        };
        assert_eq!((*doc, *if_revision), (DocId(3), Some(12)));
        assert_eq!(path.target, EntityPath::Layout { id: layout });
        assert_eq!(path.pointer, "/guides");
        assert_eq!(
            serde_json::from_value::<Vec<Guide>>(value.clone()).expect("guides"),
            guides
        );
        assert_eq!(commit, &Request::CommitTx { doc: DocId(3) });
    }

    #[test]
    fn the_ninth_follows_the_thirds_with_the_top_row_up() {
        let rect = Rect::new(0.0, 0.0, 300.0, 600.0);
        let cases = [
            ((10.0, 590.0), Anchor9::TopLeft),
            ((150.0, 590.0), Anchor9::Top),
            ((290.0, 590.0), Anchor9::TopRight),
            ((10.0, 300.0), Anchor9::Left),
            ((150.0, 300.0), Anchor9::Center),
            ((290.0, 300.0), Anchor9::Right),
            ((10.0, 10.0), Anchor9::BottomLeft),
            ((150.0, 10.0), Anchor9::Bottom),
            ((290.0, 10.0), Anchor9::BottomRight),
            // Outside counts for the nearest ninth.
            ((-50.0, 900.0), Anchor9::TopLeft),
            ((400.0, -5.0), Anchor9::BottomRight),
        ];
        for ((x, y), expected) in cases {
            assert_eq!(ninth(rect, Point::new(x, y)), expected, "{x},{y}");
        }
    }

    #[test]
    fn a_rectangle_without_size_gives_the_centre() {
        let rect = Rect::new(5.0, 5.0, 5.0, 5.0);
        assert_eq!(ninth(rect, Point::new(5.0, 5.0)), Anchor9::Center);
    }
}
