import { chromium } from "@playwright/test";
import assert from "node:assert/strict";

const [port] = process.argv.slice(2);
const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
let page;
for (let attempt = 0; attempt < 75; attempt++) {
  page = browser
    .contexts()
    .flatMap((context) => context.pages())
    .find((tab) => tab.url().includes("tauri.localhost"));
  if (page) break;
  await new Promise((resolve) => setTimeout(resolve, 200));
}
assert(page, "Expected a native Tauri page");
await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("quit_app"));
process.exit(0);
