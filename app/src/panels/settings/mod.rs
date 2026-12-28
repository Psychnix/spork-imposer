// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings page (`docs/specs/ui/shell.md` 11): the panel `settings` in the main area, with
//! the groups on the left, the fields on the right and a search field on top that filters the
//! fields of all groups. Every change sends `set_settings` with all settings at once; there is no
//! save button. The fields are the components of [`crate::inspector::fields`].
//!
//! The page reads the settings from the session state and only returns [`Out::SetSettings`]; what
//! it sent stays on show for a moment, so a second change in the next frame builds on the first
//! even when the session's answer is not there yet.

mod appearance;
mod backup;
mod checks;
mod general;
mod library;
mod memory;
mod shortcuts;
mod updates;
mod workspaces;

use egui::{Align, Button, Context, Id, Key, Layout, RichText, ScrollArea, TextEdit, Ui, vec2};
use spork_session::Settings;

use crate::commands::palette::fold;
use crate::design::{semibold_font, size, space};
use crate::inspector::fields::Ctx;
use crate::panels::PanelId;
use crate::shell::chrome::{Env, Out};
use crate::texts::Texts;

/// The id of the panel.
pub const ID: &str = "settings";

/// The width from which the groups sit beside the fields; narrower, a list above them.
const WIDE: f32 = 560.0;
/// The width of the list of groups.
const GROUPS: f32 = 180.0;
/// How long, in seconds, the page keeps showing what it sent while the answer is on its way.
const PENDING: f64 = 2.0;

/// A group of the page (`shell.md` 11).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Group {
    /// Language, unit, check before export, default assets, recent files.
    #[default]
    General,
    /// Theme, accent, density, scale, rulers.
    Appearance,
    /// The keymap (`shell.md` 8.4).
    Shortcuts,
    /// The severity of the findings.
    Checks,
    /// History and caches.
    History,
    /// The team folders of the library.
    Library,
    /// The management of the workspaces (`shell.md` 4.3).
    Workspaces,
    /// The update check.
    Updates,
    /// Backing up and restoring the settings.
    Backup,
}

impl Group {
    /// All groups, in the order of the list.
    pub const ALL: [Self; 9] = [
        Self::General,
        Self::Appearance,
        Self::Shortcuts,
        Self::Checks,
        Self::History,
        Self::Library,
        Self::Workspaces,
        Self::Updates,
        Self::Backup,
    ];

    /// The name in commands (`OpenSettings`) and in ids.
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Appearance => "appearance",
            Self::Shortcuts => "shortcuts",
            Self::Checks => "checks",
            Self::History => "history",
            Self::Library => "library",
            Self::Workspaces => "workspaces",
            Self::Updates => "updates",
            Self::Backup => "backup",
        }
    }

    /// The group with this name.
    #[must_use]
    pub fn parse(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|g| g.slug() == slug)
    }

    /// The Fluent message of the title.
    #[must_use]
    pub fn title_key(self) -> String {
        format!("settings-group-{}", self.slug())
    }

    /// Puts the settings of the group back to their defaults. Returns whether the group has any:
    /// the management of the workspaces and the backup are no settings. The list of recent files
    /// is left alone; it has its own "Clear list".
    pub fn reset(self, settings: &mut Settings) -> bool {
        let d = Settings::default();
        match self {
            Self::General => {
                settings.language = d.language;
                settings.units = d.units;
                settings.check_before_export = d.check_before_export;
                settings.default_press = d.default_press;
                settings.default_paper = d.default_paper;
            }
            Self::Appearance => {
                settings.theme = d.theme;
                settings.accent = d.accent;
                settings.density = d.density;
                settings.ui_scale = d.ui_scale;
                settings.ruler_origin = d.ruler_origin;
                settings.reduce_motion = d.reduce_motion;
            }
            Self::Shortcuts => settings.keymap = d.keymap,
            Self::Checks => settings.severity_overrides = d.severity_overrides,
            Self::History => {
                settings.history_memory_mb = d.history_memory_mb;
                settings.history_max_steps = d.history_max_steps;
                settings.render_cache_mb = d.render_cache_mb;
                settings.disk_cache_mb = d.disk_cache_mb;
                settings.cache_max_age_days = d.cache_max_age_days;
            }
            Self::Updates => settings.update_check = d.update_check,
            Self::Library | Self::Workspaces | Self::Backup => return false,
        }
        true
    }
}

