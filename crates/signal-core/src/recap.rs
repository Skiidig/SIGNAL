//! 100% offline local activity recap: pure aggregation over a bounded,
//! privacy-minimal store.
//!
//! Privacy contract (non-negotiable): the persisted record contains only
//! an app/profile ID, its display label, a local calendar date
//! (`YYYY-MM-DD`), and active seconds. Raw window titles, file paths and
//! project names are never accepted here — record entry points bound and
//! single-line all strings, and callers pass only the selected profile's
//! identity and display name.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const RECAP_VERSION: u32 = 1;
/// History is pruned to the most recent 90 calendar days (inclusive of
/// the anchor day), keeping the file tiny.
pub const RETAIN_DAYS: i64 = 90;
pub const MAX_LABEL_CHARS: usize = 64;
pub const MAX_APP_ID_CHARS: usize = 128;

/// One app's active seconds on one day.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RecapAppDay {
    pub label: String,
    pub seconds: u64,
}

/// One calendar day: total active seconds plus per-app seconds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RecapDay {
    pub total_seconds: u64,
    pub apps: BTreeMap<String, RecapAppDay>,
}

/// The persisted store document (`activity-recap.json`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivityRecap {
    pub version: u32,
    pub days: BTreeMap<String, RecapDay>,
}

impl Default for ActivityRecap {
    fn default() -> Self {
        Self {
            version: RECAP_VERSION,
            days: BTreeMap::new(),
        }
    }
}

/// One row of a recap view: an app's seconds over the viewed window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecapAppTotal {
    pub app_id: String,
    pub label: String,
    pub seconds: u64,
}

/// One day row of a recap view (last 7 days, chronological).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecapDayTotal {
    pub date: String,
    pub seconds: u64,
    pub apps: Vec<RecapAppTotal>,
}

/// Frontend-facing snapshot: today + last-7-day totals, a daily breakdown
/// for the last 7 days ending `today`, and per-app totals (sorted by
/// seconds, descending) for both windows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecapView {
    pub today_seconds: u64,
    pub last7_seconds: u64,
    pub days: Vec<RecapDayTotal>,
    pub apps_today: Vec<RecapAppTotal>,
    pub apps_last7: Vec<RecapAppTotal>,
}

