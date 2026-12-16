//! Native, offline benchmark for the discovery hot path. It does not initialize
//! Tauri, the tray, monitoring threads, or any transport. It exists so the
//! overnight report can cite measured numbers instead of estimates.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use signal_core::config::Config;
use signal_core::registry::Registry;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessHandleCount, GetProcessTimes,
};

use crate::platform::process::{self, ScanCache};

#[derive(Default, Clone, Copy)]
struct CpuTimes {
    user_ms: f64,
    kernel_ms: f64,
}

fn cpu_times() -> CpuTimes {
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe {
        if GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
        .is_err()
        {
            return CpuTimes::default();
        }
    }
    let to_ms = |time: FILETIME| {
        (((time.dwHighDateTime as u64) << 32) | time.dwLowDateTime as u64) as f64 / 10_000.0
    };
    CpuTimes {
        user_ms: to_ms(user),
        kernel_ms: to_ms(kernel),
    }
}

fn working_set_mb() -> f64 {
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    unsafe {
        if GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
        .is_ok()
        {
            counters.WorkingSetSize as f64 / (1024.0 * 1024.0)
        } else {
            0.0
        }
    }
}

fn handle_count() -> u32 {
    let mut count = 0u32;
    unsafe {
        let _ = GetProcessHandleCount(GetCurrentProcess(), &mut count);
    }
    count
}

fn percentile(sorted: &[f64], fraction: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() - 1) as f64 * fraction).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

pub fn run(iterations: usize, interval_ms: u64) -> Result<(), String> {
    let iterations = iterations.clamp(1, 600);
    let interval = Duration::from_millis(interval_ms.clamp(0, 5_000));
    let config = Config::default();
    let registry = Registry::build(&config);
    let watched: BTreeSet<String> = registry
        .all()
        .iter()
        .flat_map(|profile| profile.process_names.iter().cloned())
        .collect();
    let mut cache = ScanCache::default();
    let mut samples = Vec::with_capacity(iterations);
    let mut processes = Vec::new();
    let mut apps = Vec::new();
    let mut scan_failures = 0u32;
    let cpu_start = cpu_times();
    let wall_start = Instant::now();
    let ws_start = working_set_mb();
    let handles_start = handle_count();

    for index in 0..iterations {
        let started = Instant::now();
        let (snapshot_processes, scan_ms) = process::scan_universal(&watched, &mut cache);
        let acquired = crate::logging::now_ms();
        let snapshot = signal_core::discovery::DiscoverySnapshot {
            taken_at_ms: acquired,
            processes_taken_at_ms: acquired,
            processes: snapshot_processes,
            foreground_pid: crate::platform::foreground::current_pid(),
            idle_ms: crate::platform::foreground::idle_ms(),
            resumed_from_sleep: false,
        };
        let observed = signal_core::universal::running_apps(
            &snapshot,
            &registry,
            std::process::id(),
            config.discovery.max_running_apps as usize,
        );
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        if scan_ms > 10_000 {
            scan_failures += 1;
        }
        samples.push(elapsed);
        processes.push(snapshot.processes.len() as u32);
        apps.push(observed.len() as u32);
        if index + 1 < iterations && !interval.is_zero() {
            std::thread::sleep(interval);
        }
    }

    let wall_ms = wall_start.elapsed().as_secs_f64() * 1000.0;
    let cpu_end = cpu_times();
    let cpu_ms = (cpu_end.user_ms + cpu_end.kernel_ms) - (cpu_start.user_ms + cpu_start.kernel_ms);
    let ws_end = working_set_mb();
    let handles_end = handle_count();
    let mut sorted = samples.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let avg_processes = processes.iter().map(|v| *v as f64).sum::<f64>() / processes.len() as f64;
    let avg_apps = apps.iter().map(|v| *v as f64).sum::<f64>() / apps.len() as f64;

    // One bounded catalog scan. Read-only; never launches a discovered binary.
    let catalog_start = Instant::now();
    let catalog = crate::platform::catalog::scan(config.discovery.max_catalog_entries as usize);
    let catalog_ms = catalog_start.elapsed().as_secs_f64() * 1000.0;

    let mut icon_samples = Vec::new();
    let mut icon_bytes = 0usize;
    let mut icon_failures = 0u32;
    let mut icons = crate::platform::icons::IconCache::default();
    for entry in catalog.entries.iter().take(8) {
        let started = Instant::now();
        match icons.icon_for(&entry.exe_path) {
            Ok(Some(icon)) => {
                icon_bytes = icon_bytes.saturating_add(icon.bytes.len());
                icon_samples.push(started.elapsed().as_secs_f64() * 1000.0);
            }
            _ => icon_failures += 1,
        }
    }

    let windows = crate::platform::window_enum::visible_window_owners();

    let report = serde_json::json!({
        "environment": {
            "platform": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "logical_cpus": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
            "processes_at_start": processes.first().copied().unwrap_or(0),
        },
        "discovery": {
            "iterations": iterations,
            "interval_ms": interval_ms,
            "scan_failures": scan_failures,
            "avg_process_count": avg_processes,
            "avg_visible_apps": avg_apps,
            "samples_ms": {
                "min": sorted.first().copied().unwrap_or(0.0),
                "p50": percentile(&sorted, 0.50),
                "p95": percentile(&sorted, 0.95),
                "max": sorted.last().copied().unwrap_or(0.0),
            },
            "cpu_ms": cpu_ms,
            "wall_ms": wall_ms,
            "cpu_percent_of_one_core": if wall_ms > 0.0 { cpu_ms / wall_ms * 100.0 } else { 0.0 },
            "working_set_mb_start": ws_start,
            "working_set_mb_end": ws_end,
            "handles_start": handles_start,
            "handles_end": handles_end,
        },
        "catalog": {
            "scan_ms": catalog_ms,
            "entries": catalog.entries.len(),
            "partial": catalog.partial,
            "skipped": catalog.skipped,
            "errors": catalog.errors,
        },
        "windows": {
            "visible_windows": windows.visible_windows,
            "owner_pids": windows.owner_pids.len(),
            "errors": windows.errors,
            "truncated": windows.truncated,
        },
        "icons": {
            "attempted": icon_samples.len() + icon_failures as usize,
            "extracted": icon_samples.len(),
            "failed": icon_failures,
            "total_png_bytes": icon_bytes,
            "cache_entries": icons.len(),
            "cache_bytes": icons.cached_bytes(),
            "cold_ms_max": icon_samples.iter().copied().fold(0.0, f64::max),
        },
        "limitations": [
            "Single-machine observation on the development host.",
            "Discovery does not include UI rendering, tray, or transport work.",
            "Catalog scan is one warm run; Windows file cache state is not controlled."
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&report).map_err(|_| "could not encode benchmark")?
    );
    Ok(())
}