/// A field of the page, for the search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// `language`.
    Language,
    /// `units`.
    Units,
    /// `check_before_export`.
    CheckBeforeExport,
    /// `default_press`.
    DefaultPress,
    /// `default_paper`.
    DefaultPaper,
    /// `recent_files`.
    RecentFiles,
    /// The answers to questions that are kept (`confirmations.json`).
    Confirmations,
    /// `theme`.
    Theme,
    /// `accent`.
    Accent,
    /// `density`.
    Density,
    /// `ui_scale`.
    UiScale,
    /// `ruler_origin`.
    RulerOrigin,
    /// `reduce_motion`.
    ReduceMotion,
    /// `keymap`.
    Keymap,
    /// `severity_overrides`.
    Severity,
    /// `history_memory_mb`.
    HistoryMemory,
    /// `history_max_steps`.
    HistorySteps,
    /// `render_cache_mb`.
    RenderCache,
    /// `disk_cache_mb`.
    DiskCache,
    /// `cache_max_age_days`.
    CacheAge,
    /// The caches on disk with their sizes.
    Caches,
    /// The team folders of the library.
    Library,
    /// The management of the workspaces.
    Workspaces,
    /// `update_check`.
    UpdateCheck,
    /// Backing up the settings.
    Backup,
}

impl Field {
    /// All fields, in the order of the page.
    pub const ALL: [Self; 25] = [
        Self::Language,
        Self::Units,
        Self::CheckBeforeExport,
        Self::DefaultPress,
        Self::DefaultPaper,
        Self::RecentFiles,
        Self::Confirmations,
        Self::Theme,
        Self::Accent,
        Self::Density,
        Self::UiScale,
        Self::RulerOrigin,
        Self::ReduceMotion,
        Self::Keymap,
        Self::Severity,
        Self::HistoryMemory,
        Self::HistorySteps,
        Self::RenderCache,
        Self::DiskCache,
        Self::CacheAge,
        Self::Caches,
        Self::Library,
        Self::Workspaces,
        Self::UpdateCheck,
        Self::Backup,
    ];

    /// The group the field is in.
    #[must_use]
    pub fn group(self) -> Group {
        match self {
            Self::Language
            | Self::Units
            | Self::CheckBeforeExport
            | Self::DefaultPress
            | Self::DefaultPaper
            | Self::RecentFiles
            | Self::Confirmations => Group::General,
            Self::Theme
            | Self::Accent
            | Self::Density
            | Self::UiScale
            | Self::RulerOrigin
            | Self::ReduceMotion => Group::Appearance,
            Self::Keymap => Group::Shortcuts,
            Self::Severity => Group::Checks,
            Self::HistoryMemory
            | Self::HistorySteps
            | Self::RenderCache
            | Self::DiskCache
            | Self::CacheAge
            | Self::Caches => Group::History,
            Self::Library => Group::Library,
            Self::Workspaces => Group::Workspaces,
            Self::UpdateCheck => Group::Updates,
            Self::Backup => Group::Backup,
        }
    }

