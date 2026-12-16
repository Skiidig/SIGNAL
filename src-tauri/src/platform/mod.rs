//! Windows-specific implementation. All native APIs live here; core logic is
//! platform-neutral and tested without them.

#[cfg(windows)]
pub mod windows;

#[cfg(windows)]
pub use windows::{
    catalog, foreground, icons, instance, pipe, power, process, shell, startup, window_enum,
};

#[cfg(not(windows))]
compile_error!("SIGNAL currently targets Windows only");
