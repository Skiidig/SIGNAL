//! Standalone integration tests and micro-benchmarks for the built-in
//! application profile catalog, Tier-1/Tier-2 icon and manifest consistency,
//! default icon resolution, discovery grouping, and arbitration latency.
//!
//! Run with:
//! `cargo test -p signal-core --test registry_icon_bench -- --nocapture`

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use signal_core::arbitration::{Arbiter, ArbitrationInput, Candidate};
use signal_core::config::{
    ArtworkConfig, Config, PrivacyConfig, DEFAULT_DISCORD_APPLICATION_ID, MAX_PRIORITY,
    MIN_PRIORITY,
};
use signal_core::discovery::{DiscoverySnapshot, ProcessEntry};
use signal_core::icon::{
    is_valid_icon_url, resolve_app_icon, tier1_cdn_icon_url, tier2_icon_url,
    DEFAULT_SIGNAL_ASSET_KEY, TIER1_CDN_ICON_KEYS, TIER2_ICON_BASE_URL,
};
use signal_core::model::{CapabilityLevel, SelectionMode, SelectionSource, BUILTIN_PROFILE_IDS};
use signal_core::presence::{build_presence, BuildInput};
use signal_core::registry::{Registry, BUILTIN_PROFILES};
use signal_core::universal::running_apps_with_index;

const BUILTIN_PROFILE_COUNT: usize = 65;
const SESSION_START_MS: i64 = 1_700_000_000_000;
const NOW_MS: i64 = 1_700_000_100_000;
const CUSTOM_APP_ID: &str = "123456789012345678";

const FIXTURE_BASE_MS: i64 = 1_800_000_000_000;
const FIXTURE_PROCESS_COUNT: usize = 250;
const OWN_PID: u32 = 4_000;
const FOREGROUND_PID: u32 = 4_100;

fn icon_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/discord-icons")
}

fn load_manifest() -> serde_json::Value {
    let path = icon_dir().join("manifest.json");
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
    serde_json::from_str(&raw)
        .unwrap_or_else(|error| panic!("failed to parse {}: {error}", path.display()))
}

fn manifest_icon_ids(manifest: &serde_json::Value) -> BTreeSet<String> {
    manifest["icons"]
        .as_array()
        .expect("manifest.json must contain an \"icons\" array")
        .iter()
        .map(|entry| {
            entry["id"]
                .as_str()
                .expect("manifest icon entry must have a string \"id\"")
                .to_string()
        })
        .collect()
}

fn manifest_missing_ids(manifest: &serde_json::Value) -> BTreeSet<String> {
    manifest["missing"]
        .as_array()
        .expect("manifest.json must contain a \"missing\" array")
        .iter()
        .filter_map(|entry| entry["id"].as_str().map(str::to_string))
        .collect()
}

#[test]
fn builtin_catalog_has_65_unique_profiles_with_exact_id_order_parity() {
    assert_eq!(
        BUILTIN_PROFILES.len(),
        BUILTIN_PROFILE_COUNT,
        "built-in profile catalog size"
    );
    assert_eq!(
        BUILTIN_PROFILE_IDS.len(),
        BUILTIN_PROFILE_COUNT,
        "BUILTIN_PROFILE_IDS size"
    );

    let mut seen = BTreeSet::new();
    for (index, (def, listed_id)) in BUILTIN_PROFILES
        .iter()
        .zip(BUILTIN_PROFILE_IDS.iter())
        .enumerate()
    {
        let id = def.id;
        assert_eq!(
            id, *listed_id,
            "profile id/order mismatch at index {index}: registry={id} model={listed_id}"
        );
        assert!(
            seen.insert(id),
            "duplicate built-in profile id {id} at index {index}"
        );
    }
    assert_eq!(seen.len(), BUILTIN_PROFILE_COUNT, "unique built-in ids");
}

#[test]
fn all_65_builtin_profiles_are_consistent_and_build_valid_l1_presence() {
    let config = Config::default();
    let registry = Registry::build(&config);
    assert_eq!(
        registry.all().len(),
        BUILTIN_PROFILE_COUNT,
        "default registry must resolve every built-in profile"
    );

    let privacy = PrivacyConfig::default();
    let neutral_artwork = ArtworkConfig::default();
    let mut checked = 0usize;

    for def in BUILTIN_PROFILES {
        let id = def.id;
        assert!(
            !def.display_name.trim().is_empty(),
            "empty display_name for {id}"
        );
        assert!(
            !def.activity_label.trim().is_empty(),
            "empty activity_label for {id}"
        );
        assert!(
            !def.process_names.is_empty(),
            "empty process_names for {id}"
        );
        for name in def.process_names {
            assert!(!name.trim().is_empty(), "empty process name entry for {id}");
        }
        assert!(
            (MIN_PRIORITY..=MAX_PRIORITY).contains(&def.default_priority),
            "default_priority {} outside {MIN_PRIORITY}..={MAX_PRIORITY} for {id}",
            def.default_priority
        );
        assert_eq!(
            def.capability,
            CapabilityLevel::L1,
            "built-in capability ceiling for {id}"
        );

        let resolved = registry
            .get(id)
            .unwrap_or_else(|| panic!("built-in profile {id} missing from default registry"));
        assert_eq!(resolved.id, id);
        assert_eq!(resolved.display_name, def.display_name);
        assert_eq!(resolved.activity_label, def.activity_label);
        assert_eq!(resolved.category, def.category);
        assert_eq!(resolved.priority, def.default_priority);
        assert_eq!(resolved.capability, CapabilityLevel::L1);
        assert_eq!(resolved.adapter, def.adapter);

        let built = build_presence(BuildInput {
            profile: resolved,
            session_start_ms: SESSION_START_MS,
            metadata: None,
            privacy: &privacy,
            discord_app_id: Some(DEFAULT_DISCORD_APPLICATION_ID.to_string()),
            neutral_artwork: &neutral_artwork,
            allow_dynamic_name: true,
            source: SelectionSource::Foreground,
            now_ms: NOW_MS,
            window_title: None,
        })
        .unwrap_or_else(|error| panic!("build_presence failed for {id}: {error}"));

        assert_eq!(
            built.available_capability,
            CapabilityLevel::L1,
            "available capability for {id}"
        );
        assert!(
            !built.metadata_used,
            "absent metadata must not be invented for {id}"
        );

        let snapshot = &built.snapshot;
        assert_eq!(snapshot.profile_id, id);
        assert_eq!(snapshot.display_name, def.display_name);
        assert_eq!(snapshot.category, def.category);
        assert_eq!(snapshot.capability, CapabilityLevel::L1);
        assert_eq!(snapshot.session_start_ms, SESSION_START_MS);
        assert_eq!(
            snapshot.activity.name.as_deref(),
            Some(def.display_name),
            "dynamic activity title for {id}"
        );
        assert_eq!(
            snapshot.activity.details.as_deref(),
            Some(def.activity_label),
            "default activity details for {id}"
        );
        snapshot
            .activity
            .validate(NOW_MS)
            .unwrap_or_else(|error| panic!("invalid presence snapshot for {id}: {error}"));
        assert!(
            serde_json::to_value(snapshot).is_ok(),
            "presence snapshot for {id} must serialize"
        );

        checked += 1;
    }

    assert_eq!(
        checked, BUILTIN_PROFILE_COUNT,
        "every built-in profile must be verified"
    );
    println!("[profiles] verified {checked}/{BUILTIN_PROFILE_COUNT} built-in profiles");
}

