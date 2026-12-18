# SIGNAL Architecture

Status: implemented, current release v2.4.1 (18 December 2026). This document describes the code as it exists, not an aspiration.

## 1. Stack

| Layer | Choice | Version |
|---|---|---|
| Shell | Tauri | 2.13.0 |
| Native runtime | Rust (MSVC) | 1.100.1; MSRV 1.92 |
| Frontend | React + TypeScript + Vite | 19.3.1 / 7.0.2 / 8.4.1 |
| Styling | Hand-written CSS with tokens | — |
| Windows APIs | `windows` crate | 0.101.0 |
| Serialization | serde / serde_json | 1.0.229 / 1.0.154 |
| Tests | Rust, Vitest/RTL, Playwright/axe | 5.1.2 / 1.65.2 / 4.14.1 |

No third-party Discord RPC crate, no HTTP framework, no state-management dependency, no CSS framework, no icon package.

## 2. Process and thread model

One native `signal.exe` process owns monitoring, arbitration, and Discord IPC.

```
Tauri main thread
  └─ commands / tray / window lifecycle
       │ typed EngineMsg
       ▼
Engine thread (single publisher)
  ├─ receives discovery snapshots and config changes
  ├─ SessionTracker → Arbiter → presence builder
  ├─ Publisher (owns connection, rate limit, backoff)
  └─ AppTransport → Simulated mock OR Windows named pipe
Monitor thread
  ├─ foreground WinEvent hook (atomic PID) + 500 ms fallback sample
  ├─ Toolhelp32 process scan every 2 s (watched executable names only)
  ├─ idle time; sleep/resume gap detection
  └─ sends DiscoverySnapshot
```

- The WebView never imports or calls Discord IPC.
- Only the engine thread calls `Publisher`. The publisher acquires a `PublicationGate` permit after any blocking handshake/connection work and immediately before evaluating or writing a frame; a config commit bumps the revision under the same gate, so a revision that moved during `connect()` fails the permit and drops the revoked payload. A send already in flight when the revision moves forces a corrective rebuild.
- Discord pipe I/O is bounded and cancellable; every overlapped operation owns its `OVERLAPPED`, event and buffer until terminal completion, and unresolved cancellations transfer that ownership to a bounded reaper. It never runs on the UI thread.
- Quit is requested on a dedicated `signal-shutdown` thread. Monitor and engine are joined within one six-second total budget; the outcome is logged as `clean` or `incomplete`. The UI thread never joins a worker.
- The frontend receives full `DashboardState` snapshots on the `signal:state` event and through `get_dashboard_state`.

## 3. Module map

| Required module | Implementation |
|---|---|
| Process discovery | `src-tauri/src/platform/windows/process.rs`, `monitor.rs` |
| Foreground tracking | `platform/windows/foreground.rs` |
| Application registry | `crates/signal-core/src/registry.rs` |
| Smart Auto eligibility | `crates/signal-core/src/auto_show.rs` (mirrored for display in `src/v2/autoShow.ts`) |
| Adapter interface | `model::AdapterKind`, `bridge.rs`, profile capability rules |
| Normalized activity | `activity.rs`, `presence.rs` |
| Session tracking | `session.rs` |
| Arbitration | `arbitration.rs` |
| Privacy/redaction | `privacy.rs`, bridge field whitelist |
| Discord IPC transport | `crates/signal-core/src/discord/*`, `platform/windows/pipe.rs` |
| Configuration persistence | `config.rs`, `config_store.rs` |
| Tray/lifecycle | `tray.rs`, `platform/windows/instance.rs`, `lib.rs` |
| Diagnostics | `logging.rs`, `commands.rs`, Diagnostics view |
| Desktop frontend | `src/` |

`signal-core` has no Tauri or Windows dependency, so arbitration, sessions, protocol framing, rate limits, privacy, config validation, and the publisher are testable without a GUI or real Discord.

## 4. Discovery rules

