// SPDX-License-Identifier: GPL-3.0-or-later

//! The help (`docs/specs/ui/files.md` 8): which `help_id` has the focus, where the manual is and
//! how its page is opened in the browser of the system.
//!
//! While the panels are drawn they say which of their areas holds the keyboard focus
//! ([`note_panel`], [`note`]); [`end_frame`] keeps the answer for `F1`.

pub mod anchors;

use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};

use egui::{Context, Id, Rect, Ui};
use spork_i18n::Lang;

use crate::commands::keymap::Os;

/// What `F1` asks about: the panel that has the focus and, inside it, the section or field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// The id of the panel.
    pub panel: Option<String>,
    /// The `help_id` of a section or field.
    pub item: Option<String>,
}

fn current_id(ctx: &Context) -> Id {
    Id::unique(("help-current", ctx.viewport_id()))
}

fn kept_id(ctx: &Context) -> Id {
    Id::unique(("help-kept", ctx.viewport_id()))
}

/// A button of the pointer goes down or up in this frame.
fn pointer_busy(ctx: &Context) -> bool {
    ctx.input(|i| {
        i.events
            .iter()
            .any(|e| matches!(e, egui::Event::PointerButton { .. }))
    })
}

/// Whether the widget with the keyboard focus is drawn in `rect` on the layer of `ui`.
///
/// Reading the response of a widget lets it give up the focus on a press next to it, before it
/// has seen the frame; so nothing is read while there are pointer events.
fn has_focus_in(ui: &Ui, rect: Rect) -> bool {
    let ctx = ui.ctx();
    if pointer_busy(ctx) {
        return false;
    }
    ctx.memory(egui::Memory::focused)
        .and_then(|id| ctx.read_response(id))
        .is_some_and(|r| r.layer_id == ui.layer_id() && rect.contains(r.rect.center()))
}

/// A panel is about to be drawn in the rest of `ui`.
pub fn note_panel(ui: &Ui, panel: &str) {
    if has_focus_in(ui, ui.max_rect()) {
        let target = Target {
            panel: Some(panel.to_owned()),
            item: None,
        };
        let id = current_id(ui.ctx());
        ui.ctx().data_mut(|d| d.insert_temp(id, target));
    }
}

/// A section or field was drawn in `rect`. The first one of a frame that holds the focus wins.
pub fn note(ui: &Ui, rect: Rect, help_id: &str) {
    if has_focus_in(ui, rect) {
        let id = current_id(ui.ctx());
        ui.ctx().data_mut(|d| {
            let target: &mut Target = d.get_temp_mut_or_default(id);
            if target.item.is_none() {
                target.item = Some(help_id.to_owned());
            }
        });
    }
}

/// Keeps what the frame found. With `hold` (the palette is open and has the focus), and in a
/// frame with pointer events, the answer of the frame before stays.
pub fn end_frame(ctx: &Context, hold: bool) {
    // The id is made before the lock on the data is taken: the context locks itself for it.
    let current = current_id(ctx);
    let found = ctx
        .data_mut(|d| d.remove_temp::<Target>(current))
        .unwrap_or_default();
    if !hold && !pointer_busy(ctx) {
        let id = kept_id(ctx);
        ctx.data_mut(|d| d.insert_temp(id, found));
    }
}

/// What the last frame found for the window of `ctx`.
#[must_use]
pub fn target(ctx: &Context) -> Target {
    let id = kept_id(ctx);
    ctx.data(|d| d.get_temp::<Target>(id)).unwrap_or_default()
}

/// The page to open for `target` in `help` (the folder `resources/help`): the anchor of the
/// section or field, else the page of the panel, else the start page. Pages of `lang` come first,
/// English stands in; `None` when no manual is there.
#[must_use]
pub fn resolve(help: &Path, lang: Lang, target: &Target) -> Option<(PathBuf, Option<String>)> {
    let find = |name: &str| {
        [lang, Lang::En]
            .into_iter()
            .map(|l| help.join(l.tag()).join(name))
            .find(|path| path.is_file())
    };
    if let Some((page, anchor)) = target.item.as_deref().and_then(anchors::anchored)
        && let Some(path) = find(&page)
    {
        return Some((path, Some(anchor)));
    }
    if let Some(panel) = target.panel.as_deref()
        && let Some(path) = find(&anchors::panel_page(panel))
    {
        return Some((path, None));
    }
    find("index.html").map(|path| (path, None))
}

/// The `file://` address of `path`, percent-encoded, with `anchor` as its fragment.
#[must_use]
pub fn file_url(path: &Path, anchor: Option<&str>) -> String {
    let mut text = path.to_string_lossy().into_owned();
    if cfg!(windows) {
        text = text.replace('\\', "/");
    }
    let mut url = String::from("file://");
    if !text.starts_with('/') {
        url.push('/');
    }
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/:".contains(&byte) {
            url.push(char::from(byte));
        } else {
            // Writing into a string does not fail.
            let _ = write!(url, "%{byte:02X}");
        }
    }
    if let Some(anchor) = anchor {
        url.push('#');
        url.push_str(anchor);
    }
    url
}

/// Opens an address in the browser of the system.
pub trait Opener: Send {
    /// Starts the browser and does not wait for it.
    fn open(&mut self, url: &str) -> io::Result<()>;
}

/// The program of the system that opens an address.
#[must_use]
pub fn command(os: Os, url: &str) -> (&'static str, Vec<String>) {
    let program = match os {
        Os::Mac => "open",
        Os::Windows => "explorer",
        Os::Linux => "xdg-open",
    };
    (program, vec![url.to_owned()])
}

