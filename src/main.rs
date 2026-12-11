// Release builds have no console window; debug builds keep one for logging.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod chart;
mod config;
mod fonts;
mod history;
mod http;
mod icon;
mod package;
mod ping;
mod startup;
mod update;
mod window;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MESSAGEBOX_STYLE, MessageBoxW,
};
use windows::core::{HSTRING, w};

/// Only before the UI starts: a message box pumps messages, and Reactor's
/// state must not be re-entered from inside an update.
fn message_box(message: &str, style: MESSAGEBOX_STYLE) {
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message),
            w!("Ping Tray Monitor"),
            MB_OK | style,
        );
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let _instance_lock =
        unsafe { CreateMutexW(None, false, w!(r"Local\PingMonitor.SingleInstance")) }?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        message_box(
            "Ping Tray Monitor is already running. Look for it in the notification area.",
            MB_ICONINFORMATION,
        );
        return Ok(());
    }

    let config = config::load();
    // Fall back to Segoe UI if the configured font is gone (or this is Windows 10,
    // which has no Segoe UI Variable).
    let font = fonts::load(&config.font_family, config.font_weight)
        .or_else(|| fonts::load("Segoe UI", config.font_weight))
        .ok_or("No usable font found")?;
    let tray = app::first_tray_image(&font)
        .map_err(|e| format!("Couldn't write the tray icon to the temp folder: {e}"))?;

    let wake = app::Wake::new()?;
    let (config_tx, reports) = ping::spawn_worker(config.clone(), wake.hwnd(), app::WM_APP_PING)?;
    let (update_tx, update_rx) = std::sync::mpsc::channel();
    // The Store updates its own copies.
    if !package::is_packaged() {
        update::spawn_checker(update_tx.clone(), wake.hwnd(), app::WM_APP_UPDATE);
    }

    let result =
        windows_reactor::App::run_application::<app::PingMonitor>(app::Startup::new(app::Parts {
            config,
            font,
            tray,
            config_tx,
            reports,
            update_tx,
            update_rx,
            wake,
        }));
    match result {
        // The Windows App Runtime isn't installed: Reactor has already shown
        // Microsoft's prompt to download it.
        Err(e) if e.code() == RUNTIME_MISSING => Err(Box::new(Silent)),
        result => Ok(result?),
    }
}

/// STATEREPOSITORY_E_DEPENDENCY_NOT_RESOLVED
const RUNTIME_MISSING: windows::core::HRESULT = windows::core::HRESULT(0x80670016_u32 as i32);

/// A failure the user has already been told about.
#[derive(Debug)]
struct Silent;

impl std::fmt::Display for Silent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the Windows App Runtime is not installed")
    }
}

impl std::error::Error for Silent {}

fn main() {
    if let Err(e) = run() {
        if e.is::<Silent>() {
            eprintln!("ping-monitor: {e}");
        } else {
            message_box(
                &format!("Ping Tray Monitor failed to start:\n{e}"),
                MB_ICONERROR,
            );
        }
        std::process::exit(1);
    }
}
