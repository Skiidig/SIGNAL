//! Foreground-window and idle tracking. An out-of-context WinEvent hook updates
//! an atomic PID; the monitor also samples directly as a bounded fallback.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, TranslateMessage,
    EVENT_SYSTEM_FOREGROUND, MSG, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};

static FOREGROUND_PID: AtomicU32 = AtomicU32::new(0);
static HOOK_STARTED: OnceLock<()> = OnceLock::new();

pub fn install() {
    HOOK_STARTED.get_or_init(|| {
        std::thread::Builder::new()
            .name("signal-foreground".into())
            .spawn(|| unsafe {
                let hook = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    None,
                    Some(win_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                if hook.is_invalid() {
                    return;
                }
                let mut message = MSG::default();
                loop {
                    let result = GetMessageW(&mut message, None, 0, 0);
                    if result.0 <= 0 {
                        break;
                    }
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                let _ = UnhookWinEvent(hook);
            })
            .ok();
    });
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if event == EVENT_SYSTEM_FOREGROUND && !hwnd.is_invalid() {
        let mut pid = 0u32;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != 0 {
            FOREGROUND_PID.store(pid, Ordering::Relaxed);
        }
    }
}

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
            FOREGROUND_PID.store(pid, Ordering::Relaxed);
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
            let ticks = GetTickCount64();
            let last = info.dwTime as u64;
            ticks.saturating_sub(last)
        } else {
            0
        }
    }
}

// Keep LPARAM referenced for older windows crate builds where the message
// signature changes.
#[allow(dead_code)]
fn _keep(_: LPARAM) {}
