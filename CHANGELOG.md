# Changelog

All notable changes to this release candidate are recorded here. The project has not been published.

## 2.1.0 — 16 December 2026

Production storage, lifecycle, and offline recap release. Existing `config.json` files load
with no settings loss; live publication still requires an owner-controlled public Discord
Application ID, explicit session arming, and durable consent for unattended reconnect.

### Added

- **Offline Local Activity Recap.** Active seconds accumulate per local day and selected app
  in `data/activity-recap.json` (atomic temp-file + rename writes, 60-second debounced flush,
  flush on clean shutdown, 90-day retention). The Recap view shows Today and Last 7 Days
  totals, a daily breakdown, and per-app totals, with a confirmed clear action. The store holds
  only app ID, display label, `YYYY-MM-DD` date, and seconds — never window titles, paths, or
  project names.
- **Unified optional Idle/AFK control.** One “Pause presence when idle” toggle replaces the
  duplicated legacy/Smart AFK controls. Default is OFF in both backing config sections; files
  persisted by older builds still load. When on, presence clears past the timeout and resumes
  automatically on the next tick after input returns.
- **One-click observed-app hiding.** Unconfigured Detected rows in Overview and
  Applications → Running can be hidden (`mutedApps` canonical keys, capped and deduped) and
  restored from a “Show hidden (N)” filter. Display-only; sharing rules are unaffected.
- **Deterministic priority reordering.** Configured rules sort by effective priority and can be
  moved up/down with bound-aware buttons. Moves renumber priorities strictly and persist
  through the validated config pipeline, so priority fallback/arbiter order updates immediately.
- **Production storage layout.** Reusable profiles default to
  `%LOCALAPPDATA%\SIGNAL\profiles\profile-<id>`; disposable runs use
  `%LOCALAPPDATA%\SIGNAL\runs\run-<id>`. `--profile <id>` is primary
  (`--preview-profile` remains an alias), bare launch resolves to profile `daily`, and
  `--portable` stores profiles beside the executable under `<exe_dir>\data\profiles`.
  `--isolation-report` now reports `data_root_mode`
  (`localappdata` / `portable` / `env-sandbox`).
- **Windows NSIS packaging metadata.** Per-user (`currentUser`) install, direct
  `SIGNAL` Start Menu shortcut, SIGNAL icons for installer/uninstaller.

### Changed

- Product branding is now simply **SIGNAL** (version `2.1.0`, bundle identifier
  `com.signal`). The reserved HKCU startup value name and single-instance/publisher kernel
  names are deliberately unchanged for transition safety; legacy
  `--preview-profile daily` startup commands are recognized as owned and upgraded in place.
- Startup toggling no longer depends on the `live-discord` compile feature: it is allowed for
  reusable LocalAppData profiles in any build, and refused for disposable/portable storage.

### Performance and lifecycle

- **Low-RAM tray teardown.** Closing to the tray destroys the WebView2 surface instead of
  hiding it (on the order of 5–6 MB of idle WebView footprint avoided) and lazily recreates
  it on restore.
- **Sleep/resume and session-end handling.** Windows power broadcasts
  (`WM_POWERBROADCAST`) and session-end events pause publication while suspended, reset stale
  Discord IPC state on resume, and rebuild current activity from fresh discovery.
- **Discord IPC peer verification.** The local pipe peer is verified by executable basename,
  covering Phoenix/Squirrel Discord layouts in addition to standard installs.

## 1.0.0 — 4 December 2026

Windows x64 personal release preparation. Application behavior, configuration path and schema
are unchanged from 0.1.0. This release aligns version metadata, adopts the owner-approved Relay
symbol, and records the final local verification and owner gates.

### Added

- Owner-approved Relay symbol as a three-polygon master SVG, 1024 × 1024 RGBA PNG and
  seven-frame Windows ICO.
- Dashboard mark, favicon, tray icon, executable/installer icon source and local
  `signal_neutral` artwork regenerated from the exact geometry.
- v1.0.0 release notes, artifact provenance, verification record and owner checklist.

### Changed

- Version metadata is `1.0.0` across the workspace, lockfiles, Tauri bundle and development
  fixture.
