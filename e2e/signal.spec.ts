import { test, expect, type Page } from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";

const titles = {
  Overview: "Overview",
  Agents: "Agents",
  Settings: "Settings",
} as const;

type View = keyof typeof titles;

function nav(page: Page) {
  return page.getByRole("navigation", { name: "Primary" });
}

async function openView(page: Page, view: View) {
  await nav(page)
    .getByRole("button", { name: new RegExp(`^${view}`) })
    .click();
  await expect(page.getByRole("heading", { level: 1, name: titles[view] })).toBeVisible();
}

function watchErrors(page: Page): string[] {
  const errors: string[] = [];
  page.on("console", (message) => {
    if (message.type() === "error") errors.push(message.text());
  });
  page.on("pageerror", (error) => errors.push(error.message));
  return errors;
}

test.beforeEach(async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1, name: "Overview" })).toBeVisible();
});

test("overview labels simulated data, transparent icons, and no AMWin-RP UI", async ({ page }) => {
  const errors = watchErrors(page);
  await expect(page.getByText(/Development preview · sample data/)).toBeVisible();
  const preview = page.getByLabel("Rich Presence preview");
  await expect(preview.getByText("Preview mode")).toBeVisible();
  await expect(preview.getByText("AI coding agent")).toBeVisible();
  await expect(page.getByText("No presence published")).toHaveCount(0);
  await expect(page.getByText(/AMWin/i)).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("pause and resume keep the authoritative state in sync", async ({ page }) => {
  await page.getByRole("button", { name: "Pause", exact: true }).first().click();
  await expect(page.getByText("No presence published")).toBeVisible();
  await expect(page.getByRole("button", { name: "Resume", exact: true }).first()).toBeVisible();
  await page.getByRole("button", { name: "Resume", exact: true }).first().click();
  await expect(page.getByLabel("Rich Presence preview")).toBeVisible();
});

test("skip link, heading focus, and Alt shortcuts work", async ({ page }) => {
  await page.keyboard.press("Tab");
  const skip = page.getByRole("link", { name: "Skip to content" });
  await expect(skip).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.locator("#main-content")).toBeFocused();
  await page.keyboard.press("Alt+2");
  await expect(page.getByRole("heading", { level: 1, name: "Agents" })).toBeVisible();
  await expect(nav(page).getByRole("button", { name: /^Agents/ })).toHaveAttribute(
    "aria-current",
    "page",
  );
  await page.keyboard.press("Alt+3");
  await expect(page.getByRole("heading", { level: 1, name: "Settings" })).toBeVisible();
});

test("agents search, enable switch, and pinning work", async ({ page }) => {
  await openView(page, "Agents");
  await page.getByRole("button", { name: "All", exact: true }).click();
  const search = page.getByRole("searchbox", { name: "Search profiles" });
  await search.fill("blender");
  await page.getByRole("button", { name: /Blender/ }).click();
  await expect(page.getByRole("heading", { level: 2, name: "Blender" })).toBeVisible();
  await search.fill("");
  await page.getByRole("button", { name: /OpenCode/ }).click();
  const toggle = page.getByRole("switch", { name: "Disable OpenCode" });
  await toggle.click();
  await expect(page.getByRole("switch", { name: "Enable OpenCode" })).toHaveAttribute(
    "aria-checked",
    "false",
  );
  const pin = page.getByRole("button", { name: "Pin OpenCode" });
  await pin.click();
  await expect(page.getByText("Application pinned")).toBeVisible();
  await expect(page.getByRole("button", { name: "Unpin OpenCode" })).toBeVisible();
});

test("custom profile dialog validates, creates, and closes with Escape", async ({ page }) => {
  await openView(page, "Agents");
  await page.getByRole("button", { name: "Add agent" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  await dialog.getByRole("button", { name: "Create profile" }).click();
  await expect(dialog.getByText("Enter a display name.")).toBeVisible();
  await dialog.getByLabel("Display name").fill("Obsidian");
  await dialog.getByLabel("Executable names").fill("Obsidian.exe");
  await dialog.getByRole("button", { name: "Create profile" }).click();
  await expect(page.getByText("Profile created")).toBeVisible();
  await expect(page.getByRole("heading", { level: 2, name: "Obsidian" })).toBeVisible();
  await page.getByRole("button", { name: "Add agent" }).click();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).not.toBeVisible();
});

test("agents presence editor validates, previews, and saves", async ({ page }) => {
  await openView(page, "Agents");
  const details = page.getByLabel("Status headline", { exact: true });
  await details.fill("Pairing with a local agent");
  const preview = page.getByLabel("Rich Presence preview");
  await expect(preview.getByText("Pairing with a local agent")).toBeVisible();
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByText("Presence settings saved")).toBeVisible();

  await page.getByText("Advanced Discord & bridge settings").click();
  await page.getByLabel("Large image key").fill("../unsafe");
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByText(/Use letters, digits, underscore/)).toBeVisible();
});

