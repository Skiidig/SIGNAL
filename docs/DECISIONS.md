# Architecture Decisions

Short records of decisions that materially shape SIGNAL. Dates: 3 December 2026; ADR-017 revised and ADR-018 added 4 December 2026.

## ADR-001 — Tauri 2 + Rust + React, MSVC production builds

**Decision:** Use Tauri 2.13, Rust 1.92+, React 19, TypeScript 7, Vite 8, custom CSS. Build with `x86_64-pc-windows-msvc`.  
**Why:** Native Windows APIs and a single local runtime are first-class requirements; Tauri gives a small shell and strict capability model without an Electron-sized runtime. The frontend remains a normal typed React app.  
**Preflight note:** No admin rights were initially available for MSVC Build Tools. A temporary GNU/MinGW Rust toolchain was used only to verify a link; no GNU target or linker override remains in project configuration. The owner installed Build Tools 17.14 and MSVC compilation was re-verified (`msvc ok`).  
**Consequences:** Release builds require MSVC. ARM64 requires the ARM64 MSVC tools and hardware verification.

## ADR-002 — Custom Discord IPC transport instead of a crate

**Decision:** Implement framing, handshake, session state, rate limiting, backoff, and a mockable publisher in `signal-core`; implement the Windows named pipe behind `DiscordTransport`.  
**Why:** The available crates either lack reconnection/rate limiting (`discord-rich-presence`) or impose a 15 s throttle and hide the transport (`discord-presence`). SIGNAL needs exact ownership, deterministic tests, and the ability to label a simulator. The protocol is small and documented.  
**Consequences:** SIGNAL owns protocol correctness and tests. Pipe-server verification and SQOS flags are explicit. Live behavior remains to be verified with an owner app ID.

## ADR-003 — L1 first; do not ship speculative L2

**Decision:** All built-ins ship as L1. No L2 adapter is claimed. L3 is an opt-in bridge.  
**Why:** Research found no verified uninstalled metadata surface that is stable, documented, and privacy-safe. OpenCode's HTTP API is experimental and may require pairing; hook payloads often include prompt content or transcript paths.  
**Consequences:** The UI shows L1 until a fresh bridge report exists. Unavailable metadata is omitted rather than guessed.

## ADR-004 — File bridge, not a local HTTP listener

**Decision:** L3 integrations write a bounded JSON file to `%LOCALAPPDATA%\SIGNAL\bridge\<profile-id>.json`.  
**Why:** A localhost HTTP bridge adds a listening port, CORS/auth decisions, and an attack surface for no MVP benefit. A file bridge is simple to install/remove and supports hook-based tools. Strict schema and forbidden-key rejection constrain what can be written.  
**Consequences:** Any same-user process can write the file. Only bounded, non-sensitive fields are accepted; the writer is not authenticated. The reporter is user-installed and never installed by SIGNAL.

## ADR-005 — One authoritative publisher, one selection

**Decision:** The engine owns a single desired activity. The arbiter returns exactly one profile or none. Adapters never publish.  
**Why:** Multiple writers cause flicker, races, and inaccurate presence. A single publisher makes rate limiting and deduplication correct.  
**Consequences:** Multiple simultaneously running agents are represented as candidates; only one is displayed at a time. Priority and pin are explicit user controls.

## ADR-006 — Local-only, no telemetry or summarization

**Decision:** No network service, analytics, crash upload, or AI-generated activity text.  
**Why:** The product handles private developer activity; a local utility must not invent or exfiltrate context.  
**Consequences:** Diagnostics are local logs only. Owner support requires manual log inspection.

## ADR-007 — AMWin-RP coexistence is user-visible, not automatic

**Decision:** Detect AMWin-RP by process name only; never modify it. Offer an optional auto-pause/yield mode and an emergency pause. Do not promise simultaneous visibility.  
**Why:** Discord does not document multi-client activity arbitration; AMWin refreshes every 5 s. Automatic behavior could silently hide music or cause flicker.  
**Consequences:** Coexistence remains pending a safe live test. The default is independent operation with a clear warning; the owner can choose to pause SIGNAL while AMWin runs.

## ADR-008 — Native window frame + instrument-panel visual language

**Decision:** Use the native Windows frame, near-black/graphite surfaces, off-white type, one copper accent, green only for operational truth, uppercase micro panel titles, hand-written CSS tokens.  
**Why:** The target is a premium native utility, not a web dashboard. Native chrome avoids fake caption buttons and drag-region accessibility issues.  
**Consequences:** No gradients, glass, decorative charts, third-party logos, or remote fonts. The design prototype and implementation share the same direction; the implementation is the source of truth.

