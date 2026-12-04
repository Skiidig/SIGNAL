# Third-party notices

SIGNAL is built with the direct dependencies below. Exact transitive versions are pinned in `package-lock.json` and `Cargo.lock`. Each package remains under its own license; the license text is distributed with the upstream package and is not reproduced here.

SIGNAL is licensed under MIT. The third-party dependencies and fonts listed here retain their respective licenses.

## Runtime and application dependencies

| Component | Version | License |
|---|---:|---|
| React | 19.3.1 | MIT |
| React DOM | 19.3.1 | MIT |
| `@tauri-apps/api` | 2.13.0 | Apache-2.0 OR MIT |
| Tauri | 2.13.0 | Apache-2.0 OR MIT |
| `serde` | 1.0.229 | MIT OR Apache-2.0 |
| `serde_json` | 1.0.154 | MIT OR Apache-2.0 |
| `windows` crate | 0.101.0 | MIT OR Apache-2.0 |

Microsoft Edge WebView2 is a system component supplied with Windows. SIGNAL does not redistribute it. Use of WebView2 is governed by Microsoft's terms.

## Build and test dependencies

| Component | Version | License |
|---|---:|---|
| `tauri-build` | 2.8.0 | Apache-2.0 OR MIT |
| `@tauri-apps/cli` | 2.13.0 | Apache-2.0 OR MIT |
| Vite | 8.4.1 | MIT |
| TypeScript | 7.0.2 | Apache-2.0 |
| Vitest | 5.1.2 | MIT |
| Playwright Test | 1.65.2 | Apache-2.0 |
| `@axe-core/playwright` | 4.14.1 | MPL-2.0 |
| Testing Library React | 16.3.3 | MIT |
| Testing Library User Event | 14.6.14 | MIT |
| Testing Library Jest DOM | 8.0.0 | MIT |
| `@types/node` | 26.6.11 | MIT |
| `@types/react` | 19.3.3 | MIT |
| `@types/react-dom` | 19.3.0 | MIT |
| `@vitejs/plugin-react` | 6.3.1 | MIT |
| jsdom | 31.0.1 | MIT |
| NSIS | 3.13 | zlib/libpng license |

The release installer is produced with NSIS through the Tauri bundler. NSIS is a build and packaging tool, not an application runtime dependency.

## Bundled fonts

The dashboard bundles latin-subset WOFF2 files so the rendered UI does not depend on a font CDN.

| Font | Source | License |
|---|---|---|
| Red Hat Text | https://github.com/RedHatOfficial/RedHatFont | SIL Open Font License 1.1 |
| Instrument Sans | https://github.com/Instrument/instrument-sans | SIL Open Font License 1.1 |
| Spline Sans Mono | https://github.com/SorkinType/SplineSansMono | SIL Open Font License 1.1 |

The full license texts are installed with the frontend at `public/fonts/OFL-RedHatText.txt`, `public/fonts/OFL-InstrumentSans.txt`, and `public/fonts/OFL-SplineSansMono.txt`.

## Artwork and application names

The dashboard uses the original SIGNAL Relay artwork, including neutral placeholders for all built-in application images. Application names and process identifiers are used for interoperability and detection. Third-party marks remain the property of their respective vendors.

Other Discord Rich Presence clients are independent projects. SIGNAL does not redistribute their code, artwork or configuration.
