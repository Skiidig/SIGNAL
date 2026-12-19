import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

const views = {
  overview: "Overview",
  applications: "Applications",
  settings: "Settings",
  diagnostics: "Diagnostics",
} as const;

async function dismissIntro(page: Page) {
  const intro = page.getByRole("dialog", { name: /Your activity. Your presence./ });
  if (await intro.isVisible().catch(() => false)) {
    await intro.getByRole("button", { name: "Continue" }).click();
    await expect(intro).toBeHidden();
  }
}

async function openView(page: Page, name: (typeof views)[keyof typeof views]) {
  await page.getByRole("button", { name: new RegExp(`^${name}`) }).click();
  await expect(page.getByRole("heading", { level: 1, name })).toBeVisible();
}

async function expectNoHorizontalOverflow(page: Page, label: string) {
  const overflow = await page.evaluate(() => {
    const root = document.documentElement;
    return Math.max(root.scrollWidth, document.body.scrollWidth) - window.innerWidth;
  });
  expect(overflow, `${label} should not overflow horizontally`).toBeLessThanOrEqual(1);
}

async function expectNoSeriousA11y(page: Page, label: string) {
  const results = await new AxeBuilder({ page })
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"])
    .analyze();
  const serious = results.violations.filter(
    (violation) => violation.impact === "serious" || violation.impact === "critical",
  );
  expect(serious, `${label}: ${serious.map((v) => v.id).join(", ")}`).toEqual([]);
}

async function openOpenCodeInspector(page: Page) {
  await openView(page, "Applications");
  await page.getByRole("radio", { name: "Configured" }).click();
  await page.getByLabel("Search applications").fill("opencode");
  const row = page.locator("li.app-row", { hasText: "OpenCode" }).first();
  await row.getByRole("button", { name: "Customize" }).last().click();
  // Exact name: the row's own "Show on Discord: OpenCode" switch also matches
  // a substring query, so scope to the inspector's exact-labelled switch.
  await expect(
    page.locator(".inspector-shell").last().getByRole("switch", { name: "Show on Discord", exact: true }),
  ).toBeVisible();
  return page.locator(".inspector-shell").last();
}

test.beforeEach(async ({ page }) => {
  await page.goto("/");
  await page.addStyleTag({
    content: "*,*::before,*::after{animation-duration:0s!important;transition-duration:0s!important}",
  });
  await expect(page.getByRole("heading", { level: 1, name: "Overview" })).toBeVisible();
  await dismissIntro(page);
});

test("overview labels preview publication and never claims live sharing", async ({ page }) => {
  await expect(page.getByText(/Browser UI simulation/)).toBeVisible();
  await expect(page.getByText("Browser simulation").first()).toBeVisible();
  const preview = page.getByLabel("Discord Rich Presence preview").first();
  // v2.4+ hero preview is headerless; the mock pill is "Simulated preview"
  // (asserted in the inspector flow) and the stale "Offline mock" kicker is gone.
  await expect(preview.getByText("Offline mock")).toHaveCount(0);
  await expect(preview.getByText("OpenCode").first()).toBeVisible();
  await expect(page.getByText("Preview session")).toBeVisible();
  await expect(page.locator(".workspace").getByText(/AMWin/i)).toHaveCount(0);
});

test("session clock advances from the authoritative session start", async ({ page }) => {
  // UI-LIVE-02 regression: a 24-minute mock session used to render 00:00:01
  // (seconds divided by 1000) and appeared frozen. The same anchor must now
  // produce 00:24:xx and advance without a reload.
  const clock = page.locator(".activity-hero-clock");
  await expect(clock).toBeVisible();
  await expect(clock).toHaveText(/^00:24:\d{2}$/);
  const before = (await clock.textContent())?.trim() ?? "";
  await expect
    .poll(async () => (await clock.textContent())?.trim() ?? "", {
      timeout: 6_000,
      intervals: [250, 500, 1_000],
    })
    .not.toBe(before);
});

test("pause and resume keep the authoritative state in sync", async ({ page }) => {
  await page.getByRole("button", { name: "Pause", exact: true }).click();
  await expect(page.getByText("Preview paused")).toBeVisible();
  await page.getByRole("button", { name: "Resume" }).first().click();
  await expect(page.getByLabel("Discord Rich Presence preview").first()).toBeVisible();
});

