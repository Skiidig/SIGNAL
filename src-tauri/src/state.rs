//! Shared application state. Commands read snapshots; the engine writes them.
//! All mutations are typed and every command validates before persisting.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc::Sender, Arc, Mutex, OnceLock};

use serde::Serialize;
use signal_core::activity::PresenceSnapshot;
use signal_core::config::{Config, ConfigIssue, DurableConsent, LogLevel, TransportMode};
use signal_core::discord::publisher::ClearCause;
use signal_core::discovery::DiscoverySnapshot;
use signal_core::identity::AppSource;
use signal_core::model::{
    CapabilityLevel, ConnectionState, DetectedApp, DynamicNameStatus, SelectionMode,
    SelectionSource,
};
use signal_core::registry::{Registry, ResolvedProfile};
use tauri::{AppHandle, Emitter, Manager};

use crate::config_store;
use crate::lifecycle::{self, DesktopWindow, WindowIntent};
use crate::logging::{now_ms, LogEntry, LogStore};
use crate::platform;
use crate::publication::PublicationGate;

pub const STATE_EVENT: &str = "signal:state";

pub(crate) const STARTUP_DISABLED: &str =
    "Startup registration requires a reusable LocalAppData profile.";

#[derive(Clone, Debug)]
pub enum EngineMsg {
    /// A new policy revision is effective. The engine reads the authoritative
    /// configuration from `AppState` rather than trusting a queued snapshot.
    ConfigChanged,
    Discovery {
        generation: u64,
        sequence: u64,
        snapshot: DiscoverySnapshot,
    },
    Reconnect,
    /// The system is suspending. Publication ticks pause until resume so
    /// retry loops do not churn against a freezing session.
    Suspended,
    /// The system resumed from sleep. The publisher connection is reset
    /// immediately (stale backoff bypassed); the fresh discovery snapshot
    /// for the advanced generation then rebuilds current activity.
    PowerResume,
    ClearNow {
        cause: ClearCause,
        /// When the owner registered the request, used to correlate the
        /// acknowledgement with this exact click/action.
        requested_at: i64,
        /// Monotonic token. Resume or a newer clear invalidates a queued
        /// ClearNow so it cannot clear a presence the user has resumed.
        token: u64,
    },
    /// Durable live consent was revoked. The engine clears on the still-live
    /// transport first; the following disarm commit then clamps to Mock.
    /// FIFO ordering of the engine channel preserves that sequence.
    RevokeConsent,
    Shutdown,
}

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub config_file: PathBuf,
    pub log_dir: PathBuf,
    pub bridge_dir: PathBuf,
    pub webview_dir: PathBuf,
    pub recap_file: PathBuf,
    /// Storage family that produced these paths: `localappdata` (default
    /// reusable profiles), `portable` (`--portable`), or `env-sandbox`
    /// (disposable `SIGNAL_V21_DATA_ROOT` runs). Surfaced in the
    /// `--isolation-report` as `data_root_mode`.
    pub data_root_mode: &'static str,
    root: PathBuf,
}

impl AppPaths {
    /// Resolve a fresh disposable run without writing. Disposable runs live
    /// under `%LOCALAPPDATA%\SIGNAL\runs\run-<id>`, beside (never inside)
    /// the reusable `profiles\` tree and the legacy top-level folders.
    pub fn discover() -> Result<Self, String> {
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::GetDriveTypeW;
        use windows::Win32::System::WindowsProgramming::DRIVE_FIXED;

        let requested = std::env::var("SIGNAL_V21_DATA_ROOT").map_err(|_| {
            "Set SIGNAL_V21_DATA_ROOT to a fresh disposable SIGNAL run.".to_string()
        })?;
        // WebView2 can override an explicitly supplied user-data folder.
        if std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_some() {
            return Err("A WebView2 user-data folder override is present.".into());
        }
        let runs_root = preview_paths::default_runs_root()?;
        let requested_for_drive = requested.clone();
        let root = preview_paths::validate(
            &requested,
            &runs_root,
            move || {
                // The volume that matters is the requested run's own drive.
                let bytes = requested_for_drive.as_bytes();
                if bytes.len() < 2 || bytes[1] != b':' || !bytes[0].is_ascii_alphabetic() {
                    return false;
                }
                let wide: Vec<u16> = format!("{}\\", &requested_for_drive[..2])
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                // SAFETY: The drive string is terminated and lives for the call.
                unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) == DRIVE_FIXED }
            },
            Self::verify_directory,
            |path| match std::fs::symlink_metadata(path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                _ => Err("The SIGNAL run root must be unused."),
            },
        )?;
        let mut paths = Self::from_root(root);
        paths.data_root_mode = "env-sandbox";
        Ok(paths)
    }

    pub(crate) fn from_root(root: PathBuf) -> Self {
        Self {
            config_file: root.join("config").join("config.json"),
            log_dir: root.join("logs"),
            bridge_dir: root.join("bridge"),
            webview_dir: root.join("webview"),
            recap_file: root.join("data").join("activity-recap.json"),
            data_root_mode: "localappdata",
            root,
        }
    }

    fn verify_directory(path: &std::path::Path) -> Result<(), &'static str> {
        use std::os::windows::fs::MetadataExt;
        // Includes Windows junctions and other reparse points, not just symlinks.
        const REPARSE_POINT: u32 = 0x400;
        let metadata = std::fs::symlink_metadata(path)
            .map_err(|_| "The disposable run storage must be provisioned before launch.")?;
        if !metadata.is_dir() || metadata.file_attributes() & REPARSE_POINT != 0 {
            return Err("A disposable run component is not an ordinary directory.");
        }
        let canonical =
            std::fs::canonicalize(path).map_err(|_| "Could not resolve the disposable run.")?;
        if !preview_paths::matches_canonical(path, &canonical) {
            return Err("The disposable run resolves outside its approved drive path.");
        }
        Ok(())
    }

    /// Reserve the run with exclusive directory creation. Each child is new
    /// and rechecked before handing its path to the app or WebView.
    pub fn create(&self) -> Result<(), String> {
        preview_paths::verify_parent_chain(&self.root, Self::verify_directory)?;
        std::fs::create_dir(&self.root)
            .map_err(|_| "Could not reserve a new SIGNAL run directory.".to_string())?;
        Self::verify_directory(&self.root)?;
        for name in crate::preview_profile::DIRECTORIES {
            let path = self.root.join(name);
            std::fs::create_dir(&path)
                .map_err(|_| "Could not create a SIGNAL run subdirectory.".to_string())?;
            Self::verify_directory(&path)?;
        }
        Ok(())
    }

    pub fn bridge_file(&self, profile_id: &str) -> PathBuf {
        self.bridge_dir.join(format!("{profile_id}.json"))
    }
}

// BEGIN SYNTHETIC PREVIEW PATH POLICY
mod preview_paths {
    use std::path::{Path, PathBuf};

    /// Disposable runs root: `%LOCALAPPDATA%\SIGNAL\runs`. The runs tree is
    /// a sibling of `profiles\` (and of the legacy top-level `bridge\` /
    /// `logs\` folders), so disposable and reusable storage never collide.
    pub(super) fn default_runs_root() -> Result<PathBuf, String> {
        let base = std::env::var_os("LOCALAPPDATA").filter(|value| !value.is_empty());
        let base = base.ok_or("LOCALAPPDATA is not set; cannot locate SIGNAL run storage.")?;
        Ok(PathBuf::from(base).join("SIGNAL").join("runs"))
    }

    pub(super) fn validate(
        requested: &str,
        runs_root: &Path,
        fixed_volume: impl FnOnce() -> bool,
        verify_directory: impl FnMut(&Path) -> Result<(), &'static str>,
        verify_unused: impl FnOnce(&Path) -> Result<(), &'static str>,
    ) -> Result<PathBuf, &'static str> {
        let requested = requested.replace('/', "\\");
        let runs_root_str = format!(
            "{}\\",
            runs_root
                .display()
                .to_string()
                .replace('/', "\\")
                .trim_end_matches('\\')
        );
        // DOS paths are case-insensitive; compare the prefix ASCII-wise but
        // rebuild the accepted root from `runs_root`'s own casing.
        let under_runs = requested.len() >= runs_root_str.len()
            && requested.as_bytes()[..runs_root_str.len()]
                .eq_ignore_ascii_case(runs_root_str.as_bytes());
        let id = if under_runs {
            requested[runs_root_str.len()..]
                .strip_prefix("run-")
                .filter(|id| {
                    (1..=48).contains(&id.len())
                        && id.bytes().all(|ch| {
                            ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == b'-'
                        })
                })
        } else {
            None
        }
        .ok_or("Use an absolute SIGNAL disposable run path under %LOCALAPPDATA%\\SIGNAL\\runs with a run- identifier.")?;
        let root = PathBuf::from(format!("{runs_root_str}run-{id}"));
        if !fixed_volume() {
            return Err("Disposable SIGNAL runs require a local fixed volume.");
        }
        verify_parent_chain(&root, verify_directory)?;
        verify_unused(&root)?;
        Ok(root)
    }

    pub(super) fn verify_parent_chain(
        root: &Path,
        mut verify_directory: impl FnMut(&Path) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        let parents: Vec<_> = root.ancestors().skip(1).collect();
        for component in parents.into_iter().rev() {
            verify_directory(component)?;
        }
        Ok(())
    }

    pub(super) fn matches_canonical(expected: &Path, actual: &Path) -> bool {
        // Compare canonical identity with the original fixed DOS path. A
        // redirected drive letter, mount or junction must not be accepted.
        actual.as_os_str() == format!(r"\\?\{}", expected.display()).as_str()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn runs_root() -> PathBuf {
            PathBuf::from(r"C:\Users\Test\AppData\Local\SIGNAL\runs")
        }

        const RUN: &str = r"C:\Users\Test\AppData\Local\SIGNAL\runs\run-example";

        #[test]
        fn rejects_protected_and_ambiguous_paths_before_probes() {
            for path in [
                "run-example",
                r"C:\Users\Test\AppData\Roaming\SIGNAL",
                r"C:\Users\Test\AppData\Local\SIGNAL V2.1 Preview\config",
                r"C:\Users\Test\AppData\Local\SIGNAL\profiles\profile-daily",
                r"D:\GitHub\SIGNAL\Development\Active\target",
                r"D:\GitHub\SIGNAL\Development\V2-BUILD\run-example",
                r"D:\GitHub\SIGNAL\Development\V21-Sandbox\runs\run-example",
                r"\\server\share\SIGNAL\runs\run-example",
                r"\\?\C:\Users\Test\AppData\Local\SIGNAL\runs\run-example",
                r"C:\Users\Test\AppData\Local\SIGNAL\runs",
                r"C:\Users\Test\AppData\Local\SIGNAL\runs\..\run-example",
                r"C:\Users\Test\AppData\Local\SIGNAL\runs\run-example:stream",
                r"C:\Users\Test\AppData\Local\SIGNAL\runs\run-example.",
                r"C:\Users\Test\AppData\Local\SIGNAL\runs\run-example\child",
            ] {
                assert!(
                    validate(
                        path,
                        &runs_root(),
                        || panic!("volume probe"),
                        |_| panic!("directory probe"),
                        |_| panic!("run probe")
                    )
                    .is_err(),
                    "{path}"
                );
            }
        }

        #[test]
        fn rejects_nonfixed_volume_before_directory_probe() {
            assert!(validate(
                RUN,
                &runs_root(),
                || false,
                |_| panic!("directory probe"),
                |_| panic!("run probe")
            )
            .is_err());
        }

        #[test]
        fn stops_at_reparse_ancestor_before_checking_descendants() {
            let mut visited = Vec::new();
            let result = validate(
                RUN,
                &runs_root(),
                || true,
                |path| {
                    visited.push(path.to_path_buf());
                    if path.ends_with("SIGNAL") {
                        Err("synthetic junction")
                    } else {
                        Ok(())
                    }
                },
                |_| panic!("run probe"),
            );
            assert_eq!(result, Err("synthetic junction"));
            assert!(visited[0].parent().is_none());
            assert!(visited.last().unwrap().ends_with("SIGNAL"));
        }

        #[test]
        fn accepts_only_a_new_run_under_the_verified_parent() {
            let mut visited = Vec::new();
            let result = validate(
                RUN,
                &runs_root(),
                || true,
                |path| {
                    visited.push(path.to_path_buf());
                    Ok(())
                },
                |path| {
                    assert_eq!(path, Path::new(RUN));
                    Ok(())
                },
            );
            assert_eq!(result.unwrap(), Path::new(RUN));
            assert_eq!(visited.last().unwrap(), Path::new(RUN).parent().unwrap());
            assert_eq!(
                validate(RUN, &runs_root(), || true, |_| Ok(()), |_| Err("in use")),
                Err("in use")
            );
        }

        #[test]
        fn requires_physical_drive_and_path_to_match_the_runs_root() {
            let expected = runs_root();
            assert!(matches_canonical(
                &expected,
                Path::new(r"\\?\C:\Users\Test\AppData\Local\SIGNAL\runs")
            ));
            assert!(!matches_canonical(
                &expected,
                Path::new(r"\\?\C:\Protected\runs")
            ));
            assert!(!matches_canonical(
                &expected,
                Path::new(r"\\?\D:\Protected\runs")
            ));
        }
    }
}
// END SYNTHETIC PREVIEW PATH POLICY

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionInfo {
    pub state: ConnectionState,
    pub mode: TransportMode,
    pub app_id_configured: bool,
    pub connected_app_id: Option<String>,
    pub last_error: Option<String>,
    pub next_attempt_at: Option<i64>,
    pub queued: bool,
    pub rate_limited: bool,
    pub reconnect_attempt: u32,
    pub last_sent_at: Option<i64>,
    /// A clear was requested but Discord has not confirmed it yet.
    pub clear_pending: bool,
    /// The clear cannot currently be confirmed; the UI must offer a retry.
    pub clear_unconfirmed: bool,
    /// When the outstanding clear was requested.
    pub clear_requested_at: Option<i64>,
    /// When a clear was last acknowledged by the transport.
    pub clear_ack_at: Option<i64>,
    /// When a user clear was a no-op because nothing was published.
    pub clear_noop_at: Option<i64>,
    /// The current policy revision is not yet reconciled with Discord.
    pub publication_pending: bool,
    /// Whether the undocumented dynamic activity title has been acknowledged.
    pub dynamic_name: DynamicNameStatus,
    /// Display identity of the last acknowledged activity, while Discord may
    /// still hold it. Omitted from the wire until one exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_acked_name: Option<String>,
}

