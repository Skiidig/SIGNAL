//! Narrow shell integration. Only fixed, reviewed targets are opened.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::{w, PCWSTR};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub fn open_release(url: &str) -> Result<(), String> {
    if !signal_core::update::is_trusted_release_url(url) {
        return Err("Refusing to open an unapproved release URL.".to_string());
    }
    open(&url_to_wide(url))
}

pub fn open_discord_portal() -> Result<(), String> {
    let url = "https://discord.com/developers/applications";
    if !url.starts_with("https://discord.com/developers/") {
        return Err("refusing to open an unapproved URL".to_string());
    }
    open(&url_to_wide(url))
}

pub fn open_path(path: &Path) -> Result<(), String> {
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    open(&wide)
}

fn open(wide: &[u16]) -> Result<(), String> {
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err("Windows could not open the requested item".to_string())
    }
}

fn url_to_wide(url: &str) -> Vec<u16> {
    url.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_untrusted_release_urls_before_opening_the_default_browser() {
        for bad in [
            "https://evil.example/releases/tag/v2.5.0",
            "http://github.com/Skiidig/SIGNAL/releases/tag/v2.5.0",
            "https://github.com/Skiidig/SIGNAL/releases/",
            "https://github.com/OtherUser/SIGNAL/releases/tag/v2.5.0",
            "javascript:alert(1)",
        ] {
            assert!(open_release(bad).is_err(), "expected rejection for {bad}");
        }
    }
}
