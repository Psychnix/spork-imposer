// SPDX-License-Identifier: GPL-3.0-or-later

//! The group "History and memory": how much the history and the tile caches may take.

use egui::Ui;

use super::{Cx, Field, whole};
use crate::commands::invocation::Invocation;
use crate::inspector::fields::{
    DragPhase, NumberEvent, NumberField, NumberKind, Row, Switch, Value,
};
use crate::shell::chrome::Out;

/// What an event of a number field says the value is now; the start of a drag changes nothing.
pub(super) fn value_of(event: NumberEvent) -> Option<f64> {
    let value = match event {
        NumberEvent::Commit(v)
        | NumberEvent::Step { value: v, .. }
        | NumberEvent::Drag {
            phase: DragPhase::Move | DragPhase::End | DragPhase::Cancel,
            value: v,
        } => v,
        NumberEvent::Drag { .. } => return None,
    };
    match value {
        Value::Number(n) => Some(n),
        Value::Length(_) => None,
    }
}

/// A whole number in MiB.
fn mebibytes(
    ui: &mut Ui,
    cx: &Cx<'_, '_>,
    id: &str,
    label_key: &str,
    value: u32,
    range: (f64, f64),
    enabled: bool,
) -> Option<u32> {
    let texts = cx.env.texts;
    let label = texts.get(label_key);
    let spec = Row {
        label: &label,
        unit: Some("MiB"),
        ..Row::default()
    };
    let field = NumberField::new(
        id.to_owned(),
        NumberKind::integer(range.0, range.1),
        Some(Value::Number(f64::from(value))),
    )
    .read_only(!enabled);
    field.show(ui, &cx.ctx, &spec).and_then(value_of).map(whole)
}

pub(super) fn show(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let texts = cx.env.texts;
    if cx.wants(Field::HistoryMemory)
        && let Some(v) = mebibytes(
            ui,
            cx,
            "settings-history-memory",
            "settings-history-memory",
            cx.settings.history_memory_mb,
            (16.0, 16384.0),
            true,
        )
    {
        cx.settings.history_memory_mb = v;
    }
    if cx.wants(Field::HistorySteps) {
        let limited = cx.settings.history_max_steps.is_some();
        let label = texts.get("settings-history-limit");
        let spec = Row {
            label: &label,
            ..Row::default()
        };
        if let Some(on) =
            Switch::new("settings-history-limit", Some(limited)).show(ui, &cx.ctx, &spec)
        {
            cx.settings.history_max_steps = on.then_some(1000);
        }
        if let Some(steps) = cx.settings.history_max_steps {
            let label = texts.get("settings-history-steps");
            let spec = Row {
                label: &label,
                ..Row::default()
            };
            let field = NumberField::new(
                "settings-history-steps",
                NumberKind::integer(10.0, 100_000.0),
                Some(Value::Number(f64::from(steps))),
            );
            if let Some(v) = field.show(ui, &cx.ctx, &spec).and_then(value_of) {
                cx.settings.history_max_steps = Some(whole(v));
            }
        }
    }
    if cx.wants(Field::RenderCache)
        && let Some(v) = mebibytes(
            ui,
            cx,
            "settings-render-cache",
            "settings-render-cache",
            cx.settings.render_cache_mb,
            (16.0, 65536.0),
            true,
        )
    {
        cx.settings.render_cache_mb = v;
    }
    if cx.wants(Field::DiskCache) {
        if let Some(v) = mebibytes(
            ui,
            cx,
            "settings-disk-cache",
            "settings-disk-cache",
            cx.settings.disk_cache_mb,
            (0.0, 1_048_576.0),
            true,
        ) {
            cx.settings.disk_cache_mb = v;
        }
        let t = cx.env.t;
        ui.label(
            egui::RichText::new(texts.get("settings-disk-cache-hint"))
                .size(crate::design::size::SM)
                .color(t.text_secondary),
        );
        if ui.button(texts.get("settings-clear-cache")).clicked() {
            cx.out.push(Out::Run(Invocation::new("help.clear_cache")));
        }
    }
}