impl ConnectionInfo {
    fn initial(config: &Config) -> Self {
        Self {
            state: ConnectionState::Disconnected,
            mode: config.discord.mode,
            app_id_configured: signal_core::config::is_valid_app_id(
                config.discord.effective_app_id(),
            ),
            connected_app_id: None,
            last_error: None,
            next_attempt_at: None,
            queued: false,
            rate_limited: false,
            reconnect_attempt: 0,
            last_sent_at: None,
            clear_pending: false,
            clear_unconfirmed: false,
            clear_requested_at: None,
            clear_ack_at: None,
            clear_noop_at: None,
            publication_pending: false,
            dynamic_name: DynamicNameStatus::Unknown,
            last_acked_name: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionInfo {
    pub mode: SelectionMode,
    pub pinned_profile_id: Option<String>,
    pub current_profile_id: Option<String>,
    pub source: Option<SelectionSource>,
    pub reason: String,
    pub idle: bool,
    pub amwin_auto_paused: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentInfo {
    pub discord_detected: bool,
    pub amwin_detected: bool,
    pub startup_registered: bool,
    pub bridge_directory_display: String,
    pub version: String,
    /// Build-level capability statement. Live publication is compiled out of
    /// this preview build and cannot be enabled by configuration.
    pub publication_scope: String,
    pub live_publication_available: bool,
    /// Effective durable consent: the stored record grants the currently
    /// configured application identity at the current policy revision.
    /// Loading consent never arms a session by itself (launch auto-arm is
    /// a later step); this is status only.
    pub live_consent_granted: bool,
    /// Application identity bound to the stored consent record, if any.
    pub live_consent_app_id: Option<String>,
    /// This process acquired the cross-version publisher lease mutex.
    pub publisher_lease_held: bool,
    /// A competing frozen-V1 `signal.exe` publisher was observed in the
    /// latest discovery snapshot. Observation only; never acted upon.
    pub competing_publisher_detected: bool,
    /// Effective runtime ownership (`publisher_lease_held &&
    /// !competing_publisher_detected`); live arming is withheld without it.
    pub owns_runtime: bool,
    pub tray_available: bool,
    pub startup_change_allowed: bool,
    pub(crate) automatic_connection_intent: lifecycle::ConnectionIntent,
    pub data_directory_display: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timestamps {
    pub last_detection_at: Option<i64>,
    pub last_update_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardState {
    // Field order is the serialized contract used by the React dashboard.
    // Keep it stable when adding fields; TypeScript mirrors this shape.
    pub config: Config,
    pub config_issues: Vec<ConfigIssue>,
    pub connection: ConnectionInfo,
    pub presence: Option<PresenceSnapshot>,
    pub selection: SelectionInfo,
    pub detected: Vec<DetectedApp>,
    /// Observed user-facing applications, including unapproved ones. Local UI
    /// only; never published and never a consent signal.
    pub running: Vec<signal_core::universal::RunningApp>,
    pub environment: EnvironmentInfo,
    pub timestamps: Timestamps,
}

impl DashboardState {
    fn initial(
        config: Config,
        issues: Vec<ConfigIssue>,
        consent: &DurableConsent,
        saved_live_requested: bool,
    ) -> Self {
        let automatic_connection_intent = automatic_connection_intent_for(
            &config,
            consent,
            saved_live_requested,
            false,
            config.selection.mode == SelectionMode::Paused,
            false,
            signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED,
        );
        let live_consent_granted =
            consent.is_valid_for(Some(config.discord.effective_app_id()));
        let selection = SelectionInfo {
            mode: config.selection.mode,
            pinned_profile_id: config.selection.pinned_profile_id.clone(),
            current_profile_id: None,
            source: None,
            reason: "Starting up".to_string(),
            idle: false,
            amwin_auto_paused: false,
        };
        Self {
            connection: ConnectionInfo::initial(&config),
            config,
            config_issues: issues,
            presence: None,
            selection,
            detected: Vec::new(),
            running: Vec::new(),
            environment: EnvironmentInfo {
                discord_detected: false,
                amwin_detected: false,
                startup_registered: platform::startup::is_registered(None),
                bridge_directory_display: String::new(),
                version: env!("CARGO_PKG_VERSION").to_string(),
                publication_scope: signal_core::capabilities::PUBLICATION_SCOPE.to_string(),
                live_publication_available: signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED,
                live_consent_granted,
                live_consent_app_id: consent.app_id.clone(),
                publisher_lease_held: false,
                competing_publisher_detected: false,
                owns_runtime: false,
                tray_available: false,
                startup_change_allowed: false,
                automatic_connection_intent,
                data_directory_display: String::new(),
            },
            timestamps: Timestamps {
                last_detection_at: None,
                last_update_at: None,
            },
        }
    }
}

/// Rebuild the dashboard's config-derived membership immediately after a save.
///
/// The engine remains the owner of sessions, arbitration and publication. This
/// function only keeps the command response coherent: `detected` is rebuilt
/// from the new registry while preserving runtime facts, and `running` rows are
/// reclassified against the new rules. It never acquires the engine lock and
/// performs no I/O.
fn reconcile_dashboard_derived(dashboard: &mut DashboardState, config: &Config) {
    let registry = Registry::build(config);

    let old_detected: BTreeMap<String, DetectedApp> = std::mem::take(&mut dashboard.detected)
        .into_iter()
        .map(|app| (app.profile_id.clone(), app))
        .collect();

    let running_facts: BTreeMap<String, (u32, Option<i64>, bool)> = dashboard
        .running
        .iter()
        .filter_map(|app| {
            registry
                .classify_observed(
                    &app.exe_name,
                    &app.exe_path,
                    &app.company,
                    app.package_family.as_deref(),
                )
                .map(|profile| {
                    (
                        profile.id.clone(),
                        (app.process_count, app.session_start_ms, app.foreground),
                    )
                })
        })
        .collect();

    let mut detected = Vec::with_capacity(registry.all().len());
    for profile in registry.all() {
        let mut app = if let Some(mut existing) = old_detected.get(&profile.id).cloned() {
            apply_profile_fields(&mut existing, profile);
            existing
        } else {
            let mut fresh = default_detected(profile);
            if let Some((process_count, session_start_ms, foreground)) =
                running_facts.get(&profile.id)
            {
                fresh.running = true;
                fresh.process_count = *process_count;
                fresh.session_start_ms = *session_start_ms;
                fresh.foreground = *foreground;
            }
            fresh
        };
        // A running-list refresh can be newer than the last detected snapshot.
        if !app.running {
            if let Some((process_count, session_start_ms, foreground)) =
                running_facts.get(&profile.id)
            {
                app.running = true;
                app.process_count = *process_count;
                app.session_start_ms = *session_start_ms;
                app.foreground = *foreground;
            }
        }
        detected.push(app);
    }
    dashboard.detected = detected;

    if !config.discovery.show_running_apps {
        dashboard.running.clear();
    } else {
        for app in &mut dashboard.running {
            if let Some(profile) = registry.classify_observed(
                &app.exe_name,
                &app.exe_path,
                &app.company,
                app.package_family.as_deref(),
            ) {
                app.display_name = profile.display_name.clone();
                app.category = profile.category;
                app.configured = true;
                app.enabled = profile.enabled;
                app.profile_id = Some(profile.id.clone());
                app.source = profile.source;
            } else {
                app.display_name = signal_core::identity::friendly_name(&app.exe_name, "", "");
                app.category = signal_core::model::Category::Other;
                app.configured = false;
                app.enabled = false;
                app.profile_id = None;
                app.source = AppSource::Universal;
            }
        }
        dashboard.running.sort_by(|a, b| {
            b.foreground
                .cmp(&a.foreground)
                .then_with(|| b.configured.cmp(&a.configured))
                .then_with(|| {
                    a.display_name
                        .to_ascii_lowercase()
                        .cmp(&b.display_name.to_ascii_lowercase())
                })
                .then_with(|| a.key.cmp(&b.key))
        });
        dashboard
            .running
            .truncate(config.discovery.max_running_apps.max(1) as usize);
    }

    dashboard.selection.mode = config.selection.mode;
    dashboard.selection.pinned_profile_id = config.selection.pinned_profile_id.clone();

    if config.selection.mode == SelectionMode::Paused {
        dashboard.presence = None;
        dashboard.selection.current_profile_id = None;
        dashboard.selection.source = Some(SelectionSource::Paused);
        dashboard.selection.reason = "Publishing is paused".to_string();
        return;
    }

    let selected_is_eligible = dashboard
        .selection
        .current_profile_id
        .as_deref()
        .and_then(|id| registry.get(id))
        .map(|profile| profile.enabled)
        .unwrap_or(false);
    if dashboard.selection.current_profile_id.is_some() && !selected_is_eligible {
        dashboard.presence = None;
        dashboard.selection.current_profile_id = None;
        dashboard.selection.source = None;
        dashboard.selection.reason = "Configuration applied; waiting for arbitration".to_string();
    } else if dashboard.selection.current_profile_id.is_none() {
        // Resume and first-save paths must not retain a stale "paused" reason.
        dashboard.selection.source = None;
        dashboard.selection.reason = "Configuration applied; waiting for arbitration".to_string();
    }
}

fn apply_profile_fields(app: &mut DetectedApp, profile: &ResolvedProfile) {
    let bridge_was_enabled = app.bridge_enabled;
    app.display_name = profile.display_name.clone();
    app.category = profile.category;
    app.activity_label = profile.activity_label.clone();
    app.bridge_supported = profile.bridge_supported;
    app.bridge_enabled = profile.bridge_enabled;
    app.enabled = profile.enabled;
    app.priority = profile.priority;
    app.integration = crate::engine::integration_label(profile).to_string();
    app.integration_configured = profile.bridge_enabled;
    app.recommended_artwork_key = profile.recommended_artwork_key.clone();
    app.app_key = profile.app_key.clone();
    app.source = profile.source;
    if !profile.bridge_enabled {
        app.bridged = false;
        app.bridge_status = "disabled".to_string();
        app.capability = CapabilityLevel::L1;
    } else if !bridge_was_enabled {
        app.bridged = false;
        app.bridge_status = "notConfigured".to_string();
    }
}

fn default_detected(profile: &ResolvedProfile) -> DetectedApp {
    DetectedApp {
        profile_id: profile.id.clone(),
        display_name: profile.display_name.clone(),
        category: profile.category,
        activity_label: profile.activity_label.clone(),
        capability: CapabilityLevel::L1,
        bridge_supported: profile.bridge_supported,
        bridge_enabled: profile.bridge_enabled,
        enabled: profile.enabled,
        priority: profile.priority,
        running: false,
        process_count: 0,
        session_start_ms: None,
        foreground: false,
        bridged: false,
        bridge_status: if profile.bridge_enabled {
            "notConfigured".to_string()
        } else {
            "disabled".to_string()
        },
        integration: crate::engine::integration_label(profile).to_string(),
        integration_configured: profile.bridge_enabled,
        recommended_artwork_key: profile.recommended_artwork_key.clone(),
        app_key: profile.app_key.clone(),
        source: profile.source,
    }
}

#[derive(Clone, Debug)]
pub struct AppObservation {
    pub key: String,
    pub display_name: String,
    pub exe_name: String,
    pub exe_path: String,
    pub company: String,
    pub package_family: Option<String>,
}

/// Bounded ceiling for installed-catalog observations. A scan may return
/// well over this many entries; only the newest scan batch is retained.
const MAX_CATALOG_OBSERVATIONS: usize = 600;
/// Bounded ceiling for running-app observations. Discovery snapshots
/// carry at most 60 running apps, so this retains recently closed apps
/// for "Add app" without growing without bound.
const MAX_RUNNING_OBSERVATIONS: usize = 256;

/// Identity observations partitioned by source. Running-app observations
/// (engine discovery) and installed-catalog observations (scan) used to
/// share one 600-entry map, so scanning Installed apps could fill the
/// cap and silently drop every newly opened app's observation — breaking
/// "Add app" and native exe icon extraction for running apps. The
/// partitions are capped independently: catalog inserts only ever evict
/// catalog entries, and a running observation always lands (evicting
/// only older running entries). Lookups prefer the running row, which
/// is the fresher observation for its key.
#[derive(Default)]
struct ObservationStore {
    running: BTreeMap<String, AppObservation>,
    catalog: BTreeMap<String, AppObservation>,
}

impl ObservationStore {
    fn get(&self, key: &str) -> Option<&AppObservation> {
        self.running.get(key).or_else(|| self.catalog.get(key))
    }

    fn note_running<I>(&mut self, items: I)
    where
        I: IntoIterator<Item = AppObservation>,
    {
        let mut batch: Vec<AppObservation> = Vec::new();
        for item in items {
            if !item.key.is_empty() {
                batch.push(item);
            }
        }
        let protected: std::collections::BTreeSet<String> =
            batch.iter().map(|item| item.key.clone()).collect();
        for item in batch {
            // Running is the fresher source for its key.
            self.catalog.remove(&item.key);
            self.running.insert(item.key.clone(), item);
        }
        evict_overflow(&mut self.running, MAX_RUNNING_OBSERVATIONS, &protected);
    }

    fn note_catalog<I>(&mut self, items: I)
    where
        I: IntoIterator<Item = AppObservation>,
    {
        let mut batch: Vec<AppObservation> = Vec::new();
        for item in items {
            // Never downgrade a live running observation with scan data.
            if !item.key.is_empty() && !self.running.contains_key(&item.key) {
                batch.push(item);
            }
        }
        let protected: std::collections::BTreeSet<String> =
            batch.iter().map(|item| item.key.clone()).collect();
        for item in batch {
            self.catalog.insert(item.key.clone(), item);
        }
        evict_overflow(&mut self.catalog, MAX_CATALOG_OBSERVATIONS, &protected);
    }
}

/// Evicts down to `cap`, preferring keys outside the just-noted batch so
/// the newest observations survive; only if the batch alone exceeds the
/// cap does it evict batch keys (smallest first, deterministically).
fn evict_overflow(
    map: &mut BTreeMap<String, AppObservation>,
    cap: usize,
    protected: &std::collections::BTreeSet<String>,
) {
    while map.len() > cap {
        let victim = map
            .keys()
            .find(|key| !protected.contains(*key))
            .cloned()
            .or_else(|| map.keys().next().cloned());
        match victim {
            Some(key) => {
                map.remove(&key);
            }
            None => break,
        }
    }
}

#[derive(Default)]
pub struct CatalogCache {
    pub result: Option<signal_core::universal::InstalledCatalog>,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledCatalogView {
    pub entries: Vec<signal_core::universal::CatalogEntry>,
    pub scanned_at_ms: i64,
    pub partial: bool,
    pub skipped: u32,
    pub errors: u32,
    pub error: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppIcon {
    pub key: String,
    pub data_url: Option<String>,
    pub width: u32,
    pub height: u32,
}

pub struct AppState {
    app: AppHandle,
    paths: AppPaths,
    logs: LogStore,
    inner: Mutex<Inner>,
    engine_tx: OnceLock<Sender<EngineMsg>>,
    window_hidden: AtomicBool,
    /// Serializes lazy window recreation so concurrent tray clicks and
    /// second-launch show events queue one build, never two.
    window_recreate: Mutex<()>,
    /// Local identity observations used to add an application without accepting
    /// a path from the frontend. Never serialized. Running-app and
    /// installed-catalog observations are partitioned (see
    /// `ObservationStore`) so a large catalog scan can never evict the
    /// live observations an "Add app" or icon lookup depends on.
    observations: Mutex<ObservationStore>,
    catalog: Mutex<CatalogCache>,
    catalog_scan: Mutex<()>,
    icons: Mutex<crate::platform::icons::IconCache>,
    /// In-memory inhibit. Pause must stop publication even if the config file
    /// cannot be written, and it is not derived from a selection policy.
    paused: AtomicBool,
    /// Live capability is compiled in, but a live session is never armed by
    /// launching or by loading a saved config. It requires an explicit command
    /// in this process and resets on the next launch.
    live_armed: AtomicBool,
    /// Cross-version publisher lease outcome for this process, recorded by
    /// the runtime wiring after acquisition. False until acquired.
    publisher_lease_held: AtomicBool,
    /// Process-lifetime holder for the lease guard. The startup guard is
    /// adopted here by the runtime wiring; when startup was contended the
    /// slot stays empty so `enable_live_session` can retry acquisition
    /// once the other instance exits.
    publisher_lease_slot: Arc<Mutex<crate::platform::instance::PublisherLeaseSlot>>,
    /// Latest competing-V1 observation from discovery snapshots. Starts
    /// false (unknown) and is refreshed by the engine each snapshot;
    /// withholding also requires the lease check in `owns_runtime`.
    competing_publisher: AtomicBool,
    /// Set once the engine has processed a first discovery snapshot (with
    /// its competing-V1 evaluation). Automatic arming is withheld until
    /// then, which closes the startup race against a frozen V1.
    discovery_observed: AtomicBool,
    /// Durable live consent loaded from `consent.json`. Status only until
    /// the unattended-arm step: loading it never sets `live_armed`.
    consent: Mutex<DurableConsent>,
    /// The persisted transport preference (`discord.mode == Live` in the
    /// saved file), captured before the bootstrap runtime clamp rewrites
    /// the in-memory mode to Mock. Automatic-connection evaluation reads
    /// this — never the clamped runtime mode — so a relaunch can still
    /// reach `Eligible`. Updated only on persisted saves (see
    /// `save_config_locked`) and on revoke; runtime-only clamps and
    /// competing-publisher disarms never clear it.
    saved_live_requested: AtomicBool,
    /// Orders policy revisions against transport dispatch. See `publication.rs`.
    publication: Arc<PublicationGate>,
    /// Click time of the most recent user clear. Kept independently of the
    /// publisher so the UI never reports a no-op merely because a status tick
    /// arrived before the engine processed the request. It is cleared as soon
    /// as the engine accepts the request, and invalidated by Resume.
    clear_handoff: Mutex<ClearHandoff>,
    /// Serializes configuration persistence, pause/resume, and clear-and-pause
    /// so a stale settings snapshot cannot write an active mode while the
    /// emergency inhibit is set.
    config_write: Mutex<()>,
    resume_mode: Mutex<SelectionMode>,
    /// Reusable profile ID supplied at `bootstrap`. Disposable runs keep
    /// `None`, which permanently withholds Windows startup mutation.
    profile_id: Option<String>,
    /// Offline activity recap store (`data/activity-recap.json`). The
    /// engine records under this lock; flushes are debounced inside it.
    recap: Mutex<crate::recap::RecapStore>,
    /// In-memory cache of the most recent passive update check result.
    update_cache: Mutex<Option<signal_core::update::UpdateCheckResult>>,
}

#[derive(Default)]
struct ClearHandoff {
    token: u64,
    requested_at: Option<i64>,
}

impl ClearHandoff {
    fn begin(&mut self, at: i64) -> u64 {
        self.token = self.token.wrapping_add(1);
        self.requested_at = Some(at);
        self.token
    }

    fn finish(&mut self, token: u64) {
        if self.token == token {
            self.requested_at = None;
        }
    }
}

struct Inner {
    dashboard: DashboardState,
    last_emitted: Option<DashboardState>,
}

impl AppState {
    pub fn bootstrap(
        app: AppHandle,
        paths: AppPaths,
        profile_id: Option<String>,
        publisher_lease_held: bool,
    ) -> Result<Arc<Self>, String> {
        let loaded = config_store::load(&paths.config_file);
        let mut loaded_config = loaded.config;
        // Durable consent is loaded at bootstrap, but this session still
        // starts unarmed: the clamp below keeps the runtime transport on
        // Mock until the engine's first confirmed observation can arm it.
        let consent_loaded =
            config_store::load_consent(&config_store::consent_path(&paths.config_file));
        // Capture the persisted Live preference BEFORE the clamp rewrites
        // the in-memory mode; intent evaluation reads this flag, never the
        // clamped runtime mode.
        let saved_live_requested = loaded_config.discord.mode == TransportMode::Live;
        let effective_mode = session_transport(false, loaded_config.discord.mode);
        let mut issues = loaded.issues;
        issues.extend(consent_loaded.issues.iter().cloned());
        if effective_mode != loaded_config.discord.mode {
            loaded_config.discord.mode = effective_mode;
            issues.push(ConfigIssue {
                field: "discord.mode".into(),
                message: if signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED {
                    "Preview mode — your Discord status isn't live yet. Go live for this session from the top bar or Settings → Discord.".into()
                } else {
                    "Preview mode — live Discord isn't available in this build.".into()
                },
                severity: signal_core::config::IssueSeverity::Warning,
            });
        }
        let logs = LogStore::new(
            &paths.log_dir,
            loaded_config.diagnostics.log_level,
            loaded_config.diagnostics.retain_entries,
        );
        if let Some(backup) = &loaded.recovered_from {
            logs.log(
                LogLevel::Warn,
                "config",
                &format!(
                    "invalid configuration was preserved as {}",
                    backup
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("backup")
                ),
            );
            issues.push(ConfigIssue {
                field: "config".into(),
                message: "SIGNAL restored defaults after a configuration problem".into(),
                severity: signal_core::config::IssueSeverity::Warning,
            });
        }
        if let Some(backup) = &consent_loaded.recovered_from {
            logs.log(
                LogLevel::Warn,
                "config",
                &format!(
                    "invalid live consent was preserved as {} and reset to off",
                    backup
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("backup")
                ),
            );
        }
        logs.log(LogLevel::Info, "app", "SIGNAL starting");

        let (recap_store, recap_recovered) = crate::recap::RecapStore::load(&paths.recap_file);
        if let Some(backup) = &recap_recovered {
            logs.log(
                LogLevel::Warn,
                "recap",
                &format!(
                    "invalid activity recap was preserved as {} and reset to empty",
                    backup
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("backup")
                ),
            );
        }

        let mut dashboard = DashboardState::initial(
            loaded_config.clone(),
            issues,
            &consent_loaded.consent,
            saved_live_requested,
        );
        // Directory displays always come from the resolved runtime paths,
        // never from a hardcoded storage layout string.
        dashboard.environment.bridge_directory_display = paths.bridge_dir.display().to_string();
        dashboard.environment.data_directory_display = paths
            .config_file
            .parent()
            .map(|parent| parent.display().to_string())
            .unwrap_or_else(|| paths.config_file.display().to_string());
        let paused = loaded_config.selection.mode == SelectionMode::Paused;
        // Runtime wiring facts are supplied directly at bootstrap instead of
        // being patched into the dashboard afterward.
        let startup_change_allowed =
            profile_id.is_some() && paths.data_root_mode == "localappdata";
        dashboard.environment.startup_change_allowed = startup_change_allowed;
        dashboard.environment.startup_registered =
            crate::platform::startup::is_registered(profile_id.as_deref());
        dashboard.environment.publisher_lease_held = publisher_lease_held;
        dashboard.environment.competing_publisher_detected = false;
        dashboard.environment.owns_runtime =
            lifecycle::publisher_owns_runtime(publisher_lease_held, false);
        dashboard.environment.automatic_connection_intent = automatic_connection_intent_for(
            &loaded_config,
            &consent_loaded.consent,
            saved_live_requested,
            dashboard.environment.owns_runtime,
            paused,
            false,
            signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED,
        );
        Ok(Arc::new(Self {
            app,
            paths,
            logs,
            inner: Mutex::new(Inner {
                dashboard,
                last_emitted: None,
            }),
            engine_tx: OnceLock::new(),
            window_hidden: AtomicBool::new(false),
            window_recreate: Mutex::new(()),
            observations: Mutex::new(ObservationStore::default()),
            catalog: Mutex::new(CatalogCache::default()),
            catalog_scan: Mutex::new(()),
            icons: Mutex::new(crate::platform::icons::IconCache::default()),
            paused: AtomicBool::new(paused),
            live_armed: AtomicBool::new(false),
            publisher_lease_held: AtomicBool::new(publisher_lease_held),
            publisher_lease_slot: Arc::new(Mutex::new(
                crate::platform::instance::PublisherLeaseSlot::new(None),
            )),
            competing_publisher: AtomicBool::new(false),
            discovery_observed: AtomicBool::new(false),
            consent: Mutex::new(consent_loaded.consent),
            saved_live_requested: AtomicBool::new(saved_live_requested),
            publication: PublicationGate::new(),
            clear_handoff: Mutex::new(ClearHandoff::default()),
            config_write: Mutex::new(()),
            resume_mode: Mutex::new(SelectionMode::Foreground),
            profile_id,
            recap: Mutex::new(recap_store),
            update_cache: Mutex::new(None),
        }))
    }

    pub fn check_for_updates_enabled(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .dashboard
            .config
            .check_for_updates
    }

    pub fn cached_update_check(
        &self,
        now_ms: i64,
    ) -> Option<signal_core::update::UpdateCheckResult> {
        let guard = self
            .update_cache
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let cached = guard.as_ref()?;
        let checked_at = cached.checked_at?;
        if now_ms.saturating_sub(checked_at) < signal_core::update::UPDATE_CHECK_CACHE_TTL_MS {
            Some(cached.clone())
        } else {
            None
        }
    }

    pub fn store_update_check(&self, result: signal_core::update::UpdateCheckResult) {
        *self
            .update_cache
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(result);
    }

    fn profile_id(&self) -> Option<String> {
        self.profile_id.clone()
    }

    /// Startup registration may be toggled only for a reusable profile
    /// stored in LocalAppData. Disposable runs (`env-sandbox`, no
    /// profile) and `--portable` profiles are refused: a disposable run
    /// must never write the registry, and a portable install's location
    /// is not a stable startup target. This is intentionally *not* tied
    /// to the live-Discord compile feature, which previously blocked
    /// the toggle in normal builds launched with `--profile daily`.
    pub fn startup_change_allowed(&self) -> bool {
        self.profile_id.is_some() && self.paths.data_root_mode == "localappdata"
    }

    fn startup_disabled_message(&self) -> String {
        if self.profile_id().is_some() {
            // Reusable but not LocalAppData (i.e. --portable storage).
            "Startup registration is unavailable for portable storage. Launch SIGNAL with LocalAppData storage to enable it.".into()
        } else {
            STARTUP_DISABLED.into()
        }
    }

    /// Explicit owner action. The registry mutation is gated before any OS
    /// adapter is constructed, then persisted through the locked config path.
    /// If persistence fails after a mutation, the registry is immediately
    /// reconciled back to its prior observed state.
    pub fn set_startup_enabled(&self, enabled: bool) -> Result<DashboardState, String> {
        if !self.startup_change_allowed() {
            return Err(self.startup_disabled_message());
        }
        let _write = self.lock_config_write();
        if !self.startup_change_allowed() {
            return Err(self.startup_disabled_message());
        }
        let profile_id = self
            .profile_id()
            .ok_or_else(|| self.startup_disabled_message())?;
        let mut adapter = crate::platform::startup::WindowsStartup::for_profile(&profile_id)
            .map_err(str::to_string)?;
        self.set_startup_enabled_with_adapter(&mut adapter, enabled)
    }

    fn set_startup_enabled_with_adapter(
        &self,
        adapter: &mut impl crate::platform::startup::LaunchRegistration,
        desired: bool,
    ) -> Result<DashboardState, String> {
        use crate::platform::startup::reconcile;

        let prior = match adapter.inspect() {
            Ok(status) => status,
            Err(error) => {
                self.refresh_startup_registration(false);
                return Err(error.to_string());
            }
        };
        let observed = match reconcile(adapter, desired) {
            Ok(status) => status,
            Err(error) => {
                let registered = adapter
                    .inspect()
                    .map(|status| status.is_owned())
                    .unwrap_or(false);
                self.refresh_startup_registration(registered);
                return Err(error.to_string());
            }
        };
        let mutated = prior != observed;
        let prior_registered = prior.is_owned();
        let mut next = self.config();
        next.startup.enabled = desired;
        match self.save_config_locked(next) {
            Ok(_) => {
                self.refresh_startup_registration(observed.is_owned());
                self.log(
                    LogLevel::Info,
                    "startup",
                    if mutated {
                        "Windows startup registration updated"
                    } else {
                        "Windows startup preference reconciled"
                    },
                );
                Ok(self.dashboard())
            }
            Err(issues) => {
                if mutated {
                    match reconcile(adapter, prior_registered) {
                        Ok(_) => self.log(
                            LogLevel::Warn,
                            "startup",
                            "configuration save failed; Windows startup registration rolled back",
                        ),
                        Err(error) => self.log(
                            LogLevel::Warn,
                            "startup",
                            &format!(
                                "configuration save failed and Windows startup rollback failed: {error}"
                            ),
                        ),
                    }
                }
                let registered = adapter
                    .inspect()
                    .map(|status| status.is_owned())
                    .unwrap_or(false);
                self.refresh_startup_registration(registered);
                Err(config_store::issue_message(&issues))
            }
        }
    }

    fn refresh_startup_registration(&self, registered: bool) {
        self.update_dashboard(|dashboard| {
            dashboard.environment.startup_registered = registered;
        });
        self.emit_state();
    }

    pub fn app_handle(&self) -> AppHandle {
        self.app.clone()
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    fn lock_recap(&self) -> std::sync::MutexGuard<'_, crate::recap::RecapStore> {
        self.recap.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// Records active seconds for the selected app on a local date. Only
    /// app ID, display label, date and seconds are ever stored.
    pub fn recap_add(&self, date: &str, app_id: &str, label: &str, seconds: u64) {
        self.lock_recap().record(date, app_id, label, seconds);
    }

    pub fn flush_recap(&self) -> Result<(), String> {
        self.lock_recap().flush()
    }

    pub fn flush_recap_if_due(&self) -> Result<(), String> {
        self.lock_recap().flush_if_due()
    }

    pub fn activity_recap_view(&self) -> Result<signal_core::recap::RecapView, String> {
        let today = crate::recap::local_today(now_ms());
        Ok(self.lock_recap().view(&today))
    }

    pub fn clear_activity_recap(&self) -> Result<signal_core::recap::RecapView, String> {
        let today = crate::recap::local_today(now_ms());
        let mut store = self.lock_recap();
        store.clear()?;
        Ok(store.view(&today))
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    pub fn config_revision(&self) -> u64 {
        self.publication.revision()
    }

    pub fn publication_gate(&self) -> Arc<PublicationGate> {
        self.publication.clone()
    }

    pub fn discovery_generation(&self) -> u64 {
        self.publication.observation_generation()
    }

    /// The monitor calls this before reacquiring process observations after a
    /// gap. The engine withholds cached activity while that scan is outstanding.
    pub fn begin_discovery_resume(&self) -> u64 {
        self.publication.advance_observation()
    }

    pub fn take_publication_dirty(&self) -> bool {
        self.publication.take_dirty()
    }

    pub fn publication_dirty(&self) -> bool {
        self.publication.is_dirty()
    }

    pub fn mark_publication_settled(&self, revision: u64) {
        self.publication.mark_applied(revision);
    }

    pub fn publication_pending(&self) -> bool {
        self.publication.pending()
    }

    fn lock_config_write(&self) -> std::sync::MutexGuard<'_, ()> {
        self.config_write
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    /// Registers a clear click before any config event is dispatched. The token
    /// keeps a later Resume from being overwritten by a queued ClearNow.
    fn begin_clear_request(&self, at: i64) -> u64 {
        self.clear_handoff
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .begin(at)
    }

    pub fn clear_request_is_current(&self, token: u64) -> bool {
        let handoff = self.clear_handoff.lock().unwrap_or_else(|e| e.into_inner());
        handoff.token == token && handoff.requested_at.is_some()
    }

    /// The engine has accepted this request into the publisher. Keep the
    /// timestamp only through the handoff so a superseded request cannot leave
    /// the dashboard permanently busy.
    pub fn finish_clear_request(&self, token: u64) {
        self.clear_handoff
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .finish(token);
    }

    /// Explicit Resume invalidates any locally queued clear. A safety clear
    /// already accepted by the publisher completes before replacement activity.
    fn cancel_clear_request(&self) {
        self.clear_handoff
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .requested_at = None;
    }

    pub fn last_clear_requested_at(&self) -> Option<i64> {
        self.clear_handoff
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .requested_at
    }

    /// Pause/resume the single authoritative selection. Applies in memory and to
    /// the running engine before touching disk, so a failed config write cannot
    /// leave broadcasting enabled. A persistence failure is returned to the
    /// caller while the in-memory inhibit stays active.
    pub fn toggle_pause(&self) -> Result<DashboardState, Vec<ConfigIssue>> {
        self.apply_pause(!self.is_paused())
    }

    pub fn pause_broadcasting(&self) -> Result<DashboardState, Vec<ConfigIssue>> {
        self.apply_pause(true)
    }

    pub fn resume_broadcasting(&self) -> Result<DashboardState, Vec<ConfigIssue>> {
        self.apply_pause(false)
    }

    /// Clear SIGNAL's own activity and keep it paused. The dashboard reports the
    /// clear as pending until the transport acknowledges it.
    pub fn clear_and_pause(&self) -> Result<DashboardState, Vec<ConfigIssue>> {
        let _write = self.lock_config_write();
        let mut config = self.config();
        self.paused.store(true, Ordering::SeqCst);
        config.selection.mode = SelectionMode::Paused;
        let requested_at = now_ms();
        // Register the user handoff before advancing the paused policy. The
        // engine suppresses the generic policy clear until accepting it.
        let token = self.begin_clear_request(requested_at);
        self.update_dashboard(|dashboard| {
            dashboard.presence = None;
            dashboard.selection.current_profile_id = None;
            dashboard.connection.clear_pending = true;
            dashboard.connection.clear_unconfirmed = false;
            dashboard.connection.clear_requested_at = Some(requested_at);
            dashboard.connection.publication_pending = true;
        });
        self.commit_config_with_message(
            config.clone(),
            EngineMsg::ClearNow {
                cause: ClearCause::User,
                requested_at,
                token,
            },
        );
        let persistence = self.persist_best_effort(&config);
        self.emit_state();
        self.log(
            LogLevel::Info,
            "presence",
            "clear requested; waiting for transport settlement",
        );
        match persistence {
            Ok(()) => Ok(self.dashboard()),
            Err(issues) => Err(issues),
        }
    }

    fn apply_pause(&self, paused: bool) -> Result<DashboardState, Vec<ConfigIssue>> {
        let _write = self.lock_config_write();
        let mut config = self.config();
        if paused {
            self.paused.store(true, Ordering::SeqCst);
            config.selection.mode = SelectionMode::Paused;
        } else {
            // Only this explicit path releases the inhibit. A queued clear is
            // invalidated before the new revision rebuilds.
            self.paused.store(false, Ordering::SeqCst);
            self.cancel_clear_request();
            let resume = *self
                .resume_mode
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            config.selection.mode = if resume == SelectionMode::Paused {
                SelectionMode::Foreground
            } else {
                resume
            };
        }
        self.commit_config(config.clone());
        let persistence = self.persist_best_effort(&config);
        self.emit_state();
        self.log(
            LogLevel::Info,
            "selection",
            if paused {
                "broadcasting paused"
            } else {
                "broadcasting resumed"
            },
        );
        match persistence {
            Ok(()) => Ok(self.dashboard()),
            Err(issues) => Err(issues),
        }
    }

    /// Best-effort persistence for safety controls. The in-memory state is
    /// already authoritative; a failure is visible and documented as run-only.
    fn persist_best_effort(&self, config: &Config) -> Result<(), Vec<ConfigIssue>> {
        match config_store::save(&self.paths.config_file, config) {
            Ok(()) => Ok(()),
            Err(issues) => {
                let message = format!(
                    "{} item(s) could not be saved; the change is active for this run only",
                    issues.len()
                );
                self.log(LogLevel::Warn, "config", &message);
                self.update_dashboard(|dashboard| {
                    dashboard.config_issues = issues.clone();
                });
                Err(issues)
            }
        }
    }

    pub fn config(&self) -> Config {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dashboard
            .config
            .clone()
    }

    /// Config commits bump the gate while holding this same state lock.
    pub fn config_with_revision(&self) -> (Config, u64) {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        (inner.dashboard.config.clone(), self.publication.revision())
    }

    pub fn dashboard(&self) -> DashboardState {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dashboard
            .clone()
    }

    pub fn log(&self, level: LogLevel, scope: &str, message: &str) {
        self.logs.log(level, scope, message);
    }

    pub fn recent_logs(&self, limit: usize) -> Vec<LogEntry> {
        self.logs.entries(limit)
    }

    pub fn register_engine(&self, tx: Sender<EngineMsg>) -> Result<(), String> {
        crate::lifecycle::register_engine(&self.engine_tx, tx)
    }

    pub fn send_engine(&self, message: EngineMsg) {
        if let Some(tx) = self.engine_tx.get() {
            let _ = tx.send(message);
        }
    }

    pub fn is_window_hidden(&self) -> bool {
        self.window_hidden.load(Ordering::Relaxed)
    }

    pub fn note_window_hidden(&self) {
        self.window_hidden.store(true, Ordering::Relaxed);
    }

    pub fn note_window_visible(&self) {
        self.window_hidden.store(false, Ordering::Relaxed);
        self.emit_state();
    }

    /// The WebView was destroyed (close-to-tray / minimized start). State
    /// emits stay suppressed like a hidden window, and the emit dedup cache
    /// is cleared so the lazily recreated window receives a fresh snapshot
    /// even when nothing changed while it was gone.
    pub fn note_window_destroyed(&self) {
        self.note_window_hidden();
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.last_emitted = None;
    }

    pub fn update_dashboard<F>(&self, update: F)
    where
        F: FnOnce(&mut DashboardState),
    {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        update(&mut inner.dashboard);
    }

    pub fn update_dashboard_at_revision(
        &self,
        revision: u64,
        update: impl FnOnce(&mut DashboardState),
    ) -> bool {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if self.publication.revision() != revision {
            return false;
        }
        update(&mut inner.dashboard);
        true
    }

    /// Read, edit, persist and apply under one lock. A rejected edit or failed
    /// write leaves the authoritative config and publication revision intact.
    pub fn edit_config(
        &self,
        edit: impl FnOnce(&mut Config) -> Result<(), String>,
    ) -> Result<DashboardState, String> {
        let _write = self.lock_config_write();
        let mut next = self.config();
        edit(&mut next)?;
        self.save_config_locked(next)
            .map_err(|issues| config_store::issue_message(&issues))?;
        Ok(self.dashboard())
    }

    fn save_config_locked(&self, mut next: Config) -> Result<Config, Vec<ConfigIssue>> {
        // A live-capable build still starts on the safe mock transport
        // until this session is explicitly armed, and a preview build can
        // never persist live. The *persisted* preference is tracked
        // separately (`saved_live_requested`): while unarmed it is
        // preserved across unrelated saves (whose in-memory config is
        // already runtime-clamped to Mock), while armed it follows the
        // effective transport. The runtime clamp in `commit_config`
        // still applies on top of what is written here.
        let armed = self.live_armed.load(Ordering::SeqCst);
        let incoming_live = next.discord.mode == TransportMode::Live;
        let effective = session_transport(armed, next.discord.mode);
        let saved_live = if armed {
            effective == TransportMode::Live
        } else if incoming_live {
            true
        } else {
            self.saved_live_requested.load(Ordering::SeqCst)
        };
        next.discord.mode = if saved_live
            && signal_core::config::is_valid_app_id(next.discord.effective_app_id())
        {
            TransportMode::Live
        } else {
            effective
        };
        next.selection.mode =
            effective_selection_mode(self.paused.load(Ordering::SeqCst), next.selection.mode);
        config_store::save(&self.paths.config_file, &next)?;
        self.saved_live_requested
            .store(saved_live, Ordering::SeqCst);
        self.commit_config(next);
        self.log(LogLevel::Info, "config", "configuration saved");
        Ok(self.config())
    }

    /// Explicit owner action for this process only. A saved config, restart or
    /// command that carries `mode=live` cannot do this on its own.
    pub fn enable_live_session(&self) -> Result<DashboardState, Vec<ConfigIssue>> {
        // A startup-contended instance holds no lease yet: retry once per
        // explicit arming attempt so it can go live after the other
        // instance exits, instead of withholding for the process lifetime.
        self.retry_publisher_lease();
        if let Some(message) = live_activation_blocker(
            signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED,
            Some(self.config().discord.effective_app_id()),
            self.owns_runtime(),
            self.paused.load(Ordering::SeqCst),
        ) {
            return Err(vec![ConfigIssue {
                field: "discord.mode".into(),
                message: message.to_string(),
                severity: signal_core::config::IssueSeverity::Error,
            }]);
        }
        let _write = self.lock_config_write();
        self.retry_publisher_lease();
        let mut config = self.config();
        if let Some(message) = live_activation_blocker(
            signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED,
            Some(config.discord.effective_app_id()),
            self.owns_runtime(),
            self.paused.load(Ordering::SeqCst),
        ) {
            return Err(vec![ConfigIssue {
                field: "discord.mode".into(),
                message: message.to_string(),
                severity: signal_core::config::IssueSeverity::Error,
            }]);
        }
        self.live_armed.store(true, Ordering::SeqCst);
        config.discord.mode = TransportMode::Live;
        match self.save_config_locked(config) {
            Ok(_) => Ok(self.dashboard()),
            Err(issues) => {
                self.live_armed.store(false, Ordering::SeqCst);
                Err(issues)
            }
        }
    }

    /// Adopts the startup-acquired publisher lease guard so it is held for
    /// the process lifetime inside this state (and later retries see it).
    pub(crate) fn adopt_publisher_lease(
        &self,
        guard: crate::platform::instance::PublisherLeaseGuard,
    ) {
        self.publisher_lease_slot
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .adopt(guard);
        self.publisher_lease_held.store(true, Ordering::SeqCst);
        self.sync_publisher_environment();
    }

    /// Retries publisher-lease acquisition when startup was contended.
    /// Returns whether the lease is held afterwards. A successful retry
    /// flips the recorded ownership and refreshes the environment
    /// snapshot; a still-contended retry changes nothing.
    fn retry_publisher_lease(&self) -> bool {
        if self.publisher_lease_held.load(Ordering::SeqCst) {
            return true;
        }
        let acquired = self
            .publisher_lease_slot
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .try_acquire();
        if acquired {
            self.publisher_lease_held.store(true, Ordering::SeqCst);
            self.sync_publisher_environment();
            true
        } else {
            false
        }
    }

    /// Effective cross-version runtime ownership: this process holds the
    /// publisher lease and no competing V1 publisher was last observed.
    pub fn owns_runtime(&self) -> bool {
        lifecycle::publisher_owns_runtime(
            self.publisher_lease_held.load(Ordering::SeqCst),
            self.competing_publisher.load(Ordering::SeqCst),
        )
    }

    /// Records the latest competing-V1 observation from a discovery
    /// snapshot. Observation only — the other publisher is never acted on.
    /// Processing a snapshot also confirms the first observation for
    /// automatic-connection purposes.
    pub fn note_competing_publisher(&self, detected: bool) {
        self.competing_publisher.store(detected, Ordering::SeqCst);
        self.discovery_observed.store(true, Ordering::SeqCst);
        self.sync_publisher_environment();
    }

    pub fn is_live_armed(&self) -> bool {
        self.live_armed.load(Ordering::SeqCst)
    }

    pub fn competing_publisher_detected(&self) -> bool {
        self.competing_publisher.load(Ordering::SeqCst)
    }

    /// Evaluates unattended automatic connection from current runtime
    /// state. `Eligible` is the only outcome that may auto-arm.
    pub fn evaluate_automatic_connection_intent(&self) -> lifecycle::ConnectionIntent {
        automatic_connection_intent_for(
            &self.config(),
            &self.live_consent(),
            self.saved_live_requested.load(Ordering::SeqCst),
            self.owns_runtime(),
            self.is_paused(),
            self.discovery_observed.load(Ordering::SeqCst),
            signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED,
        )
    }

    fn sync_publisher_environment(&self) {
        let held = self.publisher_lease_held.load(Ordering::SeqCst);
        let competing = self.competing_publisher.load(Ordering::SeqCst);
        let intent = self.evaluate_automatic_connection_intent();
        self.update_dashboard(|dashboard| {
            dashboard.environment.publisher_lease_held = held;
            dashboard.environment.competing_publisher_detected = competing;
            dashboard.environment.owns_runtime = lifecycle::publisher_owns_runtime(held, competing);
            dashboard.environment.automatic_connection_intent = intent;
        });
    }

    /// Snapshot of the durable consent record loaded at bootstrap (and
    /// updated by grant/revoke). Status only: it never arms a session.
    pub fn live_consent(&self) -> DurableConsent {
        self.consent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn sync_consent_environment(&self) {
        let consent = self.live_consent();
        let app_id = self.config().discord.effective_app_id().to_string();
        let intent = self.evaluate_automatic_connection_intent();
        self.update_dashboard(|dashboard| {
            dashboard.environment.live_consent_granted = consent.is_valid_for(Some(app_id.as_str()));
            dashboard.environment.live_consent_app_id = consent.app_id.clone();
            dashboard.environment.automatic_connection_intent = intent;
        });
    }

    /// Grants durable live consent for the currently configured public
    /// application ID. This does not arm the session: publication still
    /// requires the explicit per-session activation above.
    pub fn grant_live_consent(&self) -> Result<DashboardState, Vec<ConfigIssue>> {
        let _write = self.lock_config_write();
        let app_id = self.config().discord.effective_app_id().to_string();
        grant_live_consent_record(
            &self.consent,
            signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED,
            Some(app_id.as_str()),
            &config_store::consent_path(&self.paths.config_file),
            now_ms(),
        )?;
        self.sync_consent_environment();
        self.emit_state();
        self.log(
            LogLevel::Info,
            "config",
            "durable live consent granted for the configured application",
        );
        Ok(self.dashboard())
    }

    /// Revokes durable live consent, disarms this session, and asks the
    /// engine to clear on the still-live transport (Revocation cause)
    /// before the disarm commit clamps the mode back to Mock. The commit
    /// also bumps the publication revision, invalidating queued intent.
    pub fn revoke_live_consent(&self) -> Result<DashboardState, Vec<ConfigIssue>> {
        let _write = self.lock_config_write();
        revoke_live_consent_record(
            &self.consent,
            &config_store::consent_path(&self.paths.config_file),
            &self.live_armed,
        )?;
        self.saved_live_requested.store(false, Ordering::SeqCst);
        // FIFO: the engine clears (Live transport) before it processes
        // the ConfigChanged from the commit below.
        self.send_engine(EngineMsg::RevokeConsent);
        self.commit_config(self.config());
        self.sync_consent_environment();
        self.emit_state();
        self.log(
            LogLevel::Info,
            "config",
            "durable live consent revoked; live publication disarmed",
        );
        Ok(self.dashboard())
    }

    /// Disarms a live session after a competing frozen-V1 publisher was
    /// detected mid-session. Consent is left intact (the grant is still
    /// valid; ownership is what was lost) and the Revocation clear runs
    /// on the live transport before the Mock commit, as in revoke above.
    pub fn disarm_live_session_for_competing_publisher(
        &self,
    ) -> Result<DashboardState, Vec<ConfigIssue>> {
        let _write = self.lock_config_write();
        if !self.live_armed.load(Ordering::SeqCst) {
            return Ok(self.dashboard());
        }
        self.send_engine(EngineMsg::RevokeConsent);
        self.live_armed.store(false, Ordering::SeqCst);
        self.commit_config(self.config());
        self.sync_consent_environment();
        self.emit_state();
        self.log(
            LogLevel::Warn,
            "discord",
            "competing SIGNAL publisher detected; live publication disarmed",
        );
        Ok(self.dashboard())
    }

    /// Applies a configuration to memory and to the engine without touching or
    /// requiring the config file. Callers hold `config_write`. The in-memory
    /// inhibit is authoritative: a stale settings snapshot cannot lift a pause
    /// by carrying a non-paused selection mode. This method may set the inhibit
    /// (when the effective mode is Paused) but never clears it; only an
    /// authorized `apply_pause(false)` does that.
    fn commit_config(&self, next: Config) {
        self.commit_config_with_message(next, EngineMsg::ConfigChanged);
    }

    fn commit_config_with_message(&self, mut next: Config, message: EngineMsg) {
        next.discord.mode =
            session_transport(self.live_armed.load(Ordering::SeqCst), next.discord.mode);
        // Snapshot consent before taking the dashboard lock; effective
        // validity is recomputed against the committed app ID below.
        let consent_snapshot = self.live_consent();
        let lease_held_snapshot = self.publisher_lease_held.load(Ordering::SeqCst);
        let competing_snapshot = self.competing_publisher.load(Ordering::SeqCst);
        let effective =
            effective_selection_mode(self.paused.load(Ordering::SeqCst), next.selection.mode);
        if effective == SelectionMode::Paused {
            self.paused.store(true, Ordering::SeqCst);
        }
        next.selection.mode = effective;
        let intent_snapshot = automatic_connection_intent_for(
            &next,
            &consent_snapshot,
            self.saved_live_requested.load(Ordering::SeqCst),
            lifecycle::publisher_owns_runtime(lease_held_snapshot, competing_snapshot),
            self.is_paused(),
            self.discovery_observed.load(Ordering::SeqCst),
            signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED,
        );
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let previous_mode = inner.dashboard.selection.mode;
        if next.selection.mode == SelectionMode::Paused && previous_mode != SelectionMode::Paused {
            *self.resume_mode.lock().unwrap_or_else(|e| e.into_inner()) = previous_mode;
        } else if next.selection.mode != SelectionMode::Paused {
            *self.resume_mode.lock().unwrap_or_else(|e| e.into_inner()) = next.selection.mode;
        }
        inner.dashboard.config = next.clone();
        inner.dashboard.config_issues.clear();
        inner.dashboard.connection.mode = next.discord.mode;
        inner.dashboard.connection.app_id_configured =
            signal_core::config::is_valid_app_id(next.discord.effective_app_id());
        inner.dashboard.environment.live_consent_granted =
            consent_snapshot.is_valid_for(Some(next.discord.effective_app_id()));
        inner.dashboard.environment.live_consent_app_id = consent_snapshot.app_id.clone();
        inner.dashboard.environment.publisher_lease_held = lease_held_snapshot;
        inner.dashboard.environment.competing_publisher_detected = competing_snapshot;
        inner.dashboard.environment.owns_runtime =
            lifecycle::publisher_owns_runtime(lease_held_snapshot, competing_snapshot);
        inner.dashboard.environment.automatic_connection_intent = intent_snapshot;
        reconcile_dashboard_derived(&mut inner.dashboard, &next);
        // The save is applied locally now, but the outbound presence may still
        // be the previous policy until the engine reconciles it.
        inner.dashboard.connection.publication_pending = true;
        self.logs
            .configure(next.diagnostics.log_level, next.diagnostics.retain_entries);
        // Pair config and gate revision before exposing the snapshot. A
        // dispatch already in flight is corrected by the new revision.
        self.publication.bump();
        drop(inner);
        self.send_engine(message);
        self.emit_state();
    }

    pub fn emit_state(&self) {
        if self.is_window_hidden() {
            return;
        }
        let state = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.last_emitted.as_ref() == Some(&inner.dashboard) {
                return;
            }
            inner.last_emitted = Some(inner.dashboard.clone());
            inner.dashboard.clone()
        };
        let _ = self.app.emit(STATE_EVENT, state);
    }

    pub(crate) fn handle_window(&self, intent: WindowIntent) {
        let prefs = self.config().tray;
        lifecycle::dispatch_window(
            self,
            intent,
            crate::tray::available(&self.app),
            prefs.start_minimized,
            prefs.close_to_tray,
        );
    }

    /// Placeholder used by the tray to render a meaningful tooltip without
    /// exposing application details.
    /// Record local identity observations. These are the only source the
    /// application editor may use to resolve an executable; the frontend never
    /// sends a filesystem path.
    pub fn note_observations<I>(&self, items: I)
    where
        I: IntoIterator<Item = AppObservation>,
    {
        // Engine discovery passes live running apps: these observations
        // are protected from catalog-scan pressure (see
        // `ObservationStore`) so "Add app" and icon extraction keep
        // resolving for apps opened at any time.
        self.observations
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .note_running(items);
    }

    /// Catalog counterpart of `note_observations`, used only by the
    /// installed-apps scan inside this module. Kept separate so scan
    /// volume can never starve running-app observations.
    fn note_catalog_observations<I>(&self, items: I)
    where
        I: IntoIterator<Item = AppObservation>,
    {
        self.observations
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .note_catalog(items);
    }

    pub fn observation(&self, key: &str) -> Option<AppObservation> {
        self.observations
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(key)
            .cloned()
    }

    /// Installed catalog with a short cache. The scan runs on a blocking worker
    /// in the command layer; this method itself is synchronous and bounded.
    pub fn installed_apps(&self, force: bool) -> InstalledCatalogView {
        let now = now_ms();
        if !force {
            let cache = self
                .catalog
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if let Some(result) = &cache.result {
                if now.saturating_sub(result.scanned_at_ms) < CATALOG_TTL_MS {
                    return catalog_view(result.clone(), cache.last_error.clone());
                }
            }
        }
        let _scan = self
            .catalog_scan
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        // Another caller may have completed the scan while this one waited.
        if !force {
            let cache = self
                .catalog
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if let Some(result) = &cache.result {
                if now.saturating_sub(result.scanned_at_ms) < CATALOG_TTL_MS {
                    return catalog_view(result.clone(), cache.last_error.clone());
                }
            }
        }
        let limit = self.config().discovery.max_catalog_entries as usize;
        let scan = crate::platform::catalog::scan(limit);
        let result = signal_core::universal::dedupe_catalog(
            scan.entries,
            scan.partial,
            scan.skipped,
            scan.errors,
            now_ms(),
            limit,
        );
        self.note_catalog_observations(result.entries.iter().map(|entry| AppObservation {
            key: entry.key.clone(),
            display_name: entry.display_name.clone(),
            exe_name: entry.exe_name.clone(),
            exe_path: entry.exe_path.clone(),
            company: entry.company.clone(),
            package_family: entry.package_family.clone(),
        }));
        self.log(
            LogLevel::Info,
            "catalog",
            &format!(
                "installed catalog: {} entries, {} skipped, {} errors, partial={}",
                result.entries.len(),
                result.skipped,
                result.errors,
                result.partial
            ),
        );
        let mut cache = self
            .catalog
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        cache.result = Some(result.clone());
        cache.last_error = None;
        catalog_view(result, None)
    }

    pub fn icon_for_key(&self, key: &str) -> AppIcon {
        let observation = self.observation(key);
        let (width, height, bytes) = match observation {
            Some(observation) if !observation.exe_path.is_empty() => {
                let mut cache = self.icons.lock().unwrap_or_else(|error| error.into_inner());
                match cache.icon_for(&observation.exe_path) {
                    Ok(Some(icon)) => (icon.width, icon.height, Some(icon.bytes)),
                    _ => (0, 0, None),
                }
            }
            _ => (0, 0, None),
        };
        AppIcon {
            key: key.to_string(),
            data_url: bytes.map(|bytes| format!("data:image/png;base64,{}", base64(&bytes))),
            width,
            height,
        }
    }

    pub fn tray_summary(&self) -> String {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let state = &inner.dashboard;
        if state.selection.mode == SelectionMode::Paused {
            return "SIGNAL - paused".to_string();
        }
        if state.selection.amwin_auto_paused {
            return "SIGNAL - paused for compatibility".to_string();
        }
        match state.presence.as_ref() {
            Some(presence) => format!("SIGNAL - {}", presence.display_name),
            None => "SIGNAL - no active selection".to_string(),
        }
    }
}

/// The emergency inhibit is independent of the persisted selection policy. A
/// configuration snapshot may request anything; while inhibited, the effective
/// mode is always `Paused`. Only `apply_pause(false)` clears the atomic first,
/// which is what makes an explicit resume the sole release path.
fn live_activation_blocker(
    capable: bool,
    app_id: Option<&str>,
    owns_runtime: bool,
    paused: bool,
) -> Option<&'static str> {
    if !capable {
        Some("Live publication is not compiled into this build.")
    } else if app_id.map(str::trim).filter(|id| !id.is_empty()).is_none() {
        Some("Add a public Discord application ID before arming live publication.")
    } else if !owns_runtime {
        Some(
            "Another SIGNAL publisher holds the live runtime. Publication is \
             withheld while a competing publisher is active.",
        )
    } else if paused {
        Some("Resume preview before arming live publication.")
    } else {
        None
    }
}

/// Pure unattended-intent evaluation over a config/consent snapshot.
/// Automatic connection is *requested* only by a granted durable record
/// together with a saved Live transport preference; every other input
/// (capability, lease/V1 ownership, pause, first confirmed observation)
/// is evaluated by `lifecycle::evaluate_connection_readiness`.
#[allow(clippy::too_many_arguments)]
fn automatic_connection_intent_for(
    config: &Config,
    consent: &DurableConsent,
    saved_live_requested: bool,
    owns_runtime: bool,
    paused: bool,
    observation_confirmed: bool,
    capable: bool,
) -> lifecycle::ConnectionIntent {
    lifecycle::evaluate_connection_readiness(lifecycle::ConnectionReadinessInputs {
        // The persisted preference, not the runtime-clamped in-memory
        // mode: bootstrap clamps the latter to Mock while unarmed.
        requested: consent.granted && saved_live_requested,
        capable,
        owns_runtime,
        // Post-bootstrap state has verified data roots (profile lease /
        // sandbox validation) before the engine starts.
        ready: true,
        paused,
        app_id: Some(config.discord.effective_app_id()),
        consent: consent.valid_pair(Some(config.discord.effective_app_id())),
        policy_revision: signal_core::config::CURRENT_CONSENT_POLICY_REVISION,
        observation_confirmed,
    })
}

/// Granting durable consent requires only the compile capability and a
/// well-formed configured identity — unlike arming, it does not require
/// an unpaused session, because consent must survive restarts/pauses.
fn live_consent_grant_blocker(capable: bool, app_id: Option<&str>) -> Option<&'static str> {
    if !capable {
        Some("Live publication is not compiled into this build.")
    } else if app_id
        .map(str::trim)
        .filter(|id| signal_core::config::is_valid_app_id(id))
        .is_none()
    {
        Some("Add a public Discord application ID before granting live consent.")
    } else {
        None
    }
}

/// Persist-then-apply grant transition. The in-memory cell is replaced
/// only after the atomic save succeeds, so a write fault rolls back by
/// construction (the previous record — or default-off — stays in force).
fn grant_live_consent_record(
    cell: &Mutex<DurableConsent>,
    capable: bool,
    app_id: Option<&str>,
    consent_file: &Path,
    now_ms: i64,
) -> Result<DurableConsent, Vec<ConfigIssue>> {
    if let Some(message) = live_consent_grant_blocker(capable, app_id) {
        return Err(vec![ConfigIssue {
            field: "liveConsent".into(),
            message: message.to_string(),
            severity: signal_core::config::IssueSeverity::Error,
        }]);
    }
    let app_id = app_id.map(str::trim).unwrap_or_default();
    let record = DurableConsent::granted_for(app_id, now_ms);
    config_store::save_consent(consent_file, &record)?;
    *cell.lock().unwrap_or_else(|e| e.into_inner()) = record.clone();
    Ok(record)
}

/// Persist-then-apply revoke transition: on a successful atomic save the
/// cell becomes the revoked tombstone and the session arm is cleared.
/// On failure neither the cell nor the arm changes.
fn revoke_live_consent_record(
    cell: &Mutex<DurableConsent>,
    consent_file: &Path,
    live_armed: &AtomicBool,
) -> Result<DurableConsent, Vec<ConfigIssue>> {
    let record = DurableConsent::revoked();
    config_store::save_consent(consent_file, &record)?;
    *cell.lock().unwrap_or_else(|e| e.into_inner()) = record.clone();
    live_armed.store(false, Ordering::SeqCst);
    Ok(record)
}

impl DesktopWindow for AppState {
    fn restore(&self) {
        if let Some(window) = self.app.get_webview_window("main") {
            if window.show().is_ok() {
                let _ = window.unminimize();
                let _ = window.set_focus();
                self.note_window_visible();
            }
        }
    }

    fn recreate(&self) {
        // Serialized so a tray click racing the single-instance show event
        // queues at most one build; the closure rechecks on the main thread.
        let _guard = self
            .window_recreate
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if self.exists() {
            self.restore();
            return;
        }
        let app = self.app.clone();
        let spawned = self.app.run_on_main_thread(move || {
            let Some(state) = app.try_state::<Arc<AppState>>() else {
                return;
            };
            if app.get_webview_window("main").is_some() {
                state.restore();
                return;
            }
            // Same configuration and profile WebView data directory as the
            // setup-time build in lib.rs; the engine, monitor, publisher
            // lease, and Discord IPC are untouched by window recreation.
            let Some(window) = app
                .config()
                .app
                .windows
                .iter()
                .find(|window| window.label == "main")
            else {
                state.log(
                    LogLevel::Warn,
                    "window",
                    "dashboard window could not be recreated: missing main window configuration",
                );
                return;
            };
            match tauri::WebviewWindowBuilder::from_config(&app, window).and_then(|builder| {
                builder
                    .data_directory(state.paths().webview_dir.clone())
                    .build()
            }) {
                Ok(window) => {
                    let _ = window.center();
                    state.restore();
                }
                Err(error) => state.log(
                    LogLevel::Warn,
                    "window",
                    &format!("dashboard window could not be recreated: {error}"),
                ),
            }
        });
        if let Err(error) = spawned {
            self.log(
                LogLevel::Warn,
                "window",
                &format!("dashboard window recreation could not be queued: {error}"),
            );
        }
    }

    fn destroy(&self) {
        match self.app.get_webview_window("main") {
            Some(window) => match window.destroy() {
                Ok(()) => self.note_window_destroyed(),
                Err(error) => self.log(
                    LogLevel::Warn,
                    "window",
                    &format!("dashboard window could not be destroyed: {error}"),
                ),
            },
            None => self.note_window_destroyed(),
        }
    }

    fn quit(&self) {
        crate::tray::request_quit(&self.app);
    }

    fn exists(&self) -> bool {
        self.app.get_webview_window("main").is_some()
    }
}

pub(crate) fn session_transport(live_armed: bool, requested: TransportMode) -> TransportMode {
    if live_armed {
        signal_core::capabilities::effective_transport(requested)
    } else {
        TransportMode::Mock
    }
}

fn effective_selection_mode(inhibited: bool, requested: SelectionMode) -> SelectionMode {
    if inhibited || requested == SelectionMode::Paused {
        SelectionMode::Paused
    } else {
        requested
    }
}

const CATALOG_TTL_MS: i64 = 10 * 60 * 1_000;

fn catalog_view(
    result: signal_core::universal::InstalledCatalog,
    error: Option<String>,
) -> InstalledCatalogView {
    InstalledCatalogView {
        entries: result.entries,
        scanned_at_ms: result.scanned_at_ms,
        partial: result.partial,
        skipped: result.skipped,
        errors: result.errors,
        error,
    }
}

/// Minimal, dependency-free base64 for local PNG data URLs. This is encoding,
/// not encryption; the bytes are a locally extracted icon, never a secret.
fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let combined = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((combined >> 18) & 63) as usize] as char);
        out.push(TABLE[((combined >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((combined >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(combined & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observation_fixture(key: &str) -> AppObservation {
        AppObservation {
            key: key.to_string(),
            display_name: key.to_string(),
            exe_name: format!("{key}.exe"),
            exe_path: format!(r"C:\Apps\{key}.exe"),
            company: "ACME".to_string(),
            package_family: None,
        }
    }

    #[test]
    fn catalog_scan_overflow_evicts_only_catalog_entries() {
        let mut store = ObservationStore::default();
        store.note_catalog((0..700).map(|i| observation_fixture(&format!("cat{i}"))));
        assert_eq!(store.catalog.len(), MAX_CATALOG_OBSERVATIONS);
        // The newest scan batch survives; the oldest catalog rows go.
        assert!(store.get("cat699").is_some());
        assert!(store.get("cat0").is_none());
        // A batch larger than the cap keeps the last cap entries only.
        store.note_catalog((0..900).map(|i| observation_fixture(&format!("big{i}"))));
        assert_eq!(store.catalog.len(), MAX_CATALOG_OBSERVATIONS);
        assert!(store.get("big899").is_some());
        assert!(store.get("cat699").is_none());
    }

    #[test]
    fn running_observations_survive_a_full_catalog() {
        let mut store = ObservationStore::default();
        store.note_catalog((0..700).map(|i| observation_fixture(&format!("cat{i}"))));
        // A newly opened app observed after the scan must not be dropped.
        store.note_running([observation_fixture("live-app")]);
        let live = store.get("live-app").expect("running observation kept");
        assert_eq!(live.exe_path, r"C:\Apps\live-app.exe");
        // Running observations shadow catalog rows for the same key, and
        // a later catalog row never downgrades the fresher running one.
        let mut stale = observation_fixture("live-app");
        stale.exe_path = r"C:\Stale\live-app.exe".to_string();
        store.note_catalog([stale]);
        assert_eq!(
            store.get("live-app").unwrap().exe_path,
            r"C:\Apps\live-app.exe"
        );
        // Empty keys are ignored in both partitions.
        store.note_running([observation_fixture("")]);
        store.note_catalog([observation_fixture("")]);
        assert!(store.get("").is_none());
    }

    #[test]
    fn catalog_scan_cannot_starve_running_app_observations() {
        let (dir, paths) = bootstrap_fixture("observation-partition", DurableConsent::default());
        let state = AppState::bootstrap(bootstrap_test_app(), paths, None, false).unwrap();
        state.note_catalog_observations(
            (0..700).map(|i| observation_fixture(&format!("exe:cat{i}.exe"))),
        );
        // Engine discovery notes the just-opened app afterwards; with the
        // old shared 600-entry cap this insert was silently dropped.
        state.note_observations([observation_fixture("exe:live.exe")]);
        let live = state
            .observation("exe:live.exe")
            .expect("live observation must resolve after a catalog scan");
        assert_eq!(live.exe_path, r"C:\Apps\exe:live.exe.exe");
        assert!(state.observation("exe:cat699.exe").is_some());
        assert!(state.observation("exe:cat0.exe").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn earlier_clear_completion_cannot_remove_a_new_handoff() {
        let mut handoff = ClearHandoff::default();
        let first = handoff.begin(1_000);
        let second = handoff.begin(1_001);
        handoff.finish(first);
        assert_eq!(handoff.requested_at, Some(1_001));
        handoff.finish(second);
        assert_eq!(handoff.requested_at, None);
    }

    #[cfg(not(feature = "live-discord"))]
    #[test]
    fn unarmed_or_incapable_sessions_stay_on_mock() {
        assert_eq!(
            session_transport(false, TransportMode::Live),
            TransportMode::Mock
        );
        assert_eq!(
            session_transport(false, TransportMode::Mock),
            TransportMode::Mock
        );
        assert_eq!(
            session_transport(true, TransportMode::Live),
            TransportMode::Mock,
            "the compile boundary still wins"
        );
    }

    #[cfg(feature = "live-discord")]
    #[test]
    fn live_capability_requires_the_session_arm() {
        assert_eq!(
            session_transport(false, TransportMode::Live),
            TransportMode::Mock
        );
        assert_eq!(
            session_transport(true, TransportMode::Live),
            TransportMode::Live
        );
        assert_eq!(
            session_transport(true, TransportMode::Mock),
            TransportMode::Mock
        );
    }

    #[test]
    fn live_activation_fails_closed_without_capability_identity_or_resume() {
        assert!(
            live_activation_blocker(false, Some("123456789012345678"), true, false)
                .unwrap()
                .contains("not compiled")
        );
        assert!(live_activation_blocker(true, None, true, false)
            .unwrap()
            .contains("application ID"));
        assert!(live_activation_blocker(true, Some(" "), true, false)
            .unwrap()
            .contains("application ID"));
        // Without runtime ownership (lease held by another publisher or a
        // competing frozen V1 detected), arming is withheld even when
        // identity is present and the session is resumed.
        assert!(
            live_activation_blocker(true, Some("123456789012345678"), false, false)
                .unwrap()
                .contains("publisher")
        );
        assert!(
            live_activation_blocker(true, Some("123456789012345678"), false, true)
                .unwrap()
                .contains("publisher")
        );
        assert!(
            live_activation_blocker(true, Some("123456789012345678"), true, true)
                .unwrap()
                .contains("Resume")
        );
        assert_eq!(
            live_activation_blocker(true, Some("123456789012345678"), true, false),
            None
        );
    }

    fn consent_test_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "signal-consent-state-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn live_consent_grant_requires_capability_and_valid_identity() {
        assert!(
            live_consent_grant_blocker(false, Some("111111111111111111"))
                .unwrap()
                .contains("not compiled")
        );
        assert!(live_consent_grant_blocker(true, None)
            .unwrap()
            .contains("application ID"));
        assert!(live_consent_grant_blocker(true, Some("abc"))
            .unwrap()
            .contains("application ID"));
        assert_eq!(
            live_consent_grant_blocker(true, Some("111111111111111111")),
            None
        );
    }

    #[test]
    fn grant_record_persists_then_applies_and_rolls_back_on_write_fault() {
        let dir = consent_test_dir("grant");
        let path = dir.join("consent.json");
        let cell = Mutex::new(DurableConsent::default());

        assert!(
            grant_live_consent_record(&cell, false, Some("111111111111111111"), &path, 100)
                .is_err()
        );
        assert_eq!(*cell.lock().unwrap(), DurableConsent::default());
        assert!(!path.exists());

        let record =
            grant_live_consent_record(&cell, true, Some("111111111111111111"), &path, 100).unwrap();
        assert!(record.is_valid_for(Some("111111111111111111")));
        assert_eq!(*cell.lock().unwrap(), record);
        assert_eq!(config_store::load_consent(&path).consent, record);

        // Block the atomic temp path: the failed grant must roll back.
        std::fs::create_dir(path.with_extension(format!("tmp-{}", std::process::id()))).unwrap();
        assert!(
            grant_live_consent_record(&cell, true, Some("222222222222222222"), &path, 200).is_err()
        );
        assert_eq!(*cell.lock().unwrap(), record);
        assert_eq!(config_store::load_consent(&path).consent, record);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn revoke_record_clears_cell_and_arm_only_after_persist() {
        let dir = consent_test_dir("revoke");
        let path = dir.join("consent.json");
        let granted = DurableConsent::granted_for("111111111111111111", 100);
        config_store::save_consent(&path, &granted).unwrap();
        let cell = Mutex::new(granted);
        let armed = AtomicBool::new(true);

        // Write fault: neither the cell nor the arm may change.
        let blocked = path.with_extension(format!("tmp-{}", std::process::id()));
        std::fs::create_dir(&blocked).unwrap();
        assert!(revoke_live_consent_record(&cell, &path, &armed).is_err());
        assert!(cell.lock().unwrap().granted);
        assert!(armed.load(Ordering::SeqCst));
        std::fs::remove_dir(&blocked).unwrap();

        let record = revoke_live_consent_record(&cell, &path, &armed).unwrap();
        assert!(!record.granted);
        assert!(!cell.lock().unwrap().granted);
        assert!(!armed.load(Ordering::SeqCst));
        assert!(!config_store::load_consent(&path).consent.granted);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dashboard_environment_reports_effective_consent_only() {
        let mut config = Config::default();
        config.discord.app_id = Some("111111111111111111".into());
        let matching = DurableConsent::granted_for("111111111111111111", 100);
        let dashboard = DashboardState::initial(config.clone(), Vec::new(), &matching, false);
        assert!(dashboard.environment.live_consent_granted);
        assert_eq!(
            dashboard.environment.live_consent_app_id.as_deref(),
            Some("111111111111111111")
        );

        let other = DurableConsent::granted_for("222222222222222222", 100);
        let dashboard = DashboardState::initial(config, Vec::new(), &other, false);
        assert!(!dashboard.environment.live_consent_granted);
    }

    #[test]
    fn fresh_install_consent_resolves_against_builtin_app_id() {
        // No custom override stored: consent granted for the built-in
        // SIGNAL ID is effective; a grant for any other ID is not.
        let config = Config::default();
        assert!(config.discord.app_id.is_none());
        let builtin = DurableConsent::granted_for(
            signal_core::config::DEFAULT_DISCORD_APPLICATION_ID,
            100,
        );
        let dashboard = DashboardState::initial(config.clone(), Vec::new(), &builtin, false);
        assert!(dashboard.environment.live_consent_granted);
        assert!(dashboard.connection.app_id_configured);

        let other = DurableConsent::granted_for("222222222222222222", 100);
        let dashboard = DashboardState::initial(config, Vec::new(), &other, false);
        assert!(!dashboard.environment.live_consent_granted);
        assert!(dashboard.connection.app_id_configured);
    }

    fn bootstrap_test_app() -> tauri::AppHandle {
        static APP: std::sync::OnceLock<tauri::AppHandle> = std::sync::OnceLock::new();
        APP.get_or_init(|| {
            tauri::Builder::default()
                .any_thread()
                .build(tauri::generate_context!())
                .expect("test app builds")
                .handle()
                .clone()
        })
        .clone()
    }

    fn bootstrap_fixture(label: &str, consent: DurableConsent) -> (PathBuf, AppPaths) {
        let dir = consent_test_dir(label);
        let config_path = dir.join("config").join("config.json");
        let mut config = Config::default();
        config.discord.mode = TransportMode::Live;
        config.discord.app_id = Some("111111111111111111".into());
        config.experience.onboarding_completed = true;
        config_store::save(&config_path, &config).unwrap();
        config_store::save_consent(&config_store::consent_path(&config_path), &consent).unwrap();
        (dir.clone(), AppPaths::from_root(dir))
    }

    #[test]
    fn bootstrap_with_persisted_live_and_consent_waits_then_becomes_eligible() {
        use crate::lifecycle::ConnectionIntent;

        let granted = DurableConsent::granted_for("111111111111111111", 100);
        let (dir, paths) = bootstrap_fixture("bootstrap-live", granted);
        let state = AppState::bootstrap(bootstrap_test_app(), paths.clone(), None, true).unwrap();

        // Starts unarmed on the clamped Mock runtime mode...
        assert!(!state.is_live_armed());
        let dashboard = state.dashboard();
        assert_eq!(dashboard.config.discord.mode, TransportMode::Mock);
        assert!(dashboard.environment.live_consent_granted);
        assert!(state.saved_live_requested.load(Ordering::SeqCst));
        // ...but the persisted preference survives the clamp: with the lease
        // held but the first observation still outstanding, live builds wait.
        // Incapable builds stay Unavailable.
        let expected_initial = if signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED {
            ConnectionIntent::WaitingForObservation
        } else {
            ConnectionIntent::Unavailable
        };
        assert_eq!(
            dashboard.environment.automatic_connection_intent,
            expected_initial
        );

        // An unrelated save while unarmed/waiting must not erase the
        // persisted Live preference on disk or in memory.
        state
            .edit_config(|config| {
                config.appearance.density = signal_core::config::Density::Comfortable;
                Ok(())
            })
            .unwrap();
        assert!(!state.is_live_armed());
        assert!(state.saved_live_requested.load(Ordering::SeqCst));
        assert_eq!(
            config_store::load(&paths.config_file).config.discord.mode,
            TransportMode::Live
        );

        // First confirmed observation (no competing V1): eligible.
        state.note_competing_publisher(false);
        let expected = if signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED {
            ConnectionIntent::Eligible
        } else {
            ConnectionIntent::Unavailable
        };
        assert_eq!(
            state.dashboard().environment.automatic_connection_intent,
            expected
        );
        assert_eq!(state.evaluate_automatic_connection_intent(), expected);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn enable_live_session_retries_the_publisher_lease_once_the_holder_exits() {
        use crate::lifecycle::PublisherLeaseOutcome;
        use crate::platform::instance::{
            try_acquire_named, unique_test_publisher_lease_name, PublisherLeaseSlot,
        };

        let granted = DurableConsent::granted_for("111111111111111111", 100);
        let (dir, paths) = bootstrap_fixture("bootstrap-lease-retry", granted);
        // Startup-contended: no lease held, and an isolated test mutex name
        // so a real running SIGNAL instance cannot affect this test.
        let state = AppState::bootstrap(bootstrap_test_app(), paths.clone(), None, false).unwrap();
        let name = unique_test_publisher_lease_name();
        *state
            .publisher_lease_slot
            .lock()
            .unwrap_or_else(|error| error.into_inner()) =
            PublisherLeaseSlot::with_name(&name, None);

        let holder = match try_acquire_named(&name) {
            PublisherLeaseOutcome::Acquired(guard) => guard,
            PublisherLeaseOutcome::HeldByOther => panic!("holder acquisition must succeed"),
        };
        assert!(!state.publisher_lease_held.load(Ordering::SeqCst));
        assert!(state.enable_live_session().is_err());
        assert!(!state.is_live_armed());
        assert!(!state.owns_runtime());

        // The other instance exits: the next explicit arming attempt
        // retries acquisition and may go live.
        drop(holder);
        if signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED {
            state.enable_live_session().unwrap();
            assert!(state.is_live_armed());
        } else {
            // The retry still acquires the lease before the compile
            // capability blocker rejects arming in this build flavour.
            assert!(state.enable_live_session().is_err());
            assert!(!state.is_live_armed());
        }
        assert!(state.publisher_lease_held.load(Ordering::SeqCst));
        assert!(state
            .publisher_lease_slot
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .try_acquire());
        assert!(state.owns_runtime());
        assert!(state.dashboard().environment.publisher_lease_held);
        assert!(state.dashboard().environment.owns_runtime);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn explicit_mock_switch_and_revoke_return_intent_to_off() {
        use crate::lifecycle::ConnectionIntent;

        let granted = DurableConsent::granted_for("111111111111111111", 100);
        let (dir, paths) = bootstrap_fixture("bootstrap-off", granted);
        let state = AppState::bootstrap(bootstrap_test_app(), paths.clone(), None, true).unwrap();
        state.note_competing_publisher(false);

        // Explicit switch to Mock while armed clears the preference.
        state.live_armed.store(true, Ordering::SeqCst);
        state
            .edit_config(|config| {
                config.discord.mode = TransportMode::Mock;
                Ok(())
            })
            .unwrap();
        assert!(!state.saved_live_requested.load(Ordering::SeqCst));
        assert_eq!(
            config_store::load(&paths.config_file).config.discord.mode,
            TransportMode::Mock
        );
        assert_eq!(
            state.dashboard().environment.automatic_connection_intent,
            ConnectionIntent::Off
        );

        // Switch back to Live (unarmed incoming-Live path, valid in both
        // build flavours), then revoke: preference and arm cleared.
        state.live_armed.store(false, Ordering::SeqCst);
        state
            .edit_config(|config| {
                config.discord.mode = TransportMode::Live;
                Ok(())
            })
            .unwrap();
        assert!(state.saved_live_requested.load(Ordering::SeqCst));
        state.revoke_live_consent().unwrap();
        assert!(!state.saved_live_requested.load(Ordering::SeqCst));
        assert!(!state.is_live_armed());
        assert!(
            !config_store::load_consent(&config_store::consent_path(&paths.config_file))
                .consent
                .granted
        );
        assert_eq!(
            state.dashboard().environment.automatic_connection_intent,
            ConnectionIntent::Off
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn automatic_intent_matrix_requires_consent_lease_observation_and_resume() {
        use crate::lifecycle::ConnectionIntent;

        let mut config = Config::default();
        config.discord.mode = TransportMode::Live;
        config.discord.app_id = Some("111111111111111111".into());
        let granted = DurableConsent::granted_for("111111111111111111", 100);
        // (config, consent, saved_live, owns, paused, observed, capable)
        let intent = |consent: &DurableConsent,
                      saved_live: bool,
                      owns: bool,
                      paused: bool,
                      observed: bool,
                      capable: bool| {
            automatic_connection_intent_for(
                &config, consent, saved_live, owns, paused, observed, capable,
            )
        };

        // Eligible only with every gate satisfied.
        assert_eq!(
            intent(&granted, true, true, false, true, true),
            ConnectionIntent::Eligible
        );
        // No durable consent: not requested.
        assert_eq!(
            intent(&DurableConsent::default(), true, true, false, true, true),
            ConnectionIntent::Off
        );
        // Revoked record: not requested.
        assert_eq!(
            intent(&DurableConsent::revoked(), true, true, false, true, true),
            ConnectionIntent::Off
        );
        // No saved Live preference: not requested.
        assert_eq!(
            intent(&granted, false, true, false, true, true),
            ConnectionIntent::Off
        );
        // The runtime-clamped in-memory mode must not gate the request:
        // saved preference true with a Mock runtime config still arms.
        let mut clamped = config.clone();
        clamped.discord.mode = TransportMode::Mock;
        assert_eq!(
            automatic_connection_intent_for(&clamped, &granted, true, true, false, true, true),
            ConnectionIntent::Eligible
        );
        // Default (incapable) build: unavailable.
        assert_eq!(
            intent(&granted, true, true, false, true, false),
            ConnectionIntent::Unavailable
        );
        // Lease contended / competing V1 (owns_runtime false): withheld.
        assert_eq!(
            intent(&granted, true, false, false, true, true),
            ConnectionIntent::Withheld
        );
        // Paused: withheld.
        assert_eq!(
            intent(&granted, true, true, true, true, true),
            ConnectionIntent::Withheld
        );
        // No confirmed first observation yet: waiting (startup race guard).
        assert_eq!(
            intent(&granted, true, true, false, false, true),
            ConnectionIntent::WaitingForObservation
        );
        // Consent bound to another identity: withheld.
        let mismatched = DurableConsent::granted_for("222222222222222222", 100);
        assert_eq!(
            intent(&mismatched, true, true, false, true, true),
            ConnectionIntent::Withheld
        );
        // Stale policy revision: withheld.
        let mut stale = granted.clone();
        stale.policy_revision = signal_core::config::CURRENT_CONSENT_POLICY_REVISION - 1;
        assert_eq!(
            intent(&stale, true, true, false, true, true),
            ConnectionIntent::Withheld
        );
    }

    #[test]
    fn config_snapshot_cannot_lift_the_emergency_inhibit() {
        for requested in [
            SelectionMode::Foreground,
            SelectionMode::Pinned,
            SelectionMode::ActiveAgent,
            SelectionMode::Priority,
        ] {
            assert_eq!(
                effective_selection_mode(true, requested),
                SelectionMode::Paused,
                "an inhibited app must stay paused for {requested:?}"
            );
        }
    }

    #[test]
    fn explicit_pause_is_also_an_inhibit() {
        assert_eq!(
            effective_selection_mode(false, SelectionMode::Paused),
            SelectionMode::Paused
        );
    }

    #[test]
    fn only_a_cleared_inhibit_allows_a_new_selection_mode() {
        assert_eq!(
            effective_selection_mode(false, SelectionMode::Pinned),
            SelectionMode::Pinned
        );
    }

    // LibreWolf is deliberately not a built-in profile: a universal rule
    // for a built-in-owned exe (e.g. zen.exe) is shadowed by the registry
    // duplicate rule and would never appear in `detected`.
    fn fixture_browser_universal(enabled: bool, display_name: &str) -> signal_core::config::UniversalApp {
        signal_core::config::UniversalApp {
            key: "exe:librewolf.exe#mozilla-corporation".to_string(),
            display_name: display_name.to_string(),
            exe_names: vec!["librewolf.exe".to_string()],
            company: Some("Mozilla Corporation".to_string()),
            install_dir_hint: Some(r"C:\Apps\LibreWolf".to_string()),
            category: signal_core::model::Category::Browser,
            activity_label: "Browsing the web".to_string(),
            enabled,
            priority: 10,
            ..Default::default()
        }
    }

    fn fixture_browser_running() -> signal_core::universal::RunningApp {
        signal_core::universal::RunningApp {
            key: "exe:librewolf.exe#mozilla-corporation".to_string(),
            display_name: "LibreWolf".to_string(),
            exe_name: "librewolf.exe".to_string(),
            category: signal_core::model::Category::Browser,
            configured: false,
            enabled: false,
            profile_id: None,
            source: signal_core::identity::AppSource::Universal,
            window_count: 1,
            process_count: 2,
            foreground: true,
            session_start_ms: Some(1_000),
            package_family: None,
            identity: signal_core::identity::IdentityConfidence::VerifiedMetadata,
            exe_path: r"C:\Apps\LibreWolf\librewolf.exe".to_string(),
            company: "Mozilla Corporation".to_string(),
        }
    }

    #[test]
    fn config_reconciliation_updates_detected_and_running_membership() {
        let profile_id =
            signal_core::identity::profile_id_for_key("exe:librewolf.exe#mozilla-corporation");
        let mut config = Config::default();
        config
            .universal_apps
            .push(fixture_browser_universal(false, "LibreWolf"));
        let mut dashboard = DashboardState::initial(
            config.clone(),
            Vec::new(),
            &DurableConsent::default(),
            false,
        );
        dashboard.running.push(fixture_browser_running());

        reconcile_dashboard_derived(&mut dashboard, &config);
        let detected = dashboard
            .detected
            .iter()
            .find(|app| app.profile_id == profile_id)
            .expect("new universal rule should be in detected");
        assert!(detected.running);
        assert!(!detected.enabled);
        let running = dashboard
            .running
            .iter()
            .find(|app| app.key == "exe:librewolf.exe#mozilla-corporation")
            .expect("running row should remain");
        assert!(running.configured);
        assert!(!running.enabled);
        assert_eq!(running.profile_id.as_deref(), Some(profile_id.as_str()));
        assert_eq!(running.display_name, "LibreWolf");

        config.universal_apps[0].enabled = true;
        config.universal_apps[0].display_name = "Zen Browser Custom".to_string();
        reconcile_dashboard_derived(&mut dashboard, &config);
        let detected = dashboard
            .detected
            .iter()
            .find(|app| app.profile_id == profile_id)
            .unwrap();
        assert!(detected.enabled);
        assert_eq!(detected.display_name, "Zen Browser Custom");
        let running = dashboard
            .running
            .iter()
            .find(|app| app.key == "exe:librewolf.exe#mozilla-corporation")
            .unwrap();
        assert!(running.enabled);
        assert_eq!(running.display_name, "Zen Browser Custom");

        config.universal_apps.clear();
        reconcile_dashboard_derived(&mut dashboard, &config);
        assert!(!dashboard
            .detected
            .iter()
            .any(|app| app.profile_id == profile_id));
        let running = dashboard
            .running
            .iter()
            .find(|app| app.key == "exe:librewolf.exe#mozilla-corporation")
            .unwrap();
        assert!(!running.configured);
        assert!(!running.enabled);
        assert_eq!(running.profile_id, None);
    }

    #[test]
    fn hidden_running_projection_keeps_the_detected_anchor_across_saves() {
        let mut config = Config::default();
        let app = fixture_browser_universal(true, "Fixture");
        let id = app.profile_id();
        config.universal_apps.push(app);
        let mut dashboard = DashboardState::initial(
            config.clone(),
            Vec::new(),
            &DurableConsent::default(),
            false,
        );
        dashboard.running.push(fixture_browser_running());
        config.discovery.show_running_apps = false;
        for _ in 0..2 {
            reconcile_dashboard_derived(&mut dashboard, &config);
            assert!(dashboard.running.is_empty());
            let detected = dashboard
                .detected
                .iter()
                .find(|app| app.profile_id == id)
                .unwrap();
            assert!(detected.running);
            assert_eq!(detected.session_start_ms, Some(1_000));
        }
    }

    #[test]
    fn config_reconciliation_clears_a_disabled_selected_profile() {
        let profile_id =
            signal_core::identity::profile_id_for_key("exe:librewolf.exe#mozilla-corporation");
        let mut config = Config::default();
        config
            .universal_apps
            .push(fixture_browser_universal(true, "LibreWolf"));
        let mut dashboard = DashboardState::initial(
            config.clone(),
            Vec::new(),
            &DurableConsent::default(),
            false,
        );
        dashboard.running.push(fixture_browser_running());
        reconcile_dashboard_derived(&mut dashboard, &config);
        dashboard.selection.current_profile_id = Some(profile_id.clone());

        config.universal_apps[0].enabled = false;
        reconcile_dashboard_derived(&mut dashboard, &config);
        assert_eq!(dashboard.selection.current_profile_id, None);
        assert!(dashboard.presence.is_none());
        assert!(dashboard
            .selection
            .reason
            .contains("waiting for arbitration"));
    }

    #[test]
    fn config_reconciliation_is_stable_across_rapid_enable_cycles() {
        let profile_id =
            signal_core::identity::profile_id_for_key("exe:librewolf.exe#mozilla-corporation");
        let mut config = Config::default();
        config
            .universal_apps
            .push(fixture_browser_universal(true, "LibreWolf"));
        let mut dashboard = DashboardState::initial(
            config.clone(),
            Vec::new(),
            &DurableConsent::default(),
            false,
        );
        dashboard.running.push(fixture_browser_running());
        for enabled in [true, false, true, false, true] {
            config.universal_apps[0].enabled = enabled;
            reconcile_dashboard_derived(&mut dashboard, &config);
            let detected = dashboard
                .detected
                .iter()
                .find(|app| app.profile_id == profile_id)
                .unwrap();
            let running = dashboard
                .running
                .iter()
                .find(|app| app.key == "exe:librewolf.exe#mozilla-corporation")
                .unwrap();
            assert_eq!(detected.enabled, enabled);
            assert_eq!(running.enabled, enabled);
            assert!(running.configured);
        }
    }

    fn startup_state_fixture(label: &str) -> (PathBuf, AppPaths, Arc<AppState>) {
        let dir = consent_test_dir(label);
        let paths = AppPaths::from_root(dir.clone());
        let mut config = Config::default();
        config.experience.onboarding_completed = true;
        config_store::save(&paths.config_file, &config).unwrap();
        let state = AppState::bootstrap(bootstrap_test_app(), paths.clone(), None, false).unwrap();
        (dir, paths, state)
    }

    #[test]
    fn startup_config_save_failure_rolls_back_registry_mutation() {
        use crate::platform::startup::test_support::FakeStartup;
        use crate::platform::startup::{LaunchRegistration, Registration};

        let (dir, paths, state) = startup_state_fixture("startup-rollback");
        let blocked = paths
            .config_file
            .with_extension(format!("tmp-{}", std::process::id()));
        let mut fake = FakeStartup::absent();

        std::fs::create_dir(&blocked).unwrap();
        let error = state
            .set_startup_enabled_with_adapter(&mut fake, true)
            .unwrap_err();
        assert!(error.contains("could not"), "{error}");
        assert_eq!(fake.inspect(), Ok(Registration::Absent));
        assert_eq!(fake.writes, 2, "enable write and rollback delete");
        assert!(!state.config().startup.enabled);
        assert!(!state.dashboard().config.startup.enabled);
        assert!(!state.dashboard().environment.startup_registered);
        assert!(
            !config_store::load(&paths.config_file)
                .config
                .startup
                .enabled
        );
        std::fs::remove_dir(&blocked).unwrap();

        let dashboard = state
            .set_startup_enabled_with_adapter(&mut fake, true)
            .unwrap();
        assert_eq!(fake.inspect(), Ok(Registration::Owned));
        assert!(dashboard.config.startup.enabled);
        assert!(dashboard.environment.startup_registered);
        assert!(
            config_store::load(&paths.config_file)
                .config
                .startup
                .enabled
        );

        std::fs::create_dir(&blocked).unwrap();
        let error = state
            .set_startup_enabled_with_adapter(&mut fake, false)
            .unwrap_err();
        assert!(error.contains("could not"), "{error}");
        assert_eq!(fake.inspect(), Ok(Registration::Owned));
        assert!(state.config().startup.enabled);
        assert!(state.dashboard().environment.startup_registered);
        assert!(
            config_store::load(&paths.config_file)
                .config
                .startup
                .enabled
        );
        std::fs::remove_dir(&blocked).unwrap();

        let dashboard = state
            .set_startup_enabled_with_adapter(&mut fake, false)
            .unwrap();
        assert_eq!(fake.inspect(), Ok(Registration::Absent));
        assert!(!dashboard.config.startup.enabled);
        assert!(!dashboard.environment.startup_registered);
        assert!(
            !config_store::load(&paths.config_file)
                .config
                .startup
                .enabled
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn startup_mutation_requires_a_reusable_localappdata_profile_in_any_build() {
        let (dir, paths, state) = startup_state_fixture("startup-gate");
        // Disposable run (no reusable profile): refused in every build.
        assert!(!state.startup_change_allowed());
        assert!(!state.dashboard().environment.startup_change_allowed);
        assert_eq!(
            state.set_startup_enabled(true).unwrap_err(),
            STARTUP_DISABLED
        );
        assert_eq!(
            state.set_startup_enabled(false).unwrap_err(),
            STARTUP_DISABLED
        );
        assert!(!state.config().startup.enabled);

        // Reusable LocalAppData profile (the fixture root defaults to the
        // localappdata mode): allowed regardless of the live-discord
        // compile feature. Read-only inspection only here; the fixture
        // entry is absent/conflicting, so registered stays false.
        let reusable_state = AppState::bootstrap(
            bootstrap_test_app(),
            paths,
            Some("fixture-reusable".into()),
            false,
        )
        .unwrap();
        assert!(reusable_state.startup_change_allowed());
        assert!(reusable_state.dashboard().environment.startup_change_allowed);
        assert!(!reusable_state.dashboard().environment.startup_registered);

        // Portable storage: reusable, but refused with a mode-specific
        // message and never reaches the registry.
        let portable_dir = consent_test_dir("startup-portable");
        let mut portable_paths = AppPaths::from_root(portable_dir.clone());
        portable_paths.data_root_mode = "portable";
        config_store::save(&portable_paths.config_file, &Config::default()).unwrap();
        let portable_state = AppState::bootstrap(
            bootstrap_test_app(),
            portable_paths,
            Some("fixture-reusable".into()),
            false,
        )
        .unwrap();
        assert!(!portable_state.startup_change_allowed());
        assert_eq!(
            portable_state.set_startup_enabled(true).unwrap_err(),
            "Startup registration is unavailable for portable storage. Launch SIGNAL with LocalAppData storage to enable it."
        );

        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&portable_dir);
    }

    #[test]
    fn bootstrap_keeps_persisted_startup_preference_without_reconciling_registry() {
        let dir = consent_test_dir("startup-bootstrap");
        let paths = AppPaths::from_root(dir.clone());
        let mut config = Config::default();
        config.startup.enabled = true;
        config_store::save(&paths.config_file, &config).unwrap();
        let state = AppState::bootstrap(bootstrap_test_app(), paths, None, false).unwrap();
        assert!(state.config().startup.enabled);
        assert!(!state.dashboard().environment.startup_change_allowed);
        assert!(!state.dashboard().environment.startup_registered);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn persisted_mode_stays_paused_for_every_stale_active_mode() {
        let dir = std::env::temp_dir().join(format!(
            "signal-state-persist-{}-{}",
            std::process::id(),
            now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        for requested in [
            SelectionMode::Foreground,
            SelectionMode::ActiveAgent,
            SelectionMode::Priority,
        ] {
            let mut config = Config::default();
            config.selection.mode = requested;
            config.selection.mode = effective_selection_mode(true, config.selection.mode);
            config_store::save(&path, &config).unwrap();
            let saved: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(
                saved["selection"]["mode"], "paused",
                "a stale {requested:?} snapshot must persist the emergency pause"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
