//! Single-instance guard plus a show-window signal for the second launch.

use std::sync::Arc;

use tauri::{AppHandle, Manager};
use windows::core::w;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject, INFINITE,
};

use crate::state::AppState;

const MUTEX_NAME: windows::core::PCWSTR = w!("Local\\SIGNAL.Instance.v1");
const EVENT_NAME: windows::core::PCWSTR = w!("Local\\SIGNAL.Show.v1");

pub enum Claim {
    Primary(PrimaryGuard),
    Secondary,
}

pub struct PrimaryGuard {
    event: usize,
    // The mutex handle intentionally lives for the process lifetime.
    _mutex: usize,
}

unsafe impl Send for PrimaryGuard {}
unsafe impl Sync for PrimaryGuard {}

pub fn claim() -> Claim {
    unsafe {
        let event = match CreateEventW(None, false, false, EVENT_NAME) {
            Ok(handle) => handle,
            Err(_) => return Claim::Secondary,
        };
        let mutex = match CreateMutexW(None, false, MUTEX_NAME) {
            Ok(handle) => handle,
            Err(_) => {
                let _ = CloseHandle(event);
                return Claim::Secondary;
            }
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
            let _ = CloseHandle(mutex);
            return Claim::Secondary;
        }
        Claim::Primary(PrimaryGuard {
            event: event.0 as usize,
            _mutex: mutex.0 as usize,
        })
    }
}

impl PrimaryGuard {
    pub fn start_waiter(self: &Arc<Self>, app: AppHandle) {
        let event = self.event;
        std::thread::Builder::new()
            .name("signal-instance".into())
            .spawn(move || unsafe {
                loop {
                    let result = WaitForSingleObject(HANDLE(event as *mut _), INFINITE);
                    if result != WAIT_OBJECT_0 {
                        break;
                    }
                    let state = app.state::<Arc<AppState>>();
                    state.show_window();
                }
            })
            .ok();
    }
}
