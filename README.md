# SIGNAL

![SIGNAL Relay symbol](public/assets/brand/signal_neutral.png)

**Your digital presence, unified.**

SIGNAL is a local-first Windows desktop utility that detects running applications and AI
coding agents and publishes one selected, configurable Discord Rich Presence activity.
No cloud account. No telemetry. No tokens.

## What it does

- Detects running desktop apps and coding agents with low-overhead Windows process and
  foreground-window observation.
- Selects exactly one activity (foreground, active agent, priority, or pinned) behind
  debounce/hysteresis so presence does not flicker.
- Publishes through Discord Desktop's local IPC pipe only, after explicit live arming.
  Preview/mock mode never contacts Discord.
- Tracks an offline local activity recap (today / last 7 days, per app) entirely on disk.
- Supports user-defined application profiles and owner-approved universal apps.

## Supported applications

| Category | Built-in detection profiles |
| --- | --- |
| AI coding tools | OpenCode, Codex Desktop, Codex CLI, Google Antigravity, Command Code, Hermes Agent, DeepSeek Harness, Claude Code and Orca |
| Desktop apps | Visual Studio Code, Blender, Figma, GitHub Desktop and Comet |

Baseline detection is process/session based (L1). Richer metadata (model, reasoning, task
state) is published only when a supported, user-installed bridge reports it and the matching
privacy toggles allow it. See the [integration matrix](docs/INTEGRATION-MATRIX.md) for
verified capability levels and limits.

## Architecture

- **Tauri 2 + Rust backend** (`src-tauri`): process discovery, foreground tracking, session
  tracking, arbitration, privacy/redaction, Discord IPC transport, config persistence,
  tray/lifecycle, and diagnostics. Windows-specific APIs are isolated under
  `src-tauri/src/platform/windows/`.
- **`signal-core` crate**: pure domain logic — config schema/validation, registry,
  arbitration, presence building, privacy, and the recap store types. No I/O, no Tauri.
- **React + TypeScript frontend** (`src`): dashboard, Applications, Recap, Settings, and
  Diagnostics views. The frontend never talks to Discord IPC directly; every command is
  validated by the backend before it can touch state or disk.

Adapters never publish directly. The engine owns the single authoritative activity.

## Privacy guarantees

- **Zero telemetry, zero cloud dependency.** All processing and storage are local.
- **No credential handling.** SIGNAL uses only the public Discord Application ID. Never a
  user token, bot token, client secret, password, self-bots, or client injection.
- **No content collection.** SIGNAL does not read window titles, command lines, file paths,
  file contents, prompts, transcripts, terminal output, browser content, or keystrokes.
  The recap store contains only app ID, display label, local date, and active seconds.
- **Publication is opt-in.** Saving settings never arms live mode; a session must be armed
  explicitly, and unattended reconnect additionally requires durable consent, the publisher
  lease, and no competing publisher.
- **Redacted by default.** Payload text is sanitized (paths hidden), logs are bounded and
  redacted, and Pause/Clear withhold SIGNAL's own activity at any time. Detection of the
  separate AMWin-RP client is process-name only; SIGNAL never terminates, reconfigures, or
  clears another publisher.

Details: [Privacy](PRIVACY.md) · [Security](SECURITY.md) · [Architecture](docs/ARCHITECTURE.md)

## Storage and CLI

Default storage (LocalAppData):

```text
%LOCALAPPDATA%\SIGNAL\
  profiles\profile-<id>\   config\  data\  logs\  bridge\  webview\
  runs\run-<id>\           disposable runs
```

| Invocation | Behavior |
| --- | --- |
| `signal-v21.exe` | Default production profile (`daily`) in LocalAppData |
| `--profile <id>` | Reusable profile `<id>` in LocalAppData |
| `--preview-profile <id>` | Backward-compatible alias for `--profile` |
| `--portable` | Profiles beside the executable: `<exe_dir>\data\profiles` |
| `--isolation-report` | Read-only storage/transport report (`data_root_mode`, paths, kernel names); creates nothing |
| `SIGNAL_V21_DATA_ROOT=<...>\runs\run-<id>` | Disposable run root (tests/benchmarks) |

Conflicts are rejected, never guessed: `--portable` with `SIGNAL_V21_DATA_ROOT`, or an
explicit profile with `SIGNAL_V21_DATA_ROOT`.

## Install on Windows

Native Windows x64 and ARM64 release artifacts are published on the
[v2.1.0 release](https://github.com/Skiidig/SIGNAL/releases/tag/v2.1.0):

- **x64:** `SIGNAL_2.1.0_x64-setup.exe` (per-user NSIS installer) or `SIGNAL_2.1.0_x64-portable.zip`
- **Native ARM64:** `SIGNAL_2.1.0_arm64-setup.exe` (per-user NSIS installer) or `SIGNAL_2.1.0_arm64-portable.zip`

Install the portable build with [Scoop](https://scoop.sh/):

```powershell
scoop bucket add skiidig https://github.com/Skiidig/scoop-bucket
scoop install skiidig/signal
```

The Scoop manifest selects the matching architecture automatically, runs SIGNAL with
`--portable`, and persists the `data` directory beside the executable (`data\profiles`).

## Build from source

Requirements: Windows 11 x64, Node.js 22.12+, Rust 1.92+ (MSVC toolchain), Microsoft C++
Build Tools (Desktop C++ workload), and the Microsoft Edge WebView2 runtime.

```powershell
npm ci
npm run build
npm test
cargo test -p signal-core
cargo test -p signal --lib --features live-discord -- --test-threads=1
```

No-bundle binary (used by `scripts/deploy-daily.ps1`; locked/offline):

```powershell
npm run tauri -- build --no-bundle --features live-discord -- --locked --offline
```

Per-user NSIS installer build:

```powershell
npm run tauri -- build --features live-discord -- --locked --offline
```

Artifacts are unsigned unless you configure signing yourself. Do not use a plain
`cargo build --release`: without Tauri's custom-protocol feature the window would try to
load `localhost:1420` instead of the embedded frontend.

## Configure live Discord

1. Create a Discord application in the Developer Portal and save only its **public
   Application ID** in SIGNAL Settings. Never paste a token or secret anywhere.
2. Configure per-profile IDs/artwork if you want distinct identities.
3. Preview the exact outgoing activity, then arm live publication for the session.
   Grant durable consent only if you want eligible relaunches to reconnect automatically.

Step-by-step: [Discord setup guide](docs/DISCORD-SETUP.md) ·
[Install guide](docs/release/INSTALL.md)

## Limitations

- Windows ARM64 release artifacts are built and installer-accepted in CI on a hosted
  Windows 11 ARM64 runner; physical Snapdragon hardware testing has not been performed.
- Discord's multi-client arbitration and dynamic activity titles are undocumented; SIGNAL
  guarantees only its own activity and can yield while AMWin-RP is running.
- Installed metadata bridges are user-installed and opt-in; SIGNAL ships L1 detection and
  never fabricates model, project, reasoning, or session metadata.
- The tray/idle/recap behaviors only act while SIGNAL is running; closing to the tray keeps
  monitoring active until Quit.

See [third-party notices](THIRD-PARTY-NOTICES.md) for dependency licenses. SIGNAL itself
has no public source license.
