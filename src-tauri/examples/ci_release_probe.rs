#[cfg(windows)]
#[path = "../src/config_store.rs"]
mod config_store;
#[cfg(windows)]
#[path = "../src/platform/windows/startup.rs"]
mod startup;

#[cfg(windows)]
fn main() {
    use signal_core::config::{Config, TransportMode};
    use std::{env, path::PathBuf};

    assert_eq!(env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    assert_eq!(env::var("RUNNER_ARCH").as_deref(), Ok("X64"));
    let config_file = PathBuf::from(env::var_os("APPDATA").expect("runner roaming app data"))
        .join("SIGNAL")
        .join("config.json");

    match env::args().nth(1).as_deref() {
        Some("enable") => {
            assert!(!startup::is_registered());
            startup::apply(true).expect("register startup in the runner");
            assert!(startup::is_registered());
        }
        Some("disable") => {
            startup::apply(false).expect("remove startup in the runner");
            assert!(!startup::is_registered());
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
