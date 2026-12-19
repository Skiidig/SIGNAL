#![allow(clippy::chunks_exact_to_as_chunks)]
//! Best-effort installed application catalog.
//!
//! Sources are bounded and read-only: Start Menu shortcuts are resolved with
//! `IShellLink` (never executed), and per-user/machine uninstall registrations
//! supply a display name and icon path. No drive crawling, no shell execution,
//! no package-content inspection.
//!
//! Results are local. Only the display name, executable name and canonical key
//! cross the dashboard boundary; the target path stays in the native process.

use std::collections::{BTreeSet, HashMap};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use signal_core::identity::{canonical_key, clean_display_name, package_family_from_path};
use signal_core::universal::{CatalogEntry, CatalogSource};
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::Registry::HKEY;
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD, REG_VALUE_TYPE,
};
use windows::Win32::UI::Shell::{FOLDERID_CommonPrograms, FOLDERID_Programs, KF_FLAG_DEFAULT};
use windows::Win32::UI::Shell::{IShellLinkW, SHGetKnownFolderPath, ShellLink};

use crate::platform::windows::process::read_version_meta;

const MAX_SHORTCUTS: usize = 700;
const MAX_REGISTRY_KEYS: usize = 900;
const MAX_DEPTH: usize = 5;
const MAX_NAME: usize = 128;
const SCAN_BUDGET: Duration = Duration::from_millis(4_000);

struct ComGuard(bool);

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Appends one source's entries without exceeding the shared total `limit`.
/// Returns `true` when entries were dropped or the combined list was already
/// over budget, so the caller marks the scan partial.
fn merge_bounded(
    entries: &mut Vec<CatalogEntry>,
    source: &mut Vec<CatalogEntry>,
    limit: usize,
) -> bool {
    let remaining = limit.saturating_sub(entries.len());
    let truncated = entries.len() > limit || source.len() > remaining;
    source.truncate(remaining);
    entries.append(source);
    truncated
}

pub struct CatalogScan {
    pub entries: Vec<CatalogEntry>,
    pub partial: bool,
    pub skipped: u32,
    pub errors: u32,
}

/// Scan both sources within one shared deadline and one shared entry budget.
/// The caller runs this on a blocking worker; it never touches the UI thread.
pub fn scan(limit: usize) -> CatalogScan {
    // Serialize with icon extraction: both use shell COM/image-list state.
    let _shell = crate::platform::windows::SHELL_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let deadline = Instant::now() + SCAN_BUDGET;
    let mut entries = Vec::new();
    let mut skipped = 0u32;
    let mut errors = 0u32;
    let mut partial = false;
    let mut meta_cache: HashMap<String, (String, String)> = HashMap::new();

    let (mut shortcut_entries, shortcut_partial, shortcut_skipped, shortcut_errors) =
        scan_start_menu(deadline, limit, &mut meta_cache);
    partial |= merge_bounded(&mut entries, &mut shortcut_entries, limit);
    skipped = skipped.saturating_add(shortcut_skipped);
    errors = errors.saturating_add(shortcut_errors);
    partial |= shortcut_partial;

    let remaining = limit.saturating_sub(entries.len());
    if remaining == 0 {
        // The entry budget is exhausted (or zero), so the Registry source was
        // intentionally skipped.
        partial = true;
    } else if Instant::now() < deadline {
        let (mut registry_entries, registry_partial, registry_skipped, registry_errors) =
            scan_registry(deadline, remaining, &mut meta_cache);
        partial |= merge_bounded(&mut entries, &mut registry_entries, limit);
        skipped = skipped.saturating_add(registry_skipped);
        errors = errors.saturating_add(registry_errors);
        partial |= registry_partial;
    } else {
        partial = true;
    }

    if entries.len() > limit {
        entries.truncate(limit);
        partial = true;
    }

    CatalogScan {
        entries,
        partial,
        skipped,
        errors,
    }
}

