//! Isolated per-user Windows startup registration for SIGNAL.
//!
//! The reserved value name is deliberately distinct from V1's `SIGNAL`
//! entry. Mutation is gated by the caller on a reusable LocalAppData
//! profile (see `AppState::startup_change_allowed`); disposable and
//! portable runs always use `PreviewStartup`, which never opens a
//! writable registry key.

use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, REG_VALUE_TYPE,
};

/// Reserved HKCU Run value name. Deliberately NOT renamed to plain
/// `SIGNAL`: V1 owns that entry, and this name is the transition-safe
/// identity existing V2.1 installs already registered. Reconciliation
/// upgrades the *command* stored here; the value name stays stable.
pub const RESERVED_VALUE_NAME: &str = "SIGNAL V2.1 Preview";

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const MAX_VALUE_BYTES: u32 = 128 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Registration {
    Unavailable,
    Absent,
    /// The stored command is exactly the current canonical command.
    Owned,
    /// The stored command is a legacy V2.1-preview command for this same
    /// reserved entry (`--preview-profile <id>`, or `--preview-profile
    /// daily` left behind by a moved daily-driver binary). It is ours —
    /// never a conflict — and reconciliation rewrites it to the canonical
    /// `--profile` form (or deletes it) instead of refusing to touch it.
    OwnedLegacy,
    Conflict,
}

struct InspectedEntry<'a> {
    expected_command: &'a str,
    actual_command: Option<&'a str>,
    /// The caller has already established that the actual command is a
    /// legacy form owned by this entry (see `Registration::OwnedLegacy`).
    legacy_owned: bool,
}

impl Registration {
    fn classify(entry: Option<InspectedEntry<'_>>) -> Self {
        let Some(entry) = entry else {
            return Self::Unavailable;
        };
        match entry.actual_command {
            None => Self::Absent,
            Some(command) if command == entry.expected_command => Self::Owned,
            Some(_) if entry.legacy_owned => Self::OwnedLegacy,
            Some(_) => Self::Conflict,
        }
    }