    /// The Fluent message of the label.
    #[must_use]
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Language => "settings-language",
            Self::Units => "settings-units",
            Self::CheckBeforeExport => "settings-check-before-export",
            Self::DefaultPress => "settings-default-press",
            Self::DefaultPaper => "settings-default-paper",
            Self::RecentFiles => "settings-recent-files",
            Self::Confirmations => "ui-settings-confirmations-reset",
            Self::Theme => "settings-theme",
            Self::Accent => "settings-accent",
            Self::Density => "settings-density",
            Self::UiScale => "settings-ui-scale",
            Self::RulerOrigin => "settings-ruler-box",
            Self::ReduceMotion => "settings-reduce-motion",
            Self::Keymap => "settings-keymap",
            Self::Severity => "settings-severity",
            Self::HistoryMemory => "settings-history-memory",
            Self::HistorySteps => "settings-history-limit",
            Self::RenderCache => "settings-render-cache",
            Self::DiskCache => "settings-disk-cache",
            Self::CacheAge => "settings-cache-age",
            Self::Caches => "settings-caches",
            Self::Library => "settings-library-folders",
            Self::Workspaces => "settings-workspaces",
            Self::UpdateCheck => "settings-update-check",
            Self::Backup => "settings-backup",
        }
    }

    /// Further words the search finds the field by.
    fn words(self) -> &'static [&'static str] {
        match self {
            Self::RulerOrigin => &["settings-ruler-corner"],
            Self::HistorySteps => &["settings-history-steps"],
            Self::Backup => &["settings-backup-save", "settings-backup-restore"],
            Self::RecentFiles => &["settings-recent-clear"],
            Self::Caches => &[
                "settings-cache-tiles",
                "settings-cache-analysis",
                "settings-cache-recent",
            ],
            Self::Library => &["settings-library-add", "settings-library-user"],
            _ => &[],
        }
    }

    /// Whether `query` (already folded, see [`fold`]) fits the label, the group or a word of the
    /// field.
    #[must_use]
    pub fn matches(self, texts: &Texts, query: &str) -> bool {
        let hit = |key: &str| fold(&texts.get(key)).contains(query);
        hit(self.label_key())
            || hit(&self.group().title_key())
            || self.words().iter().any(|w| hit(w))
    }
}

/// What the sections with a state of their own keep between frames.
#[derive(Clone, Debug, Default)]
struct Sections {
    /// The search over the findings.
    pub severity_search: String,
    /// The table of shortcuts.
    pub shortcuts: shortcuts::State,
    /// The management of the workspaces.
    pub workspaces: workspaces::State,
    /// The egui pass the section "Speicher" was last drawn in.
    pub caches_pass: Option<u64>,
    /// The egui pass the section "Bibliothek" was last drawn in.
    pub library_pass: Option<u64>,
}

/// What the page keeps between frames.
#[derive(Clone, Debug, Default)]
struct Page {
    group: Group,
    search: String,
    pending: Option<Pending>,
    sections: Sections,
}

/// What was sent and not answered yet.
#[derive(Clone, Debug)]
struct Pending {
    /// What was sent last: all the changes so far.
    settings: Settings,
    /// The generation of `settings_changed` before the first change that is not answered yet.
    generation: u64,
    /// How many changes were sent since then. Every answer raises the generation by one, so the
    /// page keeps showing `settings` until all of them are answered.
    sent: u64,
    /// When the last one was sent, in seconds of the frame clock.
    at: f64,
}

impl Pending {
    /// Whether a change is still on its way.
    fn waiting(&self, generation: u64, now: f64) -> bool {
        generation.saturating_sub(self.generation) < self.sent && now - self.at < PENDING
    }
}

/// Where the page is asked to open at.
#[derive(Clone, Debug, Default)]
struct Goto {
    group: Group,
    search: String,
}

/// A cell of a table row: `width` by `height`, its content from the left and centred in height.
/// The content cannot widen the cell, so the columns of the head and of every row stay under each
/// other.
fn cell(ui: &mut Ui, width: f32, height: f32, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(width, height),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_size(vec2(width, height));
            ui.set_max_width(width);
            add(ui);
        },
    );
}

