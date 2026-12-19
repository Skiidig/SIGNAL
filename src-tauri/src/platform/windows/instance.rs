//! Single-instance guard plus a show-window signal for the second launch.

use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Manager};
use windows::core::{w, PCWSTR};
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

/// A per-process unique mutex name for tests: contention tests must pass
/// even while a real SIGNAL instance holds the production lease, so they
/// never run against `PUBLISHER_LEASE_MUTEX_NAME_TEXT` (and never need
/// `--skip` for that reason).
#[cfg(test)]
pub(crate) fn unique_test_publisher_lease_name() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!(
        "Local\\SIGNAL.Publisher.Lease.Test.{pid}.{nanos}-{sequence}",
        pid = std::process::id()
    )
}

/// Tries to acquire the named mutex. The kernel copies the name at
/// creation, so the wide source string only needs to live for the call.
/// Production always passes `PUBLISHER_LEASE_MUTEX_NAME_TEXT`; tests pass
/// an isolated per-process unique name so they never contend with a real
/// running SIGNAL instance holding the production lease.
pub fn try_acquire_named(name: &str) -> PublisherLeaseOutcome<PublisherLeaseGuard> {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let Ok(mutex) = CreateMutexW(None, false, PCWSTR(wide.as_ptr())) else {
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

impl PublisherLease for WindowsPublisherLease {
    type Guard = PublisherLeaseGuard;

    fn try_acquire(&mut self) -> PublisherLeaseOutcome<Self::Guard> {
        try_acquire_named(PUBLISHER_LEASE_MUTEX_NAME_TEXT)
    }
}

/// Process-lifetime holder for the publisher lease guard. The guard is
/// acquired at startup when uncontended; when another instance held the
/// lease at startup, the slot stays empty so `enable_live_session` can
/// retry acquisition later and go live once the other instance exits.
/// Tests construct slots with an isolated mutex name.
pub struct PublisherLeaseSlot {
    name: String,
    guard: Mutex<Option<PublisherLeaseGuard>>,
}

impl PublisherLeaseSlot {
    pub fn new(guard: Option<PublisherLeaseGuard>) -> Self {
        Self::with_name(PUBLISHER_LEASE_MUTEX_NAME_TEXT, guard)
    }

    pub fn with_name(name: &str, guard: Option<PublisherLeaseGuard>) -> Self {
        Self {
            name: name.to_string(),
            guard: Mutex::new(guard),
        }
    }

    /// Adopts a startup-acquired guard. No-op when a guard is already held.
    pub fn adopt(&self, guard: PublisherLeaseGuard) {
        let mut slot = self.guard.lock().unwrap_or_else(|error| error.into_inner());
        if slot.is_none() {
            *slot = Some(guard);
        }
    }

    /// Attempts acquisition when empty. Returns whether the lease is held
    /// afterwards; a held lease keeps its existing guard for the process
    /// lifetime.
    pub fn try_acquire(&self) -> bool {
        {
            let slot = self.guard.lock().unwrap_or_else(|error| error.into_inner());
            if slot.is_some() {
                return true;
            }
        }
        match try_acquire_named(&self.name) {
            PublisherLeaseOutcome::Acquired(guard) => {
                let mut slot = self.guard.lock().unwrap_or_else(|error| error.into_inner());
                if slot.is_some() {
                    // Lost a race with a concurrent adopter; drop the
                    // duplicate handle (closing it releases only ours).
                    return true;
                }
                *slot = Some(guard);
                true
            }
            PublisherLeaseOutcome::HeldByOther => false,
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
        try_acquire_named, unique_test_publisher_lease_name, PublisherLeaseSlot, EVENT_NAME_TEXT,
        MUTEX_NAME_TEXT, PUBLISHER_LEASE_MUTEX_NAME_TEXT, TRAY_ID,
    };
    use crate::lifecycle::PublisherLeaseOutcome;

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
    /// test on an isolated per-PID unique mutex name. A crashed/exited
    /// holder releases the kernel object the same way `Drop` does here,
    /// so reacquire-after-drop proves crash safety. The production lease
    /// name is never touched, so this passes while a real SIGNAL instance
    /// is running locally with zero skipped tests.
    #[test]
    fn publisher_lease_acquires_contends_and_reacquires_after_drop() {
        let name = unique_test_publisher_lease_name();
        assert_ne!(name, PUBLISHER_LEASE_MUTEX_NAME_TEXT);
        let guard = match try_acquire_named(&name) {
            PublisherLeaseOutcome::Acquired(guard) => guard,
            PublisherLeaseOutcome::HeldByOther => {
                panic!("first publisher lease acquisition must succeed")
            }
        };

        assert!(matches!(
            try_acquire_named(&name),
            PublisherLeaseOutcome::HeldByOther
        ));

        drop(guard);
        let _reacquired = match try_acquire_named(&name) {
            PublisherLeaseOutcome::Acquired(guard) => guard,
            PublisherLeaseOutcome::HeldByOther => {
                panic!("lease must be reacquirable after the holder drops it")
            }
        };
    }

    #[test]
    fn publisher_lease_slot_retry_acquires_once_the_holder_exits() {
        let name = unique_test_publisher_lease_name();
        let holder = match try_acquire_named(&name) {
            PublisherLeaseOutcome::Acquired(guard) => guard,
            PublisherLeaseOutcome::HeldByOther => panic!("holder acquisition must succeed"),
        };
        let slot = PublisherLeaseSlot::with_name(&name, None);
        assert!(!slot.try_acquire(), "contended slot must not acquire");

        drop(holder);
        assert!(
            slot.try_acquire(),
            "retry must acquire after the holder exits"
        );
        // A second retry is an idempotent no-op keeping the same guard.
        assert!(slot.try_acquire());
    }
}
