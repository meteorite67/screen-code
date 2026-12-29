//! Screen Code: press a shortcut, click a code on the screen, and its contents
//! are on the clipboard.

mod overlay;
mod platform;
pub mod scan;
mod screens;
mod settings;
mod toast;
mod tray;

use tauri::RunEvent;

pub fn run() {
    let app = tauri::Builder::default()
        // Opening the app again shows its settings, which also helps when the
        // menu bar or tray icon is hidden.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| settings::show(app)))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .manage(overlay::State::default())
        .invoke_handler(tauri::generate_handler![
            overlay::pick,
            overlay::cancel,
            overlay::focus,
            settings::get_settings,
            settings::set_shortcut,
            settings::set_recording,
            settings::set_autostart,
            settings::allow_screen,
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            tray::create(app.handle())?;
            let ready = settings::load(app.handle());
            overlay::prepare(app.handle());
            if !ready || !platform::may_capture() {
                settings::show(app.handle());
            }
            Ok(())
        })
        .on_window_event(overlay::on_window_event)
        .build(tauri::generate_context!())
        .expect("Screen Code could not start");

    app.run(|app, event| match event {
        // Closing the settings window must not quit the app.
        RunEvent::ExitRequested { api, code: None, .. } => api.prevent_exit(),
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => settings::show(app),
        _ => {
            let _ = app;
        }
    });
}
