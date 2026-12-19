//! Read-only window ownership sampling.
//!
//! Routine discovery only reads visibility, extended style, DWM cloak state,
//! rectangle and owner PID; window titles are never captured there. The
//! purpose is to identify which processes are user-facing applications, not
//! what the user is doing inside them.
//!
//! The opt-in `capture_window_title_for_pid` below is the sole exception: it
//! reads one title in memory for a caller-supplied PID, never logs or
//! persists it, and is only invoked when the owner enables rich window
//! context in Settings -> Privacy.

use std::collections::BTreeSet;

use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, TRUE};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, IsWindowVisible, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

pub const MAX_WINDOW_OWNERS: usize = 256;

/// Fixed stack-buffer size for a single title read. `GetWindowTextW` copies
/// at most one fewer character than this and NUL-terminates, so a title cut
/// short by the buffer may end in a lone high surrogate (handled in
/// `decode_window_title`).
const TITLE_BUFFER_LEN: usize = 512;

/// Cap on windows inspected by the fallback title search, so a desktop with
/// very many top-level windows cannot make the opt-in lookup unbounded.
const MAX_TITLE_SEARCH_WINDOWS: usize = 512;

#[derive(Clone, Debug, Default)]
pub struct WindowSample {
    /// Distinct PIDs that own at least one visible, non-tool, non-cloaked,
    /// non-empty top-level window.
    pub owner_pids: Vec<u32>,
    pub visible_windows: u32,
    pub errors: u32,
    pub truncated: bool,
}

struct Collector {
    pids: BTreeSet<u32>,
    visible: u32,
    errors: u32,
    truncated: bool,
}

/// Enumerate visible top-level windows and return their owner PIDs.
pub fn visible_window_owners() -> WindowSample {
    let mut collector = Collector {
        pids: BTreeSet::new(),
        visible: 0,
        errors: 0,
        truncated: false,
    };
    let pointer = LPARAM(&mut collector as *mut Collector as isize);
    unsafe {
        // The callback always returns TRUE, so EnumWindows only reports a real
        // API failure (it does not fail merely because enumeration finished).
        if EnumWindows(Some(enum_window), pointer).is_err() {
            collector.errors += 1;
        }
    }
    WindowSample {
        owner_pids: collector.pids.into_iter().collect(),
        visible_windows: collector.visible,
        errors: collector.errors,
        truncated: collector.truncated,
    }
}

/// Opt-in window title capture for a specific process ID.
///
/// Only invoked when the owner explicitly enables rich window context in
/// Settings -> Privacy. The captured title is returned to the caller only;
/// it is never logged or persisted here.
///
/// Fast path (O(1)): if the foreground window is owned by `pid`, passes the
/// same user-facing check as routine discovery, and has a non-empty title,
/// that title is read directly. Otherwise a bounded `EnumWindows` fallback
/// finds the first visible, non-cloaked, non-tool, non-empty top-level
/// window owned by `pid`, stopping as soon as a non-empty title is captured.
#[allow(dead_code)]
pub fn capture_window_title_for_pid(pid: u32) -> Option<String> {
    if pid <= 4 {
        return None;
    }

    // Fast path: the foreground window, when it belongs to `pid`.
    unsafe {
        let foreground = GetForegroundWindow();
        if !foreground.is_invalid() {
            let mut foreground_pid = 0u32;
            GetWindowThreadProcessId(foreground, Some(&mut foreground_pid));
            if foreground_pid == pid && is_user_facing_window(foreground) {
                if let Some(title) = read_window_title(foreground) {
                    return Some(title);
                }
            }
        }
    }

    // Fallback: the foreground window belonged to another process (or had
    // no usable title), so search this process's top-level windows. The
    // callback returns FALSE once a title is found, which makes
    // `EnumWindows` report an error; that stop signal is expected, not a
    // failure, so the result is deliberately ignored.
    let mut search = TitleSearch {
        target_pid: pid,
        inspected: 0,
        title: None,
    };
    let pointer = LPARAM(&mut search as *mut TitleSearch as isize);
    unsafe {
        let _ = EnumWindows(Some(enum_title_window), pointer);
    }
    search.title
}

