//! Read-only process discovery via Toolhelp32. No command lines, window titles,
//! tokens, or process memory are read.

use std::collections::{BTreeSet, HashMap};
use std::time::Instant;

use signal_core::discovery::ProcessEntry;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::logging::now_ms;

#[derive(Default)]
pub struct ScanCache {
    starts: HashMap<(u32, String), i64>,
}

#[derive(Clone, Debug)]
struct RawProcess {
    pid: u32,
    parent_pid: u32,
    exe_name: String,
}

pub fn scan(watched: &BTreeSet<String>, cache: &mut ScanCache) -> (Vec<ProcessEntry>, u64) {
    let started = Instant::now();
    let mut entries = Vec::new();
    let mut seen = BTreeSet::new();

    unsafe {
        let snapshot = match CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            Ok(handle) => handle,
            Err(_) => return (entries, started.elapsed().as_millis() as u64),
        };

        let mut raw = Vec::new();
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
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

        let now = now_ms();
        for process in raw {
            seen.insert((process.pid, process.exe_name.to_ascii_lowercase()));
            let watched_name = watched.contains(&process.exe_name.to_ascii_lowercase());
            let mut exe_path = String::new();
            let mut start_ms = 0i64;

            if watched_name && process.pid > 4 {
                if let Ok(handle) =
                    OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process.pid)
                {
                    exe_path = image_path(handle);
                    start_ms = process_start_ms(handle).unwrap_or(0);
                    let _ = CloseHandle(handle);
                }
            }

            if watched_name {
                if start_ms <= 0 {
                    start_ms = cache
                        .starts
                        .get(&(process.pid, process.exe_name.to_ascii_lowercase()))
                        .copied()
                        .unwrap_or(now);
                }
                cache.starts.insert(
                    (process.pid, process.exe_name.to_ascii_lowercase()),
                    start_ms,
                );
            }

            entries.push(ProcessEntry {
                pid: process.pid,
                parent_pid: process.parent_pid,
                exe_name: process.exe_name,
                exe_path,
                start_ms,
            });
        }
    }

    cache.starts.retain(|key, _| seen.contains(key));
    entries.sort_by_key(|entry| entry.pid);
    (entries, started.elapsed().as_millis() as u64)
}

unsafe fn image_path(handle: HANDLE) -> String {
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    if QueryFullProcessImageNameW(
        handle,
        PROCESS_NAME_WIN32,
        PWSTR(buffer.as_mut_ptr()),
        &mut length,
    )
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
    if GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).is_err() {
        return None;
    }
    let ticks = ((creation.dwHighDateTime as u64) << 32) | creation.dwLowDateTime as u64;
    if ticks == 0 {
        return None;
    }
    // FILETIME is 100ns ticks since 1601-01-01.
    Some((ticks / 10_000) as i64 - 11_644_473_600_000)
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
    fn image_path_lookup_is_read_only_and_safe() {
        let own = image_path_for_pid(std::process::id());
        assert!(own.is_some());
        assert!(image_path_for_pid(u32::MAX).is_none());
    }

    #[test]
    fn foreground_and_idle_queries_are_safe() {
        let _ = super::super::foreground::current_pid();
        let idle = super::super::foreground::idle_ms();
        assert!(idle < 1000 * 60 * 60 * 24 * 30);
    }

    #[test]
    fn startup_status_is_read_only() {
        let _ = super::super::startup::is_registered();
    }
}