- Enumerate processes with `CreateToolhelp32Snapshot`.
- Names and parent PIDs are read for all processes. Image paths and creation times are queried **only for executable names watched by the registry**.
- No command lines, window titles, process memory, environment variables, or tokens are read.
- Group all processes matching one profile (Electron roots, renderers, helpers). A renderer foreground PID walks up to eight parent links to find the root profile.
- Sessions start at the earliest process creation time in the group and survive focus changes. A 4 s grace period absorbs process churn; a new process identity starts a new session. PID reuse is guarded by creation time.
- Idle uses `GetLastInputInfo`. A monitor-loop gap > 6 s is treated as sleep/resume: sessions keep their start time, arbitration resets, and the transport reconnects.
- Signaled foreground changes come from `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)`; a 500 ms direct `GetForegroundWindow` sample is the fallback. When SIGNAL itself is foreground, the last external foreground profile is retained.

### Built-in detection (verified 2026-12-03, read-only)

| Profile | Process evidence | Notes |
|---|---|---|
| OpenCode | `OpenCode.exe`, `opencode.exe`, `opencode-pty.exe` | Desktop + native CLI grouped |
| Codex Desktop | `ChatGPT.exe` under `...\OpenAI.Codex_*\app\` | MSIX path constraint; 11 live processes in test |
| Codex CLI | `codex.exe` outside the desktop package | No standalone install found |
| Antigravity | `Antigravity.exe` | Installed |
| Command Code | `Command Code.exe` | Desktop only; CLI is `node.exe` |
| Hermes Agent | `Hermes Agent.exe` | MSIX |
| DeepSeek Harness | `DeepSeek Harness.exe` | Desktop only; CLI is `node.exe` |
| Claude Code | `claude.exe` excluding Claude Desktop's MSIX | Not installed |
| VS Code | `Code.exe` | Live |
| Blender | `blender.exe` | Steam install |
| Figma | `Figma.exe` | Squirrel launcher/versioned app |
| GitHub Desktop | `GitHubDesktop.exe` | Bundled git children ignored |
| Comet | `comet.exe` | Chromium tree |

v2.4 expands the registry to **65 built-ins**: 14 Tier-1 profiles with Discord Portal artwork keys (`app_*`), 50 Tier-2 profiles with static 512×512 CDN icons under `assets/discord-icons/`, and one neutral-fallback profile (RustRover). All added profiles are process-only L1.

Custom profiles add executable names, optional path includes/excludes, category, label, priority, and enabled state. They are L1 only.

Smart Auto eligibility is centralized in `auto_show.rs`: Manual mode uses only stored enabled state; Smart mode auto-shows regular running apps while hiding system tools, installers/updaters, password managers, VPN/auth helpers, and browsers by default. Explicit per-app overrides take precedence, and publication re-checks the Rust gate rather than trusting the frontend mirror.

## 5. Arbitration contract

Inputs: mode, pinned profile, debounce, fallback, idle, AMWin auto-pause, foreground profile, and the enabled running candidates (profile, category, priority, session start).

Modes:

1. **Foreground** — focused monitored app wins; otherwise the highest-priority running app if fallback is enabled.
2. **Active agent** — highest-priority running AI-agent profile; no non-agent fallback.
3. **Priority** — highest priority, then most recent session, then profile id.
4. **Pinned** — explicit profile; no debounce; clears if not running.
5. **Paused** — nothing is published; detection continues.

Hysteresis: first selection is immediate; later switches require the candidate to stay preferred for `switchDebounceMs` (default 1200 ms). An exited current app switches immediately. Idle and AMWin auto-pause clear immediately. Exactly one result leaves the arbiter.

## 6. Presence and privacy

- Broadcasting may include the validated application name, configured text and artwork, enabled verified bridge metadata and the session start timestamp.
- The activity builder applies bridge privacy filters before template expansion and snapshot construction. Unavailable metadata is omitted.
- The configuration loader migrates the former application-name opt-out into the existing publication pause before engine startup. An unsuccessful save leaves the in-memory pause active. The runtime settings command rejects requests containing the retired preference before applying settings or changing publication state.
- Details/state/name are single-line, 2–128 characters; artwork keys are bounded and charset-checked; missing or invalid artwork falls back to neutral or is omitted. Up to two configured HTTPS presence buttons are validated and omitted when empty.
- Artwork precedence: valid custom HTTPS icon URL (256-character limit), then Tier-1 Portal asset key, Tier-2 CDN icon URL, automatic CDN lookup, then `signal_neutral`. Icons are referenced by URL only; no local image is uploaded or bundled into the binary.
- Before validation, the activity builder scrubs known token shapes and recognizable paths. Double-quoted Windows paths are replaced as a unit. Ambiguous unquoted Windows paths are redacted to the end of the field. The payload pane reads the prepared activity from the backend.
- Timestamps are sent in **Unix seconds** (official RPC example), visually confirmed on Discord 1.0.9270.
- Discord app identity comes from the connection's `client_id`. With no stored custom ID, `DiscordConfig::effective_app_id()` resolves to the built-in public SIGNAL Application ID (`1577898853691293777`); a Settings override or per-profile app ID changes that identity. A per-profile change triggers a clear of SIGNAL's old identity, a new handshake with the new ID, and a republish. The application ID is a separate registered identity, not activity text or artwork; it determines the fallback identity. Dynamic titles do not require additional applications.

## 7. Transport and publisher

Connection states: `Idle → Connecting → Ready`, failure → `Backoff`, fatal CLOSE codes → `Error`.

- Custom framing: 4-byte LE opcode, 4-byte LE length, UTF-8 JSON; 64 KiB hard cap.
- Handshake v1, `SET_ACTIVITY`, null activity to clear, PING→PONG, CLOSE.
- Discord pipe scan 0..9 with `\\.\pipe\discord-ipc-N`.
- Pipe client uses `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION`; the server PID's image path must resolve to a known Discord executable in standard, Squirrel `app-*`, Phoenix `phoenix-*`, or custom install layouts.
- Read/write deadlines: 4 s handshake and 2.5 s activity acknowledgement, each covering the whole operation including any PONG reply. Polling `PeekNamedPipe` avoids blocking reads; a protocol `OP_CLOSE` or physical peer failure reports `Closed` even while the OS handle is open.
- Every overlapped operation is heap-owned and remains valid until terminal completion. `CancelIoEx` is a request, not a completion; a deadline expiry cancels and waits a bounded grace, then transfers the operation, event and pipe handle to a capped completion reaper rather than freeing kernel-referenced memory. The connection is never reused after a cancelled operation.
- Update gate: at most 5 sends in any rolling 20 s and at least 4 s between sends; latest desired activity wins. Identical payloads are suppressed, except that a safety clear is never suppressed by de-duplication when an unacknowledged activity write may have reached the peer.
- Connection budget: at most two connection attempts per app ID per 60 s. Pipe-not-found retries do not consume the budget.
- Backoff: configured exponential delay (default 1 s → 30 s, 20% jitter); non-pipe failures have a 5 s floor. Fatal 4000/4004/4005 stops retries.
- Clear is an explicit serialized request with the application identity it targets. It survives failures and reconnects; the last acknowledged remote state is kept, so a failed clear remains pending and becomes `clearUnconfirmed` when it cannot currently retry. Only a matching transport acknowledgement (the pipe waits for the frame's nonce) completes it; a current-policy activity acknowledgement supersedes it by replacing the old presence. Shutdown best-effort clears if enabled, sends CLOSE, then drops the handle.
- A configuration revision is authoritative only after the gate boundary. The UI reports `publicationPending` until no queued, in-flight or unacknowledged intent remains; `clearPending` and `clearAckAt` reflect clear acknowledgement, not command return.
- Dynamic activity titles are treated as an optional client capability. A successful Live acknowledgement moves the status to `acknowledged`; a payload/protocol rejection strips `name`, marks it `unsupported`, and retries once with the registered `SIGNAL` identity. Rate-limit responses are classified separately and do not disable the field.
- Remote truth is tagged with the transport that produced it. A mock activity or clear can never authorise a Live dispatch, and a Live clear is not faked by the simulated transport; switching Live→Mock keeps an unconfirmed live clear detached until Live resumes.

## 8. Configuration

- Schema version 1, camelCase JSON, all numeric fields bounded.
- `discord.appId` stores an optional custom public Application ID; `null` means the built-in SIGNAL ID is in effect and is never treated as unconfigured.
- `autoShowMode` (`manual`/`smart`), `smartAutoIncludeBrowsers`, and `autoShowOverrides` persist the Smart Auto policy; legacy files load as Manual with browsers excluded.
- `discord.neutralArtwork` stores the fallback large/small keys and tooltips.
- Strict validation before save; sanitize-on-load clamps values, drops invalid profiles, clears invalid IDs/artwork keys, and records issues.
- Corrupt JSON is renamed to `config.corrupt-<epoch>.json`; defaults are restored.
- Atomic save via temp file + rename.
- Bridge files are separate, read-only inputs; enabling an adapter is explicit and defaults off.

## 9. Tray and lifecycle

- Tray: Open, Pause/Resume, Clear SIGNAL activity, Quit. Pause label and tooltip are synchronized at most twice per second and only on change; refresh is posted to the UI thread and never awaited by the engine.
- Emergency pause is an in-memory atomic inhibit, independent of `selection.mode`. Any configuration commit while inhibited forces the persisted mode back to `Paused`; only an explicit Resume clears the atomic first. A failed persistence attempt leaves the inhibit active, returns a visible error and is documented as run-only.
- Close-to-tray is on by default; close hides the window and pauses WebView timers via document visibility. Quit runs on a dedicated shutdown thread, joins monitor and engine within one six-second total budget, logs `clean`/`incomplete`, and then exits. A timeout is reported, not silently treated as success.
- Single instance: named mutex plus auto-reset event. A second launch signals the first to show its window and exits with code 0.
- Startup: one HKCU Run value named `SIGNAL`, only after an explicit toggle. Default off. The app never modifies other entries.
- Window uses the native frame and is centered once on first show.

## 10. Frontend

- React context-free hook (`useSignal`) owns the dashboard snapshot, typed command/action wrappers, event subscription, save state, and toasts.
- Dev browser mode uses a dynamically imported mock backend only when Vite is in DEV **and** the Tauri IPC bridge is absent. It is labelled in the UI and never included in the production path.
- All five views use real backend state. Simulated transport is labelled wherever presence is shown.
- The preview shows the requested dynamic title or indicates fallback to the registered Discord application title. Diagnostics reports acknowledgement and fallback status.
- CSS uses tokens (near-black, graphite, off-white, copper accent, green only for operational status). Native Segoe UI Variable/Cascadia Mono stacks; no network fonts.
- Accessibility: skip link, main focus, native radios/selects/dialog, 24 px switch targets, 2 px focus rings, non-color status text, reduced motion, AA contrast.

## 11. Verification boundaries

- Live Discord Rich Presence was verified on Discord 1.0.9270, including dynamic titles, automatic switching, neutral identity, pause/clear/resume, AMWin-RP coexistence, and graceful quit. Tier-1 Portal artwork rendering depends on the effective application's uploaded assets; Tier-2 icons are CDN URLs.
- AMWin-RP coexistence was observed live but is not guaranteed; Discord's multi-client arbitration is undocumented.
- Windows release artifacts are built for x64 and ARM64 and installer-accepted in CI on GitHub-hosted Windows runners; physical Snapdragon hardware testing has not been performed.
- Windows process/foreground APIs were tested on x64 Windows 11 build 26300.
