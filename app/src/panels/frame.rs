// SPDX-License-Identifier: GPL-3.0-or-later

//! What the panels of the core group have in common (spec `ui/panels-core.md` 1):
//!
//! * the slices a panel wants. A panel records them while it draws; the shell asks the session
//!   for them in the next frame, so a panel that is not drawn (a hidden tab) stops asking;
//! * the thumbnails: the tile service of the panels, a small one of its own with its own disk
//!   cache folder, so that the page images of the canvas and the thumbnails do not push each
//!   other out of the same caches;
//! * the start of a drag that the canvas takes over ([`DragPayload`]).

use std::cell::RefCell;
use std::sync::Arc;

use egui::{Context, DragAndDrop, Id, Pos2, Rect, Ui};
use spork_canvas::payload::DragPayload;
use spork_geom::{DecimalStyle, Length, Unit};
use spork_i18n::Lang;
use spork_model::common::{EntityPath, PropertyPath, SourceId};
use spork_model::{IssueLoc, PageId, PartId};
use spork_session::{DocId, Settings, Slice, SliceData, Units};

use crate::canvas::options::unit_label;
use crate::commands::dispatch;
use crate::commands::invocation::Invocation;
use crate::commands::registry;
use crate::shell::chrome::{Env, Out};
use crate::texts::Texts;

use crate::canvas::Render;
use crate::render::service::{
    Drawing, Frame, Limits, PageInfo, Region, Status, TileService, Visible,
};
use crate::session::{SliceState, SliceStore};

/// Memory for the textures of the thumbnails, in megabytes.
const THUMB_RAM_MB: usize = 96;
/// Disk for the images of the thumbnails, in megabytes.
const THUMB_DISK_MB: u64 = 256;
/// Worker processes for the thumbnails: they never take more than a few of the cores.
const THUMB_WORKERS: usize = 2;
/// The folder of the thumbnail cache below the folder of the disk cache of the application.
const THUMB_DIR: &str = crate::shell::caches::PANEL_TILES;

/// The id of the list of wanted slices of a document.
fn wanted_id(doc: DocId) -> Id {
    Id::unique(("panel-wanted-slices", doc.0))
}

/// The page an issue is about: the issue of the page itself, or one about a property of it (an
/// invalid scale or number of copies is located at the field, not at the page).
#[must_use]
pub fn page_of_issue(location: &IssueLoc) -> Option<PageId> {
    match location {
        IssueLoc::Page { id }
        | IssueLoc::Field {
            path:
                PropertyPath {
                    target: EntityPath::Page { id },
                    ..
                },
        } => Some(*id),
        _ => None,
    }
}

/// The source an issue is about, as [`page_of_issue`] for pages.
#[must_use]
pub fn source_of_issue(location: &IssueLoc) -> Option<SourceId> {
    match location {
        IssueLoc::Source { id }
        | IssueLoc::Field {
            path:
                PropertyPath {
                    target: EntityPath::Source { id },
                    ..
                },
        } => Some(*id),
        _ => None,
    }
}

/// A panel wants `slices` for `doc` in this frame. Asking twice is harmless.
pub fn want(ctx: &Context, doc: DocId, slices: impl IntoIterator<Item = Slice>) {
    let id = wanted_id(doc);
    ctx.data_mut(|data| {
        let list = data.get_temp_mut_or_default::<Vec<Slice>>(id);
        for slice in slices {
            if !list.contains(&slice) {
                list.push(slice);
            }
        }
    });
}

/// The slices the panels wanted since the last call; the shell asks the session for them.
pub fn take_wanted(ctx: &Context, doc: DocId) -> Vec<Slice> {
    let id = wanted_id(doc);
    ctx.data_mut(|data| data.remove_temp::<Vec<Slice>>(id))
        .unwrap_or_default()
}

/// The slices of `slices` to ask for in this frame: every one the store has (asking for it again
/// costs nothing), and at most `limit` of those that need a request (not there yet, or out of date
/// and not under way), in the given order. What is left over comes in a later frame, when the
/// ones before it are under way or have arrived, so that no slice stays without a request however
/// many are wanted, and a window that shows many sheets does not ask for all of them at once.
#[must_use]
pub fn within_budget(
    store: &SliceStore,
    slices: impl IntoIterator<Item = Slice>,
    limit: usize,
) -> Vec<Slice> {
    let mut budget = limit;
    let mut asked = Vec::new();
    for slice in slices {
        let needs_a_request = store
            .get(&slice)
            .is_none_or(|e| e.state == SliceState::Stale && !e.in_flight());
        if needs_a_request {
            if budget == 0 {
                continue;
            }
            budget -= 1;
        }
        asked.push(slice);
    }
    asked
}

