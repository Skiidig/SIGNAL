# SIGNAL

![SIGNAL Relay symbol](public/assets/brand/signal_neutral.png)

**Your digital presence, unified.**

SIGNAL is a local-first Windows desktop utility that detects running applications and AI
coding agents and publishes one selected, configurable Discord Rich Presence activity.
No cloud account. No telemetry. No tokens.

Version `2.6.0` works out of the box: the public SIGNAL Discord Application ID
(`1577898853691293777`) is built in, so Live presence needs no Discord Developer Portal
application. A custom 17–20 digit Application ID remains available under
**Settings → Discord → Advanced** for users who want a separate Discord identity, with a
one-click **Use built-in SIGNAL ID** reset. SIGNAL never asks for a bot token, client
secret, password, or user token.

## Install on Windows

Windows 11 x64 or ARM64. The per-user installer is unsigned; verify release downloads
against `SHA256SUMS.txt`.

### GitHub Releases

Download the latest artifacts from
[GitHub Releases](https://github.com/Skiidig/SIGNAL/releases/latest):

| Architecture | Installer | Portable |
| --- | --- | --- |
| x64 | `SIGNAL_2.6.0_x64-setup.exe` | `SIGNAL_2.6.0_x64-portable.zip` |
| ARM64 | `SIGNAL_2.6.0_arm64-setup.exe` | `SIGNAL_2.6.0_arm64-portable.zip` |

The installer is a per-user NSIS package. Extract the portable archive and run
`signal.exe --portable` to keep profiles beside the executable (`data\profiles`).

### Scoop

```powershell
scoop bucket add skiidig https://github.com/Skiidig/scoop-bucket
scoop install signal
```

The manifest selects x64 or ARM64 automatically, runs SIGNAL with `--portable`, and
persists the `data` directory beside the executable.

### WinGet

```powershell
winget install Skiidig.SIGNAL
```

> WinGet availability is pending initial PR approval. This command is not live yet;
> use GitHub Releases or Scoop until the manifest is approved.

### First run (zero config)

1. Launch SIGNAL and enable activity sharing in Discord: **User Settings → Activity
   Privacy → enable current activity sharing**.
2. Open **Overview**, check the preview, then arm **Live Discord** in SIGNAL. The built-in
   public SIGNAL Application ID connects with no Developer Portal setup.
3. Optional: **Settings → Discord → Advanced** accepts a custom 17–20 digit public
   Application ID. Never paste a token or secret anywhere.

Publishing is still opt-in: saving settings never arms Live, and unattended reconnect
requires explicit durable consent. Details: [Discord setup guide](docs/DISCORD-SETUP.md).

## What it does

- Detects running desktop apps and coding agents with low-overhead Windows process and
  foreground-window observation.
- Selects exactly one activity (foreground, active agent, priority, or pinned) behind
  debounce/hysteresis so presence does not flicker.
- Publishes through Discord Desktop's local IPC pipe only, after explicit live arming.
  Preview/mock mode never contacts Discord.
- Tracks an offline local activity recap (today / last 7 days, per app) entirely on disk.
- Supports user-defined application profiles and universal apps.

### Smart Auto

Applications → **Show apps** offers two policies:

- **Manual** — opt-in only; only apps you enable appear on Discord. This remains the
  default for upgrades and existing configs.
- **Smart Auto** — open regular apps appear automatically while a built-in privacy
  blocklist keeps system tools, installers/updaters, password managers (Bitwarden,
  1Password, KeePassXC, Proton Pass), VPN/auth helpers, and browsers hidden by default.
  Browsers can be included wholesale or allowed individually; per-app allow/mute
  overrides always win and survive mode switches and restarts.

Rows read **Shown automatically**, **Muted**, or **Hidden by Smart Auto**.

### Built-in apps

65 built-in profiles with verified Windows process matching:

| Category | Built-in profiles |
| --- | --- |
| AI & coding | OpenCode, Codex Desktop, Codex CLI, Antigravity, Command Code, Hermes Agent, DeepSeek Harness, Claude Code, Claude Desktop, Orca, T3 Code, Cursor, Windsurf, Visual Studio Code, VS Code Insiders, Zed, IntelliJ IDEA, WebStorm, PyCharm, RustRover, Android Studio, Visual Studio, Windows Terminal, Warp, Postman, Bruno, Docker Desktop, DBeaver, Sublime Text, Neovim, GitHub Desktop |
| Creative / 3D / CAD / media | Blender, Figma, Photoshop, Illustrator, Premiere Pro, After Effects, DaVinci Resolve, AutoCAD, SketchUp, Revit, Unreal Engine, Unity, Aseprite, Krita, GIMP, OBS Studio, FL Studio, Ableton Live, Audacity |
| Productivity | Obsidian, Notion, Microsoft Word, Microsoft Excel, Microsoft PowerPoint, LibreOffice |
| Browsers | Comet, Zen Browser, Arc, Chrome, Brave, Firefox, Microsoft Edge, Vivaldi, Opera |

Artwork: 14 Tier-1 profiles use Discord Portal asset keys (`app_*`), 50 Tier-2 profiles
use static 512×512 PNG icons served from `assets/discord-icons/` via jsDelivr, and
RustRover uses the `signal_neutral` fallback. A custom HTTPS icon URL remains available
per profile; icons are referenced by URL only and are not bundled into the binary.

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
  arbitration, presence building, privacy, Smart Auto eligibility, and the recap store
  types. No I/O, no Tauri.
- **React + TypeScript frontend** (`src`): dashboard, Applications, Recap, Settings, and
  Diagnostics views. The frontend never talks to Discord IPC directly; every command is
  validated by the backend before it can touch state or disk.

Adapters never publish directly. The engine owns the single authoritative activity.

## Privacy guarantees

- **Zero telemetry, zero cloud dependency.** All processing and storage are local. The
  narrowly scoped outbound HTTPS surfaces (passive GitHub Releases update check, dashboard
  icon previews, and Tier-2 icon URLs sent to the local Discord client) are documented in
  [Privacy](PRIVACY.md).
- **No credential handling.** SIGNAL uses only a public Discord Application ID — by default
  the built-in public SIGNAL ID, or an optional user-supplied override. Never a user token,
  bot token, client secret, password, self-bots, or client injection.
- **No content collection by default.** SIGNAL does not read window titles, command lines,
  file paths, file contents, prompts, transcripts, terminal output, browser content, or
  keystrokes. Opt-in **Rich window context** in Settings → Privacy is off by default; when you
  enable it and a granular toggle, SIGNAL reads only the active foreground window title for
  the selected app in memory, parses it 100% locally with fail-closed redaction, and never
  logs or saves raw titles. The recap store contains only app ID, display label, local date,
  and active seconds.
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
| `signal.exe` | Default production profile (`daily`) in LocalAppData |
| `--profile <id>` | Reusable profile `<id>` in LocalAppData |
| `--preview-profile <id>` | Backward-compatible alias for `--profile` |
| `--portable` | Profiles beside the executable: `<exe_dir>\data\profiles` |
| `--isolation-report` | Read-only storage/transport report (`data_root_mode`, paths, kernel names); creates nothing |

Conflicts are rejected, never guessed: `--portable` with `SIGNAL_V21_DATA_ROOT`, or an
explicit profile with `SIGNAL_V21_DATA_ROOT`.

## Build from source

Requirements: Windows 11 x64 or ARM64, Node.js 22.12+, Rust 1.92+ (MSVC toolchain),
Microsoft C++ Build Tools (Desktop C++ workload), and the Microsoft Edge WebView2 runtime.

```powershell
npm ci
npm run build
npm test
cargo test -p signal-core
cargo test -p signal --lib --features live-discord -- --test-threads=1
```

No-bundle binary (locked/offline):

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

## Discord Live configuration

1. The built-in SIGNAL Application ID is used automatically when no custom ID is saved.
2. **Optional:** enter a custom 17–20 digit public Application ID under **Settings →
   Discord → Advanced**, or a per-profile override for a distinct identity. Clearing the
   field or choosing **Use built-in SIGNAL ID** restores the default.
3. Preview the exact outgoing activity, then arm live publication for the session. Grant
   durable consent only if you want eligible relaunches to reconnect automatically.

Step-by-step and troubleshooting: [Discord setup guide](docs/DISCORD-SETUP.md)

## Limitations

- Windows ARM64 release artifacts are built and installer-accepted in CI on a hosted
  Windows 11 ARM64 runner; physical Snapdragon hardware testing has not been performed.
- Release artifacts are currently unsigned; no code-signing claim is made.
- Discord's multi-client arbitration and dynamic activity titles are undocumented; SIGNAL
  guarantees only its own activity and can yield while AMWin-RP is running.
- Installed metadata bridges are user-installed and opt-in; SIGNAL ships L1 detection and
  never fabricates model, project, reasoning, or session metadata.
- The tray/idle/recap behaviors only act while SIGNAL is running; closing to the tray keeps
  monitoring active until Quit.

See [third-party notices](THIRD-PARTY-NOTICES.md) for dependency and artwork licenses.
SIGNAL is released under the [MIT License](LICENSE).
