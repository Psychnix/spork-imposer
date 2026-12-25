// SPDX-License-Identifier: GPL-3.0-or-later

//! `sheet.align.*` (`docs/specs/ui/commands.md` 7, `canvas.md` 6.1): the selected slots of the
//! front of a free montage are aligned or distributed, relative to what the tool options of the
//! window say. Locked slots stay where they are.

use spork_canvas::align::{self, Op, Reference};
use spork_geom::{Side, Unit};
use spork_model::layout::Generator;
use spork_session::{DocId, Label, SelectionItem, Slice, SliceData, Units};

use super::{Shell, send_step, set_layout_property, step};
use crate::canvas::flags::{Flag, Item};
use crate::canvas::window::AlignTo;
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
        let reference = match to {
            AlignTo::Selection => Reference::Selection,
            AlignTo::Sheet | AlignTo::Printable => {
                let Some(SliceData::Sheet { sheet, .. }) = self
                    .connection
                    .state()
                    .store_of(doc)
                    .and_then(|store| {
                        store.get(&Slice::Sheet {
                            layout,
                            index: sheet,
                        })
                    })
                    .and_then(|entry| entry.data.as_ref())
                else {
                    return;
                };
                Reference::Box(if to == AlignTo::Sheet {
                    sheet.paper_rect
                } else {
                    sheet.printable_rect
                })
            }
        };
        let unit = match self.connection.state().settings.units {
            Units::Mm => Unit::Mm,
            Units::Cm => Unit::Cm,
            Units::In => Unit::In,
            Units::Pt => Unit::Pt,
        };
        self.with_job(doc, move |state, job, revision| {
            let Some(found) = job.layouts.iter().find(|l| l.id == layout) else {
                return;
            };
            let Generator::Manual { slots } = &found.generator else {
                return;
            };
            // Nothing to write when everything is in its place already.
            let Some(slots) =
                align::aligned(slots, &found.overrides, &indices, reference, op, unit)
            else {
                return;
            };
            let Ok(value) = serde_json::to_value(&slots) else {
                return;
            };
            let command = set_layout_property(layout, "/generator/slots", value);
            let label = Label::new("history-align-slots");
            send_step(state, step(doc, label, vec![command], revision));
        });
    }
}
