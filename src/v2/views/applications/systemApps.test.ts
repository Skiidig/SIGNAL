import { describe, expect, it } from "vitest";
import { isSystemNoiseApp } from "./systemApps";

describe("system noise apps", () => {
  it("hides AMWin-RichPresence by executable name regardless of case", () => {
    expect(
      isSystemNoiseApp({ displayName: "AMWin RichPresence", exeName: "AMWin-RichPresence.exe" }),
    ).toBe(true);
    expect(
      isSystemNoiseApp({ displayName: "Something Else", exeName: "amwin-richpresence.exe" }),
    ).toBe(true);
  });

  it("hides AMWin-RichPresence by display name variants", () => {
    expect(isSystemNoiseApp({ displayName: "AMWin-RichPresence", exeName: "other.exe" })).toBe(
      true,
    );
    expect(isSystemNoiseApp({ displayName: "AMWin RichPresence", exeName: "other.exe" })).toBe(
      true,
    );
  });

  it("still hides Discord and Task Manager", () => {
    expect(isSystemNoiseApp({ displayName: "Discord", exeName: "Discord.exe" })).toBe(true);
    expect(isSystemNoiseApp({ displayName: "Task Manager", exeName: "Taskmgr.exe" })).toBe(true);
  });

  it("hides SIGNAL itself to match the Rust Smart Auto system list", () => {
    expect(isSystemNoiseApp({ displayName: "SIGNAL", exeName: "signal.exe" })).toBe(true);
    expect(
      isSystemNoiseApp({ displayName: "SIGNAL V2 Preview", exeName: "SIGNAL V2 Preview.exe" }),
    ).toBe(true);
  });

  it("does not hide regular user applications", () => {
    expect(isSystemNoiseApp({ displayName: "OpenCode", exeName: "opencode-desktop.exe" })).toBe(
      false,
    );
    expect(isSystemNoiseApp({ displayName: "Zen Browser", exeName: "zen.exe" })).toBe(false);
  });
});
