import { describe, expect, it } from "vitest";
import { mockInvoke } from "./mock";

describe("mock sanitize_activity_preview buttons", () => {
  it("redacts button labels, keeps valid HTTPS urls, and drops invalid buttons", async () => {
    const result = (await mockInvoke("sanitize_activity_preview", {
      displayName: null,
      activityLabel: "Sample App",
      details: null,
      state: null,
      largeText: null,
      smallText: null,
      buttons: [
        { label: "C:\\Users\\me\\secret-plan", url: "https://example.com/docs" },
        { label: "Insecure", url: "http://example.com/docs" },
        { label: "Third", url: "https://example.com/third" },
      ],
    })) as { buttons?: Array<{ label: string; url: string }> };

    // Labels pass through the same redactor as text fields; buttons are
    // capped at two and non-HTTPS urls are dropped.
    expect(result.buttons).toEqual([
      { label: "[path hidden]", url: "https://example.com/docs" },
    ]);
  });

  it("returns an empty buttons array when none are supplied", async () => {
    const result = (await mockInvoke("sanitize_activity_preview", {
      displayName: null,
      activityLabel: "Sample App",
      details: null,
      state: null,
      largeText: null,
      smallText: null,
    })) as { buttons?: Array<{ label: string; url: string }> };
    expect(result.buttons).toEqual([]);
  });
});
