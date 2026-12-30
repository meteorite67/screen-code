//! The see-through layer that covers every screen while the user picks a code.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use image::RgbaImage;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Window, WindowEvent};

use crate::scan::{self, Code, Rectangle, Stop};
use crate::screens::{self, Screen};
use crate::{platform, settings, toast};

#[derive(Default)]
pub struct State {
    active: AtomicBool,
    /// How many times picking has started, so that work left over from an
    /// earlier time knows that it is out of date.
    session: AtomicUsize,
    screens: Mutex<Vec<Screen>>,
    previous: Mutex<Option<platform::FrontApp>>,
    /// Ends the search for the last click. None if no search is running.
    search: Mutex<Option<Arc<Stop>>>,
}

/// A code, or what looks like one, for the page to outline. The corners are
/// fractions of the screen, so the page need not know about pixels.
#[derive(Clone, Serialize)]
struct Outline {
    corners: [[f32; 2]; 4],
    read: bool,
}

/// How a search ended.
#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Answer {
    Found,
    Nothing,
    /// Another click or Esc came before there was an answer.
    Dropped,
}

/// A spot as fractions of the screen, across and down.
type Spot = (f64, f64);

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
    let session = state.session.fetch_add(1, Ordering::SeqCst) + 1;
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
        std::thread::spawn(move || outline(&app, index, screen, session));
    }
}

fn show(app: &AppHandle, index: usize, screen: &Screen) -> tauri::Result<()> {
    let window = window(app, index)?;
    screens::place(&window, screen.x, screen.y, screen.width, screen.height)?;
    window.emit_to(window.label(), "start", ())?;
    window.show()?;
    window.set_focus()
}

/// Looks for codes on one screen, for as long as the user is picking, and keeps
/// its page informed.
fn outline(app: &AppHandle, index: usize, screen: Screen, session: usize) {
    let Some(image) = screens::capture(screen.id) else { return };
    let (width, height) = (image.width() as f32, image.height() as f32);
    let state = app.state::<State>();
    let go_on = || {
        // A click comes first, and has the whole computer to itself.
        while state.search.lock().unwrap().is_some() {
            std::thread::sleep(Duration::from_millis(20));
        }
        state.active.load(Ordering::SeqCst) && state.session.load(Ordering::SeqCst) == session
    };
    scan::point_out(&image, go_on, |found| {
        let outlines: Vec<Outline> = found
            .iter()
            .map(|code| Outline { corners: code.corners.map(|p| [p.x / width, p.y / height]), read: code.read })
            .collect();
        if go_on() {
            let _ = app.emit_to(label(index), "codes", outlines);
        }
    });
}

fn close(app: &AppHandle) {
    let state = app.state::<State>();
    if !state.active.swap(false, Ordering::SeqCst) {
        return;
    }
    if let Some(search) = state.search.lock().unwrap().take() {
        search.now();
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

/// Reads the code at a click, or in a box if there is a `to`. If there is none,
/// the overlay stays so that the user can try again. The page numbers its clicks.
#[tauri::command(async)]
pub fn pick(app: AppHandle, window: WebviewWindow, click: u32, from: Spot, to: Option<Spot>) -> Answer {
    let index = window.label().strip_prefix("overlay-").and_then(|n| n.parse::<usize>().ok());
    let state = app.state::<State>();
    let Some(screen) = index.and_then(|i| state.screens.lock().unwrap().get(i).copied()) else {
        return Answer::Nothing;
    };
    // This click is what the user wants now, so an earlier one is dropped.
    let stop = Arc::new(Stop::default());
    if let Some(earlier) = state.search.lock().unwrap().replace(stop.clone()) {
        earlier.now();
    }
    // A fresh picture, not the one used for outlines: some codes, such as
    // sign-in QR codes, change every few seconds.
    let image = screens::capture(screen.id);
    // The page hid itself for the picture and may show again.
    let _ = window.emit_to(window.label(), "captured", click);
    let code = image.and_then(|image| read(&image, from, to, &stop));

    let mut search = state.search.lock().unwrap();
    if !search.as_ref().is_some_and(|last| Arc::ptr_eq(last, &stop)) {
        return Answer::Dropped;
    }
    *search = None;
    drop(search);
    let Some(code) = code else { return Answer::Nothing };
    if !state.active.load(Ordering::SeqCst) {
        return Answer::Dropped;
    }

    let copied = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(&code.text));
    close(&app);
    let to = to.unwrap_or(from);
    let middle = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
    let spot = (screen.x + middle.0 * screen.width, screen.y + middle.1 * screen.height);
    toast::show(&app, &screen, spot, &code, copied.is_ok());
    Answer::Found
}

fn read(image: &RgbaImage, from: Spot, to: Option<Spot>, stop: &Stop) -> Option<Code> {
    let pixel = |fraction: f64, size: u32| (fraction.clamp(0.0, 1.0) * size as f64) as u32;
    let on_picture = |spot: Spot| (pixel(spot.0, image.width()), pixel(spot.1, image.height()));
    let (x, y) = on_picture(from);
    let Some((right, bottom)) = to.map(on_picture) else {
        return scan::read_at_until(image, x, y, stop);
    };
    let area = Rectangle { left: x.min(right), top: y.min(bottom), right: x.max(right), bottom: y.max(bottom) };
    scan::read_in(image, area, stop)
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
