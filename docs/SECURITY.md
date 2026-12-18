# SIGNAL Security Assessment

Date: 3 December 2026; publication scope updated 4 December 2026; v2.4.1 built-in identity, Smart Auto, and 65-app catalog reviewed 18 December 2026. Scope: the local Windows application in this repository. This is an engineering review, not a certification.

## 1. Security goals

1. Publish only activity the user can understand and control.
2. Never touch Discord credentials, accounts, other clients, or unrelated applications.
3. Keep all processing local; no telemetry or cloud dependency.
4. Fail closed when a pipe, report, or configuration looks wrong.
5. Limit the frontend to typed SIGNAL commands and event listening.

## 2. Non-goals (hard rules)

- No Discord user tokens, bot tokens, passwords, client secrets, or credential extraction.
- No self-bots, client injection/modding, memory reads, or Discord `leveldb` reads.
- No reading of AI prompts, responses, transcripts, terminal output, browser content, keystrokes, or authentication files.
- No starting, stopping, reconfiguring, or clearing AMWin-RP.
- No remote telemetry, analytics, crash reporting, or AI summarization.
- No broad filesystem, shell, HTTP, or process-spawning permission exposed to the WebView.
- No auto-installation of hooks, plugins, or startup entries.

## 3. Data inventory

### Collected and kept in memory

| Data | Purpose | Leaves the process? |
|---|---|---|
| Process IDs, parent PIDs, executable names | Detection and grouping | No |
| Image paths for watched executable names | Path-constrained matching (Codex/Claude) | No; never logged or published |
| Process creation time | Truthful session start | Published only as an elapsed timestamp |
| Foreground PID | Selection policy | No |
| Idle duration | Idle clearing | No |
| Bridge model/reasoning/coarse state/session id | Opt-in L3 metadata | Model/reasoning/state may be published only when enabled and supported by a fresh report. Session id is never published |
| App display names, activity labels, details/state templates, dynamic title, artwork keys and tooltips | Activity text | Published while broadcasting according to profile and privacy settings |
| Connection state, error codes | Diagnostics | Local UI/log only |

### Explicitly never collected

Window titles, command lines, working directories, repository names, project names, prompts, responses, transcripts, tool arguments, tool output, environment variables, Discord tokens, AMWin configuration/credentials, browser content, keystrokes.

## 4. Trust boundaries and threat model

| Threat | Impact | Mitigation | Residual |
|---|---|---|---|
| Malicious local process squats `discord-ipc-N` | Activity disclosure, fake READY, memory abuse | Connect with SQOS identification; resolve pipe server PID; require a known Discord executable basename; bound frames and deadlines | No Authenticode check in the hot path; a same-user process named as a Discord client executable could still pass |
| Fake/malformed Discord frames | Crash, desync, OOM | 64 KiB frame cap, length validation, UTF-8/JSON errors close and back off, timeouts, unknown opcodes ignored | — |
| Discord rate limits | Failed updates, connection throttling | Sliding 5/20 s gate, 4 s minimum gap, latest-wins coalescing, 2 connections/min/app budget, bounded backoff | Limits for RPC are partly undocumented (5/20 s is Game SDK text) |
| Rogue client uses SIGNAL's public app ID | Brand spoofing | App IDs are public; no secret exists; the built-in SIGNAL ID and user overrides are public identifiers only | Unpreventable by design; documented |
| Malicious bridge report | False metadata or prompt leakage | Explicit opt-in, fixed path, 4 KiB cap, whitelist-only schema, forbidden-key rejection, freshness, no logging of content | Any same-user process can write the file; fields are bounded and non-sensitive |
| Malicious UI input | Invalid or misleading presence | Every command validates; payload revalidates with 128-char/JSON-size bounds; paths/tokens scrubbed | User can publish their own chosen text |
| Config tampering/corruption | Bad settings, crash | Strict schema, bounds, sanitize-on-load, corrupt-file backup, atomic save | Unknown fields are ignored for forward compatibility |
| Untrusted dashboard artwork | Local file disclosure or decoder exposure | Dashboard images come from embedded SIGNAL assets, validated HTTPS icon URLs, or curated CDN previews; `img-src` permits only `'self'`, `data:`, and `https:` images | Discord asset keys are validated configuration identifiers; SIGNAL does not read local image files |
| Log leakage | Local privacy breach | No activity text/paths/tokens logged; redaction; 500-char line cap; 1 MB rotation; 200-entry memory default | OS/file ACLs are the final control |
| Tauri permission abuse | Local filesystem/shell access | Only `core:event:default`; no fs/shell/http plugins; commands are a fixed typed list; CSP blocks remote script/connect | WebView2 itself remains a large attack surface |
| Startup hijack | Persistence without consent | One HKCU Run value, explicit toggle, default off; no other keys touched | User can enable it knowingly |
| AMWin-RP interference | Broken music presence | No process termination/configuration/ID access; detection only; pause/yield and emergency pause | Discord's multi-client arbitration is undocumented |
| Privilege escalation | System compromise | Medium-integrity process; no elevation, service, driver, or admin API | — |

## 5. Discord IPC controls