## ADR-009 — Seconds for RPC timestamps

**Decision:** Send `timestamps.start` as Unix seconds, matching the official RPC example.  
**Why:** Discord's gateway Activity docs say milliseconds; the RPC example says seconds. pypresence and the official example use seconds.  
**Consequences:** This must be confirmed visually with the owner's live app ID. The model/validation comment records the conflict.

## ADR-010 — Strict configuration with repair-on-load

**Decision:** Schema version 1; bounded fields; strict validation on save; sanitize-on-load with recorded issues; atomic writes; corrupt files are preserved.  
**Why:** A local utility must survive interrupted writes and hand edits without silently accepting unsafe values.  
**Consequences:** Invalid custom profiles or IDs are dropped/clamped with visible diagnostics instead of crashing.

## ADR-011 — Simulated transport is a first-class, labelled mode

**Decision:** Default to mock mode until the owner configures an application ID and explicitly switches to Live. The mock never opens the Discord pipe.  
**Why:** Development and review must work without an app ID, and mock testing must never be presented as live verification.  
**Consequences:** The UI always labels simulated presence. Live publishing is pending owner setup.

## ADR-012 — Narrow Tauri permissions

**Decision:** Grant only `core:event:default`; expose the dashboard exclusively through typed Rust commands. No fs/shell/http plugins.  
**Why:** The WebView only needs to read state, listen for events, and call validated app commands.  
**Consequences:** Window/tray/lifecycle actions live in Rust. New UI features must add a typed command, not a broad plugin permission.

## ADR-013 — Publication revisions are ordered by a gate, not a check

**Decision:** A `PublicationGate` owns the policy revision and an in-flight marker. The engine takes a permit for the revision it built under before any transport dispatch; a config commit bumps the revision under the same mutex and marks a live permit dirty.  
**Why:** A plain "compare revision then send" leaves a check-to-send race in which stale activity can be written after a privacy change is reported applied.  
**Consequences:** No old-revision write can start after the boundary. A write already in flight may complete and is followed by a corrective rebuild or clear; the UI reports `publicationPending` until reconciliation. The engine reads the authoritative config from `AppState` instead of trusting a queued copy.

## ADR-014 — Clear success requires a matching transport acknowledgement

**Decision:** A clear is a serialized request with the target application ID and cause. It remains pending across failures and reconnects until the transport acknowledges the frame; a failed attempt becomes `clearUnconfirmed` and is retryable. A current-policy activity acknowledgement supersedes it by replacement.  
**Why:** A queued request, a successful write, a reconnect or a dashboard read does not prove Discord removed the presence.  
**Consequences:** The publisher keeps the last acknowledged remote state instead of erasing it on failure. The UI shows "Clearing…" only for a real pending request, "Retry clear" for an unconfirmed one, and "Cleared" only after an acknowledgement.

## ADR-015 — Overlapped I/O operations own their kernel-referenced resources

**Decision:** Each named-pipe operation owns a boxed `OVERLAPPED`, an owned buffer, a per-operation event and the pipe handle. A timeout cancels and waits a bounded grace; unresolved operations transfer all of that to a capped reaper that waits for terminal completion.  
**Why:** `CancelIoEx` does not prove completion. Freeing a stack `OVERLAPPED` or borrowed buffer after a deadline is a kernel use-after-free.  
**Consequences:** A timed-out connection is poisoned and never reused. At most four reaper threads exist; if the cap is reached the caller joins the oldest rather than freeing memory early. This is a deliberate fail-closed block under pathological OS behaviour.

## ADR-016 — Emergency pause is an independent in-memory inhibit

**Decision:** Pause is an atomic inhibit, not just `selection.mode`. Config commits while inhibited force `Paused`; only an explicit Resume clears the atomic first. Persistence is best-effort and its failure is returned to the caller while the inhibit stays active.  
**Why:** A stale settings snapshot or a failed disk write must not re-enable broadcasting.  
**Consequences:** Pause survives pinning, discovery, adapter updates and reconnects. A persistence failure is visible and is active for the current run only; the next successful save persists it.

## ADR-017 — Application identity and publication control

**Decision:** Broadcasting uses the validated profile name, configured text and artwork, and enabled bridge metadata. Pause or Clear to withhold presence. A saved application-name opt-out migrates to Paused before the engine starts.