test("settings tabs persist state and diagnostics filters redacted logs", async ({ page }) => {
  await openView(page, "Settings");
  await page.getByRole("tab", { name: "Sharing" }).click();
  const toggle = page.getByRole("switch", { name: "Show verified model names" });
  await expect(toggle).toHaveAttribute("aria-checked", "true");
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-checked", "false");
  await openView(page, "Overview");
  await openView(page, "Settings");
  await page.getByRole("tab", { name: "Sharing" }).click();
  await expect(page.getByRole("switch", { name: "Show verified model names" })).toHaveAttribute(
    "aria-checked",
    "false",
  );

  await page.getByRole("tab", { name: "Behavior" }).click();
  await expect(page.getByRole("radio", { name: "Active agent", exact: true })).toBeVisible();
  await expect(page.getByRole("radio", { name: "Priority", exact: true })).toBeVisible();
  await expect(page.getByRole("radio", { name: "Auto-detect", exact: true })).toBeVisible();

  await page.getByRole("tab", { name: "Advanced" }).click();
  await page.getByText("Advanced diagnostics", { exact: true }).click();
  await expect(page.getByRole("log", { name: "Redacted application logs" })).toBeVisible();
  const level = page.getByLabel("Level", { exact: true });
  await level.selectOption("error");
  await expect(page.getByText("No log entries match")).toBeVisible();
  await level.selectOption("all");
  await expect(page.getByRole("log", { name: "Redacted application logs" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Adapter status" })).toBeVisible();
});

test("clear activity shows Cleared only after a transport acknowledgement", async ({ page }) => {
  const errors = watchErrors(page);
  await page.getByRole("button", { name: "Clear", exact: true }).click();
  await expect(page.getByText("Clearing activity…", { exact: true })).toBeVisible();
  const pending = page.getByRole("button", { name: "Clearing…", exact: true });
  await expect(pending).toBeDisabled();
  await expect(pending).toHaveAttribute("aria-busy", "true");
  await expect(page.getByRole("button", { name: "Cleared", exact: true })).toBeVisible();
  await expect(page.getByText("Activity cleared", { exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("all views and settings tabs have no serious accessibility violations or horizontal overflow", async ({
  page,
}, testInfo) => {
  const checkA11yAndOverflow = async (label: string) => {
    await page.waitForTimeout(180);
    const overflow = await page.evaluate(() => {
      const root = document.documentElement;
      return root.scrollWidth - root.clientWidth;
    });
    expect(overflow, `${label} horizontal overflow at ${testInfo.project.name}`).toBeLessThanOrEqual(
      1,
    );
    const results = await new AxeBuilder({ page })
      .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
      .analyze();
    expect(
      results.violations,
      `${label} accessibility: ${JSON.stringify(results.violations, null, 2)}`,
    ).toEqual([]);
  };

  await checkA11yAndOverflow("Overview");
  await openView(page, "Agents");
  await checkA11yAndOverflow("Agents");
  await page.getByText("Advanced Discord & bridge settings").click();
  await checkA11yAndOverflow("Agents:advanced");
  await page.getByText("Advanced Discord & bridge settings").click();
  await openView(page, "Settings");
  for (const tab of ["Connection", "Sharing", "Privacy", "Behavior", "Advanced"]) {
    await page.getByRole("tab", { name: tab }).click();
    await checkA11yAndOverflow(`Settings:${tab}`);
  }
  await page.getByText("Advanced diagnostics", { exact: true }).click();
  await checkA11yAndOverflow("Settings:Advanced diagnostics");
});
