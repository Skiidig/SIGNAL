/// <reference types="node" />
import { readFileSync } from "node:fs";
import { URL as NodeURL } from "node:url";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, TopbarStatusPill } from "./App";
import { DiscordPreviewCard } from "./v2/DiscordPreviewCard";
import type { DashboardState } from "./lib/types";
import * as browserMock from "./dev/mock";
import {
  failNextClear,
  failNextConfigSaveOnce,
  failNextPreviewSanitizeOnce,
  getMockState,
  mockInvoke,
  resetMock,
  setMockSnapshot,
} from "./dev/mock";

const FX_T0 = new Date("2026-12-12T10:00:00.000Z").getTime();

function buildFxSnapshot(mutate: (draft: DashboardState) => void): DashboardState {
  const draft = structuredClone(getMockState());
  mutate(draft);
  return draft;
}

function liveReadyFixture(options: {
  delivered?: boolean;
  paused?: boolean;
  connectedAppId?: string | null;
  lastSentAt?: number | null;
  publicationPending?: boolean;
} = {}): DashboardState {
  const {
    delivered = true,
    paused = false,
    connectedAppId = "123456789012345678",
    lastSentAt = FX_T0 + 500,
    publicationPending = !delivered,
  } = options;
  return buildFxSnapshot((draft) => {
    draft.config.experience.onboardingCompleted = true;
    draft.config.discord.mode = "live";
    draft.config.discord.appId = "123456789012345678";
    draft.environment.livePublicationAvailable = true;
    draft.environment.discordDetected = true;
    draft.environment.publicationScope = "Live publication build (supervised authorization)";
    draft.connection = {
      ...draft.connection,
      mode: "live",
      state: "ready",
      appIdConfigured: true,
      connectedAppId,
      lastError: null,
      nextAttemptAt: null,
      queued: publicationPending,
      publicationPending,
      lastSentAt,
      clearPending: false,
      clearUnconfirmed: false,
      clearRequestedAt: null,
    };
    if (paused) {
      draft.config.selection.mode = "paused";
      draft.selection = {
        ...draft.selection,
        mode: "paused",
        currentProfileId: null,
        source: "paused",
        reason: "Publishing is paused",
      };
      draft.presence = null;
    } else if (draft.presence) {
      draft.presence = {
        ...draft.presence,
        discordAppId: "123456789012345678",
        updatedAtMs: FX_T0,
      };
    }
  });
}

async function renderApp() {
  const user = userEvent.setup();
  render(<App />);
  await screen.findByRole("heading", { level: 1, name: "Overview" });
  const intro = screen.queryByRole("dialog", { name: /Your activity. Your presence./ });
  if (intro) {
    await user.click(within(intro).getByRole("button", { name: "Continue" }));
    await waitFor(() => expect(intro).not.toBeInTheDocument());
  }
  return user;
}

async function openView(user: ReturnType<typeof userEvent.setup>, label: string) {
  await user.click(screen.getByRole("button", { name: new RegExp(`^${label}`) }));
  await screen.findByRole("heading", { level: 1, name: label });
}

async function openConfiguredOpenCode(user: ReturnType<typeof userEvent.setup>) {
  await openView(user, "Applications");
  await user.click(screen.getByRole("radio", { name: "Configured" }));
  await user.type(screen.getByLabelText("Search applications"), "opencode");
  const row = screen.getAllByText("OpenCode").map((node) => node.closest("li")).find(Boolean) as HTMLElement;
  await user.click(row.querySelector(".app-row-trigger") as HTMLElement);
  await screen.findByRole("switch", { name: "Show on Discord" });
}

