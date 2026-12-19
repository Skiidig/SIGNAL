#![allow(clippy::chunks_exact_to_as_chunks)]
//! Read-only process discovery via Toolhelp32. No command lines, window titles,
//! tokens or process memory are read.
//!
//! Two modes share one snapshot:
//! - `scan` queries image metadata only for executable names the registry watches
//!   (the v1 behavior, used by focused tests).
//! - `scan_universal` additionally resolves visible window owners and their short
//!   ancestor chain so unapproved applications can be offered locally.
//!
//! Version metadata is cached by image path, so a steady desktop does not reopen
//! every executable on every tick.

use std::collections::{BTreeSet, HashMap};
use std::time::Instant;

use signal_core::discovery::ProcessEntry;
use signal_core::identity::package_family_from_path;
use signal_core::registry::{normalized_fallback_key, stem_key, BUILTIN_PROFILES};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, WIN32_ERROR};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::Storage::Packaging::Appx::GetPackageFamilyName;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::logging::now_ms;
use crate::platform::windows::window_enum;

const MAX_PROCESSES: usize = 4096;
const MAX_CANDIDATE_OPENS: usize = 192;
const MAX_PARENT_WALK: usize = 8;
const MAX_METADATA_CACHE: usize = 512;

/// Watched-set encoding shared with the engine (`watched_names`): the scan
/// receives one opaque name set, so priority hints ride along as prefixes a
/// real exe name can never carry (`*` and `:` are illegal in Windows file
/// names). `*tool.exe` marks a path-constrained exact name; `stem:t3-code`
/// marks a Stage-2 normalized stem.
pub const WATCHED_CONSTRAINED_PREFIX: &str = "*";
pub const WATCHED_STEM_PREFIX: &str = "stem:";

/// Parsed watched set: exact names, the path-constrained subset, and the
/// Stage-2 normalized stems that also count as watched.
#[derive(Debug, Default)]
struct WatchedSelection {
    exact: BTreeSet<String>,
    constrained: BTreeSet<String>,
    stems: BTreeSet<String>,
}

impl WatchedSelection {
    fn parse(watched: &BTreeSet<String>) -> Self {
        let mut selection = Self::default();
        for entry in watched {
            let lower = entry.trim().to_ascii_lowercase();
            if let Some(stem) = lower.strip_prefix(WATCHED_STEM_PREFIX) {
                if !stem.is_empty() {
                    selection.stems.insert(stem.to_string());
                }
            } else if let Some(name) = lower.strip_prefix(WATCHED_CONSTRAINED_PREFIX) {
                if !name.is_empty() {
                    selection.exact.insert(name.to_string());
                    selection.constrained.insert(name.to_string());
                }
            } else if !lower.is_empty() {
                selection.exact.insert(lower);
            }
        }
        // Built-in derivation: a plain watched name belonging to a
        // path-constrained built-in is constrained, and every watched
        // built-in contributes its Stage-2 stems. This keeps plain name
        // sets (benchmarks, focused tests) Stage-2 aware without encoding.
        for def in BUILTIN_PROFILES {
            let watched_names: Vec<String> = def
                .process_names
                .iter()
                .map(|name| name.to_ascii_lowercase())
                .filter(|name| selection.exact.contains(name))
                .collect();
            if watched_names.is_empty() {
                continue;
            }
            if !def.path_contains.is_empty() || !def.exclude_path_contains.is_empty() {
                selection.constrained.extend(watched_names);
            }
            for name in def.process_names {
                selection.stems.insert(stem_key(name));
                if let Some(key) = normalized_fallback_key(name) {
                    selection.stems.insert(key);
                }
            }
        }
        selection
    }

    fn is_stage2_match(&self, lower_exe_name: &str) -> bool {
        normalized_fallback_key(lower_exe_name)
            .is_some_and(|key| self.stems.contains(&key))
    }