fn scan_start_menu(
    deadline: Instant,
    limit: usize,
    meta_cache: &mut HashMap<String, (String, String)>,
) -> (Vec<CatalogEntry>, bool, u32, u32) {
    let mut roots = Vec::new();
    for folder in [&FOLDERID_Programs, &FOLDERID_CommonPrograms] {
        if let Some(path) = known_folder(folder) {
            roots.push(path);
        }
    }
    if roots.is_empty() {
        return (Vec::new(), true, 0, 1);
    }

    // COM is initialized on this worker thread only. Every successful
    // CoInitializeEx is balanced by the guard, including S_FALSE (already
    // initialized). A different existing apartment model is not fatal.
    let _com = unsafe {
        let result = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        ComGuard(result.is_ok())
    };

    let mut files = Vec::new();
    let mut skipped = 0u32;
    let mut errors = 0u32;
    let mut truncated = false;
    for root in &roots {
        collect_shortcuts(
            root,
            0,
            deadline,
            &mut files,
            &mut skipped,
            &mut errors,
            &mut truncated,
        );
        if files.len() >= MAX_SHORTCUTS || Instant::now() >= deadline {
            truncated = true;
            break;
        }
    }

    let mut entries = Vec::new();
    let mut seen = BTreeSet::new();
    for file in files {
        if Instant::now() >= deadline || entries.len() >= limit {
            truncated = true;
            break;
        }
        let Some(target) = resolve_shortcut(&file) else {
            skipped = skipped.saturating_add(1);
            continue;
        };
        if !is_plausible_target(&target) {
            skipped = skipped.saturating_add(1);
            continue;
        }
        let Some(entry) = catalog_entry(
            &target,
            CatalogSource::StartMenu,
            file.file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or(""),
            meta_cache,
        ) else {
            skipped = skipped.saturating_add(1);
            continue;
        };
        if seen.insert(entry.key.clone()) {
            entries.push(entry);
        }
    }
    (entries, truncated, skipped, errors)
}

fn collect_shortcuts(
    directory: &Path,
    depth: usize,
    deadline: Instant,
    out: &mut Vec<PathBuf>,
    skipped: &mut u32,
    errors: &mut u32,
    truncated: &mut bool,
) {
    if depth > MAX_DEPTH || out.len() >= MAX_SHORTCUTS {
        *truncated = true;
        return;
    }
    if Instant::now() >= deadline {
        *truncated = true;
        return;
    }
    let reader = match std::fs::read_dir(directory) {
        Ok(reader) => reader,
        Err(_) => {
            *skipped = skipped.saturating_add(1);
            return;
        }
    };
    for item in reader {
        if Instant::now() >= deadline || out.len() >= MAX_SHORTCUTS {
            *truncated = true;
            return;
        }
        let Ok(item) = item else {
            *errors = errors.saturating_add(1);
            continue;
        };
        let Ok(metadata) = std::fs::symlink_metadata(item.path()) else {
            *errors = errors.saturating_add(1);
            continue;
        };
        if is_reparse_point(&metadata) {
            *skipped = skipped.saturating_add(1);
            continue;
        }
        let file_type = metadata.file_type();
        if file_type.is_dir() {
            collect_shortcuts(
                &item.path(),
                depth + 1,
                deadline,
                out,
                skipped,
                errors,
                truncated,
            );
        } else if file_type.is_file()
            && item
                .path()
                .extension()
                .and_then(|extension| extension.to_str())
                .map(|extension| extension.eq_ignore_ascii_case("lnk"))
                .unwrap_or(false)
        {
            out.push(item.path());
        }
    }
}

#[cfg(windows)]
fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_metadata: &std::fs::Metadata) -> bool {
    false
}

fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let raw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let text = raw.to_string();
        windows::Win32::System::Com::CoTaskMemFree(Some(raw.0 as *const core::ffi::c_void));
        let text = text.ok()?;
        let path = PathBuf::from(text);
        path.is_dir().then_some(path)
    }
}

