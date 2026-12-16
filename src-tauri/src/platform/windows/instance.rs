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

use crate::lifecycle::{PublisherLease, PublisherLeaseOutcome};
use crate::state::AppState;

const MUTEX_NAME: windows::core::PCWSTR = w!("Local\\SIGNAL.V21Preview.Instance.v1");
const EVENT_NAME: windows::core::PCWSTR = w!("Local\\SIGNAL.V21Preview.Show.v1");
const PUBLISHER_LEASE_MUTEX_NAME: windows::core::PCWSTR = w!("Local\\SIGNAL.Publisher.Lease.v1");

pub enum Claim {
    Primary(PrimaryGuard),
    Secondary,
}

/// Text form of the instance namespace, used by the isolation report and tests.
///
/// Transition-safety note (2.1 de-preview): these kernel-object names are
/// deliberately NOT renamed along with the product branding. A renamed
/// mutex/event would let a 2.1 process run beside a still-running preview
/// build as a second "primary" instead of signaling it to show its window.
/// Keeping the names stable makes mixed-version launches deterministic.
/// The same reasoning protects the publisher lease name below; the tray
/// id is likewise kept for the same reason.
pub const MUTEX_NAME_TEXT: &str = "Local\\SIGNAL.V21Preview.Instance.v1";
pub const EVENT_NAME_TEXT: &str = "Local\\SIGNAL.V21Preview.Show.v1";
/// Cross-version publisher lease namespace. Deliberately distinct from
/// both the V1 instance names and the V21 preview instance names above:
/// the lease arbitrates live ownership, the instance mutex arbitrates
/// "show the existing window". Adopting builds (V2.1+) claim it; frozen
/// V1 cannot, so V1 coexistence is detected separately in `lifecycle`.
pub const PUBLISHER_LEASE_MUTEX_NAME_TEXT: &str = "Local\\SIGNAL.Publisher.Lease.v1";
pub const TRAY_ID: &str = "signal-v21-preview-tray";

/// Windows adapter for the cross-version publisher lease. The kernel
/// object is released automatically when the holding process exits or
/// crashes, so a stale lease can never outlive its owner.
#[derive(Default)]
pub struct WindowsPublisherLease;

pub struct PublisherLeaseGuard {
    handle: usize,
}

unsafe impl Send for PublisherLeaseGuard {}
unsafe impl Sync for PublisherLeaseGuard {}

impl Drop for PublisherLeaseGuard {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe {
                let _ = CloseHandle(HANDLE(self.handle as *mut _));
            }
            self.handle = 0;
        }
    }
}

impl PublisherLease for WindowsPublisherLease {
    type Guard = PublisherLeaseGuard;

    fn try_acquire(&mut self) -> PublisherLeaseOutcome<Self::Guard> {
        unsafe {
            let Ok(mutex) = CreateMutexW(None, false, PUBLISHER_LEASE_MUTEX_NAME) else {
                return PublisherLeaseOutcome::HeldByOther;
            };
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(mutex);
                return PublisherLeaseOutcome::HeldByOther;
            }
            PublisherLeaseOutcome::Acquired(PublisherLeaseGuard {
                handle: mutex.0 as usize,
            })
        }
    }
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
                    state.handle_window(crate::lifecycle::WindowIntent::Restore);
                }
            })
            .ok();
    }
}

#[cfg(test)]
mod tests {
    use super::{
        WindowsPublisherLease, EVENT_NAME_TEXT, MUTEX_NAME_TEXT, PUBLISHER_LEASE_MUTEX_NAME_TEXT,
        TRAY_ID,
    };
    use crate::lifecycle::{PublisherLease, PublisherLeaseOutcome};

    /// Static isolation proof: the V2 singleton and show-event namespaces must
    /// never collide with the V1 names. Runtime claim behavior (Primary then
    /// Secondary) remains an owner-checkable native behavior because a second
    /// claim depends on the host's live kernel objects.
    #[test]
    fn instance_namespace_is_v21_specific() {
        assert_eq!(MUTEX_NAME_TEXT, "Local\\SIGNAL.V21Preview.Instance.v1");
        assert_eq!(EVENT_NAME_TEXT, "Local\\SIGNAL.V21Preview.Show.v1");
        assert_ne!(MUTEX_NAME_TEXT, EVENT_NAME_TEXT);
        assert!(!MUTEX_NAME_TEXT.contains("SIGNAL.Instance.v1"));
        assert!(!EVENT_NAME_TEXT.contains("SIGNAL.Show.v1"));
        assert_eq!(TRAY_ID, "signal-v21-preview-tray");
    }

    #[test]
    fn publisher_lease_namespace_never_collides_with_instance_names() {
        assert_eq!(
            PUBLISHER_LEASE_MUTEX_NAME_TEXT,
            "Local\\SIGNAL.Publisher.Lease.v1"
        );
        for other in [
            MUTEX_NAME_TEXT,
            EVENT_NAME_TEXT,
            "Local\\SIGNAL.Instance.v1",
            "Local\\SIGNAL.Show.v1",
        ] {
            assert_ne!(PUBLISHER_LEASE_MUTEX_NAME_TEXT, other);
        }
        assert!(!PUBLISHER_LEASE_MUTEX_NAME_TEXT.contains("Instance"));
        assert!(!PUBLISHER_LEASE_MUTEX_NAME_TEXT.contains("Show"));
    }

    /// Contention + fresh acquisition after release in one sequential
    /// test (the named mutex is per-session; no other test uses it).
    /// A crashed/exited holder releases the kernel object the same way
    /// `Drop` does here, so reacquire-after-drop proves crash safety.
    #[test]
    fn publisher_lease_acquires_contends_and_reacquires_after_drop() {
        let mut first = WindowsPublisherLease;
        let guard = match first.try_acquire() {
            PublisherLeaseOutcome::Acquired(guard) => guard,
            PublisherLeaseOutcome::HeldByOther => {
                panic!("first publisher lease acquisition must succeed")
            }
        };

        let mut contender = WindowsPublisherLease;
        assert!(matches!(
            contender.try_acquire(),
            PublisherLeaseOutcome::HeldByOther
        ));

        drop(guard);
        let _reacquired = match contender.try_acquire() {
            PublisherLeaseOutcome::Acquired(guard) => guard,
            PublisherLeaseOutcome::HeldByOther => {
                panic!("lease must be reacquirable after the holder drops it")
            }
        };
    }
}
