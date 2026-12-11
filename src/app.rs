//! The application root: ping state, the tray icon and its menu, the update
//! flow, and the one window (declared here, opened from the tray).
//!
//! Reactor runs everything here on the UI thread. Background threads (pings,
//! update checks) can't reach it directly, so they post to a hidden window
//! ([`Wake`]), whose handler turns their wake-ups into [`Message`]s.

use crate::config::{self, Config};
use crate::history::History;
use crate::ping::{PingError, Report};
use crate::window::{MainWindow, Tab, UpdateStatus, WindowInput};
use crate::{fonts, icon, package, startup, update};
use ab_glyph::FontVec;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXSMICON, WM_APP, WM_ENDSESSION, WM_QUERYENDSESSION, WM_SETTINGCHANGE,
};
use windows_reactor::*;

/// Posted to the wake window when a ping result is queued.
pub const WM_APP_PING: u32 = WM_APP + 1;
/// Posted to the wake window when an update event is queued.
pub const WM_APP_UPDATE: u32 = WM_APP + 2;

const WINDOW: &str = "main";
const TRAY: &str = "tray";
/// Pings the tooltip's average / loss figures cover.
const TOOLTIP_SAMPLES: usize = 60;
/// Latency colour: normal text up to this many milliseconds...
const NORMAL_UP_TO_MS: u32 = 50;
/// ...blending to fully red at this many.
const RED_FROM_MS: u32 = 200;

#[derive(Clone, Debug)]
enum Status {
    Pending,
    Reply(u32),
    Timeout,
    Error(String),
}

#[derive(Clone)]
pub enum Message {
    /// Ping results are waiting on the channel.
    Pinged,
    /// Update events are waiting on the channel.
    UpdateEvents,
    /// A system setting changed, perhaps the taskbar's light/dark theme.
    SettingsChanged,
    /// Windows is ending the session, or an installer needs the exe.
    EndSession,
    Open(Tab),
    Menu(Key),
    ApplySettings {
        config: Config,
        start_at_sign_in: bool,
    },
    CheckForUpdates,
    InstallUpdate,
}

/// A hidden top-level window that wakes the UI thread for background threads,
/// and receives the broadcasts a tray app needs (theme changes, shutdown).
/// Top-level rather than message-only, because message-only windows don't get
/// broadcasts.
pub struct Wake {
    window: windows_window::Window,
    sender: Rc<RefCell<Option<LocalSender<Message>>>>,
}

impl Wake {
    pub fn new() -> windows::core::Result<Self> {
        let sender: Rc<RefCell<Option<LocalSender<Message>>>> = Rc::default();
        let target = Rc::clone(&sender);
        let window = windows_window::Window::new("Ping Tray Monitor")
            .style(0)
            .visible(false)
            .quit_on_close(false)
            .on_message(move |_, message, wparam, _| {
                let (message, result) = match message {
                    WM_APP_PING => (Message::Pinged, Some(0)),
                    WM_APP_UPDATE => (Message::UpdateEvents, Some(0)),
                    // Let default processing see it too.
                    WM_SETTINGCHANGE => (Message::SettingsChanged, None),
                    // Sign-out, or an installer asking us to close (Restart
                    // Manager): agree, then exit so the exe is free to replace.
                    WM_QUERYENDSESSION => return Some(1),
                    WM_ENDSESSION if wparam != 0 => (Message::EndSession, Some(0)),
                    _ => return None,
                };
                if let Some(sender) = target.borrow().as_ref() {
                    _ = sender.send(message);
                }
                result
            })
            .create()?;
        Ok(Self { window, sender })
    }

    pub fn hwnd(&self) -> HWND {
        HWND(self.window.hwnd())
    }
}

/// The tray image, drawn into a temporary `.ico` file. Reactor reloads the
/// icon when its path changes, so each new image goes to the other of two
/// files; an unchanged image keeps its path and isn't rewritten.
pub struct TrayImage {
    dir: PathBuf,
    slot: bool,
    drawn: Option<(String, Option<&'static str>, [u8; 3], u32)>,
}

impl TrayImage {
    pub fn new() -> Self {
        Self {
            dir: std::env::temp_dir().join("PingMonitor"),
            slot: false,
            drawn: None,
        }
    }

    pub fn path(&self) -> PathBuf {
        self.dir.join(if self.slot {
            "tray-1.ico"
        } else {
            "tray-0.ico"
        })
    }

