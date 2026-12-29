// SPDX-License-Identifier: GPL-3.0-or-later

//! The status bar (`docs/specs/ui/shell.md` 6): the hint on the left, then the fields of the
//! view, the figures of the job, its findings and sources, the hot folder and the background
//! tasks. A narrow window drops the labels first, then the forms, the usage and the position.

use egui::{Align, Color32, FontId, Layout, Pos2, Rect, Role, Sense, Ui, Vec2, WidgetInfo};
use serde_json::json;
use spork_model::job::SourceStatus;
use spork_session::{Slice, SliceData, Units};

use super::chrome::{Env, Out};
use crate::automation::Badge;
use crate::commands::invocation::Invocation;
use crate::design::icons::{self, Icon};
use crate::design::tokens::{chrome, radius, size, space};
use crate::panels::{self, PanelId};

/// Width of the icon of a field and the gap after it.
const ICON: f32 = 14.0;
const GAP: f32 = 4.0;
/// What the hint keeps at least.
const HINT_MIN: f32 = 120.0;

#[derive(Clone, Debug, PartialEq)]
enum Part {
    Icon(Icon, Color32),
    Text(String),
}

/// One field of the bar.
#[derive(Clone, Debug)]
struct Field {
    /// Which field it is: the order of dropping depends on it.
    id: &'static str,
    /// With labels.
    full: Vec<Part>,
    /// Without labels: symbol and number.
    short: Vec<Part>,
    /// Name for screen readers and the tooltip.
    name: String,
    /// What a click runs; `None` for a field that only shows.
    click: Option<Invocation>,
}

/// How much of the bar is shown, from everything to the least.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Fields with labels.
    Full,
    /// Symbol and number only.
    Short,
    /// Without the forms.
    NoForms,
    /// Without the forms and the usage.
    NoUsage,
    /// Without the forms, the usage and the position.
    NoPosition,
}

impl Stage {
    const ORDER: [Stage; 5] = [
        Stage::Full,
        Stage::Short,
        Stage::NoForms,
        Stage::NoUsage,
        Stage::NoPosition,
    ];

    fn drops(self, id: &str) -> bool {
        match self {
            Stage::Full | Stage::Short => false,
            Stage::NoForms => id == "forms",
            Stage::NoUsage => matches!(id, "forms" | "usage"),
            Stage::NoPosition => matches!(id, "forms" | "usage" | "position"),
        }
    }
}

/// The first stage whose fields fit into `budget`. `width(stage)` is the width they need.
#[must_use]
pub fn stage_for(budget: f32, width: impl Fn(Stage) -> f32) -> Stage {
    Stage::ORDER
        .into_iter()
        .find(|s| width(*s) <= budget)
        .unwrap_or(Stage::NoPosition)
}

/// A number with the decimal separator of the language.
#[must_use]
pub fn number(value: f64, decimals: usize, lang: spork_i18n::Lang) -> String {
    let text = format!("{value:.decimals$}");
    match lang {
        spork_i18n::Lang::De => text.replace('.', ","),
        spork_i18n::Lang::En => text,
    }
}

fn unit_suffix(units: Units) -> &'static str {
    match units {
        Units::Mm => "mm",
        Units::Cm => "cm",
        Units::In => "in",
        Units::Pt => "pt",
    }
}