/// The browser of the system.
#[derive(Debug)]
pub struct SystemOpener(pub Os);

impl Opener for SystemOpener {
    fn open(&mut self, url: &str) -> io::Result<()> {
        let (program, args) = command(self.0, url);
        Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(drop)
    }
}

/// Keeps the addresses instead of opening them, for tests.
#[derive(Clone, Debug, Default)]
pub struct RecordingOpener(Arc<Mutex<Vec<String>>>);

impl RecordingOpener {
    /// The addresses asked for.
    #[must_use]
    pub fn opened(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Opener for RecordingOpener {
    fn open(&mut self, url: &str) -> io::Result<()> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(url.to_owned());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use spork_i18n::Lang;

    use super::*;
    use crate::panels::ALL;
    use crate::panels::inspector::fields;
    use crate::texts::Texts;

    fn help_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../resources/help")
    }

    #[test]
    fn the_anchors_know_every_panel() {
        let registry: Vec<&str> = ALL.iter().map(|(_, id)| *id).collect();
        assert_eq!(registry, anchors::PANELS);
    }

    #[test]
    fn help_pages_match_anchors() {
        for lang in Lang::ALL {
            let texts = Texts::new(lang);
            let title =
                |panel: &str| texts.get(&format!("panel-{}-title", panel.replace('_', "-")));
            let pages = anchors::pages(lang.tag(), &texts.get("ui-help-placeholder"), &title);
            let dir = help_dir().join(lang.tag());
            let mut on_disk: Vec<String> = fs::read_dir(&dir)
                .unwrap_or_else(|e| panic!("{}: {e}; run cargo xtask gen-help", dir.display()))
                .map(|e| {
                    e.expect("an entry")
                        .file_name()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
            on_disk.sort();
            let mut names: Vec<String> = pages.iter().map(|(name, _)| name.clone()).collect();
            names.sort();
            assert_eq!(on_disk, names, "{lang}: run cargo xtask gen-help");
            for (name, content) in pages {
                let committed = fs::read_to_string(dir.join(&name)).expect("a page");
                assert_eq!(
                    committed.replace("\r\n", "\n"),
                    content,
                    "{lang}/{name}: run cargo xtask gen-help"
                );
            }
        }
    }

    #[test]
    fn every_help_id_resolves() {
        for lang in Lang::ALL {
            for (panel, id) in ALL {
                let target = Target {
                    panel: Some(id.to_owned()),
                    item: None,
                };
                let (path, anchor) = resolve(&help_dir(), lang, &target).expect("a page");
                assert!(
                    path.ends_with(anchors::panel_page(id)),
                    "{panel:?}: {}",
                    path.display()
                );
                assert_eq!(anchor, None);
            }
            // The listed sections and fields lead to an anchor that is on their page.
            for (id, panel) in anchors::ANCHORS {
                let target = Target {
                    panel: Some(panel.to_owned()),
                    item: Some(id.to_owned()),
                };
                let (path, anchor) = resolve(&help_dir(), lang, &target).expect("a page");
                let anchor = anchor.expect("an anchor");
                let page = fs::read_to_string(&path).expect("a page");
                assert!(page.contains(&format!("id=\"{anchor}\"")), "{id}");
            }
        }
    }

    /// Every field and section with an anchor exists in the inspector.
    #[test]
    fn the_anchored_fields_are_fields_of_the_inspector() {
        use fields::Entity;
        for (id, _) in anchors::ANCHORS {
            let mut parts = id.splitn(3, '.');
            let (kind, entity, name) = (
                parts.next().expect("a kind"),
                parts.next().expect("an entity"),
                parts.next().expect("a name"),
            );
            let entity = [Entity::Job, Entity::Product, Entity::Part]
                .into_iter()
                .find(|e| e.word() == entity)
                .expect("an entity");
            let known = fields::of(entity).iter().any(|f| match kind {
                "field" => f.pointer == name,
                _ => f.section == name,
            });
            assert!(known, "{id}");
        }
    }

    #[test]
    fn a_missing_anchor_or_page_falls_back() {
        let dir = tempfile::tempdir().expect("a folder");
        let en = dir.path().join("en");
        fs::create_dir_all(&en).expect("made");
        fs::write(en.join("index.html"), "i").expect("written");
        fs::write(en.join("panel-inspector.html"), "p").expect("written");
        let field = Target {
            panel: Some("inspector".into()),
            item: Some("field.job./meta/order_number".into()),
        };
        // No anchor for the field: the page of the panel; German is not there: English.
        let (path, anchor) = resolve(dir.path(), Lang::De, &field).expect("a page");
        assert_eq!(path, en.join("panel-inspector.html"));
        assert_eq!(anchor, None);
        let other = Target {
            panel: Some("marks".into()),
            item: None,
        };
        let (path, _) = resolve(dir.path(), Lang::De, &other).expect("a page");
        assert_eq!(path, en.join("index.html"));
        assert_eq!(
            resolve(dir.path(), Lang::De, &Target::default())
                .expect("a page")
                .0,
            en.join("index.html")
        );
        assert_eq!(resolve(&dir.path().join("none"), Lang::De, &other), None);
    }

    #[test]
    fn the_address_is_percent_encoded() {
        let url = file_url(
            Path::new("/a b/ä#/panel-inspector.html"),
            Some("field-job-meta-name"),
        );
        assert_eq!(
            url,
            "file:///a%20b/%C3%A4%23/panel-inspector.html#field-job-meta-name"
        );
        assert_eq!(command(Os::Linux, &url).0, "xdg-open");
        assert_eq!(command(Os::Mac, &url).0, "open");
        assert_eq!(command(Os::Windows, &url).0, "explorer");
    }
}
