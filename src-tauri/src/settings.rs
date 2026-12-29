//! The user's choices: loading, saving, and the window that changes them.

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::{overlay, platform};

const DEFAULT_SHORTCUT: &str = "Control+Alt+KeyC";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    shortcut: String,
}

impl Default for Saved {
    fn default() -> Self {
        Self { shortcut: DEFAULT_SHORTCUT.into() }
    }
}

struct Current {
    saved: Mutex<Saved>,
    /// Why the shortcut is not working, if it is not.
    problem: Mutex<Option<String>>,
}

/// What the settings page shows.
#[derive(Serialize)]
pub struct View {
    shortcut: String,
    problem: Option<String>,
    autostart: bool,
    may_capture: bool,
    mac: bool,
    version: String,
}

fn file(app: &AppHandle) -> tauri::Result<PathBuf> {
    Ok(app.path().app_config_dir()?.join("settings.json"))
}

/// Loads the settings and switches the shortcut on. Returns false if the user
/// should see the settings: on first run, or if the shortcut could not be used.
pub fn load(app: &AppHandle) -> bool {
    let stored = file(app).ok().and_then(|path| fs::read_to_string(path).ok());
    let first_run = stored.is_none();
    let saved: Saved =
        stored.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();

    let problem = listen(app, &saved.shortcut).err();
    let ready = !first_run && problem.is_none();
    if first_run {
        if let Err(error) = save(app, &saved) {
            eprintln!("could not save settings: {error}");
        }
    }
    app.manage(Current { saved: Mutex::new(saved), problem: Mutex::new(problem) });
    ready
}

fn save(app: &AppHandle, saved: &Saved) -> Result<(), String> {
    let path = file(app).map_err(|e| e.to_string())?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(saved).map_err(|e| e.to_string())?;
    fs::write(path, text).map_err(|e| e.to_string())
}

/// Makes `shortcut` the only one that starts picking.
fn listen(app: &AppHandle, shortcut: &str) -> Result<(), String> {
    let shortcuts = app.global_shortcut();
    shortcuts.unregister_all().map_err(|e| e.to_string())?;
    shortcuts
        .on_shortcut(shortcut, |app, _, event| {
            if event.state == ShortcutState::Pressed {
                overlay::toggle(app);
            }
        })
        .map_err(|_| "Another app is already using this shortcut. Choose a different one.".into())
}

pub fn show(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let window = match app.get_webview_window("settings") {
            Some(window) => Ok(window),
            None => WebviewWindowBuilder::new(&app, "settings", WebviewUrl::App("settings.html".into()))
                .title("Screen Code")
                // Room for the permission note only when it is needed.
                .inner_size(460.0, if platform::may_capture() { 340.0 } else { 500.0 })
                .resizable(false)
                .maximizable(false)
                .center()
                .build(),
        };
        match window.and_then(|w| w.show().and_then(|()| w.set_focus())) {
            Ok(()) => {}
            Err(error) => eprintln!("could not open settings: {error}"),
        }
    });
}

/// Gets the window out of the way: it could be covering the code, and would
/// otherwise come to the front each time picking ends.
pub fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("settings") {
        let _ = window.hide();
    }
}

#[tauri::command(async)]
pub fn get_settings(app: AppHandle) -> View {
    let current = app.state::<Current>();
    let shortcut = current.saved.lock().unwrap().shortcut.clone();
    let problem = current.problem.lock().unwrap().clone();
    View {
        shortcut,
        problem,
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        may_capture: platform::may_capture(),
        mac: cfg!(target_os = "macos"),
        version: app.package_info().version.to_string(),
    }
}

#[tauri::command(async)]
pub fn set_shortcut(app: AppHandle, shortcut: String) -> Result<(), String> {
    let current = app.state::<Current>();
    let old = current.saved.lock().unwrap().shortcut.clone();
    if let Err(problem) = listen(&app, &shortcut) {
        // Keep the one that worked.
        *current.problem.lock().unwrap() = listen(&app, &old).err();
        return Err(problem);
    }
    let saved = Saved { shortcut };
    save(&app, &saved)?;
    *current.saved.lock().unwrap() = saved;
    *current.problem.lock().unwrap() = None;
    Ok(())
}

/// Pauses the shortcut while the user is typing a new one, so that pressing the
/// current one records it instead of starting to pick.
#[tauri::command(async)]
pub fn set_recording(app: AppHandle, recording: bool) {
    if recording {
        let _ = app.global_shortcut().unregister_all();
    } else {
        let current = app.state::<Current>();
        let shortcut = current.saved.lock().unwrap().shortcut.clone();
        *current.problem.lock().unwrap() = listen(&app, &shortcut).err();
    }
}

#[tauri::command(async)]
pub fn set_autostart(app: AppHandle, on: bool) -> Result<(), String> {
    let login = app.autolaunch();
    if on { login.enable() } else { login.disable() }.map_err(|e| e.to_string())
}

/// Asks the system for permission to see the screen.
#[tauri::command(async)]
pub fn allow_screen() {
    platform::ask_to_capture();
    platform::open_capture_settings();
}
