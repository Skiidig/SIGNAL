import { act, cleanup, render, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

const { getAppIcon } = vi.hoisted(() => ({ getAppIcon: vi.fn() }));

vi.mock("../lib/bridge", () => ({
  commands: { getAppIcon },
}));

import { AppIcon } from "./Icons";

describe("native app icon resolution", () => {
  afterEach(() => {
    cleanup();
    getAppIcon.mockReset();
    vi.useRealTimers();
  });

  it("renders the native icon for a stable app key", async () => {
    getAppIcon.mockResolvedValue({
      key: "exe:icon-success.exe",
      dataUrl: "data:image/png;base64,AAAA",
      width: 32,
      height: 32,
    });
    const { container } = render(
      <AppIcon appKey="exe:icon-success.exe" name="Icon Test" category="other" />,
    );
    await waitFor(() =>
      expect(container.querySelector("img")?.getAttribute("src")).toBe(
        "data:image/png;base64,AAAA",
      ),
    );
    expect(getAppIcon).toHaveBeenCalledWith("exe:icon-success.exe");
  });

  it("retries a transient null once after the bounded negative TTL", async () => {
    vi.useFakeTimers();
    getAppIcon
      .mockResolvedValueOnce({
        key: "exe:icon-retry.exe",
        dataUrl: null,
        width: 0,
        height: 0,
      })
      .mockResolvedValueOnce({
        key: "exe:icon-retry.exe",
        dataUrl: "data:image/png;base64,BBBB",
        width: 32,
        height: 32,
      });
    const { container } = render(
      <AppIcon appKey="exe:icon-retry.exe" name="Retry Test" category="other" />,
    );
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(getAppIcon).toHaveBeenCalledTimes(1);
    expect(container.querySelector("img")).toBeNull();

    await act(async () => {
      vi.advanceTimersByTime(30_000);
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(getAppIcon).toHaveBeenCalledTimes(2);
    expect(container.querySelector("img")?.getAttribute("src")).toBe(
      "data:image/png;base64,BBBB",
    );
  });
});
