# Privacy

SIGNAL is a local-first Windows utility. It has no telemetry, analytics, cloud account, external activity service, or AI summarization, and it never uploads prompts or responses. Rich Presence payloads are sent only to the local Discord client through its named pipe, and configuration and redacted logs are written to local disk. SIGNAL makes two narrowly scoped outbound HTTPS request surfaces (a passive GitHub Releases version check and dashboard icon preview loading) and references public icon URLs in Discord payloads, documented below.

This document describes the privacy boundary in the current release (v2.6.0). It is not a claim of anonymity.

## Outbound HTTPS requests

- **Passive GitHub Releases version check.** When `checkForUpdates` is `true` (the default, toggleable in Settings), SIGNAL may send `GET https://api.github.com/repos/Skiidig/SIGNAL/releases/latest` with the request headers `Accept: application/vnd.github+json` and `User-Agent: SIGNAL/<version>` (see `src-tauri/src/commands.rs`, `check_for_updates`). Clicking **Check for updates** in Settings sends the same request even when the automatic preference is off. When an update is available, SIGNAL opens the official GitHub release page in the default browser only after you click the sidebar **Update available** indicator or the **Open release** button in Settings (the URL is validated against the official `https://github.com/Skiidig/SIGNAL/releases/` prefix). The request contains no activity, log or device payload. The check never downloads or executes binaries, and its result is cached for about 6 hours, except for a manual check. GitHub receives standard HTTPS request metadata, such as the request IP address and headers.
- **Dashboard icon preview loading.** To render application icons in the dashboard preview, the WebView may load curated icon URLs under `https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/<slug>.png` and user-configured HTTPS icon URLs validated as `https` (see `src/lib/appArtwork.ts` and `src/v2/DiscordPreviewCard.tsx`). Custom HTTPS icon URLs reject non-public hosts upfront — loopback, `localhost`/`.localhost`, `.local`, and private IPv4/IPv6 ranges (including all IPv6 literal hosts), as well as embedded credentials and explicit `:0` ports — in both the desktop UI and the Rust validator (`crates/signal-core/src/icon.rs`). These requests are used only to render dashboard previews. jsDelivr or the configured host receives standard HTTPS request metadata, such as the request IP address, headers and requested path. SIGNAL does not send prompts or activity text in these requests.
- **Tier-2 Discord icon URLs.** For 50 built-in Tier-2 profiles, SIGNAL includes a public jsDelivr URL of the form `https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/<id>.png` in the Rich Presence payload sent to the local Discord client. The local Discord client fetches the image from jsDelivr; jsDelivr receives standard HTTPS request metadata from Discord. SIGNAL sends no prompts, activity text, or device identifiers with the URL.

SIGNAL has no telemetry, analytics, cloud account, external activity service, or AI summarization, and does not upload prompts or responses. Rich Presence payloads still go only to the local Discord client over its local named pipe; configuration and logs stay local.

## What stays local

- Process names, process IDs, image paths and creation times used for detection.
- Foreground-process and idle state.
- The configuration file, logs and optional bridge reports.
- Complete profile configuration, templates and draft text shown in the editor.
- Raw active window titles, only when you enable Rich window context: read in memory for the selected application and discarded after ephemeral parsing.

The dashboard intentionally shows local application names and configuration. That local view is separate from the public Discord activity preview.

## Rich window context (opt-in)

Rich window context is **off by default** (`richContextEnabled: false`). When it is off, SIGNAL never calls Win32 window-title APIs (`GetWindowTextW`), preserving v2.5 behavior identically.

When you explicitly enable **Read active window titles** and at least one granular toggle — **Show project or workspace name**, **Show active file or document**, or **Show activity detail** — in Settings → Privacy:

- SIGNAL reads only the active foreground window title for the currently selected application, in memory.
- Parsing is **100% local and ephemeral**: raw window titles are never persisted to disk, never written to logs (even at `Debug`), and never transmitted in raw form.
- Extraction is **fail-closed and allowlisted**. Sensitive filenames (`.env*`, `.pem`, `.key`, SSH keys, and credential/secret files), token-shaped filenames (including `<token>.ext`), absolute paths, email addresses, AI chat conversation titles and user prompts (Claude Desktop titles are always suppressed; prompt sentences are rejected), private/Incognito/InPrivate browser windows, and non-allowlisted browser tabs are suppressed and fall back to generic L1 labels.
- Built-in extractors (VS Code family, JetBrains IDEs, Blender, Creative Suites, AI coding agents, and Dev Browsers) emit only the derived fields permitted by the enabled toggles: a sanitized workspace/project name, a document or file basename (never a full path), or a generic activity detail.