#[test]
fn tier2_builtin_icons_exist_in_manifest_and_on_disk() {
    let dir = icon_dir();
    let manifest = load_manifest();
    let manifest_ids = manifest_icon_ids(&manifest);
    let icons = manifest["icons"]
        .as_array()
        .expect("manifest.json must contain an \"icons\" array");
    assert_eq!(
        icons.len(),
        manifest_ids.len(),
        "manifest.json must not contain duplicate icon ids"
    );

    let mut tier2_with_icons = 0usize;
    for def in BUILTIN_PROFILES {
        let Some(icon_id) = def.tier2_icon_id else {
            continue;
        };
        let profile_id = def.id;
        assert_eq!(
            icon_id, def.id,
            "tier2_icon_id must equal the profile id for {profile_id}"
        );

        let url = tier2_icon_url(icon_id);
        assert!(
            is_valid_icon_url(&url),
            "tier2_icon_url({icon_id}) must be a valid https icon URL, got {url}"
        );
        assert_eq!(url, format!("{TIER2_ICON_BASE_URL}/{icon_id}.png"));

        let png_name = format!("{icon_id}.png");
        let png_path = dir.join(&png_name);
        let metadata = std::fs::metadata(&png_path)
            .unwrap_or_else(|error| panic!("missing Tier-2 PNG {}: {error}", png_path.display()));
        assert!(
            metadata.is_file() && metadata.len() > 0,
            "Tier-2 PNG {} must be a non-empty file",
            png_path.display()
        );
        let header = std::fs::read(&png_path)
            .unwrap_or_else(|error| panic!("failed to read {}: {error}", png_path.display()));
        assert!(
            header.starts_with(b"\x89PNG\r\n\x1a\n"),
            "{} must be a PNG",
            png_path.display()
        );
        assert!(
            manifest_ids.contains(icon_id),
            "manifest.json is missing Tier-2 icon {icon_id}"
        );
        let entry = icons
            .iter()
            .find(|entry| entry["id"].as_str() == Some(icon_id))
            .unwrap_or_else(|| panic!("manifest.json lacks an entry for {icon_id}"));
        assert_eq!(
            entry["file"].as_str(),
            Some(png_name.as_str()),
            "manifest file name for {icon_id}"
        );

        tier2_with_icons += 1;
    }

    assert_eq!(
        tier2_with_icons, 50,
        "50 Tier-2 built-in profiles must carry verified mirrored PNGs"
    );
    println!("[icons] verified {tier2_with_icons} Tier-2 built-in icons");
}

#[test]
fn tier1_cdn_icon_keys_exist_in_manifest_and_on_disk() {
    let dir = icon_dir();
    let manifest = load_manifest();
    let manifest_ids = manifest_icon_ids(&manifest);
    assert!(
        !TIER1_CDN_ICON_KEYS.is_empty(),
        "TIER1_CDN_ICON_KEYS must not be empty"
    );

    let mut unique_keys = BTreeSet::new();
    for &key in TIER1_CDN_ICON_KEYS {
        assert!(
            unique_keys.insert(key),
            "duplicate TIER1_CDN_ICON_KEYS entry {key}"
        );

        let png_name = format!("{key}.png");
        let png_path = dir.join(&png_name);
        let bytes = std::fs::read(&png_path)
            .unwrap_or_else(|error| panic!("missing Tier-1 PNG {}: {error}", png_path.display()));
        assert!(
            bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.len() >= 24,
            "{key}.png must be a valid PNG"
        );
        assert!(
            manifest_ids.contains(key),
            "manifest.json is missing Tier-1 icon {key}"
        );
        let entry = manifest["icons"]
            .as_array()
            .expect("manifest icons array")
            .iter()
            .find(|entry| entry["id"].as_str() == Some(key))
            .unwrap_or_else(|| panic!("manifest.json lacks an entry for {key}"));
        assert_eq!(
            entry["file"].as_str(),
            Some(png_name.as_str()),
            "manifest file name for {key}"
        );

        let url = tier1_cdn_icon_url(key)
            .unwrap_or_else(|| panic!("tier1_cdn_icon_url returned None for {key}"));
        assert!(
            is_valid_icon_url(&url),
            "tier1_cdn_icon_url({key}) must be a valid https icon URL, got {url}"
        );
        assert_eq!(url, format!("{TIER2_ICON_BASE_URL}/{key}.png"));
    }

    assert_eq!(
        unique_keys.len(),
        TIER1_CDN_ICON_KEYS.len(),
        "Tier-1 key count drift"
    );
    assert_eq!(
        TIER1_CDN_ICON_KEYS.len(),
        14,
        "TIER1_CDN_ICON_KEYS lists 13 Portal keys plus signal_neutral"
    );
    assert!(
        TIER1_CDN_ICON_KEYS.contains(&DEFAULT_SIGNAL_ASSET_KEY),
        "TIER1_CDN_ICON_KEYS must include {DEFAULT_SIGNAL_ASSET_KEY}"
    );

    let mut tier1_profiles = 0usize;
    for def in BUILTIN_PROFILES {
        if def.tier2_icon_id.is_none() && def.recommended_artwork_key != DEFAULT_SIGNAL_ASSET_KEY {
            let id = def.id;
            let key = def.recommended_artwork_key;
            assert!(
                TIER1_CDN_ICON_KEYS.contains(&key),
                "Tier-1 profile {id} artwork key {key} is missing from TIER1_CDN_ICON_KEYS"
            );
            assert!(
                tier1_cdn_icon_url(key).is_some(),
                "Tier-1 profile {id} artwork key {key} has no CDN URL"
            );
            assert!(
                manifest_ids.contains(key),
                "Tier-1 profile {id} artwork key {key} is missing from manifest.json"
            );
            assert!(
                dir.join(format!("{key}.png")).is_file(),
                "Tier-1 profile {id} artwork PNG {key}.png is missing on disk"
            );
            tier1_profiles += 1;
        }
    }
    assert_eq!(
        tier1_profiles, 14,
        "14 Tier-1 built-in profiles use Portal artwork keys (shared app_codex)"
    );
    println!(
        "[icons] verified {} Tier-1 CDN keys and {tier1_profiles} Tier-1 profile artwork mappings",
        TIER1_CDN_ICON_KEYS.len()
    );
}