- **Pipe names:** `\\.\pipe\discord-ipc-{0..9}`.
- **Client security:** `CreateFileW` with `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION` prevents server impersonation.
- **Server verification:** `GetNamedPipeServerProcessId` → `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` → `QueryFullProcessImageNameW`; accepted executable basenames are `Discord.exe`, `DiscordPTB.exe`, `DiscordCanary.exe`, `DiscordDevelopment.exe` in any install layout (Squirrel `app-*`, Phoenix `phoenix-*`, or unversioned/custom directories).
- **Framing:** header and payload bounded; no unbounded wire allocation; 64 KiB cap is stricter than the 256 KiB protocol allowance.
- **Lifecycle:** handshake must produce READY before any activity; CLOSE 4000/4004/4005 is fatal; PING is answered with PONG; a protocol CLOSE or physical peer failure is reported as `Closed` even if the handle remains open.
- **Overlapped I/O lifetime:** every `ReadFile`/`WriteFile` is owned by a heap operation containing a boxed `OVERLAPPED`, an owned buffer, a per-operation event and the pipe handle. A deadline expiry calls `CancelIoEx` with the exact `OVERLAPPED`, then waits a bounded grace for `GetOverlappedResult`; if completion is still unresolved, all of that ownership transfers to a capped reaper thread that waits for the event before closing or freeing. No stack or borrowed buffer is released on a timeout, and a cancelled connection is never reused.
- **Ownership:** clear only after this connection attempted to publish an activity; no cross-application clear is attempted. A clear is a serialized request that survives reconnect and failure until a matching acknowledgement. `clearPending`/`clearUnconfirmed` are derived from that state, not from a command return, a write, or a dashboard read.
- **Publication boundary:** configuration revisions are ordered against transport dispatch by `PublicationGate`. The publisher acquires its permit after any blocking connect/handshake and immediately before a frame is evaluated or written, so a revision change during a handshake drops the revoked payload instead of sending it. A revision bump during an in-flight write marks the gate dirty and forces a corrective replacement or clear; privacy-policy clears may skip the cosmetic four-second gap but still respect Discord's five-per-twenty-second update budget. The UI exposes `publicationPending` until the new revision has no queued or unacknowledged intent.
- **Privacy boundary.** The activity builder filters bridge fields and scrubs recognizable paths and token shapes before validating the Discord payload. It redacts to the end of the field when a Windows path has no reliable end delimiter. Pause and Clear withhold activity. The former application-name opt-out migrates to Paused at startup. The runtime settings command rejects requests containing the retired preference in full. Smart Auto eligibility is computed in `signal-core` before publication; the frontend mirror affects labels only.
- **Identity boundary:** Discord uses the registered title and icon for the effective Application ID when dynamic titles are unavailable. With no custom override, `DiscordConfig::effective_app_id()` resolves to the built-in public SIGNAL Application ID (`1577898853691293777`); an optional Settings or per-profile ID can change that identity.
- **Dynamic title:** `activity.name` is emitted while broadcasting when the profile identity validates. It is undocumented for legacy local RPC; a Live rejection strips it, marks the capability unsupported, and retries once under the effective registered Discord application. Rate limits are not treated as payload rejection.
- **No credentials:** local RPC requires only a public application ID.

## 6. Frontend attack surface

### Tauri capability

`src-tauri/capabilities/default.json` grants only `core:event:default` to the `main` window. There are no `fs`, `shell`, `http`, `process`, `dialog`, or updater permissions. Custom app commands are invoked through Tauri's typed IPC handler.

### Command allowlist

`get_dashboard_state`, `get_activity_recap`, `clear_activity_recap`, `update_config`, `set_selection_mode`, `pin_profile`, `set_profile_enabled`, `move_profile_priority`, `set_observed_app_muted`, `set_auto_show_override`, `upsert_custom_profile`, `upsert_universal_app`, `delete_profile`, `list_installed_apps`, `get_app_icon`, `sanitize_activity_preview`, `activate_live_publication`, `set_live_consent`, `pause_broadcasting`, `resume_broadcasting`, `clear_activity`, `reconnect_discord`, `set_startup_enabled`, `get_logs`, `check_for_updates`, `open_target`, `quit_app`.

- URLs are fixed constants, not frontend-supplied.
- `open_target` supports only the Developer Portal URL and two fixed local folders (bridge and logs).
- Profile IDs are slugs; bridge paths are derived only from registry profile IDs.
- The dashboard maps bundled asset keys to fixed bundled URLs and may load curated or validated HTTPS icon previews. It does not read local image files, and no command returns a local image. Configured Discord keys remain in the activity payload and cannot select a local file, remote URL, or data URL for dashboard rendering.
- All strings are length-limited; all enums deserialize strictly; all numeric ranges are checked.
- No command reads an arbitrary path, executes a program, writes an arbitrary file, or returns a raw process path.

### Content Security Policy

Production uses `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; font-src 'self'; connect-src ipc: http://ipc.localhost; object-src 'none'; base-uri 'none'; frame-ancestors 'none'`.

Dev adds only `http://localhost:1420` / `ws://localhost:1420` for Vite HMR. There is no remote script or connect content in the production build; remote images are limited to icon previews.