/// Whether `window` is user-facing: visible, not a tool or no-activate
/// window, not cloaked, and with a non-empty rectangle. This mirrors the
/// filter in `enum_window` (routine discovery), with a failed rectangle
/// query treated as not user-facing.
fn is_user_facing_window(window: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(window).as_bool() {
            return false;
        }
        let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        if style & WS_EX_TOOLWINDOW.0 != 0 || style & WS_EX_NOACTIVATE.0 != 0 {
            return false;
        }
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
        {
            return false;
        }
        let mut rect = RECT::default();
        GetWindowRect(window, &mut rect).is_ok()
            && rect.right - rect.left > 0
            && rect.bottom - rect.top > 0
    }
}

/// Read a window title with `GetWindowTextW` into a fixed stack buffer.
/// This API copies the title without messaging the owning window, so an
/// unresponsive window cannot hang the caller.
fn read_window_title(window: HWND) -> Option<String> {
    let mut buffer = [0u16; TITLE_BUFFER_LEN];
    let written = unsafe { GetWindowTextW(window, &mut buffer) };
    if written <= 0 {
        return None;
    }
    let len = (written as usize).min(buffer.len());
    decode_window_title(&buffer[..len])
}

/// Decode a bounded UTF-16 title buffer, lossily and panic-free.
///
/// Pure helper: takes the units up to the first NUL (a title is truncated
/// there), drops a trailing lone high surrogate left behind when a buffer
/// limit cuts a surrogate pair in half, lossily decodes, trims whitespace,
/// and returns `None` when nothing remains.
fn decode_window_title(buffer: &[u16]) -> Option<String> {
    let end = buffer.iter().position(|unit| *unit == 0).unwrap_or(buffer.len());
    let mut units = &buffer[..end];
    if let Some(&last) = units.last() {
        if (0xD800..=0xDBFF).contains(&last) {
            units = &units[..units.len() - 1];
        }
    }
    let decoded = String::from_utf16_lossy(units);
    let trimmed = decoded.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

struct TitleSearch {
    target_pid: u32,
    inspected: usize,
    title: Option<String>,
}

unsafe extern "system" fn enum_title_window(window: HWND, lparam: LPARAM) -> BOOL {
    let search = unsafe { &mut *(lparam.0 as *mut TitleSearch) };
    if search.title.is_some() || search.inspected >= MAX_TITLE_SEARCH_WINDOWS {
        return BOOL(0);
    }
    search.inspected += 1;
    unsafe {
        if !is_user_facing_window(window) {
            return TRUE;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(window, Some(&mut pid));
        if pid != search.target_pid {
            return TRUE;
        }
        if let Some(title) = read_window_title(window) {
            search.title = Some(title);
            return BOOL(0);
        }
    }
    TRUE
}

unsafe extern "system" fn enum_window(window: HWND, lparam: LPARAM) -> BOOL {
    let collector = unsafe { &mut *(lparam.0 as *mut Collector) };
    if collector.truncated {
        return TRUE;
    }
    unsafe {
        if !IsWindowVisible(window).as_bool() {
            return TRUE;
        }
        let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        if style & WS_EX_TOOLWINDOW.0 != 0 || style & WS_EX_NOACTIVATE.0 != 0 {
            return TRUE;
        }
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
        {
            return TRUE;
        }
        let mut rect = RECT::default();
        if GetWindowRect(window, &mut rect).is_ok()
            && (rect.right - rect.left <= 0 || rect.bottom - rect.top <= 0)
        {
            return TRUE;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(window, Some(&mut pid));
        if pid <= 4 {
            return TRUE;
        }
        collector.visible = collector.visible.saturating_add(1);
        if collector.pids.len() >= MAX_WINDOW_OWNERS && !collector.pids.contains(&pid) {
            collector.truncated = true;
            return TRUE;
        }
        collector.pids.insert(pid);
    }
    TRUE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampling_is_bounded_and_does_not_fail_without_a_desktop() {
        // In a non-interactive session there may be zero windows; that is a
        // valid observation, not an error.
        let sample = visible_window_owners();
        assert!(sample.owner_pids.len() <= MAX_WINDOW_OWNERS);
        assert!(sample.visible_windows < 100_000);
        assert!(sample.errors <= 1);
    }

    fn utf16(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    #[test]
    fn decode_window_title_handles_ascii_and_unicode() {
        assert_eq!(
            decode_window_title(&utf16("Hello")).as_deref(),
            Some("Hello")
        );
        assert_eq!(
            decode_window_title(&utf16("Café — 😀 window")).as_deref(),
            Some("Café — 😀 window")
        );
        // Surrounding whitespace is trimmed.
        assert_eq!(
            decode_window_title(&utf16("  Hello  ")).as_deref(),
            Some("Hello")
        );
    }

    #[test]
    fn decode_window_title_rejects_empty_and_whitespace_only() {
        assert_eq!(decode_window_title(&[]), None);
        assert_eq!(decode_window_title(&[0, 0, 0]), None);
        assert_eq!(decode_window_title(&utf16("")), None);
        assert_eq!(decode_window_title(&utf16("   \t  ")), None);
    }

    #[test]
    fn decode_window_title_truncates_at_embedded_nul() {
        let mut buffer = utf16("Hello");
        buffer.extend(utf16("World"));
        assert_eq!(decode_window_title(&buffer).as_deref(), Some("Hello"));
    }

    #[test]
    fn decode_window_title_handles_exact_buffer_limit() {
        // GetWindowTextW with a 512-unit buffer copies at most 511 units
        // plus the terminating NUL at index 511.
        let mut buffer = [0u16; TITLE_BUFFER_LEN];
        for unit in &mut buffer[..TITLE_BUFFER_LEN - 1] {
            *unit = u16::from(b'A');
        }
        let decoded = decode_window_title(&buffer).expect("full buffer decodes");
        assert_eq!(decoded.len(), TITLE_BUFFER_LEN - 1);
        assert!(decoded.bytes().all(|byte| byte == b'A'));
    }

    #[test]
    fn decode_window_title_handles_unpaired_trailing_high_surrogate() {
        // A surrogate pair cut by the buffer limit leaves a lone high
        // surrogate (0xD83D) as the last unit; it is dropped, not panicked
        // on, and no replacement character is emitted for it.
        let mut buffer = utf16("A");
        buffer.pop(); // drop NUL terminator
        buffer.push(0xD83D);
        buffer.push(0);
        assert_eq!(decode_window_title(&buffer).as_deref(), Some("A"));

        // Same edge at the exact buffer boundary: high surrogate at
        // index 510, NUL terminator at index 511.
        let mut full = [0u16; TITLE_BUFFER_LEN];
        for unit in &mut full[..TITLE_BUFFER_LEN - 2] {
            *unit = u16::from(b'A');
        }
        full[TITLE_BUFFER_LEN - 2] = 0xD83D;
        let decoded = decode_window_title(&full).expect("truncated pair decodes");
        assert_eq!(decoded.len(), TITLE_BUFFER_LEN - 2);
        assert!(!decoded.contains('\u{FFFD}'));
    }

    #[test]
    fn capture_window_title_for_pid_rejects_system_pids() {
        assert_eq!(capture_window_title_for_pid(0), None);
        assert_eq!(capture_window_title_for_pid(4), None);
        assert_eq!(capture_window_title_for_pid(u32::MAX), None);
    }

    #[test]
    fn capture_window_title_for_pid_is_safe_for_own_process() {
        // The test harness owns no top-level window (and in a headless
        // session there may be no desktop at all); either way the call
        // must return without panicking, and any title it does find must
        // be non-empty after trimming.
        if let Some(title) = capture_window_title_for_pid(std::process::id()) {
            assert!(!title.trim().is_empty());
        }
    }
}