#[test]
fn neutral_fallback_builtins_do_not_point_at_missing_cdn_pngs() {
    let dir = icon_dir();
    let manifest = load_manifest();
    let manifest_ids = manifest_icon_ids(&manifest);
    let missing_ids = manifest_missing_ids(&manifest);

    let neutral_defs: Vec<_> = BUILTIN_PROFILES
        .iter()
        .filter(|def| {
            def.tier2_icon_id.is_none() && def.recommended_artwork_key == DEFAULT_SIGNAL_ASSET_KEY
        })
        .collect();
    assert_eq!(
        neutral_defs.len(),
        1,
        "expected rustrover as the sole neutral-fallback built-in"
    );
    assert!(
        neutral_defs.iter().any(|def| def.id == "rustrover"),
        "rustrover must be a neutral-fallback built-in"
    );

    let registry = Registry::build(&Config::default());
    let privacy = PrivacyConfig::default();
    let neutral_artwork = ArtworkConfig::default();

    let mut custom_config = Config::default();
    custom_config.discord.app_id = Some(CUSTOM_APP_ID.to_string());
    let custom_registry = Registry::build(&custom_config);
    let expected_neutral_cdn = tier1_cdn_icon_url(DEFAULT_SIGNAL_ASSET_KEY)
        .expect("signal_neutral must have a mirrored CDN PNG");
    assert!(is_valid_icon_url(&expected_neutral_cdn));
    assert!(dir.join("signal_neutral.png").is_file());
    assert!(manifest_ids.contains(DEFAULT_SIGNAL_ASSET_KEY));

    for def in neutral_defs {
        let id = def.id;
        let png_path = dir.join(format!("{id}.png"));
        assert!(
            !png_path.exists(),
            "{id}.png exists on disk; this profile should be promoted to a Tier-2 profile"
        );
        assert!(
            !manifest_ids.contains(id),
            "manifest.json must not advertise missing neutral fallback {id}"
        );
        assert!(
            missing_ids.contains(id),
            "manifest.json missing list must document {id}"
        );

        let profile = registry
            .get(id)
            .unwrap_or_else(|| panic!("neutral built-in {id} missing from registry"));
        assert_eq!(
            profile.recommended_artwork_key.as_deref(),
            Some(DEFAULT_SIGNAL_ASSET_KEY),
            "neutral fallback artwork key for {id}"
        );
        assert_eq!(
            profile.icon_url, None,
            "default registry must not give neutral fallback {id} a missing CDN URL"
        );
        assert_eq!(
            profile.artwork.large_image.as_deref(),
            Some(DEFAULT_SIGNAL_ASSET_KEY),
            "neutral artwork for {id}"
        );

        let built = build_presence(BuildInput {
            profile,
            session_start_ms: SESSION_START_MS,
            metadata: None,
            privacy: &privacy,
            discord_app_id: Some(DEFAULT_DISCORD_APPLICATION_ID.to_string()),
            neutral_artwork: &neutral_artwork,
            allow_dynamic_name: true,
            source: SelectionSource::Foreground,
            now_ms: NOW_MS,
            window_title: None,
        })
        .unwrap_or_else(|error| panic!("build_presence failed for neutral profile {id}: {error}"));
        let assets = built
            .snapshot
            .activity
            .assets
            .unwrap_or_else(|| panic!("neutral profile {id} must still get fallback assets"));
        assert_eq!(
            assets.large_image.as_deref(),
            Some(DEFAULT_SIGNAL_ASSET_KEY),
            "default-ID neutral icon for {id}"
        );

        let primary_exe = def.process_names.first().copied().unwrap_or("");
        let resolved_auto = resolve_app_icon(def.display_name, primary_exe, None);
        assert_eq!(
            resolved_auto, DEFAULT_SIGNAL_ASSET_KEY,
            "auto icon for neutral fallback {id} must stay on {DEFAULT_SIGNAL_ASSET_KEY}"
        );
        assert_ne!(
            resolved_auto,
            tier2_icon_url(id),
            "neutral fallback {id} must not point at missing {id}.png"
        );

        let custom_profile = custom_registry
            .get(id)
            .unwrap_or_else(|| panic!("neutral built-in {id} missing from custom registry"));
        assert_eq!(
            custom_profile.icon_url.as_deref(),
            Some(expected_neutral_cdn.as_str()),
            "custom app ID must map neutral fallback {id} to the mirrored signal_neutral.png"
        );
        assert_ne!(
            custom_profile.icon_url.as_deref(),
            Some(tier2_icon_url(id).as_str()),
            "custom app ID must not map {id} to a missing CDN PNG"
        );

        let built_custom = build_presence(BuildInput {
            profile: custom_profile,
            session_start_ms: SESSION_START_MS,
            metadata: None,
            privacy: &privacy,
            discord_app_id: Some(CUSTOM_APP_ID.to_string()),
            neutral_artwork: &neutral_artwork,
            allow_dynamic_name: true,
            source: SelectionSource::Foreground,
            now_ms: NOW_MS,
            window_title: None,
        })
        .unwrap_or_else(|error| panic!("custom-ID build_presence failed for {id}: {error}"));
        let custom_assets = built_custom
            .snapshot
            .activity
            .assets
            .unwrap_or_else(|| panic!("custom-ID neutral profile {id} must have assets"));
        let large_image = custom_assets
            .large_image
            .unwrap_or_else(|| panic!("custom-ID neutral profile {id} must have a large image"));
        assert_eq!(large_image, expected_neutral_cdn);
        assert!(is_valid_icon_url(&large_image));
        let missing_png_suffix = format!("/{id}.png");
        assert!(
            !large_image.ends_with(&missing_png_suffix),
            "custom-ID neutral fallback {id} points at missing {id}.png"
        );
        println!("[icons] neutral fallback {id} -> {DEFAULT_SIGNAL_ASSET_KEY}");
    }
    println!(
        "[icons] neutral fallback uses mirrored {} under custom app IDs",
        expected_neutral_cdn
    );
}

#[test]
fn resolve_app_icon_builtins_and_curated_names_always_return_safe_icons() {
    let dir = icon_dir();
    let manifest = load_manifest();
    let manifest_ids = manifest_icon_ids(&manifest);

    let mut cases: Vec<(String, String)> = Vec::new();
    for def in BUILTIN_PROFILES {
        let primary_exe = def.process_names.first().copied().unwrap_or("").to_string();
        cases.push((def.display_name.to_string(), primary_exe));
    }
    let curated = [
        ("Blender 4.2", "blender.exe"),
        ("AutoCAD 2026", "acad.exe"),
        ("Autodesk Revit 2025", "Revit.exe"),
        ("SketchUp 2024", "SketchUp.exe"),
        ("Adobe Photoshop 2026", "Photoshop.exe"),
        ("Godot", "godot.exe"),
        ("Inkscape", "inkscape.exe"),
        ("VLC media player", "vlc.exe"),
        ("Spotify", "Spotify.exe"),
        ("Apple Music", "AppleMusic.exe"),
        ("Slack", "slack.exe"),
        ("Discord", "Discord.exe"),
        ("Telegram Desktop", "Telegram.exe"),
        ("WhatsApp", "WhatsApp.exe"),
        ("MongoDB Compass", "mongodb-compass.exe"),
        ("PowerShell", "pwsh.exe"),
        ("OBS Studio", "obs64.exe"),
        ("GitHub Desktop", "GitHubDesktop.exe"),
        ("T3 Code (Beta)", "T3 Code (Beta).exe"),
        ("Totally Unknown Tool", "unknown-tool.exe"),
        ("", ""),
    ];
    let curated_len = curated.len();
    for (app_name, exe_name) in curated {
        cases.push((app_name.to_string(), exe_name.to_string()));
    }

    let mut checked = 0usize;
    let mut neutral_results = 0usize;
    for (app_name, exe_name) in &cases {
        let resolved = resolve_app_icon(app_name, exe_name, None);
        if resolved == DEFAULT_SIGNAL_ASSET_KEY {
            neutral_results += 1;
        } else {
            assert!(
                is_valid_icon_url(&resolved),
                "resolve_app_icon({app_name:?}, {exe_name:?}) returned invalid icon {resolved}"
            );
            if let Some(file_name) = resolved
                .strip_prefix(TIER2_ICON_BASE_URL)
                .and_then(|rest| rest.strip_prefix('/'))
            {
                let asset_id = file_name.strip_suffix(".png").unwrap_or(file_name);
                assert!(
                    manifest_ids.contains(asset_id),
                    "resolved repo CDN icon {resolved} for {app_name:?} is missing from manifest.json"
                );
                let asset_path = dir.join(format!("{asset_id}.png"));
                assert!(
                    asset_path.is_file(),
                    "resolved repo CDN PNG is missing on disk: {}",
                    asset_path.display()
                );
            }
        }
        checked += 1;
    }

    assert_eq!(checked, BUILTIN_PROFILE_COUNT + curated_len);
    assert!(
        neutral_results >= 2,
        "unknown and neutral-fallback names must resolve to {DEFAULT_SIGNAL_ASSET_KEY}"
    );

    let valid_custom = "https://cdn.example.com/icons/custom-tool.png";
    assert_eq!(
        resolve_app_icon("Unknown Tool", "unknown.exe", Some(valid_custom)),
        valid_custom
    );
    let invalid_fallback = resolve_app_icon(
        "Unknown Tool",
        "unknown.exe",
        Some("http://insecure.example/x.png"),
    );
    assert_eq!(invalid_fallback, DEFAULT_SIGNAL_ASSET_KEY);

    println!(
        "[icons] verified {checked} resolve_app_icon cases ({neutral_results} neutral fallbacks)"
    );
}

// ---------------------------------------------------------------------------
// Synthetic 250-process fixture
// ---------------------------------------------------------------------------

fn process(
    pid: u32,
    parent_pid: u32,
    exe_name: &str,
    exe_path: &str,
    start_ms: i64,
) -> ProcessEntry {
    ProcessEntry {
        pid,
        parent_pid,
        exe_name: exe_name.to_string(),
        exe_path: exe_path.to_string(),
        start_ms,
        company: String::new(),
        product_name: String::new(),
        has_window: false,
        package_family: None,
        verified_package_process: false,
    }
}

fn windowed(mut process: ProcessEntry) -> ProcessEntry {
    process.has_window = true;
    process
}

fn with_company(mut process: ProcessEntry, company: &str, product_name: &str) -> ProcessEntry {
    process.company = company.to_string();
    process.product_name = product_name.to_string();
    process
}

fn packaged(mut process: ProcessEntry, package_family: &str) -> ProcessEntry {
    process.package_family = Some(package_family.to_string());
    process.verified_package_process = true;
    process
}

