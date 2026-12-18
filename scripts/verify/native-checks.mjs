import { chromium } from "@playwright/test";
import assert from "node:assert/strict";
import { mkdirSync, readFileSync, renameSync, rmdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [port, scenario, directory] = process.argv.slice(2);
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

const invoke = (name, args = {}) =>
  page.evaluate(([command, input]) => window.__TAURI_INTERNALS__.invoke(command, input), [name, args]);
const state = () => invoke("get_dashboard_state");
const wait = async (predicate, description) => {
  for (let attempt = 0; attempt < 75; attempt++) {
    const snapshot = await state();
    if (predicate(snapshot)) return snapshot;
    await new Promise((resolve) => setTimeout(resolve, 200));
  }
  throw new Error(`Timed out waiting for ${description}`);
};

const result = { scenario };
if (scenario === "idle") {
  const idle = await wait(
    (snapshot) =>
      snapshot.timestamps.lastDetectionAt !== null &&
      snapshot.connection.state === "disconnected" &&
      snapshot.selection.mode === "paused" &&
      snapshot.presence === null,
    "paused disconnected dashboard",
  );
  assert.equal(idle.config.discord.mode, "mock");
  assert.equal(idle.connection.clearPending, false);
  assert.equal(idle.connection.publicationPending, false);
  result.idle = {
    state: idle.connection.state,
    mode: idle.selection.mode,
    presence: idle.presence,
  };
  console.log(JSON.stringify(result));
  process.exit(0);
}

const ready = await wait(
  (snapshot) => snapshot.timestamps.lastDetectionAt !== null && snapshot.connection.state === "mockReady",
  "Mock-ready dashboard",
);
assert.equal(ready.config.discord.mode, "mock");
assert.equal(ready.config.discord.appId, null);
assert.equal(ready.config.startup.enabled, false);
assert.equal(ready.presence?.profileId, "audit-fixture");
assert.equal(ready.presence?.activity.details, "Audit activity");
assert.equal(ready.presence?.displayName, "Audit activity", "privacy-filtered snapshot name");
assert.equal(ready.connection.publicationPending, false, "initial publication is acknowledged");
assert.equal(ready.connection.clearPending, false);
assert.equal(ready.connection.clearUnconfirmed, false);
result.initial = {
  state: ready.connection.state,
  mode: ready.selection.mode,
  details: ready.presence.activity.details,
  displayName: ready.presence.displayName,
  publicationPending: ready.connection.publicationPending,
};

if (scenario === "quit-clearing") {
  await page.getByRole("heading", { name: "Overview", exact: true, level: 1 }).waitFor();
  await page.locator(".topbar-actions").getByRole("button", { name: "Clear", exact: true }).click();
  await new Promise((resolve) => setTimeout(resolve, 150));
  const pending = await state();
  result.clearRequested = {
    mode: pending.selection.mode,
    requestedAt: pending.connection.clearRequestedAt,
    pending: pending.connection.clearPending,
    ackAt: pending.connection.clearAckAt,
  };
  console.log(JSON.stringify(result));
  process.exit(0);
}

const openCode = ready.detected.some((entry) => entry.profileId === "opencode" && entry.running);
if (openCode) {
  const bridge = join(directory, "local", "SIGNAL", "bridge");
  mkdirSync(bridge, { recursive: true });
  writeFileSync(
    join(bridge, "opencode.json"),
    JSON.stringify({
      v: 1,
      adapter: "opencode",
      updatedAt: Date.now(),
      model: "audit-fixture-model",
      reasoning: "high",
      state: "working",
      sessionId: "audit-fixture",
    }),
  );
  const config = structuredClone(ready.config);
  config.profileOverrides.opencode = {
    bridgeEnabled: true,
    details: "Fixture {reasoning} {task}",
  };
  config.selection.pinnedProfileId = "opencode";
  config.selection.mode = "pinned";
  await invoke("update_config", { config });
  const filtered = await wait(
    (snapshot) =>
      snapshot.presence?.profileId === "opencode" && snapshot.presence?.capability === "L3",
    "synthetic L3 fixture",
  );
  assert.equal(filtered.presence.activity.details, "Fixture");
  assert.equal(filtered.presence.reasoning, null);
  config.profileOverrides.opencode.details = "{model}";
  await invoke("update_config", { config });
  const fallback = await wait(
    (snapshot) =>
      snapshot.presence?.profileId === "opencode" &&
      snapshot.presence?.activity.details !== "Fixture",
    "privacy-filtered fallback",
  );
  assert.equal(fallback.presence.activity.details, "AI coding agent");
  result.bridgePrivacy = {
    details: filtered.presence.activity.details,
    fallback: fallback.presence.activity.details,
    capability: filtered.presence.capability,
  };
  const restored = structuredClone(fallback.config);
  restored.selection.pinnedProfileId = "audit-fixture";
  restored.selection.mode = "pinned";
  await invoke("update_config", { config: restored });
  await wait(
    (snapshot) => snapshot.presence?.profileId === "audit-fixture",
    "restored audit fixture",
  );
} else {
  result.bridgePrivacy = "No matching OpenCode process";
}

await page.getByRole("heading", { name: "Overview", exact: true, level: 1 }).waitFor();
const topbar = page.locator(".topbar-actions");
await topbar.getByRole("button", { name: "Clear", exact: true }).click();
const cleared = await wait(
  (snapshot) =>
    snapshot.selection.mode === "paused" &&
    snapshot.presence === null &&
    !snapshot.connection.clearPending &&
    snapshot.connection.clearAckAt !== null,
  "acknowledged Mock clear",
);
assert.equal(cleared.connection.clearUnconfirmed, false);
await page.getByText("Activity cleared", { exact: true }).waitFor();
result.clear = {
  mode: cleared.selection.mode,
  ackAt: cleared.connection.clearAckAt,
  pending: cleared.connection.clearPending,
  unconfirmed: cleared.connection.clearUnconfirmed,
};

const pinned = await invoke("pin_profile", { profileId: "audit-fixture" });
assert.equal(pinned.selection.mode, "paused", "pinning must not lift the pause");
assert.equal(pinned.presence, null);
result.pinWhilePaused = { mode: pinned.selection.mode, presence: pinned.presence };

await topbar.getByRole("button", { name: "Resume", exact: true }).click();
const resumed = await wait(
  (snapshot) => snapshot.selection.mode !== "paused" && snapshot.connection.state === "mockReady" && snapshot.presence !== null,
  "explicit resume",
);
assert.equal(resumed.config.discord.mode, "mock");
result.resumed = {
  mode: resumed.selection.mode,
  profile: resumed.presence?.profileId ?? null,
  details: resumed.presence?.activity.details ?? null,
};

if (scenario === "persistence") {
  const liveConfig = join(directory, "roaming", "SIGNAL", "config.json");
  const backup = join(directory, "roaming", "SIGNAL", "original-config.json");
  renameSync(liveConfig, backup);
  mkdirSync(liveConfig);
  try {
    await topbar.getByRole("button", { name: "Pause", exact: true }).click();
    const paused = await wait(
      (snapshot) => snapshot.selection.mode === "paused" && snapshot.configIssues.length > 0,
      "in-memory pause with a visible persistence failure",
    );
    const issue = paused.configIssues.find((entry) => entry.field === "config")?.message;
    assert.ok(issue, "expected a visible configuration issue");
    await page.getByText("Save failed", { exact: true }).waitFor();
    const disk = JSON.parse(readFileSync(backup, "utf8")).selection.mode;
    assert.equal(disk, "pinned", "failed save must not rewrite the disk state");
    result.persistence = {
      mode: paused.selection.mode,
      issue,
      disk,
      ui: "Save failed",
    };
  } finally {
    rmdirSync(liveConfig);
    renameSync(backup, liveConfig);
  }
}

console.log(JSON.stringify(result));
process.exit(0);
