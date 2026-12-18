# Application Integration Matrix

Verified: 3 December 2026 on Windows 11 build 26300 x64, medium integrity; publication scope updated 4 December 2026; catalog expanded to 65 built-ins with Smart Auto and the built-in public SIGNAL Application ID for v2.4.x (18 December 2026). Detection evidence is read-only process/install inspection plus live native runs. Capability levels describe what the shipped code can prove **now**, not what could be built later.

## 1. Definitions

| Level | Meaning in SIGNAL |
|---|---|
| **L1** | Verified process detection and session timing. No application metadata. |
| **L2** | Verified workspace/activity metadata from a documented local surface requiring no installed plugin. |
| **L3** | Verified model/reasoning/session metadata from an explicit, user-installed hook, plugin, or event bridge. |

**No L2 adapter is shipped.** No target had a documented, stable, safely usable L2 surface. OpenCode's local HTTP/SSE API is experimental and can require pairing; it was not used. The only advanced path is the opt-in L3 bridge.

The UI shows the currently verified level, not a ceiling. A profile with an enabled but missing/stale bridge remains L1.

## 2. Matrix

| Application | Detection method | Current level | Optional L3 evidence | Required configuration | Security notes | Known limitations | Evidence |
|---|---|---|---|---|---|---|---|
| **OpenCode** | `OpenCode.exe`, `opencode.exe`, `opencode-pty.exe`; grouped by profile | **L1 verified live** | Plugin events can supply model/session/state via `signal-bridge.mjs` | Enable Metadata bridge for OpenCode; install a user plugin that calls the reporter | Never read event content, tool args, diffs, or titles; only whitelisted fields are written | Desktop and CLI group into one session; multiple simultaneous instances are not separated at L1 | 7 live processes; unit/E2E bridge fixture |
| **Codex (desktop)** | `ChatGPT.exe` with path `\OpenAI.Codex_*\app\` | **L1 verified live** | Codex hooks supply `session_id`, event, and model (documented); bridge prepared | Enable bridge for Codex; add an official reviewed hook calling the reporter | Drop `cwd`, transcripts, tool input, messages | Dynamic title is **`Codex`**; app is the ChatGPT executable, so L1 does not prove Codex is the active panel | 13 live processes; path constraint test; payload test |
| **Codex CLI** | `codex.exe` outside the desktop package | **L1 conditional** | Hooks/legacy `notify`; bridge prepared | Only if a standalone install exists; enable bridge | Never use the desktop's bundled helper as a CLI signal | No standalone CLI was installed; bundled helper is explicitly excluded | Path-exclusion unit test |
| **Antigravity** | `Antigravity.exe` | **L1 installed, inferred** | Documented lifecycle hooks with `conversationId`, `modelName`; bridge prepared | Enable bridge; install approved hook | Drop `workspacePaths`, `transcriptPath`, `lastUserInput` | Not running during verification; no hooks installed | Install path + Start Menu target |
| **Command Code** | `Command Code.exe` | **L1 installed, inferred** | Hooks supply session/event; **no model field**; bridge prepared | Enable bridge; install approved hook | Drop transcript/tool input; L3 cannot claim a model | CLI is `node.exe` and L1-blind; desktop hook support not verified | Install path + MSIX/registry listing |
| **Hermes Agent** | `Hermes Agent.exe` | **L1 installed, inferred** | Python/shell hooks supply `session_id`, `model`, `provider`; bridge prepared | Enable bridge; install approved hook with consent | LLM hooks can carry full content; reporter discards it | Desktop was not running; no hook installed | MSIX manifest evidence |
| **DeepSeek Harness** | `DeepSeek Harness.exe` | **L1 installed, inferred** | No documented external contract verified | — | Do not probe its private authenticated Host or logs | `dsh` CLI is `node.exe` and L1-blind; no L2/L3 claimed | Install path + architecture docs |
| **Claude Code** | `claude.exe` excluding Claude Desktop's `AnthropicPBC.Claude_*` MSIX | **L1 profile, not installed** | Documented hooks and statusline; bridge prepared | Install Claude Code; enable bridge; add reviewed hook | Drop `cwd`, transcripts, prompts, assistant messages | Not installed on this machine; Claude Desktop must never be mislabelled | Exclusion unit test + absence checks |
| **Orca** | `Orca.exe` (desktop install and daemon-host profiles) | **L1 installed and running** | None claimed; hosted agents keep their own profiles | — | No model, reasoning, agent, prompt or transcript metadata is inferred | All Orca.exe processes group into one app; hosted CLI agents produce their own separate entries | Live process paths + registry/discovery tests |
| **Visual Studio Code** | `Code.exe` | **L1 verified live** | Not implemented; extension would be custom | — | No workspace/editor metadata is read | Integrated terminals hosting agents are not attributed at L1 | Live process tree |
| **Blender** | `blender.exe` | **L1 installed, inferred** | No automatic metadata surface | — | Do not read scene files | Launcher exits; main process is matched | Steam library install |
| **Figma** | `Figma.exe` | **L1 installed, inferred** | Plugin only while open; not automatic | — | No Figma plugin used | No document/file metadata | Squirrel app layout |
| **GitHub Desktop** | `GitHubDesktop.exe` | **L1 installed, inferred** | None documented | — | Bundled `git.exe` are helpers and are ignored | No repository name is ever read | Install path |
| **Comet** | `comet.exe` | **L1 verified live** | None documented | — | No remote debugging, DevTools, or browser content | 25-process Chromium tree grouped as one app | Live process tree |
| **Custom profile** | User executable name + optional path includes/excludes | **L1** | None | Add a custom profile in Applications | No regex, no command lines, no broad path reads | User must provide the executable name | Vitest/Playwright + Rust validation tests |

### v2.4 expanded catalog (51 additional profiles)

These profiles are L1 process-only detection with no L3 bridge. Fifty use static Tier-2 CDN
icons from `assets/discord-icons/`; RustRover falls back to `signal_neutral`. All participate
in Smart Auto's default blocklist for system tools, installers/updaters, password managers,
VPN/auth helpers, and browsers; Manual mode remains opt-in.

| Group | Profiles |
| --- | --- |
| AI & coding | T3 Code, Claude Desktop, Cursor, Windsurf, Visual Studio Code Insiders, Zed, IntelliJ IDEA, WebStorm, PyCharm, RustRover, Android Studio, Visual Studio, Windows Terminal, Warp, Postman, Docker Desktop, DBeaver, Bruno, Sublime Text, Neovim |
| Creative / 3D / CAD / media | Adobe Photoshop, Adobe Illustrator, Adobe Premiere Pro, Adobe After Effects, DaVinci Resolve, AutoCAD, SketchUp, Revit, Unreal Engine, Unity, Aseprite, Krita, GIMP, OBS Studio, FL Studio, Ableton Live, Audacity |
| Productivity | Obsidian, Notion, Microsoft Word, Microsoft Excel, Microsoft PowerPoint, LibreOffice |
| Browsers | Zen Browser, Arc, Google Chrome, Brave, Firefox, Microsoft Edge, Vivaldi, Opera |

## 3. What is actually verified

- **Live process detection:** OpenCode (desktop + CLI), Codex Desktop (`ChatGPT.exe` + helpers), Discord, AMWin-RP, and earlier VS Code/Comet runs.
- **Native session timing:** process creation time preserved across focus changes; presence showed 1 h 07 m while OpenCode was running.
- **Native group tracking:** 7 OpenCode processes and 11 Codex processes aggregated into one row each.
- **L3 bridge path:** a controlled fresh report upgraded OpenCode to L3 and displayed the test model; a report containing a forbidden `prompt` field was rejected, the profile fell back to L1, and no prompt text appeared in presence or logs.
- **No L2 claim:** no app is shown as L2 in the product.

## 4. User-installed L3 procedure

1. Open **Applications** in SIGNAL and select the application.
2. Enable **Use local metadata bridge**. This is off by default.
3. Install a hook/plugin from the application's official mechanism. SIGNAL does not do this.
4. Have the hook call:

```powershell
node "integrations\bridge\signal-bridge.mjs" --profile <profile-id>
```

The reporter reads the hook JSON on stdin, extracts only session/model/state/reasoning, and writes `%LOCALAPPDATA%\SIGNAL\bridge\<profile-id>.json` atomically. It drops prompts, paths, transcripts, tool content, and every other field. Use `--remove` to delete the report when the session ends.

5. Verify SIGNAL shows **Live metadata** and the profile level becomes L3.
6. Removal: remove the hook/plugin from the application's configuration, run the reporter with `--remove`, and disable the bridge in SIGNAL. No agent global configuration was modified by SIGNAL.

Exact vendor config syntax is deliberately not fabricated here. Use each vendor's official hook/plugin documentation and the command above. The bridge accepts only the whitelisted fields described in [the security guide](SECURITY.md#7-bridge-security).

## 5. Test evidence

These results are from the recorded checkpoints; the current release has separate acceptance checks. Suite counts are intentionally omitted rather than presented as current.

| Check | Result |
|---|---|
| Rust unit tests (core + Windows) | Passing at the recorded checkpoints; suites have expanded with v2.4 Smart Auto and catalog coverage |
| Bridge reporter tests | Whitelist and forbidden-field rejection tests passing |
| Native CDP check | OpenCode/Codex detected; L1 presence; L3 fixture upgrade; forbidden-field rejection; no console errors |
| UI interaction suite | React component and Playwright interaction suites passing across three viewports |
| Accessibility | axe 0 violations (WCAG 2.0/2.1/2.2 A/AA tags) on all five views |
| Live Discord | Handshake, publish, switch, timer, pause/clear, privacy controls, quit, and AMWin coexistence observed on Discord 1.0.9270 |
| Dynamic titles / artwork | Dynamic titles visually confirmed for OpenCode, Codex, and Antigravity; Codex desktop title is `Codex`; neutral SIGNAL fallback confirmed in Discord. Tier-1 rendered artwork depends on Portal assets for the effective application ID. |
| AMWin-RP coexistence | Observed live (both visible); never guaranteed |

## 6. Dynamic titles and artwork

While broadcasting, SIGNAL uses the selected application's validated name as the dynamic title and resolves artwork deterministically. If Discord ignores or rejects the title, it displays the name registered to the effective Discord Application ID (the built-in public SIGNAL ID or an optional custom override). The optional per-profile Discord Application ID selects the artwork namespace. Pause and Clear withhold activity.

Artwork precedence:

1. Valid custom HTTPS icon URL (up to 256 characters).
2. Tier-1 Discord Portal asset key: `app_opencode`, `app_codex`, `app_antigravity`, `app_command_code`, `app_hermes`, `app_deepseek`, `app_claude`, `app_orca`, `app_vscode`, `app_blender`, `app_figma`, `app_github_desktop`, or `app_comet` for the 14 original profiles. Built-ins receive their recommended key automatically unless an explicit key was saved or artwork was intentionally cleared.
3. Tier-2 static CDN icon URL for 50 profiles, served from `assets/discord-icons/` via jsDelivr (512×512 PNGs, provenance in `assets/discord-icons/manifest.json`).
4. Curated dashboard icon CDN lookup for custom/other profiles.
5. `signal_neutral` fallback.

Tier-1 Portal assets belong to the effective Discord application; if you use a custom Application ID, upload matching asset keys there for Tier-1 artwork to render. Tier-2 icons are referenced by URL only and are not bundled into the frontend or binary. SIGNAL never uploads images or reads local image files for Discord publication. Missing or invalid artwork falls back to neutral or is omitted.
