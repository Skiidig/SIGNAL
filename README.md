# SIGNAL

![SIGNAL Relay symbol](public/assets/brand/signal_neutral.png)

**Your digital presence, unified.**

SIGNAL is a lightweight, local-first Windows companion for Discord Rich Presence. Its Relay symbol marks the dashboard, tray and neutral presence artwork. SIGNAL detects running coding agents and desktop apps, then shares one selected activity when Live Discord is enabled. Choose foreground, coding-agent, priority or pinned selection. Preview the outgoing activity and use **Pause** or **Clear** from Overview to withhold SIGNAL's activity.

## Supported applications

| Category | Built-in detection profiles |
| --- | --- |
| AI coding tools | OpenCode, Codex Desktop, Codex CLI, Google Antigravity, Command Code, Hermes Agent, DeepSeek Harness, Claude Code and Orca |
| Desktop apps | Visual Studio Code, Blender, Figma, GitHub Desktop and Comet |

Add other apps under **Agents → Add agent** using the executable name. Built-in profiles primarily use process detection and session timing (L1). A supported, user-installed metadata bridge can report model, reasoning and coarse task state when the agent exposes those fields. Availability depends on the installed application and its supported integration surface.

## Run from source

Use Windows 11 x64 with Microsoft Edge WebView2, Node.js 22.12 or later, Rust 1.92 or later with the Windows MSVC toolchain, and Microsoft C++ Build Tools with the Desktop C++ workload.

```powershell
npm ci
npm run tauri dev
```

SIGNAL starts in **Preview mode**. To share activity, create your own Discord application and enter its **Application ID** under **Settings → Connection → Public App ID**. Click **Save App ID**, select **Live Discord**, and enable activity sharing in Discord Desktop. See the [Discord setup guide](docs/DISCORD-SETUP.md) for details and optional artwork.

## Privacy and local processing

The Rust backend tracks Windows processes, selects activity and validates outgoing fields. React renders the dashboard in Tauri's WebView2 window. In Live Discord mode, SIGNAL passes the selected activity to Discord Desktop over a local named pipe. Configuration, bounded redacted logs and optional bridge reports stay on disk. SIGNAL uses no telemetry or Discord credentials and collects no prompts, transcripts or project paths for presence. Preview mode sends no activity. See [Privacy](PRIVACY.md), [Architecture](docs/ARCHITECTURE.md) and [Security](docs/SECURITY.md).

## Current limitations

- The target is Windows 11 x64. ARM64 runtime support is unverified.
- Discord may fall back to the registered application name when it ignores the dynamic title. Multi-client arbitration is undocumented. SIGNAL can pause when it recognizes another Discord Rich Presence client and clears only its own activity.
- This repository contains source code and neutral Relay artwork. Build locally using the instructions above.

## Stack and tests

SIGNAL uses Tauri 2, Rust, native Windows APIs, React, TypeScript, Vite and CSS. Run `npm run verify` for the frontend build and tests. After the frontend build, run `cargo test --workspace --locked` for the Rust tests. Run `npm run test:e2e` with Microsoft Edge installed for browser coverage.

SIGNAL is licensed under the [MIT License](LICENSE). Bundled fonts and dependencies retain their respective licenses. See [third-party notices](THIRD-PARTY-NOTICES.md).