**Why:** The selected application’s identity is the purpose of broadcasting. An application ID has its own registered title and icon, so withholding presence is the reliable user control.

**Consequences:** Only Resume lifts the pause. Discord can ignore the optional title or fall back to the application registered for the effective ID. A title rejection retries once without it for the process. A rate limit does not disable dynamic titles.

## ADR-018 — Dashboard artwork is bundled-only

**Decision:** The dashboard renders only bundled SIGNAL assets (the neutral mark) and generated initials. The native command inventory ends at `quit_app` and contains no command that reads an artwork directory or returns a local image.
**Why:** Reading owner-local image files expanded the attack surface and mixed personal-use vendor artwork into the dashboard. Discord artwork keys are payload identifiers and do not require local file access.
**Consequences:** Configured keys cannot select a local file, remote URL or data URL for dashboard rendering. A missing bundled asset falls back to initials. The production CSP keeps images same-origin.

## ADR-019 — SIG-01 Scope Reset: AI Agent Discord Rich Presence Companion (4 December 2026)

**Decision:** Park the Universal Windows Application Discovery initiative (`SIG-UNI-*`) and return SIGNAL's active product scope to an **AI Agent Discord Rich Presence Companion** (OpenCode, Codex, Antigravity, and other explicitly supported AI coding agents; Discord Rich Presence; dynamic application titles; custom artwork; session timers; existing privacy & safety controls; premium desktop UI/UX). Designate branch `fix/sig-002-hardening` as the canonical development line.
**Why:** `SIG-UNI-002AV-FINAL` left `G1-O` `BLOCKED` (P7 friendly-name grading at `9/16` = `56.25%` < `80%`, plus missing root-PID/PPID provenance for P5 multi-instance and launcher/child separation), while SIGNAL already has a hardened, live-validated AI-agent production core (`SIG-008`, `SIG-009V`, `SIG-011I` `a36be25`, and `cace177` snake_case artwork wire fix).
**Consequences:** `ADR-001` through `ADR-018` remain in full effect (`PublicationGate`, `OVERLAPPED` I/O reaper, atomic pause inhibit, clear-own, log/path redaction, narrow `core:event:default` capabilities, and bundled-only artwork CSP). All `SIG-UNI-*` research, `experiments/sig-uni-002a/` PoCs, and commits are preserved intact without marking `G1-O` passed. Active execution follows `SIG-01` through `SIG-05` in `docs/ROADMAP.md`.

---

## Product Decisions (OD-01 through OD-17 — Parked `SIG-UNI` Archive, 4 December 2026)

The owner approved `SIG-PRD-001` (v1.1), `OD-01` through `OD-17` subject to their documented conditions, G0 product approval, and offline `SIG-UNI-002A` PoCs on 4 December 2026. On 4 December 2026 (`SIG-UNI-002AV`), the owner explicitly approved deferring **P6** (installed catalog), **P8** (native icons — ship initials/category fallback), **P10** (positive hosted UWP attribution — preserve fail-closed suppression of unresolved hosts), and **P1** (external HTTPS artwork post-MVP), and splitting **G1** into **`G1-O`** (offline engineering validation) and **`G1-D`** (live Discord validation). **Live Discord PoCs remain explicitly NOT authorized.** `ADR-017` and `ADR-018` remain authoritative for v0.1.0 until superseding ADRs (`ADR-019` for per-app consent & privacy payload controls; `ADR-020` for any future constrained native icon pipeline) are enacted in `SIG-UNI-003`.