    /// Redraws the image for `status`, if it changed. On failure the
    /// previous image stays.
    fn draw(&mut self, font: &FontVec, status: &Status) -> std::io::Result<()> {
        // (number, unit, severity from 0 = fine to 1 = red)
        let (number, unit, severity) = match status {
            Status::Pending => ("…".to_string(), None, 0.0),
            Status::Reply(0) => ("<1".to_string(), Some("ms"), 0.0),
            Status::Reply(ms) if *ms < 1000 => {
                let severity =
                    (*ms as f32 - NORMAL_UP_TO_MS as f32) / (RED_FROM_MS - NORMAL_UP_TO_MS) as f32;
                // At least two digits, so the icon doesn't change width
                // as the ping crosses 10 ms.
                (format!("{ms:02}"), Some("ms"), severity)
            }
            Status::Reply(ms) => ((ms / 1000).to_string(), Some("s"), 1.0),
            Status::Timeout => ("×".to_string(), None, 1.0),
            Status::Error(_) => ("!".to_string(), None, 1.0),
        };
        // Reactor loads the image at the small-icon size.
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32;
        let color = icon::color(severity, icon::taskbar_is_light());
        let key = (number, unit, color, size);
        if self.drawn.as_ref() == Some(&key) {
            return Ok(());
        }

        let rgba = icon::render(font, &key.0, unit, size, color);
        std::fs::create_dir_all(&self.dir)?;
        let next = !self.slot;
        let path = self
            .dir
            .join(if next { "tray-1.ico" } else { "tray-0.ico" });
        std::fs::write(path, icon::encode_ico(&rgba, size))?;
        self.slot = next;
        self.drawn = Some(key);
        Ok(())
    }

    /// Like `draw`, for after the font or the theme changed.
    fn redraw(&mut self, font: &FontVec, status: &Status) {
        self.drawn = None;
        if let Err(e) = self.draw(font, status) {
            eprintln!("ping-monitor: couldn't draw the tray icon: {e}");
        }
    }
}

/// Everything `main` set up before the UI started, handed over once.
pub struct Startup(RefCell<Option<Parts>>);

pub struct Parts {
    pub config: Config,
    pub font: FontVec,
    pub tray: TrayImage,
    pub config_tx: Sender<Config>,
    pub reports: Receiver<Report>,
    pub update_tx: Sender<update::Event>,
    pub update_rx: Receiver<update::Event>,
    pub wake: Wake,
}

impl Startup {
    pub fn new(parts: Parts) -> Self {
        Self(RefCell::new(Some(parts)))
    }
}

/// Draws the first tray image, so it exists before the icon is declared.
pub fn first_tray_image(font: &FontVec) -> std::io::Result<TrayImage> {
    let mut tray = TrayImage::new();
    tray.draw(font, &Status::Pending)?;
    Ok(tray)
}

pub struct PingMonitor {
    config: Config,
    config_tx: Sender<Config>,
    reports: Receiver<Report>,
    status: Status,
    history: Rc<RefCell<History>>,
    font: FontVec,
    tray: TrayImage,
    update_tx: Sender<update::Event>,
    update_rx: Receiver<update::Event>,
    /// A newer release, once a check has found one.
    available: Option<update::Release>,
    /// What the window's update card shows.
    update: UpdateStatus,
    settings_error: Option<String>,
    start_at_sign_in: bool,
    /// The tab to show, and a count that changes with each request.
    tab_request: (Tab, u64),
    /// Changes whenever anything the window shows may have.
    revision: u64,
    wake: Wake,
}

impl PingMonitor {
    fn drain_reports(&mut self) {
        let mut changed = false;
        while let Ok(report) = self.reports.try_recv() {
            // Results that were in flight when the host changed.
            if report.host != self.config.host {
                continue;
            }
            self.status = match report.result {
                Ok(ms) => Status::Reply(ms),
                Err(PingError::Timeout) => Status::Timeout,
                Err(PingError::Failed(e)) => Status::Error(e),
            };
            self.history.borrow_mut().push(match self.status {
                Status::Reply(ms) => Some(ms),
                _ => None,
            });
            changed = true;
        }
        if changed && let Err(e) = self.tray.draw(&self.font, &self.status) {
            eprintln!("ping-monitor: couldn't draw the tray icon: {e}");
        }
    }

