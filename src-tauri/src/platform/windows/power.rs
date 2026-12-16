//! Windows sleep/resume and session-end listener.
//!
//! A dedicated thread owns a hidden top-level window that is never shown.
//! Top-level windows receive the `WM_POWERBROADCAST` and session-end
//! broadcasts, which a message-only window is not guaranteed to. The window
//! procedure only translates raw messages into the platform-neutral
//! `lifecycle::PowerEvent`s; every decision (deduplication, phases) lives in
//! `PowerPhase` and is unit-tested without Win32.

use std::sync::{Arc, Mutex, OnceLock};

use tauri::AppHandle;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, PostQuitMessage,
    RegisterClassW, TranslateMessage, MSG, WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW,
};

use crate::lifecycle::{PowerAction, PowerEvent, PowerPhase};
use crate::state::{AppState, EngineMsg};

// Stable Win32 ABI values (winuser.h / winbase.h). Defined locally so no new
// `windows` feature gates are needed for two constants.
const WM_DESTROY: u32 = 0x0002;
const WM_QUERYENDSESSION: u32 = 0x0011;
const WM_ENDSESSION: u32 = 0x0016;
const WM_POWERBROADCAST: u32 = 0x0218;
const PBT_APMSUSPEND: usize = 0x0004;
const PBT_APMRESUMESUSPEND: usize = 0x000C;
const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;

static POWER_SINK: OnceLock<Arc<dyn Fn(PowerEvent) + Send + Sync>> = OnceLock::new();
static POWER_INSTALLED: OnceLock<()> = OnceLock::new();

/// Starts the listener thread exactly once. Returns `false` only when called
/// again after a previous install (the first listener keeps serving).
/// Window-creation failure inside the thread is logged by the thread itself;
/// the caller treats install as best-effort because the monitor's gap
/// detection remains as a fallback.
pub fn install(app: AppHandle, state: Arc<AppState>) -> bool {
    if POWER_INSTALLED.get().is_some() {
        return false;
    }
    POWER_INSTALLED.get_or_init(|| {
        let phase = Arc::new(Mutex::new(PowerPhase::Awake));
        let sink: Arc<dyn Fn(PowerEvent) + Send + Sync> = {
            let phase = phase.clone();
            let state = state.clone();
            let app = app.clone();
            Arc::new(move |event| {
                let action = {
                    let mut phase = phase.lock().unwrap_or_else(|e| e.into_inner());
                    phase.transition(event)
                };
                match action {
                    Some(PowerAction::NoteSuspend) => {
                        state.send_engine(EngineMsg::Suspended);
                        state.log(
                            signal_core::config::LogLevel::Info,
                            "power",
                            "system suspending; publication ticks paused until resume",
                        );
                    }
                    Some(PowerAction::ReconnectAfterResume) => {
                        // Advance the discovery generation first so any
                        // snapshot taken across the sleep is treated as a
                        // resume by the engine cursor, then reset the
                        // publisher connection past stale backoff timers.
                        state.begin_discovery_resume();
                        state.send_engine(EngineMsg::PowerResume);
                        state.log(
                            signal_core::config::LogLevel::Info,
                            "power",
                            "resumed from sleep; reconnecting Discord IPC",
                        );
                    }
                    Some(PowerAction::BeginCleanShutdown) => {
                        state.log(
                            signal_core::config::LogLevel::Info,
                            "power",
                            "Windows session ending; clearing SIGNAL presence and shutting down",
                        );
                        crate::tray::request_quit(&app);
                    }
                    None => {}
                }
            })
        };
        let _ = POWER_SINK.set(sink);
        let thread_state = state.clone();
        std::thread::Builder::new()
            .name("signal-power".into())
            .spawn(move || unsafe { run_listener(thread_state) })
            .ok();
    });
    true
}

unsafe fn run_listener(state: Arc<AppState>) {
    let class_name = w!("SIGNAL.V21Preview.PowerListener.v1");
    let window_class = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        lpszClassName: class_name,
        ..Default::default()
    };
    let _ = RegisterClassW(&window_class);
    // Never shown: no SW_SHOWWINDOW is ever sent, so this window has no
    // taskbar button and no visible surface, but as a top-level window it
    // still receives power and session-end broadcasts.
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        class_name,
        w!("SIGNAL Power Listener"),
        WINDOW_STYLE(0),
        0,
        0,
        0,
        0,
        None,
        None,
        None,
        None,
    );
    let Ok(_hwnd) = hwnd else {
        state.log(
            signal_core::config::LogLevel::Warn,
            "power",
            "sleep/resume listener window could not be created; monitor gap detection remains",
        );
        return;
    };
    let mut message = MSG::default();
    loop {
        let result = GetMessageW(&mut message, None, 0, 0);
        if result.0 <= 0 {
            break;
        }
        let _ = TranslateMessage(&message);
        DispatchMessageW(&message);
    }
}

fn dispatch(event: PowerEvent) {
    if let Some(sink) = POWER_SINK.get() {
        sink(event);
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_POWERBROADCAST => {
            let event = match wparam.0 {
                PBT_APMSUSPEND => Some(PowerEvent::Suspend),
                PBT_APMRESUMESUSPEND => Some(PowerEvent::ResumeSuspend),
                PBT_APMRESUMEAUTOMATIC => Some(PowerEvent::ResumeAutomatic),
                _ => None,
            };
            if let Some(event) = event {
                dispatch(event);
            }
            // TRUE: handled. SIGNAL never vetoes a suspend or resume.
            LRESULT(1)
        }
        WM_QUERYENDSESSION => {
            // Allow the session to end (TRUE) and start the clean shutdown
            // path: request_quit only spawns the bounded shutdown thread, so
            // this reply never blocks on engine teardown. If another
            // application vetoes the session afterwards, SIGNAL has already
            // begun its orderly exit with presence cleared — safe, if abrupt.
            dispatch(PowerEvent::QueryEndSession);
            LRESULT(1)
        }
        WM_ENDSESSION => {
            dispatch(PowerEvent::EndSession {
                accepted: wparam.0 != 0,
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
