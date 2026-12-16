# Privacy

SIGNAL is a local Windows utility. It has no telemetry, analytics, cloud account, update service, or remote API. The only application it sends data to is the local Discord client, through the Discord Rich Presence payload written over its named pipe. Configuration and redacted logs are written to local disk.

This document describes the privacy boundary in the source release. It is not a claim of anonymity.

## What stays local

- Process names, process IDs, image paths and creation times used for detection.
- Foreground-process and idle state.
- The configuration file, logs and optional bridge reports.
- Complete profile configuration, templates and draft text shown in the editor.

The dashboard intentionally shows local application names and configuration. That local view is separate from the public Discord activity preview.

## What SIGNAL can publish

When a profile is selected, SIGNAL may send the following to the local Discord client:

- A dynamic activity title, when broadcasting is enabled and Discord accepts the optional field.
- Details and state text generated from the profile configuration and enabled bridge fields.
- A session start timestamp when the profile timer is enabled.
- Discord asset keys and hover text.
- The public Discord Application ID used for the connection.

SIGNAL does not collect prompts, responses, transcripts, terminal output, project names, repository names, file names, working directories, window titles, command lines, browser content, credentials, Discord tokens, or AMWin-RP configuration for presence. Text you enter in a profile can be published. Keep private names and secrets out of those fields.

Before publishing, SIGNAL redacts recognizable absolute Windows paths and known token shapes in activity text. A double-quoted Windows path is replaced through the closing quote. For an unquoted or unterminated Windows path, redaction continues to the end of the field because spaces and punctuation can be part of the name. The payload preview shows the publisher's prepared activity. Local configuration fields and the editor draft can still display text you entered. Redaction cannot classify arbitrary text or identify every path spelling or secret.

## Control what you share

While broadcasting, SIGNAL uses the selected application’s validated name as the dynamic title and uses profile artwork when configured. If Discord ignores or rejects the title, it displays the name registered to the effective Discord Application ID. Pause broadcasting or select Clear in Overview to withhold activity. Clear requests removal of SIGNAL’s own activity and leaves broadcasting paused. Resume explicitly to share again.

Configurations saved with the former application-name setting off start paused after updating. The pause is saved before the engine starts. If the save fails, SIGNAL stays paused for that run and retries migration on the next launch. Choose **Resume** when you want to share application identity.

A settings request containing the obsolete preference is rejected in full. Reload Settings in the current dashboard, use **Pause** if you want to withhold activity, then reapply the intended settings.

## Metadata bridge

The optional bridge is off by default and opt-in per profile. A user-installed hook or plugin writes a small JSON report containing only a model name, reasoning level, coarse state, session identifier and timestamp. If a report contains prompts, transcripts, paths, project names or other forbidden keys, SIGNAL rejects the whole report and falls back to process detection.

The bridge sends only enabled, verified model, reasoning and coarse task state to the activity. Session identifiers stay local.

## Logs

Logs are local, bounded and redacted. SIGNAL does not log activity text, Discord frames, bridge content, window titles, command lines or session identifiers. Absolute user paths and token-shaped strings are removed before a line is written.

## AMWin-RP and Discord

SIGNAL detects AMWin-RP by process name only. It does not read its configuration, credentials or tokens, and it never stops or modifies it. SIGNAL clears only its own Discord activity. Discord does not document how multiple local Rich Presence clients are prioritized.

## Contact

This source candidate has no public repository or security contact yet. Do not publish it, distribute binaries, or enable live mode without the owner acceptance steps in the private release handoff.