fn fields(env: &Env<'_>) -> Vec<Field> {
    let t = env.t;
    let texts = env.texts;
    let mut out = Vec::new();
    let text = |s: String| vec![Part::Text(s)];
    if env.active.is_some() {
        if let Some((x, y)) = env.canvas.cursor {
            let suffix = unit_suffix(env.state.settings.units);
            let value = format!(
                "x {} / y {} {suffix}",
                number(x, 1, texts.lang()),
                number(y, 1, texts.lang())
            );
            out.push(Field {
                id: "position",
                full: text(value.clone()),
                short: text(value.clone()),
                name: format!("{}: {value}", texts.get("ui-status-position")),
                click: None,
            });
        }
        if let Some(zoom) = env.canvas.zoom {
            let value = format!("{} %", (zoom * 100.0).round());
            out.push(Field {
                id: "zoom",
                full: text(value.clone()),
                short: text(value.clone()),
                name: format!("{}: {value}", texts.get("ui-status-zoom")),
                click: None,
            });
        }
        if env.canvas.images_unavailable {
            let name = texts.get("canvas-render-unavailable");
            let parts = vec![
                Part::Icon(Icon::Warning, t.warning),
                Part::Text(name.clone()),
            ];
            out.push(Field {
                id: "images",
                full: parts.clone(),
                short: vec![Part::Icon(Icon::Warning, t.warning)],
                name,
                click: None,
            });
        }
        let sheets = env
            .active
            .and_then(|d| env.state.sheets.get(&d).copied())
            .or_else(|| match env.slice(&Slice::Stats) {
                Some(SliceData::Stats { stats }) => Some(stats.sheets),
                _ => None,
            });
        if let Some(count) = sheets {
            let count = count.to_string();
            let full = texts.fmt("ui-status-sheets", &[("count", &count)]);
            out.push(Field {
                id: "sheets",
                full: text(full.clone()),
                short: text(texts.fmt("ui-status-sheets-short", &[("count", &count)])),
                name: full,
                click: None,
            });
        }
        if let Some(SliceData::Stats { stats }) = env.slice(&Slice::Stats) {
            let count = stats.plates.to_string();
            let full = texts.fmt("ui-status-forms", &[("count", &count)]);
            out.push(Field {
                id: "forms",
                full: text(full.clone()),
                short: text(texts.fmt("ui-status-forms-short", &[("count", &count)])),
                name: full,
                click: None,
            });
            let percent = format!("{}", (stats.utilization * 100.0).round());
            let full = texts.fmt("ui-status-usage", &[("percent", &percent)]);
            out.push(Field {
                id: "usage",
                full: text(full.clone()),
                short: text(format!("{percent} %")),
                name: full,
                click: None,
            });
        }
        if let Some(counts) = env.issue_counts() {
            let mut parts = Vec::new();
            for (n, icon, colour) in [
                (counts.errors, Icon::Error, t.danger),
                (counts.warnings, Icon::Warning, t.warning),
                (counts.notes, Icon::Info, t.info),
            ] {
                if n > 0 {
                    parts.push(Part::Icon(icon, colour));
                    parts.push(Part::Text(n.to_string()));
                }
            }
            if parts.is_empty() {
                parts.push(Part::Icon(Icon::Check, t.success));
            }
            let name = format!(
                "{}: {}",
                texts.get("ui-status-issues"),
                if counts.worry() == 0 && counts.notes == 0 {
                    texts.get("ui-issues-none")
                } else {
                    texts.fmt(
                        "ui-issues-count",
                        &[
                            ("errors", &counts.errors.to_string()),
                            ("warnings", &counts.warnings.to_string()),
                            ("notes", &counts.notes.to_string()),
                        ],
                    )
                }
            );
            out.push(Field {
                id: "issues",
                full: parts.clone(),
                short: parts,
                name,
                click: PanelId::Issues
                    .implemented()
                    .then(|| Invocation::with("window.panel", json!({ "panel": "issues" }))),
            });
        }
        if let Some(SliceData::Sources { sources }) = env.slice(&Slice::Sources) {
            let missing = sources
                .iter()
                .filter(|s| s.status == SourceStatus::Missing)
                .count();
            let changed = sources
                .iter()
                .filter(|s| s.status == SourceStatus::Changed)
                .count();
            let (parts, short) = if missing > 0 {
                let label = texts.fmt(
                    "ui-status-sources-missing",
                    &[("count", &missing.to_string())],
                );
                (
                    vec![Part::Icon(Icon::Error, t.danger), Part::Text(label)],
                    vec![
                        Part::Icon(Icon::Error, t.danger),
                        Part::Text(missing.to_string()),
                    ],
                )
            } else if changed > 0 {
                let label = texts.fmt(
                    "ui-status-sources-changed",
                    &[("count", &changed.to_string())],
                );
                (
                    vec![Part::Icon(Icon::Warning, t.warning), Part::Text(label)],
                    vec![
                        Part::Icon(Icon::Warning, t.warning),
                        Part::Text(changed.to_string()),
                    ],
                )
            } else {
                (
                    vec![
                        Part::Icon(Icon::Check, t.success),
                        Part::Text(texts.get("ui-status-sources-ok")),
                    ],
                    vec![Part::Icon(Icon::Check, t.success)],
                )
            };
            let name = parts
                .iter()
                .find_map(|p| match p {
                    Part::Text(s) => Some(s.clone()),
                    Part::Icon(..) => None,
                })
                .unwrap_or_default();
            out.push(Field {
                id: "sources",
                full: parts,
                short,
                name: format!("{}: {name}", texts.get("ui-status-sources")),
                click: None,
            });
        }
    }
    if let Some(badge) = env.link.badge() {
        // Symbol and text, never the colour alone (`hotfolder.md` 11.1).
        let (icon, colour) = match badge {
            Badge::Watching => (Icon::Dot, t.success),
            Badge::Paused => (Icon::Dot, t.warning),
            Badge::Error => (Icon::Error, t.danger),
            Badge::Offline => (Icon::Dot, t.text_secondary),
        };
        let name = texts.get("ui-status-hotfolder");
        let state = texts.get(badge.key());
        out.push(Field {
            id: "hotfolder",
            full: vec![
                Part::Icon(icon, colour),
                Part::Text(format!("{name}: {state}")),
            ],
            short: vec![Part::Icon(icon, colour)],
            name: format!("{name}: {state}"),
            click: Some(Invocation::with(
                "window.workspace",
                json!({ "id": crate::workspaces::AUTOMATION }),
            )),
        });
    }
    out.push(tasks_field(env));
    out
}

