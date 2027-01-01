// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork-hotfolderd tray`: the status of the hotfolder service in the notification area of
//! the user (spec 11.2). A thread asks the service for its status every two seconds and runs
//! the calls of the menu; the thread of the symbol only draws and reacts. Ending it ends only
//! the display, never the service.

pub mod autostart;
pub mod icons;
pub mod model;
pub mod places;

use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use spork_automation::control::{AutomationClient, Status};
use spork_automation::ipc::{Address, IpcClient};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::{RunError, VERSION, connect, default_state_dir, user_config_dir};
use model::{Look, Texts, Toggle, Watch};

/// How often the thread asks the service.
const POLL: Duration = Duration::from_secs(2);

const ID_OPEN: &str = "open";
const ID_TOGGLE: &str = "toggle";
const ID_LOGS: &str = "logs";
const ID_QUIT: &str = "quit";

/// What reaches the thread of the symbol.
#[derive(Debug)]
enum Event {
    /// The status, `None` when no service answers, with the address that answered.
    Status(Option<(Status, Address)>),
    /// A menu line was chosen.
    Menu(String),
    /// The symbol was clicked.
    Click,
}

/// A call of the menu for the service.
#[derive(Debug)]
enum Call {
    Pause(Vec<String>),
    Resume(Vec<String>),
}

/// Shows the status of the service at `address` (without one: of the system service, else of
/// the user's) until "Beenden".
///
/// # Errors
/// The symbol cannot be created, for example without a desktop.
pub fn run(address: Option<Address>) -> Result<(), RunError> {
    let lang = model::language(|name| std::env::var(name).ok(), system_language());
    let (calls, call_rx) = mpsc::channel();
    platform::run(address, Texts::new(lang), calls, call_rx)
}

