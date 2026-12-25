// SPDX-License-Identifier: GPL-3.0-or-later

//! `sheet.align.*` (`docs/specs/ui/commands.md` 7, `canvas.md` 6.1): the selected slots of the
//! front of a free montage are aligned or distributed, relative to what the tool options of the
//! window say. Locked slots stay where they are.

use spork_canvas::align::{self, Op, Reference};
use spork_geom::{Rect, Side, Unit};
use spork_model::LayoutId;
use spork_model::imposed::ImposedSheet;
use spork_model::job::Job;
use spork_model::layout::{Generator, SlotDef, SlotOverride};
use spork_session::{DocId, Label, Request, Response, SelectionItem, Slice, SliceData, Units};

use super::{Shell, send_step, set_layout_property, step};
use crate::canvas::flags::{Flag, Item};
use crate::canvas::window::AlignTo;
use crate::session::State;
use crate::shell::toasts::Kind as ToastKind;

impl Shell {
    pub(super) fn align_slots(&mut self, doc: DocId, op: Op) {
        let to = self.canvas_of(doc).view.tools.align;
        let selection = self.selection_of(doc);
        let flags = self.view_states.flags(Some(doc));
        let mut shown = None;
        let mut indices = Vec::new();
        for item in &selection {
            let SelectionItem::Slot {
                layout,
                sheet,
                slot,
            } = *item
            else {
                continue;
            };
            // The back of a free montage and the turned half of work and turn mirror the
            // definitions: only those are moved.
            if slot.side != Side::Front || shown.is_some_and(|(l, _)| l != layout) {
                continue;
            }
            shown.get_or_insert((layout, sheet));
            let locked = flags.applies(
                Flag::Locked,
                &Item::Slot {
                    layout,
                    sheet,
                    slot,
                },
            );
            if !locked {
                indices.push(slot.index);
            }
        }
        let few = self
            .texts
            .fmt("canvas-align-few", &[("count", &op.needs().to_string())]);
        let Some((layout, sheet)) = shown.filter(|_| indices.len() >= op.needs()) else {
            self.toasts.push(ToastKind::Info, few, None);
            return;
        };
        let unit = match self.connection.state().settings.units {
            Units::Mm => Unit::Mm,
            Units::Cm => Unit::Cm,
            Units::In => Unit::In,
            Units::Pt => Unit::Pt,
        };
        let align = Aligning {
            doc,
            layout,
            indices,
            op,
            unit,
        };
        self.with_job(doc, move |state, job, revision| {
            if to == AlignTo::Selection {
                align.send(state, job, revision, Reference::Selection);
                return;
            }
            // The paper and the printable area are on the sheet, the definitions have their own
            // origin there: the sheet is read for both, so that they belong to this job. An edit
            // in between makes the step stale.
            let job = job.clone();
            let slice = Slice::Sheet {
                layout,
                index: sheet,
            };
            state.follow_then(
                Request::GetSlice { doc, slice },
                move |state, result| match result {
                    Ok(Response::Slice {
                        data: SliceData::Sheet { sheet, .. },
                        ..
                    }) => {
                        let on_sheet = if to == AlignTo::Sheet {
                            sheet.paper_rect
                        } else {
                            sheet.printable_rect
                        };
                        if let Some(reference) = align.in_definitions(&job, &sheet, on_sheet) {
                            align.send(state, &job, revision, reference);
                        }
                    }
                    Ok(_) => {}
                    Err(error) => state.report(error),
                },
            );
        });
    }
}

/// An alignment once the slots that take part are known.
struct Aligning {
    doc: DocId,
    layout: LayoutId,
    indices: Vec<u32>,
    op: Op,
    unit: Unit,
}

impl Aligning {
    /// The definitions and overrides of the layout, if it is still a free montage.
    fn slots<'a>(&self, job: &'a Job) -> Option<(&'a [SlotDef], &'a [SlotOverride])> {
        let layout = job.layouts.iter().find(|l| l.id == self.layout)?;
        match &layout.generator {
            Generator::Manual { slots } => Some((slots, &layout.overrides)),
            _ => None,
        }
    }

    /// The box `on_sheet` as a reference in the coordinates of the definitions.
    fn in_definitions(&self, job: &Job, sheet: &ImposedSheet, on_sheet: Rect) -> Option<Reference> {
        let (defs, overrides) = self.slots(job)?;
        let placed: Vec<(u32, Rect)> = sheet
            .front
            .placements
            .iter()
            .filter(|p| p.slot.side == Side::Front)
            .map(|p| (p.slot.index, p.trim_rect))
            .collect();
        let origin = align::origin(defs, overrides, &placed, self.unit)?;
        Some(Reference::Box(on_sheet.translate(-origin.x, -origin.y)))
    }

    fn send(&self, state: &mut State, job: &Job, revision: u64, reference: Reference) {
        let Some((defs, overrides)) = self.slots(job) else {
            return;
        };
        // Nothing to write when everything is in its place already.
        let Some(slots) = align::aligned(
            defs,
            overrides,
            &self.indices,
            reference,
            self.op,
            self.unit,
        ) else {
            return;
        };
        let Ok(value) = serde_json::to_value(&slots) else {
            return;
        };
        let command = set_layout_property(self.layout, "/generator/slots", value);
        let label = Label::new("history-align-slots");
        send_step(state, step(self.doc, label, vec![command], revision));
    }
}
