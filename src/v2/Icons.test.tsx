import { act, cleanup, fireEvent, render, waitFor } from "@testing-library/react";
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

  it("falls back to a monogram when a bundled icon fails to load", () => {
    const { container } = render(
      <AppIcon profileId="zen-browser" name="Zen Browser" category="browser" />,
    );
    const img = container.querySelector("img.app-icon-img");
    expect(img?.getAttribute("src")).toBe("/assets/icons/zen-browser.png");
    fireEvent.error(img!);
    expect(container.querySelector("img")).toBeNull();
    expect(container.textContent).toContain("ZE");
  });

  it("falls back to a monogram when a native icon fails to load, and retries on a new src", async () => {
    getAppIcon.mockResolvedValue({
      key: "exe:icon-broken.exe",
      dataUrl: "data:image/png;base64,CCCC",
      width: 32,
      height: 32,
    });
    const { container, rerender } = render(
      <AppIcon appKey="exe:icon-broken.exe" name="Broken Icon" category="other" />,
    );
    const img = await waitFor(() => {
      const found = container.querySelector("img.app-icon-img");
      expect(found).not.toBeNull();
      return found!;
    });
    fireEvent.error(img);
    expect(container.querySelector("img")).toBeNull();
    expect(container.textContent).toContain("BR");

    // A different icon is not suppressed by the earlier failure.
    rerender(
      <AppIcon profileId="chrome" appKey="exe:icon-broken.exe" name="Google Chrome" category="browser" />,
    );
    expect(container.querySelector("img.app-icon-img")?.getAttribute("src")).toBe(
      "/assets/icons/chrome.png",
    );
  });
});
