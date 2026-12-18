# Architecture Decisions

Short records of decisions that materially shape SIGNAL. Revised for the current
v2.4.1 release (18 December 2026).

## ADR-001 — Tauri 2 + Rust + React, MSVC production builds

**Decision:** Use Tauri 2.13, Rust 1.92+, React 19, TypeScript 7, Vite 8, and custom CSS. Build with the MSVC toolchain for x64 and ARM64 Windows targets.
**Why:** Native Windows APIs and a single local runtime are first-class requirements; Tauri gives a small shell and strict capability model without an Electron-sized runtime.
**Consequences:** Release builds require MSVC. Both x64 and ARM64 releases are built and installer-accepted in CI; physical Snapdragon hardware testing is not claimed.

## ADR-002 — Custom Discord IPC transport instead of a crate

**Decision:** Implement framing, handshake, session state, rate limiting, backoff, and a mockable publisher in `signal-core`; implement the Windows named pipe behind `DiscordTransport`.
**Why:** Existing crates either lack reconnection/rate limiting or hide the transport/throttle policy. SIGNAL needs exact ownership, deterministic tests, and a clearly labelled simulator.
**Consequences:** SIGNAL owns protocol correctness and tests. Pipe-server verification and SQOS flags are explicit. Live behavior is verified on Discord 1.0.9270.

## ADR-003 — L1 first; do not ship speculative L2

**Decision:** All built-in profiles ship as L1 process/session detection. No L2 adapter is claimed. L3 is an opt-in, user-installed bridge.
**Why:** No verified uninstalled metadata surface was stable, documented, and privacy-safe. OpenCode's local HTTP API is experimental and may require pairing; hook payloads often include prompt content or transcript paths.
**Consequences:** The UI shows L1 until a fresh bridge report exists. Unavailable metadata is omitted rather than guessed.

## ADR-004 — File bridge, not a local HTTP listener

**Decision:** L3 integrations write a bounded JSON file to `%LOCALAPPDATA%\SIGNAL\bridge\<profile-id>.json`.
**Why:** A localhost HTTP bridge adds a listening port, CORS/auth decisions, and attack surface without a clear benefit. A file bridge is simple to install/remove and supports hook-based tools.
**Consequences:** Any same-user process can write the file. Only bounded, non-sensitive fields are accepted; the writer is not authenticated. The reporter is user-installed and never installed by SIGNAL.

## ADR-005 — One authoritative publisher, one selection

**Decision:** The engine owns a single desired activity. The arbiter returns exactly one profile or none. Adapters never publish.
**Why:** Multiple writers cause flicker, races, and inaccurate presence. A single publisher makes rate limiting and deduplication correct.
**Consequences:** Multiple simultaneously running agents are candidates; only one is displayed at a time. Priority and pin are explicit user controls.

## ADR-006 — Local-only, no telemetry or summarization

**Decision:** No analytics, crash upload, or AI-generated activity text. Narrowly scoped outbound HTTPS surfaces are limited to the passive update check, icon previews, and Tier-2 icon URLs referenced in Discord payloads.
**Why:** The product handles private developer activity; a local utility must not invent or exfiltrate context.
**Consequences:** Diagnostics are local logs only. Support requires manual log inspection. Outbound requests are documented in `PRIVACY.md`.

## ADR-007 — AMWin-RP coexistence is user-visible, not automatic

**Decision:** Detect AMWin-RP by process name only; never modify it. Offer an optional auto-pause/yield mode and an emergency pause. Do not promise simultaneous visibility.
**Why:** Discord does not document multi-client activity arbitration; AMWin refreshes frequently. Automatic behavior could silently hide music or cause flicker.
**Consequences:** Coexistence was observed live but is not guaranteed. The default is independent operation with a clear warning; users can pause SIGNAL while AMWin runs.

## ADR-008 — Native window frame and Graphite visual language

**Decision:** Use the native Windows frame, near-black/graphite surfaces, off-white type, one copper accent, green restricted to operational truth, uppercase micro panel titles, and hand-written CSS tokens.
**Why:** The target is a premium native utility, not a web dashboard. Native chrome avoids fake caption buttons and drag-region accessibility issues.
**Consequences:** No gradients, glass, decorative charts, third-party logos in the UI, or remote fonts. The implementation is the source of truth.

## ADR-009 — Seconds for RPC timestamps

**Decision:** Send `timestamps.start` as Unix seconds, matching the official RPC example.
**Why:** Discord's gateway Activity docs say milliseconds, while the RPC example says seconds. pypresence and the official example use seconds.
**Consequences:** Visually confirmed correct on Discord 1.0.9270. The model/validation comment records the conflict.

## ADR-010 — Strict configuration with repair-on-load

**Decision:** Schema version 1; bounded fields; strict validation on save; sanitize-on-load with recorded issues; atomic writes; corrupt files are preserved.
**Why:** A local utility must survive interrupted writes and hand edits without silently accepting unsafe values.
**Consequences:** Invalid custom profiles or IDs are dropped/clamped with visible diagnostics instead of crashing.

## ADR-011 — Preview is default; Live is explicitly armed

**Decision:** Default to simulated/preview transport. Live Discord requires explicit session arming and a public application ID; when no custom ID is stored, `DiscordConfig::effective_app_id()` resolves to the built-in public SIGNAL Application ID (`1577898853691293777`). The mock never opens the Discord pipe.
**Why:** Development and review must work without contacting Discord, and simulated testing must never be presented as live publication. The built-in public ID removes Developer Portal setup without changing the arming requirement.
**Consequences:** The UI always labels simulated presence. Fresh installs can arm Live with no Developer Portal work; custom IDs remain an optional override.

