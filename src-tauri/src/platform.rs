//! The few things that Mac and Windows do differently.

#[cfg(target_os = "macos")]
pub use mac::*;
#[cfg(windows)]
pub use win::*;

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

#[cfg(windows)]
mod win {
    use tauri::{AppHandle, WebviewWindow};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
    };

    /// The window the user was in, as a number so it can move between threads.
    pub struct FrontApp(isize);

    pub fn may_capture() -> bool {
        true
    }
    pub fn ask_to_capture() {}
    pub fn open_capture_settings() {}

    pub fn front_app() -> Option<FrontApp> {
        let mut process = 0;
        // SAFETY: a null or stale window is allowed, and gives process 0.
        let window = unsafe {
            let window = GetForegroundWindow();
            GetWindowThreadProcessId(window, &mut process);
            window
        };
        (process != 0 && process != std::process::id()).then_some(FrontApp(window as isize))
    }

    pub fn return_to(_: &AppHandle, front: FrontApp) {
        // SAFETY: does nothing if the window has closed since.
        unsafe { SetForegroundWindow(front.0 as _) };
    }

    pub fn float_above_everything(_: &WebviewWindow) {}
}