    pub(crate) fn is_owned(self) -> bool {
        matches!(self, Self::Owned | Self::OwnedLegacy)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StartupChange {
    EnableIfAbsent,
    DisableIfOwned,
}

/// An adapter owns one exact HKCU Run name and one exact REG_SZ command:
/// a quoted canonical local executable, then --profile and its validated ID.
/// The legacy `--preview-profile` spelling (see `Registration::OwnedLegacy`)
/// is recognized at the same reserved name so it can be upgraded in place.
/// Treat anything else at the reserved name as a conflict. Apply must recheck
/// that condition at mutation time and use no shell or elevation.
pub(crate) trait LaunchRegistration {
    fn inspect(&self) -> Result<Registration, &'static str>;
    fn apply(&mut self, change: StartupChange) -> Result<(), &'static str>;
}

pub(crate) fn reconcile(
    adapter: &mut impl LaunchRegistration,
    desired: bool,
) -> Result<Registration, &'static str> {
    let change = match (adapter.inspect()?, desired) {
        (Registration::Absent, true) => StartupChange::EnableIfAbsent,
        // Legacy-owned but not canonical: enabling rewrites the command to
        // the current `--profile` form instead of treating it as a conflict.
        (Registration::OwnedLegacy, true) => StartupChange::EnableIfAbsent,
        (Registration::Owned, false) | (Registration::OwnedLegacy, false) => {
            StartupChange::DisableIfOwned
        }
        (Registration::Conflict, _) => {
            return Err("Startup entry conflicts with preview ownership.")
        }
        (status, _) => return Ok(status),
    };
    adapter.apply(change)?;
    let observed = adapter.inspect()?;
    match (desired, observed) {
        (true, Registration::Owned) | (false, Registration::Absent) => Ok(observed),
        _ => Err("Startup registration changed during reconciliation."),
    }
}

/// The registry adapter is available in every build: writing the single
/// reserved HKCU Run value is a narrow, explicit owner action (exact
/// command, no shell/elevation), independent of the Discord transport
/// capability boundary. The *caller* (`AppState`) gates mutation on a
/// reusable LocalAppData profile, so disposable and portable runs can
/// never register startup. This used to be tied to the `live-discord`
/// feature, which made the toggle fail with a stale "preview build"
/// error in normal builds launched with a reusable profile.
pub fn changes_allowed() -> bool {
    true
}

/// Build the exact command stored in the reserved HKCU Run value. The whole
/// executable path is quoted so spaces are preserved; the profile ID is
/// validated/admitted separately by `preview_profile`.
pub(crate) fn expected_command(exe_path: impl AsRef<Path>, profile_id: &str) -> String {
    format!(
        "\"{}\" --profile {}",
        exe_path.as_ref().display(),
        profile_id
    )
}

/// The pre-2.1 canonical spelling. Still accepted at launch as an alias and
/// recognized here as legacy-owned so existing registrations upgrade
/// cleanly instead of deadlocking as conflicts.
pub(crate) fn legacy_command(exe_path: impl AsRef<Path>, profile_id: &str) -> String {
    format!(
        "\"{}\" --preview-profile {}",
        exe_path.as_ref().display(),
        profile_id
    )
}

/// True when `actual` carries the legacy `--preview-profile daily` token
/// (end of command or followed by a space) — the shape the daily-driver
/// registration used before `--profile` became primary. `daily2` and
/// friends do not match.
fn contains_legacy_daily(actual: &str) -> bool {
    let needle = " --preview-profile daily";
    actual.ends_with(needle)
        || actual
            .split(needle)
            .nth(1)
            .is_some_and(|rest| rest.starts_with(' '))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The isolated Windows startup adapter. All failures are fail-closed and the
/// reserved value is only ever written with the exact expected command.
pub(crate) struct WindowsStartup {
    pub(crate) expected_command: String,
    legacy_command: String,
    profile_id: String,
}

impl WindowsStartup {
    pub(crate) fn for_profile(profile_id: &str) -> Result<Self, &'static str> {
        let exe = std::env::current_exe()
            .map_err(|_| "Could not locate the SIGNAL executable for startup registration.")?;
        if !exe.is_absolute() {
            return Err("The SIGNAL executable path is not absolute.");
        }
        Ok(Self {
            expected_command: expected_command(&exe, profile_id),
            legacy_command: legacy_command(&exe, profile_id),
            profile_id: profile_id.to_owned(),
        })
    }

    fn query_value(&self, key: HKEY) -> Result<Registration, &'static str> {
        let value_name = wide(RESERVED_VALUE_NAME);
        let mut kind = REG_VALUE_TYPE::default();
        let mut bytes = 0u32;
        // SAFETY: key is open for KEY_QUERY_VALUE and the name is terminated.
        // This first call asks only for the value type and byte length.
        let queried = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(value_name.as_ptr()),
                None,
                Some(&mut kind as *mut REG_VALUE_TYPE),
                None,
                Some(&mut bytes as *mut u32),
            )
        };
        match queried {
            ERROR_SUCCESS => {}
            ERROR_FILE_NOT_FOUND => return Ok(Registration::Absent),
            _ => return Err("Could not inspect the Windows startup entry."),
        }
        if kind != REG_SZ || bytes == 0 || !bytes.is_multiple_of(2) || bytes > MAX_VALUE_BYTES {
            return Ok(Registration::Conflict);
        }
        let mut buffer = vec![0u16; (bytes as usize) / 2];
        let mut actual = bytes;
        let mut actual_kind = REG_VALUE_TYPE::default();
        // SAFETY: buffer is sized for `bytes` and the API writes at most that
        // many bytes into it; the name is terminated.
        let queried = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(value_name.as_ptr()),
                None,
                Some(&mut actual_kind as *mut REG_VALUE_TYPE),
                Some(buffer.as_mut_ptr().cast::<u8>()),
                Some(&mut actual as *mut u32),
            )
        };
        if queried != ERROR_SUCCESS
            || actual_kind != REG_SZ
            || actual != bytes
            || actual as usize != buffer.len() * 2
        {
            return Ok(Registration::Conflict);
        }
        let Some((&terminator, text)) = buffer.split_last() else {
            return Ok(Registration::Conflict);
        };
        if terminator != 0 || text.contains(&0) {
            return Ok(Registration::Conflict);
        }
        let Ok(actual_command) = String::from_utf16(text) else {
            return Ok(Registration::Conflict);
        };
        // Legacy-owned forms at this reserved name: the exact pre-2.1
        // command for this executable/profile, or a `--preview-profile
        // daily` command left by the daily driver when this profile is
        // `daily` (its executable path may have moved since registration).
        let legacy_owned = actual_command == self.legacy_command
            || (self.profile_id == crate::preview_profile::DEFAULT_PROFILE_ID
                && contains_legacy_daily(&actual_command));
        Ok(Registration::classify(Some(InspectedEntry {
            expected_command: &self.expected_command,
            actual_command: Some(&actual_command),
            legacy_owned,
        })))
    }

    fn open_run_key(
        &self,
        access: windows::Win32::System::Registry::REG_SAM_FLAGS,
    ) -> Result<HKEY, &'static str> {
        let mut key = HKEY::default();
        let subkey = wide(RUN_KEY);
        // SAFETY: the subkey is terminated and the returned handle is closed
        // by the caller on success.
        let opened = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                None,
                access,
                &mut key,
            )
        };
        match opened {
            ERROR_SUCCESS => Ok(key),
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => {
                Err("The Windows startup registry key does not exist.")
            }
            _ => Err("Could not open the Windows startup registry key."),
        }
    }

    fn write_value(&self) -> Result<(), &'static str> {
        let key = self.open_run_key(KEY_QUERY_VALUE | KEY_SET_VALUE)?;
        let value_name = wide(RESERVED_VALUE_NAME);
        let command = wide(&self.expected_command);
        // SAFETY: the command slice lives for the call and is a UTF-16 REG_SZ
        // including its terminating null.
        let data =
            unsafe { std::slice::from_raw_parts(command.as_ptr().cast::<u8>(), command.len() * 2) };
        // SAFETY: key is open for KEY_SET_VALUE and the name is terminated.
        let written =
            unsafe { RegSetValueExW(key, PCWSTR(value_name.as_ptr()), None, REG_SZ, Some(data)) };
        // SAFETY: key was opened by `open_run_key` and is closed exactly once.
        let closed = unsafe { RegCloseKey(key) };
        if written != ERROR_SUCCESS || closed != ERROR_SUCCESS {
            return Err("Could not update Windows startup registration.");
        }
        Ok(())
    }

    fn delete_value(&self) -> Result<(), &'static str> {
        let key = self.open_run_key(KEY_QUERY_VALUE | KEY_SET_VALUE)?;
        let value_name = wide(RESERVED_VALUE_NAME);
        // SAFETY: key is open for KEY_SET_VALUE and the name is terminated.
        let deleted = unsafe { RegDeleteValueW(key, PCWSTR(value_name.as_ptr())) };
        // SAFETY: key was opened by `open_run_key` and is closed exactly once.
        let closed = unsafe { RegCloseKey(key) };
        if deleted != ERROR_SUCCESS || closed != ERROR_SUCCESS {
            return Err("Could not remove Windows startup registration.");
        }
        Ok(())
    }
}

