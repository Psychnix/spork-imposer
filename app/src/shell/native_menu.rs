// SPDX-License-Identifier: GPL-3.0-or-later

//! The menu bar of the system (`docs/specs/ui/shell.md` 2.3). On macOS the menus are the
//! system's, built with `muda` from the same data as the egui menu bar of the other systems
//! ([`crate::commands::menu_model`]); everywhere else there is no such bar and [`NativeMenu`]
//! does not exist.
//!
//! The bar belongs to the thread of the window, so it lives next to the shell, not in it: the
//! shell hands its menus over as data after each frame ([`super::chrome::Shell::take_native_menus`])
//! and takes the commands the user chose back ([`super::chrome::Shell::run_native`]).

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::NativeMenu;

/// Windows and Linux keep the menu bar in the window: there is no value of this type.
#[cfg(not(target_os = "macos"))]
#[derive(Debug)]
pub enum NativeMenu {}

#[cfg(not(target_os = "macos"))]
use crate::commands::{invocation::Invocation, menu_model::Native};

#[cfg(not(target_os = "macos"))]
impl NativeMenu {
    /// There is no menu bar of the system here.
    #[must_use]
    pub fn install(_ctx: &egui::Context) -> Option<Self> {
        None
    }

    /// Makes the bar show `menus`; `false` when it cannot.
    #[must_use]
    pub fn show(&mut self, _menus: &Native) -> bool {
        match *self {}
    }

    /// The commands the user chose since the last call.
    #[must_use]
    pub fn take_calls(&mut self) -> Vec<Invocation> {
        match *self {}
    }
}