No raw window title is ever published. You can turn rich window context off at any time in Settings → Privacy; disabling **Read active window titles** restores the default strict behavior.

## What SIGNAL can publish

When a profile is selected, SIGNAL may send the following to the local Discord client:

- A dynamic activity title, when broadcasting is enabled and Discord accepts the optional field.
- Details and state text generated from the profile configuration and enabled bridge fields.
- Allowlisted, redacted Rich window context fields that you explicitly enabled in Settings → Privacy (project or workspace name, document basename, or generic activity detail).
- A session start timestamp when the profile timer is enabled.
- Discord asset keys, Tier-2 icon URLs, and hover text.
- The public Discord Application ID used for the connection — the built-in public SIGNAL ID (`1577898853691293777`) by default, or an optional user-supplied custom ID.

By default, SIGNAL does not collect prompts, responses, transcripts, terminal output, project names, repository names, file names, working directories, window titles, command lines, browser content, credentials, Discord tokens, or AMWin-RP configuration for presence. Window titles are never collected unless you explicitly opt in to Rich window context, which is off by default (see [Rich window context (opt-in)](#rich-window-context-opt-in)); even then, only the redacted, allowlisted derived fields described above can reach presence, and prompts or conversation titles are never emitted. Text you enter in a profile can be published. Keep private names and secrets out of those fields.

Before publishing, SIGNAL redacts recognizable absolute Windows paths and known token shapes in activity text. A double-quoted Windows path is replaced through the closing quote. For an unquoted or unterminated Windows path, redaction continues to the end of the field because spaces and punctuation can be part of the name. The payload preview shows the publisher's prepared activity. Local configuration fields and the editor draft can still display text you entered. Redaction cannot classify arbitrary text or identify every path spelling or secret.

## Control what you share

While broadcasting, SIGNAL uses the selected application's validated name as the dynamic title and uses profile artwork when configured. If Discord ignores or rejects the title, it displays the name registered to the effective Discord Application ID. Pause broadcasting or select Clear in Overview to withhold activity. Clear requests removal of SIGNAL's own activity and leaves broadcasting paused. Resume explicitly to share again.

**Smart Auto** is opt-in and does not widen what leaves the device: it only chooses which already-detected applications are eligible to be shown. System tools, installers/updaters, password managers, VPN/auth helpers, and browsers stay hidden by default unless explicitly allowed; per-app allow/mute overrides always win. Manual mode remains the default for upgrades and shows only apps you explicitly enable.

Configurations saved with the former application-name setting off start paused after updating. The pause is saved before the engine starts. If the save fails, SIGNAL stays paused for that run and retries migration on the next launch. Choose **Resume** when you want to share application identity.

A settings request containing the obsolete preference is rejected in full. Reload Settings in the current dashboard, use **Pause** if you want to withhold activity, then reapply the intended settings.

## Metadata bridge

The optional bridge is off by default and opt-in per profile. A user-installed hook or plugin writes a small JSON report containing only a model name, reasoning level, coarse state, session identifier and timestamp. If a report contains prompts, transcripts, paths, project names or other forbidden keys, SIGNAL rejects the whole report and falls back to process detection.

The bridge sends only enabled, verified model, reasoning and coarse task state to the activity. Session identifiers stay local. The bridge is separate from Rich window context, which is governed by its own Settings → Privacy opt-in.

## Logs

Logs are local, bounded and redacted. SIGNAL does not log activity text, Discord frames, bridge content, raw window titles (even at `Debug` and even when Rich window context is enabled), command lines or session identifiers. Absolute user paths and token-shaped strings are removed before a line is written.

## AMWin-RP and Discord

SIGNAL detects AMWin-RP by process name only. It does not read its configuration, credentials or tokens, and it never stops or modifies it. SIGNAL clears only its own Discord activity. Discord does not document how multiple local Rich Presence clients are prioritized.

## Contact

Report security issues through the repository's private GitHub Security Advisory form as described in [SECURITY.md](SECURITY.md). For non-sensitive bugs, open an issue at https://github.com/Skiidig/SIGNAL/issues.
