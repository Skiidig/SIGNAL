import { chromium } from "@playwright/test";
import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const [cdpPort, screenshotDir, metricsOutJson] = process.argv.slice(2);
if (!cdpPort || !screenshotDir || !metricsOutJson) {
  console.error("Usage: node sig011-native-inspect.mjs <cdpPort> <screenshotDir> <metricsOutJson>");
  process.exit(1);
}

const VIEWS = [
  { name: "Overview", title: "Overview", slug: "overview" },
  { name: "Applications", title: "Applications", slug: "applications" },
  { name: "Presence", title: "Presence editor", slug: "presence" },
  { name: "Settings", title: "Settings", slug: "settings" },
  { name: "Diagnostics", title: "Diagnostics", slug: "diagnostics" },
];

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const metrics = {
  cdpPort: Number(cdpPort),
  timestamp: new Date().toISOString(),
  nativeBackendVerified: false,
  configIssuesCount: null,
  mockBannerAbsent: false,
  viewport: null,
  cls: null,
  views: [],
  consoleErrors: [],
  pageErrors: [],
  passed: false,
  error: null,
};

let browser;
try {
  browser = await chromium.connectOverCDP(`http://127.0.0.1:${cdpPort}`);

  let page;
  let observedUrls = [];
  for (let attempt = 0; attempt < 75; attempt++) {
    const pages = browser.contexts().flatMap((context) => context.pages());
    observedUrls = pages.map((tab) => tab.url());
    page = pages.find((tab) => tab.url().includes("tauri.localhost"));
    if (page) break;
    await sleep(200);
  }
  assert(
    page,
    `Expected a native Tauri page (tauri.localhost); observed URLs: ${observedUrls.join(", ") || "none"}`,
  );

  page.on("console", (msg) => {
    if (msg.type() === "error") {
      metrics.consoleErrors.push(msg.text());
    }
  });
  page.on("pageerror", (err) => {
    metrics.pageErrors.push(err.message);
  });

  const headingLocator = page.locator("h1, [role='heading'][aria-level='1']").first();
  await headingLocator.waitFor({ state: "visible", timeout: 15000 });

  // Verify real Tauri native backend is active, not the browser mock dev banner.
  const hasTauriInternals = await page.evaluate(() => Boolean(window.__TAURI_INTERNALS__?.invoke));
  assert(hasTauriInternals, "Expected window.__TAURI_INTERNALS__.invoke to be present");

  const dashboardState = await page.evaluate(() =>
    window.__TAURI_INTERNALS__.invoke("get_dashboard_state"),
  );
  assert(dashboardState && typeof dashboardState === "object", "Expected valid dashboard state from native backend");
  assert(Array.isArray(dashboardState.configIssues), "Expected dashboardState.configIssues to be an array");
  assert.equal(
    dashboardState.configIssues.length,
    0,
    `Expected zero configIssues on valid config, got: ${JSON.stringify(dashboardState.configIssues)}`,
  );
  metrics.configIssuesCount = dashboardState.configIssues.length;
  metrics.nativeBackendVerified = true;

  const mockBannerCount = await page.getByText(/Development preview · sample data/).count();
  assert.equal(mockBannerCount, 0, "Browser mock dev banner must not appear in native WebView2 build");
  metrics.mockBannerAbsent = true;

  // Install CLS PerformanceObserver to capture layout shifts across view switches.
  await page.evaluate(() => {
    window.__sig011LayoutShifts = [];
    if (typeof PerformanceObserver !== "undefined") {
      try {
        const observer = new PerformanceObserver((list) => {
          for (const entry of list.getEntries()) {
            if (!entry.hadRecentInput) {
              window.__sig011LayoutShifts.push({
                value: entry.value,
                startTime: entry.startTime,
              });
            }
          }
        });
        observer.observe({ type: "layout-shift", buffered: true });
      } catch {
        // Fallback handled via performance.getEntriesByType below.
      }
    }
  });

  metrics.viewport = await page.evaluate(() => ({
    innerWidth: window.innerWidth,
    innerHeight: window.innerHeight,
    devicePixelRatio: window.devicePixelRatio,
  }));

  mkdirSync(screenshotDir, { recursive: true });
  const nav = page.getByRole("navigation", { name: "Primary" });

  for (const view of VIEWS) {
    const startMs = Date.now();
    if (view.name !== "Overview") {
      await nav.getByRole("button", { name: view.name, exact: true }).click();
    }
    await page.getByRole("heading", { level: 1, name: view.title }).waitFor({
      state: "visible",
      timeout: 10000,
    });
    const switchMs = Date.now() - startMs;
    await sleep(220);

    const layout = await page.evaluate(() => {
      const root = document.documentElement;
      return {
        scrollWidth: root.scrollWidth,
        clientWidth: root.clientWidth,
        overflow: root.scrollWidth - root.clientWidth,
      };
    });

    assert(
      layout.overflow <= 1,
      `${view.name} horizontal overflow ${layout.overflow}px (scrollWidth=${layout.scrollWidth}, clientWidth=${layout.clientWidth})`,
    );

    const glyphStats = await page.evaluate(() => {
      const imgs = Array.from(document.querySelectorAll("img.app-glyph-img"));
      const loadedImages = imgs.filter((img) => img.complete && img.naturalWidth > 0).length;
      const brokenImages = imgs.filter((img) => img.complete && img.naturalWidth === 0).length;
      const fallbackGlyphs = document.querySelectorAll(".app-glyph:not(:has(img))").length;
      return {
        totalImages: imgs.length,
        loadedImages,
        brokenImages,
        fallbackGlyphs,
      };
    });
    assert.equal(
      glyphStats.brokenImages,
      0,
      `${view.name} has ${glyphStats.brokenImages} broken app-glyph-img elements`,
    );

    const screenshotPath = join(screenshotDir, `${view.slug}.png`);
    await page.screenshot({ path: screenshotPath });

    metrics.views.push({
      name: view.name,
      title: view.title,
      switchMs,
      overflow: layout.overflow,
      scrollWidth: layout.scrollWidth,
      clientWidth: layout.clientWidth,
      glyphs: glyphStats,
      screenshot: screenshotPath,
    });
  }

  // Return to Overview so the window rests on the default view for the soak.
  const backStartMs = Date.now();
  await nav.getByRole("button", { name: "Overview", exact: true }).click();
  await page.getByRole("heading", { level: 1, name: "Overview" }).waitFor({
    state: "visible",
    timeout: 10000,
  });
  metrics.returnToOverviewMs = Date.now() - backStartMs;
  await sleep(150);

  metrics.cls = await page.evaluate(() => {
    const observed = Array.isArray(window.__sig011LayoutShifts) ? window.__sig011LayoutShifts : [];
    if (observed.length > 0) {
      return Number(observed.reduce((sum, entry) => sum + entry.value, 0).toFixed(6));
    }
    const entries = performance.getEntriesByType("layout-shift") || [];
    const total = entries
      .filter((entry) => !entry.hadRecentInput)
      .reduce((sum, entry) => sum + entry.value, 0);
    return Number(total.toFixed(6));
  });

  assert.deepEqual(metrics.consoleErrors, [], `Unexpected console errors: ${metrics.consoleErrors.join("; ")}`);
  assert.deepEqual(metrics.pageErrors, [], `Unexpected page errors: ${metrics.pageErrors.join("; ")}`);

  metrics.passed = true;
} catch (err) {
  metrics.error = err instanceof Error ? err.stack || err.message : String(err);
  process.exitCode = 1;
} finally {
  mkdirSync(dirname(metricsOutJson), { recursive: true });
  writeFileSync(metricsOutJson, JSON.stringify(metrics, null, 2), "utf8");
  if (browser) {
    await browser.close().catch(() => {});
  }
}

process.exit(process.exitCode ?? 0);