/// "No tasks", the one task with its progress, or the number of tasks.
fn tasks_field(env: &Env<'_>) -> Field {
    let texts = env.texts;
    let running = env.state.tasks.running();
    let value = match (running, env.state.tasks.single_running()) {
        (0, _) => texts.get("ui-status-no-tasks"),
        (1, Some(task)) => {
            let kind = texts.get(&super::chrome::task_kind_key(texts, &task.kind));
            match task.fraction() {
                Some(f) => texts.fmt(
                    "ui-status-task",
                    &[
                        ("kind", &kind),
                        ("percent", &((f * 100.0).round() as u32).to_string()),
                    ],
                ),
                None => kind,
            }
        }
        (n, _) => texts.fmt("ui-status-tasks-many", &[("count", &n.to_string())]),
    };
    let short = if running > 1 {
        running.to_string()
    } else {
        value.clone()
    };
    Field {
        id: "tasks",
        full: vec![Part::Text(value.clone())],
        short: vec![Part::Text(short)],
        name: format!("{}: {value}", texts.get("ui-status-tasks")),
        click: Some(Invocation::with(
            "window.panel",
            json!({ "panel": panels::tasks::ID }),
        )),
    }
}

fn parts_width(ui: &Ui, parts: &[Part], font: &FontId) -> f32 {
    parts
        .iter()
        .map(|p| match p {
            Part::Icon(..) => ICON + GAP,
            Part::Text(s) => {
                ui.painter()
                    .layout_no_wrap(s.clone(), font.clone(), Color32::WHITE)
                    .size()
                    .x
                    + GAP
            }
        })
        .sum::<f32>()
        + 2.0 * space::S2
}