    fn is_watched(&self, lower_exe_name: &str) -> bool {
        self.exact.contains(lower_exe_name) || self.is_stage2_match(lower_exe_name)
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct VersionMeta {
    pub(crate) company: String,
    pub(crate) product: String,
}

#[derive(Default)]
pub struct ScanCache {
    starts: HashMap<(u32, String), i64>,
    metadata: HashMap<String, VersionMeta>,
    /// Number of cached metadata entries dropped because the bound was reached.
    pub metadata_evictions: u64,
}

#[derive(Clone, Debug)]
struct RawProcess {
    pid: u32,
    parent_pid: u32,
    exe_name: String,
}

#[cfg(test)]
pub fn scan(watched: &BTreeSet<String>, cache: &mut ScanCache) -> (Vec<ProcessEntry>, u64) {
    scan_internal(watched, cache, false)
}

/// Universal scan. Enumerates visible window owners, then reads image metadata
/// only for those owners, their bounded ancestor chain and watched executables.
pub fn scan_universal(
    watched: &BTreeSet<String>,
    cache: &mut ScanCache,
) -> (Vec<ProcessEntry>, u64) {
    scan_internal(watched, cache, true)
}

fn scan_internal(
    watched: &BTreeSet<String>,
    cache: &mut ScanCache,
    universal: bool,
) -> (Vec<ProcessEntry>, u64) {
    let started = Instant::now();
    let mut entries = Vec::new();
    let mut seen = BTreeSet::new();

    let (raw, window_sample) = unsafe { snapshot_processes() };
    if raw.is_empty() {
        return (entries, started.elapsed().as_millis() as u64);
    }

    let owners: BTreeSet<u32> = window_sample
        .owner_pids
        .iter()
        .copied()
        .filter(|pid| *pid > 4)
        .collect();

    // Candidate opens in strict priority tiers (see `tiered_candidate_list`):
    // foreground + ancestors, then visible window owners + ancestors, then
    // remaining watched processes. Filling tier-by-tier before truncating
    // means a long-lived low-PID process can never evict the foreground app
    // or a newly launched (high-PID) watched app.
    let watched_selection = WatchedSelection::parse(watched);
    let foreground_pid = crate::platform::foreground::current_pid().filter(|pid| *pid > 4);
    let candidate_list = tiered_candidate_list(
        &raw,
        &owners,
        foreground_pid,
        &watched_selection,
        MAX_CANDIDATE_OPENS,
    );

    let mut handles: HashMap<u32, (String, i64, Option<String>)> = HashMap::new();
    for pid in &candidate_list {
        if let Ok(handle) = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, *pid) } {
            let path = unsafe { image_path(handle) };
            let start = unsafe { process_start_ms(handle) }.unwrap_or(0);
            let family = unsafe { queried_package_family(handle) };
            let _ = unsafe { CloseHandle(handle) };
            handles.insert(*pid, (path, start, family));
        }
    }

    let now = now_ms();
    for process in raw {
        let lower_name = process.exe_name.to_ascii_lowercase();
        seen.insert((process.pid, lower_name.clone()));
        let resolved = handles.get(&process.pid);
        let exe_path = resolved
            .map(|(path, _, _)| path.clone())
            .unwrap_or_default();
        let mut start_ms = resolved.map(|(_, start, _)| *start).unwrap_or(0);
        let queried_family = resolved.and_then(|(_, _, family)| family.clone());
        let verified_package_process = start_ms > 0
            && queried_family.is_some()
            && image_matches_observed_executable(&exe_path, &process.exe_name);
        let package_family = queried_family.or_else(|| package_family_from_path(&exe_path));

        if start_ms <= 0
            && (!exe_path.is_empty() || watched_selection.is_watched(&lower_name))
        {
            start_ms = cache
                .starts
                .get(&(process.pid, lower_name.clone()))
                .copied()
                .unwrap_or(now);
        }
        if start_ms > 0 {
            cache.starts.insert((process.pid, lower_name), start_ms);
        }

        let metadata = if exe_path.is_empty() {
            VersionMeta::default()
        } else {
            metadata_for(&exe_path, cache)
        };

        entries.push(ProcessEntry {
            pid: process.pid,
            parent_pid: process.parent_pid,
            exe_name: process.exe_name,
            exe_path,
            start_ms,
            company: metadata.company,
            product_name: metadata.product,
            has_window: universal && owners.contains(&process.pid),
            package_family,
            verified_package_process,
        });
    }

    cache.starts.retain(|key, _| seen.contains(key));
    entries.sort_by_key(|entry| entry.pid);
    (entries, started.elapsed().as_millis() as u64)
}

/// `[pid, parent, grandparent, …]` bounded by `MAX_PARENT_WALK`, stopping at
/// a missing process, pid 0, a self-parent, or a cycle.
fn ancestor_chain(pid: u32, by_pid: &HashMap<u32, &RawProcess>) -> Vec<u32> {
    let mut chain = vec![pid];
    let mut seen = BTreeSet::from([pid]);
    let mut current = pid;
    for _ in 0..MAX_PARENT_WALK {
        let Some(process) = by_pid.get(&current) else {
            break;
        };
        let parent = process.parent_pid;
        if parent == 0 || parent == current || !seen.insert(parent) {
            break;
        }
        chain.push(parent);
        current = parent;
    }
    chain
}

