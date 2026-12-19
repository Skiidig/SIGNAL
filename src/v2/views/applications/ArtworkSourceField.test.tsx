import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { TIER2_ICON_BASE_URL } from "../../../lib/appArtwork";
import { ICON_URL_PREVIEW_DEBOUNCE_MS, IconUrlField } from "./ArtworkSourceField";

function Harness({ initial = "", appName = "", exeName = "" }: { initial?: string; appName?: string; exeName?: string }) {
  const [value, setValue] = useState(initial);
  return (
    <IconUrlField
      id="icon-url"
      value={value}
      appName={appName}
      exeName={exeName}
      onChange={setValue}
    />
  );
}

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("IconUrlField preview", () => {
  it("debounces typed icon URL previews instead of fetching per keystroke", () => {
    vi.useFakeTimers();
    render(<Harness />);
    const input = screen.getByLabelText("Icon URL (HTTPS)");

    fireEvent.change(input, { target: { value: "https://example.com/" } });
    act(() => vi.advanceTimersByTime(100));
    fireEvent.change(input, { target: { value: "https://example.com/final-icon.png" } });
    act(() => vi.advanceTimersByTime(ICON_URL_PREVIEW_DEBOUNCE_MS - 1));

    // The intermediate (valid but incomplete) URL must never have loaded.
    expect(document.querySelector(".icon-url-thumb img")).toBeNull();

    act(() => vi.advanceTimersByTime(1));
    const img = document.querySelector<HTMLImageElement>(".icon-url-thumb img");
    expect(img?.getAttribute("src")).toBe("https://example.com/final-icon.png");
    expect(img?.getAttribute("referrerpolicy")).toBe("no-referrer");
  });

  it("resolves a typed Tier-2 CDN URL to its bundled local copy", () => {
    vi.useFakeTimers();
    render(<Harness initial={`${TIER2_ICON_BASE_URL}/app_opencode.png`} />);
    act(() => vi.advanceTimersByTime(ICON_URL_PREVIEW_DEBOUNCE_MS));
    const img = document.querySelector<HTMLImageElement>(".icon-url-thumb img");
    expect(img?.getAttribute("src")).toBe("/assets/agents/opencode.png");
    expect(img?.getAttribute("referrerpolicy")).not.toBe("no-referrer");
  });

  it("marks a loopback IPv4 icon URL invalid immediately and never previews it", () => {
    vi.useFakeTimers();
    render(<Harness />);
    const input = screen.getByLabelText("Icon URL (HTTPS)");

    fireEvent.change(input, { target: { value: "https://127.0.0.1/icon.png" } });

    expect(input.getAttribute("aria-invalid")).toBe("true");
    expect(document.querySelector(".field-error")).not.toBeNull();
    expect(screen.getByRole("alert").textContent).toMatch(/valid https:\/\//);
    expect(document.querySelector(".icon-url-thumb img")).toBeNull();

    act(() => vi.advanceTimersByTime(ICON_URL_PREVIEW_DEBOUNCE_MS + 1000));

    expect(input.getAttribute("aria-invalid")).toBe("true");
    expect(document.querySelector(".field-error")).not.toBeNull();
    expect(document.querySelector(".icon-url-thumb img")).toBeNull();
  });

  it("marks a trailing-dot localhost icon URL invalid immediately and never previews it", () => {
    vi.useFakeTimers();
    render(<Harness />);
    const input = screen.getByLabelText("Icon URL (HTTPS)");

    fireEvent.change(input, { target: { value: "https://localhost./icon.png" } });

    expect(input.getAttribute("aria-invalid")).toBe("true");
    expect(document.querySelector(".field-error")).not.toBeNull();
    expect(screen.getByRole("alert").textContent).toMatch(/valid https:\/\//);
    expect(document.querySelector(".icon-url-thumb img")).toBeNull();

    act(() => vi.advanceTimersByTime(ICON_URL_PREVIEW_DEBOUNCE_MS + 1000));

    expect(input.getAttribute("aria-invalid")).toBe("true");
    expect(document.querySelector(".field-error")).not.toBeNull();
    expect(document.querySelector(".icon-url-thumb img")).toBeNull();
  });

  it("previews the auto-detected icon from its bundled local copy, not the CDN", () => {
    vi.useFakeTimers();
    render(<Harness appName="Blender" exeName="blender.exe" />);
    // Nothing loads until the debounce settles.
    expect(document.querySelector(".icon-url-thumb img")).toBeNull();
    act(() => vi.advanceTimersByTime(ICON_URL_PREVIEW_DEBOUNCE_MS));
    const img = document.querySelector<HTMLImageElement>(".icon-url-thumb img");
    expect(img?.getAttribute("src")).toBe("/assets/agents/blender.png");
  });
});
