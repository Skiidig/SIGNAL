//! System tray: a small, always-available control surface.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::engine::{Engine, ShutdownReport};
use crate::lifecycle::WindowIntent;
use crate::state::AppState;

static PAUSE_ITEM: OnceLock<MenuItem<tauri::Wry>> = OnceLock::new();
static QUITTING: AtomicBool = AtomicBool::new(false);

/// Tray registration is enabled: `install` registers the tray at startup
/// and `available()` reports whether registration actually succeeded.
/// When it has not, lifecycle dispatch never hides the window (Launch
/// stays visible, Close quits), so a failed registration can never strand
/// the user in a headless window.
pub fn enabled() -> bool {
    true
}

pub(crate) fn available(app: &AppHandle) -> bool {
    enabled() && app.tray_by_id(crate::platform::instance::TRAY_ID).is_some()
}

pub fn install(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    if !enabled() {
        return Ok(());
    }
    let open = MenuItem::with_id(app, "open", "Open SIGNAL", true, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause", "Pause broadcasting", true, None::<&str>)?;
    let clear = MenuItem::with_id(app, "clear", "Clear SIGNAL activity", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit SIGNAL", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &pause, &clear, &quit])?;
    let _ = PAUSE_ITEM.set(pause.clone());

    let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png"))?;
    TrayIconBuilder::with_id(crate::platform::instance::TRAY_ID)
        .icon(icon)
        .tooltip("SIGNAL")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_dashboard(app),
            "pause" => {
                let state = app.state::<std::sync::Arc<AppState>>();
                if let Err(issues) = state.toggle_pause() {
                    state.log(
                        signal_core::config::LogLevel::Warn,
                        "tray",
                        &format!(
                            "pause state could not be saved ({} issue(s)); active for this run",
                            issues.len()
                        ),
                    );
                }
            }
            "clear" => {
                let state = app.state::<std::sync::Arc<AppState>>();
                if let Err(issues) = state.clear_and_pause() {
                    state.log(
                        signal_core::config::LogLevel::Warn,
                        "tray",
                        &format!(
                            "clear or pause could not be saved ({} issue(s)); active for this run",
                            issues.len()
                        ),
                    );
                }
            }
            "quit" => app
                .state::<std::sync::Arc<AppState>>()
                .handle_window(WindowIntent::Quit),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_dashboard(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

fn show_dashboard(app: &AppHandle) {
    let state = app.state::<std::sync::Arc<AppState>>();
    state.handle_window(WindowIntent::Restore);
}

/// Whether an explicit quit is in progress. The run loop uses this to tell
/// a deliberate exit apart from the last window being destroyed to the tray,
/// which must never exit the app.
pub(crate) fn is_quitting() -> bool {
    QUITTING.load(Ordering::SeqCst)
}

pub fn request_quit(app: &AppHandle) {
    if QUITTING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    let fallback = app.clone();
    let spawned = std::thread::Builder::new()
        .name("signal-shutdown".into())
        .spawn(move || {
            let report = match app.try_state::<Engine>() {
                Some(engine) => engine.shutdown(),
                None => ShutdownReport {
                    clean: true,
                    monitor_joined: true,
                    engine_joined: true,
                    clear: None,
                    elapsed_ms: 0,
                },
            };
            let summary = format!("shutdown result: {}", report.summary());
            if report.clean {
                if let Some(state) = app.try_state::<std::sync::Arc<AppState>>() {
                    state.log(signal_core::config::LogLevel::Info, "app", &summary);
                }
            } else {
                // A timed-out worker can still hold the file log lock.
                eprintln!("{summary}");
            }
            // Exit through the main thread when possible; this keeps Tauri's
            // event-loop teardown on the thread that owns it.
            let exit_handle = app.clone();
            if app.run_on_main_thread(move || exit_handle.exit(0)).is_err() {
                app.exit(0);
            }
        });
    if spawned.is_err() {
        // Last resort: no shutdown thread could be created. The join remains
        // bounded, and the process still exits rather than stranding the UI.
        if let Some(engine) = fallback.try_state::<Engine>() {
            let _ = engine.shutdown();
        }
        fallback.exit(0);
    }
}

/// Posts a tray refresh to the UI thread. Never waits for it, so the engine can
/// call this without risking a deadlock when the UI thread is joining it.
pub fn post_sync(app: &AppHandle) {
    if !enabled() {
        return;
    }
    let app = app.clone();
    let _ = app.clone().run_on_main_thread(move || sync(&app));
}

/// Keep the tray tooltip and pause label truthful. Called by the runtime on a
/// throttled cadence; cheap when nothing changed. Must run on the UI thread.
pub fn sync(app: &AppHandle) {
    if !enabled() {
        return;
    }
    let Some(state) = app.try_state::<std::sync::Arc<AppState>>() else {
        return;
    };
    let paused = state.is_paused();
    if let Some(item) = PAUSE_ITEM.get() {
        let desired = if paused {
            "Resume broadcasting"
        } else {
            "Pause broadcasting"
        };
        if item.text().unwrap_or_default() != desired {
            let _ = item.set_text(desired);
        }
    }
    if let Some(tray) = app.tray_by_id(crate::platform::instance::TRAY_ID) {
        let summary = state.tray_summary();
        let _ = tray.set_tooltip(Some(&summary));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn tray_capability_is_enabled_registration_still_reports_availability() {
        assert!(super::enabled());
    }
}