fn realistic_snapshot() -> (DiscoverySnapshot, u32) {
    let base = FIXTURE_BASE_MS;
    let mut processes = Vec::with_capacity(FIXTURE_PROCESS_COUNT);

    // SIGNAL itself and built-in AI coding agents with desktop/CLI helpers.
    processes.push(process(
        OWN_PID,
        1,
        "signal.exe",
        r"C:\Program Files\SIGNAL\signal.exe",
        base + 1_000,
    ));
    processes.push(windowed(with_company(
        process(
            FOREGROUND_PID,
            1,
            "OpenCode.exe",
            r"C:\Users\user\AppData\Local\Programs\ai.opencode.desktop\OpenCode.exe",
            base + 10_000,
        ),
        "OpenCode",
        "OpenCode",
    )));
    processes.push(process(
        4101,
        FOREGROUND_PID,
        "opencode-cli.exe",
        r"C:\Users\user\AppData\Local\Programs\ai.opencode.desktop\opencode-cli.exe",
        base + 10_200,
    ));
    processes.push(process(
        4102,
        FOREGROUND_PID,
        "opencode-pty.exe",
        r"C:\Users\user\AppData\Local\Programs\ai.opencode.desktop\opencode-pty.exe",
        base + 10_300,
    ));
    processes.push(process(
        4103,
        999,
        "opencode-cli.exe",
        r"C:\Users\user\AppData\Roaming\rune-opencode.stable\cli\2.6.0-x64\opencode-cli.exe",
        base + 5_000,
    ));
    processes.push(process(
        4104,
        999,
        "opencode-pty.exe",
        r"C:\Users\user\AppData\Roaming\npm\node_modules\@opencode\cli\bin\opencode-pty.exe",
        base + 4_000,
    ));
    processes.push(windowed(packaged(
        with_company(
            process(
                4110,
                1,
                "ChatGPT.exe",
                r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1123.12889.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe",
                base + 15_000,
            ),
            "OpenAI",
            "Codex",
        ),
        "openai.codex_2p2nqsd0c76g0",
    )));
    processes.push(process(
        4111,
        4110,
        "codex.exe",
        r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1123.12889.0_x64__2p2nqsd0c76g0\app\resources\codex.exe",
        base + 15_100,
    ));
    processes.push(process(
        4112,
        999,
        "codex.exe",
        r"C:\Users\user\AppData\Roaming\npm\node_modules\@openai\codex\bin\codex.exe",
        base + 16_000,
    ));
    processes.push(windowed(with_company(
        process(
            4113,
            1,
            "Antigravity.exe",
            r"C:\Users\user\AppData\Local\Programs\Antigravity\Antigravity.exe",
            base + 12_000,
        ),
        "Google",
        "Antigravity",
    )));
    processes.push(windowed(process(
        4114,
        1,
        "Command Code.exe",
        r"C:\Users\user\AppData\Local\Programs\CommandCode\Command Code.exe",
        base + 12_100,
    )));
    processes.push(windowed(with_company(
        process(
            4115,
            1,
            "Hermes Agent.exe",
            r"C:\Users\user\AppData\Local\Programs\Hermes\Hermes Agent.exe",
            base + 12_200,
        ),
        "Nous Research",
        "Hermes Agent",
    )));
    processes.push(windowed(with_company(
        process(
            4116,
            1,
            "DeepSeek Harness.exe",
            r"C:\Users\user\AppData\Local\Programs\DeepSeek Harness\DeepSeek Harness.exe",
            base + 12_300,
        ),
        "DeepSeek",
        "DeepSeek Harness",
    )));
    processes.push(process(
        4117,
        999,
        "claude.exe",
        r"C:\Users\user\.local\bin\claude.exe",
        base + 18_000,
    ));
    processes.push(windowed(packaged(
        with_company(
            process(
                4118,
                1,
                "claude.exe",
                r"C:\Program Files\WindowsApps\AnthropicPBC.Claude_1.0.0.0_x64__abc123\app\claude.exe",
                base + 18_100,
            ),
            "Anthropic",
            "Claude",
        ),
        "anthropicpbc.claude_abc123",
    )));
    processes.push(windowed(with_company(
        process(
            4119,
            1,
            "Orca.exe",
            r"C:\Users\user\AppData\Local\Programs\orca\Orca.exe",
            base + 19_000,
        ),
        "Orca",
        "Orca",
    )));
    processes.push(process(
        4120,
        4119,
        "Orca.exe",
        r"C:\Users\user\AppData\Local\Orca\daemon-host-profiles\profile\1.4.290\build\Orca.exe",
        base + 19_100,
    ));
    processes.push(windowed(process(
        4121,
        1,
        "T3 Code.exe",
        r"C:\Users\user\AppData\Local\Programs\T3 Code\T3 Code.exe",
        base + 20_000,
    )));
    processes.push(process(
        4122,
        1,
        "T3 Code (Beta).exe",
        r"C:\Users\user\AppData\Local\Programs\T3 Code (Beta)\T3 Code (Beta).exe",
        base + 20_100,
    ));
    processes.push(windowed(process(
        4123,
        1,
        "Cursor.exe",
        r"C:\Users\user\AppData\Local\Programs\cursor\Cursor.exe",
        base + 21_000,
    )));
    processes.push(process(
        4124,
        4123,
        "renderer.exe",
        r"C:\Users\user\AppData\Local\Programs\cursor\Cursor.exe",
        base + 21_100,
    ));
    processes.push(windowed(process(
        4125,
        1,
        "Windsurf.exe",
        r"C:\Users\user\AppData\Local\Programs\Windsurf\Windsurf.exe",
        base + 22_000,
    )));
    processes.push(windowed(process(
        4126,
        1,
        "zed.exe",
        r"C:\Users\user\AppData\Local\Programs\Zed\zed.exe",
        base + 22_100,
    )));

    // Code editors, IDEs, terminals, and developer tools.
    processes.push(windowed(process(
        4200,
        1,
        "Code.exe",
        r"C:\Users\user\AppData\Local\Programs\Microsoft VS Code\Code.exe",
        base + 23_000,
    )));
    processes.push(windowed(process(
        4201,
        4200,
        "Code.exe",
        r"C:\Users\user\AppData\Local\Programs\Microsoft VS Code\Code.exe",
        base + 23_100,
    )));
    processes.push(process(
        4202,
        4200,
        "msedgewebview2.exe",
        r"C:\Users\user\AppData\Local\Programs\Microsoft VS Code\msedgewebview2.exe",
        base + 23_200,
    ));
    processes.push(process(
        4203,
        4200,
        "crashpad_handler.exe",
        r"C:\Users\user\AppData\Local\Programs\Microsoft VS Code\crashpad_handler.exe",
        base + 23_300,
    ));
    processes.push(windowed(process(
        4210,
        1,
        "Code - Insiders.exe",
        r"C:\Users\user\AppData\Local\Programs\Microsoft VS Code Insiders\Code - Insiders.exe",
        base + 23_400,
    )));
    processes.push(windowed(process(
        4211,
        1,
        "idea64.exe",
        r"C:\Program Files\JetBrains\IntelliJ IDEA\bin\idea64.exe",
        base + 23_500,
    )));
    processes.push(windowed(process(
        4212,
        1,
        "webstorm64.exe",
        r"C:\Program Files\JetBrains\WebStorm\bin\webstorm64.exe",
        base + 23_600,
    )));
    processes.push(windowed(process(
        4213,
        1,
        "pycharm64.exe",
        r"C:\Program Files\JetBrains\PyCharm\bin\pycharm64.exe",
        base + 23_700,
    )));
    processes.push(windowed(process(
        4214,
        1,
        "rustrover64.exe",
        r"C:\Program Files\JetBrains\RustRover\bin\rustrover64.exe",
        base + 23_800,
    )));
    processes.push(windowed(process(
        4215,
        1,
        "studio64.exe",
        r"C:\Program Files\Android\Android Studio\bin\studio64.exe",
        base + 23_900,
    )));
    processes.push(windowed(process(
        4216,
        1,
        "devenv.exe",
        r"C:\Program Files\Microsoft Visual Studio\2022\Professional\Common7\IDE\devenv.exe",
        base + 24_000,
    )));
    processes.push(windowed(process(
        4217,
        1,
        "WindowsTerminal.exe",
        r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_1.22.0.0_x64__8wekyb3d8bbwe\WindowsTerminal.exe",
        base + 24_100,
    )));
    processes.push(process(
        4218,
        4217,
        "conhost.exe",
        r"C:\Windows\System32\conhost.exe",
        base + 24_200,
    ));
    processes.push(windowed(process(
        4219,
        1,
        "warp.exe",
        r"C:\Users\user\AppData\Local\Programs\Warp\warp.exe",
        base + 24_300,
    )));
    processes.push(windowed(process(
        4220,
        1,
        "Postman.exe",
        r"C:\Users\user\AppData\Local\Programs\Postman\Postman.exe",
        base + 24_400,
    )));
    processes.push(windowed(process(
        4221,
        1,
        "Docker Desktop.exe",
        r"C:\Program Files\Docker\Docker\Docker Desktop.exe",
        base + 24_500,
    )));
    processes.push(process(
        4222,
        4221,
        "com.docker.backend.exe",
        r"C:\Program Files\Docker\Docker\resources\com.docker.backend.exe",
        base + 24_600,
    ));
    processes.push(windowed(process(
        4223,
        1,
        "dbeaver.exe",
        r"C:\Users\user\AppData\Local\Programs\DBeaver\dbeaver.exe",
        base + 24_700,
    )));
    processes.push(windowed(process(
        4224,
        1,
        "Bruno.exe",
        r"C:\Users\user\AppData\Local\Programs\Bruno\Bruno.exe",
        base + 24_800,
    )));
    processes.push(windowed(process(
        4225,
        1,
        "sublime_text.exe",
        r"C:\Program Files\Sublime Text\sublime_text.exe",
        base + 24_900,
    )));
    processes.push(process(
        4226,
        999,
        "nvim.exe",
        r"C:\Users\user\AppData\Local\Programs\Neovim\bin\nvim.exe",
        base + 25_000,
    ));
    processes.push(windowed(process(
        4227,
        1,
        "neovide.exe",
        r"C:\Users\user\AppData\Local\Programs\Neovide\neovide.exe",
        base + 25_100,
    )));
    processes.push(windowed(with_company(
        process(
            4228,
            1,
            "GitHubDesktop.exe",
            r"C:\Users\user\AppData\Local\GitHubDesktop\GitHubDesktop.exe",
            base + 25_200,
        ),
        "GitHub",
        "GitHub Desktop",
    )));
    processes.push(windowed(process(
        4229,
        1,
        "Figma.exe",
        r"C:\Users\user\AppData\Local\Programs\Figma\Figma.exe",
        base + 25_300,
    )));
    processes.push(windowed(process(
        4230,
        1,
        "comet.exe",
        r"C:\Users\user\AppData\Local\Programs\Comet\comet.exe",
        base + 25_400,
    )));
    processes.push(windowed(process(
        4231,
        1,
        "Obsidian.exe",
        r"C:\Users\user\AppData\Local\Programs\Obsidian\Obsidian.exe",
        base + 25_500,
    )));
    processes.push(windowed(process(
        4232,
        1,
        "Notion.exe",
        r"C:\Users\user\AppData\Local\Programs\Notion\Notion.exe",
        base + 25_600,
    )));
    processes.push(windowed(process(
        4233,
        1,
        "soffice.exe",
        r"C:\Program Files\LibreOffice\program\soffice.exe",
        base + 25_700,
    )));

    // Browsers and their renderer/helper processes.
    processes.push(windowed(process(
        4300,
        1,
        "zen.exe",
        r"C:\Users\user\AppData\Local\Programs\Zen Browser\zen.exe",
        base + 26_000,
    )));
    processes.push(windowed(process(
        4301,
        4300,
        "zen.exe",
        r"C:\Users\user\AppData\Local\Programs\Zen Browser\zen.exe",
        base + 26_100,
    )));
    processes.push(process(
        4302,
        4300,
        "utility.exe",
        r"C:\Users\user\AppData\Local\Programs\Zen Browser\utility.exe",
        base + 26_200,
    ));
    processes.push(windowed(process(
        4310,
        1,
        "arc.exe",
        r"C:\Users\user\AppData\Local\Programs\Arc\arc.exe",
        base + 26_300,
    )));
    processes.push(windowed(process(
        4311,
        1,
        "chrome.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        base + 26_400,
    )));
    processes.push(process(
        4312,
        4311,
        "chrome.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        base + 26_500,
    ));
    processes.push(process(
        4313,
        4311,
        "chrome_crashpad_handler.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome_crashpad_handler.exe",
        base + 26_600,
    ));
    processes.push(windowed(process(
        4320,
        1,
        "brave.exe",
        r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe",
        base + 26_700,
    )));
    processes.push(windowed(process(
        4321,
        1,
        "firefox.exe",
        r"C:\Program Files\Mozilla Firefox\firefox.exe",
        base + 26_800,
    )));
    processes.push(windowed(process(
        4330,
        1,
        "msedge.exe",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        base + 26_900,
    )));
    processes.push(process(
        4331,
        4330,
        "msedgewebview2.exe",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedgewebview2.exe",
        base + 27_000,
    ));
    processes.push(windowed(process(
        4332,
        1,
        "vivaldi.exe",
        r"C:\Users\user\AppData\Local\Vivaldi\Application\vivaldi.exe",
        base + 27_100,
    )));
    processes.push(windowed(process(
        4333,
        1,
        "opera.exe",
        r"C:\Users\user\AppData\Local\Programs\Opera\opera.exe",
        base + 27_200,
    )));

    // Creative, 3D, audio, and video applications.
    processes.push(windowed(process(
        4400,
        1,
        "blender.exe",
        r"C:\Program Files\Blender Foundation\Blender 4.2\blender.exe",
        base + 28_000,
    )));
    processes.push(windowed(process(
        4401,
        1,
        "Photoshop.exe",
        r"C:\Program Files\Adobe\Adobe Photoshop 2026\Photoshop.exe",
        base + 28_100,
    )));
    processes.push(windowed(process(
        4402,
        1,
        "Illustrator.exe",
        r"C:\Program Files\Adobe\Adobe Illustrator 2026\Support Files\Contents\Windows\Illustrator.exe",
        base + 28_200,
    )));
    processes.push(windowed(process(
        4403,
        1,
        "Adobe Premiere Pro.exe",
        r"C:\Program Files\Adobe\Adobe Premiere Pro 2026\Adobe Premiere Pro.exe",
        base + 28_300,
    )));
    processes.push(windowed(process(
        4404,
        1,
        "AfterFX.exe",
        r"C:\Program Files\Adobe\Adobe After Effects 2026\Support Files\AfterFX.exe",
        base + 28_400,
    )));
    processes.push(windowed(process(
        4405,
        1,
        "Resolve.exe",
        r"C:\Program Files\Blackmagic Design\DaVinci Resolve\Resolve.exe",
        base + 28_500,
    )));
    processes.push(windowed(process(
        4406,
        1,
        "acad.exe",
        r"C:\Program Files\Autodesk\AutoCAD 2026\acad.exe",
        base + 28_600,
    )));
    processes.push(windowed(process(
        4407,
        1,
        "SketchUp.exe",
        r"C:\Program Files\SketchUp\SketchUp 2024\SketchUp.exe",
        base + 28_700,
    )));
    processes.push(windowed(process(
        4408,
        1,
        "Revit.exe",
        r"C:\Program Files\Autodesk\Revit 2025\Revit.exe",
        base + 28_800,
    )));
    processes.push(windowed(process(
        4409,
        1,
        "UnrealEditor.exe",
        r"C:\Program Files\Epic Games\UE_5.4\Engine\Binaries\Win64\UnrealEditor.exe",
        base + 28_900,
    )));
    processes.push(windowed(process(
        4410,
        1,
        "Unity.exe",
        r"C:\Program Files\Unity\Hub\Editor\6000.0.23f1\Editor\Unity.exe",
        base + 29_000,
    )));
    processes.push(windowed(process(
        4411,
        1,
        "Aseprite.exe",
        r"C:\Program Files\Aseprite\Aseprite.exe",
        base + 29_100,
    )));
    processes.push(windowed(process(
        4412,
        1,
        "krita.exe",
        r"C:\Program Files\Krita (x64)\bin\krita.exe",
        base + 29_200,
    )));
    processes.push(windowed(process(
        4413,
        1,
        "gimp.exe",
        r"C:\Program Files\GIMP 3\bin\gimp.exe",
        base + 29_300,
    )));
    processes.push(process(
        4414,
        999,
        "gimp-3.2.exe",
        r"C:\Program Files\GIMP 3\bin\gimp-3.2.exe",
        base + 29_400,
    ));
    processes.push(windowed(process(
        4415,
        1,
        "obs64.exe",
        r"C:\Program Files\obs-studio\bin\64bit\obs64.exe",
        base + 29_500,
    )));
    processes.push(windowed(process(
        4416,
        1,
        "FL64.exe",
        r"C:\Program Files\Image-Line\FL Studio 2024\FL64.exe",
        base + 29_600,
    )));
    processes.push(windowed(process(
        4417,
        1,
        "Ableton Live 12 Suite.exe",
        r"C:\Program Files\Ableton\Live 12 Suite\Program\Ableton Live 12 Suite.exe",
        base + 29_700,
    )));
    processes.push(windowed(process(
        4418,
        1,
        "audacity.exe",
        r"C:\Program Files\Audacity\audacity.exe",
        base + 29_800,
    )));

    // Office productivity suites.
    processes.push(windowed(process(
        4500,
        1,
        "WINWORD.EXE",
        r"C:\Program Files\Microsoft Office\root\Office16\WINWORD.EXE",
        base + 30_000,
    )));
    processes.push(windowed(process(
        4501,
        1,
        "EXCEL.EXE",
        r"C:\Program Files\Microsoft Office\root\Office16\EXCEL.EXE",
        base + 30_100,
    )));
    processes.push(windowed(process(
        4502,
        1,
        "POWERPNT.EXE",
        r"C:\Program Files\Microsoft Office\root\Office16\POWERPNT.EXE",
        base + 30_200,
    )));

    // Windows shell, service, and security processes (never user-facing apps).
    processes.push(windowed(process(
        4600,
        1,
        "explorer.exe",
        r"C:\Windows\explorer.exe",
        base + 2_000,
    )));
    processes.push(process(4601, 0, "System", "", base + 100));
    processes.push(process(4602, 0, "Registry", "", base + 100));
    processes.push(process(
        4603,
        4,
        "smss.exe",
        r"C:\Windows\System32\smss.exe",
        base + 200,
    ));
    processes.push(process(
        4604,
        4,
        "csrss.exe",
        r"C:\Windows\System32\csrss.exe",
        base + 300,
    ));
    processes.push(process(
        4605,
        4,
        "wininit.exe",
        r"C:\Windows\System32\wininit.exe",
        base + 400,
    ));
    processes.push(process(
        4606,
        4,
        "services.exe",
        r"C:\Windows\System32\services.exe",
        base + 500,
    ));
    processes.push(process(
        4607,
        4,
        "lsass.exe",
        r"C:\Windows\System32\lsass.exe",
        base + 600,
    ));
    processes.push(process(
        4608,
        4,
        "winlogon.exe",
        r"C:\Windows\System32\winlogon.exe",
        base + 700,
    ));
    processes.push(process(
        4609,
        4,
        "dwm.exe",
        r"C:\Windows\System32\dwm.exe",
        base + 800,
    ));
    processes.push(process(
        4610,
        4,
        "svchost.exe",
        r"C:\Windows\System32\svchost.exe",
        base + 900,
    ));
    processes.push(process(
        4611,
        4,
        "svchost.exe",
        r"C:\Windows\System32\svchost.exe",
        base + 1_000,
    ));
    processes.push(process(
        4612,
        4,
        "svchost.exe",
        r"C:\Windows\System32\svchost.exe",
        base + 1_100,
    ));
    processes.push(process(
        4613,
        4,
        "svchost.exe",
        r"C:\Windows\System32\svchost.exe",
        base + 1_200,
    ));
    processes.push(process(
        4614,
        4,
        "fontdrvhost.exe",
        r"C:\Windows\System32\fontdrvhost.exe",
        base + 1_300,
    ));
    processes.push(process(
        4615,
        4,
        "spoolsv.exe",
        r"C:\Windows\System32\spoolsv.exe",
        base + 1_400,
    ));
    processes.push(process(
        4616,
        4,
        "sihost.exe",
        r"C:\Windows\System32\sihost.exe",
        base + 1_500,
    ));
    processes.push(process(
        4617,
        4,
        "taskhostw.exe",
        r"C:\Windows\System32\taskhostw.exe",
        base + 1_600,
    ));
    processes.push(process(
        4618,
        4,
        "ctfmon.exe",
        r"C:\Windows\System32\ctfmon.exe",
        base + 1_700,
    ));
    processes.push(windowed(process(
        4619,
        4,
        "ApplicationFrameHost.exe",
        r"C:\Windows\System32\ApplicationFrameHost.exe",
        base + 1_800,
    )));
    processes.push(process(
        4620,
        4,
        "RuntimeBroker.exe",
        r"C:\Windows\System32\RuntimeBroker.exe",
        base + 1_900,
    ));
    processes.push(process(
        4621,
        4,
        "SearchHost.exe",
        r"C:\Windows\System32\SearchHost.exe",
        base + 2_000,
    ));
    processes.push(process(
        4622,
        4,
        "SearchApp.exe",
        r"C:\Windows\SystemApps\Microsoft.Windows.Search_cw5n1h2txyewy\SearchApp.exe",
        base + 2_100,
    ));
    processes.push(process(
        4623,
        4,
        "StartMenuExperienceHost.exe",
        r"C:\Windows\SystemApps\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\StartMenuExperienceHost.exe",
        base + 2_200,
    ));
    processes.push(process(
        4624,
        4,
        "ShellExperienceHost.exe",
        r"C:\Windows\SystemApps\ShellExperienceHost_cw5n1h2txyewy\ShellExperienceHost.exe",
        base + 2_300,
    ));
    processes.push(process(
        4625,
        4,
        "TextInputHost.exe",
        r"C:\Windows\SystemApps\MicrosoftWindows.Client.CBS_cw5n1h2txyewy\TextInputHost.exe",
        base + 2_400,
    ));
    processes.push(process(
        4626,
        4,
        "LockApp.exe",
        r"C:\Windows\SystemApps\Microsoft.LockApp_cw5n1h2txyewy\LockApp.exe",
        base + 2_500,
    ));
    processes.push(process(
        4627,
        4,
        "BackgroundTaskHost.exe",
        r"C:\Windows\System32\BackgroundTaskHost.exe",
        base + 2_600,
    ));
    processes.push(process(
        4628,
        4,
        "dllhost.exe",
        r"C:\Windows\System32\dllhost.exe",
        base + 2_700,
    ));
    processes.push(process(
        4629,
        4,
        "MsMpEng.exe",
        r"C:\ProgramData\Microsoft\Windows Defender\Platform\4.18\MsMpEng.exe",
        base + 2_800,
    ));
    processes.push(process(
        4630,
        4,
        "SecurityHealthService.exe",
        r"C:\Windows\System32\SecurityHealthService.exe",
        base + 2_900,
    ));
    processes.push(process(
        4631,
        4,
        "audiodg.exe",
        r"C:\Windows\System32\audiodg.exe",
        base + 3_000,
    ));
    processes.push(process(
        4632,
        4,
        "Widgets.exe",
        r"C:\Windows\SystemApps\MicrosoftWindows.Client.WebExperience_cw5n1h2txyewy\Widgets.exe",
        base + 3_100,
    ));
    processes.push(process(
        4633,
        4,
        "conhost.exe",
        r"C:\Windows\System32\conhost.exe",
        base + 3_200,
    ));
    processes.push(process(
        4634,
        4,
        "conhost.exe",
        r"C:\Windows\System32\conhost.exe",
        base + 3_300,
    ));

    // Generic observed apps and background CLI runtimes.
    processes.push(windowed(with_company(
        process(
            4700,
            1,
            "notepad.exe",
            r"C:\Windows\System32\notepad.exe",
            base + 31_000,
        ),
        "Microsoft Corporation",
        "Notepad",
    )));
    processes.push(windowed(with_company(
        process(
            4701,
            1,
            "CalculatorApp.exe",
            r"C:\Program Files\WindowsApps\Microsoft.WindowsCalculator_11.0_x64__8wekyb3d8bbwe\CalculatorApp.exe",
            base + 31_100,
        ),
        "Microsoft Corporation",
        "Calculator",
    )));
    processes.push(windowed(with_company(
        process(
            4702,
            1,
            "Acme Studio.exe",
            r"C:\Program Files\Acme\Studio\Acme Studio.exe",
            base + 31_200,
        ),
        "Acme Ltd",
        "Acme Studio",
    )));
    processes.push(windowed(with_company(
        process(
            4703,
            1,
            "Spotify.exe",
            r"C:\Users\user\AppData\Roaming\Spotify\Spotify.exe",
            base + 31_300,
        ),
        "Spotify AB",
        "Spotify",
    )));
    processes.push(windowed(with_company(
        process(
            4704,
            1,
            "Slack.exe",
            r"C:\Users\user\AppData\Local\Programs\Slack\Slack.exe",
            base + 31_400,
        ),
        "Slack Technologies",
        "Slack",
    )));
    processes.push(windowed(with_company(
        process(
            4705,
            1,
            "Discord.exe",
            r"C:\Users\user\AppData\Local\Discord\app-1.0.9168\Discord.exe",
            base + 31_500,
        ),
        "Discord Inc.",
        "Discord",
    )));
    processes.push(windowed(with_company(
        process(
            4706,
            1,
            "CustomTool.exe",
            r"C:\Program Files\CustomTool\CustomTool.exe",
            base + 31_600,
        ),
        "Custom Co",
        "CustomTool",
    )));
    processes.push(process(
        4707,
        4706,
        "CustomToolWorker.exe",
        r"C:\Program Files\CustomTool\CustomToolWorker.exe",
        base + 31_700,
    ));
    processes.push(process(
        4708,
        999,
        "node.exe",
        r"C:\Program Files\nodejs\node.exe",
        base + 31_800,
    ));
    processes.push(process(
        4709,
        999,
        "python.exe",
        r"C:\Users\user\AppData\Local\Programs\Python\Python312\python.exe",
        base + 31_900,
    ));

    assert!(
        processes.len() <= FIXTURE_PROCESS_COUNT,
        "fixture defined {} processes, exceeding the {FIXTURE_PROCESS_COUNT} target",
        processes.len()
    );
    let mut padding_index = 0usize;
    while processes.len() < FIXTURE_PROCESS_COUNT {
        let pid = 9_000 + padding_index as u32;
        let exe = format!("bgworker{padding_index:03}.exe");
        let path = format!(r"C:\ProgramData\Vendor\bgworker{padding_index:03}.exe");
        let start_ms = base + 40_000 + (padding_index as i64) * 13;
        processes.push(process(pid, 999, &exe, &path, start_ms));
        padding_index += 1;
    }

    let snapshot = DiscoverySnapshot {
        taken_at_ms: base + 120_000,
        processes_taken_at_ms: base + 119_900,
        processes,
        foreground_pid: Some(FOREGROUND_PID),
        idle_ms: 120,
    };
    assert_eq!(snapshot.processes.len(), FIXTURE_PROCESS_COUNT);
    let unique_pids: BTreeSet<u32> = snapshot.processes.iter().map(|p| p.pid).collect();
    assert_eq!(
        unique_pids.len(),
        FIXTURE_PROCESS_COUNT,
        "synthetic fixture PIDs must be unique"
    );
    (snapshot, OWN_PID)
}

