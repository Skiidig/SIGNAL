import { test, expect } from "@playwright/test";
import { mkdirSync } from "node:fs";
import { join } from "node:path";

const evidenceDir = join("docs", "verification", "sig-03r-evidence");
mkdirSync(evidenceDir, { recursive: true });

test.describe("SIG-03R minimalist reference evidence", () => {
  test.use({ viewport: { width: 960, height: 640 }, deviceScaleFactor: 1 });

  test.beforeEach(async ({ page }, testInfo) => {
    test.skip(
      testInfo.project.name !== "native-960",
      "Screenshot evidence is captured once at the native 960Ã—640 target.",
    );
    await page.goto("/");
    await expect(page.getByRole("heading", { level: 1, name: "Overview" })).toBeVisible();
  });

  test("captures preview, paused, and agent disclosure states", async ({ page }) => {
    const overflow = await page.evaluate(() => {
      const root = document.documentElement;
      return root.scrollWidth - root.clientWidth;
    });
    expect(overflow).toBeLessThanOrEqual(1);
    await page.screenshot({ path: join(evidenceDir, "01-overview.png") });

    await page.getByRole("button", { name: "Pause", exact: true }).click();
    await expect(page.getByText("No presence published", { exact: true })).toBeVisible();
    await page.locator(".toast").waitFor({ state: "hidden", timeout: 6000 });
    await page.screenshot({ path: join(evidenceDir, "02-overview-paused.png") });
    await page.getByRole("button", { name: "Resume", exact: true }).click();
    await expect(page.getByLabel("Rich Presence preview")).toBeVisible();
    await page.locator(".toast").waitFor({ state: "hidden", timeout: 6000 });

    await page
      .getByRole("navigation", { name: "Primary" })
      .getByRole("button", { name: "Agents", exact: true })
      .click();
    await expect(page.getByRole("heading", { level: 1, name: "Agents" })).toBeVisible();
    await page.screenshot({ path: join(evidenceDir, "03-agents-advanced-collapsed.png") });

    await page.getByText("Advanced Discord & bridge settings").click();
    await expect(page.getByText("Template tokens")).toBeVisible();
    await page.locator(".ag-disclosure").scrollIntoViewIfNeeded();
    await page.screenshot({ path: join(evidenceDir, "04-agents-advanced-expanded.png") });
  });

  test("honors reduced motion", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.reload();
    await expect(page.getByRole("heading", { level: 1, name: "Overview" })).toBeVisible();
    const duration = await page.evaluate(() => {
      const view = document.querySelector(".view-enter");
      return view ? getComputedStyle(view).animationDuration : null;
    });
    expect(duration).not.toBeNull();
    expect(Number.parseFloat(duration ?? "1")).toBeLessThanOrEqual(0.01);
  });

  test("captures connection settings and advanced diagnostics", async ({ page }) => {
    await page
      .getByRole("navigation", { name: "Primary" })
      .getByRole("button", { name: "Settings", exact: true })
      .click();
    await expect(page.getByRole("heading", { level: 1, name: "Settings" })).toBeVisible();
    await expect(page.getByRole("tab", { name: "Connection" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await page.screenshot({ path: join(evidenceDir, "05-settings-connection.png") });

    await page.getByRole("tab", { name: "Advanced" }).click();
    await expect(page.getByText("Advanced diagnostics", { exact: true })).toBeVisible();
    await page.screenshot({ path: join(evidenceDir, "06-settings-advanced.png") });

    await page.getByText("Advanced diagnostics", { exact: true }).click();
    await expect(page.getByRole("log", { name: "Redacted application logs" })).toBeVisible();
    await page.screenshot({ path: join(evidenceDir, "07-advanced-diagnostics.png") });

    const overflow = await page.evaluate(() => {
      const root = document.documentElement;
      return root.scrollWidth - root.clientWidth;
    });
    expect(overflow).toBeLessThanOrEqual(1);
  });
});
