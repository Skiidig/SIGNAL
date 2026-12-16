//! System idle-time probe for optional Smart AFK detection.
//!
//! A single non-blocking `GetLastInputInfo` query per snapshot. The trait
//! exists so the engine gate can be unit-tested with a fixed source
//! instead of depending on the host's real input state.

use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

/// Source of the user's current system idle duration, in whole seconds.
/// `None` means the measurement is unavailable; callers must treat that
/// as "not idle" (fail open toward normal publication).
pub trait SystemIdleSource: Send + Sync {
    fn idle_seconds(&self) -> Option<u64>;
}

/// Live Windows implementation backed by `GetLastInputInfo`.
pub struct WindowsSystemIdle;

impl SystemIdleSource for WindowsSystemIdle {
    fn idle_seconds(&self) -> Option<u64> {
        // SAFETY: `info` is a valid, correctly sized LASTINPUTINFO that
        // lives for the duration of the call.
        unsafe {
            let mut info = LASTINPUTINFO {
                cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
                dwTime: 0,
            };
            if GetLastInputInfo(&mut info).as_bool() {
                // `dwTime` and `GetTickCount` share the same 32-bit tick
                // domain (milliseconds since boot, wrapping every ~49.7
                // days). Truncating the 64-bit tick count to its low 32
                // bits keeps both operands in that domain, so the
                // wrapping subtraction stays correct across the wrap --
                // unlike subtracting a 32-bit tick from a raw 64-bit one.
                let now32 = GetTickCount64() as u32;
                Some(idle_ms_wrapping(now32, info.dwTime) / 1_000)
            } else {
                None
            }
        }
    }
}

/// Elapsed milliseconds between two 32-bit tick values, wrap-correct.
fn idle_ms_wrapping(now32: u32, last_input32: u32) -> u64 {
    u64::from(now32.wrapping_sub(last_input32))
}

#[cfg(test)]
pub struct FixedIdleSource(pub Option<u64>);

#[cfg(test)]
impl SystemIdleSource for FixedIdleSource {
    fn idle_seconds(&self) -> Option<u64> {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_ms_wrapping_handles_the_49_day_boundary() {
        assert_eq!(idle_ms_wrapping(1_000, 1_000), 0);
        assert_eq!(idle_ms_wrapping(2_500, 1_000), 1_500);
        // Now just after the wrap, last input just before it.
        assert_eq!(idle_ms_wrapping(500, u32::MAX - 499), 1_000);
        assert_eq!(idle_ms_wrapping(0, u32::MAX), 1);
    }

    #[test]
    fn fixed_source_returns_the_programmed_reading() {
        assert_eq!(FixedIdleSource(Some(42)).idle_seconds(), Some(42));
        assert_eq!(FixedIdleSource(None).idle_seconds(), None);
    }

    #[test]
    fn windows_probe_answers_on_this_host() {
        // Read-only sanity check: the API succeeds in a normal session
        // and yields a plausible (non-absurd) idle duration.
        let secs = WindowsSystemIdle.idle_seconds();
        assert!(secs.is_some(), "GetLastInputInfo must succeed in-session");
        assert!(secs.unwrap() < 7 * 24 * 60 * 60);
    }
}
