//! Foreground-window and idle tracking via direct sampling of the current
//! foreground window and last-input tick.

use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

pub fn current_pid() -> Option<u32> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            // The desktop, Task View or a secure surface has no foreground
            // window. Do not keep attributing a previous app to this state.
            return None;
        }
        let mut pid = 0u32;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != 0 {
            Some(pid)
        } else {
            None
        }
    }
}

pub fn idle_ms() -> u64 {
    unsafe {
        let mut info = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if GetLastInputInfo(&mut info).as_bool() {
            // `dwTime` and `GetTickCount` share the same 32-bit tick
            // domain (wrapping every ~49.7 days). Truncate the 64-bit tick
            // count to its low 32 bits so the wrapping subtraction stays
            // correct across the wrap.
            idle_ms_wrapping(GetTickCount64() as u32, info.dwTime)
        } else {
            0
        }
    }
}

/// Elapsed milliseconds between two 32-bit tick values, wrap-correct.
fn idle_ms_wrapping(now32: u32, last_input32: u32) -> u64 {
    u64::from(now32.wrapping_sub(last_input32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_ms_wrapping_handles_normal_elapsed_time_and_zero() {
        assert_eq!(idle_ms_wrapping(1_000, 1_000), 0);
        assert_eq!(idle_ms_wrapping(2_500, 1_000), 1_500);
    }

    #[test]
    fn idle_ms_wrapping_handles_the_49_day_boundary() {
        // Now just after the wrap, last input just before it.
        assert_eq!(idle_ms_wrapping(500, u32::MAX - 499), 1_000);
        assert_eq!(idle_ms_wrapping(0, u32::MAX), 1);
    }
}
