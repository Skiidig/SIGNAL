#![allow(clippy::chunks_exact_to_as_chunks)]
//! Local application icons.
//!
//! Icons are for the SIGNAL window only. They are never uploaded, never used as
//! Discord artwork, and never interpreted as executable content. Extraction is
//! bound to a local fixed volume, rejects reparse points, caps the decoded bitmap
//! and PNG bytes, and caches by file identity with a hard memory budget.

use std::collections::{BTreeMap, VecDeque};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC,
};
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::WindowsProgramming::DRIVE_FIXED;
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL};

pub const ICON_SIZE: u32 = 32;
pub const MAX_ICON_BYTES: usize = 64 * 1024;
pub const MAX_CACHE_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_CACHE_ENTRIES: usize = 128;
const MAX_SOURCE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_EXTRACT_MS: u128 = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconPng {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileIdentity {
    length: u64,
    modified_nanos: u128,
}

#[derive(Clone)]
struct CacheEntry {
    identity: FileIdentity,
    icon: Option<IconPng>,
}

#[derive(Default)]
pub struct IconCache {
    entries: BTreeMap<String, CacheEntry>,
    order: VecDeque<String>,
    bytes: usize,
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
}

impl IconCache {
    /// Resolve an icon for a local executable path. `Ok(None)` means the file is
    /// valid but Windows produced no icon; `Err` means the path was rejected.
    pub fn icon_for(&mut self, path: &str) -> Result<Option<IconPng>, String> {
        let validated = validate_icon_source(path)?;
        let key = validated.to_string_lossy().to_ascii_lowercase();
        let identity = file_identity(&validated)?;
        if let Some(entry) = self.entries.get(&key) {
            if entry.identity == identity {
                let icon = entry.icon.clone();
                self.touch(&key);
                self.hits = self.hits.saturating_add(1);
                return Ok(icon);
            }
        }
        self.misses = self.misses.saturating_add(1);
        // SHGetFileInfoW does not accept the verbatim `\\?\` prefix produced by
        // canonicalize, so extract from the validated original path while using
        // the canonical identity for the cache.
        let icon = extract_png(Path::new(path)).unwrap_or(None);
        // A transient shell failure must not become a permanent blank icon.
        // Only successful extractions are cached; a missing icon is retried on
        // the next request.
        if let Some(icon) = icon {
            self.insert(
                key,
                CacheEntry {
                    identity,
                    icon: Some(icon.clone()),
                },
            );
            Ok(Some(icon))
        } else {
            Ok(None)
        }
    }

    fn touch(&mut self, key: &str) {
        self.order.retain(|existing| existing != key);
        self.order.push_back(key.to_string());
    }

    fn insert(&mut self, key: String, entry: CacheEntry) {
        if let Some(previous) = self.entries.remove(&key) {
            self.bytes = self
                .bytes
                .saturating_sub(previous.icon.as_ref().map(|i| i.bytes.len()).unwrap_or(0));
            self.order.retain(|existing| existing != &key);
        }
        self.bytes = self
            .bytes
            .saturating_add(entry.icon.as_ref().map(|i| i.bytes.len()).unwrap_or(0));
        self.entries.insert(key.clone(), entry);
        self.order.push_back(key);
        while (self.entries.len() > MAX_CACHE_ENTRIES || self.bytes > MAX_CACHE_BYTES)
            && !self.order.is_empty()
        {
            if let Some(oldest) = self.order.pop_front() {
                if let Some(removed) = self.entries.remove(&oldest) {
                    self.bytes = self
                        .bytes
                        .saturating_sub(removed.icon.as_ref().map(|i| i.bytes.len()).unwrap_or(0));
                    self.evictions = self.evictions.saturating_add(1);
                }
            }
        }
    }

    pub fn cached_bytes(&self) -> usize {
        self.bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

fn validate_icon_source(path: &str) -> Result<PathBuf, String> {
    if path.is_empty() || path.contains('\0') || path.len() > 1024 {
        return Err("icon path is not usable".into());
    }
    let candidate = Path::new(path);
    if !candidate.is_absolute() {
        return Err("icon path must be absolute".into());
    }
    if !path.to_ascii_lowercase().ends_with(".exe") {
        return Err("icons are extracted only from executables".into());
    }
    // Reject UNC before canonicalization: `canonicalize` would turn it into a
    // verbatim UNC path and the drive check below is not meaningful there.
    if path.starts_with("\\\\") {
        return Err("icon source must be on a local fixed volume".into());
    }
    // Reject a symlink/junction before canonicalization follows it. The
    // canonical target is checked again so a replaced link cannot race through.
    let source_meta =
        std::fs::symlink_metadata(candidate).map_err(|_| "icon source is unavailable")?;
    if source_meta.file_type().is_symlink() {
        return Err("icon source is a reparse point".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if source_meta.file_attributes() & 0x400 != 0 {
            return Err("icon source is a reparse point".into());
        }
    }
    let canonical = std::fs::canonicalize(candidate).map_err(|_| "icon source is unavailable")?;
    let metadata =
        std::fs::symlink_metadata(&canonical).map_err(|_| "icon source is unavailable")?;
    if metadata.file_type().is_symlink() {
        return Err("icon source is a reparse point".into());
    }
    if !metadata.is_file() {
        return Err("icon source is not a file".into());
    }
    if metadata.len() > MAX_SOURCE_BYTES {
        return Err("icon source is too large".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err("icon source is a reparse point".into());
        }
    }
    // GetDriveTypeW expects a drive root such as `C:\`. The canonical path on
    // Windows starts with `\\?\`, which the API does not accept.
    let bytes = path.as_bytes();
    if bytes.len() < 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return Err("icon source is not on a local fixed volume".into());
    }
    let drive = [bytes[0] as u16, b':' as u16, b'\\' as u16, 0];
    let drive_type = unsafe { GetDriveTypeW(PCWSTR(drive.as_ptr())) };
    if drive_type != DRIVE_FIXED {
        return Err("icon source is not on a local fixed volume".into());
    }
    Ok(canonical)
}

fn file_identity(path: &Path) -> Result<FileIdentity, String> {
    let metadata = std::fs::metadata(path).map_err(|_| "icon source is unavailable")?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    Ok(FileIdentity {
        length: metadata.len(),
        modified_nanos: modified,
    })
}

fn extract_png(path: &Path) -> Result<Option<IconPng>, String> {
    let started = Instant::now();
    // The shell icon API is most reliable on a thread with an initialized COM
    // apartment. A failed init is not fatal: the API often still works.
    let com = unsafe {
        let result = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        ComGuard(result.is_ok())
    };
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let icon = {
            let _shell = crate::platform::windows::SHELL_LOCK
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            let mut icon = shell_icon(&wide);
            for _ in 0..2 {
                if icon.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
                icon = shell_icon(&wide);
            }
            icon
        };
        let Some(icon) = icon else {
            return Ok(None);
        };
        let png = rasterize_icon(icon, ICON_SIZE);
        let _ = DestroyIcon(icon);
        let Some((rgba, width, height)) = png else {
            return Ok(None);
        };
        if started.elapsed() > Duration::from_millis(MAX_EXTRACT_MS as u64) {
            drop(com);
            return Err("icon extraction exceeded its time budget".into());
        }
        let encoded = encode_png(&rgba, width, height)?;
        drop(com);
        if encoded.len() > MAX_ICON_BYTES {
            return Ok(None);
        }
        Ok(Some(IconPng {
            bytes: encoded,
            width,
            height,
        }))
    }
}

struct ComGuard(bool);

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

unsafe fn shell_icon(wide: &[u16]) -> Option<windows::Win32::UI::WindowsAndMessaging::HICON> {
    let mut info = SHFILEINFOW::default();
    let result = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            Default::default(),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if result == 0 || info.hIcon.is_invalid() {
        None
    } else {
        Some(info.hIcon)
    }
}

/// Draw an HICON into a top-down 32-bit DIB and return straight RGBA.
unsafe fn rasterize_icon(
    icon: windows::Win32::UI::WindowsAndMessaging::HICON,
    size: u32,
) -> Option<(Vec<u8>, u32, u32)> {
    let header = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: size as i32,
        biHeight: -(size as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let info = BITMAPINFO {
        bmiHeader: header,
        ..Default::default()
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let bitmap =
        unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
    if bits.is_null() {
        let _ = unsafe { DeleteObject(bitmap.into()) };
        return None;
    }
    let dc: HDC = unsafe { CreateCompatibleDC(None) };
    if dc.is_invalid() {
        let _ = unsafe { DeleteObject(bitmap.into()) };
        return None;
    }
    let previous = unsafe { SelectObject(dc, bitmap.into()) };
    let drawn = unsafe { DrawIconEx(dc, 0, 0, icon, size as i32, size as i32, 0, None, DI_NORMAL) };
    let ok = drawn.is_ok();
    unsafe {
        SelectObject(dc, previous);
        let _ = DeleteDC(dc);
    }
    let mut rgba = if ok {
        let length = (size * size * 4) as usize;
        let source = unsafe { std::slice::from_raw_parts(bits as *const u8, length) };
        let mut rgba = vec![0u8; length];
        let mut any_alpha = false;
        for (target, source) in rgba.chunks_exact_mut(4).zip(source.chunks_exact(4)) {
            // DIB is BGRA; output is RGBA.
            target[0] = source[2];
            target[1] = source[1];
            target[2] = source[0];
            target[3] = source[3];
            any_alpha |= source[3] != 0;
        }
        // Legacy icons leave the alpha channel at zero. Recover transparency
        // from the color key rather than drawing an opaque black square.
        if !any_alpha {
            for pixel in rgba.chunks_exact_mut(4) {
                let visible = pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0;
                pixel[3] = if visible { 255 } else { 0 };
            }
        }
        rgba
    } else {
        Vec::new()
    };
    let _ = unsafe { DeleteObject(bitmap.into()) };
    if rgba.is_empty() {
        return None;
    }
    // A fully transparent result is not a usable icon.
    if !rgba.chunks_exact(4).any(|pixel| pixel[3] != 0) {
        return None;
    }
    Some((std::mem::take(&mut rgba), size, size))
}

fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut output, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().map_err(|_| "PNG encoding failed")?;
        writer
            .write_image_data(rgba)
            .map_err(|_| "PNG encoding failed")?;
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{LoadIconW, IDI_APPLICATION};

    #[test]
    fn rejects_relative_and_non_executable_paths() {
        let _handle = crate::platform::windows::NATIVE_TEST_HANDLE_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        assert!(validate_icon_source("notepad.exe").is_err());
        assert!(validate_icon_source(r"C:\Windows\System32\shell32.dll").is_err());
        assert!(validate_icon_source("").is_err());
    }

    #[test]
    fn rejects_symlinked_executable_before_canonicalize() {
        let _handle = crate::platform::windows::NATIVE_TEST_HANDLE_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!(
            "signal-icon-symlink-{}-{}",
            std::process::id(),
            crate::logging::now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("target.exe");
        std::fs::write(&target, b"MZ").unwrap();
        let link = dir.join("link.exe");
        if std::os::windows::fs::symlink_file(&target, &link).is_err() {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let error = validate_icon_source(link.to_str().unwrap()).unwrap_err();
        assert!(error.contains("reparse point"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extracts_a_png_for_a_local_executable() {
        let _handle = crate::platform::windows::NATIVE_TEST_HANDLE_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut cache = IconCache::default();
        let path = std::env::current_exe().unwrap();
        let icon = cache
            .icon_for(&path.to_string_lossy())
            .expect("test executable should be a valid icon source");
        if let Some(icon) = icon {
            assert_eq!(icon.width, ICON_SIZE);
            assert_eq!(icon.height, ICON_SIZE);
            assert!(icon.bytes.starts_with(&[0x89, b'P', b'N', b'G']));
            assert!(icon.bytes.len() <= MAX_ICON_BYTES);
        }
        assert!(cache.cached_bytes() <= MAX_CACHE_BYTES);
    }

    #[test]
    fn rasterizer_encodes_a_stock_icon_deterministically() {
        let _handle = crate::platform::windows::NATIVE_TEST_HANDLE_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let icon = unsafe { LoadIconW(None, IDI_APPLICATION) }
            .expect("the stock application icon should be available");
        let (rgba, width, height) =
            unsafe { rasterize_icon(icon, ICON_SIZE) }.expect("stock icon should rasterize");
        assert_eq!(width, ICON_SIZE);
        assert_eq!(height, ICON_SIZE);
        assert_eq!(rgba.len(), (ICON_SIZE * ICON_SIZE * 4) as usize);
        let png = encode_png(&rgba, width, height).expect("stock icon should encode");
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
        assert!(png.len() <= MAX_ICON_BYTES);
    }

    #[test]
    fn extracts_a_known_system_icon() {
        let _handle = crate::platform::windows::NATIVE_TEST_HANDLE_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let path = r"C:\Windows\System32\notepad.exe";
        if !Path::new(path).exists() {
            return;
        }
        let mut cache = IconCache::default();
        // The shell image API can be briefly unavailable while another shell
        // consumer starts. The production path retries and falls back to a
        // glyph; the test retries a little longer before declaring failure.
        let mut extracted = None;
        for _ in 0..8 {
            match cache.icon_for(path) {
                Ok(Some(icon)) => {
                    extracted = Some(icon);
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(25)),
                Err(error) => panic!("notepad should be a valid icon source: {error}"),
            }
        }
        let icon = extracted.expect("notepad should have an extractable icon");
        assert_eq!(icon.width, ICON_SIZE);
        assert_eq!(icon.height, ICON_SIZE);
        assert!(icon.bytes.starts_with(&[0x89, b'P', b'N', b'G']));
        assert!(icon.bytes.len() <= MAX_ICON_BYTES);
        assert!(cache.cached_bytes() > 0);
        let second = cache.icon_for(path).unwrap().unwrap();
        assert_eq!(second.bytes, icon.bytes);
        assert!(cache.hits >= 1);
    }

    #[test]
    fn cache_is_bounded_and_hits_do_not_grow() {
        let _handle = crate::platform::windows::NATIVE_TEST_HANDLE_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let path = std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let mut cache = IconCache::default();
        for _ in 0..5 {
            let _ = cache.icon_for(&path);
        }
        assert!(cache.hits >= 1);
        assert!(cache.len() <= MAX_CACHE_ENTRIES);
        assert!(cache.cached_bytes() <= MAX_CACHE_BYTES);
    }

    #[test]
    fn nonexistent_source_is_rejected() {
        let _handle = crate::platform::windows::NATIVE_TEST_HANDLE_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut cache = IconCache::default();
        assert!(cache.icon_for(r"C:\definitely-missing\app.exe").is_err());
    }
}
