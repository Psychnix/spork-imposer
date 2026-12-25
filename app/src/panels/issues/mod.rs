// SPDX-License-Identifier: GPL-3.0-or-later

//! The Prüfungen panel (`docs/specs/ui/panels-core.md` 8): every finding of the checks with its
//! place, the jump to the place and the fix in the dock (U6). The session hands the findings out
//! sorted and with the severities of the settings; the panel filters, groups and names them.

pub mod model;

use std::collections::BTreeMap;

use egui::{Align, Id, Key, Modifiers, RichText, Role, Sense, Ui, UiBuilder, WidgetInfo, vec2};
use serde_json::json;
use spork_model::{Issue, IssueLoc, Severity};
use spork_session::{DocId, Request, SeverityOverride, Slice, SliceData};

use self::model::{Filter, Grouping, Line, Names, Presence, Step};
use super::frame;
use crate::canvas::header;
use crate::commands::invocation::Invocation;
use crate::design::icons::{self, Icon};
use crate::design::tokens::{size, space};
use crate::panels::pages::model::{Lookup, chunk_slices, find_page};
use crate::panels::registry::PanelId;
use crate::session::{SliceState, SliceStore};
use crate::shell::chrome::{Env, Out, claim_key};

/// Height of a line of the list (a finding has two rows of text).
const LINE_H: f32 = 46.0;

/// The pool is loaded whole for the names of the pages up to this many pages; beyond, a page
/// that is not loaded yet is named without its number.
const POOL_LIMIT: usize = 5000;

/// What the panel keeps between frames, for each document.
#[derive(Clone, Debug, Default)]
struct Local {
    /// What the list shows.
    filter: Filter,
    /// How the list is grouped.
    grouping: Grouping,
    /// The line that has the keyboard.
    current: usize,
    /// The keyboard goes to `current` as soon as it is drawn, and the list scrolls to it.
    focus: bool,
    /// The search field takes the keyboard in the next frame (`Ctrl+F`).
    focus_search: bool,
    /// The places that turned out to be gone, until the session sends a new list.
    gone: Vec<(spork_model::IssueCode, IssueLoc)>,
    /// The revision of the list the places in `gone` were judged against.
    judged: Option<u64>,
    /// The list was up to date in the last frame: a list that becomes up to date again (after
    /// `imposed_changed` or a change) is announced once.
    fresh: bool,
    /// `job.check` asks for an announcement of the list also when it stays up to date.
    ask: bool,
    /// The panel itself asked for the list again (a place was gone): no announcement for it.
    quiet: bool,
    /// How many announcements the live region made (tests count them).
    announcements: u32,
}

fn local_id(doc: DocId) -> Id {
    Id::unique(("issues-panel", doc.0))
}

/// Whether the list shows only the findings about sources and pages in a workspace: each
/// workspace keeps its own choice, on at first in "Seiten" (`panels-core.md` 12.2).
fn places_id(doc: DocId, workspace: &str) -> Id {
    Id::unique(("issues-panel-places", doc.0, workspace))
}

