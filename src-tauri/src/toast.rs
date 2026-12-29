//! The small note that says what was copied. It never takes focus or clicks.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::scan::{Code, Source};
use crate::screens::{self, Screen};
use crate::platform;

const LABEL: &str = "toast";
const WIDTH: f64 = 360.0;
const HEIGHT: f64 = 84.0;
const VISIBLE_FOR: Duration = Duration::from_millis(2200);
/// Longer when there is something to check.
const CHECK_VISIBLE_FOR: Duration = Duration::from_millis(5000);

/// Counts notes, so an old timer cannot hide a newer one.
static LATEST: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Serialize)]
struct Note<'a> {
    text: String,
    format: &'a str,
    source: Source,
    copied: bool,
}

pub fn prepare(app: &AppHandle) {
    if let Err(error) = window(app) {
        eprintln!("could not prepare the note: {error}");
    }
}

fn window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(LABEL) {
        return Ok(window);
    }
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("toast.html".into()))
        .title("Screen Code")
        .inner_size(WIDTH, HEIGHT)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build()?;
    window.set_ignore_cursor_events(true)?;
    platform::float_above_everything(&window);
    Ok(window)
}

/// Shows the note just below `spot`, kept inside the screen.
pub fn show(app: &AppHandle, screen: &Screen, spot: (f64, f64), code: &Code, copied: bool) {
    let result = window(app).and_then(|window| {
        let (width, height) = (WIDTH * screen.unit, HEIGHT * screen.unit);
        let gap = 18.0 * screen.unit;
        let x = (spot.0 - width / 2.0).clamp(screen.x, screen.x + screen.width - width);
        let below = spot.1 + gap;
        let fits = below + height <= screen.y + screen.height;
        let y = if fits { below } else { spot.1 - gap - height };
        screens::place(&window, x, y, width, height)?;
        // The page only has room for the start of a long text.
        let text = code.text.chars().take(200).collect();
        window.emit_to(LABEL, "note", Note { text, format: &code.format, source: code.source, copied })?;
        window.show()
    });
    if let Err(error) = result {
        eprintln!("could not show the note: {error}");
        return;
    }

    let mine = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    let time = if code.source == Source::PrintedText { CHECK_VISIBLE_FOR } else { VISIBLE_FOR };
    std::thread::spawn(move || {
        std::thread::sleep(time);
        if LATEST.load(Ordering::SeqCst) == mine {
            hide(&app);
        }
    });
}

pub fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}
