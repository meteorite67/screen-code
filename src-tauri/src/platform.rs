//! The few things that Mac and Windows do differently.

#[cfg(target_os = "macos")]
pub use mac::*;
#[cfg(not(target_os = "macos"))]
pub use other::*;

#[cfg(target_os = "macos")]
mod mac {
    use objc2_app_kit::{
        NSApplicationActivationOptions, NSRunningApplication, NSWindow, NSWindowCollectionBehavior,
        NSWorkspace,
    };
    use tauri::{AppHandle, WebviewWindow};

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
        fn CGRequestScreenCaptureAccess() -> bool;
    }

    /// The level macOS uses for screen savers: above the menu bar and the Dock.
    const ABOVE_EVERYTHING: isize = 1000;

    /// The app the user was in, remembered by its process number.
    pub struct FrontApp(i32);

    pub fn may_capture() -> bool {
        // SAFETY: takes no arguments and only reads the permission.
        unsafe { CGPreflightScreenCaptureAccess() }
    }

    /// Shows the system's own question, the first time only.
    pub fn ask_to_capture() {
        // SAFETY: takes no arguments.
        unsafe { CGRequestScreenCaptureAccess() };
    }

    pub fn open_capture_settings() {
        let page = "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";
        let _ = std::process::Command::new("open").arg(page).spawn();
    }

    pub fn front_app() -> Option<FrontApp> {
        let front = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        let pid = front.processIdentifier();
        (pid as u32 != std::process::id()).then_some(FrontApp(pid))
    }

    pub fn return_to(app: &AppHandle, front: FrontApp) {
        let _ = app.run_on_main_thread(move || {
            if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(front.0) {
                app.activateWithOptions(NSApplicationActivationOptions::empty());
            }
        });
    }

    /// Lets a window cover the menu bar and show over full-screen apps.
    pub fn float_above_everything(window: &WebviewWindow) {
        let target = window.clone();
        let _ = window.run_on_main_thread(move || {
            let Ok(pointer) = target.ns_window() else { return };
            // SAFETY: Tauri gives a valid NSWindow, and this is the main thread.
            let window = unsafe { &*pointer.cast::<NSWindow>() };
            window.setLevel(ABOVE_EVERYTHING);
            window.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::IgnoresCycle,
            );
        });
    }
}

#[cfg(not(target_os = "macos"))]
mod other {
    use tauri::{AppHandle, WebviewWindow};

    /// Windows goes back to the previous window by itself.
    pub struct FrontApp;

    pub fn may_capture() -> bool {
        true
    }
    pub fn ask_to_capture() {}
    pub fn open_capture_settings() {}
    pub fn front_app() -> Option<FrontApp> {
        None
    }
    pub fn return_to(_: &AppHandle, _: FrontApp) {}
    pub fn float_above_everything(_: &WebviewWindow) {}
}