// ---------------------------------------------------------------------------
// Latency measurement helpers
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct LatencyStats {
    samples_us: Vec<f64>,
}

impl LatencyStats {
    fn from_samples(samples: Vec<Duration>) -> Self {
        let mut samples_us: Vec<f64> = samples
            .into_iter()
            .map(|duration| duration.as_secs_f64() * 1_000_000.0)
            .collect();
        samples_us.sort_by(f64::total_cmp);
        assert!(!samples_us.is_empty(), "latency samples must not be empty");
        Self { samples_us }
    }

    fn mean_us(&self) -> f64 {
        self.samples_us.iter().sum::<f64>() / self.samples_us.len() as f64
    }

    fn p95_us(&self) -> f64 {
        let rank = ((self.samples_us.len() as f64) * 0.95).ceil() as usize;
        let index = rank.saturating_sub(1).min(self.samples_us.len() - 1);
        self.samples_us[index]
    }

    fn min_us(&self) -> f64 {
        self.samples_us[0]
    }

    fn max_us(&self) -> f64 {
        *self.samples_us.last().expect("non-empty latency samples")
    }
}

#[cfg(debug_assertions)]
mod budgets {
    // Unoptimized debug builds shared with parallel test workers: sanity
    // ceilings only, far above expected single-millisecond latencies.
    pub const REGISTRY_BUILD_US: f64 = 1_000_000.0; // 1 s
    pub const GROUP_US: f64 = 500_000.0; // 500 ms
    pub const RUNNING_APPS_US: f64 = 500_000.0; // 500 ms
    pub const ARBITER_EVALUATE_US: f64 = 500_000.0; // 500 ms
}

