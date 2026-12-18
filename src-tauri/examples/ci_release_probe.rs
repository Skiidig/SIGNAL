#[cfg(windows)]
#[allow(dead_code)]
#[path = "../src/persistence.rs"]
mod persistence;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "../src/config_store.rs"]
mod config_store;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "../src/preview_profile.rs"]
mod preview_profile;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "../src/platform/windows/startup.rs"]
mod startup;

#[cfg(all(windows, target_arch = "x86_64"))]
const EXPECTED_RUNNER_ARCH: &str = "X64";
#[cfg(all(windows, target_arch = "aarch64"))]
const EXPECTED_RUNNER_ARCH: &str = "ARM64";
#[cfg(all(
    windows,
    not(any(target_arch = "x86_64", target_arch = "aarch64"))
))]
compile_error!("unsupported Windows release probe architecture");

#[cfg(windows)]
fn main() {
    use signal_core::config::{Config, TransportMode};
    use std::{env, path::PathBuf};

    assert_eq!(env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    assert_eq!(
        env::var("RUNNER_ARCH").as_deref(),
        Ok(EXPECTED_RUNNER_ARCH)
    );
    let config_file = PathBuf::from(env::var_os("LOCALAPPDATA").expect("runner local app data"))
        .join("SIGNAL")
        .join("profiles")
        .join("profile-daily")
        .join("config")
        .join("config.json");

    match env::args().nth(1).as_deref() {
        Some("enable") => {
            assert!(!startup::is_registered(Some("daily")));
            let mut adapter =
                startup::WindowsStartup::for_profile("daily").expect("startup adapter");
            startup::reconcile(&mut adapter, true).expect("register startup in the runner");
            assert!(startup::is_registered(Some("daily")));
        }
        Some("disable") => {
            let mut adapter =
                startup::WindowsStartup::for_profile("daily").expect("startup adapter");
            startup::reconcile(&mut adapter, false).expect("remove startup in the runner");
            assert!(!startup::is_registered(Some("daily")));
        }
        Some("seed") => {
            let mut config = Config::default();
            config.selection.switch_debounce_ms = 2345;
            config.startup.enabled = true;
            config_store::save(&config_file, &config).expect("save the synthetic upgrade settings");
        }
        Some("verify") => {
            let loaded = config_store::load(&config_file);
            assert!(loaded.issues.is_empty() && loaded.recovered_from.is_none());
            #[allow(clippy::assertions_on_constants)]
            {
                assert!(
                    signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED,
                    "release builds must enable the live-discord feature"
                );
            }
            // The seeded default launch mode stays Mock until a session is
            // explicitly armed, even in live-capable release builds.
            assert_eq!(loaded.config.discord.mode, TransportMode::Mock);
            assert_eq!(loaded.config.selection.switch_debounce_ms, 2345);
            assert!(loaded.config.startup.enabled);
        }
        _ => panic!("unknown acceptance probe operation"),
    }
}

#[cfg(not(windows))]
fn main() {
    panic!("the release acceptance probe requires a hosted Windows runner");
}
