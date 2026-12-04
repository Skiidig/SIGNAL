//! Explicit, user-controlled startup registration (HKCU Run key).
//! SIGNAL never enables this automatically and never touches other values.

use std::os::windows::ffi::OsStrExt;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteKeyValueW, RegGetValueW, RegOpenKeyExW, RegSetKeyValueW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_SZ,
};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE_NAME: PCWSTR = w!("SIGNAL");

pub fn is_registered() -> bool {
    unsafe {
        let mut size = 0u32;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            VALUE_NAME,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        );
        status == ERROR_SUCCESS && size > 0
    }
}

pub fn apply(enabled: bool) -> Result<(), String> {
    if enabled {
        let exe = std::env::current_exe().map_err(|_| "could not locate SIGNAL".to_string())?;
        let command = format!("\"{}\"", exe.display());
        let value: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let mut key = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_SET_VALUE, &mut key)
                != ERROR_SUCCESS
            {
                return Err("could not open the startup registry key".to_string());
            }
            let result = RegSetKeyValueW(
                key,
                None,
                VALUE_NAME,
                REG_SZ.0,
                Some(value.as_ptr() as *const core::ffi::c_void),
                (value.len() * 2) as u32,
            );
            let _ = RegCloseKey(key);
            if result != ERROR_SUCCESS {
                return Err("could not update the startup registry value".to_string());
            }
        }
        Ok(())
    } else {
        unsafe {
            let mut key = HKEY::default();
            let open = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                None,
                KEY_SET_VALUE | KEY_QUERY_VALUE,
                &mut key,
            );
            if open != ERROR_SUCCESS {
                return Ok(());
            }
            let result = RegDeleteKeyValueW(key, None, VALUE_NAME);
            let _ = RegCloseKey(key);
            if result != ERROR_SUCCESS && result != ERROR_FILE_NOT_FOUND {
                return Err("could not remove the startup registry value".to_string());
            }
        }
        Ok(())
    }
}

#[allow(dead_code)]
fn _keep_os_str() {
    let _ = std::ffi::OsStr::new("x").encode_wide().count();
}
