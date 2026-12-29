//! The connected screens: where they are, and taking a picture of one.

use std::time::Duration;

use image::RgbaImage;
use tauri::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize, WebviewWindow};
use xcap::Monitor;

/// A connected screen. Positions and sizes are in the system's own units:
/// points on a Mac, pixels on Windows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub id: u32,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// How many system units make one point on a page.
    pub unit: f64,
}

pub fn all() -> Vec<Screen> {
    Monitor::all().unwrap_or_default().iter().filter_map(|m| describe(m).ok()).collect()
}

fn describe(monitor: &Monitor) -> Result<Screen, xcap::XCapError> {
    Ok(Screen {
        id: monitor.id()?,
        x: monitor.x()?.into(),
        y: monitor.y()?.into(),
        width: monitor.width()?.into(),
        height: monitor.height()?.into(),
        unit: if cfg!(target_os = "macos") { 1.0 } else { monitor.scale_factor()?.into() },
    })
}

pub fn capture(id: u32) -> Option<RgbaImage> {
    let monitors = Monitor::all().ok()?;
    let monitor = monitors.iter().find(|m| m.id().is_ok_and(|found| found == id))?;
    // The system sometimes refuses once, for instance while windows change.
    for _ in 0..3 {
        match monitor.capture_image() {
            Ok(image) => return Some(image),
            Err(error) => eprintln!("could not take a picture of the screen: {error}"),
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

/// Moves a window to a spot given in system units.
pub fn place(window: &WebviewWindow, x: f64, y: f64, width: f64, height: f64) -> tauri::Result<()> {
    if cfg!(target_os = "macos") {
        window.set_size(LogicalSize::new(width, height))?;
        window.set_position(LogicalPosition::new(x, y))
    } else {
        let position = PhysicalPosition::new(x as i32, y as i32);
        window.set_position(position)?;
        window.set_size(PhysicalSize::new(width as u32, height as u32))?;
        // Moving to a screen with another zoom level can resize the window, and
        // resizing can nudge it, so settle both once it is there.
        window.set_position(position)?;
        window.set_size(PhysicalSize::new(width as u32, height as u32))
    }
}