fn resolve_shortcut(path: &Path) -> Option<String> {
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;
        let mut buffer = [0u16; 1024];
        let mut find = windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW::default();
        // Flags 0 returns the resolved target; the shortcut is never executed.
        link.GetPath(&mut buffer, &mut find, 0).ok()?;
        let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
        if end == 0 {
            return None;
        }
        let value = String::from_utf16_lossy(&buffer[..end]);
        Some(value)
    }
}

fn is_plausible_target(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    let path = Path::new(target);
    if !path.is_absolute() || !lower.ends_with(".exe") {
        return false;
    }
    let exe = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if exe.is_empty() {
        return false;
    }
    if exe.starts_with("unins")
        || exe.starts_with("setup")
        || exe.starts_with("install")
        || exe.starts_with("update")
        || exe.contains("uninstall")
        || exe.contains("elevation")
    {
        return false;
    }
    !lower.contains("\\windows\\system32\\")
        && !lower.contains("\\windows\\syswow64\\")
        && !lower.contains("\\$recycle.bin\\")
        && !lower.contains("\\temp\\")
}

fn scan_registry(
    deadline: Instant,
    limit: usize,
    meta_cache: &mut HashMap<String, (String, String)>,
) -> (Vec<CatalogEntry>, bool, u32, u32) {
    let roots: &[(HKEY, &str)] = &[
        (
            HKEY_CURRENT_USER,
            "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            "Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
    ];
    let mut entries = Vec::new();
    let mut seen = BTreeSet::new();
    let mut skipped = 0u32;
    let mut errors = 0u32;
    let mut truncated = false;

    for (root, subkey) in roots {
        if Instant::now() >= deadline || entries.len() >= limit {
            truncated = true;
            break;
        }
        let wide: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
        let mut key = HKEY::default();
        let opened =
            unsafe { RegOpenKeyExW(*root, PCWSTR(wide.as_ptr()), Some(0), KEY_READ, &mut key) };
        if opened != ERROR_SUCCESS {
            errors = errors.saturating_add(1);
            continue;
        }
        let mut index = 0u32;
        loop {
            if index as usize >= MAX_REGISTRY_KEYS
                || entries.len() >= limit
                || Instant::now() >= deadline
            {
                truncated = true;
                break;
            }
            let mut name = [0u16; 256];
            let mut length = name.len() as u32;
            let result = unsafe {
                RegEnumKeyExW(
                    key,
                    index,
                    Some(windows::core::PWSTR(name.as_mut_ptr())),
                    &mut length,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if result != ERROR_SUCCESS {
                break;
            }
            index = index.saturating_add(1);
            let sub = String::from_utf16_lossy(&name[..length as usize]);
            let sub_wide: Vec<u16> = sub.encode_utf16().chain(std::iter::once(0)).collect();
            let mut app_key = HKEY::default();
            if unsafe {
                RegOpenKeyExW(
                    key,
                    PCWSTR(sub_wide.as_ptr()),
                    Some(0),
                    KEY_READ,
                    &mut app_key,
                )
            } != ERROR_SUCCESS
            {
                continue;
            }
            let system = query_dword(app_key, w!("SystemComponent")).unwrap_or(0) == 1;
            let display = query_string(app_key, w!("DisplayName"));
            let icon = query_string(app_key, w!("DisplayIcon"));
            let _ = unsafe { RegCloseKey(app_key) };
            if system {
                skipped = skipped.saturating_add(1);
                continue;
            }
            let Some(display) = display else {
                skipped = skipped.saturating_add(1);
                continue;
            };
            if is_noise_display_name(&display) {
                skipped = skipped.saturating_add(1);
                continue;
            }
            let Some(icon) = icon else {
                skipped = skipped.saturating_add(1);
                continue;
            };
            let Some(target) = exe_from_display_icon(&icon) else {
                skipped = skipped.saturating_add(1);
                continue;
            };
            if !is_plausible_target(&target) {
                skipped = skipped.saturating_add(1);
                continue;
            }
            let Some(entry) = catalog_entry(&target, CatalogSource::Registry, &display, meta_cache)
            else {
                skipped = skipped.saturating_add(1);
                continue;
            };
            if seen.insert(entry.key.clone()) {
                entries.push(entry);
            }
        }
        let _ = unsafe { RegCloseKey(key) };
    }
    (entries, truncated, skipped, errors)
}

fn is_noise_display_name(display: &str) -> bool {
    let lower = display.trim().to_ascii_lowercase();
    lower.is_empty()
        || lower.starts_with("update for ")
        || lower.starts_with("security update for ")
        || lower.starts_with("hotfix for ")
        || lower.starts_with("kb")
        || lower.contains("redistributable")
        || lower.contains("runtime")
        || lower == "microsoft visual c++ 2015-2022 x64 minimum runtime"
}

fn exe_from_display_icon(value: &str) -> Option<String> {
    let trimmed = value.trim();
    let unquoted = if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        &rest[..end]
    } else {
        trimmed
    };
    let without_index = match unquoted.rfind(',') {
        Some(index) => {
            let suffix = unquoted[index + 1..].trim();
            let digits = suffix.strip_prefix('-').unwrap_or(suffix);
            if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
                &unquoted[..index]
            } else {
                unquoted
            }
        }
        None => unquoted,
    };
    let path = without_index.trim();
    if path.to_ascii_lowercase().ends_with(".exe") {
        Some(path.to_string())
    } else {
        None
    }
}

fn catalog_entry(
    target: &str,
    source: CatalogSource,
    preferred_name: &str,
    meta_cache: &mut HashMap<String, (String, String)>,
) -> Option<CatalogEntry> {
    let path = Path::new(target);
    let exe_name = path.file_name()?.to_str()?.to_string();
    if exe_name.len() > MAX_NAME {
        return None;
    }
    let key_path = target.to_ascii_lowercase();
    let meta = meta_cache
        .entry(key_path)
        .or_insert_with(|| {
            let meta = read_version_meta(target);
            (meta.company, meta.product)
        })
        .clone();
    let package_family = package_family_from_path(target);
    let key = canonical_key(&exe_name, &meta.0, package_family.as_deref());
    if key.is_empty() {
        return None;
    }
    let display_name = clean_display_name(preferred_name)
        .or_else(|| clean_display_name(&meta.1))
        .or_else(|| clean_display_name(&exe_name))
        .unwrap_or_else(|| "Unknown application".to_string());
    Some(CatalogEntry {
        key,
        display_name,
        exe_name,
        company: meta.0,
        product_name: meta.1,
        package_family,
        source,
        exe_path: target.to_string(),
    })
}

fn query_string(key: HKEY, name: PCWSTR) -> Option<String> {
    let mut kind = REG_VALUE_TYPE::default();
    let mut bytes = 0u32;
    let first =
        unsafe { RegQueryValueExW(key, name, None, Some(&mut kind), None, Some(&mut bytes)) };
    if first != ERROR_SUCCESS || bytes == 0 || bytes > 16 * 1024 {
        return None;
    }
    let mut buffer = vec![0u8; bytes as usize];
    let second = unsafe {
        RegQueryValueExW(
            key,
            name,
            None,
            Some(&mut kind),
            Some(buffer.as_mut_ptr()),
            Some(&mut bytes),
        )
    };
    if second != ERROR_SUCCESS {
        return None;
    }
    if kind == REG_DWORD && bytes >= 4 {
        return None;
    }
    let values: Vec<u16> = buffer[..bytes as usize]
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|value| *value != 0)
        .collect();
    let text = String::from_utf16_lossy(&values).trim().to_string();
    if text.is_empty() || text.len() > MAX_NAME * 4 {
        None
    } else {
        Some(text)
    }
}