test("skip link, heading focus, and Alt shortcuts work", async ({ page }) => {
  await expect(page.getByRole("link", { name: "Skip to workspace" })).toHaveAttribute(
    "href",
    "#main-workspace",
  );
  await page.keyboard.press("Alt+2");
  await expect(page.getByRole("heading", { level: 1, name: "Applications" })).toBeVisible();
  await expect(
    page.locator(".rail-nav").getByRole("button", { name: /^Applications/ }),
  ).toHaveAttribute("aria-current", "page");
  await page.keyboard.press("Alt+4");
  await expect(page.getByRole("heading", { level: 1, name: "Diagnostics" })).toBeVisible();
  await expect(page.getByRole("heading", { level: 1 })).toBeFocused();
});

test("UI-F01 common application names are fully readable at this width", async ({ page }) => {
  const names = ["OpenCode", "Visual Studio Code", "Hermes Agent", "Apple Music", "Zen Browser"];
  const rows = page.locator(".app-row-name");
  await expect(rows.first()).toBeVisible();
  const text = await rows.allTextContents();
  for (const name of names) {
    expect(text.join(" | ")).toContain(name);
    const row = page.locator(".app-row-name", { hasText: name }).first();
    if ((await row.count()) === 0) continue;
    const metrics = await row.evaluate((element) => {
      const style = getComputedStyle(element);
      return {
        scrollWidth: element.scrollWidth,
        clientWidth: element.clientWidth,
        whiteSpace: style.whiteSpace,
        textOverflow: style.textOverflow,
      };
    });
    expect(metrics.scrollWidth, `${name} must not be clipped`).toBeLessThanOrEqual(
      metrics.clientWidth + 1,
    );
    expect(metrics.textOverflow, `${name} must not use ellipsis`).not.toBe("ellipsis");
  }
});

test("UI-F02 workspace is anchored to the navigation rail", async ({ page }) => {
  const geometry = await page.evaluate(() => {
    const rail = document.querySelector(".nav-rail")?.getBoundingClientRect();
    const inner = document.querySelector(".workspace-inner")?.getBoundingClientRect();
    const topbar = document.querySelector(".topbar-inner")?.getBoundingClientRect();
    return {
      viewport: window.innerWidth,
      railRight: rail?.right ?? 0,
      innerLeft: inner?.left ?? 0,
      innerWidth: inner?.width ?? 0,
      topbarLeft: topbar?.left ?? 0,
    };
  });
  const gutter = geometry.innerLeft - geometry.railRight;
  expect(gutter, "workspace gutter should be 24-40px").toBeGreaterThanOrEqual(23);
  expect(gutter, "workspace gutter should be 24-40px").toBeLessThanOrEqual(42);
  expect(Math.abs(geometry.topbarLeft - geometry.innerLeft)).toBeLessThanOrEqual(2);
  if (geometry.viewport >= 1680) {
    expect(geometry.innerWidth, "wide workspace should use meaningful width").toBeGreaterThanOrEqual(1200);
  }
});

test("compact filters wrap as one aligned unit", async ({ page }) => {
  await openView(page, "Applications");
  const category = await page.getByRole("group", { name: "Filter by category" }).boundingBox();
  const state = await page.getByRole("group", { name: "Filter by status" }).boundingBox();
  expect(category).not.toBeNull();
  expect(state).not.toBeNull();
  // At compact widths the two filter rows stack (single-column form) with
  // aligned left edges instead of sitting side by side on one line.
  expect(Math.abs((category?.x ?? 0) - (state?.x ?? 0))).toBeLessThanOrEqual(2);
  expect((state?.y ?? 0)).toBeGreaterThan(category?.y ?? 0);
});

test("Customize prepares disabled Smart Defaults from the real running identity", async ({ page }) => {
  await openView(page, "Applications");
  const row = page.locator("li.app-row", { hasText: "Zen Browser" }).first();
  await row.getByRole("button", { name: "Customize" }).last().click();
  const inspector = page.locator(".inspector-shell").last();
  await expect(
    inspector.getByRole("switch", { name: "Show on Discord" }),
  ).toHaveAttribute("aria-checked", "false");
  await expect(inspector.getByLabel("Display name")).toHaveValue("Zen Browser");
  const preview = page.locator('[aria-label="Discord Rich Presence preview"]:visible').first();
  await expect(preview.getByText("Browsing the web")).toBeVisible();
  await inspector.getByRole("button", { name: "Add application" }).click();
  await expect(page.getByText("Application added")).toBeVisible();
  await page.getByRole("radio", { name: "Configured" }).click();
  await page.getByLabel("Search applications").fill("zen browser");
  const configured = page.locator("li.app-row", { hasText: "Zen Browser" }).first();
  await expect(configured.getByText("Not shown")).toBeVisible();
});

