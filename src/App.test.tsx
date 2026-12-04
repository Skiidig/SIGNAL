import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { App } from "./App";
import { PresenceCard } from "./components/PresenceCard";
import { ConnectionPill } from "./components/ui";
import {
  failNextClear,
  getMockState,
  mockInvoke,
  resetMock,
} from "./dev/mock";

async function renderApp() {
  const user = userEvent.setup();
  render(<App />);
  await screen.findByRole("heading", { level: 1, name: "Overview" });
  return user;
}

describe("SIGNAL development UI contract", () => {
  beforeEach(() => {
    resetMock();
  });

  afterEach(() => {
    cleanup();
  });

  it("renders the live preview with truthful simulated labels and no AMWin-RP UI", async () => {
    await renderApp();
    expect(
      screen.getByText(
        "Development preview · sample data from the browser mock backend. Not Windows detection, not Discord.",
      ),
    ).toBeInTheDocument();
    const preview = screen.getByLabelText("Rich Presence preview");
    expect(within(preview).getAllByText("OpenCode").length).toBeGreaterThan(0);
    expect(within(preview).getByText("Preview mode")).toBeInTheDocument();
    expect(within(preview).getByText("AI coding agent")).toBeInTheDocument();
    expect(screen.queryByText(/AMWin/i)).not.toBeInTheDocument();
  });

  it("pauses and resumes broadcasting", async () => {
    const user = await renderApp();
    const pauseButtons = screen.getAllByRole("button", { name: "Pause" });
    await user.click(pauseButtons[0]);
    await waitFor(() => {
      expect(screen.getByText("No presence published")).toBeInTheDocument();
    });
    expect(screen.getAllByRole("button", { name: "Resume" }).length).toBeGreaterThan(0);
    await user.click(screen.getAllByRole("button", { name: "Resume" })[0]);
    await waitFor(() => {
      expect(screen.getByLabelText("Rich Presence preview")).toBeInTheDocument();
    });
  });

  it("keeps app identity unpublished during a stale config write, then restores it on Resume", async () => {
    const before = getMockState();
    const user = await renderApp();
    await user.click(screen.getAllByRole("button", { name: "Pause" })[0]);
    await screen.findByText("No presence published");
    await mockInvoke("update_config", { config: before.config });
    expect(getMockState().presence).toBeNull();
    expect(getMockState().config.selection.mode).toBe("paused");
    await user.click(screen.getAllByRole("button", { name: "Resume" })[0]);
    await waitFor(() => expect(getMockState().presence?.activity.name).toBe("OpenCode"));
    expect(getMockState().presence?.activity.timestamps).toEqual(before.presence?.activity.timestamps);
  });

  it("uses the profile mapping and preserves artwork and timer settings", async () => {
    const config = getMockState().config;
    const artwork = {
      largeImage: "app_opencode",
      largeText: "OpenCode",
      smallImage: null,
      smallText: null,
    };
    config.discord.appId = "111111111111111111";
    config.profileOverrides.opencode = {
      enabled: null,
      priority: null,
      discordAppId: "222222222222222222",
      details: null,
      state: null,
      showSessionTimer: false,
      artwork,
      bridgeEnabled: false,
    };
    await mockInvoke("update_config", { config });
    expect(getMockState().presence).toMatchObject({
      discordAppId: "222222222222222222",
      activity: { name: "OpenCode", assets: { largeImage: "app_opencode" } },
    });
    expect(getMockState().presence?.activity.timestamps).toBeUndefined();
    config.profileOverrides.opencode.discordAppId = null;
    config.profileOverrides.opencode.showSessionTimer = true;
    await mockInvoke("update_config", { config });
    const presence = getMockState().presence!;
    expect(presence.discordAppId).toBe("111111111111111111");
    expect(presence.activity.timestamps?.start).toBe(Math.floor(presence.sessionStartMs! / 1000));
  });

  it("filters profiles in Agents and toggles a profile", async () => {
    const user = await renderApp();
    await user.click(screen.getByRole("button", { name: /Agents/ }));
    await screen.findByRole("heading", { level: 1, name: "Agents" });
    await user.click(screen.getByRole("button", { name: "All" }));
    const search = screen.getByLabelText("Search profiles");
    await user.type(search, "blender");
    await user.click(screen.getByRole("button", { name: /Blender/ }));
    const toggle = screen.getByRole("switch", { name: "Disable Blender" });
    expect(toggle).toHaveAttribute("aria-checked", "true");
    await user.click(toggle);
    await waitFor(() => expect(toggle).toHaveAttribute("aria-checked", "false"));
  });

  it("creates a custom profile through the dialog", async () => {
    const user = await renderApp();
    await user.click(screen.getByRole("button", { name: /Agents/ }));
    await user.click(screen.getByRole("button", { name: "Add agent" }));
    const dialog = screen.getByRole("dialog");
    await user.type(within(dialog).getByLabelText("Display name"), "Obsidian");
    await user.type(within(dialog).getByLabelText("Executable names"), "Obsidian.exe");
    await user.click(within(dialog).getByRole("button", { name: "Create profile" }));
    expect(await screen.findByText("Profile created")).toBeInTheDocument();
    expect(screen.getAllByText("Obsidian").length).toBeGreaterThan(0);
  });

  it("updates a setting and persists it in the mock backend", async () => {
    const user = await renderApp();
    await user.click(screen.getByRole("button", { name: "Settings" }));
    await screen.findByRole("heading", { level: 1, name: "Settings" });
    await user.click(screen.getByRole("tab", { name: "Sharing" }));
    const toggle = screen.getByRole("switch", { name: "Show verified model names" });
    expect(toggle).toHaveAttribute("aria-checked", "true");
    await user.click(toggle);
    await waitFor(() => expect(toggle).toHaveAttribute("aria-checked", "false"));
    expect(screen.queryByText(/AMWin/i)).not.toBeInTheDocument();
  });

  it("edits and saves presence content with a live preview in Agents", async () => {
    const user = await renderApp();
    await user.click(screen.getByRole("button", { name: /Agents/ }));
    await screen.findByRole("heading", { level: 1, name: "Agents" });
    const details = screen.getByLabelText("Status headline");
    await user.clear(details);
    await user.type(details, "Pairing with a local agent");
    const preview = screen.getByLabelText("Rich Presence preview");
    expect(within(preview).getByText("Pairing with a local agent")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(await screen.findByText("Presence settings saved")).toBeInTheDocument();
  });

  it("shows the saved activity in the payload pane while editing raw draft text", async () => {
    const user = await renderApp();
    await user.click(screen.getByRole("button", { name: /Agents/ }));
    fireEvent.click(screen.getByText("Advanced Discord & bridge settings"));
    const editor = await screen.findByLabelText("Status headline");
    fireEvent.change(editor, {
      target: { value: 'Working in "C:\\Fixture Root\\SyntheticProject\\example.txt"' },
    });
    const pane = screen
      .getByRole("heading", { name: "Payload preview" })
      .closest("div.sub-block") as HTMLElement;
    expect(within(pane).getByText(/"details": "AI coding agent"/)).toBeInTheDocument();
    expect(pane).not.toHaveTextContent("SyntheticProject");
  });

  it("supports keyboard view switching and reports diagnostics logs in Settings", async () => {
    const user = await renderApp();
    fireEvent.keyDown(window, { key: "3", altKey: true });
    await screen.findByRole("heading", { level: 1, name: "Settings" });
    await user.click(screen.getByRole("tab", { name: "Advanced" }));
    await user.click(screen.getByText("Advanced diagnostics"));
    expect(await screen.findByRole("log", { name: "Redacted application logs" })).toBeInTheDocument();
    expect(screen.getByText("Adapter status")).toBeInTheDocument();
    expect(screen.getByText(/Preview mode is active/i)).toBeInTheDocument();
  });

  it("exposes a skip link and current navigation state", async () => {
    await renderApp();
    expect(screen.getByRole("link", { name: "Skip to content" })).toHaveAttribute(
      "href",
      "#main-content",
    );
    expect(screen.getByRole("button", { name: "Overview" })).toHaveAttribute(
      "aria-current",
      "page",
    );
  });

  it("reports clear activity as pending until the transport acknowledges it", async () => {
    const user = await renderApp();
    await user.click(screen.getByRole("button", { name: "Clear" }));
    const pending = await screen.findByRole("button", { name: "Clearing…" });
    expect(pending).toBeDisabled();
    expect(pending).toHaveAttribute("aria-busy", "true");
    expect(screen.getByText("Clearing activity…")).toBeInTheDocument();
    await waitFor(
      () => expect(screen.getByRole("button", { name: "Cleared" })).toBeInTheDocument(),
      { timeout: 4000 },
    );
    expect(screen.getByText("Activity cleared")).toBeInTheDocument();
  });

  it("offers a retry when a clear is not confirmed and never claims success", async () => {
    failNextClear();
    const user = await renderApp();
    await user.click(screen.getByRole("button", { name: "Clear" }));
    const retry = await screen.findByRole("button", { name: "Retry clear" });
    expect(retry).toBeEnabled();
    expect(retry).not.toHaveAttribute("aria-busy", "true");
    expect(screen.getByText("Clear unconfirmed — retry")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Cleared" })).not.toBeInTheDocument();
    expect(screen.queryByText("Activity cleared")).not.toBeInTheDocument();
  });

  it("reports a no-op clear without claiming anything was cleared", async () => {
    const user = await renderApp();
    await user.click(screen.getAllByRole("button", { name: "Pause" })[0]);
    await waitFor(() => {
      expect(screen.getByText("No presence published")).toBeInTheDocument();
    });
    await user.click(screen.getByRole("button", { name: "Clear" }));
    expect(await screen.findByText("No published activity to clear")).toBeInTheDocument();
    expect(screen.queryByText("Activity cleared")).not.toBeInTheDocument();
  });

  it("re-enables both Clear controls after Resume supersedes a pending clear", async () => {
    const user = await renderApp();
    await user.click(screen.getByRole("button", { name: "Clear" }));
    const pending = await screen.findByRole("button", { name: "Clearing…" });
    expect(pending).toBeDisabled();
    await user.click(screen.getAllByRole("button", { name: "Resume" })[0]);
    await waitFor(
      () => {
        const clear = screen.getByRole("button", { name: "Clear" });
        expect(clear).toBeEnabled();
        expect(clear).not.toHaveAttribute("aria-busy", "true");
      },
      { timeout: 4000 },
    );
    expect(screen.queryByText("Activity cleared")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Settings" }));
    await user.click(screen.getByRole("tab", { name: "Advanced" }));
    await user.click(screen.getByText("Advanced diagnostics"));
    expect(await screen.findByRole("button", { name: "Clear activity" })).toBeEnabled();
  });

  it("keeps broadcasting paused when an application is pinned", async () => {
    const user = await renderApp();
    await user.click(screen.getAllByRole("button", { name: "Pause" })[0]);
    await waitFor(() => {
      expect(screen.getByText("No presence published")).toBeInTheDocument();
    });
    await user.click(screen.getByRole("button", { name: /Agents/ }));
    await screen.findByRole("heading", { level: 1, name: "Agents" });
    await user.click(screen.getByRole("button", { name: "Pin OpenCode" }));
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Unpin OpenCode" })).toBeInTheDocument();
    });
    expect(screen.queryByRole("button", { name: "Pause" })).not.toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: "Resume" }).length).toBeGreaterThan(0);
    await user.click(screen.getByRole("button", { name: "Overview" }));
    await screen.findByRole("heading", { level: 1, name: "Overview" });
    expect(screen.getByText("No presence published")).toBeInTheDocument();
    await user.click(screen.getAllByRole("button", { name: "Resume" })[0]);
    await waitFor(() => {
      expect(screen.getByLabelText("Rich Presence preview")).toBeInTheDocument();
    });
    await waitFor(() =>
      expect(screen.getByRole("radio", { name: "Auto-detect" })).toBeChecked(),
    );
  });

  it("uses the detected application as the dynamic preview title", async () => {
    await renderApp();
    const preview = screen.getByLabelText("Rich Presence preview");
    const title = within(preview).getByTitle("Dynamic activity title");
    expect(title).toHaveTextContent("OpenCode");
    expect(within(preview).getByText("AI coding agent")).toBeInTheDocument();
  });

  it("saves neutral fallback artwork from Settings -> Advanced", async () => {
    const user = await renderApp();
    await user.click(screen.getByRole("button", { name: "Settings" }));
    await screen.findByRole("heading", { level: 1, name: "Settings" });
    await user.click(screen.getByRole("tab", { name: "Advanced" }));
    await user.type(screen.getByLabelText("Large image key"), "signal_neutral");
    await user.click(screen.getByRole("button", { name: "Save fallback artwork" }));
    expect(await screen.findByText("Neutral fallback artwork saved")).toBeInTheDocument();
    await waitFor(() =>
      expect(getMockState().config.discord.neutralArtwork.largeImage).toBe("signal_neutral"),
    );
  });

  it("renders a single persistent Pause control on Overview", async () => {
    await renderApp();
    expect(screen.getAllByRole("button", { name: "Pause" })).toHaveLength(1);
  });

  it("renders simulated, disconnected, connected, paused, and error connection states accurately", () => {
    const base = getMockState();
    const { rerender } = render(
      <>
        <ConnectionPill connection={base.connection} />
        <PresenceCard presence={base.presence} connection={base.connection} />
      </>,
    );
    expect(screen.getAllByText("Preview mode").length).toBeGreaterThan(0);

    const disconnected = {
      ...base.connection,
      mode: "live" as const,
      state: "disconnected" as const,
      appIdConfigured: true,
    };
    rerender(
      <>
        <ConnectionPill connection={disconnected} />
        <PresenceCard presence={base.presence} connection={disconnected} />
      </>,
    );
    expect(screen.getAllByText("Discord offline").length).toBeGreaterThan(0);

    const ready = {
      ...base.connection,
      mode: "live" as const,
      state: "ready" as const,
      appIdConfigured: true,
    };
    rerender(
      <>
        <ConnectionPill connection={ready} />
        <PresenceCard presence={base.presence} connection={ready} />
      </>,
    );
    expect(screen.getByText("Connected to Discord")).toBeInTheDocument();

    const errorConn = {
      ...base.connection,
      mode: "live" as const,
      state: "error" as const,
      appIdConfigured: true,
      lastError: "IPC pipe unavailable",
    };
    rerender(
      <>
        <ConnectionPill connection={errorConn} />
        <PresenceCard presence={null} connection={errorConn} />
      </>,
    );
    expect(screen.getByText("Connection needs attention")).toBeInTheDocument();
    expect(screen.getByText("No presence published")).toBeInTheDocument();
  });
});