impl ActivityRecap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.days.is_empty()
    }

    /// Adds active seconds for one app on one local date. Invalid dates,
    /// empty/oversized IDs, and zero-second records are ignored so a bad
    /// caller can never poison the store. Prunes to the retention window
    /// anchored at `date`. The day total is always the sum of its apps.
    pub fn record(&mut self, date: &str, app_id: &str, label: &str, seconds: u64) {
        if seconds == 0 || days_from_date(date).is_none() {
            return;
        }
        let Some(app_id) = bounded_single_line(app_id, 1, MAX_APP_ID_CHARS) else {
            return;
        };
        let app_id = normalize_recap_app_id(&app_id);
        // A display label is required for a usable row; fall back to the
        // app ID itself rather than storing anything path-like. A usable
        // label supplied later always refreshes the stored one, so a
        // renamed app never keeps its first-seen (stale) label; an
        // unusable label never clobbers a previously stored one.
        let provided_label = bounded_single_line(label, 1, MAX_LABEL_CHARS);
        let initial_label = provided_label.clone().unwrap_or_else(|| app_id.clone());
        self.prune_through(date);
        let day = self.days.entry(date.to_string()).or_default();
        let app = day.apps.entry(app_id).or_insert_with(|| RecapAppDay {
            label: initial_label,
            seconds: 0,
        });
        if let Some(label) = provided_label {
            app.label = label;
        }
        app.seconds = app.seconds.saturating_add(seconds);
        day.total_seconds = day
            .apps
            .values()
            .fold(0u64, |sum, item| sum.saturating_add(item.seconds));
    }

    /// Drops every recorded day so the store is empty again.
    pub fn clear(&mut self) {
        self.days.clear();
    }

    /// Merges `auto-<hex>` rows into their canonical `u-<hex>` spelling
    /// (see [`normalize_recap_app_id`]), summing seconds and recomputing
    /// day totals. Applied when a persisted store is loaded so history
    /// recorded under both spellings shows as one app. When both rows
    /// carry a usable label the later (`u-`) spelling's label wins,
    /// matching map order; a placeholder label equal to either source ID
    /// is replaced by the canonical ID.
    pub fn coalesce_auto_ids(&mut self) {
        for day in self.days.values_mut() {
            let drained = std::mem::take(&mut day.apps);
            let mut merged: BTreeMap<String, RecapAppDay> = BTreeMap::new();
            for (app_id, mut item) in drained {
                let target = normalize_recap_app_id(&app_id);
                if item.label == app_id {
                    item.label = target.clone();
                }
                match merged.get_mut(&target) {
                    Some(existing) => {
                        existing.seconds = existing.seconds.saturating_add(item.seconds);
                        let incoming_usable =
                            !item.label.is_empty() && item.label != app_id && item.label != target;
                        if incoming_usable {
                            existing.label = item.label;
                        }
                    }
                    None => {
                        merged.insert(target, item);
                    }
                }
            }
            day.apps = merged;
            day.total_seconds = day
                .apps
                .values()
                .fold(0u64, |sum, item| sum.saturating_add(item.seconds));
        }
    }

    /// Drops days older than the retention window ending at `through`
    /// (inclusive). A no-op for an invalid anchor date.
    pub fn prune_through(&mut self, through: &str) {
        let Some(anchor) = days_from_date(through) else {
            return;
        };
        let cutoff = anchor - (RETAIN_DAYS - 1);
        self.days
            .retain(|date, _| days_from_date(date).is_some_and(|days| days >= cutoff));
    }

    /// Builds the view ending at local date `today` (invalid dates yield
    /// an empty view rather than panicking).
    pub fn view(&self, today: &str) -> RecapView {
        let empty = RecapView {
            today_seconds: 0,
            last7_seconds: 0,
            days: Vec::new(),
            apps_today: Vec::new(),
            apps_last7: Vec::new(),
        };
        let Some(today_days) = days_from_date(today) else {
            return empty;
        };
        let mut days = Vec::with_capacity(7);
        let mut last7_seconds = 0u64;
        let mut apps_last7_map: BTreeMap<String, RecapAppTotal> = BTreeMap::new();
        for back in (0..7i64).rev() {
            let days_value = today_days - back;
            let date = date_from_days(days_value);
            let stored = self.days.get(&date);
            let seconds = stored.map(|day| day.total_seconds).unwrap_or(0);
            last7_seconds = last7_seconds.saturating_add(seconds);
            let mut apps: Vec<RecapAppTotal> = stored
                .map(|day| {
                    day.apps
                        .iter()
                        .map(|(app_id, item)| RecapAppTotal {
                            app_id: app_id.clone(),
                            label: if item.label.is_empty() {
                                app_id.clone()
                            } else {
                                item.label.clone()
                            },
                            seconds: item.seconds,
                        })
                        .collect()
                })
                .unwrap_or_default();
            apps.sort_by(|a, b| {
                b.seconds
                    .cmp(&a.seconds)
                    .then_with(|| a.label.cmp(&b.label))
                    .then_with(|| a.app_id.cmp(&b.app_id))
            });
            for app in &apps {
                let total =
                    apps_last7_map
                        .entry(app.app_id.clone())
                        .or_insert_with(|| RecapAppTotal {
                            app_id: app.app_id.clone(),
                            label: app.label.clone(),
                            seconds: 0,
                        });
                // Iteration runs oldest -> newest, so overwriting keeps
                // the newest display label for the aggregated row.
                total.label = app.label.clone();
                total.seconds = total.seconds.saturating_add(app.seconds);
            }
            days.push(RecapDayTotal {
                date,
                seconds,
                apps,
            });
        }
        let today_row = days.last().cloned();
        let mut apps_last7: Vec<RecapAppTotal> = apps_last7_map.into_values().collect();
        apps_last7.sort_by(|a, b| {
            b.seconds
                .cmp(&a.seconds)
                .then_with(|| a.label.cmp(&b.label))
                .then_with(|| a.app_id.cmp(&b.app_id))
        });
        RecapView {
            today_seconds: today_row.as_ref().map(|d| d.seconds).unwrap_or(0),
            last7_seconds,
            apps_today: today_row.map(|d| d.apps).unwrap_or_default(),
            days,
            apps_last7,
        }
    }
}

