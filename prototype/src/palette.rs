// SPDX-License-Identifier: GPL-3.0-or-later

//! Command palette (spec section 7): overlay with search field, grouped results, shortcuts
//! and pinning.

use egui::{
    Align, Align2, CornerRadius, Frame, Id, Key, Layout, Margin, Modifiers, Order, RichText, Role,
    ScrollArea, Sense, TextEdit, Ui, Vec2, WidgetInfo, vec2,
};

use crate::icons::Icon;
use crate::lang::tr;
use crate::model::{Ctx, Workspace};
use crate::panels::PanelId;
use crate::sample::{RECENTS, SHEET_COUNT};
use crate::state::{Cmd, State};
use crate::texts;
use crate::tokens::{self, radius, size};
use crate::widgets;

const WIDTH: f32 = 640.0;
const ROW_HEIGHT: f32 = 30.0;

/// Result groups in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    /// Pinned entries.
    Pinned,
    /// Commands.
    Commands,
    /// Settings (fields, theme).
    Settings,
    /// Panels.
    Panels,
    /// Workspaces.
    Workspaces,
    /// Sheets.
    Sheets,
    /// Recent files.
    Recent,
}

/// One palette entry.
#[derive(Debug, Clone)]
pub struct Entry {
    /// Stable key for pinning.
    pub key: String,
    /// Shown title.
    pub title: String,
    /// Group.
    pub group: Group,
    /// Keyboard shortcut text.
    pub shortcut: String,
    /// Extra search words.
    pub keywords: &'static str,
    /// What happens.
    pub cmd: Cmd,
    /// Kind of the hit: command, field, sheet, panel, workspace or file (U8).
    pub kind: &'static str,
    /// Object path of a field hit (U8), empty for the others.
    pub path: String,
}

fn entry(group: Group, title: &str, shortcut: &str, keywords: &'static str, cmd: Cmd) -> Entry {
    Entry {
        key: format!("{group:?}/{title}"),
        title: title.to_owned(),
        group,
        shortcut: shortcut.to_owned(),
        keywords,
        cmd,
        kind: kind_of(group),
        path: String::new(),
    }
}

fn kind_of(group: Group) -> &'static str {
    match group {
        Group::Pinned | Group::Commands => tr("Befehl", "Command"),
        Group::Settings => tr("Feld", "Field"),
        Group::Panels => tr("Panel", "Panel"),
        Group::Workspaces => tr("Arbeitsbereich", "Workspace"),
        Group::Sheets => tr("Bogen", "Sheet"),
        Group::Recent => tr("Datei", "File"),
    }
}

