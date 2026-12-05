# Supplemental binary notices

The notice generator reads the locked Windows runtime crate sources and installed npm packages. It includes the three OFL texts shipped with the fonts. These supplemental notices cover components whose registry archives lack a notice and components added by the Windows bundler.

| Component | Source |
| --- | --- |
| alloc-stdlib 0.3.0 | [Upstream LICENSE at the crate source revision](https://github.com/dropbox/rust-alloc-no-stdlib/blob/0a81fd6928ea3b33c8cd484aa4575d50ffb98012/LICENSE) |
| webview2-com and webview2-com-sys 0.39.1 | [Upstream LICENSE at the crate source revision](https://github.com/wravery/webview2-rs/blob/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE) |
| Microsoft WebView2 loader 1.0.3800.47 | LICENSE.txt and NOTICE.txt from the [SDK's NuGet package](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47) |
| NSIS 3.13 | COPYING from the NSIS distribution pinned by Tauri |
| nsis-tauri-utils 0.6.1 | [Upstream MIT and Apache notices at the installer plugin release](https://github.com/tauri-apps/nsis-tauri-utils/tree/0e7fc3e4bb8abef88a58c2f8a0644c75bf4334ab) |
| nsis-plugin 0.1.2 | [MIT and Apache notices in its crate](https://crates.io/crates/nsis-plugin/0.1.2) |

Keep these versions aligned with the locked dependencies and bundler when updating the Windows release toolchain.