/// `job.check` ran: the live region announces the summary of the next list once, also when the
/// list stays the same (`panels-core.md` 8.7).
pub fn announce(ctx: &egui::Context, doc: DocId) {
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    local.ask = true;
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// How many times the live region of `doc` announced a summary.
#[cfg(test)]
pub fn announcements(ctx: &egui::Context, doc: DocId) -> u32 {
    ctx.data(|d| d.get_temp::<Local>(local_id(doc)))
        .map_or(0, |local| local.announcements)
}

/// A short note in the middle of the panel.
fn note(ui: &mut Ui, env: &Env<'_>, text: &str) {
    ui.add_space(space::S3);
    ui.vertical_centered(|ui| {
        ui.colored_label(env.t.text_secondary, text);
    });
}

/// The slices the panel reads: the findings and the names of their places.
fn wanted(store: Option<&SliceStore>, issues: &[Issue]) -> Vec<Slice> {
    let mut slices = vec![
        Slice::Issues,
        Slice::Sources,
        Slice::Products,
        Slice::Layouts,
        Slice::Imposed { layout: None },
        crate::canvas::scenes::pool(),
    ];
    let Some(store) = store else {
        return slices;
    };
    if let Some(SliceData::Layouts { layouts }) =
        store.get(&Slice::Layouts).and_then(|e| e.data.as_ref())
    {
        slices.extend(layouts.iter().map(|id| Slice::Layout { id: *id }));
    }
    let pages = issues
        .iter()
        .any(|issue| frame::page_of_issue(&issue.location).is_some());
    if pages
        && let Some(total) = crate::panels::pages::model::pool_total(store)
        && total <= POOL_LIMIT
    {
        slices.extend(chunk_slices(0, total.saturating_sub(1), total));
    }
    slices
}

/// "Zur Stelle" of a finding shown by another panel (the signature plan, `panels-domain.md` 6.5):
/// the same steps as in the list (8.4), with the names of the slices that are there.
pub fn go_to(
    ctx: &egui::Context,
    doc: DocId,
    store: &SliceStore,
    issue: &Issue,
    out: &mut Vec<Out>,
) {
    let names = names_of(store, std::slice::from_ref(issue));
    run_steps(ctx, doc, model::jump(&issue.location, &names), out);
}

/// The names of the places, from the slices that are there.
fn names_of(store: &SliceStore, issues: &[Issue]) -> Names {
    let data = |slice: &Slice| store.get(slice).and_then(|e| e.data.as_ref());
    let mut names = Names::default();
    let mut files = BTreeMap::new();
    if let Some(SliceData::Sources { sources }) = data(&Slice::Sources) {
        for source in sources {
            files.insert(source.id, crate::panels::sources::model::file_name(source));
        }
        names.sources = Some(files.clone());
    }
    let mut complete = true;
    for issue in issues {
        let Some(page) = frame::page_of_issue(&issue.location) else {
            continue;
        };
        match find_page(store, page) {
            Lookup::Found { index, page: found } => {
                let source = match &found.kind {
                    spork_model::job::PageKind::Content { source, page_index } => Some((
                        files.get(source).cloned().unwrap_or_default(),
                        page_index + 1,
                    )),
                    _ => None,
                };
                names.pages.insert(
                    page,
                    model::PageName {
                        number: index + 1,
                        source,
                    },
                );
            }
            Lookup::Loading { .. } => complete = false,
            Lookup::Gone => {}
        }
    }
    names.pool_complete = complete;
    if let Some(SliceData::Products { products }) = data(&Slice::Products) {
        names.products = Some(
            products
                .iter()
                .map(|product| model::ProductName {
                    id: product.id,
                    name: product.name.clone(),
                    parts: product
                        .parts
                        .iter()
                        .map(|part| (part.id, part.name.clone()))
                        .collect(),
                })
                .collect(),
        );
    }
    if let Some(SliceData::Layouts { layouts }) = data(&Slice::Layouts) {
        names.layouts = Some(layouts.clone());
        for id in layouts {
            if let Some(SliceData::Layout { layout }) = data(&Slice::Layout { id: *id }) {
                names.layout.insert(
                    *id,
                    model::LayoutName {
                        name: layout.name.clone(),
                        manual: matches!(
                            layout.generator,
                            spork_model::layout::Generator::Manual { .. }
                        ),
                        marks: layout
                            .marks
                            .iter()
                            .map(|mark| {
                                (mark.id, crate::panels::structure::model::mark_name(mark).0)
                            })
                            .collect(),
                    },
                );
            }
        }
    }
    if let Some(sheets) = header::sheets(store) {
        let mut counts: BTreeMap<_, u32> = BTreeMap::new();
        for sheet in sheets {
            let count = counts.entry(sheet.id.layout).or_default();
            *count = (*count).max(sheet.id.index + 1);
        }
        names.sheets = Some(counts);
    }
    names
}

/// Draws the panel.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let Some(doc) = env.active else {
        return;
    };
    let ctx = ui.ctx().clone();
    let store = env.state.store_of(doc);
    let entry = store.and_then(|s| s.get(&Slice::Issues));
    let (issues, hidden) = match entry.and_then(|e| e.data.as_ref()) {
        Some(SliceData::Issues { issues, hidden }) => (issues.as_slice(), *hidden),
        _ => (&[][..], 0),
    };
    frame::want(&ctx, doc, wanted(store, issues));
    let id = local_id(doc);
    let mut local: Local = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let places = places_id(doc, env.workspace);
    local.filter.sources_and_pages = ctx
        .data(|d| d.get_temp(places))
        .unwrap_or(env.workspace == "pages");
    let Some((store, entry)) = store.zip(entry.filter(|e| e.data.is_some())) else {
        note(ui, env, &env.texts.get("panel-issues-loading"));
        return;
    };
    let names = names_of(store, issues);

    // A new list: the places found gone are judged again, and the live region says the
    // summary once (8.7).
    if local.judged != Some(entry.revision) {
        local.gone.clear();
        local.judged = Some(entry.revision);
    }
    let fresh = entry.state == SliceState::Fresh;
    if fresh && (!local.fresh || local.ask) {
        if std::mem::take(&mut local.quiet) && !local.ask {
            // The list the panel asked for itself after a gone place: nothing to say.
        } else {
            local.announcements += 1;
        }
        local.ask = false;
    }
    local.fresh = fresh;

    header_lines(ui, env, doc, &mut local, issues, hidden, out);
    ui.separator();

    if issues.is_empty() {
        ui.add_space(space::S3);
        ui.vertical_centered(|ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                icons::paint(ui.painter(), rect, Icon::Check, env.t.success);
                ui.colored_label(env.t.text_secondary, env.texts.get("panel-issues-empty"));
            });
        });
        ctx.data_mut(|d| d.insert_temp(id, local));
        return;
    }

    // What every finding says and where it is.
    let texts: Vec<String> = issues.iter().map(|i| env.texts.issue(i)).collect();
    let steps: Vec<Vec<String>> = issues
        .iter()
        .map(|i| model::path(&i.location, &names, env.texts))
        .collect();
    let shown: Vec<usize> = (0..issues.len())
        .filter(|&i| model::passes(&local.filter, &issues[i], &texts[i], &steps[i]))
        .collect();
    let lines = model::lines(issues, &shown, local.grouping);
    if lines.is_empty() {
        note(ui, env, &env.texts.get("panel-issues-none-shown"));
        ctx.data_mut(|d| d.insert_temp(id, local));
        return;
    }
    local.current = local.current.min(lines.len() - 1);

    let cx = Cx {
        env,
        doc,
        issues,
        names: &names,
        texts: &texts,
        steps: &steps,
    };
    list(ui, &cx, &lines, &mut local, out);
    ctx.data_mut(|d| d.insert_temp(id, local));
}