/// All entries of the palette.
#[must_use]
pub fn entries(st: &State) -> Vec<Entry> {
    use Group::{Commands, Panels, Recent, Settings, Sheets, Workspaces};
    let mut out = vec![
        entry(
            Commands,
            texts::CMD_EXPORT.s(),
            texts::SC_EXPORT.s(),
            "ausgeben pdf schreiben",
            Cmd::Export,
        ),
        entry(
            Commands,
            texts::CMD_UNDO.s(),
            texts::SC_UNDO.s(),
            "zurück",
            Cmd::Undo,
        ),
        entry(
            Commands,
            texts::CMD_REDO.s(),
            texts::SC_REDO.s(),
            "wiederherstellen",
            Cmd::Redo,
        ),
        entry(
            Commands,
            texts::CMD_ZOOM_FIT.s(),
            texts::SC_ZOOM_FIT.s(),
            "ansicht einpassen",
            Cmd::ZoomFit,
        ),
        entry(
            Commands,
            texts::CMD_SIDE_FRONT.s(),
            "",
            "ansicht",
            Cmd::Side(crate::model::SideView::Front),
        ),
        entry(
            Commands,
            texts::CMD_SIDE_BACK.s(),
            "",
            "ansicht",
            Cmd::Side(crate::model::SideView::Back),
        ),
        entry(
            Commands,
            texts::CMD_SIDE_BOTH.s(),
            "",
            "ansicht",
            Cmd::Side(crate::model::SideView::SideBySide),
        ),
        entry(
            Commands,
            texts::CMD_NEXT_SHEET.s(),
            "",
            "bogen weiter",
            Cmd::StepSheet(1),
        ),
        entry(
            Commands,
            texts::CMD_PREVIOUS_SHEET.s(),
            "",
            "bogen zurück",
            Cmd::StepSheet(-1),
        ),
        entry(
            Commands,
            texts::CMD_NEW.s(),
            texts::SC_NEW.s(),
            "start schnellstart datei",
            Cmd::NewJob,
        ),
    ];
    for (id, section) in [
        (
            (Ctx::Sheet, "Bundsteg"),
            tr("Bogen › Anordnung", "Sheet › Arrangement"),
        ),
        (
            (Ctx::Sheet, "Seitensteg"),
            tr("Bogen › Anordnung", "Sheet › Arrangement"),
        ),
        (
            (Ctx::Sheet, "Kopfsteg"),
            tr("Bogen › Anordnung", "Sheet › Arrangement"),
        ),
        (
            (Ctx::Sheet, "Vorfalz"),
            tr("Bogen › Anordnung", "Sheet › Arrangement"),
        ),
        (
            (Ctx::Sheet, "Greiferrand"),
            tr("Bogen › Bogen", "Sheet › Sheet"),
        ),
        (
            (Ctx::Job, "Anschnitt"),
            tr("Auftrag › Beschnitt", "Job › Trim"),
        ),
    ] {
        let mut e = entry(
            Settings,
            &texts::field_label(id.1),
            "",
            "feld inspector abstand field spacing gutter",
            Cmd::FocusField(id),
        );
        e.path = format!("{} › {section}", tr("Inspector", "Inspector"));
        out.push(e);
    }
    let theme_title = texts::theme_title(st.theme);
    let mut theme = entry(
        Settings,
        &theme_title,
        "",
        "thema hell dunkel darstellung theme light dark",
        Cmd::ToggleTheme,
    );
    theme.kind = tr("Befehl", "Command");
    out.push(theme);
    for panel in PanelId::ALL {
        out.push(entry(
            Panels,
            &texts::panel_entry(panel),
            "",
            "panel fenster anzeigen",
            Cmd::ShowPanel(panel),
        ));
    }
    for (i, ws) in Workspace::ALL.into_iter().enumerate() {
        let sc = texts::sc_workspace(i);
        out.push(entry(
            Workspaces,
            texts::workspace_name(ws),
            &sc,
            "arbeitsbereich",
            Cmd::Workspace(ws),
        ));
    }
    for sheet in 0..SHEET_COUNT {
        out.push(entry(
            Sheets,
            &texts::sheet_title(sheet),
            "",
            "bogen wechseln",
            Cmd::SelectSheet(sheet),
        ));
    }
    for (i, r) in RECENTS.iter().enumerate() {
        out.push(entry(
            Recent,
            r.name,
            "",
            "datei öffnen",
            Cmd::OpenRecent(i),
        ));
    }
    // Menu commands that are not yet listed under the same title.
    let known: Vec<String> = out.iter().map(|e| e.title.to_lowercase()).collect();
    for menu in &crate::menu::MENUS {
        crate::menu::walk(menu.nodes, &mut |item| {
            let title = item.title();
            if known.contains(&title.to_lowercase()) || item.cond.iter().any(|c| !c.holds(st)) {
                return;
            }
            let sc = if item.sc.is_empty() {
                String::new()
            } else {
                crate::lang::shortcut(item.sc)
            };
            out.push(entry(Commands, title, &sc, "", Cmd::Menu(item.id, 0)));
        });
    }
    out
}

fn score(entry: &Entry, query: &str) -> Option<u32> {
    let title = entry.title.to_lowercase();
    let hay = format!("{title} {}", entry.keywords);
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Some(10);
    }
    if !query.split_whitespace().all(|token| hay.contains(token)) {
        return None;
    }
    Some(if title == query {
        0
    } else if title.starts_with(&query) {
        1
    } else if title.split_whitespace().any(|w| w.starts_with(&query)) {
        2
    } else if title.contains(&query) {
        3
    } else {
        4
    })
}