    fn handle_update_events(&mut self, context: &ApplicationContext<Self>) {
        while let Ok(event) = self.update_rx.try_recv() {
            match event {
                update::Event::Checked { manual, result } => match result {
                    Ok(Some(release)) => {
                        self.available = Some(release.clone());
                        if !matches!(self.update, UpdateStatus::Downloading(_)) {
                            self.update = UpdateStatus::Available(release);
                        }
                    }
                    Ok(None) if manual => self.update = UpdateStatus::UpToDate,
                    Err(e) if manual => self.update = UpdateStatus::Failed(e),
                    // Background checks fail quietly; the next one may work.
                    _ => {}
                },
                update::Event::Downloaded(Ok(msi)) => match update::install(&msi) {
                    // The installer replaces this exe, so get out of its way;
                    // it starts the new version when it's done.
                    Ok(()) => context.exit(),
                    Err(e) => {
                        self.update =
                            UpdateStatus::Failed(format!("Couldn't start the installer: {e}"))
                    }
                },
                update::Event::Downloaded(Err(e)) => self.update = UpdateStatus::Failed(e),
            }
        }
    }

    fn check_for_updates(&mut self) {
        if package::is_packaged()
            || matches!(
                self.update,
                UpdateStatus::Checking | UpdateStatus::Downloading(_)
            )
        {
            return;
        }
        self.update = UpdateStatus::Checking;
        update::spawn_manual_check(self.update_tx.clone(), self.wake.hwnd(), WM_APP_UPDATE);
    }

    fn install_update(&mut self) {
        if matches!(self.update, UpdateStatus::Downloading(_)) {
            return;
        }
        let Some(release) = self.available.clone() else {
            return;
        };
        self.update = UpdateStatus::Downloading(release.clone());
        update::spawn_download(
            self.update_tx.clone(),
            self.wake.hwnd(),
            WM_APP_UPDATE,
            release,
        );
    }

    /// Saves new settings and applies them.
    fn apply_settings(&mut self, new: Config, start_at_sign_in: bool) -> Result<(), String> {
        let font_changed = self.config.font_family != new.font_family
            || self.config.font_weight != new.font_weight;
        let font = if font_changed {
            Some(
                fonts::load(&new.font_family, new.font_weight)
                    .ok_or_else(|| format!("The font \"{}\" isn't installed.", new.font_family))?,
            )
        } else {
            None
        };

        config::save(&new).map_err(|e| format!("Couldn't save the settings: {e}"))?;
        if start_at_sign_in != startup::is_enabled() {
            startup::set_enabled(start_at_sign_in)?;
        }
        self.start_at_sign_in = start_at_sign_in;

        if self.config.host != new.host {
            self.status = Status::Pending;
            self.history.borrow_mut().clear();
        }
        if let Some(font) = font {
            self.font = font;
        }
        self.config = new.clone();
        _ = self.config_tx.send(new);
        self.tray.redraw(&self.font, &self.status);
        Ok(())
    }

    fn open(&mut self, tab: Tab, context: &ApplicationContext<Self>) {
        self.tab_request = (tab, self.tab_request.1 + 1);
        self.settings_error = None;
        // Task Manager may have changed it since.
        self.start_at_sign_in = startup::is_enabled();
        context.show_window(WINDOW);
    }

    fn tooltip(&self) -> String {
        let last = match &self.status {
            Status::Pending => "Waiting for first reply…".to_string(),
            Status::Reply(0) => "<1 ms".to_string(),
            Status::Reply(ms) => format!("{ms} ms"),
            Status::Timeout => "Timed out".to_string(),
            Status::Error(e) => e.clone(),
        };
        let mut text = format!("Ping {}: {last}", self.config.host);
        if let Some(summary) = self.history.borrow().summary(Some(TOOLTIP_SAMPLES)) {
            let avg = summary.avg_ms.map_or("–".to_string(), |ms| ms.to_string());
            text += &format!(
                "\nAvg {avg} ms, {:.0}% loss (last {})",
                summary.loss_pct, summary.count
            );
        }
        if let Some(release) = &self.available {
            text += &format!("\nUpdate {} available", release.version);
        }
        tooltip_text(&text)
    }

