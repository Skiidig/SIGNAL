//! Admission for explicitly reusable Windows preview profiles.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetFileInformationByHandle, GetVolumeInformationW, BY_HANDLE_FILE_INFORMATION,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    KEY_QUERY_VALUE, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
};
use windows::Win32::System::WindowsProgramming::DRIVE_FIXED;

pub(crate) const DEFAULT_PROFILE_ID: &str = "daily";

/// Where reusable profiles live. `LocalAppData` is the production default
/// (`%LOCALAPPDATA%\SIGNAL\profiles`); `Portable` sits beside the executable
/// (`<exe_dir>\data\profiles`) for removable/USB-style runs. Disposable
/// `SIGNAL_V21_DATA_ROOT` runs are a separate mode handled in `state.rs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StorageMode {
    LocalAppData,
    Portable,
}

impl StorageMode {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::LocalAppData => "localappdata",
            Self::Portable => "portable",
        }
    }

    pub(crate) fn profiles_root(self) -> Result<PathBuf, String> {
        match self {
            Self::LocalAppData => {
                let base = std::env::var_os("LOCALAPPDATA").filter(|value| !value.is_empty());
                let base =
                    base.ok_or("LOCALAPPDATA is not set; cannot locate SIGNAL profile storage.")?;
                Ok(PathBuf::from(base).join("SIGNAL").join("profiles"))
            }
            Self::Portable => {
                let exe = std::env::current_exe()
                    .map_err(|_| "Could not locate the SIGNAL executable for portable storage.")?;
                let dir = exe.parent().ok_or(
                    "Could not locate the SIGNAL executable directory for portable storage.",
                )?;
                Ok(dir.join("data").join("profiles"))
            }
        }
    }
}

const MARKER: &str = "profile.json";
const LOCK: &str = "profile.lock";
pub(crate) const DIRECTORIES: [&str; 5] = ["config", "data", "logs", "bridge", "webview"];
const MARKER_LIMIT: u64 = 1024;
const ENTRY_LIMIT: usize = 20_000;

pub(crate) struct Profile {
    root: PathBuf,
    id: String,
}

