# Discord Setup

SIGNAL v2.5.0 works out of the box. The public SIGNAL Discord Application ID
(`1577898853691293777`) is built in, so Live presence needs no Discord Developer Portal
application. SIGNAL uses only a public application ID and never asks for a bot token,
client secret, password, or user token.

## 1. Enable activity sharing in Discord

In Discord Desktop: **User Settings → Activity Privacy** → enable sharing of your detected
activity/current activity. Without this, Discord will not display Rich Presence even when
SIGNAL is connected.

## 2. Connect SIGNAL

1. Open **Overview**, choose the app or selection mode you want to show, and check the
   preview (labelled **Simulated** until armed).
2. Open **Settings → Discord** and choose **Go live for this session**. The built-in SIGNAL
   Application ID is used automatically.
3. Confirm the connection status is connected.
4. Optional: enable **Auto-connect on launch** if eligible relaunches should reconnect
   without arming again. This durable consent is opt-in and still yields to another active
   SIGNAL publisher.

Saving settings never arms Live by itself. **Pause** and **Clear** in Overview withhold
SIGNAL's own activity; **Resume** shares again.

## 3. Identity: built-in default and optional override

**Settings → Discord → Advanced** shows whether the built-in SIGNAL ID or a custom ID is
in effect.

- **Built-in default:** no setup required. The built-in public ID also provides the
  registered fallback identity if Discord rejects or ignores dynamic activity titles.
- **Custom Application ID:** enter a 17–20 digit public ID from
  https://discord.com/developers/applications, then **Save App ID**. This is optional and
  only needed if you want a separate Discord application identity.
- **Reset:** **Use built-in SIGNAL ID** clears the override and returns to the default.
  Clearing the field has the same effect. Existing custom IDs are preserved on upgrade.
- **Per-profile override:** an optional per-profile Application ID changes the Discord
  application and artwork namespace for that profile. SIGNAL clears its old identity and
  performs a new handshake when the selected profile's ID changes. Discord rate-limits
  connections, so rapid identity switching waits for the connection budget.

Only public application IDs are configured or stored. Never paste tokens, client secrets,
or passwords into SIGNAL. Configuration example (public IDs only):

```json
{
  "profileOverrides": {
    "opencode": { "discordAppId": "123456789012345678" },
    "vscode": { "discordAppId": "234567890123456789" }
  }
}
```

## 4. Titles, apps, and publication controls