impl LaunchRegistration for WindowsStartup {
    fn inspect(&self) -> Result<Registration, &'static str> {
        let mut key = HKEY::default();
        let subkey = wide(RUN_KEY);
        // SAFETY: the subkey is terminated and `key` is closed below on success.
        let opened = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                None,
                KEY_QUERY_VALUE,
                &mut key,
            )
        };
        match opened {
            ERROR_SUCCESS => {}
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => return Ok(Registration::Absent),
            _ => return Err("Could not open the Windows startup registry key."),
        }
        let result = self.query_value(key);
        // SAFETY: key was opened successfully above and is closed exactly once.
        let closed = unsafe { RegCloseKey(key) };
        let registration = result?;
        if closed != ERROR_SUCCESS {
            return Err("Could not close the Windows startup registry key.");
        }
        Ok(registration)
    }

    fn apply(&mut self, change: StartupChange) -> Result<(), &'static str> {
        match (change, self.inspect()?) {
            (StartupChange::EnableIfAbsent, Registration::Absent)
            | (StartupChange::EnableIfAbsent, Registration::Owned)
            | (StartupChange::EnableIfAbsent, Registration::OwnedLegacy) => self.write_value(),
            (StartupChange::DisableIfOwned, Registration::Owned)
            | (StartupChange::DisableIfOwned, Registration::OwnedLegacy) => self.delete_value(),
            (StartupChange::DisableIfOwned, Registration::Absent) => Ok(()),
            (_, Registration::Conflict) => Err("Startup entry conflicts with preview ownership."),
            (_, Registration::Unavailable) => Err("Startup registration is unavailable."),
        }
    }
}

pub(crate) struct PreviewStartup;

impl LaunchRegistration for PreviewStartup {
    fn inspect(&self) -> Result<Registration, &'static str> {
        Ok(Registration::classify(None))
    }

    fn apply(&mut self, _: StartupChange) -> Result<(), &'static str> {
        Err("Startup registration requires a reusable LocalAppData profile.")
    }
}