pub(crate) struct ProfileLease {
    _directories: Vec<File>,
    _marker: File,
    _lock: File,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ownership {
    version: u32,
    mode: String,
    profile: String,
    volume: u32,
    directory: u64,
}

impl Profile {
    pub(crate) fn resolve_with_mode(id: &str, mode: StorageMode) -> Result<Self, String> {
        let base = mode.profiles_root()?;
        let profile = Self::new(&base, id)?;
        verify_fixed_ntfs_for(&base)?;
        verify_webview_policy()?;
        // Read-only validation also precedes the ordinary singleton's show signal.
        // Missing profile-storage parents (a fresh %LOCALAPPDATA%\SIGNAL) are
        // fine for a read-only report; `acquire` provisions them one by one.
        let _parents = profile.pin_existing_parents()?;
        match fs::symlink_metadata(&profile.root) {
            Ok(_) => {
                let root = pin_directory(&profile.root)?;
                if profile.is_uninitialized_candidate()? {
                    // Pre-initialization root (e.g. the deploy migration
                    // copied settings/bridge/data here but no marker or
                    // lock exists yet): validate the layout read-only, pin
                    // only the subdirectories that are present, and let a
                    // later `acquire` mint the marker. An unknown entry or
                    // a redirected component still fails closed.
                    profile.verify_root_entries()?;
                    profile.audit_present_contents()?;
                } else {
                    profile.open_marker(&profile.ownership(&root)?)?;
                    profile.verify_root_entries()?;
                    for name in DIRECTORIES {
                        pin_directory(&profile.root.join(name))?;
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err("Could not inspect the SIGNAL profile.".into()),
        }
        Ok(profile)
    }

    fn new(base: &Path, id: &str) -> Result<Self, String> {
        if !(1..=48).contains(&id.len())
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        {
            return Err(
                "Use a SIGNAL profile ID of 1–48 lowercase letters, digits or hyphens.".into(),
            );
        }
        Ok(Self {
            root: base.join(format!("profile-{id}")),
            id: id.into(),
        })
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    /// Pin every ancestor that currently exists, stopping at the first
    /// missing one. Used by read-only resolution so a fresh storage root
    /// (no `profiles\` yet) still reports cleanly without creating anything.
    fn pin_existing_parents(&self) -> Result<Vec<File>, String> {
        let parents: Vec<_> = self.root.ancestors().skip(1).collect();
        let mut pinned = Vec::new();
        for parent in parents.into_iter().rev() {
            match fs::symlink_metadata(parent) {
                Ok(_) => pinned.push(pin_directory(parent)?),
                Err(error) if error.kind() == io::ErrorKind::NotFound => break,
                Err(_) => return Err("Could not inspect the SIGNAL profile storage.".into()),
            }
        }
        Ok(pinned)
    }

    /// Provision missing ancestors one directory at a time, pinning each
    /// verified directory before creating the next. Existing ancestors must
    /// already be ordinary directories (`pin_directory` rejects reparse
    /// points); nothing is created through a redirected component.
    fn ensure_parents(&self) -> Result<Vec<File>, String> {
        let parents: Vec<_> = self.root.ancestors().skip(1).collect();
        let mut pinned = Vec::new();
        for parent in parents.into_iter().rev() {
            match fs::symlink_metadata(parent) {
                Ok(_) => pinned.push(pin_directory(parent)?),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    fs::create_dir(parent)
                        .map_err(|_| "Could not provision SIGNAL profile storage.")?;
                    pinned.push(pin_directory(parent)?);
                }
                Err(_) => return Err("Could not inspect the SIGNAL profile storage.".into()),
            }
        }
        Ok(pinned)
    }

    fn ownership(&self, root: &File) -> Result<Ownership, String> {
        let info = file_info(root)?;
        Ok(Ownership {
            version: 1,
            // Production marker mode. Legacy sandbox markers
            // (`v21-mock-preview`) are never copied to the new roots — the
            // deploy migration copies settings/bridge/data only — so a
            // fresh marker minted here is the ownership authority for this
            // directory on this volume, exactly as before.
            mode: "signal-v21".into(),
            profile: self.id.clone(),
            volume: info.dwVolumeSerialNumber,
            directory: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        })
    }

    fn open_marker(&self, expected: &Ownership) -> Result<File, String> {
        let file = ordinary_file(&self.root.join(MARKER), FILE_SHARE_READ.0)
            .map_err(|_| "The V2.1 profile has no valid ownership marker.")?;
        let mut bytes = Vec::new();
        (&file)
            .take(MARKER_LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Could not read V2.1 profile ownership.")?;
        if bytes.len() as u64 > MARKER_LIMIT
            || serde_json::from_slice::<Ownership>(&bytes).ok().as_ref() != Some(expected)
        {
            return Err("Unknown, incomplete or incompatible V2.1 profile ownership.".into());
        }
        Ok(file)
    }

    /// True when neither ownership marker nor lease lock exists yet. A
    /// root in that state is either brand-new or was pre-provisioned with
    /// audited contents (the one-time deploy migration copies settings,
    /// bridge and data into the new root before first launch); both may
    /// mint on `acquire` after the audit below. A root with a lock but no
    /// marker is an interrupted initialization and stays quarantined.
    fn is_uninitialized_candidate(&self) -> Result<bool, String> {
        let marker_absent = path_absent(&self.root.join(MARKER))?;
        let lock_absent = path_absent(&self.root.join(LOCK))?;
        Ok(marker_absent && lock_absent)
    }

    pub(crate) fn acquire(&self) -> Result<ProfileLease, String> {
        let mut directories = self.ensure_parents()?;
        let mut first = match fs::create_dir(&self.root) {
            Ok(()) => true,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => false,
            Err(_) => return Err("Could not reserve the SIGNAL profile.".into()),
        };
        let mut migrated_candidate = false;
        if !first && self.is_uninitialized_candidate()? {
            // Validate the pre-provisioned layout BEFORE creating the lock
            // or any missing subdirectory, so an unknown or redirected
            // root is preserved untouched (and gets no lock/webview).
            self.verify_root_entries()?;
            self.audit_present_contents()?;
            first = true;
            migrated_candidate = true;
        }
        let root = pin_directory(&self.root)?;
        let ownership = self.ownership(&root)?;
        directories.push(root);

        // Reopening an initialized profile never recreates its marker.
        // Only a first initialization -- a root we just created, or an
        // audited marker-less/lock-less migrated root -- mints one. An
        // interrupted first initialization (lock present, marker absent)
        // remains quarantined for manual inspection via `open_marker`.
        let marker = if first {
            None
        } else {
            Some(self.open_marker(&ownership)?)
        };
        let lock_path = self.root.join(LOCK);
        let lock = if first {
            create_file(&lock_path).map_err(|_| "Could not establish V2.1 profile ownership.")?
        } else {
            ordinary_file(&lock_path, 0)
                .map_err(|_| "The V2.1 profile lease is unavailable or already owned.")?
        };
        if lock.metadata().map_err(|_| "Invalid profile lease.")?.len() != 0 {
            return Err("Invalid V2.1 profile lease.".into());
        }
        for name in DIRECTORIES {
            let child = self.root.join(name);
            if first {
                // A migrated candidate may already carry config/bridge/data;
                // the exclusive lock above makes this process the only
                // initializer, so an existing directory is pinned, not feared.
                match fs::create_dir(&child) {
                    Ok(()) => {}
                    Err(error)
                        if migrated_candidate && error.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(_) => return Err("Could not initialize the SIGNAL profile.".into()),
                }
            }
            directories.push(pin_directory(&child)?);
        }
        self.audit_contents()?;
        let marker = if let Some(marker) = marker {
            marker
        } else {
            let stage = self.root.join("profile.initializing");
            let mut file = create_file(&stage).map_err(|_| "Could not mark V2.1 ownership.")?;
            serde_json::to_writer(&mut file, &ownership)
                .map_err(|_| "Could not write V2.1 profile ownership.")?;
            file.sync_all()
                .map_err(|_| "Could not commit V2.1 profile ownership.")?;
            drop(file);
            move_to_unused(&stage, &self.root.join(MARKER))
                .map_err(|_| "Could not commit V2.1 profile ownership.")?;
            self.open_marker(&ownership)?
        };
        Ok(ProfileLease {
            _directories: directories,
            _marker: marker,
            _lock: lock,
        })
    }

    fn verify_root_entries(&self) -> Result<(), String> {
        for entry in
            fs::read_dir(&self.root).map_err(|_| "Could not inspect the profile layout.")?
        {
            let name = entry
                .map_err(|_| "Could not inspect the profile layout.")?
                .file_name();
            if !DIRECTORIES
                .iter()
                .chain([MARKER, LOCK].iter())
                .any(|allowed| name == *allowed)
            {
                return Err("The V2.1 profile contains an unrecognized root entry.".into());
            }
        }
        Ok(())
    }

    fn audit_contents(&self) -> Result<(), String> {
        self.audit_contents_inner(false)
    }

    /// Audit only the subdirectories that already exist (used for a
    /// marker-less migrated root before any mutation). Missing ones are
    /// skipped; present ones must pass exactly the same checks.
    fn audit_present_contents(&self) -> Result<(), String> {
        self.audit_contents_inner(true)
    }

    fn audit_contents_inner(&self, present_only: bool) -> Result<(), String> {
        self.verify_root_entries()?;
        let config = self.root.join("config").join("config.json");
        let mut pending: Vec<_> = Vec::new();
        for name in DIRECTORIES {
            let dir = self.root.join(name);
            if name == "webview" {
                // Pin the WebView2 data directory itself so a junction or
                // rename cannot redirect it, but never walk its contents:
                // Chromium maintains thousands of ephemeral cache files that
                // are not SIGNAL profile data and would exceed the audit
                // limit on startup.
                let exists = if present_only {
                    match fs::symlink_metadata(&dir) {
                        Ok(_) => true,
                        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
                        Err(_) => return Err("Could not inspect the SIGNAL profile.".into()),
                    }
                } else {
                    true
                };
                if exists {
                    let _directory = pin_directory(&dir)?;
                }
                continue;
            }
            if present_only {
                match fs::symlink_metadata(&dir) {
                    Ok(_) => pending.push(dir),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                    Err(_) => return Err("Could not inspect the SIGNAL profile.".into()),
                }
            } else {
                pending.push(dir);
            }
        }
        let mut entries = 0;
        while let Some(dir) = pending.pop() {
            let _directory = pin_directory(&dir)?;
            for entry in fs::read_dir(&dir).map_err(|_| "Could not inspect profile contents.")? {
                entries += 1;
                if entries > ENTRY_LIMIT {
                    return Err("V2.1 profile exceeds the inspection limit.".into());
                }
                let entry = entry.map_err(|_| "Could not inspect a profile entry.")?;
                let kind = entry
                    .file_type()
                    .map_err(|_| "Could not classify a profile entry.")?;
                if kind.is_dir() {
                    pending.push(entry.path());
                } else {
                    let file = ordinary_file(&entry.path(), FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
                        .map_err(|_| "V2.1 profile contains a redirected or unavailable file.")?;
                    if entry.path() == config {
                        crate::config_store::verify_preview_version(&file)?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn verify_fixed_ntfs_for(path: &Path) -> Result<(), String> {
    // Validate the volume that actually holds the target storage, whatever
    // drive letter that is (%LOCALAPPDATA% is usually C:, portable installs
    // may sit anywhere). A UNC/relative target has no local drive to check.
    let wide_root = drive_root_wide(path)
        .ok_or("Reusable SIGNAL profiles require a fixed local NTFS volume for profile storage.")?;
    let mut filesystem = [0u16; 16];
    // SAFETY: The drive string and output buffer are valid for the calls.
    if unsafe { GetDriveTypeW(PCWSTR(wide_root.as_ptr())) } != DRIVE_FIXED
        || unsafe {
            GetVolumeInformationW(
                PCWSTR(wide_root.as_ptr()),
                None,
                None,
                None,
                None,
                Some(&mut filesystem),
            )
        }
        .is_err()
        || filesystem[..5] != [b'N' as u16, b'T' as u16, b'F' as u16, b'S' as u16, 0]
    {
        return Err(
            "Reusable SIGNAL profiles require a fixed local NTFS volume for profile storage."
                .into(),
        );
    }
    Ok(())
}

/// The `X:\` root of an absolute DOS path as a NUL-terminated wide string,
/// or `None` when `path` has no ASCII drive-letter prefix.
fn drive_root_wide(path: &Path) -> Option<Vec<u16>> {
    let text = path.as_os_str().to_string_lossy();
    let bytes = text.as_bytes();
    if bytes.len() < 2 || bytes[1] != b':' || !bytes[0].is_ascii_alphabetic() {
        return None;
    }
    Some(
        format!("{}\\", &text[..2])
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect(),
    )
}

pub(crate) fn verify_webview_policy() -> Result<(), String> {
    if [
        "WEBVIEW2_USER_DATA_FOLDER",
        "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
        "WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER",
        "WEBVIEW2_CHANNEL_SEARCH_KIND",
        "WEBVIEW2_RELEASE_CHANNELS",
    ]
    .iter()
    .any(|var| std::env::var_os(var).is_some())
        || std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_some()
    {
        return Err("A WebView2 runtime override is present.".into());
    }
    let exe = std::env::current_exe().map_err(|_| "Could not identify the preview executable.")?;
    let stem = exe
        .file_stem()
        .ok_or("Could not identify the preview executable.")?;
    let exe = exe
        .file_name()
        .ok_or("Could not identify the preview executable.")?;
    use std::os::windows::ffi::OsStrExt;
    let exe: Vec<_> = exe.encode_wide().chain([0]).collect();
    let stem: Vec<_> = stem.encode_wide().chain([0]).collect();
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for view in [KEY_WOW64_32KEY, KEY_WOW64_64KEY] {
            for policy in [
                "UserDataFolder",
                "BrowserExecutableFolder",
                "AdditionalBrowserArguments",
                "ChannelSearchKind",
                "ReleaseChannels",
            ] {
                let subkey: Vec<_> = format!(r"Software\Policies\Microsoft\Edge\WebView2\{policy}")
                    .encode_utf16()
                    .chain([0])
                    .collect();
                let mut key = HKEY::default();
                // SAFETY: The path is terminated and the key is closed below.
                let result = unsafe {
                    RegOpenKeyExW(
                        hive,
                        PCWSTR(subkey.as_ptr()),
                        None,
                        KEY_QUERY_VALUE | view,
                        &mut key,
                    )
                };
                if matches!(result, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
                    continue;
                }
                if result != ERROR_SUCCESS {
                    return Err("Could not verify WebView2 policy isolation.".into());
                }
                // Both the current identifier and the legacy preview one:
                // a policy value under either name may redirect WebView2.
                let names = [
                    w!("com.signal"),
                    w!("com.signal.v21.preview"),
                    PCWSTR(exe.as_ptr()),
                    PCWSTR(stem.as_ptr()),
                    w!("*"),
                ];
                // Query existence only; never read policy contents.
                let ambiguous = names.into_iter().any(|name| unsafe {
                    let mut bytes = 0;
                    RegQueryValueExW(key, name, None, None, None, Some(&mut bytes))
                        != ERROR_FILE_NOT_FOUND
                });
                let _ = unsafe { RegCloseKey(key) };
                if ambiguous {
                    return Err("A WebView2 policy may override preview isolation.".into());
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn pin_directory(path: &Path) -> Result<File, String> {
    let directory = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .map_err(|_| "A required V2.1 profile directory is unavailable.")?;
    let info = file_info(&directory)?;
    if !ordinary_attributes(info.dwFileAttributes)
        || !directory
            .metadata()
            .map_err(|_| "Could not verify profile directory.")?
            .is_dir()
        || fs::canonicalize(path).ok().as_deref()
            != Some(Path::new(&format!(r"\\?\{}", path.display())))
    {
        return Err("A V2.1 profile directory is redirected or noncanonical.".into());
    }
    Ok(directory)
}

fn path_absent(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(_) => Err("Could not inspect the SIGNAL profile.".into()),
    }
}

fn ordinary_attributes(attributes: u32) -> bool {
    attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
}

fn ordinary_file(path: &Path, sharing: u32) -> Result<File, String> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(sharing)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .map_err(|_| "Could not open an ordinary profile file.")?;
    let info = file_info(&file)?;
    if !ordinary_attributes(info.dwFileAttributes) || info.nNumberOfLinks != 1 {
        return Err("A V2.1 profile file is redirected or shared by another path.".into());
    }
    Ok(file)
}

fn create_file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .create_new(true)
        .open(path)
}

fn file_info(file: &File) -> Result<BY_HANDLE_FILE_INFORMATION, String> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: The borrowed File owns the handle throughout the call.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }
        .map_err(|_| "Could not verify V2.1 profile file identity.")?;
    Ok(info)
}

pub(crate) fn move_to_unused(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::MoveFileW;

    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>()
    };
    let from = wide(from);
    let to = wide(to);
    // SAFETY: The two path buffers are terminated and live through the call.
    unsafe { MoveFileW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr())) }.map_err(io::Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use signal_core::config::{TransportMode, UniversalApp};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "signal-profile-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            assert!(
                pin_directory(&root).is_ok(),
                "test fixture must be an ordinary directory"
            );
            Self(root)
        }

        fn profile(&self) -> Profile {
            Profile::new(&self.0, "mock-fixture").unwrap()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            if pin_directory(&self.0).is_ok() {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
    }

    #[test]
    fn first_create_and_clean_reopen_preserve_saved_policy_without_live_arming() {
        let fixture = Fixture::new();
        let profile = fixture.profile();
        let config_path = profile.root().join("config/config.json");
        let lease = profile.acquire().unwrap();
        let mut config = crate::config_store::load(&config_path).config;
        assert!(!config.idle_detection.enabled);
        let key = "pkg:fixture.editor_fixture123";
        config.universal_apps.push(UniversalApp {
            key: key.into(),
            package_family: Some("fixture.editor_fixture123".into()),
            display_name: "Fixture editor".into(),
            exe_names: vec!["fixture.exe".into()],
            enabled: true,
            ..UniversalApp::default()
        });
        config.discord.mode = TransportMode::Live;
        config.discord.app_id = Some("111111111111111111".into());
        config.idle_detection.enabled = true;
        config.idle_detection.timeout_minutes = 30;
        crate::config_store::save(&config_path, &config).unwrap();
        drop(lease);

        let _lease = profile.acquire().unwrap();
        let reopened = crate::config_store::load(&config_path).config;
        assert_eq!(config, reopened);
        assert_eq!(
            crate::state::session_transport(false, reopened.discord.mode),
            TransportMode::Mock
        );
        // Reopening a profile registers nothing by itself; startup inspection
        // is read-only and never repairs.
        assert!(!crate::platform::startup::is_registered(Some(profile.id())));
    }

    #[test]
    fn lease_excludes_a_second_owner_and_blocks_directory_rename() {
        let fixture = Fixture::new();
        let profile = fixture.profile();
        let lease = profile.acquire().unwrap();
        let contender = fixture.profile();
        assert!(std::thread::spawn(move || contender.acquire().is_err())
            .join()
            .unwrap());
        assert!(fs::rename(profile.root(), fixture.0.join("replacement")).is_err());
        drop(lease);
        assert!(profile.acquire().is_ok());
    }

    #[test]
    fn incomplete_unknown_and_malformed_roots_are_preserved() {
        let fixture = Fixture::new();
        let profile = fixture.profile();
        fs::create_dir(profile.root()).unwrap();
        let unrelated = profile.root().join("owner.txt");
        fs::write(&unrelated, "fixture").unwrap();
        assert!(profile.acquire().is_err());
        assert!(!profile.root().join(LOCK).exists());
        fs::write(profile.root().join(MARKER), br#"{"version":"#).unwrap();
        assert!(profile.acquire().is_err());
        assert_eq!(fs::read_to_string(&unrelated).unwrap(), "fixture");
        assert!(!profile.root().join("webview").exists());
    }

    #[test]
    fn unsupported_mode_version_or_copied_marker_are_rejected() {
        let fixture = Fixture::new();
        let profile = fixture.profile();
        drop(profile.acquire().unwrap());
        let marker = profile.root().join(MARKER);
        let exact = fs::read(&marker).unwrap();
        for (field, wrong) in [
            ("version", serde_json::json!(2)),
            ("mode", serde_json::json!("disposable")),
            ("profile", serde_json::json!("foreign")),
            ("directory", serde_json::json!(0)),
        ] {
            let mut changed: serde_json::Value = serde_json::from_slice(&exact).unwrap();
            changed[field] = wrong;
            let bad = serde_json::to_vec(&changed).unwrap();
            fs::write(&marker, &bad).unwrap();
            assert!(profile.acquire().is_err(), "accepted {field}");
            assert_eq!(fs::read(&marker).unwrap(), bad);
        }
        fs::write(marker, exact).unwrap();
        assert!(profile.acquire().is_ok());
    }

    #[test]
    fn future_config_is_preserved_and_a_shared_file_is_rejected() {
        let fixture = Fixture::new();
        let profile = fixture.profile();
        drop(profile.acquire().unwrap());
        let config = profile.root().join("config/config.json");
        let future = br#"{"version":999}"#;
        fs::write(&config, future).unwrap();
        assert!(profile.acquire().is_err());
        assert_eq!(fs::read(&config).unwrap(), future);
        fs::remove_file(config).unwrap();

        let external = fixture.0.join("unowned.log");
        fs::write(&external, b"untouched").unwrap();
        fs::hard_link(&external, profile.root().join("logs/signal.log")).unwrap();
        assert!(profile.acquire().is_err());
        assert_eq!(fs::read(external).unwrap(), b"untouched");
    }

    #[test]
    fn fresh_profile_mints_in_a_missing_storage_base_and_reopens() {
        let fixture = Fixture::new();
        let base = fixture.0.join("nested").join("profiles");
        let profile = Profile::new(&base, "fresh").unwrap();
        drop(profile.acquire().unwrap());
        assert!(profile.root().join(MARKER).exists());
        // Reopen validates the minted marker against this directory/volume.
        drop(profile.acquire().unwrap());
        let marker: serde_json::Value =
            serde_json::from_slice(&fs::read(profile.root().join(MARKER)).unwrap()).unwrap();
        assert_eq!(marker["mode"], "signal-v21");
        assert_eq!(marker["profile"], "fresh");
    }

    #[test]
    fn migrated_root_without_marker_or_lock_mints_and_preserves_copied_contents() {
        // Mirrors the deploy migration: config/bridge/data copied into a
        // fresh profile root, no marker/lock, logs+webview not yet created.
        let fixture = Fixture::new();
        let profile = fixture.profile();
        fs::create_dir(profile.root()).unwrap();
        for name in ["config", "bridge", "data"] {
            fs::create_dir(profile.root().join(name)).unwrap();
        }
        let config_path = profile.root().join("config/config.json");
        let mut config = crate::config_store::load(&config_path).config;
        config.selection.switch_debounce_ms = 4321;
        crate::config_store::save(&config_path, &config).unwrap();
        fs::write(profile.root().join("bridge/opencode.json"), b"{}").unwrap();
        assert!(!profile.root().join(MARKER).exists());
        assert!(!profile.root().join(LOCK).exists());

        let lease = profile.acquire().unwrap();
        assert!(profile.root().join("logs").exists());
        assert!(profile.root().join("webview").exists());
        drop(lease);
        // Copied contents survive the mint, and reopening validates it.
        let reopened = crate::config_store::load(&config_path).config;
        assert_eq!(reopened.selection.switch_debounce_ms, 4321);
        assert_eq!(
            fs::read(profile.root().join("bridge/opencode.json")).unwrap(),
            b"{}"
        );
        drop(profile.acquire().unwrap());
    }

    #[test]
    fn markerless_root_with_unknown_entry_stays_quarantined_without_mutation() {
        let fixture = Fixture::new();
        let profile = fixture.profile();
        fs::create_dir(profile.root()).unwrap();
        fs::write(profile.root().join("owner.txt"), "fixture").unwrap();
        assert!(profile.acquire().is_err());
        assert!(!profile.root().join(LOCK).exists());
        assert!(!profile.root().join("webview").exists());
        assert_eq!(
            fs::read_to_string(profile.root().join("owner.txt")).unwrap(),
            "fixture"
        );
    }

    #[test]
    fn webview_cache_contents_are_not_audited_but_directory_stays_pinned() {
        let fixture = Fixture::new();
        let profile = fixture.profile();
        drop(profile.acquire().unwrap());
        let external = fixture.0.join("cache.bin");
        fs::write(&external, b"cache").unwrap();
        // A hard link inside webview/ would fail the ordinary-file audit used
        // for SIGNAL profile data; Chromium cache files are intentionally not
        // walked while the directory itself remains pinned and validated.
        fs::hard_link(&external, profile.root().join("webview/cache.bin")).unwrap();
        assert!(profile.acquire().is_ok());
        assert_eq!(fs::read(&external).unwrap(), b"cache");
    }

    #[test]
    fn drive_root_extraction_is_dynamic() {
        assert_eq!(
            drive_root_wide(Path::new(r"C:\Users\Test\AppData\Local\SIGNAL\profiles"))
                .map(|wide| String::from_utf16_lossy(&wide)),
            Some("C:\\\0".to_string())
        );
        assert_eq!(
            drive_root_wide(Path::new(r"D:\portable\data\profiles"))
                .map(|wide| String::from_utf16_lossy(&wide)),
            Some("D:\\\0".to_string())
        );
        assert!(drive_root_wide(Path::new(r"\\server\share\profiles")).is_none());
        assert!(drive_root_wide(Path::new("relative/profiles")).is_none());
    }

    #[test]
    fn profile_id_rejects_paths_and_reparse_metadata_is_denied() {
        for bad in [
            "",
            "..",
            "../run-test",
            "test/child",
            r"test\child",
            "C:relative",
            r"D:\GitHub\SIGNAL\Development\V2-BUILD",
            r"\\?\D:\other",
            "Name",
            "id. ",
        ] {
            assert!(
                Profile::new(Path::new(r"C:\signal-profiles"), bad).is_err(),
                "accepted {bad}"
            );
        }
        let profile = Profile::new(Path::new(r"C:\signal-profiles"), "test-2").unwrap();
        assert_eq!(profile.id(), "test-2");
        assert_eq!(
            profile.root(),
            Path::new(r"C:\signal-profiles").join("profile-test-2")
        );
        assert!(!ordinary_attributes(FILE_ATTRIBUTE_REPARSE_POINT.0 | 0x10));
        assert!(ordinary_attributes(0x10));
    }
}