#[cfg(not(debug_assertions))]
mod budgets {
    // Release build budgets.
    pub const REGISTRY_BUILD_US: f64 = 50_000.0; // 50 ms
    pub const GROUP_US: f64 = 15_000.0; // 15 ms
    pub const RUNNING_APPS_US: f64 = 15_000.0; // 15 ms
    pub const ARBITER_EVALUATE_US: f64 = 1_000.0; // 1 ms
}

fn print_latency(label: &str, iterations: usize, stats: &LatencyStats, budget_us: f64) {
    println!(
        "{label}: iterations={iterations} mean={:.2}us p95={:.2}us max={:.2}us min={:.2}us budget={budget_us:.0}us",
        stats.mean_us(),
        stats.p95_us(),
        stats.max_us(),
        stats.min_us()
    );
}

#[test]
fn discovery_and_arbitration_latency_microbenchmarks() {
    let (snapshot, own_pid) = realistic_snapshot();
    assert_eq!(snapshot.processes.len(), FIXTURE_PROCESS_COUNT);
    assert_eq!(snapshot.foreground_pid, Some(FOREGROUND_PID));
    assert!(!snapshot.amwin_running());

    let config = Config::default();

    // 1. Registry::build(&Config::default())
    let registry_iterations = 25usize;
    let warm_registry = Registry::build(&config);
    assert_eq!(warm_registry.all().len(), BUILTIN_PROFILE_COUNT);
    drop(warm_registry);

    let mut registry_samples = Vec::with_capacity(registry_iterations);
    let mut last_registry = None;
    for _ in 0..registry_iterations {
        let start = Instant::now();
        let built = Registry::build(&config);
        let elapsed = start.elapsed();
        registry_samples.push(elapsed);
        last_registry = Some(std::hint::black_box(built));
    }
    let registry = last_registry.expect("registry iterations ran");
    assert_eq!(registry.all().len(), BUILTIN_PROFILE_COUNT);
    let registry_stats = LatencyStats::from_samples(registry_samples);

    // 2. DiscoverySnapshot::group(&registry)
    let group_iterations = 40usize;
    let warm_group = snapshot.group(&registry);
    assert!(!warm_group.0.is_empty());
    drop(warm_group);

    let mut group_samples = Vec::with_capacity(group_iterations);
    let mut first_group = None;
    let mut groups = Vec::new();
    let mut foreground_profile = None;
    for _ in 0..group_iterations {
        let start = Instant::now();
        let result = snapshot.group(&registry);
        let elapsed = start.elapsed();
        group_samples.push(elapsed);
        let result = std::hint::black_box(result);
        if let Some(expected) = &first_group {
            assert_eq!(
                &result, expected,
                "DiscoverySnapshot::group must be deterministic"
            );
        } else {
            first_group = Some(result.clone());
        }
        let (grouped, foreground, amwin) = result;
        assert!(!amwin, "fixture must not contain AMWin-RP");
        groups = grouped;
        foreground_profile = foreground;
    }
    let group_stats = LatencyStats::from_samples(group_samples);
    assert_eq!(
        foreground_profile.as_deref(),
        Some("opencode"),
        "windowed foreground fixture process must resolve to opencode"
    );

    let grouped_ids: BTreeSet<&str> = groups.iter().map(|g| g.profile_id.as_str()).collect();
    for expected_id in [
        "opencode",
        "codex-desktop",
        "codex-cli",
        "antigravity",
        "commandcode",
        "hermes",
        "deepseek-harness",
        "claude-code",
        "claude-desktop",
        "orca",
        "t3-code",
        "cursor",
        "vscode",
        "gimp",
        "rustrover",
        "chrome",
        "blender",
    ] {
        assert!(
            grouped_ids.contains(expected_id),
            "expected grouped profile {expected_id}; got {grouped_ids:?}"
        );
    }

    // 3. running_apps_with_index(&snapshot, &registry, own_pid, 60, &by_pid)
    let by_pid = snapshot.process_index();
    let running_iterations = 40usize;
    let warm_running = running_apps_with_index(&snapshot, &registry, own_pid, 60, &by_pid);
    assert!(!warm_running.is_empty());
    drop(warm_running);

    let mut running_samples = Vec::with_capacity(running_iterations);
    let mut first_running = None;
    let mut running_apps = Vec::new();
    for _ in 0..running_iterations {
        let start = Instant::now();
        let apps = running_apps_with_index(&snapshot, &registry, own_pid, 60, &by_pid);
        let elapsed = start.elapsed();
        running_samples.push(elapsed);
        let apps = std::hint::black_box(apps);
        if let Some(expected) = &first_running {
            assert_eq!(
                &apps, expected,
                "running_apps_with_index must be deterministic"
            );
        } else {
            first_running = Some(apps.clone());
        }
        running_apps = apps;
    }
    let running_stats = LatencyStats::from_samples(running_samples);
    assert!(
        running_apps.len() <= 60,
        "running app limit must be honored, got {}",
        running_apps.len()
    );
    assert!(
        !running_apps
            .iter()
            .any(|app| app.exe_name.eq_ignore_ascii_case("signal.exe")),
        "SIGNAL's own process must not be listed"
    );
    assert!(
        !running_apps.iter().any(|app| {
            let exe = app.exe_name.to_ascii_lowercase();
            crate::is_system_process_name(&exe)
        }),
        "Windows system processes must not be listed as apps"
    );
    let opencode = running_apps
        .iter()
        .find(|app| app.profile_id.as_deref() == Some("opencode"))
        .expect("opencode fixture app");
    assert!(opencode.foreground, "opencode fixtures owns the foreground");
    assert_eq!(
        opencode.session_start_ms,
        Some(FIXTURE_BASE_MS + 10_000),
        "OpenCode session anchors on the windowed desktop root"
    );
    assert_eq!(
        opencode.process_count, 3,
        "desktop root and both helper children fold into one process count"
    );

    // 4. Arbiter::evaluate(...)
    let mut candidates: Vec<Candidate> = groups
        .iter()
        .filter_map(|group| {
            let profile = registry.get(&group.profile_id)?;
            let session_start_ms = group
                .processes
                .iter()
                .map(|identity| identity.start_ms)
                .min()
                .unwrap_or(FIXTURE_BASE_MS);
            Some(Candidate {
                profile_id: profile.id.clone(),
                category: profile.category,
                priority: profile.priority,
                session_start_ms,
                has_window: group.has_window,
            })
        })
        .collect();
    candidates.sort_by(|a, b| a.profile_id.cmp(&b.profile_id));
    assert!(
        candidates.len() >= 20,
        "fixture should yield a substantial candidate set, got {}",
        candidates.len()
    );

    let arbitration_base_ms = FIXTURE_BASE_MS + 200_000;
    let mut arbitration_input = ArbitrationInput {
        now_ms: arbitration_base_ms,
        mode: SelectionMode::Priority,
        pinned_profile_id: None,
        idle: false,
        amwin_running: false,
        auto_pause_with_amwin: false,
        fallback_to_priority: true,
        debounce_ms: 1_200,
        foreground_profile_id: foreground_profile.clone(),
        candidates,
    };

    let arbiter_iterations = 500usize;
    let mut arbiter = Arbiter::new();
    let warm_decision = arbiter.evaluate(&arbitration_input);
    assert_eq!(
        warm_decision.profile_id.as_deref(),
        Some("opencode"),
        "priority mode selects the highest-priority running agent"
    );
    arbiter.reset();

    let mut arbiter_samples = Vec::with_capacity(arbiter_iterations);
    let mut last_decision = None;
    for iteration in 0..arbiter_iterations {
        arbitration_input.now_ms = arbitration_base_ms + (iteration as i64) * 50;
        let start = Instant::now();
        let decision = arbiter.evaluate(&arbitration_input);
        let elapsed = start.elapsed();
        arbiter_samples.push(elapsed);
        last_decision = Some(std::hint::black_box(decision));
    }
    let arbiter_stats = LatencyStats::from_samples(arbiter_samples);
    let last_decision = last_decision.expect("arbiter iterations ran");
    assert_eq!(
        last_decision.profile_id.as_deref(),
        Some("opencode"),
        "priority selection stays stable across ticks"
    );
    assert_eq!(last_decision.source, SelectionSource::Priority);

    let profile_label = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    println!("\n=== SIGNAL W9 registry/icon/discovery micro-benchmark ({profile_label}) ===");
    println!(
        "fixture: {} processes, {} grouped profiles, {} running apps (limit 60), {} arbiter candidates",
        snapshot.processes.len(),
        groups.len(),
        running_apps.len(),
        arbitration_input.candidates.len()
    );
    print_latency(
        "Registry::build",
        registry_iterations,
        &registry_stats,
        budgets::REGISTRY_BUILD_US,
    );
    print_latency(
        "DiscoverySnapshot::group",
        group_iterations,
        &group_stats,
        budgets::GROUP_US,
    );
    print_latency(
        "running_apps_with_index",
        running_iterations,
        &running_stats,
        budgets::RUNNING_APPS_US,
    );
    print_latency(
        "Arbiter::evaluate",
        arbiter_iterations,
        &arbiter_stats,
        budgets::ARBITER_EVALUATE_US,
    );

    let registry_max_us = registry_stats.max_us();
    assert!(
        registry_max_us < budgets::REGISTRY_BUILD_US,
        "Registry::build max {registry_max_us:.2}us exceeded {:.0}us budget",
        budgets::REGISTRY_BUILD_US
    );
    let group_max_us = group_stats.max_us();
    assert!(
        group_max_us < budgets::GROUP_US,
        "DiscoverySnapshot::group max {group_max_us:.2}us exceeded {:.0}us budget",
        budgets::GROUP_US
    );
    let running_max_us = running_stats.max_us();
    assert!(
        running_max_us < budgets::RUNNING_APPS_US,
        "running_apps_with_index max {running_max_us:.2}us exceeded {:.0}us budget",
        budgets::RUNNING_APPS_US
    );
    let arbiter_max_us = arbiter_stats.max_us();
    assert!(
        arbiter_max_us < budgets::ARBITER_EVALUATE_US,
        "Arbiter::evaluate max {arbiter_max_us:.2}us exceeded {:.0}us budget",
        budgets::ARBITER_EVALUATE_US
    );
}

fn is_system_process_name(lower_exe: &str) -> bool {
    matches!(
        lower_exe,
        "system"
            | "registry"
            | "smss.exe"
            | "csrss.exe"
            | "wininit.exe"
            | "services.exe"
            | "lsass.exe"
            | "winlogon.exe"
            | "dwm.exe"
            | "svchost.exe"
            | "explorer.exe"
            | "runtimebroker.exe"
            | "searchhost.exe"
            | "searchapp.exe"
            | "applicationframehost.exe"
            | "conhost.exe"
            | "taskhostw.exe"
            | "sihost.exe"
            | "ctfmon.exe"
            | "audiodg.exe"
            | "msmpeng.exe"
            | "securityhealthservice.exe"
    )
}