/// The width a table has for its columns: what is free, less the room a scroll bar takes. The
/// tables always show their bar, so head and rows agree.
fn table_width(ui: &Ui) -> f32 {
    ui.available_width() - ui.spacing().scroll.allocated_width()
}

fn page_id() -> Id {
    Id::unique("spork-settings-page")
}

fn goto_id() -> Id {
    Id::unique("spork-settings-goto")
}

/// Asks the page to open at `group`, with `search` in the search field, when it is drawn next.
pub fn goto(ctx: &Context, group: Group, search: &str) {
    let goto = Goto {
        group,
        search: search.to_owned(),
    };
    ctx.data_mut(|d| d.insert_temp(goto_id(), goto));
}

/// What a group draws its fields with.
struct Cx<'a, 'e> {
    pub env: &'a Env<'e>,
    pub ctx: Ctx<'a>,
    /// The settings as they are now: the state of the session with the changes of this frame.
    pub settings: Settings,
    pub out: &'a mut Vec<Out>,
    pub sections: &'a mut Sections,
    /// The search, folded; empty when the page shows one group.
    query: String,
}

impl Cx<'_, '_> {
    /// Whether the field is on the page: always without a search, else when it fits.
    pub fn wants(&self, field: Field) -> bool {
        self.query.is_empty() || field.matches(self.env.texts, &self.query)
    }

    /// Whether any field of the group is on the page.
    fn any(&self, group: Group) -> bool {
        Field::ALL
            .into_iter()
            .any(|f| f.group() == group && self.wants(f))
    }

    /// Whether the page shows search results (all groups) and not one group.
    pub fn searching(&self) -> bool {
        !self.query.is_empty()
    }
}

/// Draws the page.
pub fn show(ui: &mut Ui, env: &Env<'_>, out: &mut Vec<Out>) {
    let mut page: Page = ui.data(|d| d.get_temp(page_id())).unwrap_or_default();
    if let Some(goto) = ui.data_mut(|d| d.remove_temp::<Goto>(goto_id())) {
        page.group = goto.group;
        page.search = goto.search;
    }
    let now = ui.input(|i| i.time);
    let generation = env.state.settings_generation;
    let base = match &page.pending {
        Some(p) if p.waiting(generation, now) => p.settings.clone(),
        _ => env.state.settings.clone(),
    };
    let Page {
        group,
        search,
        pending,
        sections,
    } = &mut page;

    header(ui, env.texts, search);
    ui.add_space(space::S2);
    let query = fold(search.trim());
    let mut cx = Cx {
        env,
        ctx: Ctx::new(env.texts),
        settings: base.clone(),
        out,
        sections,
        query,
    };
    if ui.available_width() >= WIDE {
        egui::Panel::left("settings-groups")
            .resizable(false)
            .exact_size(GROUPS)
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                list_of_groups(ui, &cx, group, search);
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                body(ui, &mut cx, *group);
            });
    } else {
        group_menu(ui, &cx, group, search);
        ui.add_space(space::S2);
        body(ui, &mut cx, *group);
    }
    cx.sections.shortcuts.frame_done();
    let changed = cx.settings != base;
    if changed {
        let settings = cx.settings.clone();
        cx.out.push(Out::SetSettings(Box::new(settings.clone())));
        // A change while others are not answered yet joins them: the answer to the first one is
        // not the answer to this one.
        let (first, sent) = match pending.as_ref().filter(|p| p.waiting(generation, now)) {
            Some(p) => (p.generation, p.sent + 1),
            None => (generation, 1),
        };
        *pending = Some(Pending {
            settings,
            generation: first,
            sent,
            at: now,
        });
        ui.ctx().request_repaint();
    }
    ui.data_mut(|d| d.insert_temp(page_id(), page));
}