fn push_unique(out: &mut Vec<u32>, placed: &mut BTreeSet<u32>, pid: u32) {
    if placed.insert(pid) {
        out.push(pid);
    }
}

/// Fills the candidate-open list in strict priority tiers, then truncates:
///
/// 1. Foreground pid + ancestors (the app actually in focus).
/// 2. Visible window owners + ancestors (in owner order).
/// 3. Remaining watched processes — exact and Stage-2 stem matches —
///    path-constrained names first, then exact names, then newest
///    (highest pid) first, so truncation evicts stale low-pid processes
///    instead of a newly launched app.
fn tiered_candidate_list(
    raw: &[RawProcess],
    owners: &BTreeSet<u32>,
    foreground: Option<u32>,
    watched: &WatchedSelection,
    limit: usize,
) -> Vec<u32> {
    let by_pid: HashMap<u32, &RawProcess> =
        raw.iter().map(|process| (process.pid, process)).collect();
    let mut placed: BTreeSet<u32> = BTreeSet::new();
    let mut out: Vec<u32> = Vec::new();

    if let Some(foreground) = foreground.filter(|pid| *pid > 4) {
        for pid in ancestor_chain(foreground, &by_pid) {
            push_unique(&mut out, &mut placed, pid);
        }
    }
    for owner in owners {
        for pid in ancestor_chain(*owner, &by_pid) {
            push_unique(&mut out, &mut placed, pid);
        }
    }

    // (pid, path-constrained, exact-by-name)
    let mut watched_rest: Vec<(u32, bool, bool)> = raw
        .iter()
        .filter_map(|process| {
            if placed.contains(&process.pid) {
                return None;
            }
            let lower = process.exe_name.to_ascii_lowercase();
            if !watched.is_watched(&lower) {
                return None;
            }
            Some((
                process.pid,
                watched.constrained.contains(&lower),
                watched.exact.contains(&lower),
            ))
        })
        .collect();
    watched_rest.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| b.0.cmp(&a.0))
    });
    for (pid, _, _) in watched_rest {
        push_unique(&mut out, &mut placed, pid);
    }

    out.truncate(limit);
    out
}

unsafe fn snapshot_processes() -> (Vec<RawProcess>, window_enum::WindowSample) {
    let mut raw = Vec::new();
    // Enumeration is read-only and safe in an interactive or service session.
    // A session with no visible windows is a valid observation, not an error.
    let sample = window_enum::visible_window_owners();
    unsafe {
        let snapshot = match CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            Ok(handle) => handle,
            Err(_) => return (raw, sample),
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            while raw.len() < MAX_PROCESSES {
                let name = wide_to_string(&entry.szExeFile);
                if !name.is_empty() {
                    raw.push(RawProcess {
                        pid: entry.th32ProcessID,
                        parent_pid: entry.th32ParentProcessID,
                        exe_name: name,
                    });
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    (raw, sample)
}

unsafe fn image_path(handle: HANDLE) -> String {
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    if unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    }
    .is_ok()
    {
        String::from_utf16_lossy(&buffer[..length as usize])
    } else {
        String::new()
    }
}

unsafe fn process_start_ms(handle: HANDLE) -> Option<i64> {
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    if unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) }.is_err()
    {
        return None;
    }
    let ticks = ((creation.dwHighDateTime as u64) << 32) | creation.dwLowDateTime as u64;
    if ticks == 0 {
        return None;
    }
    // FILETIME is 100ns ticks since 1601-01-01.
    Some((ticks / 10_000) as i64 - 11_644_473_600_000)
}

unsafe fn queried_package_family(handle: HANDLE) -> Option<String> {
    // One bounded query per already-open handle, including packaged CLI
    // processes that lack an application user model ID.
    let mut buffer = [0u16; 129];
    let mut length = buffer.len() as u32;
    let status =
        unsafe { GetPackageFamilyName(handle, &mut length, Some(PWSTR(buffer.as_mut_ptr()))) };
    if status != WIN32_ERROR(0) || !(2..=buffer.len() as u32).contains(&length) {
        return None;
    }
    let end = buffer.iter().position(|unit| *unit == 0)?;
    String::from_utf16(&buffer[..end])
        .ok()
        .filter(|family| !family.is_empty())
        .map(|family| family.to_ascii_lowercase())
}