test("honors reduced motion through the shared stylesheet", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const duration = await page
    .locator(".rail-nav-btn")
    .first()
    .evaluate((element) => getComputedStyle(element).transitionDuration);
  expect(Number.parseFloat(duration)).toBeLessThan(0.01);
});

test("applications search opens the configured Figma rule with sharing on", async ({ page }) => {
  await openView(page, "Applications");
  await expect(page.getByRole("radio", { name: "Running" })).toBeChecked();
  const figmaRow = page.locator("li.app-row", { hasText: "Figma" }).first();
  await expect(figmaRow.getByText(/Running/)).toBeVisible();
  await figmaRow.getByRole("button", { name: "Customize" }).last().click();
  const inspector = page.locator(".inspector-shell").last();
  // Figma already has a configured (built-in) rule, so Customize opens that
  // rule: sharing starts on, the display name is fixed, and Save stays
  // disabled until something actually changes.
  const showSwitch = inspector.getByRole("switch", { name: "Show on Discord" });
  await expect(showSwitch).toHaveAttribute("aria-checked", "true");
  await expect(inspector.getByLabel("Display name")).toBeDisabled();
  await expect(inspector.getByLabel("Display name")).toHaveValue("Figma");
  await expect(inspector.getByRole("button", { name: "Save changes" })).toBeDisabled();
  await showSwitch.click();
  await expect(showSwitch).toHaveAttribute("aria-checked", "false");
});

test("installed catalog loads, configures, and keeps sharing off", async ({ page }) => {
  await openView(page, "Applications");
  await page.getByRole("radio", { name: "Installed" }).click();
  await expect(page.getByText("OBS Studio")).toBeVisible();
  const row = page.locator("li.app-row", { hasText: "OBS Studio" }).first();
  await row.getByRole("button", { name: "Customize" }).last().click();
  const inspector = page.locator(".inspector-shell").last();
  await expect(inspector.getByRole("switch", { name: "Show on Discord" })).toHaveAttribute(
    "aria-checked",
    "false",
  );
  await inspector.getByRole("button", { name: "Add application" }).click();
  await expect(page.getByText("Application added")).toBeVisible();
});

test("inspector draft preview redacts a path before saving", async ({ page }) => {
  const inspector = await openOpenCodeInspector(page);
  await inspector
    .getByLabel("Activity state (optional)")
    .fill('Working in "C:\\Fixture Root\\SyntheticProject\\example.txt"');
  const preview = page.locator('[aria-label="Discord Rich Presence preview"]:visible').first();
  await expect(preview.getByText(/\[path hidden\]/)).toBeVisible();
  await expect(preview).not.toContainText("SyntheticProject");
});

test("settings privacy, transport and diagnostics stay truthful", async ({ page }) => {
  await openView(page, "Settings");
  await page.getByRole("tab", { name: "Privacy" }).click();
  const showRunning = page.getByRole("switch", { name: "Show running applications" });
  await expect(showRunning).toHaveAttribute("aria-checked", "true");
  await showRunning.click();
  await expect(showRunning).toHaveAttribute("aria-checked", "false");
  await showRunning.click();

  await page.getByRole("tab", { name: "Discord" }).click();
  // v2.4+ has no Live/Preview radios: the status card names the build truthfully.
  // The browser mock build cannot publish live, so it reads "Preview only".
  await expect(page.getByText("Preview only")).toBeVisible();
  await expect(page.getByText("Live Discord is not available in this build.")).toBeVisible();
  await page.getByRole("button", { name: /Advanced/ }).click();
  await expect(page.getByLabel("Fallback large image key")).toBeVisible();

  await openView(page, "Diagnostics");
  await expect(page.getByRole("log", { name: "Redacted application logs" })).toBeVisible();
  await expect(page.getByText("Redacted local logs")).toBeVisible();
  await page.getByRole("button", { name: /Technical details/ }).click();
  await expect(page.getByText("App sources")).toBeVisible();
  await expect(page.getByRole("heading", { name: "Discovery" })).toBeVisible();
});

test("every view has no serious accessibility violations or horizontal overflow", async ({ page }) => {
  for (const [key, label] of Object.entries(views) as Array<
    [keyof typeof views, (typeof views)[keyof typeof views]]
  >) {
    await openView(page, label);
    await expectNoHorizontalOverflow(page, label);
    await expectNoSeriousA11y(page, label);
    if (key === "applications") {
      await page.getByRole("radio", { name: "Installed" }).click();
      await expect(page.getByText("OBS Studio")).toBeVisible();
      await expectNoHorizontalOverflow(page, "Applications · Installed");
      await expectNoSeriousA11y(page, "Applications · Installed");
    }
  }
});
