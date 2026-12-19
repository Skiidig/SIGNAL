# SIGNAL
<img src="public/assets/brand/signal_neutral.png" width="56" alt="SIGNAL Relay symbol">

**Your digital presence, unified.**

SIGNAL is a local-first Windows desktop utility that detects running applications and AI coding agents and publishes one selected, configurable Discord Rich Presence activity. No cloud account. No telemetry. No tokens.

![SIGNAL Overview: OpenCode shown as the current Discord activity, with open apps and today's tracked activity](docs/assets/overview.png)
## Install on Windows
Windows 11 x64 or ARM64. The per-user installer is unsigned; verify downloads against `SHA256SUMS.txt`.

### GitHub Releases
Download the latest from [GitHub Releases](https://github.com/Skiidig/SIGNAL/releases/latest):

| Architecture | Installer | Portable |
| --- | --- | --- |
| x64 | `SIGNAL_2.6.0_x64-setup.exe` | `SIGNAL_2.6.0_x64-portable.zip` |
| ARM64 | `SIGNAL_2.6.0_arm64-setup.exe` | `SIGNAL_2.6.0_arm64-portable.zip` |

The installer is a per-user NSIS package. Extract the portable archive and run `signal.exe --portable` to keep profiles beside the executable (`data\profiles`).

### Scoop
```powershell
scoop bucket add skiidig https://github.com/Skiidig/scoop-bucket
scoop install signal
```
The manifest selects x64 or ARM64 automatically, runs SIGNAL with `--portable`, and persists the `data` directory beside the executable.

### WinGet
```powershell
winget install Skiidig.SIGNAL
```
> WinGet availability is pending initial PR approval. This command is not live yet; use GitHub Releases or Scoop until the manifest is approved.

### First run (zero config)
1. Launch SIGNAL and enable activity sharing in Discord: **User Settings → Activity Privacy → enable current activity sharing**.
2. Open **Overview**, check the preview, then arm **Live Discord**. The built-in public SIGNAL Application ID (`1577898853691293777`) connects with no Developer Portal setup.
3. Optional: **Settings → Discord → Advanced** accepts a custom 17–20 digit public Application ID, including a per-profile override. Clearing the field or choosing **Use built-in SIGNAL ID** restores the default. Never paste a token or secret anywhere.

Publishing is opt-in: saving settings never arms Live, and unattended reconnect requires explicit durable consent. Details: [Discord setup guide](docs/DISCORD-SETUP.md).
## Features
- Detects running desktop apps and coding agents via low-overhead Windows process and foreground-window observation.
- Selects exactly one activity (foreground, active agent, priority, or pinned) behind debounce/hysteresis so presence does not flicker.
- Publishes through Discord Desktop's local IPC pipe only, after explicit live arming. Preview/mock mode never contacts Discord.
- Tracks an offline local activity recap (today / last 7 days, per app) entirely on disk.
- Supports user-defined application profiles and universal apps.

Applications → **Show apps** offers two policies: **Manual** is opt-in only and remains the default for upgrades and existing configs. **Smart Auto** shows open regular apps automatically while a built-in privacy blocklist keeps system tools, installers/updaters, password managers (Bitwarden, 1Password, KeePassXC, Proton Pass), VPN/auth helpers, and browsers hidden by default. Browsers can be included wholesale or allowed individually; per-app allow/mute overrides always win and survive mode switches and restarts. Rows read **Shown automatically**, **Muted**, or **Hidden by Smart Auto**.
### Built-in apps
65 built-in profiles with verified Windows process matching. Baseline detection is process/session based (L1); richer metadata is published only when a supported, user-installed bridge reports it and the matching privacy toggles allow it. See the [integration matrix](docs/INTEGRATION-MATRIX.md) for verified capability levels and limits.

<details>
<summary>View all 65 built-in profiles</summary>

| Category | Built-in profiles |
| --- | --- |
| AI & coding | OpenCode, Codex Desktop, Codex CLI, Antigravity, Command Code, Hermes Agent, DeepSeek Harness, Claude Code, Claude Desktop, Orca, T3 Code, Cursor, Windsurf, Visual Studio Code, VS Code Insiders, Zed, IntelliJ IDEA, WebStorm, PyCharm, RustRover, Android Studio, Visual Studio, Windows Terminal, Warp, Postman, Bruno, Docker Desktop, DBeaver, Sublime Text, Neovim, GitHub Desktop |
| Creative / 3D / CAD / media | Blender, Figma, Photoshop, Illustrator, Premiere Pro, After Effects, DaVinci Resolve, AutoCAD, SketchUp, Revit, Unreal Engine, Unity, Aseprite, Krita, GIMP, OBS Studio, FL Studio, Ableton Live, Audacity |
| Productivity | Obsidian, Notion, Microsoft Word, Microsoft Excel, Microsoft PowerPoint, LibreOffice |
| Browsers | Comet, Zen Browser, Arc, Chrome, Brave, Firefox, Microsoft Edge, Vivaldi, Opera |

Artwork: 14 Tier-1 profiles use Discord Portal asset keys (`app_*`), 50 Tier-2 profiles use static 512×512 PNG icons served from `assets/discord-icons/` via jsDelivr, and RustRover uses the `signal_neutral` fallback. A custom HTTPS icon URL remains available per profile; icons are referenced by URL only and are not bundled into the binary.
</details>

## Privacy at a glance
- **Zero telemetry, zero cloud.** All processing and storage are local. The scoped outbound HTTPS surfaces (passive GitHub Releases update check, dashboard icon previews, Tier-2 icon URLs sent to the local Discord client) are documented in [Privacy](PRIVACY.md).
- **No credentials.** SIGNAL uses only a public Discord Application ID — built-in by default, or an optional user-supplied override. Never a user token, bot token, client secret, password, self-bots, or client injection.
- **No content collection by default.** No window titles, command lines, file paths, file contents, prompts, transcripts, terminal output, browser content, or keystrokes. Opt-in **Rich window context** (off by default) reads only the active foreground title for the selected app, in memory, parsed 100% locally with fail-closed redaction; raw titles are never logged or saved. Recap store: app ID, display label, local date, active seconds only.
- **Opt-in publication.** Saving never arms Live; sessions are armed explicitly, and unattended reconnect also requires durable consent, the publisher lease, and no competing publisher. Payloads are sanitized (paths hidden), logs bounded and redacted, and Pause/Clear withhold SIGNAL's own activity. AMWin-RP detection is process-name only; SIGNAL never terminates, reconfigures, or clears another publisher.

Details: [Privacy](PRIVACY.md) · [Security](SECURITY.md) · [Architecture](docs/ARCHITECTURE.md)
## Limitations
- ARM64 artifacts are built and installer-accepted in CI on a hosted Windows 11 ARM64 runner; no physical Snapdragon testing.
- Release artifacts are unsigned; no code-signing claim is made.
- Discord multi-client arbitration and dynamic titles are undocumented; SIGNAL guarantees only its own activity and can yield while AMWin-RP runs.
- Bridges are user-installed and opt-in; SIGNAL ships L1 detection and never fabricates model, project, reasoning, or session metadata.
- Tray/idle/recap act only while SIGNAL runs; closing to the tray keeps monitoring active until Quit.

<details>
<summary>Architecture</summary>

- **Tauri 2 + Rust backend** (`src-tauri`): process discovery, foreground/session tracking, arbitration, privacy/redaction, Discord IPC transport, config persistence, tray/lifecycle, diagnostics. Windows APIs isolated under `src-tauri/src/platform/windows/`.
- **`signal-core` crate**: pure domain logic — config schema/validation, registry, arbitration, presence building, privacy, Smart Auto eligibility, recap store types. No I/O, no Tauri.
- **React + TypeScript frontend** (`src`): dashboard, Applications, Recap, Settings, Diagnostics views. Never talks to Discord IPC directly; the backend validates every command before it can touch state or disk. Adapters never publish directly; the engine owns the single authoritative activity.
</details>

<details>
<summary>Storage and CLI</summary>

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

Conflicts are rejected, never guessed: `--portable` with `SIGNAL_V21_DATA_ROOT`, or an explicit profile with `SIGNAL_V21_DATA_ROOT`.
</details>

<details>
<summary>Build from source</summary>

Requirements: Windows 11 x64 or ARM64, Node.js 22.12+, Rust 1.92+ (MSVC toolchain), Microsoft C++ Build Tools (Desktop C++ workload), Microsoft Edge WebView2 runtime.
```powershell
npm ci
npm run build
npm test
cargo test -p signal-core
cargo test -p signal --lib --features live-discord -- --test-threads=1
# No-bundle binary (locked/offline):
npm run tauri -- build --no-bundle --features live-discord -- --locked --offline
# Per-user NSIS installer build:
npm run tauri -- build --features live-discord -- --locked --offline
```
Artifacts are unsigned unless you configure signing yourself. Do not use a plain `cargo build --release`: without Tauri's custom-protocol feature the window would try to load `localhost:1420` instead of the embedded frontend.
</details>

See [third-party notices](THIRD-PARTY-NOTICES.md) for dependency and artwork licenses. SIGNAL is released under the [MIT License](LICENSE).
