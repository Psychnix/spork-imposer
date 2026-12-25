// SPDX-License-Identifier: GPL-3.0-or-later

//! Pages, files and library assets dropped on the canvas (spec `ui/canvas` 11).
//!
//! What a panel drags arrives as a [`DragPayload`] in the drag-and-drop state of the toolkit; the
//! files of the system arrive as events of the window. Over the surface the canvas shows where a
//! drop would go (the target slots of pages, with numbers when there are several) and what the
//! pointer says; on release it asks for what the drop means. Pages go through the core
//! (`Gesture::drop_pages`), a mark from the library is placed like a click of the tool Mark, the
//! other assets and the files are handed to the shell, which has the session.

use std::path::Path;

use egui::{Align2, CursorIcon, DragAndDrop, FontId, Stroke, StrokeKind};
use serde_json::{Map, json};
use spork_canvas::gesture::{Context, Effect, Gesture, Hint, Preview};
use spork_canvas::payload::DragPayload;
use spork_canvas::place;
use spork_canvas::viewport::ScreenPoint;
use spork_model::marks::MarkDefRef;
use spork_model::{AssetKind, AssetRef, MarkId};
use spork_session::{TaskSpec, Tool};

use super::gestures::{Frame, owns_pointer};
use super::header::{Asks, AssetDrop};
use super::paint::Ctx;
use super::window::Tools;
use crate::commands::invocation::Invocation;
use crate::design::size;

/// What a file dropped on the surface is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// A PDF or an image: it becomes a source of the job.
    Source,
    /// A job or a pack: it is opened.
    Document,
    /// Anything else: nothing is done with it.
    Other,
}

impl FileKind {
    /// The kind of the file at `path`, by its extension.
    #[must_use]
    pub fn of(path: &str) -> Self {
        let extension = Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        match extension.as_deref() {
            Some("pdf" | "jpg" | "jpeg" | "png" | "tif" | "tiff") => Self::Source,
            Some("spork" | "sporkpack") => Self::Document,
            _ => Self::Other,
        }
    }
}

/// Whether a drop of this asset means something on the sheet; the pointer says "not allowed"
/// for the others.
#[must_use]
pub fn accepts(asset: &AssetRef) -> bool {
    !matches!(asset.kind, AssetKind::FoldScheme)
}

/// What the canvas knows of a drop that is on its way.
#[derive(Debug, Default)]
pub struct State {
    /// The preview of the target slots is up, so it has to be taken down.
    marked: bool,
    /// The pointer the drop over the surface asks for.
    cursor: Option<CursorIcon>,
    /// Files of the system are held over the surface.
    files_over: bool,
}

impl State {
    /// The pointer a drop in progress asks for, if it asks for one.
    #[must_use]
    pub fn cursor(&self) -> Option<CursorIcon> {
        self.cursor
    }

    /// Whether files of the system are held over the surface.
    #[must_use]
    pub fn files_over(&self) -> bool {
        self.files_over
    }

    /// Reads the drops of the frame. `busy` is true while a gesture runs: nothing is dropped
    /// into it. The effects go with those of the gestures; files and assets go to `asks`.
    pub(super) fn frame(
        &mut self,
        f: &Frame<'_>,
        ctx: &Context<'_>,
        tools: &Tools,
        busy: bool,
        asks: &mut Asks,
    ) -> Vec<Effect> {
        self.cursor = None;
        self.files_over = false;
        let (pointer, released, hovered, dropped) = f.ui.input(|i| {
            (
                i.pointer.latest_pos(),
                i.pointer.any_released(),
                i.raw.hovered_files.len(),
                i.raw
                    .dropped_files
                    .iter()
                    .map(|file| file.path().to_string_lossy().into_owned())
                    .collect::<Vec<_>>(),
            )
        });
        // Only what ends over the surface itself is a drop on the sheet: not over the rulers,
        // and not over what lies on top of it (the navigator, a menu, the field of a dimension).
        let mine = owns_pointer(f.ui);
        let at = pointer
            .filter(|p| f.free && !busy && f.area.contains(*p) && mine(*p))
            .map(|p| {
                ScreenPoint::new(f64::from(p.x - f.area.min.x), f64::from(p.y - f.area.min.y))
            });
        self.files_over = hovered > 0 && at.is_some();
        let mut out = Vec::new();
        if at.is_some() {
            out.extend(files(ctx, &dropped, asks));
        }
        let carried = DragAndDrop::payload::<DragPayload>(f.ui.ctx());
        let (Some(payload), Some(at)) = (carried, at) else {
            out.extend(self.unmark());
            return out;
        };
        out.extend(match payload.as_ref() {
            DragPayload::Pages(pages) => self.pages(f, ctx, pages, at, released),
            DragPayload::Asset(asset) => self.asset(f, ctx, tools, asset, at, released, asks),
        });
        out
    }