- The NSIS installer and uninstaller explicitly use the canonical SIGNAL icon.
- Existing `%APPDATA%\SIGNAL\config.json` path and configuration schema version 1 are
  unchanged; upgrades keep settings.
- The sidebar footer shows only the dynamic connection status and application version; the
  `Local only` label and its separator were removed.
- Existing rustfmt drift in `signal-core` test formatting was normalized.

### Verified

- Rust workspace **223** tests (44 `signal`, 179 `signal-core`), React **26**, bridge **5**,
  Playwright **39 passed / 9 project-gated skips**; strict Clippy and rustfmt clean.
- Production Windows x64 executable and NSIS installer built with locked offline Cargo inputs;
  both report version `1.0.0` and are **unsigned**.
- Standalone `signal.exe`: 8,070,656 bytes, SHA-256
  `646CF1740BF8527D0DE73B8E90F11C264BEA6B51E7D860B886C2BD42E6550E6A`.
- Installer: 2,371,104 bytes, SHA-256
  `23DBD2A1DD7955D817353F32A65C704CF9522EB84A3C6A4CA8968E4E92E7B6CF`.
- Installer payload is the standalone executable except NSIS's three-byte `UNK` → `NSS`
  marker. All seven icon sizes extracted from both artifacts match the canonical PNGs pixel
  for pixel with transparent corners.
- Isolated single-instance second launch exited 0 in 1.2 s without leaving a test process.

### Known limitations

- Installer execution, uninstall acceptance, live Discord publishing, uploaded-artwork
  rendering and AMWin-RP coexistence remain owner-approved checks.
- The installer is unsigned; no code-signing or Microsoft certification is claimed.
- Windows ARM64 remains source-targeted but not runtime-verified.
- No new runtime performance measurement was taken; the release changes are metadata,
  branding assets and a sidebar-footer text cleanup.

## 0.1.0 — 4 December 2026

Initial Windows x64 source candidate.

### Added

- Tauri 2 desktop application with a React and TypeScript dashboard.
- Local process detection for the built-in application profiles, with optional custom profiles.
- Foreground, active-agent, priority and pinned selection modes.
- Session timing based on process creation time.
- Discord Rich Presence over the local named pipe, with Mock and Live transport modes.
- Dynamic activity titles when the Discord client accepts the optional local-RPC field.
- Per-profile details, state, artwork keys, application IDs and session-timer settings.
- Opt-in local metadata bridge for user-installed hooks and plugins.
- Neutral artwork fallback and initials-based local application glyphs.
- System tray, close-to-tray, single-instance protection and explicit startup preference.
- Bounded reconnect backoff, update rate limiting, duplicate suppression and owned-activity clear.
- AMWin-RP process detection, optional yield mode and emergency pause.
- Local configuration validation, corrupted-file recovery and redacted diagnostics.

### Security

- The dashboard has no filesystem, shell or HTTP plugin permission.
- Discord traffic uses the local IPC pipe only. SIGNAL never asks for a Discord user token, bot token, client secret or password.
- The runtime local-artwork loader and its Tauri command were removed. Dashboard images come from embedded SIGNAL assets.
- Discord asset keys are validated configuration identifiers. They cannot select a local file, remote URL or data URL in the dashboard.
- Broadcasting uses application-specific identity. Pause and Clear withhold activity. The first launch pauses configurations that previously hid application names and requires Resume before sharing.
- Settings requests containing the retired application-name preference are rejected in full.
- Activity redaction removes recognizable Windows paths containing spaces. The payload preview reads the prepared activity from the publisher.
- The sanitized public-source exporter is allowlist-based and fails closed on unclassified files, denied content, unsafe Git objects or a failed destination check.

### Known limitations

- Live Discord verification, uploaded-artwork rendering, AMWin-RP coexistence and installer acceptance remain owner-assisted checks.
- Windows ARM64 is source-targeted but not runtime-verified.
- The release artifacts are unsigned unless the owner chooses a signing path.
- Discord does not document dynamic-title support or multi-client Rich Presence arbitration.
- Process detection is L1 unless a supported user-installed bridge is enabled and fresh. No L2 adapter is shipped.
- Builds are not claimed to be byte-for-byte reproducible.
