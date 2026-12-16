# Discord Setup

SIGNAL needs only a **public application ID**. It never asks for a bot token, client secret, password, or user token.

## 1. Create the application

1. Sign in at https://discord.com/developers/applications.
2. **New Application** → name it `SIGNAL`.
3. Open **General Information** and copy the **Application ID** (17–20 digits).

The application name is the registered fallback title. A single SIGNAL application can be used for every profile: SIGNAL sends the detected application name as the optional `activity.name` title when broadcasting. Per-profile artwork also uses assets uploaded under this one application.

## 2. Enable activity sharing in Discord

In Discord Desktop: **User Settings → Activity Privacy** → enable sharing of your detected activity/current activity. Without this, Discord will not display Rich Presence even when SIGNAL is connected.

## 3. Add the ID to SIGNAL

1. Open **Settings**.
2. Paste the public Application ID.
3. Save.
4. Switch **Transport** to **Live Discord**.
5. Open **Overview** and confirm the connection pill says connected.

Alternatively, use **Presence → Discord application** and save there.

## 4. Application titles and publication controls

While broadcasting, SIGNAL sends the selected profile's validated display name as `activity.name`, so the top line can read **OpenCode**, **Codex Desktop**, **Antigravity**, **Visual Studio Code**, **Blender**, **Comet**, or a custom profile name. The default details line describes the activity (`AI coding agent`, `Code editor`) instead of repeating the title. Verified model/reasoning metadata appears on the state line only when its privacy switch is on.

This field is undocumented for legacy local RPC. It was empirically confirmed on Discord 1.0.9270 (SIG-008) and owner-confirmed live for OpenCode, Codex Desktop and Antigravity (SIG-009V). Other clients may ignore or reject it; SIGNAL then uses the name registered to the effective Discord Application ID and does not loop. An acknowledgement is not a guarantee that every viewer renders the title.

Use **Pause** or **Clear** in Overview to withhold activity. Choose **Resume** to share again. Configurations saved with the former application-name setting off start paused after updating. The pause is saved before the engine starts. If the save fails, SIGNAL stays paused for that run and retries migration on the next launch. Choose **Resume** when you want to share application identity.

## 5. Optional artwork

1. In the Developer Portal, open **Rich Presence → Art Assets**.
2. Upload a 1024×1024 PNG/JPEG (at least 512×512) that you are authorized to use.
3. Note the asset key (Discord normalizes/lowercases it).
4. In SIGNAL → Presence → select the profile → **Artwork**, enter the key for large/small image. The field shows the recommended key for built-in profiles.
5. Set hover text if desired. It must not expose a project, path or other private context.

Recommended keys for the built-in profiles are `app_opencode`, `app_codex`, `app_antigravity`, `app_command_code`, `app_hermes`, `app_deepseek`, `app_claude`, `app_orca`, `app_vscode`, `app_blender`, `app_figma`, `app_github_desktop`, and `app_comet`. SIGNAL applies these keys automatically when a built-in profile has no saved artwork decision; explicit keys and intentionally cleared artwork are preserved. Upload `signal_neutral` once and enter it under **Settings → Privacy → Neutral fallback artwork**. The current neutral upload file is `design/discord-assets/upload-package-transparent/signal_neutral.png` (1024×1024 RGBA Relay symbol). These keys are owner-uploaded assets; SIGNAL does not upload images, download logo assets, or use external image URLs in this MVP.

The Orca artwork prepared for manual upload is `design/discord-assets/upload-package-transparent/app_orca.png` (1024×1024 RGBA). It is a personal-use vendor mark and is intentionally excluded from Git and the production bundle.

Profile artwork takes precedence over the neutral fallback. Discord image keys resolve under the effective Application ID. A missing or invalid key produces no image or the neutral fallback. Uploaded artwork rendering is an owner acceptance check.

## 6. Testing

Recommended first test:

1. Keep AMWin-RP untouched.
2. Use a simple app such as VS Code or Blender.
3. Confirm SIGNAL shows the app in its preview with the **Simulated** label.
4. Switch to Live and wait for the next update.
5. Check your Discord profile on a second account if your own client hides self-activity details.
6. Verify the session timer. Report whether it is correct; see the timestamp note below.
7. Confirm the focused application’s title, configured artwork and timer from a viewer account. Pause or Clear to withhold activity and choose Resume to publish again.

### Timestamp note

Discord's official RPC example uses Unix **seconds**, while the gateway Activity object describes **milliseconds**. SIGNAL sends seconds ([ADR-009](DECISIONS.md)); SIG-008 visually confirmed the elapsed timer on Discord 1.0.9270. If a different client renders it wrongly, this is the first thing to verify.

## 7. Per-application identities (optional)

One shared Discord Application ID can serve all profiles. An optional per-profile ID changes the Discord application and artwork namespace used for that profile. Discord uses that registered identity when dynamic titles are unavailable.

A per-profile application ID remains an optional escape hatch for a fully distinct registered identity:

1. Create a separate Discord application for that app.
2. Copy its public Application ID.
3. In SIGNAL → Presence → select the profile → **Application ID override**.
4. Enter the ID and save.
5. Upload/enter that application's artwork.

SIGNAL clears its old identity and performs a new handshake when the selected profile's ID changes. Discord rate-limits connections; rapid identity switching waits for the connection budget.

Configuration example (public IDs only):

```json
{
  "profileOverrides": {
    "opencode": { "discordAppId": "123456789012345678" },
    "vscode": { "discordAppId": "234567890123456789" }
  }
}
```

## 8. Multiple Rich Presence clients (AMWin-RP)

SIGNAL and AMWin-RP can both connect locally with different application IDs, but Discord does not document which activity is displayed when several exist. Simultaneous visibility is **not guaranteed**. SIGNAL:

- never stops, modifies, or clears AMWin-RP;
- detects it by process name only;
- offers an optional pause/yield mode while it is running;
- offers an emergency Pause that clears only SIGNAL's own activity.

Do not attempt to restart Discord or modify AMWin-RP as part of SIGNAL setup.

## 9. Troubleshooting

| Symptom | Check |
|---|---|
| “Application ID required” | Save a 17–20 digit ID, then switch to Live |
| Connection stays offline | Is Discord Desktop running? Is the pipe present? Use Reconnect; check Diagnostics |
| Discord shows no activity | Enable Activity Privacy sharing; check a second account; wait for the 5/20 s update budget |
| Activity disappears when music plays | AMWin-RP or another client likely replaced it; arbitration is undocumented. Choose a yield mode or pause SIGNAL |
| Artwork missing | Asset key must match the uploaded key; CDN delay; the wrong per-profile app ID may be in use |
| Dynamic title falls back to registered name | The client may ignore `activity.name`, the field may have been rejected (Diagnostics shows `unsupported`) |
| Timer wrong | Verify the seconds-vs-milliseconds note; report the observed value |
| Frequent reconnects | Check Diagnostics for the last error; connection budget may be waiting; do not use a loop to force reconnect |
| “Pipe owned by an unrecognized process” | SIGNAL refused a non-Discord pipe server. Investigate local processes; do **not** disable the check blindly |

Diagnostics contains redacted local logs and the current connection/adapter state. It never contains tokens, prompts, activity text, window titles, or full paths.
