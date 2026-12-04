fn main() {
    // Windows embeds this ICO as RT_GROUP_ICON/RT_ICON. Cargo does not track
    // it automatically, so rebuild the resource when the icon changes.
    println!("cargo:rerun-if-changed=icons/icon.ico");
    tauri_build::build()
}