/// Starts a drag of `payload` that the canvas takes over when it is dropped on a slot.
pub fn start_drag(ctx: &Context, payload: DragPayload) {
    DragAndDrop::set_payload(ctx, payload);
}

/// Whether the drag in progress carries pages of the job (a drag of the canvas or of a file
/// does not).
#[must_use]
pub fn dragging_pages(ctx: &Context) -> bool {
    DragAndDrop::has_payload_of_type::<DragPayload>(ctx)
        && DragAndDrop::payload::<DragPayload>(ctx)
            .is_some_and(|payload| matches!(&*payload, DragPayload::Pages(_)))
}

/// The tile service of the panels, made when the first thumbnail is asked for.
#[derive(Default)]
pub struct Thumbs {
    service: RefCell<Option<TileService>>,
}

impl std::fmt::Debug for Thumbs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Thumbs")
            .field("started", &self.service.borrow().is_some())
            .finish()
    }
}

impl Thumbs {
    /// The drawings of `pages`, in their order: the images that exist and the state for the
    /// placeholder. Without workers every drawing is empty and the tile shows its placeholder.
    pub fn drawings(
        &self,
        ctx: &Context,
        render: &Render,
        settings: &Settings,
        pages: Vec<Visible>,
    ) -> Vec<Drawing> {
        let mut slot = self.service.borrow_mut();
        let Some(backend) = render.backend.as_ref() else {
            return pages
                .iter()
                .map(|_| Drawing {
                    pieces: Vec::new(),
                    status: Status::Unavailable(String::new()),
                })
                .collect();
        };
        let service = slot.get_or_insert_with(|| {
            TileService::new(
                ctx,
                backend,
                &render.cache_dir.join(THUMB_DIR),
                limits_of(settings),
                THUMB_WORKERS,
            )
        });
        let limits = limits_of(settings);
        if service.limits() != limits {
            service.set_limits(limits);
        }
        service.frame(&Frame {
            visible: pages,
            ..Frame::default()
        })
    }

    /// Lets `act` change the service of the panels, if it has started.
    pub(crate) fn with_service(&self, act: &mut dyn FnMut(&mut TileService)) {
        if let Some(service) = self.service.borrow_mut().as_mut() {
            act(service);
        }
    }

    /// Why nothing can be rendered, when that is so.
    #[must_use]
    pub fn unavailable(&self) -> Option<String> {
        self.service
            .borrow()
            .as_ref()
            .and_then(|service| service.unavailable().map(str::to_owned))
    }
}

/// The caches of the thumbnails are small; `0` in the settings switches the disk off for them
/// as for the canvas.
fn limits_of(settings: &Settings) -> Limits {
    let disk = u64::from(settings.disk_cache_mb);
    Limits {
        ram_mb: THUMB_RAM_MB.min(settings.render_cache_mb as usize),
        disk_mb: if disk == 0 {
            0
        } else {
            THUMB_DISK_MB.min(disk)
        },
    }
}

/// "210 × 297 mm" in the unit of the settings.
#[must_use]
pub fn size_text(env: &Env<'_>, w: f64, h: f64) -> String {
    let unit = display_unit(&env.state.settings);
    let style = decimal_style(env.texts);
    format!(
        "{} × {} {}",
        length_text(w, unit, style),
        length_text(h, unit, style),
        unit_name(unit)
    )
}

/// A page the thumbnails ask for, with the longest edge the whole of its image needs on the
/// screen in physical pixels, and the part of it that is shown.
#[must_use]
pub fn thumb(page: Arc<PageInfo>, edge: f64, region: Region) -> Visible {
    Visible {
        page,
        needed_edge: edge,
        region,
        distance: 0.0,
    }
}

/// Whether the job of the active document can be changed.
#[must_use]
pub fn writable(env: &Env<'_>) -> bool {
    !env.facts.read_only
}