/// What the lines of the list read.
struct Cx<'a> {
    env: &'a Env<'a>,
    doc: DocId,
    issues: &'a [Issue],
    names: &'a Names,
    texts: &'a [String],
    steps: &'a [Vec<String>],
}

/// The two lines above the list: the summary with "Prüfen" and the switch, then the filters.
fn header_lines(
    ui: &mut Ui,
    env: &Env<'_>,
    doc: DocId,
    local: &mut Local,
    issues: &[Issue],
    hidden: usize,
    out: &mut Vec<Out>,
) {
    let texts = env.texts;
    let counts = model::counts(issues);
    ui.horizontal_wrapped(|ui| {
        // The summary is the live region: a screen reader says it when the list changes (8.7).
        let summary = ui.label(RichText::new(model::summary(counts, texts)).strong());
        ui.ctx().accesskit_node_builder(summary.id, |node| {
            node.set_live(egui::accesskit::Live::Polite);
        });
        if hidden > 0 {
            let link = ui.link(texts.fmt("panel-issues-hidden", &[("count", &hidden.to_string())]));
            if link.clicked() {
                out.push(Out::Settings("checks"));
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        frame::command_button(ui, env, "job.check", "panel-issues-check", out);
        let mut before = env.state.settings.check_before_export;
        if ui
            .checkbox(&mut before, texts.get("panel-issues-check-before-export"))
            .changed()
        {
            let mut settings = env.state.settings.clone();
            settings.check_before_export = before;
            out.push(Out::SetSettings(Box::new(settings)));
        }
    });
    ui.horizontal_wrapped(|ui| {
        for (at, severity, count) in [
            (0, Severity::Error, counts.errors),
            (1, Severity::Warning, counts.warnings),
            (2, Severity::Info, counts.infos),
        ] {
            let label = format!("{} {count}", texts.get(model::severity_key(severity)));
            if ui
                .selectable_label(local.filter.severities[at], label)
                .clicked()
            {
                local.filter.severities[at] = !local.filter.severities[at];
            }
        }
        let search_id = Id::unique(("issues-search", doc.0));
        let search = ui.add(
            egui::TextEdit::singleline(&mut local.filter.search)
                .id(search_id)
                .hint_text(texts.get("panel-issues-search"))
                .desired_width(140.0),
        );
        if std::mem::take(&mut local.focus_search) {
            search.request_focus();
        }
        egui::ComboBox::new(("issues-grouping", doc.0), texts.get("panel-issues-group"))
            .selected_text(texts.get(local.grouping.key()))
            .show_ui(ui, |ui| {
                for grouping in Grouping::ALL {
                    ui.selectable_value(&mut local.grouping, grouping, texts.get(grouping.key()));
                }
            });
        let view = env.state.view(doc);
        let current = view.and_then(|v| v.active_layout.map(|l| (l, v.active_sheet)));
        let mut only = local.filter.sheet.is_some();
        let toggle = ui.add_enabled(
            current.is_some(),
            egui::Checkbox::new(&mut only, texts.get("panel-issues-current-sheet")),
        );
        if toggle.changed() {
            local.filter.sheet = if only { current } else { None };
        } else if local.filter.sheet.is_some() {
            // The filter follows the sheet the canvas shows.
            local.filter.sheet = current;
        }
        // The workspace "Seiten" starts with the findings about sources and pages only; the
        // switch shows where that filter is on and turns it off (12.2).
        if env.workspace == "pages" || local.filter.sources_and_pages {
            let toggle = ui.checkbox(
                &mut local.filter.sources_and_pages,
                texts.get("panel-issues-sources-and-pages"),
            );
            if toggle.changed() {
                let value = local.filter.sources_and_pages;
                ui.ctx()
                    .data_mut(|d| d.insert_temp(places_id(doc, env.workspace), value));
            }
        }
    });
}

/// The list, drawn only where it is visible.
fn list(ui: &mut Ui, cx: &Cx<'_>, lines: &[Line], local: &mut Local, out: &mut Vec<Out>) {
    let spacing = ui.spacing().item_spacing.y;
    let mut area = egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .id_salt(("issues-list", cx.doc.0));
    if local.focus {
        let top = local.current as f32 * (LINE_H + spacing);
        area = area.vertical_scroll_offset((top - 2.0 * LINE_H).max(0.0));
    }
    let mut moved: Option<usize> = None;
    let mut steps: Option<Vec<Step>> = None;
    area.show_rows(ui, LINE_H, lines.len(), |ui, range| {
        for at in range {
            match &lines[at] {
                Line::Group { key, count } => {
                    ui.allocate_ui(vec2(ui.available_width(), LINE_H), |ui| {
                        ui.with_layout(egui::Layout::left_to_right(Align::Max), |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} ({count})",
                                    model::group_title(key, cx.env.texts)
                                ))
                                .strong(),
                            );
                        });
                    });
                }
                Line::Issue(i) => {
                    let outcome = entry(ui, cx, *i, at, local, out);
                    if let Some(to) = outcome.moved {
                        moved = Some(to);
                    }
                    if outcome.steps.is_some() {
                        steps = outcome.steps;
                    }
                }
            }
        }
    });
    local.focus = false;
    if let Some(to) = moved {
        // Group titles are passed over.
        let forward = to > local.current;
        let mut next = to.min(lines.len() - 1);
        while matches!(lines[next], Line::Group { .. }) {
            if forward && next + 1 < lines.len() {
                next += 1;
            } else if !forward && next > 0 {
                next -= 1;
            } else {
                next = local.current;
                break;
            }
        }
        local.current = next;
        local.focus = true;
    }
    if let Some(steps) = steps {
        run_steps(ui.ctx(), cx.doc, steps, out);
    }
}

