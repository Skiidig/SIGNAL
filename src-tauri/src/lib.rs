//! SIGNAL desktop runtime.

// A release binary that omits Tauri's `custom-protocol` feature is treated as a
// development build and loads `devUrl` (http://localhost:1420). That produces a
// window that cannot load without Vite. Fail the build instead of shipping it.
#[cfg(all(dev, not(debug_assertions)))]
compile_error!(
    "Release builds must enable tauri/custom-protocol. Use `npm run tauri -- build --no-bundle` or `cargo build --release --features tauri/custom-protocol`."
);

// The compile-time capability boundary lives in signal-core: default builds
// are mock-only, and only an explicit `--features live-discord` build may
// resolve a Live transport. These guards catch Cargo feature unification
// that desynchronizes this crate's feature from signal-core's. Launch still
// defaults to mock with `live_armed == false` (see `isolation_report` and
// `state::session_transport`); the feature alone never arms a session.
#[cfg(feature = "live-discord")]
const _: () = assert!(
    signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED,
    "live-discord must be forwarded to signal-core."
);
#[cfg(not(feature = "live-discord"))]
const _: () = assert!(
    !signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED,
    "Default builds must remain mock-only; enable live-discord explicitly."
);

mod benchmark;
mod commands;
mod config_store;
mod engine;
mod lifecycle;
mod logging;
mod monitor;
mod platform;
mod presence_transport;
mod preview_profile;
mod publication;
mod recap;
mod state;
mod tray;

use std::sync::Arc;

use tauri::{Manager, RunEvent, WindowEvent};

use crate::engine::Engine;
use crate::lifecycle::WindowIntent;
use crate::platform::instance::Claim;
use crate::preview_profile::{Profile, StorageMode, DEFAULT_PROFILE_ID};
use crate::state::{AppPaths, AppState};

/// Tauri bundle identifier. Clean since 2.1 (`com.signal.v21.preview`
/// before); the WebView2 policy guard in `preview_profile` checks both
/// spellings, and the single-instance/publisher kernel names are
/// deliberately unchanged so transition behavior stays deterministic.
const APP_IDENTIFIER: &str = "com.signal";

/// Run the offline discovery/catalog/icon benchmark and print JSON.
pub fn run_benchmark(iterations: usize, interval_ms: u64) -> Result<(), String> {
    state::AppPaths::discover()?;
    benchmark::run(iterations, interval_ms)
}

/// Print the proposed run paths without creating them or initializing Tauri.
pub fn print_isolation_report(profile_id: Option<&str>, portable: bool) -> Result<(), String> {
    let (paths, profile) = resolve_paths(profile_id, portable)?;
    let mut report = isolation_report(&paths);
    report["runtime_mode"] = if profile.is_some() {
        "reusable"
    } else {
        "disposable"
    }
    .into();
    println!(
        "{}",
        serde_json::to_string_pretty(&report).map_err(|_| "could not encode report")?
    );
    Ok(())
}

/// Pure launch-storage plan (no environment or filesystem access), so the
/// conflict rules are unit-testable deterministically:
///
/// - `--portable` + `SIGNAL_V21_DATA_ROOT` ⇒ conflict (never both).
/// - explicit profile + `SIGNAL_V21_DATA_ROOT` ⇒ conflict.
/// - explicit profile ⇒ that reusable profile (portable if `--portable`).
/// - `--portable` alone ⇒ default profile in portable storage.
/// - `SIGNAL_V21_DATA_ROOT` alone ⇒ disposable env-sandbox run.
/// - bare launch ⇒ default production profile in LocalAppData.
#[derive(Debug, PartialEq, Eq)]
enum PathResolution {
    Disposable,
    Reusable { id: String, mode: StorageMode },
}