fn query_dword(key: HKEY, name: PCWSTR) -> Option<u32> {
    let mut kind = REG_VALUE_TYPE::default();
    let mut bytes = 0u32;
    let first =
        unsafe { RegQueryValueExW(key, name, None, Some(&mut kind), None, Some(&mut bytes)) };
    if first != ERROR_SUCCESS || bytes != 4 {
        return None;
    }
    let mut value = 0u32;
    let second = unsafe {
        RegQueryValueExW(
            key,
            name,
            None,
            Some(&mut kind),
            Some(&mut value as *mut u32 as *mut u8),
            Some(&mut bytes),
        )
    };
    (second == ERROR_SUCCESS).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_icon_parsing_is_conservative() {
        assert_eq!(
            exe_from_display_icon(r#""C:\Program Files\App\app.exe",0"#).as_deref(),
            Some(r"C:\Program Files\App\app.exe")
        );
        assert_eq!(
            exe_from_display_icon(r"C:\App\app.exe,-12").as_deref(),
            Some(r"C:\App\app.exe")
        );
        assert!(exe_from_display_icon(r"C:\App\app.dll,0").is_none());
        assert!(exe_from_display_icon(r#"C:\App\app.exe,-abc"#).is_none());
        assert!(exe_from_display_icon("").is_none());
    }

    #[test]
    fn noise_and_installer_names_are_filtered() {
        assert!(is_noise_display_name("Security Update for Windows"));
        assert!(is_noise_display_name(
            "Microsoft Visual C++ 2015-2022 Redistributable"
        ));
        assert!(!is_noise_display_name("Visual Studio Code"));
        assert!(!is_plausible_target(r"C:\Windows\System32\notepad.exe"));
        assert!(!is_plausible_target(r"C:\App\unins000.exe"));
        assert!(is_plausible_target(r"C:\Program Files\App\App.exe"));
    }

    fn test_entry(key: &str) -> CatalogEntry {
        CatalogEntry {
            key: key.to_string(),
            display_name: key.to_string(),
            exe_name: format!("{key}.exe"),
            company: String::new(),
            product_name: String::new(),
            package_family: None,
            source: CatalogSource::StartMenu,
            exe_path: format!(r"C:\Apps\{key}.exe"),
        }
    }

    #[test]
    fn merge_bounded_never_exceeds_shared_limit() {
        let mut combined = Vec::new();
        let mut start_menu = vec![test_entry("a"), test_entry("b")];
        assert!(!merge_bounded(&mut combined, &mut start_menu, 3));
        assert_eq!(combined.len(), 2);

        let mut registry = vec![test_entry("c"), test_entry("d")];
        assert!(merge_bounded(&mut combined, &mut registry, 3));
        assert_eq!(combined.len(), 3);
        assert_eq!(
            combined
                .iter()
                .map(|entry| entry.key.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b", "c"]
        );

        let mut exact = Vec::new();
        let mut fits = vec![test_entry("e")];
        assert!(!merge_bounded(&mut exact, &mut fits, 1));
        assert_eq!(exact.len(), 1);

        let mut empty = Vec::new();
        let mut dropped = vec![test_entry("f")];
        assert!(merge_bounded(&mut empty, &mut dropped, 0));
        assert!(empty.is_empty());

        // An already over-budget list stays reported as truncated, and the
        // caller's defensive cap still trims it to the shared limit.
        let mut over = vec![test_entry("g"), test_entry("h")];
        let mut none = Vec::new();
        assert!(merge_bounded(&mut over, &mut none, 1));
        over.truncate(1);
        assert_eq!(over.len(), 1);
    }

    #[test]
    fn scan_is_bounded_and_does_not_require_com() {
        let _handle = crate::platform::windows::NATIVE_TEST_HANDLE_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let started = Instant::now();
        let scan = scan(120);
        assert!(scan.entries.len() <= 120);
        assert!(started.elapsed() < Duration::from_secs(10));
        for entry in &scan.entries {
            assert!(!entry.key.is_empty());
            assert!(!entry.display_name.is_empty());
            assert!(!entry.exe_path.is_empty());
        }
    }
}