    /// Takes the preview of the targets down when it is up.
    fn unmark(&mut self) -> Vec<Effect> {
        if std::mem::take(&mut self.marked) {
            vec![Effect::Preview(Preview::Clear)]
        } else {
            Vec::new()
        }
    }

    /// Pages held over the sheet or dropped on it: the target is the slot under the pointer, or
    /// all selected ones when that is one of them.
    fn pages(
        &mut self,
        f: &Frame<'_>,
        ctx: &Context<'_>,
        pages: &[spork_model::PageId],
        at: ScreenPoint,
        released: bool,
    ) -> Vec<Effect> {
        let effects = Gesture::drop_pages(ctx, at, pages.to_vec());
        if released {
            DragAndDrop::clear_payload(f.ui.ctx());
            let mut out = self.unmark();
            out.extend(effects);
            return out;
        }
        // The hint of the tool Assign says what dropping does; a sheet that cannot take pages
        // says so instead.
        let assign = Context {
            tool: Tool::Assign,
            ..*ctx
        };
        let mut out = vec![Effect::Hint(Gesture::hover(&assign, at))];
        match effects.as_slice() {
            [Effect::Assign { targets, .. }] => {
                let rects = |side| {
                    let scene = ctx.scenes.iter().find(|s| s.side == side)?;
                    Some(
                        targets
                            .iter()
                            .filter(|key| key.side == side)
                            .filter_map(|key| scene.slot(*key).map(|slot| slot.trim))
                            .collect::<Vec<_>>(),
                    )
                };
                let side = targets.first().map(|key| key.side);
                match side.and_then(|side| rects(side).map(|slots| (side, slots))) {
                    Some((side, slots)) => {
                        out.push(Effect::Preview(Preview::DropTargets { side, slots }));
                        self.marked = true;
                    }
                    None => out.extend(self.unmark()),
                }
            }
            [Effect::Hint(hint)] => {
                out.push(Effect::Hint(*hint));
                self.cursor = Some(CursorIcon::NotAllowed);
                out.extend(self.unmark());
            }
            _ => out.extend(self.unmark()),
        }
        out
    }

    /// An asset of the library held over the sheet or dropped on it.
    #[allow(clippy::too_many_arguments)]
    fn asset(
        &mut self,
        f: &Frame<'_>,
        ctx: &Context<'_>,
        tools: &Tools,
        asset: &AssetRef,
        at: ScreenPoint,
        released: bool,
        asks: &mut Asks,
    ) -> Vec<Effect> {
        let mut out = self.unmark();
        if !accepts(asset) {
            self.cursor = Some(CursorIcon::NotAllowed);
            if released {
                DragAndDrop::clear_payload(f.ui.ctx());
            }
            return out;
        }
        if !released {
            return out;
        }
        DragAndDrop::clear_payload(f.ui.ctx());
        // Nothing of the library is put into a job that is read-only.
        if ctx.read_only && asset.kind != AssetKind::MarkDef {
            out.push(Effect::Hint(Hint::ReadOnly));
            return out;
        }
        match asset.kind {
            // A mark definition goes where it is dropped, as a click of the tool Mark would.
            AssetKind::MarkDef => out.extend(place::click_mark(
                ctx,
                at,
                tools.reference,
                MarkDefRef::Library {
                    id: asset.id.clone(),
                },
                MarkId::from(uuid::Uuid::now_v7()),
                Map::new(),
            )),
            // The others change the layout or the job: the shell does it, as it has the
            // session and the job.
            _ => asks.assets.push(AssetDrop {
                doc: ctx.doc,
                layout: ctx.layout.id,
                asset: asset.clone(),
            }),
        }
        out
    }
}