    fn menu(&self, context: &ApplicationViewContext<Self>) -> Menu {
        let mut items = vec![MenuItem::disabled(
            "title",
            format!("Ping Tray Monitor {}", update::CURRENT_VERSION),
        )];
        if let Some(release) = &self.available {
            items.push(MenuItem::item(
                "install",
                format!("Install update ({})", release.version),
            ));
        }
        items.extend([
            MenuItem::separator("separator-1"),
            MenuItem::item("open", "Open"),
            MenuItem::item("settings", "Settings"),
        ]);
        if !package::is_packaged() {
            items.push(MenuItem::item("check", "Check for updates"));
        }
        items.extend([
            MenuItem::separator("separator-2"),
            MenuItem::item("quit", "Quit"),
        ]);
        Menu::new(items, context.callback(Message::Menu))
    }
}

/// The Shell takes at most 127 UTF-16 units, without NULs; longer text
/// (a long host name, say) is cut short.
fn tooltip_text(text: &str) -> String {
    let mut units = 0;
    text.chars()
        .filter(|&c| c != '\0')
        .take_while(|c| {
            units += c.len_utf16();
            units <= 127
        })
        .collect()
}

impl Application for PingMonitor {
    type Input = Startup;
    type Message = Message;

    fn create(input: &Startup, context: &ApplicationContext<Self>) -> Self {
        let parts = input.0.borrow_mut().take().expect("the app starts once");
        *parts.wake.sender.borrow_mut() = Some(context.sender());
        Self {
            config: parts.config,
            config_tx: parts.config_tx,
            reports: parts.reports,
            status: Status::Pending,
            history: Rc::default(),
            font: parts.font,
            tray: parts.tray,
            update_tx: parts.update_tx,
            update_rx: parts.update_rx,
            available: None,
            update: UpdateStatus::Idle,
            settings_error: None,
            start_at_sign_in: startup::is_enabled(),
            tab_request: (Tab::Stats, 0),
            revision: 0,
            wake: parts.wake,
        }
    }

    fn update(&mut self, message: Message, context: &ApplicationContext<Self>) {
        self.revision += 1;
        match message {
            Message::Pinged => self.drain_reports(),
            Message::UpdateEvents => self.handle_update_events(context),
            Message::SettingsChanged => self.tray.redraw(&self.font, &self.status),
            Message::EndSession => context.exit(),
            Message::Open(tab) => self.open(tab, context),
            Message::Menu(key) => match key.as_str() {
                Some("open") => self.open(Tab::Stats, context),
                Some("settings") => self.open(Tab::Settings, context),
                Some("check") => {
                    self.check_for_updates();
                    self.open(Tab::Settings, context);
                }
                Some("install") => {
                    self.install_update();
                    self.open(Tab::Settings, context);
                }
                Some("quit") => context.exit(),
                _ => {}
            },
            Message::ApplySettings {
                config,
                start_at_sign_in,
            } => self.settings_error = self.apply_settings(config, start_at_sign_in).err(),
            Message::CheckForUpdates => self.check_for_updates(),
            Message::InstallUpdate => self.install_update(),
        }
    }

    fn view(&self, _input: &Startup, context: &ApplicationViewContext<Self>) -> ApplicationView {
        let window = WindowInput {
            revision: self.revision,
            history: Rc::clone(&self.history),
            config: self.config.clone(),
            tab_request: self.tab_request,
            update: self.update.clone(),
            settings_error: self.settings_error.clone(),
            start_at_sign_in: self.start_at_sign_in,
            app: context.forward(),
        };
        let tray = NotifyIcon::new(self.tray.path())
            .tooltip(self.tooltip())
            .on_activate(context.callback(|_: ScreenPoint| Message::Open(Tab::Stats)))
            .menu(self.menu(context));
        ApplicationView::new()
            .window::<MainWindow>(WINDOW, window)
            .notify_icon(TRAY, tray)
    }
}

#[cfg(test)]
mod tests {
    use super::tooltip_text;

    #[test]
    fn tooltips_fit_the_shell_limit() {
        assert_eq!(tooltip_text("Ping a\0b"), "Ping ab");
        let long = "x".repeat(200);
        assert_eq!(tooltip_text(&long).len(), 127);
        // A character that needs two UTF-16 units isn't split.
        let emoji = format!("{}😀", "x".repeat(126));
        assert_eq!(tooltip_text(&emoji), "x".repeat(126));
    }
}