/// What a line of a finding asks for.
#[derive(Default)]
struct Outcome {
    /// The keyboard goes to another line.
    moved: Option<usize>,
    /// The jump or the fix to run.
    steps: Option<Vec<Step>>,
}

/// One line of text cut to `width`, laid out but not yet placed.
fn galley(ui: &Ui, text: RichText, width: f32) -> std::sync::Arc<egui::Galley> {
    egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        width,
        egui::TextStyle::Body,
    )
}

/// Places a laid-out line at the cursor and paints it, without a node of its own.
fn paint(ui: &mut Ui, galley: std::sync::Arc<egui::Galley>, colour: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, colour);
}

/// A finding: symbol, text and code, the object path, "Zur Stelle" and "Beheben".
fn entry(
    ui: &mut Ui,
    cx: &Cx<'_>,
    i: usize,
    at: usize,
    local: &mut Local,
    out: &mut Vec<Out>,
) -> Outcome {
    let env = cx.env;
    let t = env.t;
    let issue = &cx.issues[i];
    let steps = &cx.steps[i];
    let mut outcome = Outcome::default();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), LINE_H), Sense::hover());
    let row_id = Id::unique(("issues-row", cx.doc.0, at));
    let response = ui.interact(rect, row_id, Sense::click());
    let name = model::accessible_name(issue, steps, env.texts);
    response.widget_info(|| WidgetInfo::labeled(Role::ListItem, true, &name));
    if local.focus && local.current == at {
        response.request_focus();
    }
    let focused = response.has_focus();
    if focused {
        local.current = at;
        ui.painter()
            .rect_stroke(rect, 2.0, (1.0, t.accent), egui::StrokeKind::Inside);
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, 2.0, t.text_secondary.gamma_multiply(0.1));
    }
    let gone = local
        .gone
        .iter()
        .any(|(code, place)| *code == issue.code && *place == issue.location);
    let fix = model::fix(issue, cx.names);

    let (icon, colour) = match issue.severity {
        Severity::Error => (Icon::Error, t.danger),
        Severity::Warning => (Icon::Warning, t.warning),
        Severity::Info => (Icon::Info, t.info),
    };
    let mut jump = false;
    let mut repair = false;
    {
        // A child that takes no room of its own: the line has it already.
        let ui = &mut ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(space::S1, 2.0))));
        ui.horizontal(|ui| {
            let (mark, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            icons::paint(ui.painter(), mark, icon, colour);
            // Painted, not labels: the entry's accessible name already reads text and path.
            let code = galley(
                ui,
                RichText::new(issue.code.as_str()).size(size::XS),
                f32::INFINITY,
            );
            let room = ui.available_width() - code.size().x - ui.spacing().item_spacing.x;
            paint(
                ui,
                galley(ui, RichText::new(&cx.texts[i]), room),
                t.text_primary,
            );
            paint(ui, code, t.text_secondary);
        });
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            let room = (ui.available_width() - 160.0).max(40.0);
            let path = galley(
                ui,
                RichText::new(model::path_text(steps)).size(size::SM),
                room,
            );
            paint(ui, path, t.text_secondary);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if gone {
                    ui.colored_label(t.warning, env.texts.get("panel-issues-gone"));
                    return;
                }
                if fix.is_some() && ui.small_button(env.texts.get("panel-issues-fix")).clicked() {
                    repair = true;
                }
                if ui
                    .small_button(env.texts.get("panel-issues-jump"))
                    .clicked()
                {
                    jump = true;
                }
            });
        });
    }
    response.context_menu(|ui| severity_menu(ui, env, issue, out));
    if response.double_clicked() {
        jump = true;
    }

    // Keyboard (8.7): arrows, Enter, Ctrl+Enter, Ctrl+F.
    if focused {
        for key in [Key::ArrowUp, Key::ArrowDown, Key::Enter, Key::F] {
            claim_key(ui.ctx(), key);
        }
        ui.input_mut(|input| {
            if input.consume_key(Modifiers::COMMAND, Key::Enter) {
                repair = fix.is_some();
            } else if input.consume_key(Modifiers::NONE, Key::Enter) {
                jump = true;
            } else if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                outcome.moved = Some(at + 1);
            } else if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                outcome.moved = Some(at.saturating_sub(1));
            } else if input.consume_key(Modifiers::COMMAND, Key::F) {
                local.focus_search = true;
            }
        });
    }
    if jump || repair {
        if !gone && model::presence(&issue.location, cx.names) == Presence::Gone {
            // The place is gone: no jump, and the session is asked for the findings again.
            local.gone.push((issue.code, issue.location.clone()));
            local.quiet = true;
            out.push(Out::Refetch(cx.doc, Slice::Issues));
        } else if !gone {
            outcome.steps = if repair {
                fix
            } else {
                Some(model::jump(&issue.location, cx.names))
            };
        }
    }
    outcome
}