/// Read-only startup status for the current process. Runs without a
/// reusable profile use the unavailable fallback and never read the
/// registry; a profile runs inspect the reserved value read-only.
pub fn is_registered(profile_id: Option<&str>) -> bool {
    let inspected = match profile_id {
        Some(profile_id) => {
            WindowsStartup::for_profile(profile_id).and_then(|adapter| adapter.inspect())
        }
        None => PreviewStartup.inspect(),
    };
    inspected.map(|status| status.is_owned()).unwrap_or(false)
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    pub(crate) const OWNED_COMMAND: &str =
        r#""D:\SIGNAL Preview\signal-v21.exe" --profile fixture"#;
    pub(crate) const LEGACY_COMMAND: &str =
        r#""D:\SIGNAL Preview\signal-v21.exe" --preview-profile fixture"#;
    pub(crate) const DRIFTED_COMMAND: &str =
        r#""D:\SIGNAL Preview\signal-v21.exe" --preview-profile other"#;

    #[derive(Default)]
    pub(crate) struct FakeStartup {
        pub(crate) entry: Option<&'static str>,
        pub(crate) writes: usize,
        pub(crate) reject: bool,
        pub(crate) drift: bool,
    }

    impl FakeStartup {
        pub(crate) fn absent() -> Self {
            Self::default()
        }

        pub(crate) fn owned() -> Self {
            Self {
                entry: Some(OWNED_COMMAND),
                ..Self::default()
            }
        }

        pub(crate) fn conflicted() -> Self {
            Self {
                entry: Some(DRIFTED_COMMAND),
                ..Self::default()
            }
        }

        pub(crate) fn legacy() -> Self {
            Self {
                entry: Some(LEGACY_COMMAND),
                ..Self::default()
            }
        }
    }

    impl LaunchRegistration for FakeStartup {
        fn inspect(&self) -> Result<Registration, &'static str> {
            Ok(Registration::classify(Some(InspectedEntry {
                expected_command: OWNED_COMMAND,
                actual_command: self.entry,
                legacy_owned: self.entry == Some(LEGACY_COMMAND),
            })))
        }

        fn apply(&mut self, change: StartupChange) -> Result<(), &'static str> {
            if self.drift {
                self.entry = Some(DRIFTED_COMMAND);
            }
            self.writes += 1;
            if self.reject {
                return Err("fixture write failure");
            }
            self.entry = match (change, self.inspect()?) {
                (StartupChange::EnableIfAbsent, Registration::Absent)
                | (StartupChange::EnableIfAbsent, Registration::Owned)
                | (StartupChange::EnableIfAbsent, Registration::OwnedLegacy) => Some(OWNED_COMMAND),
                (StartupChange::DisableIfOwned, Registration::Owned)
                | (StartupChange::DisableIfOwned, Registration::OwnedLegacy)
                | (StartupChange::DisableIfOwned, Registration::Absent) => None,
                _ => return Err("fixture ownership changed"),
            };
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{FakeStartup, DRIFTED_COMMAND, LEGACY_COMMAND, OWNED_COMMAND};
    use super::*;

    #[test]
    fn expected_command_quotes_paths_with_spaces_without_changing_identity() {
        assert_eq!(
            expected_command(Path::new(r"D:\SIGNAL Preview\signal-v21.exe"), "fixture"),
            OWNED_COMMAND
        );
        assert_eq!(
            expected_command(Path::new(r"D:\SIGNAL\signal-v21.exe"), "profile-1"),
            r#""D:\SIGNAL\signal-v21.exe" --profile profile-1"#
        );
        assert_eq!(
            expected_command(Path::new(r"D:\My Apps\SIGNAL V2.1\signal.exe"), "abe-01"),
            r#""D:\My Apps\SIGNAL V2.1\signal.exe" --profile abe-01"#
        );
        assert_eq!(
            legacy_command(Path::new(r"D:\SIGNAL\signal-v21.exe"), "daily"),
            r#""D:\SIGNAL\signal-v21.exe" --preview-profile daily"#
        );
        assert_ne!(RESERVED_VALUE_NAME, "SIGNAL");
    }

    #[test]
    fn legacy_daily_token_detection_respects_word_boundaries() {
        assert!(contains_legacy_daily(
            r#""D:\fixture\SIGNAL-V21\signal-v21.exe" --preview-profile daily"#
        ));
        assert!(contains_legacy_daily(
            r#""D:\Old\signal-v21.exe" --preview-profile daily --extra"#
        ));
        assert!(!contains_legacy_daily(
            r#""D:\Old\signal-v21.exe" --preview-profile daily2"#
        ));
        assert!(!contains_legacy_daily(
            r#""D:\Old\signal-v21.exe" --profile daily"#
        ));
    }

    #[test]
    fn legacy_owned_registration_upgrades_or_deletes_instead_of_conflicting() {
        let mut startup = FakeStartup::legacy();
        assert_eq!(startup.inspect(), Ok(Registration::OwnedLegacy));
        assert!(startup.inspect().unwrap().is_owned());
        assert_eq!(reconcile(&mut startup, true), Ok(Registration::Owned));
        assert_eq!(startup.entry, Some(OWNED_COMMAND));
        assert_eq!(startup.writes, 1);

        let mut startup = FakeStartup::legacy();
        assert_eq!(reconcile(&mut startup, false), Ok(Registration::Absent));
        assert_eq!(startup.entry, None);
        assert_eq!(startup.writes, 1);
        assert_eq!(
            LEGACY_COMMAND,
            r#""D:\SIGNAL Preview\signal-v21.exe" --preview-profile fixture"#
        );
    }

    #[test]
    fn missing_capability_and_external_drift_never_grant_registration() {
        assert_eq!(
            reconcile(&mut PreviewStartup, true),
            Ok(Registration::Unavailable)
        );
        assert_eq!(
            reconcile(&mut PreviewStartup, false),
            Ok(Registration::Unavailable)
        );
        let mut startup = FakeStartup::conflicted();
        assert!(reconcile(&mut startup, true).is_err());
        assert!(reconcile(&mut startup, false).is_err());
        assert_eq!(startup.writes, 0);
        assert_eq!(startup.entry, Some(DRIFTED_COMMAND));
    }

    #[test]
    fn owned_startup_requests_are_idempotent_and_failed_changes_keep_observed_state() {
        let mut startup = FakeStartup::absent();
        assert_eq!(reconcile(&mut startup, false), Ok(Registration::Absent));
        assert_eq!(startup.writes, 0);
        startup.reject = true;
        assert!(reconcile(&mut startup, true).is_err());
        assert_eq!(startup.inspect(), Ok(Registration::Absent));
        startup.reject = false;
        assert_eq!(reconcile(&mut startup, true), Ok(Registration::Owned));
        assert_eq!(startup.writes, 2);
        assert_eq!(reconcile(&mut startup, true), Ok(Registration::Owned));
        assert_eq!(startup.writes, 2);
        assert_eq!(startup.entry, Some(OWNED_COMMAND));
        startup.reject = true;
        assert!(reconcile(&mut startup, false).is_err());
        assert_eq!(startup.inspect(), Ok(Registration::Owned));
        startup.reject = false;
        assert_eq!(reconcile(&mut startup, false), Ok(Registration::Absent));
        assert_eq!(reconcile(&mut startup, false), Ok(Registration::Absent));
        assert_eq!(startup.writes, 4);
    }

    #[test]
    fn drift_during_mutation_stops_and_never_overwrites_a_conflict() {
        let mut startup = FakeStartup::owned();
        startup.drift = true;
        assert!(reconcile(&mut startup, false).is_err());
        assert_eq!(startup.entry, Some(DRIFTED_COMMAND));
        assert_eq!(startup.writes, 1);
        assert!(reconcile(&mut startup, true).is_err());
        assert_eq!(startup.entry, Some(DRIFTED_COMMAND));
        assert_eq!(startup.writes, 1);
    }

    #[test]
    fn windows_startup_inspect_is_strictly_read_only() {
        let _handle = crate::platform::windows::NATIVE_TEST_HANDLE_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let adapter = WindowsStartup {
            expected_command: expected_command(
                Path::new(r"D:\SIGNAL Preview\signal-v21.exe"),
                "smoke-test",
            ),
            legacy_command: legacy_command(
                Path::new(r"D:\SIGNAL Preview\signal-v21.exe"),
                "smoke-test",
            ),
            profile_id: "smoke-test".to_owned(),
        };
        assert!(matches!(
            adapter.inspect(),
            Ok(Registration::Absent
                | Registration::Owned
                | Registration::OwnedLegacy
                | Registration::Conflict)
        ));
    }
}