describe("SIGNAL production UI contract", () => {
  beforeEach(() => {
    resetMock();
  });

  afterEach(() => {
    cleanup();
  });

  it("renders the preview with truthful browser-simulation labels and no AMWin-RP on Overview", async () => {
    await renderApp();
    expect(
      screen.getByText(/Browser UI simulation — the sample backend is test-only/),
    ).toBeInTheDocument();
    expect(screen.getByText("Browser simulation")).toBeInTheDocument();
    const preview = screen.getAllByLabelText("Discord Rich Presence preview")[0];
    expect(within(preview).getAllByText("OpenCode").length).toBeGreaterThan(0);
    expect(screen.getAllByText("Preview session").length).toBeGreaterThan(0);
    const main = document.querySelector(".workspace") as HTMLElement;
    expect(within(main).queryByText(/AMWin/i)).not.toBeInTheDocument();
  });

  it("shows truthful transport status in the unified Now showing block and clamps unarmed live config saves", async () => {
    await renderApp();
    expect(screen.getByRole("heading", { name: "Now showing on Discord" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Selection details/ })).not.toBeInTheDocument();
    expect(screen.getAllByText("Preview session").length).toBeGreaterThan(0);

    // Unarmed mock build clamps a config save carrying discord.mode="live" back to mock.
    const config = getMockState().config;
    await mockInvoke("update_config", {
      config: { ...config, discord: { ...config.discord, mode: "live" } },
    });
    expect(getMockState().config.discord.mode).toBe("mock");
    expect(getMockState().connection.mode).toBe("mock");
    expect(screen.getAllByText("Preview session").length).toBeGreaterThan(0);

    // A live-ready fixture updates the unified status while preserving browser simulation provenance.
    act(() => {
      setMockSnapshot(liveReadyFixture({ delivered: true }));
    });
    expect(await screen.findByText("Live · Delivered")).toBeInTheDocument();
    expect(screen.getByText("Browser simulation")).toBeInTheDocument();
    expect(
      screen.getByText(/Browser UI simulation — the sample backend is test-only/),
    ).toBeInTheDocument();
  });

  it("preserves simulation banner/pill and never claims Connected or Delivered on live-capable inactive or backoff fixtures", async () => {
    const user = await renderApp();

    // FX-U1: live-capable inactive (livePublicationAvailable=true, transport stays mock).
    act(() => {
      setMockSnapshot(
        buildFxSnapshot((draft) => {
          draft.config.experience.onboardingCompleted = true;
          draft.environment.livePublicationAvailable = true;
          draft.environment.discordDetected = true;
          draft.environment.publicationScope = "Live publication build (supervised authorization)";
          draft.connection.mode = "mock";
          draft.connection.state = "mockReady";
        }),
      );
    });
    expect(screen.getByText("Browser simulation")).toBeInTheDocument();
    expect(
      screen.getByText(/Browser UI simulation — the sample backend is test-only/),
    ).toBeInTheDocument();
    const preview = screen.getAllByLabelText("Discord Rich Presence preview")[0];
    expect(within(preview).queryByText(/Connected|Delivered/i)).not.toBeInTheDocument();
    expect(screen.getAllByText("Preview session").length).toBeGreaterThan(0);

    await openView(user, "Diagnostics");
    expect(screen.getAllByText("Live · Off").length).toBeGreaterThan(0);
    await user.click(screen.getByRole("button", { name: /Technical details/ }));
    expect(screen.getByText("Detected (pipe unopened)")).toBeInTheDocument();
    expect(screen.queryByText(/^Connected$/)).not.toBeInTheDocument();

    // FX-U1: backoff on live-shaped fixture never claims Connected or Delivered.
    await openView(user, "Overview");
    act(() => {
      setMockSnapshot(
        buildFxSnapshot((draft) => {
          draft.config.experience.onboardingCompleted = true;
          draft.config.discord.mode = "live";
          draft.config.discord.appId = "123456789012345678";
          draft.environment.livePublicationAvailable = true;
          draft.environment.discordDetected = true;
          draft.connection = {
            ...draft.connection,
            mode: "live",
            state: "backoff",
            appIdConfigured: true,
            connectedAppId: null,
            reconnectAttempt: 2,
            nextAttemptAt: FX_T0 + 8_000,
            lastError: "Discord IPC unavailable",
            queued: true,
            publicationPending: true,
          };
        }),
      );
    });
    expect(screen.getByText("Browser simulation")).toBeInTheDocument();
    expect(
      screen.getByText(/Browser UI simulation — the sample backend is test-only/),
    ).toBeInTheDocument();
    expect(screen.getAllByText("Live · Waiting to retry").length).toBeGreaterThan(0);
    const backoffPreview = screen.getAllByLabelText("Discord Rich Presence preview")[0];
    expect(within(backoffPreview).queryByText(/Connected|Delivered/i)).not.toBeInTheDocument();

    await openView(user, "Diagnostics");
    expect(screen.getAllByText("Live · Waiting to retry").length).toBeGreaterThan(0);
    expect(screen.getByText(/Attempt 2/)).toBeInTheDocument();
  });

  it("opens Applications on Running with the clicked app selected from Overview", async () => {
    const user = await renderApp();

    // Configured running app: row click goes to Running with it selected.
    const openApps = screen.getByRole("list", { name: "Open apps" });
    const codeRow = within(openApps).getByText("OpenCode").closest("li") as HTMLElement;
    await user.click(codeRow.querySelector(".app-row-trigger") as HTMLElement);
    await screen.findByRole("heading", { level: 1, name: "Applications" });
    expect(screen.getByRole("radio", { name: "Running" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    expect(screen.queryByText("Select an app")).not.toBeInTheDocument();
    expect(await screen.findByRole("switch", { name: "Show on Discord" })).toBeInTheDocument();
    await waitFor(() => expect(screen.getByLabelText("Display name")).toHaveValue("OpenCode"));

    // Unconfigured running app: Customize goes to Running with a draft
    // inspector open directly (never the empty "Select an app" state).
    await openView(user, "Overview");
    const openAppsAgain = screen.getByRole("list", { name: "Open apps" });
    const appleRow = within(openAppsAgain).getByText("Apple Music").closest("li") as HTMLElement;
    await user.click(within(appleRow).getByRole("button", { name: "Customize" }));
    await screen.findByRole("heading", { level: 1, name: "Applications" });
    expect(screen.getByRole("radio", { name: "Running" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    expect(screen.queryByText("Select an app")).not.toBeInTheDocument();
    expect(await screen.findByRole("switch", { name: "Show on Discord" })).toBeInTheDocument();
    await waitFor(() =>
      expect(screen.getByLabelText("Display name")).toHaveValue("Apple Music"),
    );
    expect(getMockState().config.universalApps).toHaveLength(0);
  });

  it("shows Go live in the topbar and preview banner when live is off and hides it once live", async () => {
    setMockSnapshot(
      buildFxSnapshot((draft) => {
        draft.config.experience.onboardingCompleted = true;
        draft.environment.livePublicationAvailable = true;
        draft.config.discord.mode = "mock";
        draft.connection.mode = "mock";
        draft.connection.state = "mockReady";
        draft.configIssues = [
          {
            field: "discord.mode",
            message:
              "Startup always uses simulated transport. Live publication requires a separately authorized build and fresh session activation.",
            severity: "warning",
          },
        ];
      }),
    );
    const user = await renderApp();

    expect(
      screen.getByText("Preview mode — your Discord status isn't live yet."),
    ).toBeInTheDocument();
    expect(screen.queryByText(/Startup always uses simulated transport/)).not.toBeInTheDocument();
    // Topbar CTA + inline banner CTA, both wired to activateLivePublication.
    expect(screen.getAllByRole("button", { name: "Go live" })).toHaveLength(2);
    expect(screen.getByText("Browser simulation")).toBeInTheDocument();

    // The banner's subtle link still lands on the full Discord settings home.
    await user.click(screen.getByRole("button", { name: "Open Settings → Discord" }));
    await screen.findByRole("heading", { level: 1, name: "Settings" });
    expect(screen.getByRole("tab", { name: "Discord" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(screen.getByRole("button", { name: "Go live for this session" })).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: "Auto-connect on launch" })).toBeInTheDocument();

    await openView(user, "Overview");
    await user.click(screen.getAllByRole("button", { name: "Go live" })[0]);
    await waitFor(() => expect(getMockState().config.discord.mode).toBe("live"));
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: "Go live" })).not.toBeInTheDocument(),
    );
    expect(screen.queryByText(/your Discord status isn't live yet/)).not.toBeInTheDocument();
  });

  it("keeps honest preview messaging without a Go live action when live is unavailable in this build", async () => {
    setMockSnapshot(
      buildFxSnapshot((draft) => {
        draft.config.experience.onboardingCompleted = true;
        draft.environment.livePublicationAvailable = false;
        draft.configIssues = [
          {
            field: "discord.mode",
            message:
              "Startup always uses simulated transport. Live publication requires a separately authorized build and fresh session activation.",
            severity: "warning",
          },
        ];
      }),
    );
    await renderApp();

    expect(
      screen.getByText("Preview mode — live Discord isn't available in this build."),
    ).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Go live" })).not.toBeInTheDocument();
    expect(screen.queryByText(/Startup always uses simulated transport/)).not.toBeInTheDocument();
  });

  it("requires real ready state for Connected and unpaused matching evidence for Delivered", async () => {
    await renderApp();

    // Connected + publicationPending -> must NOT claim Delivered.
    act(() => {
      setMockSnapshot(liveReadyFixture({ delivered: false, publicationPending: true }));
    });
    expect(screen.getByText("Browser simulation")).toBeInTheDocument();
    expect(screen.getByText("Live · Update pending")).toBeInTheDocument();
    expect(screen.queryByText("Live · Delivered")).not.toBeInTheDocument();

    // Connected + stale lastSentAt (< presence.updatedAtMs) -> must NOT claim Delivered.
    act(() => {
      setMockSnapshot(
        liveReadyFixture({
          delivered: true,
          publicationPending: false,
          lastSentAt: FX_T0 - 5_000,
        }),
      );
    });
    expect(screen.getByText("Live · Update pending")).toBeInTheDocument();
    expect(screen.queryByText("Live · Delivered")).not.toBeInTheDocument();

    // Connected + mismatched connectedAppId -> must NOT claim Delivered.
    act(() => {
      setMockSnapshot(
        liveReadyFixture({
          delivered: true,
          publicationPending: false,
          connectedAppId: "999999999999999999",
        }),
      );
    });
    expect(screen.getByText("Live · Update pending")).toBeInTheDocument();
    expect(screen.queryByText("Live · Delivered")).not.toBeInTheDocument();

    // Connected + unpaused + settled + matching app ID & fresh timestamp -> Delivered.
    act(() => {
      setMockSnapshot(liveReadyFixture({ delivered: true }));
    });
    expect(screen.getByText("Browser simulation")).toBeInTheDocument();
    expect(screen.getByText("Live · Delivered")).toBeInTheDocument();

    // Connected + paused -> selection/presence null, never claims Delivered.
    act(() => {
      setMockSnapshot(liveReadyFixture({ delivered: true, paused: true }));
    });
    expect(screen.queryByText("Live · Delivered")).not.toBeInTheDocument();
    expect(screen.getByText("Broadcasting paused")).toBeInTheDocument();
  });

  it("topbar pill shows Live · Syncing while a live update is pending and Live · Connected when delivered", () => {
    const pending = liveReadyFixture({ delivered: true });
    pending.connection.queued = true;
    pending.connection.rateLimited = true;
    pending.connection.publicationPending = true;
    pending.connection.lastAckedName = "Claude Desktop";
    const { rerender } = render(<TopbarStatusPill state={pending} devPreview={false} />);
    expect(screen.getByText("Live · Syncing")).toBeInTheDocument();
    expect(screen.queryByText("Live · Connected")).not.toBeInTheDocument();

    // Rate-limited alone (no queued/publicationPending flags) is still syncing.
    const rateLimitedOnly = liveReadyFixture({ delivered: true });
    rateLimitedOnly.connection.rateLimited = true;
    rerender(<TopbarStatusPill state={rateLimitedOnly} devPreview={false} />);
    expect(screen.getByText("Live · Syncing")).toBeInTheDocument();
    expect(screen.queryByText("Live · Connected")).not.toBeInTheDocument();

    rerender(
      <TopbarStatusPill state={liveReadyFixture({ delivered: true })} devPreview={false} />,
    );
    expect(screen.getByText("Live · Connected")).toBeInTheDocument();
    expect(screen.queryByText("Live · Syncing")).not.toBeInTheDocument();
  });

  it("pauses and resumes broadcasting with native null selection/presence and preserved anchors", async () => {
    const user = await renderApp();
    const initialAnchor = getMockState().presence?.sessionStartMs;
    expect(typeof initialAnchor).toBe("number");

    await user.click(screen.getByRole("button", { name: "Pause" }));
    expect(await screen.findByText("Preview paused")).toBeInTheDocument();
    expect(getMockState().presence).toBeNull();
    expect(getMockState().selection.currentProfileId).toBeNull();
    expect(getMockState().detected.find((d) => d.profileId === "opencode")?.sessionStartMs).toBe(
      initialAnchor,
    );
    expect(getMockState().running.find((r) => r.profileId === "opencode")?.sessionStartMs).toBe(
      initialAnchor,
    );
    expect(screen.getAllByRole("button", { name: "Resume" }).length).toBeGreaterThan(0);

    await user.click(screen.getAllByRole("button", { name: "Resume" })[0]);
    await waitFor(() => expect(getMockState().presence).not.toBeNull());
    expect(getMockState().presence?.sessionStartMs).toBe(initialAnchor);
  });

  it("keeps the paused state during a stale config write, then restores on Resume", async () => {
    const before = getMockState();
    const user = await renderApp();
    await user.click(screen.getByRole("button", { name: "Pause" }));
    await screen.findByText("Preview paused");
    await mockInvoke("update_config", { config: before.config });
    expect(getMockState().presence).toBeNull();
    expect(getMockState().config.selection.mode).toBe("paused");
    await user.click(screen.getAllByRole("button", { name: "Resume" })[0]);
    await waitFor(() => expect(getMockState().presence?.activity.name).toBe("OpenCode"));
  });

  it("filters configured applications and toggles Show on Discord in the inspector", async () => {
    const user = await renderApp();
    await openConfiguredOpenCode(user);
    const toggle = screen.getByRole("switch", { name: "Show on Discord" });
    expect(toggle).toHaveAttribute("aria-checked", "true");
    await user.click(toggle);
    await waitFor(() => expect(toggle).toHaveAttribute("aria-checked", "false"));
    await waitFor(() =>
      expect(getMockState().config.profileOverrides.opencode?.enabled).toBe(false),
    );
  });

  it("creates a custom rule with sharing off by default", async () => {
    const user = await renderApp();
    await openView(user, "Applications");
    await user.click(screen.getByRole("button", { name: "Custom rule" }));
    await screen.findByRole("heading", { name: "New custom rule" });
    await user.type(screen.getByLabelText("Display name"), "Obsidian");
    await user.type(screen.getByLabelText("Executable name"), "Obsidian.exe");
    await user.click(screen.getByRole("button", { name: "Create rule" }));
    await waitFor(() => expect(getMockState().config.customProfiles).toHaveLength(1));
    expect(getMockState().config.customProfiles[0].enabled).toBe(false);
  });

  it("updates a general setting and persists it", async () => {
    const user = await renderApp();
    await openView(user, "Settings");
    const toggle = screen.getByRole("switch", { name: "Pause presence when idle" });
    expect(toggle).toHaveAttribute("aria-checked", "false");
    await user.click(toggle);
    await waitFor(() => expect(getMockState().config.idleDetection.enabled).toBe(true));
    expect(screen.queryByText(/AMWin/i)).not.toBeInTheDocument();
  });

  it("edits and saves activity details with a live draft preview", async () => {
    const user = await renderApp();
    await openConfiguredOpenCode(user);
    const details = screen.getByLabelText("Activity details");
    fireEvent.change(details, { target: { value: "Pairing with a local agent" } });
    await waitFor(() =>
      expect(
        within(screen.getAllByLabelText("Discord Rich Presence preview")[0]).getByText(
          "Pairing with a local agent",
        ),
      ).toBeInTheDocument(),
    );
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(await screen.findByText("Application updated")).toBeInTheDocument();
    await waitFor(() =>
      expect(getMockState().config.profileOverrides.opencode.details).toBe(
        "Pairing with a local agent",
      ),
    );
  });

  it("redacts a path in the native-sanitized draft preview", async () => {
    const user = await renderApp();
    await openConfiguredOpenCode(user);
    fireEvent.change(screen.getByLabelText("Activity state (optional)"), {
      target: { value: 'Working in "C:\\Fixture Root\\SyntheticProject\\example.txt"' },
    });
    const preview = screen.getAllByLabelText("Discord Rich Presence preview")[0];
    await waitFor(() => expect(within(preview).getByText(/\[path hidden\]/)).toBeInTheDocument());
    expect(preview).not.toHaveTextContent("SyntheticProject");
  });

  it("prepares a disabled Smart Defaults draft from the real running identity", async () => {
    const user = await renderApp();
    await openView(user, "Applications");
    const row = screen.getByText("Zen Browser").closest("li") as HTMLElement;
    await user.click(within(row).getByRole("button", { name: "Customize" }));

    const toggle = await screen.findByRole("switch", { name: "Show on Discord" });
    expect(toggle).toHaveAttribute("aria-checked", "false");
    expect(screen.getByLabelText("Display name")).toHaveValue("Zen Browser");
    const preview = screen.getAllByLabelText("Discord Rich Presence preview")[0];
    await waitFor(() => expect(within(preview).getByText("Browsing the web")).toBeInTheDocument());
    expect(getMockState().config.universalApps).toHaveLength(0);

    await user.click(screen.getByRole("button", { name: "Add application" }));
    await waitFor(() => expect(getMockState().config.universalApps).toHaveLength(1));
    const saved = getMockState().config.universalApps[0];
    expect(saved.displayName).toBe("Zen Browser");
    expect(saved.category).toBe("browser");
    expect(saved.activityLabel).toBe("Browsing the web");
    expect(saved.artwork.largeImage).toBeNull();
    expect(saved.enabled).toBe(false);
  });

  it("hides and restores an unconfigured observed app from Overview and Applications", async () => {
    const user = await renderApp();
    await user.click(screen.getByRole("button", { name: "Hide Zen Browser" }));
    await waitFor(() =>
      expect(getMockState().config.mutedApps).toEqual(["exe:zen.exe#mozilla-corporation"]),
    );
    expect(screen.queryByText("Zen Browser")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show hidden (1)" })).toBeInTheDocument();

    await openView(user, "Applications");
    expect(screen.getByRole("button", { name: "Show hidden (1)" })).toBeInTheDocument();
    expect(screen.queryByText("Zen Browser")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Show hidden (1)" }));
    await user.click(await screen.findByRole("button", { name: "Restore Zen Browser" }));
    await waitFor(() => expect(getMockState().config.mutedApps).toEqual([]));
    expect(screen.queryByRole("button", { name: "Show hidden (1)" })).not.toBeInTheDocument();
    expect(await screen.findByRole("button", { name: "Hide Zen Browser" })).toBeInTheDocument();
  });

  it("reorders configured priorities with move buttons and bound states", async () => {
    await mockInvoke("set_selection_mode", { mode: "priority" });
    const user = await renderApp();
    await openView(user, "Applications");
    await user.click(screen.getByRole("radio", { name: "Configured" }));
    const moveOpenCodeUp = await screen.findByRole("button", { name: "Move OpenCode up" });
    const moveOpenCodeDown = screen.getByRole("button", { name: "Move OpenCode down" });
    expect(moveOpenCodeUp).toBeDisabled();
    expect(moveOpenCodeDown).not.toBeDisabled();

    await user.click(moveOpenCodeDown);
    await waitFor(() => {
      const state = getMockState();
      const openCode = state.detected.find((item) => item.profileId === "opencode")!;
      const codex = state.detected.find((item) => item.profileId === "codex-desktop")!;
      expect(codex.priority).toBeGreaterThan(openCode.priority);
      expect(state.config.profileOverrides["codex-desktop"]?.priority).toBeGreaterThan(
        state.config.profileOverrides["opencode"]?.priority ?? -1,
      );
    });
    expect(screen.getByRole("button", { name: "Move Codex up" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Move OpenCode down" })).not.toBeDisabled();

    await user.click(screen.getByRole("button", { name: "Move OpenCode up" }));
    await waitFor(() => {
      const state = getMockState();
      const openCode = state.detected.find((item) => item.profileId === "opencode")!;
      const codex = state.detected.find((item) => item.profileId === "codex-desktop")!;
      expect(openCode.priority).toBeGreaterThan(codex.priority);
    });
    expect(screen.getByRole("button", { name: "Move OpenCode up" })).toBeDisabled();
  });

  it("redacts display name and artwork tooltip text in the draft preview", async () => {
    const user = await renderApp();
    // Built-in display names are not editable; use an editable universal
    // draft (Zen Browser from Running) to exercise name redaction.
    await openView(user, "Applications");
    const row = screen.getByText("Zen Browser").closest("li") as HTMLElement;
    await user.click(within(row).getByRole("button", { name: "Customize" }));
    await screen.findByRole("switch", { name: "Show on Discord" });
    const name = screen.getByLabelText("Display name");
    await user.clear(name);
    await user.type(name, 'C:\\Fixture Root\\SyntheticProject\\display.txt');
    await user.click(screen.getByText("Advanced & technical details"));
    fireEvent.change(screen.getByLabelText("Large image text"), {
      target: { value: 'C:\\Fixture Root\\SyntheticProject\\large.txt' },
    });
    const preview = screen.getAllByLabelText("Discord Rich Presence preview")[0];
    await waitFor(() => expect(within(preview).getByText(/\[path hidden\]/)).toBeInTheDocument());
    expect(preview).not.toHaveTextContent("SyntheticProject");
    await waitFor(() => {
      const image = preview.querySelector("img.discord-large-art");
      expect(image?.getAttribute("title")).toBe("[path hidden]");
    });
  });

  it("never shows raw draft text when the sanitizer fails", async () => {
    const user = await renderApp();
    await openConfiguredOpenCode(user);
    const preview = screen.getAllByLabelText("Discord Rich Presence preview")[0];
    await waitFor(() => expect(within(preview).getByText("AI coding agent")).toBeInTheDocument());
    failNextPreviewSanitizeOnce();
    fireEvent.change(screen.getByLabelText("Activity state (optional)"), {
      target: { value: 'C:\\Fixture Root\\SyntheticProject\\secret.txt' },
    });
    expect((await screen.findAllByText(/Draft preview unavailable/)).length).toBeGreaterThan(0);
    expect(preview).not.toHaveTextContent("SyntheticProject");
    expect(within(preview).getByText("Preview unavailable")).toBeInTheDocument();
  });

  it("supports keyboard navigation, skip link and diagnostics logs", async () => {
    await renderApp();
    expect(screen.getByRole("link", { name: "Skip to workspace" })).toHaveAttribute(
      "href",
      "#main-workspace",
    );
    fireEvent.keyDown(window, { key: "4", altKey: true });
    await screen.findByRole("heading", { level: 1, name: "Diagnostics" });
    expect(await screen.findByRole("log", { name: "Redacted application logs" })).toBeInTheDocument();
    expect(screen.getByText("Copy report")).toBeInTheDocument();
    await screen.getByRole("button", { name: /Technical details/ }).click();
    expect(screen.getByText(/Preview \/ mock build/)).toBeInTheDocument();
  });

  it("reports clear as pending until the mock transport acknowledges it", async () => {
    const user = await renderApp();
    await user.click(screen.getByRole("button", { name: "Clear" }));
    const pending = await screen.findByRole("button", { name: "Clearing…" });
    expect(pending).toBeDisabled();
    expect(pending).toHaveAttribute("aria-busy", "true");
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
    expect(screen.getByText("Clear unconfirmed — retry")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Cleared" })).not.toBeInTheDocument();
  });

  it("reports a no-op clear without claiming anything was cleared", async () => {
    const user = await renderApp();
    await user.click(screen.getByRole("button", { name: "Pause" }));
    await screen.findByText("Preview paused");
    await user.click(screen.getByRole("button", { name: "Clear" }));
    expect(await screen.findByText("No published activity to clear")).toBeInTheDocument();
    expect(screen.queryByText("Activity cleared")).not.toBeInTheDocument();
  });

  it("rejects a previously unseen old ACK on the immediate response to a new Clear", async () => {
    const user = await renderApp();
    const stale = buildFxSnapshot((draft) => {
      draft.connection.clearPending = false;
      draft.connection.clearUnconfirmed = false;
      draft.connection.clearRequestedAt = null;
      draft.connection.clearAckAt = Date.now() - 60_000;
    });
    const invoke = vi.spyOn(browserMock, "mockInvoke").mockResolvedValueOnce(stale);
    await user.click(screen.getByRole("button", { name: "Clear" }));
    expect(invoke).toHaveBeenCalledWith("clear_activity", {});
    expect(screen.getByRole("button", { name: "Clear" })).toBeEnabled();
    expect(screen.queryByText("Activity cleared")).not.toBeInTheDocument();
  });

  it("re-enables Clear after Resume supersedes a pending clear", async () => {
    const user = await renderApp();
    await user.click(screen.getByRole("button", { name: "Clear" }));
    await screen.findByRole("button", { name: "Clearing…" });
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
  });

  it("keeps a late clear ACK silent after explicit Resume", async () => {
    const user = await renderApp();
    const requestedAt = Date.now();
    await user.click(screen.getByRole("button", { name: "Clear" }));
    await screen.findByRole("button", { name: /^Clearing/ });
    await user.click(screen.getAllByRole("button", { name: "Resume" })[0]);
    act(() => setMockSnapshot(buildFxSnapshot((draft) => {
      draft.connection.clearPending = true;
      draft.connection.clearRequestedAt = requestedAt;
    })));
    act(() => setMockSnapshot(buildFxSnapshot((draft) => {
      draft.connection.clearPending = false;
      draft.connection.clearRequestedAt = null;
      draft.connection.clearAckAt = requestedAt + 1_000;
    })));
    expect(screen.getByRole("button", { name: "Clear" })).toBeEnabled();
    expect(screen.queryByText("Activity cleared")).not.toBeInTheDocument();
  });

  it("reports a current no-op when a previous ACK shares the same timestamp", async () => {
    const user = await renderApp();
    const at = Date.now() + 1_000;
    vi.spyOn(browserMock, "mockInvoke").mockResolvedValueOnce(buildFxSnapshot((draft) => {
      draft.connection.clearAckAt = at;
      draft.connection.clearNoopAt = at;
    }));
    await user.click(screen.getByRole("button", { name: "Clear" }));
    expect(await screen.findByText("No published activity to clear")).toBeInTheDocument();
    expect(screen.queryByText("Activity cleared")).not.toBeInTheDocument();
  });

  it("rejects stale prior ACK on pending/unconfirmed clear and settles cleanly when clearRequestedAt becomes null", async () => {
    await renderApp();
    const staleAckAt = FX_T0 - 60_000;
    const requestedAt = FX_T0;
    const currentAckAt = FX_T0 + 400;

    // Pending clear with stale prior ACK must stay pending and never show Cleared.
    act(() => {
      setMockSnapshot(
        buildFxSnapshot((draft) => {
          draft.config.experience.onboardingCompleted = true;
          draft.config.selection.mode = "paused";
          draft.selection.mode = "paused";
          draft.selection.currentProfileId = null;
          draft.presence = null;
          draft.connection.clearPending = true;
          draft.connection.clearUnconfirmed = false;
          draft.connection.clearRequestedAt = requestedAt;
          draft.connection.clearAckAt = staleAckAt;
          draft.connection.clearNoopAt = null;
        }),
      );
    });
    const pendingBtn = screen.getByRole("button", { name: "Clearing…" });
    expect(pendingBtn).toBeDisabled();
    expect(pendingBtn).toHaveAttribute("aria-busy", "true");
    expect(screen.getByText("Clearing activity…")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Cleared" })).not.toBeInTheDocument();
    expect(screen.queryByText("Activity cleared")).not.toBeInTheDocument();

    // Unconfirmed/retry clear with stale prior ACK offers Retry clear and never claims Cleared.
    act(() => {
      setMockSnapshot(
        buildFxSnapshot((draft) => {
          draft.config.experience.onboardingCompleted = true;
          draft.config.selection.mode = "paused";
          draft.selection.mode = "paused";
          draft.selection.currentProfileId = null;
          draft.presence = null;
          draft.connection.clearPending = true;
          draft.connection.clearUnconfirmed = true;
          draft.connection.clearRequestedAt = requestedAt;
          draft.connection.clearAckAt = staleAckAt;
          draft.connection.clearNoopAt = null;
        }),
      );
    });
    const retryBtn = screen.getByRole("button", { name: "Retry clear" });
    expect(retryBtn).toBeEnabled();
    expect(retryBtn).not.toHaveAttribute("aria-busy", "true");
    expect(screen.getByText("Clear unconfirmed — retry")).toBeInTheDocument();
    expect(screen.queryByText("Activity cleared")).not.toBeInTheDocument();

    // Settling snapshot clears clearRequestedAt to null and carries current ACK >= requestedAt.
    act(() => {
      setMockSnapshot(
        buildFxSnapshot((draft) => {
          draft.config.experience.onboardingCompleted = true;
          draft.config.selection.mode = "paused";
          draft.selection.mode = "paused";
          draft.selection.currentProfileId = null;
          draft.presence = null;
          draft.connection.clearPending = false;
          draft.connection.clearUnconfirmed = false;
          draft.connection.clearRequestedAt = null;
          draft.connection.clearAckAt = currentAckAt;
          draft.connection.clearNoopAt = null;
        }),
      );
    });
    expect(screen.getByRole("button", { name: "Cleared" })).toBeInTheDocument();
    expect(screen.getByText("Activity cleared")).toBeInTheDocument();
  });

  it("distinguishes settling no-op from ACK and ignores stale ACK when a pending clear is superseded", async () => {
    await renderApp();
    const staleAckAt = FX_T0 - 30_000;
    const requestedAt = FX_T0;

    // Pending clear superseded without a current ACK -> returns to Clear, never Cleared.
    act(() => {
      setMockSnapshot(
        buildFxSnapshot((draft) => {
          draft.config.experience.onboardingCompleted = true;
          draft.connection.clearPending = true;
          draft.connection.clearUnconfirmed = false;
          draft.connection.clearRequestedAt = requestedAt;
          draft.connection.clearAckAt = staleAckAt;
        }),
      );
    });
    expect(screen.getByRole("button", { name: "Clearing…" })).toBeDisabled();

    act(() => {
      setMockSnapshot(
        buildFxSnapshot((draft) => {
          draft.config.experience.onboardingCompleted = true;
          draft.connection.clearPending = false;
          draft.connection.clearUnconfirmed = false;
          draft.connection.clearRequestedAt = null;
          draft.connection.clearAckAt = staleAckAt;
        }),
      );
    });
    expect(screen.getByRole("button", { name: "Clear" })).toBeEnabled();
    expect(screen.queryByText("Activity cleared")).not.toBeInTheDocument();

    // Later unrelated background ACK does not trigger a spurious user Cleared notice.
    act(() => {
      setMockSnapshot(
        buildFxSnapshot((draft) => {
          draft.config.experience.onboardingCompleted = true;
          draft.connection.clearPending = false;
          draft.connection.clearUnconfirmed = false;
          draft.connection.clearRequestedAt = null;
          draft.connection.clearAckAt = requestedAt + 5_000;
        }),
      );
    });
    expect(screen.queryByText("Activity cleared")).not.toBeInTheDocument();

    // Settling no-op with clearRequestedAt becoming null reports no-op, not Cleared.
    const secondReq = requestedAt + 10_000;
    act(() => {
      setMockSnapshot(
        buildFxSnapshot((draft) => {
          draft.config.experience.onboardingCompleted = true;
          draft.connection.clearPending = true;
          draft.connection.clearUnconfirmed = false;
          draft.connection.clearRequestedAt = secondReq;
          draft.connection.clearAckAt = requestedAt + 5_000;
          draft.connection.clearNoopAt = null;
        }),
      );
    });
    act(() => {
      setMockSnapshot(
        buildFxSnapshot((draft) => {
          draft.config.experience.onboardingCompleted = true;
          draft.connection.clearPending = false;
          draft.connection.clearUnconfirmed = false;
          draft.connection.clearRequestedAt = null;
          draft.connection.clearAckAt = requestedAt + 5_000;
          draft.connection.clearNoopAt = secondReq + 200;
        }),
      );
    });
    expect(screen.getByText("No published activity to clear")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Clear" })).toBeInTheDocument();
    expect(screen.queryByText("Activity cleared")).not.toBeInTheDocument();
  });

  it("projects truthful running state and elapsed timer when the Running list is hidden", async () => {
    const user = await renderApp();
    act(() => {
      setMockSnapshot(
        buildFxSnapshot((draft) => {
          draft.config.experience.onboardingCompleted = true;
          draft.config.discovery.showRunningApps = false;
          draft.running = [];
        }),
      );
    });
    expect(screen.getByText("Running list hidden")).toBeInTheDocument();
    expect(document.querySelector(".activity-hero-clock")?.textContent?.trim()).toMatch(
      /^00:24:\d{2}$/,
    );

    await openConfiguredOpenCode(user);
    const row = screen.getAllByText("OpenCode").map((n) => n.closest("li")).find(Boolean) as HTMLElement;
    expect(within(row).getByText("Running")).toBeInTheDocument();
    const preview = screen.getAllByLabelText("Discord Rich Presence preview")[0];
    expect(within(preview).getByText(/00:24:\d{2} elapsed/)).toBeInTheDocument();
    await user.keyboard("{Escape}");

    await openView(user, "Diagnostics");
    await user.click(screen.getByRole("button", { name: /Technical details/ }));
    const openCodeAdapter = screen
      .getAllByText("OpenCode")
      .map((n) => n.closest(".adapter-row"))
      .find(Boolean) as HTMLElement;
    expect(within(openCodeAdapter).getByText(/running/)).toBeInTheDocument();
  });

  it("does not display a Settings success toast when update_config fails", async () => {
    const user = await renderApp();
    await openView(user, "Settings");
    await user.click(screen.getByRole("tab", { name: "Discord" }));
    await user.click(screen.getByRole("button", { name: "Advanced" }));
    failNextConfigSaveOnce();
    await user.type(screen.getByLabelText("Public Application ID"), "123456789012345678");
    await user.click(screen.getByRole("button", { name: "Save App ID" }));
    expect(await screen.findByText("Save failed")).toBeInTheDocument();
    expect(screen.queryByText("Public application ID saved locally")).not.toBeInTheDocument();
  });

  it("uses the built-in SIGNAL Application ID by default and can reset a custom override", async () => {
    const user = await renderApp();
    await openView(user, "Settings");
    await user.click(screen.getByRole("tab", { name: "Discord" }));
    await user.click(screen.getByRole("button", { name: "Advanced" }));

    // Fresh install: built-in ID in effect, no setup warning, no reset action.
    expect(
      await screen.findByText(/Using built-in SIGNAL Application ID \(1577898853691293777\)/),
    ).toBeInTheDocument();
    expect(screen.queryByText("Application ID needed")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Use built-in SIGNAL ID" })).not.toBeInTheDocument();
    expect(getMockState().config.discord.appId).toBeNull();

    // Custom override saves and is distinguished from the built-in.
    await user.type(screen.getByLabelText("Public Application ID"), "123456789012345678");
    await user.click(screen.getByRole("button", { name: "Save App ID" }));
    expect(await screen.findByText("Public application ID saved locally")).toBeInTheDocument();
    expect(getMockState().config.discord.appId).toBe("123456789012345678");
    expect(await screen.findByText(/Using your custom Application ID/)).toBeInTheDocument();

    // Reset returns to the built-in default (storage back to null).
    await user.click(screen.getByRole("button", { name: "Use built-in SIGNAL ID" }));
    expect(await screen.findByText("Using built-in SIGNAL Application ID")).toBeInTheDocument();
    expect(getMockState().config.discord.appId).toBeNull();
    expect(
      await screen.findByText(/Using built-in SIGNAL Application ID \(1577898853691293777\)/),
    ).toBeInTheDocument();
  });

  it("keeps a keyboard-toggled general setting unchanged when saving fails", async () => {
    const user = await renderApp();
    await openView(user, "Settings");
    const idle = screen.getByRole("switch", { name: "Pause presence when idle" });
    idle.focus();
    failNextConfigSaveOnce();
    await user.keyboard(" ");
    expect(await screen.findByText("Save failed")).toBeInTheDocument();
    expect(idle).toHaveFocus();
    expect(idle).toHaveAttribute("aria-checked", "false");
    expect(getMockState().config.idleDetection.enabled).toBe(false);
    expect(getMockState().presence?.profileId).toBe("opencode");
  });

  it("navigates Settings tabs by keyboard and can quit from General", async () => {
    const user = await renderApp();
    await openView(user, "Settings");
    const general = screen.getByRole("tab", { name: "General" });
    general.focus();
    await user.keyboard("{End}");
    expect(screen.getByRole("tab", { name: "Privacy" })).toHaveFocus();
    await user.keyboard("{Home}");
    expect(general).toHaveFocus();
    const panel = screen.getByRole("tabpanel", { name: "General" });
    expect(general.getAttribute("aria-controls")).toBe(panel.id);
    expect(screen.queryByText(/AMWin/i)).not.toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Discord" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Privacy" })).toBeInTheDocument();
    expect(screen.queryByRole("tab", { name: "Sharing" })).not.toBeInTheDocument();
    expect(screen.queryByRole("tab", { name: "Advanced" })).not.toBeInTheDocument();

    await user.click(screen.getByRole("tab", { name: "Privacy" }));
    expect(screen.queryByText(/AMWin/i)).not.toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: "General" }));
    const quit = screen.getByRole("button", { name: "Quit SIGNAL" });
    quit.focus();
    await user.keyboard("{Enter}");
    expect(await screen.findByText("Quit simulated in browser preview")).toBeVisible();
  });

  it("binds real tray preferences only when the tray is available", async () => {
    const user = await renderApp();
    await openView(user, "Settings");
    // Unavailable path (default fixture): switches disabled, fallback copy.
    const closeToTray = screen.getByRole("switch", { name: "Close window to tray" });
    const startMinimised = screen.getByRole("switch", { name: "Start minimised in tray" });
    expect(closeToTray).toBeDisabled();
    expect(startMinimised).toBeDisabled();
    expect(screen.getByText(/dashboard remains visible and closing the window quits/)).toBeVisible();

    // Available path: same switches enable and persist config.tray.
    setMockSnapshot(
      buildFxSnapshot((draft) => {
        draft.environment.trayAvailable = true;
      }),
    );
    await waitFor(() => expect(closeToTray).not.toBeDisabled());
    expect(closeToTray).toBeChecked();
    expect(startMinimised).not.toBeChecked();
    await user.click(closeToTray);
    await waitFor(() => expect(getMockState().config.tray.closeToTray).toBe(false));
    await user.click(startMinimised);
    await waitFor(() => expect(getMockState().config.tray.startMinimized).toBe(true));
  });

  it("toggles Auto-connect on launch in Settings and reflects it in Diagnostics", async () => {
    setMockSnapshot(
      buildFxSnapshot((draft) => {
        draft.config.experience.onboardingCompleted = true;
        draft.environment.livePublicationAvailable = true;
        draft.config.discord.appId = "123456789012345678";
      }),
    );
    const user = await renderApp();
    await openView(user, "Settings");
    await user.click(screen.getByRole("tab", { name: "Discord" }));
    const autoConnect = screen.getByRole("switch", { name: "Auto-connect on launch" });
    expect(autoConnect).not.toBeDisabled();
    expect(autoConnect).toHaveAttribute("aria-checked", "false");
    await user.click(autoConnect);
    await waitFor(() => expect(getMockState().environment.liveConsentGranted).toBe(true));
    expect(getMockState().environment.liveConsentAppId).toBe("123456789012345678");
    await waitFor(() =>
      expect(
        screen.getByRole("switch", { name: "Auto-connect on launch" }),
      ).toHaveAttribute("aria-checked", "true"),
    );

    await openView(user, "Diagnostics");
    await user.click(screen.getByRole("button", { name: /Technical details/ }));
    expect(screen.getByText("Granted")).toBeVisible();
    expect(screen.getByText("Not held")).toBeVisible();

    await openView(user, "Settings");
    await user.click(screen.getByRole("tab", { name: "Discord" }));
    await user.click(screen.getByRole("switch", { name: "Auto-connect on launch" }));
    await waitFor(() => expect(getMockState().environment.liveConsentGranted).toBe(false));
    expect(getMockState().environment.liveConsentAppId).toBeNull();
    expect(getMockState().config.discord.mode).toBe("mock");
  });

  it("rejects browser startup registration and bulk startup changes at the command boundary", async () => {
    const stale = getMockState().config;
    const startupError = "Startup registration requires a reusable LocalAppData profile.";
    const bulkStartupError =
      "Startup registration can only be changed with the Start SIGNAL with Windows toggle.";
    await expect(mockInvoke("set_startup_enabled", { enabled: true })).rejects.toThrow(startupError);
    await expect(mockInvoke("set_startup_enabled", { enabled: false })).rejects.toThrow(startupError);
    const actual = structuredClone(stale);
    actual.startup.enabled = true;
    await expect(mockInvoke("update_config", { config: actual })).rejects.toThrow(bulkStartupError);
    await mockInvoke("update_config", { config: stale });
    expect(getMockState().environment.startupRegistered).toBe(false);

    // Even a startup-capable fixture rejects bulk update_config startup writes.
    setMockSnapshot(
      buildFxSnapshot((draft) => {
        draft.environment.startupChangeAllowed = true;
        draft.environment.livePublicationAvailable = true;
      }),
    );
    const capableBulk = getMockState().config;
    capableBulk.startup.enabled = true;
    await expect(mockInvoke("update_config", { config: capableBulk })).rejects.toThrow(bulkStartupError);
  });

  it("binds real Windows startup only when allowed", async () => {
    const user = await renderApp();
    await openView(user, "Settings");
    const osStartup = screen.getByRole("switch", { name: "Start SIGNAL with Windows" });
    expect(osStartup).toBeDisabled();
    expect(osStartup).toHaveAttribute("aria-checked", "false");
    expect(osStartup).toHaveAccessibleDescription(/Unavailable without a reusable LocalAppData profile/);
    await expect(mockInvoke("set_startup_enabled", { enabled: true })).rejects.toThrow(
      "Startup registration requires a reusable LocalAppData profile.",
    );
    await expect(mockInvoke("set_startup_enabled", { enabled: false })).rejects.toThrow(
      "Startup registration requires a reusable LocalAppData profile.",
    );
    expect(getMockState().config.startup.enabled).toBe(false);
    expect(getMockState().environment.startupRegistered).toBe(false);

    // A reusable live fixture permits the real HKCU Run toggle.
    act(() => {
      setMockSnapshot(
        buildFxSnapshot((draft) => {
          draft.config.experience.onboardingCompleted = true;
          draft.environment.livePublicationAvailable = true;
          draft.environment.startupChangeAllowed = true;
          draft.environment.startupRegistered = false;
        }),
      );
    });
    await waitFor(() => expect(osStartup).not.toBeDisabled());
    expect(osStartup).toHaveAttribute("aria-checked", "false");
    expect(osStartup).toHaveAccessibleDescription(/isolated HKCU Run entry for this profile/);

    failNextConfigSaveOnce();
    osStartup.focus();
    await user.keyboard(" ");
    expect(await screen.findByText("Save failed")).toBeInTheDocument();
    expect(osStartup).toHaveAttribute("aria-checked", "false");
    expect(getMockState().config.startup.enabled).toBe(false);
    expect(getMockState().environment.startupRegistered).toBe(false);

    await user.keyboard(" ");
    await waitFor(() => expect(osStartup).toHaveAttribute("aria-checked", "true"));
    expect(getMockState().config.startup.enabled).toBe(true);
    expect(getMockState().environment.startupRegistered).toBe(true);

    await user.click(osStartup);
    await waitFor(() => expect(osStartup).toHaveAttribute("aria-checked", "false"));
    expect(getMockState().config.startup.enabled).toBe(false);
    expect(getMockState().environment.startupRegistered).toBe(false);
  });

  it("keeps the selected session anchor when Running is hidden", async () => {
    const initial = getMockState();
    const anchor = initial.presence?.sessionStartMs;
    expect(initial.presence?.profileId).toBe("opencode");
    expect(typeof anchor).toBe("number");
    const user = await renderApp();
    await openView(user, "Settings");
    await user.click(screen.getByRole("tab", { name: "Privacy" }));
    const running = screen.getByRole("switch", { name: "Show running applications" });
    expect(running).toHaveAttribute("aria-checked", "true");
    await user.click(running);
    await waitFor(() => expect(running).toHaveAttribute("aria-checked", "false"));
    expect(getMockState().running).toEqual([]);
    expect(getMockState().presence?.profileId).toBe("opencode");
    expect(getMockState().presence?.sessionStartMs).toBe(anchor);
    expect(getMockState().connection.mode).toBe("mock");
    await openView(user, "Overview");
    expect(screen.getByText("Running list hidden")).toBeInTheDocument();
  });

  it("honors reduced motion through Settings and the real imported tokens.css rules", async () => {
    // Vitest disables CSS transforms for this suite; read the actual stylesheets.
    const mainSource = readFileSync(new NodeURL("./main.tsx", import.meta.url), "utf8");
    const tokensCss = readFileSync(new NodeURL("./styles/tokens.css", import.meta.url), "utf8");
    const reducedDuration = /^(?:0\.01ms|0\.00001s)$/;
    expect(mainSource).toContain("./styles/tokens.css");
    expect(mainSource).toContain("./styles/layout.css");
    expect(mainSource).toContain("./styles/components.css");
    expect(mainSource).not.toContain("./styles/global.css");
    expect(mainSource).not.toContain("precision-fixes.css");
    expect(tokensCss).toMatch(/@media\s*\(prefers-reduced-motion:\s*reduce\)/);

    const styleEl = document.createElement("style");
    styleEl.textContent = tokensCss;
    document.head.appendChild(styleEl);
    try {
      const user = await renderApp();
      const shell = document.querySelector(".app-shell") as HTMLElement;
      const navBtn = document.querySelector(".rail-nav-btn") as HTMLElement;
      expect(shell).not.toHaveClass("motion-reduced");
      expect(getComputedStyle(navBtn).transitionDuration).not.toMatch(reducedDuration);

      await openView(user, "Settings");
      const motionGroup = screen.getByRole("radiogroup", { name: "Motion preference" });
      await user.click(within(motionGroup).getByRole("radio", { name: "Reduced" }));
      await waitFor(() => expect(getMockState().config.appearance.motion).toBe("reduced"));
      expect(shell).toHaveClass("motion-reduced");
      expect(getComputedStyle(navBtn).transitionDuration).toMatch(reducedDuration);
      expect(getComputedStyle(navBtn).animationDuration).toMatch(reducedDuration);
      expect(getComputedStyle(navBtn).scrollBehavior).toBe("auto");

      await user.click(within(motionGroup).getByRole("radio", { name: "Follow Windows" }));
      await waitFor(() => expect(getMockState().config.appearance.motion).toBe("system"));
      expect(shell).not.toHaveClass("motion-reduced");
      expect(getComputedStyle(navBtn).transitionDuration).not.toMatch(reducedDuration);
    } finally {
      styleEl.remove();
    }
  });

  it("contains focus in compact Applications inspector drawer, handles Escape/dirty guard, and restores trigger focus", async () => {
    const originalWidth = window.innerWidth;
    Object.defineProperty(window, "innerWidth", { configurable: true, writable: true, value: 960 });
    try {
      const user = await renderApp();
      await openView(user, "Applications");
      await user.click(screen.getByRole("radio", { name: "Configured" }));
      await user.type(screen.getByLabelText("Search applications"), "opencode");
      const row = screen.getAllByText("OpenCode").map((n) => n.closest("li")).find(Boolean) as HTMLElement;
      const editBtn = within(row).getByRole("button", { name: "Customize" });
      await user.click(editBtn);

      const drawer = await screen.findByRole("dialog", { name: "Application inspector" });
      expect(drawer).toHaveAttribute("aria-modal", "true");
      expect(drawer.contains(document.activeElement)).toBe(true);

      // Tab from the last focusable wraps to the first; Shift+Tab from first wraps to last.
      const focusables = Array.from(
        drawer.querySelectorAll<HTMLElement>(
          'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
        ),
      );
      expect(focusables.length).toBeGreaterThan(2);
      const first = focusables[0];
      const last = focusables[focusables.length - 1];

      last.focus();
      expect(document.activeElement).toBe(last);
      await user.keyboard("{Tab}");
      expect(document.activeElement).toBe(first);

      await user.keyboard("{Shift>}{Tab}{/Shift}");
      expect(document.activeElement).toBe(last);

      // Dirty edit + Escape triggers dirty guard; second Escape cancels guard ("Stay").
      fireEvent.change(within(drawer).getByLabelText("Activity details"), {
        target: { value: "Unsaved compact edit" },
      });
      await user.keyboard("{Escape}");
      expect(
        await within(drawer).findByRole("alertdialog", { name: "Unsaved changes confirmation" }),
      ).toBeInTheDocument();
      await user.keyboard("{Escape}");
      expect(
        within(drawer).queryByRole("alertdialog", { name: "Unsaved changes confirmation" }),
      ).not.toBeInTheDocument();
      expect(screen.getByRole("dialog", { name: "Application inspector" })).toBeInTheDocument();

      // Discard edits, then Escape closes drawer and restores focus to the triggering Edit button.
      await user.click(within(drawer).getByRole("button", { name: "Discard" }));
      await user.keyboard("{Escape}");
      await waitFor(() =>
        expect(screen.queryByRole("dialog", { name: "Application inspector" })).not.toBeInTheDocument(),
      );
      expect(document.activeElement).toBe(editBtn);

      // Custom rule button also moves focus into compact drawer and restores on Escape.
      const customBtn = screen.getByRole("button", { name: "Custom rule" });
      await user.click(customBtn);
      const customDrawer = await screen.findByRole("dialog", { name: "Application inspector" });
      expect(customDrawer.contains(document.activeElement)).toBe(true);
      await user.keyboard("{Escape}");
      await waitFor(() =>
        expect(screen.queryByRole("dialog", { name: "Application inspector" })).not.toBeInTheDocument(),
      );
      expect(document.activeElement).toBe(customBtn);
    } finally {
      Object.defineProperty(window, "innerWidth", {
        configurable: true,
        writable: true,
        value: originalWidth,
      });
    }
  });

  it("moves DOM focus with Arrow keys in Settings tabs and Segmented radiogroups", async () => {
    const user = await renderApp();
    await openView(user, "Settings");

    const generalTab = screen.getByRole("tab", { name: "General" });
    generalTab.focus();
    await user.keyboard("{ArrowDown}");
    const discordTab = screen.getByRole("tab", { name: "Discord" });
    expect(discordTab).toHaveAttribute("aria-selected", "true");
    expect(document.activeElement).toBe(discordTab);

    await user.keyboard("{ArrowUp}");
    expect(generalTab).toHaveAttribute("aria-selected", "true");
    expect(document.activeElement).toBe(generalTab);

    const motionGroup = screen.getByRole("radiogroup", { name: "Motion preference" });
    const followRadio = within(motionGroup).getByRole("radio", { name: "Follow Windows" });
    followRadio.focus();
    await user.keyboard("{ArrowRight}");
    const reducedRadio = within(motionGroup).getByRole("radio", { name: "Reduced" });
    await waitFor(() => expect(reducedRadio).toHaveAttribute("aria-checked", "true"));
    expect(document.activeElement).toBe(reducedRadio);
  });

  it("keeps unsaved Smart Defaults draft local and never mutates profileOverrides when toggled", async () => {
    const user = await renderApp();
    await openView(user, "Applications");
    const row = screen.getByText("Zen Browser").closest("li") as HTMLElement;
    await user.click(within(row).getByRole("button", { name: "Customize" }));

    const toggle = await screen.findByRole("switch", { name: "Show on Discord" });
    expect(toggle).toHaveAttribute("aria-checked", "false");
    expect(getMockState().config.universalApps).toHaveLength(0);

    await user.click(toggle);
    expect(toggle).toHaveAttribute("aria-checked", "true");
    expect(getMockState().config.universalApps).toHaveLength(0);
    expect(
      Object.keys(getMockState().config.profileOverrides).some((id) => id.startsWith("new:")),
    ).toBe(false);
  });

  it("keeps broadcasting paused when an application is pinned", async () => {
    const user = await renderApp();
    await user.click(screen.getByRole("button", { name: "Pause" }));
    await screen.findByText("Preview paused");
    await openConfiguredOpenCode(user);
    await user.click(screen.getByRole("button", { name: "Pin OpenCode" }));
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Unpin OpenCode" })).toBeInTheDocument(),
    );
    expect(screen.queryByRole("button", { name: "Pause" })).not.toBeInTheDocument();
    expect(getMockState().config.selection.mode).toBe("paused");
    expect(getMockState().config.selection.pinnedProfileId).toBe("opencode");
  });

  it("configures an installed application without enabling sharing", async () => {
    const user = await renderApp();
    await openView(user, "Applications");
    await user.click(screen.getByRole("radio", { name: "Installed" }));
    const row = (await screen.findByText("OBS Studio")).closest("li") as HTMLElement;
    await user.click(within(row).getByRole("button", { name: "Customize" }));
    const toggle = await screen.findByRole("switch", { name: "Show on Discord" });
    expect(toggle).toHaveAttribute("aria-checked", "false");
    await user.click(screen.getByRole("button", { name: "Add application" }));
    await waitFor(() => expect(getMockState().config.universalApps).toHaveLength(1));
    expect(getMockState().config.universalApps[0].enabled).toBe(false);
  });

  it("introduces the preview on first run without enabling anything", async () => {
    const user = userEvent.setup();
    render(<App />);
    const intro = await screen.findByRole("dialog", {
      name: /Your activity. Your presence./,
    });
    expect(within(intro).getByText(/presence is previewed locally/i)).toBeInTheDocument();
    const continueButton = within(intro).getByRole("button", { name: "Continue" });
    expect(continueButton).toHaveFocus();
    await user.click(continueButton);
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: /Your activity. Your presence./ }),
      ).not.toBeInTheDocument(),
    );
    expect(getMockState().config.universalApps).toHaveLength(0);
  });

  it("dismisses the first-run introduction with Escape", async () => {
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole("dialog", { name: /Your activity. Your presence./ });
    await user.keyboard("{Escape}");
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: /Your activity. Your presence./ }),
      ).not.toBeInTheDocument(),
    );
    expect(getMockState().config.universalApps).toHaveLength(0);
  });

  it("saves neutral fallback artwork from Settings → Discord", async () => {
    const user = await renderApp();
    await openView(user, "Settings");
    await user.click(screen.getByRole("tab", { name: "Discord" }));
    await user.click(screen.getByRole("button", { name: "Advanced" }));
    fireEvent.change(screen.getByLabelText("Fallback large image key"), { target: { value: "signal_neutral" } });
    await waitFor(() =>
      expect(getMockState().config.discord.neutralArtwork.largeImage).toBe("signal_neutral"),
    );
  });

  it("shows advanced selection policies without falsely marking Auto-detect", async () => {
    await renderApp();
    await mockInvoke("set_selection_mode", { mode: "activeAgent" });
    expect(await screen.findByText("Policy: Active agent")).toBeInTheDocument();
    expect(screen.queryByRole("radio", { name: "Auto-detect" })).not.toBeInTheDocument();
    await mockInvoke("set_selection_mode", { mode: "priority" });
    expect(await screen.findByText("Policy: Priority")).toBeInTheDocument();
  });

  it("shows one persistent Pause control on Overview", async () => {
    await renderApp();
    expect(screen.getAllByRole("button", { name: "Pause" })).toHaveLength(1);
  });

  it("renders simulated, disconnected, connected, paused and error connection states", () => {
    const base = getMockState();
    const liveConnection = (
      state: DashboardState["connection"]["state"],
    ): DashboardState["connection"] => ({
      ...base.connection,
      mode: "live",
      state,
      appIdConfigured: true,
    });
    const preview = (connection: DashboardState["connection"], presence = base.presence) => (
      <DiscordPreviewCard
        presence={presence}
        connection={connection}
        mode="foreground"
        startMs={null}
      />
    );
    const { rerender } = render(preview(base.connection));
    expect(screen.getByText("Simulated preview")).toBeInTheDocument();

    rerender(preview(liveConnection("disconnected")));
    expect(screen.getByText("Live · Disconnected")).toBeInTheDocument();

    const delivered = liveReadyFixture({ delivered: true });
    rerender(preview(delivered.connection, delivered.presence));
    expect(screen.getByText("Live · Delivered")).toBeInTheDocument();

    rerender(
      <DiscordPreviewCard
        presence={null}
        connection={delivered.connection}
        mode="paused"
        startMs={null}
      />,
    );
    expect(screen.getByText("Preview paused")).toBeInTheDocument();

    rerender(preview(liveConnection("error")));
    expect(screen.getByText("Live · Needs attention")).toBeInTheDocument();
  });

  it("advances the Overview session clock from the authoritative start", async () => {
    await renderApp();
    const readClock = () =>
      document.querySelector(".activity-hero-clock")?.textContent?.trim() ?? "";
    const toSeconds = (clock: string) =>
      clock
        .split(":")
        .map(Number)
        .reduce((total, part) => total * 60 + part, 0);

    const before = readClock();
    expect(before).toMatch(/^\d{2,}:\d{2}:\d{2}$/);
    // Real-clock wiring check: the deterministic math is covered by
    // src/v2/sessionClock.test.tsx with fake timers.
    await new Promise((resolve) => setTimeout(resolve, 2_200));
    const after = readClock();
    expect(after).not.toBe(before);
    expect(toSeconds(after) - toSeconds(before)).toBeGreaterThanOrEqual(1);
  });

  it("keeps a URL-backed Tier-2 built-in automatic on save and shows its executables (P0 #2/#3)", async () => {
    setMockSnapshot(
      buildFxSnapshot((draft) => {
        const opencode = draft.detected.find((item) => item.profileId === "opencode")!;
        draft.detected.push({
          ...opencode,
          profileId: "firefox",
          displayName: "Firefox",
          category: "browser",
          recommendedArtworkKey:
            "https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/firefox.png",
          appKey: null,
          source: "builtin",
          running: false,
          processCount: 0,
          sessionStartMs: null,
          foreground: false,
          bridgeSupported: false,
          bridgeEnabled: false,
          bridgeStatus: "disabled",
          priority: 10,
        });
      }),
    );
    const user = await renderApp();
    await openView(user, "Applications");
    await user.click(screen.getByRole("radio", { name: "Configured" }));
    await user.type(screen.getByLabelText("Search applications"), "firefox");
    const row = screen
      .getAllByText("Firefox")
      .map((node) => node.closest("li"))
      .find(Boolean) as HTMLElement;
    await user.click(row.querySelector(".app-row-trigger") as HTMLElement);
    await screen.findByRole("switch", { name: "Show on Discord" });

    expect(screen.getByLabelText("Display name")).toHaveValue("Firefox");
    expect(screen.getByLabelText("Display name")).toBeDisabled();
    expect(screen.getByLabelText("Artwork source")).toHaveValue("automatic");
    await user.click(screen.getByText("Advanced & technical details"));
    expect(screen.getByText("firefox.exe")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Activity details"), { target: { value: "Browsing" } });
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await waitFor(() =>
      expect(getMockState().config.profileOverrides["firefox"]?.details).toBe("Browsing"),
    );
    const override = getMockState().config.profileOverrides["firefox"];
    expect(override?.artwork.largeImage).toBeNull();
    expect(override?.iconUrl ?? null).toBeNull();
    expect(override?.artworkConfigured).toBe(false);
  });

  it("guards sidebar and Alt+ navigation while Applications edits are unsaved (P1 #16)", async () => {
    const user = await renderApp();
    await openConfiguredOpenCode(user);
    const details = screen.getByLabelText("Activity details");
    fireEvent.change(details, { target: { value: "Unsaved sidebar edit" } });

    fireEvent.keyDown(window, { key: "1", altKey: true });
    expect(screen.getByRole("heading", { level: 1, name: "Applications" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /^Overview/ }));
    expect(screen.getByRole("heading", { level: 1, name: "Applications" })).toBeInTheDocument();
    expect(details).toHaveValue("Unsaved sidebar edit");

    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Save changes" })).toBeDisabled(),
    );
    await user.click(screen.getByRole("button", { name: /^Overview/ }));
    await screen.findByRole("heading", { level: 1, name: "Overview" });
  });

  it("ignores Alt+ view switching while a modal dialog is open (P1 #16)", async () => {
    const user = userEvent.setup();
    render(<App />);
    const intro = await screen.findByRole("dialog", { name: /Your activity. Your presence./ });
    expect(screen.getByRole("heading", { level: 1, name: "Overview" })).toBeInTheDocument();

    fireEvent.keyDown(window, { key: "2", altKey: true });
    expect(
      screen.queryByRole("heading", { level: 1, name: "Applications" }),
    ).not.toBeInTheDocument();

    await user.click(within(intro).getByRole("button", { name: "Continue" }));
    await waitFor(() => expect(intro).not.toBeInTheDocument());
    fireEvent.keyDown(window, { key: "2", altKey: true });
    await screen.findByRole("heading", { level: 1, name: "Applications" });
  });

  it("resyncs inspector priority after Configured move buttons (P1 #16)", async () => {
    await mockInvoke("set_selection_mode", { mode: "priority" });
    const user = await renderApp();
    await openView(user, "Applications");
    await user.click(screen.getByRole("radio", { name: "Configured" }));
    const row = screen
      .getAllByText("OpenCode")
      .map((node) => node.closest("li"))
      .find(Boolean) as HTMLElement;
    await user.click(row.querySelector(".app-row-trigger") as HTMLElement);
    await screen.findByRole("switch", { name: "Show on Discord" });
    await user.click(screen.getByText("Advanced & technical details"));
    const priority = screen.getByLabelText("Selection priority");
    expect(priority).toHaveValue(100);

    await user.click(screen.getByRole("button", { name: "Move OpenCode down" }));
    await waitFor(() => {
      const expected = getMockState().detected.find((item) => item.profileId === "opencode")!.priority;
      expect(expected).not.toBe(100);
      expect(priority).toHaveValue(expected);
    });
    expect(screen.queryByText("Unsaved changes")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Save changes" })).toBeDisabled();
  });
});
