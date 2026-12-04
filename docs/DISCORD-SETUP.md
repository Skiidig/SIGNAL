# Discord setup

SIGNAL uses the public Application ID of a Discord application you control. You can use Preview mode without creating an application. For live presence, use Discord Desktop.

## Set up your Application ID

1. Open the [Discord Developer Portal](https://discord.com/developers/applications) and choose **New Application**.
2. Choose a name and copy the 17–20 digit **Application ID** under **General Information**. SIGNAL uses this public identifier without a bot token, client secret, password or user token.
3. In SIGNAL, open **Settings → Connection**, paste the ID into **Public App ID**, and click **Save App ID**.
4. In Discord Desktop, turn on activity sharing under **User Settings → Activity Privacy**.
5. In SIGNAL, choose **Live Discord** under **Settings → Connection**. Check the connection and selected activity in **Overview**. Use **Pause** or **Clear** to withhold SIGNAL activity, then **Resume** when you want to share again.

Discord can fall back to the registered application name if the client ignores the dynamic title. Other Discord Rich Presence clients can affect what Discord displays. You can pause SIGNAL at any time. When compatibility auto-pause is enabled, SIGNAL yields to a recognized client and clears only its own activity.

## Optional artwork and per-app IDs

- Upload artwork you have permission to use in the Developer Portal under **Rich Presence → Art Assets**. Copy the assigned asset key.
- In **Agents**, select a profile and open **Advanced Discord & bridge settings → Artwork**. Enter the large or small image key and choose **Save changes**.
- For a neutral fallback, upload the bundled [Relay image](../design/discord-assets/upload-package-transparent/signal_neutral.png) to your application as `signal_neutral`, then enter the key in **Settings → Advanced → Neutral fallback artwork**. The dashboard placeholders are local. Discord looks up artwork under the active Application ID.
- To use a distinct registered identity for an app, create a separate Discord application. In **Advanced Discord & bridge settings**, enter its public ID under **Selection → Application ID override** and choose **Save changes**. Upload the profile artwork under that Discord application.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| Live Discord is unavailable | Save a valid Public App ID first. Preview mode works with the field blank. |
| Connection stays offline | Open Discord Desktop and use **Reconnect** in SIGNAL connection settings. |
| Discord shows no activity | Check activity sharing, confirm SIGNAL is resumed, and select a running profile. |
| Artwork is missing | Check the uploaded key and the global or per-profile Application ID that resolves it. |
| A registered name appears instead of the profile name | Discord clients can ignore the optional dynamic title. |
| Another Discord Rich Presence client takes precedence | Pause SIGNAL to give the other client priority. Discord controls which activity appears. |