## 7. Bridge security

- Disabled by default; per-profile opt-in.
- Fixed `%LOCALAPPDATA%\SIGNAL\bridge\<profile-id>.json`.
- No listening socket, port, token, or network surface.
- Max 4 KiB; JSON object only; schema v1; adapter must match the profile.
- Fields: `model`, `reasoning`, `state`, `sessionId`, `updatedAt`.
- Forbidden keys (prompt, transcript, cwd, path, project, messages, tool output, etc.) cause rejection of the whole report. Prompt-containing test fixture returned `invalid` and L1 fallback.
- Model is single-line, 64 chars; session 128 chars and restricted characters; freshness 15 minutes; future timestamps rejected.
- The reporter is user-installed, contains no network code, caps stdin at 256 KiB, and writes only the whitelisted schema. Tests assert prompt/path fields never reach the report.

## 8. Logging and diagnostics

- Local only: `%LOCALAPPDATA%\SIGNAL\logs\signal.log`.
- Redacts `%USERPROFILE%`, absolute Windows/UNC/POSIX paths, token-shaped strings, control characters; truncates lines.
- Never logs Discord frames, activity text, window titles, command lines, bridge content, or session IDs.
- In-memory buffer 50–1000 entries; file rotates at 1 MB with one `.1` backup.
- Diagnostics UI exposes the redacted buffer and a fixed log-folder action; clipboard copy is user-initiated.

## 9. AMWin-RP compatibility rules

- Detect only the process name; do not inspect its command line, config, credentials, or UI Automation output.
- Never reuse its application ID/assets/code (GPL-3.0 research-only).
- Never send a CLEAR intended for it; JOIN/CLEAR are application-scoped in SIGNAL's design.
- Never restart Discord automatically.
- Optional auto-pause while AMWin-RP is running, plus emergency pause.
- Simultaneous visibility/priority remains **unverified**; the UI says so.

## 10. Dependency and build review

- Direct frontend dependencies: React, React DOM, Tauri API; dev-only test/build tools.
- Direct Rust dependencies are Tauri, serde, serde_json, `windows` and the local `signal-core`. Tauri uses PNG support for embedded application and tray assets.
- No unreviewed third-party Discord RPC crate, IPC crate, telemetry SDK, or AI SDK.
- Automated dependency CVE auditing is not configured in the build pipeline; run `npm audit` / `cargo audit` before distributing release artifacts.
- Release builds use the MSVC linker and target x64 and ARM64 on Windows CI runners.
- Installers are unsigned. No code-signing claim is made.

## 11. Residual risks and open items

1. **Live Discord RPC is verified on one client version.** Live behavior was verified on Discord 1.0.9270; dynamic titles and lifecycle behavior were visually confirmed. Tier-1 Portal artwork rendering depends on assets uploaded to the effective application ID.
2. **AMWin-RP coexistence is observed, not guaranteed.** Discord's multi-client arbitration is undocumented.
3. **Pipe authenticity is path/name-based**, not signature-based. A same-user fake in a Discord-shaped install path could pass.
4. **Bridge files are same-user writable.** The schema limits impact to bounded, non-sensitive metadata; SIGNAL does not authenticate the writer.
5. **Timestamp units** are sent as Unix seconds and were visually correct on Discord 1.0.9270.
6. **Dynamic title support varies by client.** `activity.name` is documented for the Social SDK path but not the legacy local RPC page; Discord 1.0.9270 honored it for OpenCode, Codex Desktop and Antigravity. The rejection fallback is registered-identity only; a silent-ignore client gives no rejection signal.
7. **ARM64** release artifacts are built and installer-accepted in CI on a hosted Windows 11 ARM64 runner; physical Snapdragon hardware testing has not been performed.
8. **Unsigned installer** and no automated dependency CVE audit in the current build pipeline.
9. **WebView2** runs with the standard Chromium attack surface; CSP and minimal Tauri permissions reduce exposure but do not eliminate it.
10. **Overlapped cancellation completion** is verified with real Windows pipes in tests. A pathological driver that never completes a cancelled operation would hit the four-reaper cap; the fifth caller deliberately blocks (fail-closed) rather than freeing kernel-referenced memory. That cap path is not stress-tested with four simultaneously stuck operations.
11. **Blocked live-IPC quit** is covered at the pipe level (shutdown with a pending write) but not through the production UI, because no test live endpoint is injectable without weakening Discord peer verification.
12. **Live→Mock transport switching** can leave an unconfirmed live clear detached; it is retained and retried when Live resumes, but no real clear is attempted through the simulated transport. Mock→Live is guarded so the mock sentinel can never be sent to Live Discord.
13. **Artwork keys and Tier-2 icons.** SIGNAL validates key shape and falls back safely, but it cannot prove that a third-party Portal asset, custom URL, or CDN icon matches its key or that the user has rights to it. Tier-2 icons are fetched from jsDelivr by Discord.
14. **Public distribution.** Release artifacts are unsigned; licensing and signing are separate release decisions. The built-in Discord Application ID and all user-supplied application IDs are public identifiers, not secrets.
