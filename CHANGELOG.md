# Changelog

All notable changes to SIGNAL are recorded here.

## [2.6.0] — 19 December 2026

Opt-in Rich Window Context, adversarial verification coverage, and privacy hardening.

### Added

- **Opt-in Rich Window Context extractor suite.** Added pure, fail-closed
  window-title extractors for the VS Code family, JetBrains IDEs, Blender,
  Creative Suites, AI coding agents (T3 Code, Claude Desktop, OpenCode, Codex),
  and Dev Browsers, with Settings → Privacy controls. Rich window context is
  off by default (`richContextEnabled: false`); when explicitly enabled, only
  the active foreground window title for the selected application is read in
  memory and reduced to allowlisted, redacted derived fields. Sensitive
  filenames, token-shaped names (including `<token>.ext`), absolute paths,
  emails, AI chat titles/prompts, private/Incognito/InPrivate windows, and
  non-allowlisted browser tabs fall back to generic L1 labels.
- **v2.6 verification suites and fixtures.** Added adversarial
  arbitration/publisher state-machine fuzz tests, 65-profile icon/registry
  consistency tests and latency micro-benchmarks, Playwright E2E edge-state
  and rich-context specs, and anonymized named-pipe test fixtures.

### Fixed

- **Redaction and icon URL validation hardening.** Hardened `safe_basename`
  to reject token-shaped stems with file extensions before truncation, and
  added frontend loopback/private-IP HTTPS icon URL validation parity with the
  Rust validator (rejecting `localhost`, `.local`, loopback, and private
  IPv4/IPv6 ranges upfront in the desktop UI).
- **Frontend CSS/TS hygiene cleanup.** Cleaned up dashboard stylesheet and
  TypeScript hygiene findings without changing behavior.

## [2.5.0] — 19 December 2026

Resilient discovery, honest live delivery status, local-first icons, and
end-to-end reliability hardening across Rust and the desktop UI.

### Added

- **Resilient executable matching & bundled list icons.** Added Stage-2
  normalized stem fallback for channel/version variants (including
  `T3 Code (Beta).exe` and `gimp-3.0.exe`), tiered candidate process opens,
  MSIX/indexed registry lookup, local-first preview artwork resolution, and
  bundled offline list icons for all built-in profiles.
- **Topbar Go Live CTA & Overview Customize deep link.** Added a topbar
  "Go live" button with a clear preview banner when live is inactive, and
  deep-linked Overview's Customize action directly to the matching app in
  Applications → Running.