/// A button for a command: greyed with the reason as a hover text when the command cannot run
/// now (spec `ui/README` 1.3: what needs a dialog or is not built yet stays greyed). Returns
/// whether it was clicked; the click is queued as the command.
pub fn command_button(
    ui: &mut Ui,
    env: &Env<'_>,
    command: &str,
    label_key: &str,
    out: &mut Vec<Out>,
) -> bool {
    let label = env.texts.get(label_key);
    let status = command_status(env, command);
    let mut response = ui.add_enabled(status.is_ok(), egui::Button::new(label));
    if let Err(why) = status {
        response = response.on_disabled_hover_text(env.texts.get(why));
    }
    let clicked = response.clicked();
    if clicked {
        out.push(Out::Run(Invocation::new(command)));
    }
    clicked
}

/// An entry of a context menu for a command, greyed like [`command_button`].
pub fn command_menu_item(
    ui: &mut Ui,
    env: &Env<'_>,
    command: &str,
    label_key: &str,
    out: &mut Vec<Out>,
) -> bool {
    command_button(ui, env, command, label_key, out)
}

/// Whether `command` can run now, or the Fluent key of the reason it cannot.
fn command_status(env: &Env<'_>, command: &str) -> Result<(), &'static str> {
    match registry::get(command) {
        Some(spec) => dispatch::status(spec, env.facts),
        None => Err("cmd-why-not-yet"),
    }
}

/// The unit lengths are shown in.
#[must_use]
pub fn display_unit(settings: &Settings) -> Unit {
    match settings.units {
        Units::Mm => Unit::Mm,
        Units::Cm => Unit::Cm,
        Units::In => Unit::In,
        Units::Pt => Unit::Pt,
    }
}

/// How numbers are written in the language.
#[must_use]
pub fn decimal_style(texts: &Texts) -> DecimalStyle {
    match texts.lang() {
        Lang::De => DecimalStyle::Comma,
        Lang::En => DecimalStyle::Point,
    }
}

/// The name of a display unit.
#[must_use]
pub fn unit_name(unit: Unit) -> &'static str {
    unit_label(match unit {
        Unit::Cm => Units::Cm,
        Unit::In => Units::In,
        Unit::Pt => Units::Pt,
        _ => Units::Mm,
    })
}

/// A length of `pt` points in `unit`, without the unit: two places for millimetres and points,
/// three for centimetres and inches, trailing zeros left out.
#[must_use]
pub fn length_text(pt: f64, unit: Unit, style: DecimalStyle) -> String {
    let places = match unit {
        Unit::Cm | Unit::In => 3,
        _ => 2,
    };
    crate::inspector::units::display_number(Length::from_pt_in(pt, unit).value(), places, style)
}

/// A size of a file, in bytes up to gigabytes.
#[must_use]
pub fn bytes_text(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[0])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// The first part of the layout that is shown: where the pages of new sources go.
#[must_use]
pub fn first_part(env: &Env<'_>, doc: DocId) -> Option<PartId> {
    let layout = env.state.view(doc)?.active_layout?;
    match env
        .state
        .store_of(doc)?
        .get(&Slice::Layout { id: layout })?
        .data
        .as_ref()?
    {
        SliceData::Layout { layout } => layout.parts.first().copied(),
        _ => None,
    }
}

/// The files of a kind the job takes (PDF and images) that were dropped on `area` in this frame,
/// with the place of the pointer. `None` when nothing was dropped there.
#[must_use]
pub fn dropped_sources(ui: &Ui, area: Rect) -> Option<(Vec<String>, Pos2)> {
    dropped_of(ui, area, crate::canvas::drops::FileKind::Source)
}

/// The jobs and packs (`.spork`, `.sporkpack`) that were dropped on `area` in this frame.
#[must_use]
pub fn dropped_documents(ui: &Ui, area: Rect) -> Option<Vec<String>> {
    dropped_of(ui, area, crate::canvas::drops::FileKind::Document).map(|(files, _)| files)
}

fn dropped_of(
    ui: &Ui,
    area: Rect,
    kind: crate::canvas::drops::FileKind,
) -> Option<(Vec<String>, Pos2)> {
    let (at, files) = ui.input(|i| {
        (
            i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()),
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
        )
    });
    let at = at.filter(|p| area.contains(*p))?;
    let files: Vec<String> = files
        .into_iter()
        .filter(|path| crate::canvas::drops::FileKind::of(path) == kind)
        .collect();
    (!files.is_empty()).then_some((files, at))
}

/// The Pages panel has the keyboard focus in this frame: `edit.select_all` and the like then
/// work on pages (spec `commands.md` 4).
pub fn mark_pages_focus(ctx: &Context) {
    let now = ctx.cumulative_pass_nr();
    ctx.data_mut(|data| data.insert_temp(Id::unique("pages-panel-focus"), now));
}

