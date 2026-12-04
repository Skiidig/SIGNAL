//! Bounded, redacted local logging. There is no telemetry and no network sink.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use signal_core::config::LogLevel;
use signal_core::privacy::redact_log_line;

const MAX_FILE_BYTES: u64 = 1_000_000;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub at_ms: i64,
    pub level: &'static str,
    pub scope: String,
    pub message: String,
}

pub struct LogStore {
    entries: Mutex<VecDeque<LogEntry>>,
    filter: Mutex<LogLevel>,
    retain: AtomicUsize,
    file: Mutex<Option<File>>,
    path: PathBuf,
}

impl LogStore {
    pub fn new(dir: &Path, level: LogLevel, retain: usize) -> Self {
        let _ = std::fs::create_dir_all(dir);
        let path = dir.join("signal.log");
        let file = open_log(&path);
        Self {
            entries: Mutex::new(VecDeque::with_capacity(retain.max(50))),
            filter: Mutex::new(level),
            retain: AtomicUsize::new(retain.clamp(50, 1000)),
            file: Mutex::new(file),
            path,
        }
    }

    pub fn configure(&self, level: LogLevel, retain: usize) {
        *self.filter.lock().unwrap_or_else(|e| e.into_inner()) = level;
        self.retain.store(retain.clamp(50, 1000), Ordering::Relaxed);
    }

    pub fn log(&self, level: LogLevel, scope: &str, message: &str) {
        let enabled = *self.filter.lock().unwrap_or_else(|e| e.into_inner());
        if !enabled.allows(level) {
            return;
        }
        let at_ms = now_ms();
        let scope: String = scope
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            .take(40)
            .collect();
        let message = redact_log_line(message);
        let entry = LogEntry {
            at_ms,
            level: level_str(level),
            scope,
            message,
        };

        {
            let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            entries.push_back(entry.clone());
            let retain = self.retain.load(Ordering::Relaxed);
            while entries.len() > retain {
                entries.pop_front();
            }
        }

        let line = format!(
            "{} {:<5} {:<18} {}\n",
            format_utc(at_ms),
            entry.level,
            entry.scope,
            entry.message
        );
        if let Ok(mut guard) = self.file.lock() {
            if rotate_if_needed(&self.path, guard.as_mut()) {
                *guard = open_log(&self.path);
            }
            if let Some(file) = guard.as_mut() {
                let _ = file.write_all(line.as_bytes());
                let _ = file.flush();
            }
        }
    }

    pub fn entries(&self, limit: usize) -> Vec<LogEntry> {
        let entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let start = entries.len().saturating_sub(limit.min(1000));
        entries.iter().skip(start).cloned().collect()
    }
}

fn level_str(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Error => "error",
        LogLevel::Warn => "warn",
        LogLevel::Info => "info",
        LogLevel::Debug => "debug",
    }
}

fn open_log(path: &Path) -> Option<File> {
    OpenOptions::new().create(true).append(true).open(path).ok()
}

fn rotate_if_needed(path: &Path, file: Option<&mut File>) -> bool {
    let too_large = file
        .and_then(|f| f.metadata().ok())
        .map(|meta| meta.len() > MAX_FILE_BYTES)
        .unwrap_or(false);
    if !too_large {
        return false;
    }
    let backup = path.with_extension("log.1");
    let _ = std::fs::remove_file(&backup);
    let _ = std::fs::rename(path, &backup);
    true
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn format_utc(ms: i64) -> String {
    let seconds = ms.div_euclid(1_000);
    let millis = ms.rem_euclid(1_000);
    let days = seconds.div_euclid(86_400);
    let secs_of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

/// Howard Hinnant's civil-from-days algorithm.
fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    (
        year + if month <= 2 { 1 } else { 0 },
        month as u32,
        day as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_known_utc() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(format_utc(1_700_000_000_000), "2023-11-14T22:13:20.000Z");
    }

    #[test]
    fn redacts_and_bounds_entries() {
        let dir = std::env::temp_dir().join(format!("signal-log-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let logs = LogStore::new(&dir, LogLevel::Debug, 50);
        logs.log(
            LogLevel::Info,
            "transport",
            r"failed C:\Users\alice\secret\file",
        );
        let entries = logs.entries(10);
        assert_eq!(entries.len(), 1);
        assert!(!entries[0].message.contains("alice"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn respects_filter() {
        let dir = std::env::temp_dir().join(format!("signal-log-filter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let logs = LogStore::new(&dir, LogLevel::Warn, 50);
        logs.log(LogLevel::Info, "test", "hidden");
        logs.log(LogLevel::Warn, "test", "shown");
        let entries = logs.entries(10);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].message, "shown");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
