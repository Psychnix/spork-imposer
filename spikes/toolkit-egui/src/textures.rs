// SPDX-License-Identifier: GPL-3.0-or-later

//! GPU textures of the thumbnails: one `TextureHandle` per placement, uploaded once.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use spork_render::Image;

/// One uploaded thumbnail.
#[derive(Clone)]
struct Thumb {
    handle: TextureHandle,
    size: [usize; 2],
}

impl std::fmt::Debug for Thumb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Thumb")
            .field("texture", &self.handle.id())
            .field("size", &self.size)
            .finish()
    }
}

/// The textures of all placements.
#[derive(Debug, Default)]
pub struct Textures {
    slots: Vec<Option<Thumb>>,
}

/// A texture ready to be drawn.
#[derive(Debug, Clone, Copy)]
pub struct Drawable {
    /// Texture id for the painter.
    pub id: TextureId,
    /// Size in pixels.
    pub size: [usize; 2],
}

impl Textures {
    /// Room for `count` placements, all empty.
    #[must_use]
    pub fn new(count: usize) -> Self {
        Self {
            slots: vec![None; count],
        }
    }

    /// Uploads the image for `slot` once (`ctx.load_texture`). Returns `false` if the slot was
    /// already filled, the index is out of range or the image is malformed.
    pub fn upload(&mut self, ctx: &Context, slot: usize, image: &Image) -> bool {
        let (w, h) = (image.width as usize, image.height as usize);
        if w == 0 || h == 0 || image.rgba.len() != w * h * 4 {
            return false;
        }
        let Some(entry) = self.slots.get_mut(slot) else {
            return false;
        };
        if entry.is_some() {
            return false;
        }
        let color = ColorImage::from_rgba_unmultiplied([w, h], &image.rgba);
        let handle = ctx.load_texture(format!("thumb-{slot}"), color, TextureOptions::LINEAR);
        *entry = Some(Thumb {
            handle,
            size: [w, h],
        });
        true
    }

    /// Number of uploaded textures.
    #[must_use]
    pub fn loaded(&self) -> usize {
        self.slots.iter().flatten().count()
    }

    /// Number of slots.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// The texture of `slot`, if uploaded.
    #[must_use]
    pub fn get(&self, slot: usize) -> Option<Drawable> {
        self.slots.get(slot)?.as_ref().map(|t| Drawable {
            id: t.handle.id(),
            size: t.size,
        })
    }
}

/// Textures shared by all windows.
#[derive(Debug, Clone)]
pub struct SharedTextures(Arc<Mutex<Textures>>);

impl SharedTextures {
    /// Empty store for `count` placements.
    #[must_use]
    pub fn new(count: usize) -> Self {
        Self(Arc::new(Mutex::new(Textures::new(count))))
    }

    /// Locks the store.
    pub fn lock(&self) -> MutexGuard<'_, Textures> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