fn image_matches_observed_executable(image: &str, exe_name: &str) -> bool {
    // Toolhelp's PID may have been recycled before OpenProcess. Bind the
    // enumerated basename to the same handle that supplied family and start.
    let path = std::path::Path::new(image);
    path.is_absolute()
        && path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case(exe_name))
}

#[cfg(test)]
#[test]
fn verified_package_image_basename_must_match_the_enumerated_name() {
    assert!(image_matches_observed_executable(
        r"C:\Fixture\Editor.EXE",
        "editor.exe"
    ));
    assert!(!image_matches_observed_executable(
        r"C:\Fixture\Sibling.exe",
        "editor.exe"
    ));
    assert!(!image_matches_observed_executable(
        r"C:editor.exe",
        "editor.exe"
    ));
    assert!(!image_matches_observed_executable("", "editor.exe"));
}

fn metadata_for(path: &str, cache: &mut ScanCache) -> VersionMeta {
    let key = path.to_ascii_lowercase();
    if let Some(meta) = cache.metadata.get(&key) {
        return meta.clone();
    }
    let meta = read_version_meta(path);
    if cache.metadata.len() >= MAX_METADATA_CACHE {
        cache.metadata.clear();
        cache.metadata_evictions = cache.metadata_evictions.saturating_add(1);
    }
    cache.metadata.insert(key, meta.clone());
    meta
}

pub(crate) fn read_version_meta(path: &str) -> VersionMeta {
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(wide.as_ptr()), None) };
    if size == 0 || size > 4 * 1024 * 1024 {
        return VersionMeta::default();
    }
    let mut block = vec![0u8; size as usize];
    if unsafe {
        GetFileVersionInfoW(
            PCWSTR(wide.as_ptr()),
            Some(0),
            size,
            block.as_mut_ptr().cast(),
        )
    }
    .is_err()
    {
        return VersionMeta::default();
    }

    let translations = version_translations(&block);
    let mut company = String::new();
    let mut product = String::new();
    for (language, codepage) in translations {
        for (field, slot) in [("CompanyName", &mut company), ("ProductName", &mut product)] {
            if !slot.is_empty() {
                continue;
            }
            let sub = format!("\\StringFileInfo\\{language:04x}{codepage:04x}\\{field}");
            if let Some(value) = query_version_string(&block, &sub) {
                *slot = value;
            }
        }
        if !company.is_empty() && !product.is_empty() {
            break;
        }
    }
    VersionMeta { company, product }
}

fn version_translations(block: &[u8]) -> Vec<(u16, u16)> {
    let mut out = Vec::new();
    let mut pointer: *mut core::ffi::c_void = std::ptr::null_mut();
    let mut length = 0u32;
    let ok = unsafe {
        VerQueryValueW(
            block.as_ptr().cast(),
            w!("\\VarFileInfo\\Translation"),
            &mut pointer,
            &mut length,
        )
    };
    if ok.as_bool() && !pointer.is_null() && length >= 4 {
        let count = (length as usize / 4).min(8);
        let values = unsafe { std::slice::from_raw_parts(pointer as *const u16, count * 2) };
        for pair in values.chunks_exact(2) {
            out.push((pair[0], pair[1]));
        }
    }
    if out.is_empty() {
        out.push((0x0409, 0x04b0));
        out.push((0x0000, 0x04b0));
    }
    out
}

fn query_version_string(block: &[u8], sub: &str) -> Option<String> {
    let wide: Vec<u16> = sub.encode_utf16().chain(std::iter::once(0)).collect();
    let mut pointer: *mut core::ffi::c_void = std::ptr::null_mut();
    let mut length = 0u32;
    let ok = unsafe {
        VerQueryValueW(
            block.as_ptr().cast(),
            PCWSTR(wide.as_ptr()),
            &mut pointer,
            &mut length,
        )
    };
    if !ok.as_bool() || pointer.is_null() || length == 0 {
        return None;
    }
    let values = unsafe { std::slice::from_raw_parts(pointer as *const u16, length as usize) };
    let end = values.iter().position(|c| *c == 0).unwrap_or(values.len());
    let text = String::from_utf16_lossy(&values[..end]);
    let text = text.trim().to_string();
    if text.is_empty() || text.len() > 256 {
        None
    } else {
        Some(text)
    }
}