/// Canonical recap app ID. Smart Auto synthetic profiles use an
/// `auto-<hex>` ID for the same FNV hash that user rules use as
/// `u-<hex>` (see `identity::profile_id_for_key`); recap history must
/// not split one app across both spellings, so `auto-<hex>` normalizes
/// to `u-<hex>`. Any other ID is returned unchanged.
pub fn normalize_recap_app_id(app_id: &str) -> String {
    match app_id.strip_prefix("auto-") {
        Some(suffix)
            if !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_hexdigit()) =>
        {
            format!("u-{suffix}")
        }
        _ => app_id.to_string(),
    }
}

/// Bounds a string to `min..=max` characters on a single line with no
/// control characters. Returns `None` outside the bounds.
fn bounded_single_line(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    let count = trimmed.chars().count();
    if !(min..=max).contains(&count) || trimmed.chars().any(char::is_control) {
        return None;
    }
    Some(trimmed.to_string())
}

/// Parses a strict `YYYY-MM-DD` date into days since 1970-01-01 (UTC
/// civil arithmetic; the *key* is a local calendar date, this is only
/// used for ordering/differences between keys).
pub fn days_from_date(date: &str) -> Option<i64> {
    let bytes = date.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i64 = date[..4].parse().ok()?;
    let month: u32 = date[5..7].parse().ok()?;
    let day: u32 = date[8..10].parse().ok()?;
    if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return None;
    }
    // Reject non-digits that parse() would not accept anyway, and any
    // sign tricks in the year slice.
    if !date[..4].bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

