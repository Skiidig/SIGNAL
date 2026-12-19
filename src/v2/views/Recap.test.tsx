import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ActivityRecapView } from "../../lib/types";
import { commands } from "../../lib/bridge";
import { Recap } from "./Recap";

vi.mock("../../lib/bridge", () => ({
  commands: {
    getActivityRecap: vi.fn(),
    clearActivityRecap: vi.fn(),
    getAppIcon: vi.fn(async () => ({ dataUrl: null })),
  },
  errorMessage: (error: unknown) =>
    error instanceof Error ? error.message : "Something went wrong. Try again.",
}));

function makeRecap(overrides: Partial<ActivityRecapView> = {}): ActivityRecapView {
  const days = [
    { date: "2026-12-12", seconds: 0, apps: [] },
    { date: "2026-12-13", seconds: 1800, apps: [{ appId: "vscode", label: "Visual Studio Code", seconds: 1800 }] },
    { date: "2026-12-14", seconds: 1200, apps: [{ appId: "opencode", label: "OpenCode", seconds: 1200 }] },
    { date: "2026-12-15", seconds: 0, apps: [] },
    { date: "2026-12-16", seconds: 1500, apps: [{ appId: "opencode", label: "OpenCode", seconds: 1500 }] },
    { date: "2026-12-17", seconds: 600, apps: [{ appId: "opencode", label: "OpenCode", seconds: 600 }] },
    { date: "2026-12-18", seconds: 300, apps: [{ appId: "opencode", label: "OpenCode", seconds: 300 }] },
  ];
  return {
    todaySeconds: 300,
    last7Seconds: 5400,
    days,
    appsToday: [{ appId: "opencode", label: "OpenCode", seconds: 300 }],
    appsLast7: [
      { appId: "opencode", label: "OpenCode", seconds: 3600 },
      { appId: "vscode", label: "Visual Studio Code", seconds: 1800 },
    ],
    ...overrides,
  };
}

const emptyRecap: ActivityRecapView = {
  todaySeconds: 0,
  last7Seconds: 0,
  days: [
    "2026-12-12",
    "2026-12-13",
    "2026-12-14",
    "2026-12-15",
    "2026-12-16",
    "2026-12-17",
    "2026-12-18",
  ].map((date) => ({ date, seconds: 0, apps: [] })),
  appsToday: [],
  appsLast7: [],
};

const writeText = vi.fn();

beforeEach(() => {
  vi.mocked(commands.getActivityRecap).mockReset();
  vi.mocked(commands.clearActivityRecap).mockReset();
  writeText.mockReset();
  writeText.mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText },
  });
});

afterEach(() => {
  cleanup();
});

describe("Recap UX", () => {
  it("renders tabular totals, sections, and a lightweight copy summary", async () => {
    vi.mocked(commands.getActivityRecap).mockResolvedValue(makeRecap());
    const onNotify = vi.fn();
    render(<Recap onNotify={onNotify} />);

    await screen.findByRole("heading", { name: "By application" });
    const total = screen.getByLabelText("Last 7 days total");
    expect(total).toHaveTextContent("1h 30m");
    expect(total.querySelector(".recap-total-value")).toHaveClass("tabular");

    const appList = screen.getByRole("list", { name: "Active time by application" });
    expect(within(appList).getByText("OpenCode")).toBeInTheDocument();
    expect(within(appList).getByText("1h")).toHaveClass("tabular");
    expect(within(appList).getByText("Visual Studio Code")).toBeInTheDocument();

    // Daily breakdown clearly belongs to the last 7 days and marks today.
    const dayList = screen.getByRole("list", { name: "Active time by day, last 7 days" });
    expect(within(dayList).getByText("Today")).toBeInTheDocument();
    expect(within(dayList).getByText("2026-12-18")).toHaveClass("tabular");
    expect(screen.getByText("Last 7 days", { selector: ".recap-section-meta" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Copy summary" }));
    await waitFor(() => expect(writeText).toHaveBeenCalledTimes(1));
    const summary = writeText.mock.calls[0][0] as string;
    expect(summary).toContain("Period: Last 7 days");
    expect(summary).toContain("Total: 1h 30m");
    expect(summary).toContain("- OpenCode: 1h");
    expect(summary).toContain("Daily breakdown:");
    expect(onNotify).toHaveBeenCalledWith("accent", "Recap summary copied");

    // Switching timeframe updates the total and copies the shorter summary.
    fireEvent.click(screen.getByRole("radio", { name: "Today" }));
    expect(screen.getByLabelText("Today total")).toHaveTextContent("5m");
    fireEvent.click(screen.getByRole("button", { name: "Copy summary" }));
    await waitFor(() => expect(writeText).toHaveBeenCalledTimes(2));
    const todaySummary = writeText.mock.calls[1][0] as string;
    expect(todaySummary).toContain("Period: Today (2026-12-18)");
    expect(todaySummary).toContain("Total: 5m");
    expect(todaySummary).not.toContain("Daily breakdown:");
  });

  it("shows a clear global empty state with disabled actions", async () => {
    vi.mocked(commands.getActivityRecap).mockResolvedValue(emptyRecap);
    const onNotify = vi.fn();
    render(<Recap onNotify={onNotify} />);

    expect(await screen.findByText("No tracked activity yet.")).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "By application" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Copy summary" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Clear local recap" })).toBeDisabled();
  });

  it("handles a zero-second period without hiding earlier activity", async () => {
    const zeroToday = makeRecap({
      todaySeconds: 0,
      appsToday: [],
      days: makeRecap().days.map((day, index, days) =>
        index === days.length - 1 ? { ...day, seconds: 0, apps: [] } : day,
      ),
    });
    vi.mocked(commands.getActivityRecap).mockResolvedValue(zeroToday);
    render(<Recap onNotify={vi.fn()} />);

    await screen.findByRole("heading", { name: "By application" });
    fireEvent.click(screen.getByRole("radio", { name: "Today" }));
    expect(screen.getByText("Nothing tracked today yet.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Copy summary" })).toBeDisabled();

    fireEvent.click(screen.getByRole("button", { name: "View last 7 days" }));
    expect(screen.getByRole("radio", { name: "Last 7 days" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    expect(screen.getByRole("list", { name: "Active time by application" })).toBeInTheDocument();
  });

  it("shows a retryable error state when the recap store is unavailable", async () => {
    vi.mocked(commands.getActivityRecap)
      .mockRejectedValueOnce(new Error("recap store unavailable"))
      .mockResolvedValueOnce(makeRecap());
    render(<Recap onNotify={vi.fn()} />);

    expect(await screen.findByText("Could not read local recap.")).toBeInTheDocument();
    expect(screen.getByText("recap store unavailable")).toBeInTheDocument();
    expect(screen.queryByText("No tracked activity yet.")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("heading", { name: "By application" })).toBeInTheDocument();
    expect(vi.mocked(commands.getActivityRecap)).toHaveBeenCalledTimes(2);
  });
});
