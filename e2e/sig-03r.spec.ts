// Bounded browser evidence for the current production UI. These captures use
// the development mock backend, not native Windows runtime evidence. Historical
// UI-001 images remain under docs/v2/evidence/ui-001. New captures go to the
// disposable test-results directory: the tracked FIX-002 evidence is a
// historical record and must not be overwritten by a later suite run.
import { expect, test } from "@playwright/test";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";

const evidenceDir = join(process.cwd(), "test-results", "visual-evidence");

test.describe("SIGNAL V2 visual evidence", () => {
  test.skip(({ browserName }) => browserName !== "chromium", "Edge/Chromium only");

  test.beforeEach(async ({ page }, testInfo) => {
    test.skip(testInfo.project.name !== "native-960", "capture one approved size");
    await mkdir(evidenceDir, { recursive: true });
    await page.goto("/");
    await page.waitForTimeout(900);
    const intro = page.getByRole("dialog", { name: /Your activity. Your presence./ });
    if (await intro.isVisible().catch(() => false)) {
      await intro.getByRole("button", { name: "Continue" }).click();
    }
    await page.waitForTimeout(500);
  });

  test("captures compact, standard, and ultrawide layouts plus inspector", async ({ page }) => {
    await page.setViewportSize({ width: 880, height: 600 });
    await page.screenshot({ path: join(evidenceDir, "01-overview-880.png") });
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.screenshot({ path: join(evidenceDir, "02-overview-1280.png") });

    await page.getByRole("button", { name: /^Applications/ }).click();
    await expect(page.getByRole("heading", { level: 1, name: "Applications" })).toBeVisible();
    await page.screenshot({ path: join(evidenceDir, "03-applications-1280.png") });

    await page.getByRole("radio", { name: "Configured" }).click();
    await page.getByLabel("Search applications").fill("opencode");
    const row = page.locator("li.app-row", { hasText: "OpenCode" }).first();
    await row.getByRole("button", { name: "Customize" }).click();
    await expect(page.locator(".inspector-shell").last()).toBeVisible();
    await page.screenshot({ path: join(evidenceDir, "04-inspector-1280.png") });

    await page.getByRole("button", { name: /^Settings/ }).click();
    await expect(page.getByRole("heading", { level: 1, name: "Settings" })).toBeVisible();
    await page.screenshot({ path: join(evidenceDir, "05-settings-1280.png") });

    await page.getByRole("button", { name: /^Diagnostics/ }).click();
    await expect(page.getByRole("heading", { level: 1, name: "Diagnostics" })).toBeVisible();
    await page.screenshot({ path: join(evidenceDir, "06-diagnostics-1280.png") });

    await page.setViewportSize({ width: 3440, height: 1440 });
    await page.getByRole("button", { name: /^Overview/ }).click();
    await page.waitForTimeout(400);
    await page.screenshot({ path: join(evidenceDir, "07-overview-3440.png") });
    await page.getByRole("button", { name: /^Applications/ }).click();
    await page.waitForTimeout(400);
    await page.screenshot({ path: join(evidenceDir, "08-applications-3440.png") });
  });

});