fn plan_paths(
    profile_id: Option<&str>,
    portable: bool,
    env_data_root_present: bool,
) -> Result<PathResolution, String> {
    if portable && env_data_root_present {
        return Err(
            "Choose either --portable profile storage or SIGNAL_V21_DATA_ROOT disposable runs, not both."
                .into(),
        );
    }
    match profile_id {
        Some(id) => {
            if env_data_root_present {
                return Err(
                    "Choose either a disposable SIGNAL_V21_DATA_ROOT run or a reusable profile, not both."
                        .into(),
                );
            }
            Ok(PathResolution::Reusable {
                id: id.to_owned(),
                mode: if portable {
                    StorageMode::Portable
                } else {
                    StorageMode::LocalAppData
                },
            })
        }
        None if portable => Ok(PathResolution::Reusable {
            id: DEFAULT_PROFILE_ID.to_owned(),
            mode: StorageMode::Portable,
        }),
        None if env_data_root_present => Ok(PathResolution::Disposable),
        None => Ok(PathResolution::Reusable {
            id: DEFAULT_PROFILE_ID.to_owned(),
            mode: StorageMode::LocalAppData,
        }),
    }
}

fn resolve_paths(
    profile_id: Option<&str>,
    portable: bool,
) -> Result<(AppPaths, Option<Profile>), String> {
    let plan = plan_paths(
        profile_id,
        portable,
        std::env::var_os("SIGNAL_V21_DATA_ROOT").is_some(),
    )?;
    match plan {
        PathResolution::Disposable => AppPaths::discover().map(|paths| (paths, None)),
        PathResolution::Reusable { id, mode } => {
            let profile = Profile::resolve_with_mode(&id, mode)?;
            let mut paths = AppPaths::from_root(profile.root().to_owned());
            paths.data_root_mode = mode.as_str();
            Ok((paths, Some(profile)))
        }
    }
}

/// Build the isolation report. `capability_transport` is what the build may
/// resolve a live request to; it is deliberately separate from the launch
/// transport, which is always `mock` until the owner arms this session.
fn isolation_report(paths: &state::AppPaths) -> serde_json::Value {
    serde_json::json!({
        "product": "SIGNAL",
        "version": env!("CARGO_PKG_VERSION"),
        "identifier": APP_IDENTIFIER,
        "data_root_mode": paths.data_root_mode,
        "config_file": paths.config_file,
        "log_dir": paths.log_dir,
        "bridge_dir": paths.bridge_dir,
        "webview_dir": paths.webview_dir,
        "single_instance_mutex": platform::instance::MUTEX_NAME_TEXT,
        "single_instance_event": platform::instance::EVENT_NAME_TEXT,
        "publisher_lease_mutex": platform::instance::PUBLISHER_LEASE_MUTEX_NAME_TEXT,
        "tray_id": platform::instance::TRAY_ID,
        "tray_enabled": tray::enabled(),
        "startup_value_name": platform::startup::RESERVED_VALUE_NAME,
        "startup_changes_allowed": platform::startup::changes_allowed(),
        "live_publication_available": signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED,
        "publication_scope": signal_core::capabilities::PUBLICATION_SCOPE,
        "capability_transport": match signal_core::capabilities::effective_transport(
            signal_core::config::TransportMode::Live
        ) {
            signal_core::config::TransportMode::Live => "live",
            signal_core::config::TransportMode::Mock => "mock",
        },
        "default_session_transport": "mock",
        "live_activation_required": true,
        "live_armed_by_launch": false,
    })
}

