//! Local activity recap persistence: `<profile_dir>\data\activity-recap.json`.
//!
//! Writes are atomic (temp file + sync + rename) and debounced: the
//! engine accumulates in memory and flushes at most every 60 seconds,
//! plus a guaranteed flush on clean engine shutdown. The store content
//! itself is the privacy-minimal signal-core document — app ID, display
//! label, local date, active seconds, nothing else.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use signal_core::recap::{ActivityRecap, RecapView, RECAP_VERSION};
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};

const MAX_RECAP_BYTES: u64 = 1024 * 1024;
const FLUSH_INTERVAL: Duration = Duration::from_secs(60);

pub struct RecapStore {
    path: PathBuf,
    recap: ActivityRecap,
    dirty: bool,
    last_flush: Instant,
    /// The file existed but could not be read at load (transient I/O
    /// error, not corruption and not absence). Its contents are unknown,
    /// so saving is refused rather than overwriting a file that was
    /// never backed up; the in-memory store keeps working.
    preserve_unread_file: bool,
}

impl RecapStore {
    /// Loads the store without creating anything. A missing file starts
    /// empty; a corrupt/oversized/unsupported file is preserved beside
    /// the original (returned for logging) and the store starts empty.
    /// A transient open/read I/O error is different: nothing was read,
    /// so nothing is backed up and the store refuses to overwrite the
    /// unread file on flush (see `preserve_unread_file`).
    pub fn load(path: &Path) -> (Self, Option<PathBuf>) {
        let mut recovered_from = None;
        let mut preserve_unread_file = false;
        let recap = match std::fs::File::open(path).and_then(|file| {
            let mut bytes = Vec::new();
            file.take(MAX_RECAP_BYTES + 1).read_to_end(&mut bytes)?;
            Ok(bytes)
        }) {
            Ok(bytes) if bytes.len() as u64 > MAX_RECAP_BYTES => {
                recovered_from = backup_corrupt(path);
                ActivityRecap::new()
            }
            Ok(bytes) => match serde_json::from_slice::<ActivityRecap>(&bytes) {
                Ok(mut parsed) if parsed.version == RECAP_VERSION => {
                    sanitize_loaded(&mut parsed);
                    parsed
                }
                Ok(_) | Err(_) => {
                    recovered_from = backup_corrupt(path);
                    ActivityRecap::new()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => ActivityRecap::new(),
            Err(_) => {
                preserve_unread_file = true;
                ActivityRecap::new()
            }
        };
        (
            Self {
                path: path.to_path_buf(),
                recap,
                dirty: false,
                last_flush: Instant::now(),
                preserve_unread_file,
            },
            recovered_from,
        )
    }

    pub fn record(&mut self, date: &str, app_id: &str, label: &str, seconds: u64) {
        // `ActivityRecap::record` normalizes `auto-<hex>` ids to their
        // `u-<hex>` spelling; mirror that here or dirty detection would
        // miss every auto-recorded second.
        let key = signal_core::recap::normalize_recap_app_id(app_id.trim());
        let before = self
            .recap
            .days
            .get(date)
            .and_then(|d| d.apps.get(&key))
            .map(|a| a.seconds);
        self.recap.record(date, app_id, label, seconds);
        let after = self
            .recap
            .days
            .get(date)
            .and_then(|d| d.apps.get(&key))
            .map(|a| a.seconds);
        if after != before {
            self.dirty = true;
        }
    }

    pub fn view(&self, today: &str) -> RecapView {
        self.recap.view(today)
    }

    /// Clears all history and persists the empty store immediately.
    pub fn clear(&mut self) -> Result<(), String> {
        self.recap.clear();
        self.save()
    }

    pub fn flush(&mut self) -> Result<(), String> {
        if self.dirty {
            self.save()
        } else {
            Ok(())
        }
    }

    pub fn flush_if_due(&mut self) -> Result<(), String> {
        if self.dirty && self.last_flush.elapsed() >= FLUSH_INTERVAL {
            self.save()
        } else {
            Ok(())
        }
    }

    fn save(&mut self) -> Result<(), String> {
        // Every failure path refreshes `last_flush` first: callers flush
        // on a tight engine tick, and retrying a failing write at tick
        // rate (2 Hz) instead of backing off to `FLUSH_INTERVAL` would
        // be a retry storm against a broken disk path.
        if self.preserve_unread_file {
            self.last_flush = Instant::now();
            return Err(
                "recap file could not be read at startup; refusing to overwrite it".to_string(),
            );
        }
        let bytes = match serde_json::to_vec_pretty(&self.recap) {
            Ok(bytes) => bytes,
            Err(_) => {
                self.last_flush = Instant::now();
                return Err("recap serialization failed".to_string());
            }
        };
        match atomic_write(&self.path, &bytes) {
            Ok(()) => {
                self.dirty = false;
                self.last_flush = Instant::now();
                Ok(())
            }
            Err(error) => {
                self.last_flush = Instant::now();
                Err(error)
            }
        }
    }
}

/// Recomputes day totals from per-app rows, drops invalid dates/apps,
/// re-bounds labels, and prunes to the retention window anchored at the
/// latest stored date. Hand-edited files therefore cannot inflate totals
/// or smuggle oversized strings into the view.
fn sanitize_loaded(recap: &mut ActivityRecap) {
    recap.days.retain(|date, day| {
        if signal_core::recap::days_from_date(date).is_none() {
            return false;
        }
        day.apps.retain(|app_id, _item| {
            !app_id.is_empty()
                && app_id.chars().count() <= signal_core::recap::MAX_APP_ID_CHARS
                && !app_id.chars().any(char::is_control)
        });
        for (app_id, item) in &mut day.apps {
            if item.label.trim().is_empty()
                || item.label.chars().count() > signal_core::recap::MAX_LABEL_CHARS
                || item.label.chars().any(char::is_control)
            {
                item.label = app_id.clone();
            }
        }
        day.total_seconds = day
            .apps
            .values()
            .fold(0u64, |sum, item| sum.saturating_add(item.seconds));
        true
    });
    if let Some(latest) = recap.days.keys().last().cloned() {
        recap.prune_through(&latest);
    }
    // History recorded under both `auto-<hex>` and `u-<hex>` spellings
    // of one app coalesces into the canonical `u-` row.
    recap.coalesce_auto_ids();
}

fn backup_corrupt(path: &Path) -> Option<PathBuf> {
    crate::persistence::backup_corrupt(path, "activity-recap")
}

/// Atomic replace via a per-process temp file in the same directory,
/// `sync_all`, and rename: the same shared pattern as the config store, so
/// a crash or power loss leaves either the old or the new document.
fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    crate::persistence::atomic_write(path, bytes).map_err(|error| match error {
        crate::persistence::AtomicWriteError::CreateDir => {
            "could not create the recap data directory".to_string()
        }
        crate::persistence::AtomicWriteError::Write
        | crate::persistence::AtomicWriteError::Replace => {
            "could not write the recap file".to_string()
        }
    })
}

/// Local UTC offset in seconds, derived from the difference between
/// `GetLocalTime` and `GetSystemTime` interpreted as civil fields. Cheap
/// and non-blocking; DST-correct for the current instant.
pub fn local_utc_offset_seconds() -> i64 {
    // SAFETY: pure queries returning SYSTEMTIME by value; no pointers.
    unsafe {
        let local = GetLocalTime();
        let utc = GetSystemTime();
        pseudo_epoch_seconds(&local) - pseudo_epoch_seconds(&utc)
    }
}

fn pseudo_epoch_seconds(t: &SYSTEMTIME) -> i64 {
    let days = signal_core::recap::days_from_date(&format!(
        "{:04}-{:02}-{:02}",
        t.wYear, t.wMonth, t.wDay
    ))
    .unwrap_or(0);
    days * 86_400 + i64::from(t.wHour) * 3_600 + i64::from(t.wMinute) * 60 + i64::from(t.wSecond)
}

/// Local calendar date (`YYYY-MM-DD`) for a Unix-ms instant.
pub fn local_date_at(epoch_ms: i64, offset_seconds: i64) -> String {
    let local_ms = epoch_ms + offset_seconds * 1_000;
    signal_core::recap::date_from_days(local_ms.div_euclid(86_400_000))
}

/// Today's local calendar date at `epoch_ms`.
pub fn local_today(epoch_ms: i64) -> String {
    local_date_at(epoch_ms, local_utc_offset_seconds())
}

/// Splits `[start_ms, end_ms]` at local midnights (given a fixed UTC
/// offset, as sampled by the caller) into whole seconds per local date.
/// Sub-second remainders carry across segment boundaries so the parts
/// always sum to `floor((end-start)/1000)`.
pub fn split_interval_seconds(
    start_ms: i64,
    end_ms: i64,
    offset_seconds: i64,
) -> Vec<(String, u64)> {
    let mut out: Vec<(String, u64)> = Vec::new();
    if end_ms <= start_ms {
        return out;
    }
    let offset_ms = offset_seconds * 1_000;
    let mut cursor = start_ms;
    let mut carry_ms: i64 = 0;
    while cursor < end_ms {
        let local_ms = cursor + offset_ms;
        let ms_into_day = local_ms.rem_euclid(86_400_000);
        let date = signal_core::recap::date_from_days(local_ms.div_euclid(86_400_000));
        let segment_end = (cursor + (86_400_000 - ms_into_day)).min(end_ms);
        let segment_ms = segment_end - cursor + carry_ms;
        let seconds = (segment_ms / 1_000) as u64;
        carry_ms = segment_ms % 1_000;
        if seconds > 0 {
            match out.last_mut() {
                Some((last_date, total)) if *last_date == date => {
                    *total = total.saturating_add(seconds);
                }
                _ => out.push((date, seconds)),
            }
        }
        cursor = segment_end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(label: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "signal-recap-test-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(dir.join("data")).unwrap();
        dir.join("data").join("activity-recap.json")
    }

    #[test]
    fn atomic_save_load_round_trip_preserves_agggregates() {
        let path = temp_path("roundtrip");
        let (mut store, recovered) = RecapStore::load(&path);
        assert!(recovered.is_none());
        assert!(!path.exists(), "load must not create the file");
        store.record("2026-12-15", "opencode", "OpenCode", 1800);
        store.record("2026-12-16", "opencode", "OpenCode", 600);
        store.record("2026-12-16", "vscode", "Visual Studio Code", 300);
        store.flush().unwrap();
        assert!(path.exists());
        // No temp file is left behind.
        assert!(!path
            .with_extension(format!("tmp-{}", std::process::id()))
            .exists());

        let (loaded, recovered) = RecapStore::load(&path);
        assert!(recovered.is_none());
        let view = loaded.view("2026-12-16");
        assert_eq!(view.today_seconds, 900);
        assert_eq!(view.last7_seconds, 2700);
        assert_eq!(view.apps_today[0].app_id, "opencode");
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn clear_persists_an_empty_store() {
        let path = temp_path("clear");
        let (mut store, _) = RecapStore::load(&path);
        store.record("2026-12-16", "opencode", "OpenCode", 600);
        store.flush().unwrap();
        store.clear().unwrap();
        let (loaded, _) = RecapStore::load(&path);
        assert_eq!(loaded.view("2026-12-16").today_seconds, 0);
        assert!(loaded.view("2026-12-16").apps_last7.is_empty());
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn corrupt_file_is_preserved_and_store_starts_empty() {
        let path = temp_path("corrupt");
        std::fs::write(&path, b"{not json").unwrap();
        let (store, recovered) = RecapStore::load(&path);
        assert!(store.view("2026-12-16").apps_last7.is_empty());
        let backup = recovered.expect("corrupt recap must be preserved");
        assert!(backup.exists());
        assert!(backup
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("activity-recap.corrupt-"));
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn flush_is_debounced_until_due_or_forced() {
        let path = temp_path("debounce");
        let (mut store, _) = RecapStore::load(&path);
        store.record("2026-12-16", "opencode", "OpenCode", 60);
        store.flush_if_due().unwrap();
        assert!(
            !path.exists(),
            "flush inside the 60s window must be a no-op"
        );
        store.flush().unwrap();
        assert!(path.exists());
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn load_coalesces_auto_and_u_rows_and_marks_auto_records_dirty() {
        let path = temp_path("coalesce");
        std::fs::write(
            &path,
            br#"{"version":1,"days":{"2026-12-16":{"totalSeconds":999,"apps":{
                "auto-0123456789abcdef":{"label":"Some App (old)","seconds":600},
                "u-0123456789abcdef":{"label":"Some App","seconds":300}}}}}"#,
        )
        .unwrap();
        let (mut store, recovered) = RecapStore::load(&path);
        assert!(recovered.is_none());
        let view = store.view("2026-12-16");
        assert_eq!(view.apps_last7.len(), 1);
        assert_eq!(view.apps_last7[0].app_id, "u-0123456789abcdef");
        assert_eq!(view.apps_last7[0].seconds, 900);
        assert_eq!(view.apps_last7[0].label, "Some App");
        assert_eq!(view.today_seconds, 900);
        // Seconds recorded under the auto spelling still dirty the store
        // (dirty detection mirrors core's ID normalization) and persist.
        store.record("2026-12-16", "auto-0123456789abcdef", "Some App", 60);
        store.flush().unwrap();
        let (loaded, _) = RecapStore::load(&path);
        assert_eq!(loaded.view("2026-12-16").today_seconds, 960);
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn transient_read_error_never_backs_up_or_overwrites_the_unread_file() {
        let path = temp_path("unread");
        // A directory where the file belongs: open/read fails with a
        // non-NotFound I/O error, unlike a merely corrupt file.
        std::fs::create_dir(&path).unwrap();
        let (mut store, recovered) = RecapStore::load(&path);
        assert!(
            recovered.is_none(),
            "transient I/O errors are not corruption"
        );
        let data_dir = path.parent().unwrap();
        assert!(
            !std::fs::read_dir(data_dir)
                .unwrap()
                .filter_map(|entry| entry.ok())
                .any(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("activity-recap.corrupt-")),
            "no backup may be taken of an unread file"
        );
        // The in-memory store keeps working...
        store.record("2026-12-16", "opencode", "OpenCode", 600);
        assert_eq!(store.view("2026-12-16").today_seconds, 600);
        // ...but flushing refuses to overwrite the unread file.
        assert!(store.flush().is_err());
        assert!(path.is_dir(), "the unread path must be left untouched");
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn flush_failure_backs_off_instead_of_retrying_every_tick() {
        // Parent chain passes through a regular file, so every write
        // fails at directory creation.
        let path = temp_path("blocked");
        let blocker = path.parent().unwrap().parent().unwrap().join("blocker");
        std::fs::write(&blocker, b"x").unwrap();
        let blocked_path = blocker.join("data").join("activity-recap.json");
        let (mut store, _) = RecapStore::load(&blocked_path);
        store.record("2026-12-16", "opencode", "OpenCode", 60);
        store.last_flush = Instant::now() - Duration::from_secs(600);
        let attempt_at = Instant::now();
        assert!(store.flush_if_due().is_err());
        assert!(
            store.last_flush >= attempt_at,
            "a failed flush must restart the debounce window"
        );
        // The next engine tick must not retry: not due, so a no-op Ok.
        assert!(store.flush_if_due().is_ok());
        assert!(!blocked_path.exists());
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn split_interval_crosses_local_midnight() {
        // 2026-12-16T23:59:30Z .. +60s at UTC offset 0.
        let start = 1_797_465_570_000;
        let parts = split_interval_seconds(start, start + 60_000, 0);
        assert_eq!(
            parts,
            vec![
                ("2026-12-16".to_string(), 30u64),
                ("2026-12-17".to_string(), 30u64),
            ]
        );
        // Same instant at UTC+9 is already the next local morning.
        let parts = split_interval_seconds(start, start + 60_000, 9 * 3_600);
        assert_eq!(parts, vec![("2026-12-17".to_string(), 60u64)]);
        // USD (UTC-5): still the previous local evening, same date.
        let parts = split_interval_seconds(start, start + 60_000, -5 * 3_600);
        assert_eq!(parts, vec![("2026-12-16".to_string(), 60u64)]);
    }

    #[test]
    fn split_interval_multi_day_and_degenerate_cases() {
        let start = 1_797_465_600_000; // 2026-12-17T00:00:00Z
        let parts = split_interval_seconds(start, start + 3 * 86_400_000, 0);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts.iter().map(|(_, s)| *s).sum::<u64>(), 3 * 86_400);
        assert_eq!(parts[0].0, "2026-12-17");
        assert_eq!(parts[2].0, "2026-12-19");
        assert!(split_interval_seconds(start, start, 0).is_empty());
        assert!(split_interval_seconds(start + 1_000, start, 0).is_empty());
        // Sub-second interval earns nothing.
        assert!(split_interval_seconds(start, start + 999, 0).is_empty());
    }

    #[test]
    fn local_today_is_a_valid_calendar_key() {
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        let today = local_today(now_ms);
        assert!(
            signal_core::recap::days_from_date(&today).is_some(),
            "{today}"
        );
        let offset = local_utc_offset_seconds();
        assert!(
            (-14 * 3_600..=14 * 3_600).contains(&offset),
            "offset {offset}"
        );
    }
}
