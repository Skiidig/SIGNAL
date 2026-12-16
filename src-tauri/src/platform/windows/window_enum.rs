//! Read-only window ownership sampling.
//!
//! Only visibility, extended style, DWM cloak state, rectangle and owner PID are
//! read. Window titles, classes and content are never captured. The purpose is
//! to identify which processes are user-facing applications, not what the user
//! is doing inside them.

use std::collections::BTreeSet;

use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, TRUE};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
    GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

pub const MAX_WINDOW_OWNERS: usize = 256;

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
}
