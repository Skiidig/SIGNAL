// Repeatable visual and overflow check for the development preview.
// Usage: node scripts/visual-check.mjs
import { chromium } from "@playwright/test";
import { mkdirSync } from "node:fs";
import { join } from "node:path";

const outDir = join(process.cwd(), "test-results", "visual");
mkdirSync(outDir, { recursive: true });

const views = ["Overview", "Applications", "Presence", "Settings", "Diagnostics"];
const sizes = [
  { width: 1440, height: 900, scale: 1, label: "1440-100" },
  { width: 1024, height: 700, scale: 1.25, label: "1024-125" },
  { width: 1728, height: 1117, scale: 1.5, label: "1728-150" },
];

const browser = await chromium.launch({ channel: "msedge", headless: true });
const failures = [];

for (const size of sizes) {
  const context = await browser.newContext({
    viewport: { width: size.width, height: size.height },
    deviceScaleFactor: size.scale,
    colorScheme: "dark",
    reducedMotion: "no-preference",
  });
  const page = await context.newPage();
  page.on("console", (message) => {
    if (message.type() === "error") failures.push(`[console ${size.label}] ${message.text()}`);
  });
  page.on("pageerror", (error) => failures.push(`[pageerror ${size.label}] ${error.message}`));

  await page.goto("http://localhost:1420", { waitUntil: "networkidle" });
  await page.getByRole("heading", { level: 1 }).waitFor();

  const only = size.width === 1440 ? views : ["Overview", "Presence", "Settings"];
  for (const view of only) {
    if (view !== "Overview") {
      await page.getByRole("navigation", { name: "Primary" }).getByRole("button", { name: view }).click();
      await page.waitForTimeout(160);
    }
    const overflow = await page.evaluate(() => {
      const root = document.documentElement;
      return {
        horizontal: root.scrollWidth - root.clientWidth,
        vertical: root.scrollHeight - root.clientHeight,
      };
    });
    if (overflow.horizontal > 1) {
      failures.push(`[overflow ${size.label} ${view}] horizontal ${overflow.horizontal}px`);
    }
    await page.screenshot({
      path: join(outDir, `${size.label}-${view.toLowerCase()}.png`),
      fullPage: false,
    });
  }
  await context.close();
}

await browser.close();
console.log(`screenshots: ${outDir}`);
if (failures.length) {
  console.error(failures.join("\n"));
  process.exitCode = 1;
} else {
  console.log("no console errors or horizontal overflow");
}