/// Draws the status bar.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let label = env.texts.get("ui-status-bar");
    ui.scope_builder(
        egui::UiBuilder::new()
            .accessibility_role(Role::Status)
            .accessibility_label(label),
        |ui| {
            let font = FontId::proportional(size::SM);
            let all = fields(env);
            let budget = (ui.available_width() - HINT_MIN).max(0.0);
            let stage = stage_for(budget, |stage| {
                all.iter()
                    .filter(|f| !stage.drops(f.id))
                    .map(|f| {
                        let parts = if stage == Stage::Full {
                            &f.full
                        } else {
                            &f.short
                        };
                        parts_width(ui, parts, &font)
                    })
                    .sum()
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for field in all.iter().rev().filter(|f| !stage.drops(f.id)) {
                    let parts = if stage == Stage::Full {
                        &field.full
                    } else {
                        &field.short
                    };
                    draw(ui, env, field, parts, &font, out);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    // While the docks are hidden the way back is what the hint says.
                    let (hint, colour) = if env.focus_mode {
                        (
                            Some(env.texts.get("ui-focus-mode-hint")),
                            env.t.text_primary,
                        )
                    } else {
                        (env.canvas.hint.clone(), env.t.text_secondary)
                    };
                    if let Some(hint) = hint {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(hint).font(font.clone()).color(colour),
                            )
                            .truncate(),
                        );
                    }
                });
            });
        },
    );
}

fn draw(
    ui: &mut Ui,
    env: &Env<'_>,
    field: &Field,
    parts: &[Part],
    font: &FontId,
    out: &mut Vec<Out>,
) {
    let width = parts_width(ui, parts, font);
    let sense = if field.click.is_some() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, chrome::STATUS), sense);
    let clickable = field.click.is_some();
    let role = if clickable { Role::Button } else { Role::Label };
    response.widget_info(|| WidgetInfo::labeled(role, true, &field.name));
    let t = env.t;
    let painter = ui.painter();
    if clickable && (response.hovered() || response.has_focus()) {
        painter.rect_filled(rect, radius::FIELD, t.surface_2);
    }
    let mut x = rect.min.x + space::S2;
    let middle = rect.center().y;
    for part in parts {
        match part {
            Part::Icon(icon, colour) => {
                icons::paint(
                    painter,
                    Rect::from_center_size(Pos2::new(x + ICON / 2.0, middle), Vec2::splat(ICON)),
                    *icon,
                    *colour,
                );
                x += ICON + GAP;
            }
            Part::Text(s) => {
                let galley = painter.layout_no_wrap(s.clone(), font.clone(), t.text_primary);
                let w = galley.size().x;
                painter.galley(
                    Pos2::new(x, middle - galley.size().y / 2.0),
                    galley,
                    t.text_primary,
                );
                x += w + GAP;
            }
        }
    }
    let response = response.on_hover_text(&field.name);
    if response.clicked()
        && let Some(call) = &field.click
    {
        out.push(Out::Run(call.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrow_bar_drops_labels_first_then_forms_usage_and_position() {
        let width = |stage: Stage| match stage {
            Stage::Full => 900.0,
            Stage::Short => 600.0,
            Stage::NoForms => 560.0,
            Stage::NoUsage => 500.0,
            Stage::NoPosition => 420.0,
        };
        assert_eq!(stage_for(1000.0, width), Stage::Full);
        assert_eq!(stage_for(700.0, width), Stage::Short);
        assert_eq!(stage_for(570.0, width), Stage::NoForms);
        assert_eq!(stage_for(510.0, width), Stage::NoUsage);
        assert_eq!(stage_for(450.0, width), Stage::NoPosition);
        assert_eq!(stage_for(10.0, width), Stage::NoPosition);
    }

    #[test]
    fn dropped_fields_follow_the_order_of_the_spec() {
        assert!(!Stage::Short.drops("forms"));
        assert!(Stage::NoForms.drops("forms"));
        assert!(!Stage::NoForms.drops("usage"));
        assert!(Stage::NoUsage.drops("usage"));
        assert!(!Stage::NoUsage.drops("position"));
        assert!(Stage::NoPosition.drops("position"));
        assert!(!Stage::NoPosition.drops("issues"));
        assert!(!Stage::NoPosition.drops("tasks"));
    }

    #[test]
    fn numbers_use_the_separator_of_the_language() {
        assert_eq!(number(12.5, 1, spork_i18n::Lang::De), "12,5");
        assert_eq!(number(12.5, 1, spork_i18n::Lang::En), "12.5");
    }
}
