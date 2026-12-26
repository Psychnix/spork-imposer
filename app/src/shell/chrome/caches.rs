// SPDX-License-Identifier: GPL-3.0-or-later

//! The caches in the shell (`docs/specs/ui/files.md` 10): measuring them for the settings page,
//! pruning at the start, switching the disk cache off and `help.clear_cache`.

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::SystemTime;

use egui::Context;
use spork_session::{Request, Response};

use super::Shell;
use crate::render::disk;
use crate::render::service::{Limits, TileService};
use crate::shell::caches::{self, Sizes};
use crate::shell::recent;
use crate::shell::toasts::Kind;

/// What the shell keeps about the caches.
#[derive(Debug)]
pub(super) struct State {
    /// The sizes, once measured.
    pub sizes: Option<Sizes>,
    /// The measurement on its way.
    measuring: Option<Receiver<Sizes>>,
    /// Old entries were removed at the start.
    pruned: bool,
    /// The disk cache was switched off and its folders were deleted.
    off: bool,
    /// The session's answers to `clear_caches`, with the bytes the app freed.
    freed: (Sender<u64>, Receiver<u64>),
}

impl Default for State {
    fn default() -> Self {
        Self {
            sizes: None,
            measuring: None,
            pruned: false,
            off: false,
            freed: mpsc::channel(),
        }
    }
}

impl Shell {
    /// Measures the caches on a thread of their own.
    pub(super) fn measure_caches(&mut self, ctx: &Context) {
        if self.caches.measuring.is_some() {
            return;
        }
        let Some(cache) = self.cache.clone() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(caches::measure(&cache));
            ctx.request_repaint();
        });
        self.caches.measuring = Some(rx);
    }

    /// Once per frame: takes what the threads and the session answered, prunes at the start and
    /// follows the setting of the disk cache.
    pub(super) fn follow_caches(&mut self, ctx: &Context) {
        if let Some(sizes) = self
            .caches
            .measuring
            .as_ref()
            .and_then(|r| r.try_recv().ok())
        {
            self.caches.sizes = Some(sizes);
            self.caches.measuring = None;
        }
        while let Ok(bytes) = self.caches.freed.1.try_recv() {
            let mb = caches::megabytes(&self.texts, bytes);
            let text = self.texts.fmt("ui-cache-freed", &[("mb", &mb)]);
            self.toasts.push(Kind::Success, text, None);
            self.measure_caches(ctx);
        }
        let state = self.connection.state();
        if state.settings_generation == 0 {
            return;
        }
        let days = state.settings.cache_max_age_days;
        let off = state.settings.disk_cache_mb == 0;
        let Some(cache) = self.cache.clone() else {
            return;
        };
        if !self.caches.pruned {
            self.caches.pruned = true;
            let cache = cache.clone();
            thread::spawn(move || {
                let now = SystemTime::now();
                let seconds = now
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                disk::prune(&cache, days, seconds);
                disk::prune(&cache.join(caches::PANEL_TILES), days, seconds);
                recent::prune(&cache, days, now);
            });
        }
        if off && !self.caches.off {
            self.each_tile_service(|service| {
                let ram_mb = service.limits().ram_mb;
                service.set_limits(Limits { ram_mb, disk_mb: 0 });
            });
            for folder in caches::tile_folders(&cache) {
                let _ = std::fs::remove_dir_all(folder);
            }
        }
        self.caches.off = off;
    }

    fn each_tile_service(&mut self, mut act: impl FnMut(&mut TileService)) {
        for canvas in self.canvases.values_mut() {
            if let Some(service) = canvas.tiles_mut() {
                act(service);
            }
        }
        self.thumbs.with_service(&mut act);
    }

    /// `help.clear_cache`: tiles in memory and on disk, thumbnails, then the analyses of the
    /// session. The toast tells what that freed.
    pub(super) fn clear_caches(&mut self) {
        let mut freed = 0;
        let cache = self.cache.clone();
        if let Some(cache) = &cache {
            let sizes = caches::measure(cache);
            freed = sizes.tiles + sizes.recent;
        }
        self.each_tile_service(TileService::clear_caches);
        if let Some(cache) = &cache {
            for folder in caches::tile_folders(cache) {
                let _ = std::fs::remove_dir_all(folder);
            }
            recent::clear(cache);
        }
        let tx = self.caches.freed.0.clone();
        self.connection.request(
            Request::ClearCaches { analysis: true },
            move |state, result| match result {
                Ok(Response::CachesCleared { bytes }) => {
                    let _ = tx.send(freed + bytes);
                }
                Ok(_) => {}
                Err(error) => state.report(error),
            },
        );
    }
}