| ID | Topic | Options | Approved Default (Conditional) | Blocking Gate / Milestone | Status |
|---|---|---|---|---|---|
| `OD-01` | Discord identity policy | (a) Dynamic third-party titles; (b) conservative SIGNAL title + `"Using <App>"`; (c) both with setting | Dynamic titles permitted in supervised private beta after `P2` compatibility & policy gates; conservative SIGNAL fallback mandatory. Public 1.0 default requires policy/counsel validation. | `SIG-UNI-003` (beta) / `SIG-REL-001` (`G5`) | **Approved (conditional on P2 & policy/counsel)** |
| `OD-02` | Artwork delivery | (a) Discord-hosted uploaded assets + category/neutral; (b) external HTTPS CDN; (c) both | Discord-hosted uploaded assets (`(a)`) for MVP; external HTTPS CDN (`P1`) **deferred post-MVP** (4 Dec 2026). | `SIG-UNI-003` / `G1-D` | **Approved (`P1` deferred post-MVP)** |
| `OD-03` | Third-party logos | (a) Category glyphs/neutral only; (b) curated logos with permission; (c) user-supplied | Ship **initials/category fallback** in SIGNAL UI (`P8` native icons **deferred** 4 Dec 2026); category glyphs and `signal_neutral` for Discord remote artwork until third-party logo permissions are resolved. | `SIG-UNI-003` / `SIG-REL-001` | **Approved (`P8` deferred; initials/category fallback)** |
| `OD-04` | Public Discord App ID ownership | (a) Dedicated SIGNAL-owned project App ID; (b) owner personal App ID | Dedicated SIGNAL-owned public Discord Application ID embedded as build-time default (no tokens/secrets; separate from personal test IDs). | `SIG-UNI-002A` (test) / `SIG-REL-001` (`G5`) | **Approved (conditional on owner App ID provisioning)** |
| `OD-05` | Public license | MIT, Apache-2.0, GPL-3.0, dual, other | MIT license, conditional on dependency & license audit before public source release. | `SIG-REL-001` (`G5`) | **Approved (conditional on dep/license audit)** |
| `OD-06` | Code signing | (a) Sign public releases; (b) unsigned controlled beta | Unsigned controlled private beta; code signing required before public release. | `SIG-REL-001` (`G5`) | **Approved (conditional on signing at G5)** |
| `OD-07` | Windows 10 support | (a) Windows 11 x64 first; (b) Windows 10 + 11 | Windows 11 x64 first; do not claim Windows 10 support until separately validated. | `SIG-QA-001` / Post-MVP | **Approved (conditional — no Win10 claim)** |
| `OD-08` | Installed catalog in MVP | (a) Running-first only; (b) include Start Menu + MSIX catalog | **Running-first only (`P6` deferred 4 Dec 2026).** Do not ship Start Menu/MSIX catalog until P6 containment, bounded traversal, provider error tracking, independent scoring, and `≤2 s` cold scan re-entry pass. | `SIG-UNI-002B` (running-first) | **Approved (`P6` deferred; running-first)** |
| `OD-09` | Session timer default | (a) ON after approval; (b) OFF by default | Session timer ON after approval (`"Open for"`), independently configurable globally and per app. | `SIG-UNI-003` | **Approved (conditional on P11-verify)** |
| `OD-10` | App-name sharing default | (a) ON after explicit informed approval; (b) OFF until separate opt-in | App-name sharing enabled only following explicit, informed per-app approval, with independent global `"Share app names"` master toggle (when OFF, forces §4.1.1 neutral suppression). | `SIG-UNI-003` | **Approved (conditional on P11-verify)** |
| `OD-11` | L3 metadata bridge | (a) Preserve existing opt-in bridge; (b) remove; (c) expand | Preserve existing opt-in file bridge as advanced-only; no expansion or auto-install in MVP. | `SIG-UNI-003` | **Approved (conditional — advanced-only)** |
| `OD-12` | AMWin-RP auto-pause default | (a) OFF by default; (b) ON when detected | Auto-pause OFF by default (user opt-in); preserve detect-only non-interference. | `SIG-UI-001` | **Approved (conditional — non-interference)** |
| `OD-13` | Startup default | (a) OFF; (b) ON | Startup OFF by default; explicit user toggle only. | `SIG-UI-001` | **Approved (OFF)** |
| `OD-14` | Dynamic-name fallback copy | (a) `"Using <App>"`; (b) generic `"Active"`; (c) omit details | `"Using <App>"` in `details` when app-name sharing is permitted; generic `"Active"` or omitted details otherwise. | `SIG-UNI-003` | **Approved (conditional on P2 & privacy matrix)** |
| `OD-15` | Update mechanism | (a) Manual download; (b) auto-update | No automatic updates in MVP (manual download + release notes). | `SIG-REL-001` | **Approved (manual in MVP)** |
| `OD-16` | Public release channel | (a) GitHub Releases; (b) own site; (c) both | Defer decision to `G5` (`SIG-REL-001`); no impact on MVP engineering. | `SIG-REL-001` (`G5`) | **Approved (deferred to G5)** |
| `OD-17` | Windows 11 ARM64 timing | (a) Post-MVP after hardware verification; (b) parallel | ARM64 runtime support deferred post-MVP until native Snapdragon hardware verification is available (source compatibility maintained). | Post-MVP | **Approved (conditional — source-compat only)** |