SIGNAL ships 65 built-in application profiles (details and categories: [README](../README.md#built-in-apps)).
**Smart Auto** is an opt-in show-apps policy in Applications and Settings: open regular apps
appear automatically while system tools, installers/updaters, password managers, VPN/auth
helpers, and browsers stay hidden by default. Browsers can be included wholesale or allowed
individually; per-app allow/mute overrides always win. Manual mode remains the default for
upgrades and only shows apps you explicitly enable.

While broadcasting, SIGNAL sends the selected profile's validated display name as
`activity.name`, so the top line can read **OpenCode**, **Codex**, **Antigravity**,
**Visual Studio Code**, **Blender**, **Comet**, or a custom profile name. The default details
line describes the activity (`AI coding agent`, `Code editor`) instead of repeating the
title. Verified model/reasoning metadata appears on the state line only when its privacy
switch is on.

This field is undocumented for legacy local RPC; it was empirically confirmed on Discord
1.0.9270. Other clients may ignore or reject it; SIGNAL then uses the name registered to
the effective Discord Application ID and does not loop. An acknowledgement is not a
guarantee that every viewer renders the title.

Configurations saved with the former application-name setting off start paused after
updating. The pause is saved before the engine starts. If the save fails, SIGNAL stays
paused for that run and retries migration on the next launch. Choose **Resume** when you
want to share application identity.

## 5. Artwork

Artwork resolution is deterministic and offline:

- **Tier-1 built-ins (14 profiles):** Discord Portal asset keys such as `app_opencode`,
  `app_codex`, `app_antigravity`, `app_command_code`, `app_hermes`, `app_deepseek`,
  `app_claude`, `app_orca`, `app_vscode`, `app_blender`, `app_figma`,
  `app_github_desktop`, and `app_comet`, plus `signal_neutral` as the fallback. SIGNAL
  applies the recommended key automatically when a built-in profile has no saved artwork
  decision; explicit keys and intentionally cleared artwork are preserved.
- **Tier-2 built-ins (50 profiles):** static 512×512 PNGs in `assets/discord-icons/`
  (provenance and licenses in `assets/discord-icons/manifest.json`), served to Discord RPC
  via jsDelivr from this repository. RustRover is the remaining non-Tier-1 profile and
  falls back cleanly to `signal_neutral` because no verified PNG exists.
- **Custom profiles:** optional validated HTTPS icon URL (up to 256 characters) or a
  Discord asset key you upload yourself.

If you use a custom Application ID, Tier-1 `app_*` keys and `signal_neutral`
automatically fall back to mirrored 512×512 PNGs in `assets/discord-icons/` via jsDelivr
so custom-ID users do not get blank icons; under the built-in SIGNAL Application ID they
keep the Developer Portal keys. Tier-2 icons are referenced by URL only; SIGNAL never
uploads images, downloads logo assets, or reads local image files for Discord publication.
Missing or invalid artwork falls back to `signal_neutral` or is omitted.

## 6. Testing

Recommended first test:

1. Keep AMWin-RP untouched.
2. Use a simple app such as VS Code or Blender.
3. Confirm SIGNAL shows the app in its preview with the **Simulated** label.
4. Arm **Go live for this session** and wait for the next update.
5. Check your Discord profile on a second account if your own client hides self-activity
   details.
6. Verify the session timer. Report whether it is correct; see the timestamp note below.
7. Confirm the focused application's title, configured artwork, and timer from a viewer
   account. Pause or Clear to withhold activity and choose Resume to publish again.

### Timestamp note

Discord's official RPC example uses Unix **seconds**, while the gateway Activity object
describes **milliseconds**. SIGNAL sends seconds ([ADR-009](DECISIONS.md)); elapsed-timer
rendering was visually confirmed on Discord 1.0.9270. If a different client renders it
wrongly, this is the first thing to verify.

## 7. Multiple Rich Presence clients (AMWin-RP)

SIGNAL and AMWin-RP can both connect locally with different application IDs, but Discord
does not document which activity is displayed when several exist. Simultaneous visibility
is **not guaranteed**. SIGNAL:

- never stops, modifies, or clears AMWin-RP;
- detects it by process name only;
- offers an optional pause/yield mode while it is running;
- offers an emergency Pause that clears only SIGNAL's own activity.

Do not attempt to restart Discord or modify AMWin-RP as part of SIGNAL setup.

## 8. Troubleshooting

| Symptom | Check |
|---|---|
| Connection stays offline | Is Discord Desktop running? Is the pipe present? Use Reconnect; check Diagnostics |
| Discord shows no activity | Enable Activity Privacy sharing; confirm Live is armed; check a second account; wait for the 5/20 s update budget |
| Custom Application ID rejected | Leave the field empty to use the built-in SIGNAL ID, or enter a 17–20 digit public ID |
| Activity disappears when music plays | AMWin-RP or another client likely replaced it; arbitration is undocumented. Choose a yield mode or pause SIGNAL |
| Artwork missing | Asset key must match the uploaded key for a custom Application ID; allow CDN delay; Tier-2 icons require network access by Discord to jsDelivr |
| Dynamic title falls back to registered name | The client may ignore `activity.name`, the field may have been rejected (Diagnostics shows `unsupported`) |
| Timer wrong | Verify the seconds-vs-milliseconds note; report the observed value |
| Frequent reconnects | Check Diagnostics for the last error; connection budget may be waiting; do not use a loop to force reconnect |
| "Pipe owned by an unrecognized process" | SIGNAL refused a non-Discord pipe server. Investigate local processes; do **not** disable the check blindly |

Diagnostics contains redacted local logs and the current connection/adapter state. It never
contains tokens, prompts, activity text, window titles, or full paths.
