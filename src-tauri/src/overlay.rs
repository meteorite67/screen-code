//! The see-through layer that covers every screen while the user picks a code.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Window, WindowEvent};

use crate::screens::{self, Screen};
use crate::{platform, scan, settings, toast};

#[derive(Default)]
pub struct State {
    active: AtomicBool,
    screens: Mutex<Vec<Screen>>,
    previous: Mutex<Option<platform::FrontApp>>,
}

/// A code's corners as fractions of the screen, so the page can outline it
/// without knowing about pixels.
#[derive(Clone, Serialize)]
struct Outline([[f32; 2]; 4]);

fn label(index: usize) -> String {
    format!("overlay-{index}")
}

/// Creates the hidden windows ahead of time so the first use is instant.
pub fn prepare(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        for index in 0..screens::all().len() {
            if let Err(error) = window(&app, index) {
                eprintln!("could not prepare overlay {index}: {error}");
            }
        }
        toast::prepare(&app);
        scan::prepare();
    });
}

fn window(app: &AppHandle, index: usize) -> tauri::Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(&label(index)) {
        return Ok(window);
    }
    let window = WebviewWindowBuilder::new(app, label(index), WebviewUrl::App("overlay.html".into()))
        .title("Screen Code")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .accept_first_mouse(true)
        .visible(false)
        .build()?;
    platform::float_above_everything(&window);
    Ok(window)
}

/// Starts picking, or stops if already picking. Safe to call from any thread.
pub fn toggle(app: &AppHandle) {
    let app = app.clone();
    // Windows can freeze if windows are created inside an event handler.
    std::thread::spawn(move || {
        if app.state::<State>().active.load(Ordering::SeqCst) {
            close(&app);
        } else {
            open(&app);
        }
    });
}

fn open(app: &AppHandle) {
    if !platform::may_capture() {
        platform::ask_to_capture();
        settings::show(app);
        return;
    }
    let state = app.state::<State>();
    if state.active.swap(true, Ordering::SeqCst) {
        return;
    }
    *state.previous.lock().unwrap() = platform::front_app();
    toast::hide(app);
    settings::hide(app);
    let found = screens::all();
    *state.screens.lock().unwrap() = found.clone();

    // Screens may have been unplugged since last time.
    let mut spare = found.len();
    while let Some(window) = app.get_webview_window(&label(spare)) {
        let _ = window.hide();
        spare += 1;
    }

    let mut shown = 0;
    for (index, screen) in found.iter().enumerate() {
        match show(app, index, screen) {
            Ok(()) => shown += 1,
            Err(error) => eprintln!("could not cover screen {index}: {error}"),
        }
    }
    if shown == 0 {
        state.active.store(false, Ordering::SeqCst);
        return;
    }

    for (index, screen) in found.into_iter().enumerate() {
        let app = app.clone();
        std::thread::spawn(move || outline(&app, index, screen));
    }
}

fn show(app: &AppHandle, index: usize, screen: &Screen) -> tauri::Result<()> {
    let window = window(app, index)?;
    screens::place(&window, screen.x, screen.y, screen.width, screen.height)?;
    window.emit_to(window.label(), "start", ())?;
    window.show()?;
    window.set_focus()
}

/// Looks for codes on one screen and tells its page where they are.
fn outline(app: &AppHandle, index: usize, screen: Screen) {
    let Some(image) = screens::capture(screen.id) else { return };
    let (width, height) = (image.width() as f32, image.height() as f32);
    let outlines: Vec<Outline> = scan::find_all(&image)
        .iter()
        .map(|code| Outline(code.corners.map(|p| [p.x / width, p.y / height])))
        .collect();
    let _ = app.emit_to(label(index), "codes", outlines);
}

fn close(app: &AppHandle) {
    let state = app.state::<State>();
    if !state.active.swap(false, Ordering::SeqCst) {
        return;
    }
    let mut index = 0;
    while let Some(window) = app.get_webview_window(&label(index)) {
        let _ = window.hide();
        index += 1;
    }
    let previous = state.previous.lock().unwrap().take();
    if let Some(previous) = previous {
        platform::return_to(app, previous);
    }
}

/// Reads the code at a click, given as fractions of the screen. Returns whether
/// one was found; if not, the overlay stays so the user can click again.
#[tauri::command(async)]
pub fn pick(app: AppHandle, window: WebviewWindow, x: f64, y: f64) -> bool {
    let index = window.label().strip_prefix("overlay-").and_then(|n| n.parse::<usize>().ok());
    let state = app.state::<State>();
    let Some(screen) = index.and_then(|i| state.screens.lock().unwrap().get(i).copied()) else {
        return false;
    };
    // A fresh picture, not the one used for outlines: some codes, such as
    // sign-in QR codes, change every few seconds.
    let Some(image) = screens::capture(screen.id) else { return false };
    // The page hid itself for the picture and may show again.
    let _ = window.emit_to(window.label(), "captured", ());
    let pixel = |fraction: f64, size: u32| (fraction.clamp(0.0, 1.0) * size as f64) as u32;
    let Some(code) = scan::read_at(&image, pixel(x, image.width()), pixel(y, image.height())) else {
        return false;
    };
    // The user may have cancelled while a difficult photo was being read.
    if !state.active.load(Ordering::SeqCst) {
        return false;
    }

    let copied = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(&code.text));
    close(&app);
    let spot = (screen.x + x * screen.width, screen.y + y * screen.height);
    toast::show(&app, &screen, spot, &code, copied.is_ok());
    true
}

#[tauri::command(async)]
pub fn cancel(app: AppHandle) {
    close(&app);
}

/// Follows the pointer between screens, so the crosshair and Esc work on each.
#[tauri::command(async)]
pub fn focus(app: AppHandle, window: WebviewWindow) {
    if app.state::<State>().active.load(Ordering::SeqCst) {
        let _ = window.set_focus();
    }
}

/// Stops picking when the user switches to another app.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if !matches!(event, WindowEvent::Focused(false)) || !window.label().starts_with("overlay-") {
        return;
    }
    let app = window.app_handle().clone();
    if !app.state::<State>().active.load(Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        // Focus may only be moving to the overlay on another screen.
        std::thread::sleep(Duration::from_millis(200));
        let still_ours = app
            .webview_windows()
            .iter()
            .any(|(name, w)| name.starts_with("overlay-") && w.is_focused().unwrap_or(false));
        let state = app.state::<State>();
        if !still_ours && state.active.load(Ordering::SeqCst) {
            // The user chose where to go, so do not pull them back.
            state.previous.lock().unwrap().take();
            close(&app);
        }
    });
}
