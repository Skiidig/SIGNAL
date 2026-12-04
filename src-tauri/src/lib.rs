//! SIGNAL desktop runtime.

mod commands;
mod config_store;
mod engine;
mod logging;
mod monitor;
mod platform;
mod presence_transport;
mod publication;
mod state;
mod tray;

use std::sync::Arc;

use tauri::{Manager, RunEvent, WindowEvent};

use crate::engine::Engine;
use crate::platform::instance::Claim;
use crate::state::AppState;

pub fn run() {
    let guard = match platform::instance::claim() {
        Claim::Primary(guard) => Arc::new(guard),
        Claim::Secondary => return,
    };

    let builder = tauri::Builder::default()
        .setup(move |app| {
            let handle = app.handle().clone();
            let state = AppState::bootstrap(handle.clone())?;
            app.manage(state.clone());
            app.manage(guard.clone());
            guard.start_waiter(handle.clone());
            let engine = Engine::start(handle.clone(), state.clone())?;
            app.manage(engine);
            tray::install(app)?;
            let start_minimized = state.config().tray.start_minimized;
            if !start_minimized {
                state.show_window();
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.center();
                }
            }
            tray::sync(&handle);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                let state = app.state::<Arc<AppState>>();
                api.prevent_close();
                if state.config().tray.close_to_tray {
                    state.hide_window();
                } else {
                    tray::request_quit(app);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_dashboard_state,
            commands::update_config,
            commands::set_selection_mode,
            commands::pin_profile,
            commands::set_profile_enabled,
            commands::set_profile_priority,
            commands::upsert_custom_profile,
            commands::delete_custom_profile,
            commands::set_bridge_enabled,
            commands::pause_broadcasting,
            commands::resume_broadcasting,
            commands::clear_activity,
            commands::reconnect_discord,
            commands::set_startup_enabled,
            commands::get_logs,
            commands::open_discord_portal,
            commands::open_bridge_folder,
            commands::open_log_folder,
            commands::show_window,
            commands::quit_app,
        ]);

    let app = match builder.build(tauri::generate_context!()) {
        Ok(app) => app,
        Err(error) => {
            eprintln!("SIGNAL could not start: {error}");
            return;
        }
    };

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            // Safety net for exits that did not go through `request_quit`.
            // `Engine::shutdown` is idempotent and records the outcome once.
            if let Some(engine) = app_handle.try_state::<Engine>() {
                let _ = engine.shutdown();
            }
        }
    });
}