/// The context menu of a finding: the severity of its code (8.6).
fn severity_menu(ui: &mut Ui, env: &Env<'_>, issue: &Issue, out: &mut Vec<Out>) {
    let texts = env.texts;
    let code = issue.code.as_str();
    ui.menu_button(
        texts.fmt("panel-issues-severity-of", &[("code", code)]),
        |ui| {
            let own = env.state.settings.severity_overrides.get(code).copied();
            for (value, key) in [
                (Some(SeverityOverride::Error), "panel-issues-severity-error"),
                (
                    Some(SeverityOverride::Warning),
                    "panel-issues-severity-warning",
                ),
                (Some(SeverityOverride::Info), "panel-issues-severity-info"),
                (Some(SeverityOverride::Off), "panel-issues-severity-off"),
                (None, "panel-issues-severity-default"),
            ] {
                if ui.radio(own == value, texts.get(key)).clicked() {
                    let mut settings = env.state.settings.clone();
                    match value {
                        Some(value) => {
                            settings.severity_overrides.insert(code.to_owned(), value);
                        }
                        None => {
                            settings.severity_overrides.remove(code);
                        }
                    }
                    out.push(Out::SetSettings(Box::new(settings)));
                    ui.close();
                }
            }
        },
    );
}

/// Runs the steps of a jump or a fix.
fn run_steps(ctx: &egui::Context, doc: DocId, steps: Vec<Step>, out: &mut Vec<Out>) {
    for step in steps {
        match step {
            Step::View(change) => {
                out.push(Out::Request(Box::new(Request::UpdateView { doc, change })));
            }
            Step::Locate(page) => out.push(Out::Locate(doc, page)),
            Step::Panel(panel) => out.push(panel_out(panel)),
            Step::Inspector(tab, section) => {
                crate::panels::inspector::reveal(ctx, doc, tab, section);
            }
            Step::Layouts => crate::panels::inspector::reveal_layouts(ctx, doc),
            Step::Relink(source) => {
                out.push(Out::Hint(doc, crate::shell::hints::HintOp::Relink(source)));
            }
            Step::UnusedPages => crate::panels::pages::show_unused(ctx, doc),
            Step::Run(command) => out.push(Out::Run(Invocation::new(command))),
            Step::SplitSpreads(page) => out.push(Out::SplitSpreads(doc, vec![page])),
        }
    }
}

fn panel_out(panel: PanelId) -> Out {
    Out::Run(Invocation::with(
        "window.panel",
        json!({ "panel": panel.as_str() }),
    ))
}