/// Whether the Pages panel had the keyboard focus in this or the last frame.
#[must_use]
pub fn pages_focused(ctx: &Context) -> bool {
    let now = ctx.cumulative_pass_nr();
    ctx.data(|data| data.get_temp::<u64>(Id::unique("pages-panel-focus")))
        .is_some_and(|seen| now.saturating_sub(seen) <= 1)
}

/// The panel "Marken" has the keyboard focus in this frame: `edit.select_all` and the like then
/// work on its marks (spec `commands.md` 4).
pub fn mark_marks_focus(ctx: &Context) {
    let now = ctx.cumulative_pass_nr();
    ctx.data_mut(|data| data.insert_temp(Id::unique("marks-panel-focus"), now));
}

/// Whether the panel "Marken" had the keyboard focus in this or the last frame.
#[must_use]
pub fn marks_focused(ctx: &Context) -> bool {
    let now = ctx.cumulative_pass_nr();
    ctx.data(|data| data.get_temp::<u64>(Id::unique("marks-panel-focus")))
        .is_some_and(|seen| now.saturating_sub(seen) <= 1)
}

/// The job of a document with the revision it was read at.
#[must_use]
pub fn job_of(store: &SliceStore) -> Option<(&spork_model::Job, u64)> {
    let entry = store.get(&Slice::Job)?;
    match entry.data.as_ref()? {
        SliceData::Job { job } => Some((job, entry.valid_at)),
        _ => None,
    }
}

/// The findings of a document; none before they are read.
#[must_use]
pub fn issues_of(store: &SliceStore) -> &[spork_model::Issue] {
    match store.get(&Slice::Issues).and_then(|e| e.data.as_ref()) {
        Some(SliceData::Issues { issues, .. }) => issues,
        _ => &[],
    }
}

/// The sheets of every layout in output order (the slice `imposed` without a layout).
#[must_use]
pub fn sheets_of(store: &SliceStore) -> Option<&[spork_session::SheetSummary]> {
    match store.get(&Slice::Imposed { layout: None })?.data.as_ref()? {
        SliceData::Imposed { sheets } => Some(sheets),
        _ => None,
    }
}

/// The errors of the engine about the plan of `layout`: at the layout, one of its sheets or one
/// of its fields.
#[must_use]
pub fn layout_errors(
    issues: &[spork_model::Issue],
    layout: spork_model::LayoutId,
) -> Vec<&spork_model::Issue> {
    issues
        .iter()
        .filter(|i| i.severity == spork_model::Severity::Error)
        .filter(|i| match &i.location {
            IssueLoc::Layout { id } | IssueLoc::Sheet { layout: id, .. } => *id == layout,
            IssueLoc::Field { path } => path.target == EntityPath::Layout { id: layout },
            _ => false,
        })
        .collect()
}

/// A secondary line in the middle of the panel.
pub fn note(ui: &mut Ui, env: &Env<'_>, key: &str) {
    ui.add_space(crate::design::tokens::space::S3);
    ui.vertical_centered(|ui| {
        ui.colored_label(env.t.text_secondary, env.texts.get(key));
    });
}

/// A field for a length that is written when it loses the focus (Enter, Tab or a click
/// elsewhere); Escape drops the text. The text being typed lives under `id` across frames.
/// Returns the new value once it is committed and differs from `value`; text that cannot be read
/// goes back to `value`.
pub fn length_edit(
    ui: &mut Ui,
    id: Id,
    name: &str,
    value: Length,
    unit: Unit,
    style: DecimalStyle,
) -> Option<Length> {
    use crate::inspector::fields::number::{self, NumberKind};
    let kind = NumberKind::Length(unit);
    let shown = number::text_of(kind, number::Value::Length(value), style);
    let mut text: String = ui
        .data(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| shown.clone());
    let response = ui
        .add(
            egui::TextEdit::singleline(&mut text)
                .id(id.with("edit"))
                .desired_width(80.0),
        )
        .on_hover_text(name);
    response.widget_info(|| egui::WidgetInfo::text_edit(true, shown.clone(), text.clone(), name));
    if response.changed() {
        ui.data_mut(|d| d.insert_temp(id, text.clone()));
    }
    if !response.lost_focus() {
        return None;
    }
    ui.data_mut(|d| d.remove::<String>(id));
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) || text == shown {
        return None;
    }
    match number::parse(kind, &text, style) {
        Ok(number::Value::Length(next)) if (next.to_pt() - value.to_pt()).abs() > 1e-9 => {
            Some(next)
        }
        _ => None,
    }
}

