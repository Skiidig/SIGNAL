import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./e2e",
  timeout: 35_000,
  fullyParallel: false,
  workers: 1,
  reporter: [["list"]],
  use: {
    baseURL: "http://localhost:1420",
    channel: "msedge",
    colorScheme: "dark",
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
  },
  projects: [
    {
      name: "native-960",
      use: { viewport: { width: 960, height: 670 }, deviceScaleFactor: 1.25 },
    },
    {
      name: "minimum-880",
      use: { viewport: { width: 880, height: 600 }, deviceScaleFactor: 1.25 },
    },
    {
      name: "desktop-1024",
      use: { viewport: { width: 1024, height: 700 }, deviceScaleFactor: 1.25 },
    },
    {
      name: "desktop-1280",
      use: { viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1.25 },
    },
    {
      name: "desktop-1440",
      use: { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 },
    },
    {
      name: "ultrawide-1728",
      use: { viewport: { width: 1728, height: 1117 }, deviceScaleFactor: 1.5 },
    },
    {
      name: "wide-1920",
      use: { viewport: { width: 1920, height: 1080 }, deviceScaleFactor: 1 },
    },
    {
      name: "ultrawide-3440",
      use: { viewport: { width: 3440, height: 1440 }, deviceScaleFactor: 1 },
    },
  ],
  webServer: {
    command: "npm run dev",
    url: "http://localhost:1420",
    reuseExistingServer: true,
    timeout: 120_000,
  },
});