/// Asks the service in a loop and runs the calls of the menu; `send` hands each status on and
/// returns `false` once the symbol is gone.
fn poll(address: Option<&Address>, calls: &Receiver<Call>, send: impl Fn(Event) -> bool) {
    let mut client: Option<IpcClient> = None;
    loop {
        if client.is_none() {
            client = connect(address.cloned(), VERSION).ok();
        }
        let status = client.as_ref().and_then(|c| match c.status() {
            Ok(status) => Some((status, c.address().clone())),
            Err(e) => {
                tracing::debug!("status: {e}");
                None
            }
        });
        if status.is_none() {
            client = None;
        }
        if !send(Event::Status(status)) {
            return;
        }
        match calls.recv_timeout(POLL) {
            Ok(call) => {
                if let Some(client) = &client {
                    let (names, pause) = match &call {
                        Call::Pause(names) => (names, true),
                        Call::Resume(names) => (names, false),
                    };
                    for name in names {
                        let done = if pause {
                            client.pause(name)
                        } else {
                            client.resume(name)
                        };
                        if let Err(e) = done {
                            tracing::warn!(hotfolder = %name, "{e}");
                        }
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// What the symbol and its menu show.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shown {
    look: Look,
    /// The look, then one line per hotfolder.
    lines: Vec<String>,
    toggle: Option<Toggle>,
    connected: bool,
}

/// The thread of the symbol: what it shows and what the menu does.
struct Display {
    texts: Texts,
    tray: TrayIcon,
    calls: Sender<Call>,
    status: Option<(Status, Address)>,
    watch: Watch,
    /// What was shown last, to rebuild only on a change: a menu that is rebuilt while it is
    /// open closes on some systems.
    shown: Option<Shown>,
}

impl Display {
    fn new(texts: Texts, calls: Sender<Call>) -> Result<Self, RunError> {
        let tooltip = texts.look(Look::Offline);
        let tray = TrayIconBuilder::new()
            .with_icon(icon(Look::Offline)?)
            .with_tooltip(&tooltip)
            .with_menu(Box::new(Menu::new()))
            .with_menu_on_left_click(true)
            .build()
            .map_err(|e| RunError::Io(format!("notification area: {e}")))?;
        let mut display = Self {
            texts,
            tray,
            calls,
            status: None,
            watch: Watch::default(),
            shown: None,
        };
        display.show();
        Ok(display)
    }

    fn status(&self) -> Option<&Status> {
        self.status.as_ref().map(|(s, _)| s)
    }

    /// Reacts to an event; `false` ends the display.
    fn handle(&mut self, event: Event) -> bool {
        match event {
            Event::Status(status) => {
                self.status = status;
                let news = self.watch.update(self.status.as_ref().map(|(s, _)| s));
                if !news.is_empty() && notifications_on() {
                    for error in &news {
                        let (title, body) = self.texts.notification(error);
                        notify(title, body);
                    }
                }
            }
            Event::Click => self.watch.seen(),
            Event::Menu(id) => {
                self.watch.seen();
                match id.as_str() {
                    ID_OPEN => open_app(),
                    ID_LOGS => self.open_logs(),
                    ID_TOGGLE => self.toggle(),
                    ID_QUIT => return false,
                    _ => {}
                }
            }
        }
        self.show();
        true
    }

    fn toggle(&self) {
        let Some(status) = self.status() else { return };
        let Some(toggle) = model::toggle(Some(status)) else {
            return;
        };
        let names = model::targets(status, toggle);
        let _ = self.calls.send(match toggle {
            Toggle::PauseAll => Call::Pause(names),
            Toggle::ResumeAll => Call::Resume(names),
        });
    }

    fn open_logs(&self) {
        let Some((status, address)) = &self.status else {
            return;
        };
        // Older services report no state folder: then read their configuration.
        let text = status
            .state_dir
            .is_none()
            .then(|| std::fs::read_to_string(&status.config_path).ok())
            .flatten();
        let service = *address == Address::service();
        let Some(folder) = places::log_folder(
            status.state_dir.as_deref(),
            text.as_deref(),
            default_state_dir(service).as_deref(),
        ) else {
            return;
        };
        let (program, folder) = places::folder_opener(&folder);
        if let Err(e) = Command::new(program).arg(&folder).spawn() {
            tracing::warn!("{program} {}: {e}", folder.display());
        }
    }

    /// Brings symbol, tooltip and menu up to date.
    fn show(&mut self) {
        let look = model::look(self.status(), &self.watch);
        let mut lines = vec![self.texts.look(look)];
        match self.status() {
            Some(status) if status.hotfolders.is_empty() => lines.push(self.texts.get("tray-none")),
            Some(status) => lines.extend(status.hotfolders.iter().map(|f| self.texts.folder(f))),
            None => {}
        }
        let shown = Shown {
            look,
            lines,
            toggle: model::toggle(self.status()),
            connected: self.status.is_some(),
        };
        if self.shown.as_ref() == Some(&shown) {
            return;
        }
        if self.shown.as_ref().is_none_or(|s| s.look != look) {
            if let Ok(icon) = icon(look) {
                let _ = self.tray.set_icon(Some(icon));
            }
            let _ = self.tray.set_tooltip(Some(self.texts.look(look)));
        }
        self.tray.set_menu(Some(Box::new(self.menu(&shown))));
        self.shown = Some(shown);
    }

    /// The menu: the look, one line per hotfolder, then the actions (spec 11.2).
    fn menu(&self, shown: &Shown) -> Menu {
        let menu = Menu::new();
        for (i, line) in shown.lines.iter().enumerate() {
            let _ = menu.append(&MenuItem::new(line, false, None));
            if i == 0 && shown.lines.len() > 1 {
                let _ = menu.append(&PredefinedMenuItem::separator());
            }
        }
        let _ = menu.append(&PredefinedMenuItem::separator());
        let item = |id: &str, text: &str, enabled: bool| {
            MenuItem::with_id(id, self.texts.get(text), enabled, None)
        };
        let _ = menu.append(&item(ID_OPEN, "tray-open", true));
        let toggle_text = match shown.toggle {
            Some(Toggle::ResumeAll) => "tray-resume-all",
            _ => "tray-pause-all",
        };
        let _ = menu.append(&item(ID_TOGGLE, toggle_text, shown.toggle.is_some()));
        let _ = menu.append(&item(ID_LOGS, "tray-logs", shown.connected));
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&item(ID_QUIT, "tray-quit", true));
        menu
    }
}

fn icon(look: Look) -> Result<Icon, RunError> {
    Icon::from_rgba(icons::rgba(look), icons::SIZE, icons::SIZE)
        .map_err(|e| RunError::Io(format!("symbol: {e}")))
}

/// Whether the settings of the notification area allow system notifications.
fn notifications_on() -> bool {
    let text = places::settings_file(user_config_dir().as_deref())
        .and_then(|path| std::fs::read_to_string(path).ok());
    places::notifications_on(text.as_deref())
}

/// Shows a system notification without waiting for it.
fn notify(title: String, body: String) {
    let spawned = thread::Builder::new()
        .name("notification".into())
        .spawn(move || {
            if let Err(e) = notify_rust::Notification::new()
                .appname("Spork Imposer")
                .summary(&title)
                .body(&body)
                .show()
            {
                tracing::warn!("notification: {e}");
            }
        });
    if let Err(e) = spawned {
        tracing::warn!("notification: {e}");
    }
}

/// Starts the app at the Automation workspace; an app that runs already takes the wish over.
fn open_app() {
    let app = std::env::current_exe()
        .map(|exe| places::app_next_to(&exe))
        .unwrap_or_else(|_| PathBuf::from("spork-app"));
    if let Err(e) = Command::new(&app).args(places::OPEN_AUTOMATION).spawn() {
        tracing::warn!("{}: {e}", app.display());
    }
}

/// The language of the user where the locale variables do not tell it.
#[cfg_attr(
    windows,
    allow(unsafe_code, reason = "GetUserDefaultUILanguage has no preconditions")
)]
fn system_language() -> Option<spork_i18n::Lang> {
    #[cfg(windows)]
    {
        // SAFETY: no arguments, returns a language id.
        let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        match id & 0x3ff {
            0x07 => Some(spork_i18n::Lang::De),
            0x09 => Some(spork_i18n::Lang::En),
            _ => None,
        }
    }
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("defaults")
            .args(["read", "-g", "AppleLanguages"])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let first = text.split('"').nth(1)?;
        spork_i18n::Lang::from_tag(first)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}

/// Under Linux the symbol speaks D-Bus from a thread of its own (StatusNotifierItem): the main
/// thread only waits for events.
#[cfg(target_os = "linux")]
mod platform {
    use super::{Address, Call, Display, Event, MenuEvent, RunError, Texts, TrayIconEvent};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::thread;

    pub(super) fn run(
        address: Option<Address>,
        texts: Texts,
        calls: Sender<Call>,
        call_rx: Receiver<Call>,
    ) -> Result<(), RunError> {
        let (events, event_rx) = mpsc::channel();
        let menu_events = events.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            let _ = menu_events.send(Event::Menu(e.id.0));
        })));
        let click_events = events.clone();
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if matches!(e, TrayIconEvent::Click { .. }) {
                let _ = click_events.send(Event::Click);
            }
        }));
        let mut display = Display::new(texts, calls)?;
        thread::Builder::new()
            .name("status".into())
            .spawn(move || super::poll(address.as_ref(), &call_rx, |e| events.send(e).is_ok()))
            .map_err(|e| RunError::Io(format!("thread: {e}")))?;
        while let Ok(event) = event_rx.recv() {
            if !display.handle(event) {
                break;
            }
        }
        Ok(())
    }
}