/// Files of the system dropped on the surface: the documents are opened, the PDFs and images
/// are added to the job with the first part of the layout (`add_sources`). The task puts the
/// pages in a part only when it is told which, and only the pages of a part reach the
/// imposition of a layout; a layout without parts leaves them in the pool of the job.
fn files(ctx: &Context<'_>, paths: &[String], asks: &mut Asks) -> Vec<Effect> {
    let sources: Vec<String> = paths
        .iter()
        .filter(|path| FileKind::of(path) == FileKind::Source)
        .cloned()
        .collect();
    let mut out = Vec::new();
    if !sources.is_empty() && ctx.read_only {
        out.push(Effect::Hint(Hint::ReadOnly));
    } else if !sources.is_empty() {
        asks.tasks.push(TaskSpec::AddSources {
            doc: ctx.doc,
            files: sources,
            part: ctx.layout.parts.first().copied(),
            at: None,
            after: None,
            passwords: Default::default(),
            remember: Default::default(),
        });
    }
    for path in paths
        .iter()
        .filter(|path| FileKind::of(path) == FileKind::Document)
    {
        asks.calls
            .push(Invocation::with("file.open", json!({ "path": path })));
    }
    out
}

/// The frame and the words over the surface while files are held over it.
pub fn paint_files(ctx: &Ctx<'_>, area: egui::Rect) {
    let tokens = ctx.tokens;
    let frame = area.shrink(3.0);
    ctx.painter
        .rect_filled(frame, 0.0, tokens.accent.gamma_multiply(0.10));
    ctx.painter.rect_stroke(
        frame,
        0.0,
        Stroke::new(2.0, tokens.accent),
        StrokeKind::Inside,
    );
    ctx.painter.text(
        frame.center(),
        Align2::CENTER_CENTER,
        ctx.texts.get("canvas-drop-files"),
        FontId::proportional(size::LG),
        tokens.text_primary,
    );
}

#[cfg(test)]
mod tests {
    use spork_model::AssetId;

    use super::*;

    #[test]
    fn files_are_told_apart_by_their_ending_whatever_its_case() {
        for (path, kind) in [
            ("/a/b.pdf", FileKind::Source),
            ("C:\\x\\Scan.PDF", FileKind::Source),
            ("photo.JPEG", FileKind::Source),
            ("a.png", FileKind::Source),
            ("a.tif", FileKind::Source),
            ("a.TIFF", FileKind::Source),
            ("job.spork", FileKind::Document),
            ("pack.SporkPack", FileKind::Document),
            ("notes.txt", FileKind::Other),
            ("no-ending", FileKind::Other),
            (".pdf", FileKind::Other),
        ] {
            assert_eq!(FileKind::of(path), kind, "{path}");
        }
    }

    #[test]
    fn only_the_fold_scheme_has_no_meaning_on_the_sheet() {
        let asset = |kind| AssetRef::new(kind, AssetId::new("x").expect("id"));
        for kind in [
            AssetKind::Press,
            AssetKind::Paper,
            AssetKind::SheetFormat,
            AssetKind::MarkDef,
            AssetKind::MarkSet,
            AssetKind::OutputProfile,
        ] {
            assert!(accepts(&asset(kind)), "{kind:?}");
        }
        assert!(!accepts(&asset(AssetKind::FoldScheme)));
    }
}