/// Formats days since 1970-01-01 back into a `YYYY-MM-DD` key.
pub fn date_from_days(days: i64) -> String {
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Adds `delta` days to a `YYYY-MM-DD` key (midnight/month/year safe).
pub fn add_days(date: &str, delta: i64) -> Option<String> {
    Some(date_from_days(days_from_date(date)? + delta))
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

// Howard Hinnant's civil calendar conversions (public-domain algorithms),
// adapted for i64 day counts relative to 1970-01-01.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 {
        i64::from(month - 3)
    } else {
        i64::from(month + 9)
    };
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { y + 1 } else { y }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_aggregates_per_day_and_per_app() {
        let mut recap = ActivityRecap::new();
        recap.record("2026-12-14", "opencode", "OpenCode", 600);
        recap.record("2026-12-14", "opencode", "OpenCode", 300);
        recap.record("2026-12-14", "vscode", "Visual Studio Code", 120);
        recap.record("2026-12-15", "opencode", "OpenCode", 60);

        let view = recap.view("2026-12-15");
        assert_eq!(view.today_seconds, 60);
        assert_eq!(view.last7_seconds, 600 + 300 + 120 + 60);
        assert_eq!(view.days.len(), 7);
        assert_eq!(view.days[5].date, "2026-12-14");
        assert_eq!(view.days[5].seconds, 1020);
        assert_eq!(view.days[6].date, "2026-12-15");
        // Per-app totals sorted descending.
        assert_eq!(view.apps_last7[0].app_id, "opencode");
        assert_eq!(view.apps_last7[0].seconds, 960);
        assert_eq!(view.apps_last7[1].app_id, "vscode");
        assert_eq!(view.apps_today.len(), 1);
        assert_eq!(view.apps_today[0].label, "OpenCode");
    }

    #[test]
    fn invalid_records_are_ignored_and_never_poison_the_store() {
        let mut recap = ActivityRecap::new();
        recap.record("2026-13-40", "opencode", "OpenCode", 60);
        recap.record("2026-02-29", "opencode", "OpenCode", 60); // 2026 not leap
        recap.record("not-a-date", "opencode", "OpenCode", 60);
        recap.record("2026-12-16", "", "OpenCode", 60);
        recap.record("2026-12-16", "opencode", "OpenCode", 0);
        assert!(recap.is_empty());
        recap.record("2024-02-29", "opencode", "OpenCode", 60); // leap day ok
        assert_eq!(recap.view("2024-02-29").today_seconds, 60);
    }

    #[test]
    fn labels_are_bounded_single_line_and_ids_fall_back() {
        let mut recap = ActivityRecap::new();
        recap.record("2026-12-16", "opencode", "Open\nCode\r", 30);
        let view = recap.view("2026-12-16");
        // Control-character label rejected -> ID used as the label.
        assert_eq!(view.apps_today[0].label, "opencode");
        assert!(!view.apps_today[0].label.contains('\n'));
    }

    #[test]
    fn date_roll_over_and_arithmetic_are_calendar_correct() {
        assert_eq!(add_days("2026-12-31", 1).as_deref(), Some("2027-01-01"));
        assert_eq!(add_days("2026-03-01", -1).as_deref(), Some("2026-02-28"));
        assert_eq!(add_days("2024-03-01", -1).as_deref(), Some("2024-02-29"));
        assert_eq!(add_days("2026-12-16", 0).as_deref(), Some("2026-12-16"));
        assert_eq!(add_days("2026-12-16", -6).as_deref(), Some("2026-12-10"));
        // Round-trip through the civil conversion.
        for date in ["1970-01-01", "2000-02-29", "2026-12-16", "1999-12-31"] {
            let days = days_from_date(date).unwrap();
            assert_eq!(date_from_days(days), date);
        }
        assert_eq!(days_from_date("1970-01-01"), Some(0));
    }

    #[test]
    fn retention_prunes_to_the_last_90_days() {
        let mut recap = ActivityRecap::new();
        recap.record("2026-06-01", "opencode", "OpenCode", 60);
        assert!(!recap.is_empty());
        // Recording 100 days later prunes the June day.
        recap.record("2026-09-09", "opencode", "OpenCode", 30);
        assert!(!recap.days.contains_key("2026-06-01"));
        assert!(recap.days.contains_key("2026-09-09"));
        // Exactly 90 days inclusive: anchor minus 89 survives, minus 90 not.
        let mut recap = ActivityRecap::new();
        let anchor = "2026-12-16";
        let edge = add_days(anchor, -(RETAIN_DAYS - 1)).unwrap();
        let too_old = add_days(anchor, -RETAIN_DAYS).unwrap();
        recap.record(&too_old, "vscode", "VS Code", 10);
        recap.record(&edge, "vscode", "VS Code", 20);
        recap.record(anchor, "vscode", "VS Code", 30);
        assert!(!recap.days.contains_key(&too_old));
        assert!(recap.days.contains_key(&edge));
        assert_eq!(recap.days.len() as i64, 2);
    }

    #[test]
    fn clear_empties_and_view_starts_from_zero() {
        let mut recap = ActivityRecap::new();
        recap.record("2026-12-16", "opencode", "OpenCode", 600);
        recap.clear();
        assert!(recap.is_empty());
        let view = recap.view("2026-12-16");
        assert_eq!(view.today_seconds, 0);
        assert_eq!(view.last7_seconds, 0);
        assert_eq!(view.days.len(), 7);
        assert!(view
            .days
            .iter()
            .all(|d| d.seconds == 0 && d.apps.is_empty()));
        assert!(view.apps_today.is_empty() && view.apps_last7.is_empty());
        // Invalid anchor yields an empty view, not a panic.
        let bad = recap.view("bogus");
        assert_eq!(bad.today_seconds, 0);
        assert!(bad.days.is_empty());
    }

    #[test]
    fn store_document_round_trips_through_json_without_paths() {
        let mut recap = ActivityRecap::new();
        recap.record("2026-12-16", "opencode", "OpenCode", 3661);
        let wire = serde_json::to_string(&recap).unwrap();
        assert!(wire.contains("\"2026-12-16\""));
        assert!(wire.contains("\"opencode\""));
        assert!(!wire.contains(":\\"));
        assert!(!wire.contains(".exe"));
        let parsed: ActivityRecap = serde_json::from_str(&wire).unwrap();
        assert_eq!(parsed, recap);
        assert_eq!(parsed.version, RECAP_VERSION);
    }

    #[test]
    fn record_refreshes_the_stored_label_when_a_new_one_is_provided() {
        let mut recap = ActivityRecap::new();
        recap.record("2026-12-16", "t3", "T3 Code (Beta)", 60);
        recap.record("2026-12-16", "t3", "T3 Code", 60);
        assert_eq!(
            recap.days["2026-12-16"].apps["t3"].label, "T3 Code",
            "the newest display label wins, never the first-seen one"
        );
        assert_eq!(recap.view("2026-12-16").apps_today[0].label, "T3 Code");
        // An unusable (empty/control) label never clobbers a stored one.
        recap.record("2026-12-16", "t3", "", 60);
        recap.record("2026-12-16", "t3", "bad\nlabel", 60);
        assert_eq!(recap.days["2026-12-16"].apps["t3"].label, "T3 Code");
        assert_eq!(recap.days["2026-12-16"].apps["t3"].seconds, 240);
    }

    #[test]
    fn view_total_uses_the_newest_label_across_days() {
        let mut recap = ActivityRecap::new();
        recap.record("2026-12-14", "t3", "T3 Code (Beta)", 600);
        recap.record("2026-12-16", "t3", "T3 Code", 60);
        let view = recap.view("2026-12-16");
        assert_eq!(view.apps_last7.len(), 1);
        assert_eq!(view.apps_last7[0].label, "T3 Code");
        assert_eq!(view.apps_last7[0].seconds, 660);
    }

    #[test]
    fn record_normalizes_auto_ids_to_the_user_rule_spelling() {
        let mut recap = ActivityRecap::new();
        recap.record("2026-12-16", "auto-0123456789abcdef", "Some App", 120);
        recap.record("2026-12-16", "u-0123456789abcdef", "Some App", 30);
        let day = &recap.days["2026-12-16"];
        assert_eq!(
            day.apps.len(),
            1,
            "both spellings are one app: {:?}",
            day.apps.keys().collect::<Vec<_>>()
        );
        assert_eq!(day.apps["u-0123456789abcdef"].seconds, 150);
        assert_eq!(day.total_seconds, 150);
        let view = recap.view("2026-12-16");
        assert_eq!(view.apps_today[0].app_id, "u-0123456789abcdef");
        // Non-hex or empty suffixes are not rewritten.
        assert_eq!(normalize_recap_app_id("auto-"), "auto-");
        assert_eq!(normalize_recap_app_id("auto-xyz"), "auto-xyz");
        assert_eq!(normalize_recap_app_id("opencode"), "opencode");
    }

    #[test]
    fn coalesce_merges_loaded_auto_and_u_rows_cleanly() {
        let mut recap: ActivityRecap = serde_json::from_str(
            r#"{"version":1,"days":{"2026-12-16":{"totalSeconds":999,"apps":{
                "auto-0123456789abcdef":{"label":"Some App (old)","seconds":600},
                "u-0123456789abcdef":{"label":"Some App","seconds":300}
            }}}}"#,
        )
        .unwrap();
        recap.coalesce_auto_ids();
        let day = &recap.days["2026-12-16"];
        assert_eq!(day.apps.len(), 1);
        let merged = &day.apps["u-0123456789abcdef"];
        assert_eq!(merged.seconds, 900);
        assert_eq!(merged.label, "Some App");
        assert_eq!(day.total_seconds, 900, "totals are recomputed, not trusted");
        // Idempotent: coalescing again changes nothing.
        recap.coalesce_auto_ids();
        assert_eq!(recap.days["2026-12-16"].apps.len(), 1);
        assert_eq!(recap.days["2026-12-16"].total_seconds, 900);
        // A placeholder label (the source ID itself) falls back cleanly.
        let mut stale: ActivityRecap = serde_json::from_str(
            r#"{"version":1,"days":{"2026-12-16":{"totalSeconds":10,"apps":{
                "auto-0123456789abcdef":{"label":"auto-0123456789abcdef","seconds":10}
            }}}}"#,
        )
        .unwrap();
        stale.coalesce_auto_ids();
        let view = stale.view("2026-12-16");
        assert_eq!(view.apps_today[0].app_id, "u-0123456789abcdef");
        assert_eq!(view.apps_today[0].label, "u-0123456789abcdef");
    }
}