/// Under Windows and macOS the symbol needs the event loop of the system on the main thread.
#[cfg(not(target_os = "linux"))]
mod platform {
    use super::{Address, Call, Display, Event, MenuEvent, RunError, Texts, TrayIconEvent};
    use std::sync::Mutex;
    use std::sync::mpsc::{Receiver, Sender};
    use std::thread;
    use winit::application::ApplicationHandler;
    use winit::event::{StartCause, WindowEvent};
    use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
    use winit::window::WindowId;

    struct App {
        texts: Option<Texts>,
        calls: Sender<Call>,
        display: Option<Display>,
        error: Option<RunError>,
    }

    impl ApplicationHandler<Event> for App {
        fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
            // The symbol is created once the loop runs (macOS needs that).
            if cause == StartCause::Init
                && let Some(texts) = self.texts.take()
            {
                match Display::new(texts, self.calls.clone()) {
                    Ok(display) => self.display = Some(display),
                    Err(e) => {
                        self.error = Some(e);
                        event_loop.exit();
                    }
                }
            }
        }

        fn resumed(&mut self, _: &ActiveEventLoop) {}

        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

        fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Event) {
            if let Some(display) = &mut self.display
                && !display.handle(event)
            {
                event_loop.exit();
            }
        }
    }

    pub(super) fn run(
        address: Option<Address>,
        texts: Texts,
        calls: Sender<Call>,
        call_rx: Receiver<Call>,
    ) -> Result<(), RunError> {
        let mut builder = EventLoop::<Event>::with_user_event();
        // Only the symbol, no icon in the Dock (a LaunchAgent starts it at login).
        #[cfg(target_os = "macos")]
        {
            use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
            builder.with_activation_policy(ActivationPolicy::Accessory);
        }
        let event_loop = builder
            .build()
            .map_err(|e| RunError::Io(format!("event loop: {e}")))?;
        event_loop.set_control_flow(ControlFlow::Wait);
        let proxy = event_loop.create_proxy();
        // The handlers must be `Sync`; the proxy is only `Send` on some systems.
        let menu_proxy = Mutex::new(proxy.clone());
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            if let Ok(proxy) = menu_proxy.lock() {
                let _ = proxy.send_event(Event::Menu(e.id.0));
            }
        })));
        let click_proxy = Mutex::new(proxy.clone());
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if matches!(e, TrayIconEvent::Click { .. })
                && let Ok(proxy) = click_proxy.lock()
            {
                let _ = proxy.send_event(Event::Click);
            }
        }));
        thread::Builder::new()
            .name("status".into())
            .spawn(move || super::poll(address.as_ref(), &call_rx, |e| proxy.send_event(e).is_ok()))
            .map_err(|e| RunError::Io(format!("thread: {e}")))?;
        let mut app = App {
            texts: Some(texts),
            calls,
            display: None,
            error: None,
        };
        event_loop
            .run_app(&mut app)
            .map_err(|e| RunError::Io(format!("event loop: {e}")))?;
        app.error.map_or(Ok(()), Err)
    }
}