/// Entries matching `query`, grouped: pinned first, then groups by their best match.
#[must_use]
pub fn search(st: &State, query: &str) -> Vec<Entry> {
    let mut hits: Vec<(u32, Entry)> = entries(st)
        .into_iter()
        .filter_map(|e| score(&e, query).map(|s| (s, e)))
        .collect();
    for (_, e) in &mut hits {
        if st.pinned.contains(&e.key) {
            e.group = Group::Pinned;
        }
    }
    let group_best = |g: Group, hits: &[(u32, Entry)]| {
        hits.iter()
            .filter(|(_, e)| e.group == g)
            .map(|(s, _)| *s)
            .min()
            .unwrap_or(99)
    };
    let mut order: Vec<(Group, u32)> = [
        Group::Pinned,
        Group::Commands,
        Group::Settings,
        Group::Panels,
        Group::Workspaces,
        Group::Sheets,
        Group::Recent,
    ]
    .into_iter()
    .map(|g| {
        (
            g,
            if g == Group::Pinned {
                0
            } else {
                group_best(g, &hits)
            },
        )
    })
    .collect();
    order.sort_by_key(|(g, best)| (if *g == Group::Pinned { 0 } else { 1 }, *best, *g));
    let mut out = Vec::new();
    for (g, _) in order {
        let mut part: Vec<&(u32, Entry)> = hits.iter().filter(|(_, e)| e.group == g).collect();
        part.sort_by_key(|(s, _)| *s);
        out.extend(part.into_iter().map(|(_, e)| e.clone()));
    }
    out
}

/// State of the palette.
#[derive(Debug, Clone, Default)]
pub struct Palette {
    open: bool,
    query: String,
    selected: usize,
    just_opened: bool,
    restore_focus: Option<Id>,
    scroll_to_selected: bool,
}

impl Palette {
    /// Whether the palette is shown.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens the palette and remembers the focus.
    pub fn open(&mut self, ctx: &egui::Context) {
        if !self.open {
            self.open = true;
            self.query.clear();
            self.selected = 0;
            self.just_opened = true;
            self.restore_focus = ctx.memory(egui::Memory::focused);
        }
    }

    /// Closes the palette and gives the focus back.
    pub fn close(&mut self, ctx: &egui::Context) {
        if self.open {
            self.open = false;
            if let Some(id) = self.restore_focus.take() {
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
    }

    fn search_id() -> Id {
        Id::unique("palette-search")
    }
}

/// Shows the palette; returns the chosen command.
pub fn show(ctx: &egui::Context, st: &mut State) -> Option<Cmd> {
    if !st.palette.open {
        return None;
    }
    let t = tokens::current(ctx);
    let (up, down, enter, escape, pin) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::NONE, Key::Escape),
            i.consume_key(Modifiers::COMMAND, Key::P),
        )
    });
    if escape {
        st.palette.close(ctx);
        return None;
    }
    let previous_query = st.palette.query.clone();
    let mut chosen: Option<Cmd> = None;
    let mut toggle_pin: Option<String> = None;
    let count = search(st, &st.palette.query).len();
    if down && count > 0 {
        st.palette.selected = (st.palette.selected + 1) % count;
        st.palette.scroll_to_selected = true;
    }
    if up && count > 0 {
        st.palette.selected = (st.palette.selected + count - 1) % count;
        st.palette.scroll_to_selected = true;
    }

    let area = egui::Area::new(Id::unique("palette"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 64.0))
        .show(ctx, |ui| {
            Frame::popup(ui.style())
                .corner_radius(CornerRadius::same(radius::OVERLAY))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(WIDTH);
                    ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
                        n.set_role(Role::Dialog);
                        n.set_label(texts::PALETTE_NAME.s());
                    });
                    let mut query = std::mem::take(&mut st.palette.query);
                    let search = ui.add(
                        TextEdit::singleline(&mut query)
                            .id(Palette::search_id())
                            .hint_text(texts::PALETTE_HINT.s())
                            .font(egui::FontId::proportional(size::LG))
                            .desired_width(f32::INFINITY),
                    );
                    search.widget_info(|| {
                        let mut info =
                            WidgetInfo::labeled(Role::TextInput, true, texts::PALETTE_SEARCH.s());
                        info.current_text_value = Some(query.clone());
                        info
                    });
                    ui.ctx().accesskit_node_builder(search.id, |n| {
                        n.set_label(texts::PALETTE_SEARCH.s());
                    });
                    st.palette.query = query;
                    if st.palette.just_opened {
                        search.request_focus();
                        st.palette.just_opened = false;
                    }
                    if st.palette.query != previous_query {
                        st.palette.selected = 0;
                    }
                    let hits = search_hits(st);
                    st.palette.selected = st.palette.selected.min(hits.len().saturating_sub(1));
                    ui.add_space(6.0);
                    if hits.is_empty() {
                        ui.label(widgets::secondary(ui, texts::PALETTE_EMPTY.s()));
                    }
                    ScrollArea::vertical()
                        .max_height(ROW_HEIGHT * 11.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            let mut last_group = None;
                            for (i, e) in hits.iter().enumerate() {
                                if last_group != Some(e.group) {
                                    last_group = Some(e.group);
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(texts::group_name(e.group))
                                            .size(size::XS)
                                            .color(t.text_secondary),
                                    );
                                }
                                row(ui, st, i, e, &mut chosen, &mut toggle_pin, &t);
                            }
                        });
                    st.palette.scroll_to_selected = false;
                    if enter && chosen.is_none() {
                        chosen = hits.get(st.palette.selected).map(|e| e.cmd.clone());
                    }
                    if pin && let Some(e) = hits.get(st.palette.selected) {
                        toggle_pin = Some(e.key.clone());
                    }
                });
        });
    if let Some(key) = toggle_pin
        && !st.pinned.remove(&key)
    {
        st.pinned.insert(key);
    }
    let pressed_outside = ctx.input(|i| {
        i.pointer.any_pressed()
            && i.pointer
                .interact_pos()
                .is_some_and(|p| !area.response.rect.contains(p))
    });
    if chosen.is_some() || pressed_outside {
        st.palette.close(ctx);
    }
    chosen
}