/// How long a request of a command waits for the panel to be drawn with what it needs; a
/// request that comes late would do something the user does not expect any more.
const REQUEST_WAIT: f64 = 2.0;

/// Asks a panel to run `op` the next time it is drawn (the `panel.*` commands).
pub fn post_request<T: Clone + Send + Sync + 'static>(ctx: &Context, id: Id, op: T) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(id, (now, op)));
    ctx.request_repaint();
}

/// Whether a request waits under `id`, for a section that has to be open to take it.
#[must_use]
pub fn has_request<T: Clone + Send + Sync + 'static>(ctx: &Context, id: Id) -> bool {
    ctx.data(|d| d.get_temp::<(f64, T)>(id)).is_some()
}

/// The request posted under `id`, once; an old one is dropped.
#[must_use]
pub fn take_request<T: Clone + Send + Sync + 'static>(ctx: &Context, id: Id) -> Option<T> {
    let now = ctx.input(|i| i.time);
    let (asked, op) = ctx.data_mut(|d| {
        let found = d.get_temp::<(f64, T)>(id)?;
        d.remove::<(f64, T)>(id);
        Some(found)
    })?;
    (now - asked < REQUEST_WAIT).then_some(op)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issues_about_a_field_of_a_page_or_a_source_are_about_that_page_or_source() {
        let page = PageId(uuid::Uuid::from_u128(1));
        let source = SourceId(uuid::Uuid::from_u128(2));
        let field = |target| IssueLoc::Field {
            path: PropertyPath {
                target,
                pointer: "/x".into(),
            },
        };
        assert_eq!(page_of_issue(&IssueLoc::Page { id: page }), Some(page));
        assert_eq!(
            page_of_issue(&field(EntityPath::Page { id: page })),
            Some(page)
        );
        assert_eq!(
            page_of_issue(&field(EntityPath::Source { id: source })),
            None
        );
        assert_eq!(page_of_issue(&IssueLoc::Source { id: source }), None);
        assert_eq!(
            source_of_issue(&IssueLoc::Source { id: source }),
            Some(source)
        );
        assert_eq!(
            source_of_issue(&field(EntityPath::Source { id: source })),
            Some(source)
        );
        assert_eq!(source_of_issue(&field(EntityPath::Page { id: page })), None);
        assert_eq!(source_of_issue(&IssueLoc::Job), None);
    }

    fn sheet(index: u32) -> Slice {
        Slice::Sheet {
            layout: spork_model::LayoutId::from(uuid::Uuid::from_u128(1)),
            index,
        }
    }

    #[test]
    fn wanted_slices_beyond_the_limit_are_asked_for_when_the_first_ones_are_under_way() {
        let wanted: Vec<Slice> = (0..40).map(sheet).collect();
        let mut store = SliceStore::new();
        // The first frame asks for the first four of them only.
        let first = within_budget(&store, wanted.clone(), 4);
        assert_eq!(first, wanted[..4].to_vec());
        for slice in &first {
            store.want(slice, std::time::Instant::now());
        }
        // The next frame skips the four under way and takes the next four, and so on: no slice
        // stays without a request, however many are wanted.
        let mut seen = first;
        for _ in 0..9 {
            for slice in within_budget(&store, wanted.clone(), 4) {
                if !seen.contains(&slice) {
                    store.want(&slice, std::time::Instant::now());
                    seen.push(slice);
                }
            }
        }
        assert_eq!(seen.len(), 40);
    }

    #[test]
    fn a_loaded_slice_beyond_the_limit_is_still_wanted_and_does_not_use_up_the_budget() {
        let wanted: Vec<Slice> = (0..6).map(sheet).collect();
        let mut store = SliceStore::new();
        // The first three are loaded; the limit is one request.
        for slice in &wanted[..3] {
            store.want(slice, std::time::Instant::now());
            store.apply(
                slice,
                Ok((
                    1,
                    SliceData::Issues {
                        issues: Vec::new(),
                        hidden: 0,
                    },
                )),
            );
        }
        let asked = within_budget(&store, wanted.clone(), 1);
        assert_eq!(asked, wanted[..4].to_vec());
    }
}
