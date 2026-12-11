// SPDX-License-Identifier: GPL-3.0-or-later

//! The menu bar of macOS, built with `muda` from [`Native`].
//!
//! Only the application menu has key equivalents (Settings and Quit): every other key goes
//! through the keymap of the shell, which knows the rules of text fields, and a native item
//! would take the key before the shell sees it. The bar is built again when the menus change,
//! never every frame.

use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use muda::accelerator::Accelerator;
use muda::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};

use crate::commands::invocation::Invocation;
use crate::commands::menu_model::{CommandItem, Item, Native};

/// The name of the application, as the first menu of the bar shows it.
const APP_NAME: &str = "Spork Imposer";

/// The menu bar of the system.
pub struct NativeMenu {
    /// The bar in use; the system holds the one it was given.
    menu: Menu,
    /// What the bar shows now.
    shown: Option<Native>,
    /// What each item of the bar calls, by the id of the item.
    calls: HashMap<String, Invocation>,
    /// The ids of the items the user chose.
    chosen: Receiver<String>,
    /// The bar could not be built; the window keeps its own.
    failed: bool,
}

impl fmt::Debug for NativeMenu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeMenu")
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

impl NativeMenu {
    /// Takes over the menu bar of the application. Must run on the main thread, before the
    /// first frame; `ctx` is woken when the user chooses an item.
    #[must_use]
    pub fn install(ctx: &egui::Context) -> Option<Self> {
        let (sender, chosen) = channel();
        let ctx = ctx.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let _ = sender.send(event.id.0);
            ctx.request_repaint();
        })));
        Some(Self {
            menu: Menu::new(),
            shown: None,
            calls: HashMap::new(),
            chosen,
            failed: false,
        })
    }

    /// Makes the bar show `menus`. `false` when the bar cannot be built: the window then draws
    /// its own.
    #[must_use]
    pub fn show(&mut self, menus: &Native) -> bool {
        if self.failed {
            return false;
        }
        if self.shown.as_ref() == Some(menus) {
            return true;
        }
        match build(menus) {
            Ok((menu, calls)) => {
                menu.init_for_nsapp();
                // The old bar goes after the new one is in place.
                self.menu = menu;
                self.calls = calls;
                self.shown = Some(menus.clone());
                true
            }
            Err(error) => {
                tracing::warn!("the menu bar of the system could not be built: {error}");
                self.failed = true;
                false
            }
        }
    }

    /// The commands the user chose since the last call. The bar is built again afterwards, so a
    /// check mark that the system flipped is set from the state of the job again.
    #[must_use]
    pub fn take_calls(&mut self) -> Vec<Invocation> {
        let calls: Vec<_> = self
            .chosen
            .try_iter()
            .filter_map(|id| self.calls.get(&id).cloned())
            .collect();
        if !calls.is_empty() {
            self.shown = None;
        }
        calls
    }
}

/// The bar and what its items call.
fn build(menus: &Native) -> muda::Result<(Menu, HashMap<String, Invocation>)> {
    let mut builder = Builder::default();
    let menu = Menu::new();
    menu.append(&builder.application(menus)?)?;
    for top in &menus.menus {
        let submenu = Submenu::new(escape(&top.title), true);
        builder.lines(&submenu, &top.items)?;
        // The system adds the list of the windows and the search field of the help.
        match top.key {
            "menu-window" => submenu.set_as_windows_menu_for_nsapp(),
            "menu-help" => submenu.set_as_help_menu_for_nsapp(),
            _ => {}
        }
        menu.append(&submenu)?;
    }
    Ok((menu, builder.calls))
}

#[derive(Default)]
struct Builder {
    calls: HashMap<String, Invocation>,
}

impl Builder {
    /// The application menu: About, Settings, Services, Hide, Quit (`shell.md` 2.3).
    fn application(&mut self, menus: &Native) -> muda::Result<Submenu> {
        let app = Submenu::new(APP_NAME, true);
        let find = |id: &str| menus.app.iter().find(|c| c.id == id);
        let system = &menus.system;
        if let Some(about) = find("help.about") {
            self.command(&app, about)?;
            app.append(&PredefinedMenuItem::separator())?;
        }
        if let Some(settings) = find("file.settings") {
            self.command(&app, settings)?;
            app.append(&PredefinedMenuItem::separator())?;
        }
        app.append(&PredefinedMenuItem::services(Some(&system.services)))?;
        app.append(&PredefinedMenuItem::separator())?;
        app.append(&PredefinedMenuItem::hide(Some(&system.hide)))?;
        app.append(&PredefinedMenuItem::hide_others(Some(&system.hide_others)))?;
        app.append(&PredefinedMenuItem::show_all(Some(&system.show_all)))?;
        if let Some(quit) = find("file.quit") {
            app.append(&PredefinedMenuItem::separator())?;
            self.command(&app, quit)?;
        }
        Ok(app)
    }

    fn lines(&mut self, parent: &Submenu, items: &[Item]) -> muda::Result<()> {
        for item in items {
            match item {
                Item::Separator => parent.append(&PredefinedMenuItem::separator())?,
                Item::Placeholder(text) => {
                    parent.append(&MenuItem::new(escape(text), false, None))?;
                }
                Item::Command(command) => self.command(parent, command)?,
                Item::Submenu { title, items } => {
                    let submenu = Submenu::new(escape(title), true);
                    self.lines(&submenu, items)?;
                    parent.append(&submenu)?;
                }
            }
        }
        Ok(())
    }

    /// An item that calls a command. One with a check mark is a check item.
    fn command(&mut self, parent: &Submenu, command: &CommandItem) -> muda::Result<()> {
        let id = self.calls.len().to_string();
        self.calls.insert(id.clone(), command.invocation());
        let id = MenuId::new(id);
        let text = escape(&command.text);
        let accelerator = command
            .accelerator
            .as_deref()
            .and_then(|text| Accelerator::from_str(text).ok());
        match command.checked {
            Some(on) => parent.append(&CheckMenuItem::with_id(
                id,
                text,
                command.enabled,
                on,
                accelerator,
            )),
            None => parent.append(&MenuItem::with_id(id, text, command.enabled, accelerator)),
        }
    }
}

/// `muda` takes a single `&` for the mark of a mnemonic, which macOS does not have: `&&` is the
/// character itself.
fn escape(text: &str) -> String {
    text.replace('&', "&&")
}
