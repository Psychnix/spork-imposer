// SPDX-License-Identifier: GPL-3.0-or-later

//! Variables of conditions, shifts and templates (spec section 6).

use spork_expr::{MapContext, Value};
use spork_geom::Side;
use spork_model::layout::WorkStyle;

use super::{LayoutInfo, MarkData, Piece, SheetCtx, SideCtx};

/// Variables of one sheet side.
pub(super) fn side(
    data: &MarkData,
    layout: &LayoutInfo,
    sheet: &SheetCtx,
    side: &SideCtx<'_>,
    folios: &[u32],
    first_sig: Option<u32>,
) -> MapContext {
    let mut v = MapContext::new();
    let text = |s: &str| Value::Str(s.to_owned());
    let num = |n: u32| Value::Number(f64::from(n));
    v.set("job.name", text(&data.job_name))
        .set("job.number", text(&data.job_number))
        .set("customer", text(&data.customer))
        .set("user", text(&data.user))
        .set("date", Value::DateTime(data.now))
        .set("time", text(&data.now.format("%H:%M").unwrap_or_default()))
        .set("layout.name", text(&layout.name))
        .set("press.name", text(&layout.press))
        .set("paper.name", text(&layout.paper))
        .set("paper.weight", Value::Number(layout.weight))
        .set("work_style", text(work_style(sheet.work_style)))
        .set(
            "side",
            text(match side.side {
                Side::Front => "front",
                Side::Back => "back",
            }),
        )
        .set(
            "surface",
            text(match (side.side, sheet.doubled) {
                (_, true) => "both",
                (Side::Front, false) => "front",
                (Side::Back, false) => "back",
            }),
        );
    let part = sheet.part.and_then(|p| data.parts.get(&p));
    let (index, count) = data.sheet_position(sheet);
    v.set("sheet.index", num(index + 1))
        .set("sheet.count", num(count))
        .set("part.name", text(part.map_or("", |p| p.name.as_str())))
        .set("colors", text(part.map_or("", |p| p.colors.as_str())));
    let sigs = part.map_or(layout.signatures, |p| p.signatures);
    v.set("signature.index", num(first_sig.map_or(0, |i| i + 1)))
        .set("signature.count", num(sigs));
    match sheet.tile {
        Some(t) => v
            .set(
                "tile.label",
                Value::Str(crate::generator::tile_label(t.row, t.col)),
            )
            .set("tile.row", num(t.row + 1))
            .set("tile.col", num(t.col + 1))
            .set("tile.index", num(t.index + 1))
            .set("tile.count", num(t.count)),
        None => v
            .set("tile.label", text(""))
            .set("tile.row", num(0))
            .set("tile.col", num(0))
            .set("tile.index", num(0))
            .set("tile.count", num(0)),
    };
    match (folios.iter().min(), folios.iter().max()) {
        (Some(&first), Some(&last)) => {
            v.set("pages.first", num(first))
                .set("pages.last", num(last));
        }
        _ => {
            v.set("pages.first", text("")).set("pages.last", text(""));
        }
    }
    let mut files: Vec<&str> = Vec::new();
    for name in side
        .pieces
        .iter()
        .filter_map(|p| p.source.and_then(|s| data.files.get(&s.source)))
    {
        if !files.contains(&name.as_str()) {
            files.push(name);
        }
    }
    v.set("file.name", text(&files.join(", ")));
    v
}

/// Variables of one slot, asked before those of its side; `counter` is that of the mark's
/// piece (Spec VDP 4).
pub(super) fn slot(data: &MarkData, piece: &Piece, counter: Option<u64>) -> MapContext {
    let mut v = MapContext::new();
    let folio = piece
        .folio
        .map_or(Value::Str(String::new()), |f| Value::Number(f64::from(f)));
    let label = piece
        .page
        .and_then(|p| data.labels.get(&p).cloned())
        .or_else(|| piece.folio.map(|f| f.to_string()))
        .unwrap_or_default();
    let file = piece
        .source
        .and_then(|s| data.files.get(&s.source).cloned())
        .unwrap_or_default();
    v.set("slot.page", folio)
        .set("slot.label", Value::Str(label))
        .set("file.name", Value::Str(file));
    if let Some(c) = counter {
        #[expect(clippy::cast_precision_loss, reason = "counters stay far below 2^52")]
        v.set("counter", Value::Number(c as f64));
    }
    if let Some(sig) = piece.sig {
        v.set("signature.index", Value::Number(f64::from(sig.index + 1)));
    }
    v
}

/// Variables of one signature spine.
pub(super) fn spine(index: u32) -> MapContext {
    let mut v = MapContext::new();
    v.set("signature.index", Value::Number(f64::from(index + 1)));
    v
}

/// The work style as in the job file.
pub(crate) fn work_style(style: WorkStyle) -> &'static str {
    match style {
        WorkStyle::Simplex => "simplex",
        WorkStyle::Perfecting => "perfecting",
        WorkStyle::WorkAndBack => "work_and_back",
        WorkStyle::WorkAndTurn => "work_and_turn",
        WorkStyle::WorkAndTumble => "work_and_tumble",
        WorkStyle::WorkAndTwist => "work_and_twist",
    }
}