- **Claude terracotta starburst icon.** Replaced the old Anthropic `A\`
  artwork for `claude-desktop` and `app_claude` with the official terracotta
  starburst across bundled UI icons and `assets/discord-icons/`.

### Fixed

- **Headless `opencode-cli.exe` daemon & Auto-mode fallback.** Reclassified
  `opencode-cli.exe` as a desktop service helper (mirroring `opencode-pty.exe`)
  so orphaned background daemons never anchor an OpenCode session, and updated
  Auto (`SelectionMode::Foreground`) priority fallback to prefer windowed GUI
  apps over windowless background processes.
- **Honest live delivery status & atomic presence sync.** Eliminated the
  presence/connection emit race in the engine, surfaced the last
  Discord-acknowledged activity identity (`lastAckedName`), added immediate
  emission on delivery-state transitions, and updated the topbar (`Live ·
  Syncing`) and Overview (`Updating Discord status` + separate still-showing
  note) so rate-limited or queued updates are never reported as already live.
- **Catalog scan total limit.** Enforced the shared entry limit across Start
  Menu and Registry scans in `catalog::scan(limit)`.
- **Custom Discord Application ID icon fallback.** Tier-1 `app_*` Portal
  keys and `signal_neutral` now fall back to mirrored 512×512 PNGs served
  from `assets/discord-icons/` via jsDelivr whenever a custom Discord
  application ID is in effect (globally or per profile). The built-in
  SIGNAL application ID keeps using Developer Portal keys.
- **Security, privacy, recap, and accessibility hardening.** Hardened release
  URL/HTTPS validation and button/artwork redaction, partitioned running vs.
  catalog observations, fixed recap label/ID coalescing and store I/O, guarded
  unsaved Applications edits across navigation, and fixed filter-chip
  accessibility labels.
- **65-app catalog audit.** Removed a duplicate case-variant OpenCode
  executable entry, added GIMP 3 (`gimp-3.0.exe`) matching, and aligned the
  frontend Smart Auto system list with the Rust list for SIGNAL's own
  executables.

## [2.4.1] — 18 December 2026

### Added

- **Built-in SIGNAL Discord Application ID.** Fresh installs now publish to Discord Live with zero Developer Portal setup (like AMWin-RP): when no custom ID is saved, SIGNAL resolves to the built-in public SIGNAL Application ID (`1577898853691293777`, a public identifier only — never a secret). Settings → Discord → Advanced shows whether the built-in or a custom override is in effect, allows entering a custom 17–20 digit ID, and offers a one-click reset ("Use built-in SIGNAL ID"). Custom IDs saved by existing users are preserved on upgrade; clearing the field returns to the built-in.
- **Public documentation refresh.** README and Discord setup docs now document zero-config Live setup, Smart Auto, the 65-app catalog (50 Tier-2 CDN icons), GitHub Releases/Scoop installation, and the pending WinGet submission; setup guides no longer require creating a Developer Portal application.

## [2.4.0] — 18 December 2026

Zero-config presence: sensible Discord status on first launch, with a strict
privacy blocklist. Existing `config.json` files load with no settings loss.

### Added

- **Smart Auto mode (opt-in).** New `Manual`/`Smart Auto` show-apps policy in
  Applications and Settings. Manual keeps the previous opt-in behavior — only apps you
  turn on appear. Smart Auto shows open regular apps automatically, while a
  built-in blocklist keeps system tools, installers/updaters, password
  managers (Bitwarden, 1Password, KeePassXC, Proton Pass), VPN/auth helpers,
  and browsers hidden by default. Browsers can be included wholesale
  ("Include browsers in Smart Auto") or allowed per browser; per-app
  mute/allow overrides always win and survive mode switches and restarts.
  Rows read "Shown automatically", "Muted", or "Hidden by Smart Auto".
  Upgrades default to Manual, so nothing new is broadcast until you opt in.
- **Expanded built-in catalog: 65 apps.** AI & coding (T3 Code, Cursor,
  Windsurf, Claude Desktop, VS Code Insiders, Zed, JetBrains IDEs, Visual
  Studio, Windows Terminal, Warp, Postman, Bruno, Docker Desktop, DBeaver,
  Sublime Text, Neovim), creative/3D/CAD/media (Photoshop, Illustrator,
  Premiere Pro, After Effects, DaVinci Resolve, AutoCAD, SketchUp, Revit,
  Unreal Engine, Unity, Aseprite, Krita, GIMP, OBS Studio, FL Studio,
  Ableton Live, Audacity), productivity (Obsidian, Notion, Microsoft Word /
  Excel / PowerPoint, LibreOffice), and browsers (Zen, Arc, Chrome, Brave,
  Firefox, Edge, Vivaldi, Opera) — all with verified Windows process
  matching. Built-in browsers stay off by default in Smart Auto.
- **Static Tier-2 Discord icon pack.** 512×512 PNGs in
  `assets/discord-icons/` (built reproducibly by
  `scripts/build-discord-icons.py`; per-icon source/license recorded in
  `assets/discord-icons/manifest.json`) served to Discord RPC via jsDelivr
  from this repository. Tier-1 Developer Portal artwork keys are unchanged;
  everything else falls back cleanly to `signal_neutral`. Icons are
  referenced by URL only and are not bundled into the binary.

## 2.3.0 — 18 December 2026

Graphite UI refinement and architecture simplification. Builds default to live
Discord capability (`live-discord`); publishing still requires explicit session
arming. Existing `config.json` files load with no settings loss.

### Added

- **Today's activity on Overview.** Real local recap totals (today's tracked
  time, app count, top apps) under the presence card; no fabricated stats.
- **Recap app icons.** Recap and Overview rows resolve native/bundled app
  icons; duplicate-label rows from legacy rules are merged for display.

### Changed

- **Monochrome Graphite design system.** Unified tokens/layout/components,
  quiet status lines, and green reserved for brand/live/active switches only.
- **Simplified Settings (General/Discord/Privacy), Diagnostics summary with
  Technical details, and plain-language copy** throughout (no internal jargon).
- **Applications flow.** Direct Show-on-Discord switches, single preview card,
  unified artwork source, collapsible presence buttons.
- **OpenCode desktop matching.** `opencode-desktop.exe`/`opencode-cli.exe`
  classify into the built-in profile; duplicate universal rules are shadowed.
- **Retired mock-only automation subsystem.** One selection model across
  preview and live; legacy `automation` config keys are ignored on load.

### Fixed

- Overview timer no longer duplicates "elapsed"; system-noise apps (Discord,
  Task Manager, AMWin-RichPresence) are hidden from default lists and counts.
- Layout polish: inspector footer clipping, dialog focus containment, and
  Diagnostics long-path wrapping.

## 2.2.1 — 17 December 2026

Patch release hardening the 2.2.0 dashboard, detection, IPC, and release hygiene.

### Fixed

- **Dashboard React hook crash.** Hoisted `DiscordPreviewCard` hooks above the
  empty/paused early return so state transitions no longer violate hook order.
- **Idle wrap at 49.7 days.** `foreground::idle_ms()` now uses wrap-safe 32-bit tick
  arithmetic matching `idle.rs`, preventing false permanent idle after system uptime wrap.
- **Discord pipe scan resilience.** Unrecognized named-pipe servers are closed and skipped
  across candidates instead of returning a non-retryable fatal error on the first pipe.
- **Multi-word sanitization limits.** `sanitize_single_line()` now counts normalized spaces
  toward `max_chars`, so redacted activity fields and buttons always pass validation.

### Changed

- Added `npm run typecheck`, wired the Developer Portal action, derived the sidebar version
  from runtime state, cleared async timers on unmount, fixed a COM buffer leak on failure,
  and ignored local non-repo artifacts.
- Removed the unused WinEvent foreground hook thread and dead `show_window` bridge command,
  wired log/bridge folder actions in v2, deleted legacy `src/views`, and fixed all strict
  Clippy warnings.
- Updated `PRIVACY.md` to document GitHub Releases update checks and icon preview HTTPS
  requests; parameterized PowerShell verification/deploy scripts to remove owner-specific
  paths.

## 2.2.0 — 17 December 2026

Presence artwork and release-awareness release. Existing `config.json` files load with no
settings loss.

### Added

- **Auto-Icon via HTTPS CDN.** Universal and custom rules resolve artwork automatically from
  the allowlisted `homarr-labs/dashboard-icons` CDN (`cdn.jsdelivr.net`) using a curated slug
  and alias map (exact, prefix, and token matches such as `DeepSeek Harness` → `deepseek`,
  `AutoCAD Architecture 2027` → `autocad`). Resolution is deterministic and fully offline —
  no network probes. Icon precedence is: valid custom HTTPS `icon_url` (256-character limit),
  then an explicit built-in Discord portal asset key, then the automatic CDN lookup, then the
  `signal_neutral` fallback. Automatic rules set to the default therefore show their resolved
  CDN icon instead of the neutral artwork.
- **Custom Discord Presence Buttons.** Each rule can carry up to 2 HTTPS link buttons
  (`label` + `url`), validated and sanitized through the config pipeline; the button set is
  omitted from the payload when empty. On Discord, buttons are only clickable by other users.
- **Passive GitHub Releases update checker.** An opt-in check against the GitHub Releases API
  reports when a newer SIGNAL version is available. It uses `native-tls` with the platform
  verifier, a 5-second timeout, and a 64 KiB response cap, with results cached for 6 hours.
  Zero telemetry, no auto-download — no binary is ever fetched or run.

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