/// The title and the search field.
fn header(ui: &mut Ui, texts: &Texts, search: &mut String) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(texts.get(&PanelId::Settings.title_key())).font(semibold_font(size::LG)),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let edit = TextEdit::singleline(search)
                .hint_text(texts.get("settings-search-hint"))
                .desired_width(240.0);
            let response = ui.add(edit);
            let label = ui.label(RichText::new(texts.get("settings-search")).size(size::SM));
            let response = response.labelled_by(label.id);
            if response.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                search.clear();
            }
        });
    });
}

/// The groups, one under the other.
fn list_of_groups(ui: &mut Ui, cx: &Cx<'_, '_>, group: &mut Group, search: &mut String) {
    let texts = cx.env.texts;
    ScrollArea::vertical()
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for g in Group::ALL {
                let selected = !cx.searching() && *group == g;
                let title = texts.get(&g.title_key());
                let hit = cx.searching() && cx.any(g);
                let text = if hit {
                    RichText::new(title).font(semibold_font(size::MD))
                } else {
                    RichText::new(title)
                };
                let button =
                    Button::selectable(selected, text).min_size(vec2(ui.available_width(), 0.0));
                if ui.add(button).clicked() {
                    *group = g;
                    search.clear();
                }
            }
        });
}

/// The groups as a list that opens, for a page that is too narrow for the list beside the
/// fields.
fn group_menu(ui: &mut Ui, cx: &Cx<'_, '_>, group: &mut Group, search: &mut String) {
    let texts = cx.env.texts;
    ui.horizontal(|ui| {
        let label = ui.label(RichText::new(texts.get("settings-groups")).size(size::SM));
        let shown = texts.get(&group.title_key());
        let response = egui::ComboBox::from_id_salt("settings-group-menu")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for g in Group::ALL {
                    if ui
                        .selectable_label(*group == g, texts.get(&g.title_key()))
                        .clicked()
                    {
                        *group = g;
                        search.clear();
                    }
                }
            });
        response.response.labelled_by(label.id);
    });
}

/// The fields: one group, or the fields of all groups that fit the search.
fn body(ui: &mut Ui, cx: &mut Cx<'_, '_>, group: Group) {
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if cx.searching() {
                let mut any = false;
                for g in Group::ALL {
                    if cx.any(g) {
                        any = true;
                        group_view(ui, cx, g);
                    }
                }
                if !any {
                    let t = cx.env.t;
                    ui.label(
                        RichText::new(cx.env.texts.get("settings-search-none"))
                            .color(t.text_secondary),
                    );
                }
            } else {
                group_view(ui, cx, group);
            }
        });
}

/// The heading of a group and its fields.
fn group_view(ui: &mut Ui, cx: &mut Cx<'_, '_>, group: Group) {
    let texts = cx.env.texts;
    ui.horizontal(|ui| {
        ui.label(RichText::new(texts.get(&group.title_key())).font(semibold_font(size::LG)));
        if !cx.searching() && group.reset(&mut Settings::default()) {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = ui
                    .button(texts.get("settings-reset-group"))
                    .on_hover_text(texts.get("settings-reset-group-hint"));
                if button.clicked() {
                    group.reset(&mut cx.settings);
                }
            });
        }
    });
    ui.add_space(space::S2);
    match group {
        Group::General => general::show(ui, cx),
        Group::Appearance => appearance::show(ui, cx),
        Group::Checks => checks::show(ui, cx),
        Group::History => memory::show(ui, cx),
        Group::Library => library::show(ui, cx),
        Group::Updates => updates::show_updates(ui, cx),
        Group::Backup => backup::show(ui, cx),
        Group::Shortcuts => shortcuts::show(ui, cx),
        Group::Workspaces => workspaces::show(ui, cx),
    }
    ui.add_space(space::S4);
}

/// A whole number from a value of a number field; what is not a number or below zero gives 0.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(super) fn whole(value: f64) -> u32 {
    if value.is_finite() {
        value.round().clamp(0.0, f64::from(u32::MAX)) as u32
    } else {
        0
    }
}

#[cfg(test)]
mod tests;