## ADR-012 — Narrow Tauri permissions

**Decision:** Grant only `core:event:default`; expose the dashboard exclusively through typed Rust commands. No fs/shell/http plugins.
**Why:** The WebView only needs to read state, listen for events, and call validated app commands.
**Consequences:** Window/tray/lifecycle actions live in Rust. New UI features must add a typed command, not a broad plugin permission.

## ADR-013 — Publication revisions are ordered by a gate, not a check

**Decision:** A `PublicationGate` owns the policy revision and an in-flight marker. The engine takes a permit for the revision it built under before any transport dispatch; a config commit bumps the revision under the same mutex and marks a live permit dirty.
**Why:** A plain "compare revision then send" leaves a check-to-send race in which stale activity can be written after a privacy change is reported applied.
**Consequences:** No old-revision write can start after the boundary. A write already in flight may complete and is followed by a corrective rebuild or clear; the UI reports `publicationPending` until reconciliation.

## ADR-014 — Clear success requires a matching transport acknowledgement

**Decision:** A clear is a serialized request with the target application ID and cause. It remains pending across failures and reconnects until the transport acknowledges the frame; a failed attempt becomes `clearUnconfirmed` and is retryable. A current-policy activity acknowledgement supersedes it by replacement.
**Why:** A queued request, a successful write, a reconnect, or a dashboard read does not prove Discord removed the presence.
**Consequences:** The publisher keeps the last acknowledged remote state instead of erasing it on failure. The UI shows "Clearing…" only for a real pending request, "Retry clear" for an unconfirmed one, and "Cleared" only after an acknowledgement.

## ADR-015 — Overlapped I/O operations own their kernel-referenced resources

**Decision:** Each named-pipe operation owns a boxed `OVERLAPPED`, an owned buffer, a per-operation event, and the pipe handle. A timeout cancels and waits a bounded grace; unresolved operations transfer all of that to a capped reaper that waits for terminal completion.
**Why:** `CancelIoEx` does not prove completion. Freeing a stack `OVERLAPPED` or borrowed buffer after a deadline is a kernel use-after-free.
**Consequences:** A timed-out connection is poisoned and never reused. At most four reaper threads exist; if the cap is reached the caller joins the oldest rather than freeing memory early. This is a deliberate fail-closed block under pathological OS behavior.

## ADR-016 — Emergency pause is an independent in-memory inhibit

**Decision:** Pause is an atomic inhibit, not just `selection.mode`. Config commits while inhibited force `Paused`; only an explicit Resume clears the atomic first. Persistence is best-effort and its failure is returned to the caller while the inhibit stays active.
**Why:** A stale settings snapshot or a failed disk write must not re-enable broadcasting.
**Consequences:** Pause survives pinning, discovery, adapter updates, and reconnects. A persistence failure is visible and active for the current run only; the next successful save persists it.

## ADR-017 — Application identity and publication control

**Decision:** Broadcasting uses the validated profile name, configured text, and artwork, plus enabled bridge metadata. Pause or Clear withholds presence. A saved application-name opt-out migrates to Paused before the engine starts.
**Why:** The selected application's identity is the purpose of broadcasting. An application ID has its own registered title and icon, so withholding presence is the reliable user control.
**Consequences:** Only Resume lifts the pause. Discord can ignore the optional title or fall back to the application registered for the effective ID. A title rejection retries once without it for the process. A rate limit does not disable dynamic titles.

## ADR-018 — Dashboard artwork is bundled-only or validated HTTPS preview

**Decision:** The dashboard renders bundled SIGNAL assets, locally extracted application glyphs/initials, curated CDN previews, or validated HTTPS icon URLs. No command reads an arbitrary local artwork directory or returns arbitrary local image files.
**Why:** Reading arbitrary local image files expanded attack surface. Discord artwork keys are payload identifiers and do not require local file access.
**Consequences:** Dashboard remote images are restricted by CSP to `'self'`, `data:`, and `https:`. Configured keys cannot select a local file for dashboard rendering; missing bundled assets fall back to initials or the neutral mark.

## ADR-019 — Unified app catalog and Smart Auto eligibility

**Decision:** Ship a unified built-in catalog of 65 profiles — 14 Tier-1 profiles with Portal artwork keys, 50 Tier-2 profiles with static 512×512 CDN icons, and RustRover on `signal_neutral` fallback — with an opt-in Smart Auto show-apps policy implemented in `signal-core`.
**Why:** Zero-config setup should produce useful presence without exposing sensitive or noisy applications. Process-only L1 detection scales cleanly without adding metadata adapters or bundled vendor logos.
**Consequences:** Smart Auto hides system tools, installers/updaters, password managers, VPN/auth helpers, and browsers by default; explicit per-app overrides always win; publication re-checks the Rust gate. Manual remains the default for upgrades.

## ADR-020 — Built-in public Discord Application ID

**Decision:** Embed the public SIGNAL Discord Application ID (`1577898853691293777`) as the default when no custom ID is stored. Store custom overrides as `discord.appId`; `null` means built-in, never unconfigured. Show identity status and reset under **Settings → Discord → Advanced**.
**Why:** Live Discord works out of the box without Developer Portal setup, matching comparable utilities, while preserving an escape hatch for users who need a distinct application identity or artwork namespace.
**Consequences:** No token or secret is involved; Application IDs are public identifiers. Existing custom IDs are preserved on upgrade. Live still requires explicit session arming.
