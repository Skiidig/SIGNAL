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

    let by_pid: HashMap<u32, &RawProcess> =
        raw.iter().map(|process| (process.pid, process)).collect();
    let owners: BTreeSet<u32> = window_sample
        .owner_pids
        .iter()
        .copied()
        .filter(|pid| *pid > 4)
        .collect();

    // Candidate set: window owners, watched executables, the current foreground
    // process, and a short ancestor chain so an Electron renderer can fold into
    // its root application. This is bounded and never a full-path scan.
    let mut candidates: BTreeSet<u32> = owners.clone();
    for process in &raw {
        if watched.contains(&process.exe_name.to_ascii_lowercase()) {
            candidates.insert(process.pid);
        }
    }
    if let Some(foreground) = crate::platform::foreground::current_pid() {
        if foreground > 4 {
            candidates.insert(foreground);
            add_ancestors(foreground, &by_pid, &mut candidates);
        }
    }
    for owner in &owners {
        add_ancestors(*owner, &by_pid, &mut candidates);
    }
    let mut candidate_list: Vec<u32> = candidates.into_iter().collect();
    candidate_list.sort_unstable();
    candidate_list.truncate(MAX_CANDIDATE_OPENS);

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
        seen.insert((process.pid, process.exe_name.to_ascii_lowercase()));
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
            && (!exe_path.is_empty() || watched.contains(&process.exe_name.to_ascii_lowercase()))
        {
            start_ms = cache
                .starts
                .get(&(process.pid, process.exe_name.to_ascii_lowercase()))
                .copied()
                .unwrap_or(now);
        }
        if start_ms > 0 {
            cache.starts.insert(
                (process.pid, process.exe_name.to_ascii_lowercase()),
                start_ms,
            );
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

fn add_ancestors(pid: u32, by_pid: &HashMap<u32, &RawProcess>, out: &mut BTreeSet<u32>) {
    let mut current = pid;
    for _ in 0..MAX_PARENT_WALK {
        let Some(process) = by_pid.get(&current) else {
            break;
        };
        if process.parent_pid == 0 || process.parent_pid == process.pid {
            break;
        }
        if !out.insert(process.parent_pid) {
            break;
        }
        current = process.parent_pid;
    }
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
}
