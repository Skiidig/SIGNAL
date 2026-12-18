# Third-party notices

SIGNAL is built with the direct dependencies below. Exact transitive versions are pinned in `package-lock.json` and `Cargo.lock`. Each package remains under its own license; the license text is distributed with the upstream package and is not reproduced here.

This notice is informational and is not legal advice. The project itself has no public license yet.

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
| jsdom | 31.0.1 | MIT |
| NSIS | 3.13 | zlib/libpng license |

The release installer is produced with NSIS through the Tauri bundler. NSIS is a build and packaging tool, not an application runtime dependency.

## Artwork and application names

The distributed frontend contains only original SIGNAL artwork created for this project. Application names and process identifiers are used for interoperability and detection. No vendor logos or application artwork are bundled in the frontend or release artifacts.

SIG-04 prepares a personal-use Discord upload package under `design/discord-assets/upload-package-transparent/`. The `app_*.png` files are extracted read-only from applications installed on the owner's workstation, are excluded from Git and the production bundle, and must not be redistributed. The dark/light contact sheet and manifest under `docs/verification/sig-04-evidence/` document the proposed marks and their provenance for owner review only. No trademark license, affiliation, sponsorship, or endorsement is claimed; the marks remain the property of their respective vendors.

### Discord App Icons (`assets/discord-icons/`)

The repository's static Tier-2 Discord icons under `assets/discord-icons/` are referenced by URL at runtime (via jsDelivr from this repository) and are not bundled into the frontend or the release binary. They are derived from the following open-source icon packs, under their respective licenses; per-icon source, license, SHA-256 and modification notes are recorded in `assets/discord-icons/manifest.json` (rebuilt by `scripts/build-discord-icons.py`):

- `homarr-labs/dashboard-icons` — Apache-2.0. Icons resized and padded to 512×512 PNG.
- `selfhst/icons` — CC-BY-4.0. Icons resized and padded to 512×512 PNG (modified).
- `simple-icons` — CC0-1.0. Monochrome glyphs filled with `#EDEDED` for visibility on dark Discord backgrounds, resized and padded to 512×512 PNG (modified).

Product and company names are trademarks of their respective owners. No affiliation, sponsorship, or endorsement is claimed.

AMWin-RP is an independent project. SIGNAL does not include, modify or redistribute its code, assets or configuration. It was reviewed as a research reference only.
