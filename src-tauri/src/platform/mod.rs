//! Windows-specific implementation. All native APIs live here; core logic is
//! platform-neutral and tested without them.

#[cfg(windows)]
pub mod windows;

#[cfg(windows)]
pub use windows::{foreground, instance, pipe, process, shell, startup};

#[cfg(not(windows))]
compile_error!("SIGNAL currently targets Windows only");