fn search_hits(st: &State) -> Vec<Entry> {
    search(st, &st.palette.query)
}

fn row(
    ui: &mut Ui,
    st: &mut State,
    index: usize,
    e: &Entry,
    chosen: &mut Option<Cmd>,
    toggle_pin: &mut Option<String>,
    t: &tokens::Tokens,
) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    let selected = index == st.palette.selected;
    if response.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
        st.palette.selected = index;
    }
    let name = if e.path.is_empty() {
        format!("{}, {}", e.title, e.kind)
    } else {
        format!("{}, {}, {}", e.title, e.kind, e.path)
    };
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name.clone()));
    if selected {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius::FIELD), t.surface_3);
        ui.painter().rect_filled(
            egui::Rect::from_min_size(rect.min, vec2(3.0, rect.height())),
            CornerRadius::ZERO,
            t.accent,
        );
        if st.palette.scroll_to_selected {
            response.scroll_to_me(None);
        }
    }
    let pinned = st.pinned.contains(&e.key);
    let mut inner = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(vec2(10.0, 0.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    inner.label(RichText::new(&e.title).size(size::MD).color(t.text_primary));
    inner.label(
        RichText::new(format!("· {}", e.kind))
            .size(size::XS)
            .color(t.text_secondary),
    );
    if !e.path.is_empty() {
        inner.label(
            RichText::new(&e.path)
                .size(size::XS)
                .color(t.text_secondary),
        );
    }
    inner.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let pin = widgets::icon_button_sized(
            ui,
            if pinned { Icon::PinFilled } else { Icon::Pin },
            14.0,
            &texts::pin_name(&e.title, pinned),
            if pinned {
                texts::UNPIN.s()
            } else {
                texts::PIN.s()
            },
            pinned,
        );
        if pin.clicked() {
            *toggle_pin = Some(e.key.clone());
        }
        if !e.shortcut.is_empty() {
            ui.label(
                RichText::new(&e.shortcut)
                    .size(size::SM)
                    .color(t.text_secondary),
            );
        }
    });
    if response.clicked() && toggle_pin.is_none() {
        *chosen = Some(e.cmd.clone());
    }
}
