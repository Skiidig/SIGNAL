pub mod catalog;
pub mod foreground;
pub mod icons;
pub mod idle;
pub mod instance;
pub mod pipe;
pub mod power;
pub mod process;
pub mod shell;
pub mod startup;
pub mod window_enum;

/// The shell image/icon APIs are not reliable when called concurrently from
/// several worker threads in one process. Serialize the narrow shell sections;
/// the lock is never held across an HTTP/IPC call or user interaction.
pub(crate) static SHELL_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Native tests that open Win32 handles share one process-wide counter. Serialize
/// them so a leak assertion cannot observe another test's in-flight handle.
#[cfg(test)]
pub(crate) static NATIVE_TEST_HANDLE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