fn wide_to_string(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

pub fn image_path_for_pid(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let path = image_path(handle);
        let _ = CloseHandle(handle);
        if path.is_empty() {
            None
        } else {
            Some(path)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_finds_the_test_harness() {
        let _handle = crate::platform::windows::NATIVE_TEST_HANDLE_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let exe = std::env::current_exe().expect("test executable path");
        let name = exe
            .file_name()
            .and_then(|name| name.to_str())
            .expect("file name")
            .to_ascii_lowercase();
        let watched: BTreeSet<String> = std::iter::once(name.clone()).collect();
        let mut cache = ScanCache::default();
        let started = Instant::now();
        let (entries, _) = scan(&watched, &mut cache);
        assert!(entries.len() > 20, "expected a realistic process list");
        let current = entries
            .iter()
            .find(|entry| entry.pid == std::process::id())
            .expect("current test process should be listed");
        assert_eq!(current.exe_name.to_ascii_lowercase(), name);
        assert!(current.start_ms > 0, "creation time should be available");
        assert!(
            current.exe_path.to_ascii_lowercase().ends_with(&name),
            "image path should match the executable name"
        );
        assert!(started.elapsed().as_millis() < 2_000);
    }

    #[test]
    fn universal_scan_is_bounded_and_read_only() {
        let _handle = crate::platform::windows::NATIVE_TEST_HANDLE_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut cache = ScanCache::default();
        let started = Instant::now();
        let (entries, scan_ms) = scan_universal(&BTreeSet::new(), &mut cache);
        assert!(entries.len() > 20);
        assert!(scan_ms < 5_000, "scan took {scan_ms} ms");
        assert!(started.elapsed().as_millis() < 5_000);
        assert!(entries.len() <= MAX_PROCESSES);
        // Window ownership is an observation; at most one entry per PID.
        let mut pids = BTreeSet::new();
        for entry in &entries {
            assert!(pids.insert(entry.pid));
        }
    }

    #[test]
    fn image_path_lookup_is_read_only_and_safe() {
        let _handle = crate::platform::windows::NATIVE_TEST_HANDLE_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let own = image_path_for_pid(std::process::id());
        assert!(own.is_some());
        assert!(image_path_for_pid(u32::MAX).is_none());
    }

    #[test]
    fn version_metadata_reader_is_bounded() {
        let _handle = crate::platform::windows::NATIVE_TEST_HANDLE_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let meta = read_version_meta(r"C:\Windows\System32\notepad.exe");
        assert!(meta.company.len() < 256);
        assert!(meta.product.len() < 256);
        let missing = read_version_meta(r"C:\definitely\missing\app.exe");
        assert!(missing.company.is_empty());
    }

    #[test]
    fn foreground_and_idle_queries_are_safe() {
        let _ = crate::platform::foreground::current_pid();
        let idle = crate::platform::foreground::idle_ms();
        assert!(idle < 1000 * 60 * 60 * 24 * 30);
    }

    #[test]
    fn startup_status_is_read_only() {
        let _ = crate::platform::startup::is_registered(None);
    }

    fn raw(pid: u32, parent_pid: u32, exe_name: &str) -> RawProcess {
        RawProcess {
            pid,
            parent_pid,
            exe_name: exe_name.to_string(),
        }
    }

    #[test]
    fn parse_watched_decodes_prefixes_and_derives_builtin_hints() {
        let watched: BTreeSet<String> = [
            "*special.exe".to_string(),
            "stem:opencode".to_string(),
            "tool.exe".to_string(),
            "ChatGPT.exe".to_string(),
        ]
        .into_iter()
        .collect();
        let selection = WatchedSelection::parse(&watched);
        assert!(selection.exact.contains("special.exe"));
        assert!(selection.constrained.contains("special.exe"));
        assert!(selection.stems.contains("opencode"));
        assert!(selection.exact.contains("tool.exe"));
        assert!(!selection.constrained.contains("tool.exe"));
        // Plain built-in name: path-constrained by derivation (codex-desktop).
        assert!(selection.constrained.contains("chatgpt.exe"));
        // ...and its watched built-in contributes Stage-2 stems.
        assert!(selection.stems.contains("chatgpt"));
        assert!(selection.is_watched("opencode-nightly.exe"));
        assert!(!selection.is_watched("opera_gx.exe"));
    }

    #[test]
    fn tiered_list_fills_foreground_then_owners_then_watched() {
        let raw = vec![
            raw(9000, 8000, "fg.exe"),
            raw(8000, 7000, "fg-parent.exe"),
            raw(7000, 0, "shell.exe"),
            raw(100, 99, "owner-a.exe"),
            raw(99, 0, "owner-a-parent.exe"),
            raw(200, 199, "owner-b.exe"),
            raw(199, 0, "owner-b-parent.exe"),
            raw(500, 0, "special.exe"),
            raw(600, 0, "tool.exe"),
            raw(601, 0, "tool.exe"),
        ];
        let watched: BTreeSet<String> =
            ["tool.exe".to_string(), "*special.exe".to_string()].into_iter().collect();
        let selection = WatchedSelection::parse(&watched);
        let owners: BTreeSet<u32> = [100, 200].into_iter().collect();
        let full = tiered_candidate_list(&raw, &owners, Some(9000), &selection, 100);
        assert_eq!(
            full,
            vec![9000, 8000, 7000, 100, 99, 200, 199, 500, 601, 600],
            "foreground+ancestors, owners+ancestors, then constrained watched, \
             then unconstrained watched newest-first"
        );
        // Strict tiers: a tight limit keeps whole higher tiers, never a
        // high-pid watched process ahead of a tier-1/2 pid.
        let tight = tiered_candidate_list(&raw, &owners, Some(9000), &selection, 4);
        assert_eq!(tight, vec![9000, 8000, 7000, 100]);
        // One watched slot goes to the path-constrained exe, not the
        // higher-pid unconstrained one.
        let one_watched = tiered_candidate_list(&raw, &owners, Some(9000), &selection, 8);
        assert_eq!(one_watched.last(), Some(&500));
    }

    #[test]
    fn tiered_truncation_evicts_low_pids_not_newly_launched_watched() {
        let raw = vec![
            raw(10, 0, "tool.exe"),
            raw(20, 0, "tool.exe"),
            raw(30, 0, "tool.exe"),
            raw(9999, 0, "tool.exe"),
        ];
        let watched: BTreeSet<String> = ["tool.exe".to_string()].into_iter().collect();
        let selection = WatchedSelection::parse(&watched);
        let list = tiered_candidate_list(&raw, &BTreeSet::new(), None, &selection, 2);
        assert_eq!(list, vec![9999, 30]);
    }

    #[test]
    fn stage2_windowless_variants_are_watched_candidates() {
        let raw = vec![
            raw(5001, 1, "gimp-3.2.exe"),
            raw(5002, 1, "opencode-nightly.exe"),
            raw(5003, 1, "T3 Code Beta.exe"),
            raw(5004, 1, "opera_gx.exe"),
            raw(5005, 1, "hermes.exe"),
            raw(5006, 1, "notepad.exe"),
        ];
        // Plain built-in names: derivation supplies the Stage-2 stems.
        let watched: BTreeSet<String> = ["gimp.exe", "opencode.exe", "t3 code.exe"]
            .iter()
            .map(|name| name.to_string())
            .collect();
        let selection = WatchedSelection::parse(&watched);
        let list = tiered_candidate_list(&raw, &BTreeSet::new(), None, &selection, 100);
        assert_eq!(list, vec![5003, 5002, 5001]);
        assert!(selection.is_stage2_match("gimp-3.2.exe"));
        assert!(!selection.is_stage2_match("opera_gx.exe"));
        assert!(!selection.is_stage2_match("hermes.exe"));

        // Explicit engine-style stem entries work on their own too.
        let stem_only: BTreeSet<String> = ["stem:opencode".to_string()].into_iter().collect();
        let selection = WatchedSelection::parse(&stem_only);
        let list = tiered_candidate_list(&raw, &BTreeSet::new(), None, &selection, 100);
        assert_eq!(list, vec![5002]);
    }

    #[test]
    fn ancestor_chain_stops_on_cycles_and_missing_parents() {
        let raw = [raw(10, 11, "a.exe"), raw(11, 10, "b.exe"), raw(12, 999, "c.exe")];
        let by_pid: HashMap<u32, &RawProcess> =
            raw.iter().map(|process| (process.pid, process)).collect();
        assert_eq!(ancestor_chain(10, &by_pid), vec![10, 11]);
        assert_eq!(ancestor_chain(12, &by_pid), vec![12, 999]);
        assert_eq!(ancestor_chain(4242, &by_pid), vec![4242]);
    }
}
