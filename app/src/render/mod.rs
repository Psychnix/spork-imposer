// SPDX-License-Identifier: GPL-3.0-or-later

//! The tile service: page images for the canvas (spec `docs/specs/ui/canvas.md` 3).
//!
//! It talks to the render workers directly; pixels never pass through the session. The parts
//! that need neither the toolkit nor a worker (levels, keys, caches, queue) are plain code with
//! their own tests.

pub mod disk;
#[cfg(test)]
pub(crate) mod fake;
pub mod key;
pub mod level;
pub mod pool;
pub mod queue;
pub mod ram;
pub mod service;
