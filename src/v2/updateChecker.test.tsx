import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../App";
import type { DashboardState, UpdateCheckResult } from "../lib/types";
import * as browserMock from "../dev/mock";
import { getMockState, resetMock, setMockSnapshot } from "../dev/mock";

const RELEASE_URL = "https://github.com/Skiidig/SIGNAL/releases/tag/v2.5.0";
const CHECKED_AT = 1_800_000_000_000;

const UP_TO_DATE: UpdateCheckResult = {
  available: false,
  status: "upToDate",
  currentVersion: "2.4.1",
  latestVersion: "2.4.1",
  releaseUrl: "https://github.com/Skiidig/SIGNAL/releases/tag/v2.4.1",
  checkedAt: CHECKED_AT,
};

const UPDATE_AVAILABLE: UpdateCheckResult = {
  available: true,
  status: "updateAvailable",
  currentVersion: "2.4.1",
  latestVersion: "2.5.0",
  releaseUrl: RELEASE_URL,
  checkedAt: CHECKED_AT,
};

const OFFLINE: UpdateCheckResult = {
  available: false,
  status: "unavailable",
  currentVersion: "2.4.1",
  latestVersion: null,
  releaseUrl: null,
  checkedAt: CHECKED_AT,
};

function readyFixture(mutate: (draft: DashboardState) => void = () => undefined) {
  const draft = structuredClone(getMockState());
  draft.config.experience.onboardingCompleted = true;
  mutate(draft);
  return draft;
}

function mockUpdateChecks(
  handler: (args: Record<string, unknown>) => UpdateCheckResult,
) {
  const original = browserMock.mockInvoke;
  const calls: Array<{ command: string; args: Record<string, unknown> }> = [];
  vi.spyOn(browserMock, "mockInvoke").mockImplementation(async (command, args) => {
    calls.push({ command, args });
    if (command === "check_for_updates") return handler(args);
    return original(command, args);
  });
  return calls;
}

async function openSettings(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole("button", { name: /^Settings/ }));
  await screen.findByRole("heading", { level: 1, name: "Settings" });
}

describe("Update checker UI", () => {
  beforeEach(() => {
    resetMock();
  });

  afterEach(() => {
    cleanup();
  });

  it("reports up to date from a passive launch check without update affordances", async () => {
    setMockSnapshot(readyFixture());
    const calls = mockUpdateChecks(() => UP_TO_DATE);
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole("heading", { level: 1, name: "Overview" });

    await waitFor(() =>
      expect(calls.some((call) => call.command === "check_for_updates")).toBe(true),
    );
    expect(calls.find((call) => call.command === "check_for_updates")?.args).toEqual({
      force: false,
    });

    await openSettings(user);
    expect(await screen.findByText("Up to date")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Update available" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Open release" }),
    ).not.toBeInTheDocument();
  });

  it("shows a subtle sidebar indicator and opens the release in the default browser", async () => {
    setMockSnapshot(readyFixture());
    const calls = mockUpdateChecks(() => UPDATE_AVAILABLE);
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole("heading", { level: 1, name: "Overview" });

    const railIndicator = await screen.findByRole("button", {
      name: "Update available",
    });
    await user.click(railIndicator);
    await waitFor(() =>
      expect(browserMock.getMockLastOpenedRelease()).toBe(RELEASE_URL),
    );

    await openSettings(user);
    expect(await screen.findByText("Update available (v2.5.0)")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Open release" }));
    await waitFor(() =>
      expect(
        calls.filter(
          (call) =>
            call.command === "open_release" && call.args.url === RELEASE_URL,
        ),
      ).toHaveLength(2),
    );
  });

  it("handles offline checks gracefully and recovers on manual retry", async () => {
    setMockSnapshot(readyFixture());
    let attempts = 0;
    const calls = mockUpdateChecks(() => {
      attempts += 1;
      return attempts === 1 ? OFFLINE : UPDATE_AVAILABLE;
    });
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole("heading", { level: 1, name: "Overview" });

    await openSettings(user);
    expect(await screen.findByText("Update check unavailable")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Open release" }),
    ).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Check for updates" }));
    await waitFor(() =>
      expect(
        calls.filter((call) => call.command === "check_for_updates").at(-1)?.args,
      ).toEqual({ force: true }),
    );
    expect(await screen.findByText("Update available (v2.5.0)")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Update available" }),
    ).toBeInTheDocument();
  });

  it("skips the automatic launch check when the privacy preference is off", async () => {
    setMockSnapshot(
      readyFixture((draft) => {
        draft.config.checkForUpdates = false;
      }),
    );
    const calls = mockUpdateChecks(() => UP_TO_DATE);
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole("heading", { level: 1, name: "Overview" });
    await openSettings(user);
    await new Promise((resolve) => setTimeout(resolve, 120));

    expect(calls.some((call) => call.command === "check_for_updates")).toBe(false);
    expect(screen.queryByText("Up to date")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Check for updates" }));
    await waitFor(() =>
      expect(
        calls.some(
          (call) => call.command === "check_for_updates" && call.args.force === true,
        ),
      ).toBe(true),
    );
    expect(await screen.findByText("Up to date")).toBeInTheDocument();
  });

  it("rejects untrusted release URLs in the development bridge", async () => {
    await expect(
      browserMock.mockInvoke("open_release", {
        url: "https://evil.example/releases/tag/v2.5.0",
      }),
    ).rejects.toThrow(/unapproved/i);
    expect(browserMock.getMockLastOpenedRelease()).toBeNull();
  });
});