pub fn run(profile_id: Option<&str>, portable: bool) {
    let context = tauri::generate_context!();
    let config = context.config();
    if config.identifier != APP_IDENTIFIER
        || !matches!(config.app.windows.as_slice(), [window] if window.label == "main" && !window.create)
    {
        eprintln!("SIGNAL could not start: the SIGNAL window contract is missing.");
        return;
    }

    let (paths, profile) = match resolve_paths(profile_id, portable) {
        Ok(resolved) => resolved,
        Err(error) => {
            eprintln!("SIGNAL could not start: {error}");
            return;
        }
    };
    let guard = match platform::instance::claim() {
        Claim::Primary(guard) => Arc::new(guard),
        Claim::Secondary => return,
    };
    // Held by this function until app.run has returned, including during
    // setup failure, window teardown and the engine's final worker joins.
    let _profile_lease = match profile.as_ref().map_or_else(
        || paths.create().map(|()| None),
        |profile| profile.acquire().map(Some),
    ) {
        Ok(lease) => lease,
        Err(error) => {
            eprintln!("SIGNAL could not start: {error}");
            return;
        }
    };
    // Cross-version publisher lease, acquired after the instance claim
    // and held (like the profile lease) until `app.run` returns. Held by
    // another publisher only withholds live arming; the preview still runs.
    let publisher_lease = {
        use crate::lifecycle::{PublisherLease as _, PublisherLeaseOutcome};
        let mut adapter = platform::instance::WindowsPublisherLease;
        match adapter.try_acquire() {
            PublisherLeaseOutcome::Acquired(guard) => Some(guard),
            PublisherLeaseOutcome::HeldByOther => None,
        }
    };
    let publisher_lease_held = publisher_lease.is_some();
    let reusable = profile.is_some();
    let profile_id = profile.as_ref().map(|profile| profile.id().to_owned());

    let builder = tauri::Builder::default()
        .setup(move |app| {
            if reusable {
                preview_profile::verify_webview_policy()?;
                // The lease holds all primary directories against renames.
                preview_profile::pin_directory(&paths.webview_dir)?;
            }
            let handle = app.handle().clone();
            let state = AppState::bootstrap(handle.clone(), paths.clone())?;
            app.manage(state.clone());
            app.manage(guard.clone());
            if let Some(lease_guard) = publisher_lease {
                app.manage(Arc::new(lease_guard));
            }
            state.note_profile_id(profile_id);
            state.note_publisher_lease(publisher_lease_held);
            let window = app
                .config()
                .app
                .windows
                .iter()
                .find(|window| window.label == "main")
                .ok_or("Missing V2.1 main window configuration.")?;
            tauri::WebviewWindowBuilder::from_config(app, window)?
                .data_directory(paths.webview_dir.clone())
                .build()?;
            guard.start_waiter(handle.clone());
            let engine = Engine::start(state.clone())?;
            app.manage(engine);
            // Tray registration failure is non-fatal: `available()` stays
            // false, so Launch remains visible and Close quits instead of
            // hiding into an unreachable window.
            if let Err(error) = tray::install(app) {
                state.log(
                    signal_core::config::LogLevel::Warn,
                    "tray",
                    &format!(
                        "system tray unavailable ({error}); dashboard stays visible and closing quits"
                    ),
                );
            }
            state.update_dashboard(|dashboard| {
                dashboard.environment.tray_available = tray::available(&handle);
            });
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.center();
            }
            state.handle_window(WindowIntent::Launch);
            tray::sync(&handle);
            // Sleep/resume and session-end listener. Failure is non-fatal:
            // the monitor's elapsed-gap detection remains as the resume
            // fallback, so presence still recovers after sleep.
            if !crate::platform::power::install(handle.clone(), state.clone()) {
                state.log(
                    signal_core::config::LogLevel::Warn,
                    "power",
                    "sleep/resume listener unavailable; resume detection falls back to the monitor",
                );
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                let state = app.state::<Arc<AppState>>();
                api.prevent_close();
                state.handle_window(WindowIntent::Close);
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_dashboard_state,
            commands::get_activity_recap,
            commands::clear_activity_recap,
            commands::update_config,
            commands::set_approved_app_automation,
            commands::set_background_preview,
            commands::set_automatic_exclusion,
            commands::set_selection_mode,
            commands::pin_profile,
            commands::set_profile_enabled,
            commands::set_profile_priority,
            commands::move_profile_priority,
            commands::mute_observed_app,
            commands::unmute_observed_app,
            commands::upsert_custom_profile,
            commands::delete_custom_profile,
            commands::upsert_universal_app,
            commands::delete_universal_app,
            commands::complete_onboarding,
            commands::list_installed_apps,
            commands::get_app_icon,
            commands::sanitize_activity_preview,
            commands::activate_live_publication,
            commands::grant_live_consent,
            commands::revoke_live_consent,
            commands::set_bridge_enabled,
            commands::pause_broadcasting,
            commands::resume_broadcasting,
            commands::clear_activity,
            commands::reconnect_discord,
            commands::set_startup_enabled,
            commands::get_logs,
            commands::check_for_updates,
            commands::open_discord_portal,
            commands::open_bridge_folder,
            commands::open_log_folder,
            commands::quit_app,
        ]);

    let app = match builder.build(context) {
        Ok(app) => app,
        Err(error) => {
            eprintln!("SIGNAL could not start: {error}");
            return;
        }
    };

    app.run(|app_handle, event| match event {
        RunEvent::ExitRequested { api, .. } => {
            // Destroying the last window (close-to-tray) must not exit the
            // tray app. Only an explicit quit — which sets the tray quitting
            // flag before its shutdown thread calls exit — is allowed out.
            if !tray::is_quitting() {
                api.prevent_exit();
            }
        }
        RunEvent::Exit => {
            // Safety net for exits that did not go through `request_quit`.
            // `Engine::shutdown` is idempotent and records the outcome once.
            if let Some(engine) = app_handle.try_state::<Engine>() {
                let _ = engine.shutdown();
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::{isolation_report, plan_paths, PathResolution};
    use crate::preview_profile::StorageMode;
    use crate::state::AppPaths;
    use std::path::{Path, PathBuf};

    #[test]
    fn launch_plan_bare_defaults_to_daily_localappdata() {
        assert_eq!(
            plan_paths(None, false, false),
            Ok(PathResolution::Reusable {
                id: "daily".to_owned(),
                mode: StorageMode::LocalAppData,
            })
        );
        assert_eq!(
            plan_paths(None, false, true),
            Ok(PathResolution::Disposable)
        );
        assert_eq!(
            plan_paths(None, true, false),
            Ok(PathResolution::Reusable {
                id: "daily".to_owned(),
                mode: StorageMode::Portable,
            })
        );
        assert_eq!(
            plan_paths(Some("daily"), false, false),
            Ok(PathResolution::Reusable {
                id: "daily".to_owned(),
                mode: StorageMode::LocalAppData,
            })
        );
        assert_eq!(
            plan_paths(Some("daily"), true, false),
            Ok(PathResolution::Reusable {
                id: "daily".to_owned(),
                mode: StorageMode::Portable,
            })
        );
    }

    #[test]
    fn launch_plan_rejects_portable_and_explicit_profile_env_conflicts() {
        assert!(plan_paths(None, true, true).is_err());
        assert!(plan_paths(Some("daily"), true, true).is_err());
        assert!(plan_paths(Some("daily"), false, true).is_err());
    }

    fn test_paths() -> AppPaths {
        AppPaths::from_root(PathBuf::from(r"C:\signal-test"))
    }

    #[test]
    fn isolation_report_separates_capability_from_launch_transport() {
        let report = isolation_report(&test_paths());
        let expected_capability = if signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED {
            "live"
        } else {
            "mock"
        };
        assert_eq!(report["capability_transport"], expected_capability);
        assert_eq!(report["default_session_transport"], "mock");
        assert_eq!(report["live_activation_required"], true);
        assert_eq!(report["live_armed_by_launch"], false);
        assert_eq!(report["tray_enabled"], true);
        assert_eq!(report["product"], "SIGNAL");
        assert_eq!(report["data_root_mode"], "localappdata");
        // The reserved HKCU value name intentionally stays the legacy
        // spelling: V1 owns plain `SIGNAL` (asserted below).
        assert_eq!(report["startup_value_name"], "SIGNAL V2.1 Preview");
        assert_eq!(
            report["startup_changes_allowed"],
            crate::platform::startup::changes_allowed()
        );
        // The startup registry adapter is available in every build; the
        // per-run gate is the reusable LocalAppData profile check in
        // AppState, not the live-Discord compile feature.
        assert_eq!(report["startup_changes_allowed"], true);
        assert_ne!(report["startup_value_name"], "SIGNAL");
        assert!(
            report.get("effective_transport").is_none(),
            "the report must not claim an effective session transport"
        );
    }

    #[test]
    fn isolation_report_release_frontend_uses_a_directory_not_a_drive_url() {
        use tauri::utils::config::FrontendDist;

        let absolute = serde_json::json!(r"D:\Fixture\build\frontend");
        let relative = serde_json::json!("../../../build/frontend-004");
        let old: FrontendDist = serde_json::from_value(absolute).unwrap();
        let new: FrontendDist = serde_json::from_value(relative).unwrap();
        assert!(matches!(old, FrontendDist::Url(_)));
        assert!(
            matches!(new, FrontendDist::Directory(path) if path.as_path() == Path::new("../../../build/frontend-004"))
        );
    }
}
