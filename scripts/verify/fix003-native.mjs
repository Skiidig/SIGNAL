import { chromium } from "@playwright/test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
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
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const wait = async (predicate, description, attempts = 90) => {
  for (let attempt = 0; attempt < attempts; attempt++) {
    const snapshot = await state();
    if (predicate(snapshot)) return snapshot;
    await sleep(200);
  }
  throw new Error(`Timed out waiting for ${description}`);
};
const readDiskConfig = () =>
  JSON.parse(readFileSync(join(directory, "roaming", "SIGNAL", "config.json"), "utf8"));
const clearButton = () =>
  page.locator(".topbar-actions").getByRole("button", { name: /^(Clear|Clearing…|Cleared)$/ });

const result = { scenario };
if (scenario === "restart-check") {
  // This launch reads the configuration written by pause-disk; it starts
  // paused, so there is no publication to wait for.
  await wait((snapshot) => snapshot.timestamps.lastDetectionAt !== null, "loaded dashboard", 120);
} else {
  const ready = await wait(
    (snapshot) =>
      snapshot.timestamps.lastDetectionAt !== null &&
      snapshot.connection.state === "mockReady" &&
      snapshot.presence !== null,
    "Mock-ready publication",
  );
  assert.equal(ready.config.discord.mode, "mock");
}

if (scenario === "clear-resume") {
  // Click Clear inside the ordinary update gap, then immediately Resume. The
  // pending clear is superseded only when the replacement activity is acked.
  const button = clearButton();
  await button.click();
  const pending = await wait(
    (snapshot) => snapshot.connection.clearPending || snapshot.connection.clearRequestedAt !== null,
    "registered clear request",
  );
  result.pending = {
    mode: pending.selection.mode,
    requestedAt: pending.connection.clearRequestedAt,
    clearPending: pending.connection.clearPending,
  };
  await page.locator(".topbar-actions").getByRole("button", { name: "Resume", exact: true }).click();
  const superseded = await wait(
    (snapshot) =>
      snapshot.selection.mode !== "paused" &&
      snapshot.presence !== null &&
      snapshot.connection.clearPending === false,
    "activity acknowledgement superseding the clear",
    120,
  );
  await sleep(800);
  const after = await state();
  const label = (await clearButton().innerText()).trim();
  const disabled = await clearButton().isDisabled();
  result.after = {
    mode: after.selection.mode,
    presence: after.presence?.profileId ?? null,
    clearPending: after.connection.clearPending,
    clearUnconfirmed: after.connection.clearUnconfirmed,
    clearRequestedAt: after.connection.clearRequestedAt,
    clearAckAt: after.connection.clearAckAt,
    label,
    disabled,
  };
  console.log(JSON.stringify(result));
  assert.equal(after.connection.clearPending, false);
  assert.equal(after.connection.clearUnconfirmed, false);
  assert.equal(after.connection.clearAckAt, null, "a superseded clear must not be reported as acknowledged");
  assert.equal(disabled, false, "topbar Clear must be usable after the replacement activity is acknowledged");
  assert.notEqual(label, "Clearing…", "topbar Clear must not stay in the clearing state");
  assert.equal(
    (await page.locator("body").innerText()).includes("Activity cleared"),
    false,
    "a superseded clear must not claim success",
  );

  await page.getByRole("button", { name: "Diagnostics", exact: true }).click();
  await page.getByRole("heading", { name: "Diagnostics", exact: true, level: 1 }).waitFor();
  const diagnosticsClear = page.getByRole("button", { name: /^(Clear activity|Clearing…|Retry clear)$/ });
  result.diagnostics = {
    label: (await diagnosticsClear.innerText()).trim(),
    disabled: await diagnosticsClear.isDisabled(),
  };
  console.log(JSON.stringify(result));
  assert.equal(result.diagnostics.disabled, false, "diagnostics Clear must be usable again");
  assert.notEqual(result.diagnostics.label, "Clearing…");
} else if (scenario === "clear-active") {
  // Clear outside the ordinary four-second update gap. The clear must be
  // acknowledged for this request and must not become a contradictory no-op.
  await sleep(4600);
  const clickedAt = Date.now();
  await clearButton().click();
  const registered = await wait(
    (snapshot) => snapshot.connection.clearPending || snapshot.connection.clearRequestedAt !== null,
    "registered clear request",
    5,
  ).catch(() => null);
  const requestedAt = registered?.connection.clearRequestedAt ?? clickedAt;
  const settled = await wait(
    (snapshot) =>
      snapshot.connection.clearPending === false &&
      (snapshot.connection.clearAckAt !== null || snapshot.connection.clearNoopAt !== null),
    "clear acknowledgement or no-op",
    120,
  );
  const body = await page.locator("body").innerText();
  result.clear = {
    mode: settled.selection.mode,
    requestedAt,
    ackAt: settled.connection.clearAckAt,
    noopAt: settled.connection.clearNoopAt,
    pending: settled.connection.clearPending,
    unconfirmed: settled.connection.clearUnconfirmed,
    conflictingNoopText: body.includes("No published activity to clear"),
    label: (await clearButton().innerText()).trim(),
    disabled: await clearButton().isDisabled(),
  };
  console.log(JSON.stringify(result));
  assert.ok(
    settled.connection.clearAckAt !== null && settled.connection.clearAckAt >= requestedAt,
    "the clear acknowledgement must correlate with this request",
  );
  assert.ok(
    settled.connection.clearNoopAt === null || settled.connection.clearNoopAt < requestedAt,
    "an acknowledged clear must not also be reported as a no-op",
  );
  assert.equal(result.clear.conflictingNoopText, false);
  assert.equal(result.clear.disabled, false);
} else if (scenario === "pause-disk") {
  // Emergency pause must be clamped before persistence. A stale settings
  // snapshot and set_selection_mode must both keep config.json paused.
  await invoke("pause_broadcasting");
  const paused = await wait(
    (snapshot) => snapshot.selection.mode === "paused",
    "in-memory pause",
  );
  const diskBefore = readDiskConfig().selection.mode;
  const stale = structuredClone(paused.config);
  stale.selection.mode = "foreground";
  await invoke("update_config", { config: stale });
  await sleep(350);
  const afterUpdate = await state();
  const diskAfterUpdate = readDiskConfig().selection.mode;
  await invoke("set_selection_mode", { mode: "foreground" });
  await sleep(350);
  const afterMode = await state();
  const diskAfterMode = readDiskConfig().selection.mode;
  result.pause = {
    inMemoryAfterUpdate: afterUpdate.selection.mode,
    diskAfterUpdate,
    inMemoryAfterMode: afterMode.selection.mode,
    diskAfterMode,
    diskBefore,
  };
  console.log(JSON.stringify(result));
  assert.equal(afterUpdate.selection.mode, "paused");
  assert.equal(diskAfterUpdate, "paused", "a stale snapshot must not write an active mode while paused");
  assert.equal(afterMode.selection.mode, "paused");
  assert.equal(diskAfterMode, "paused", "set_selection_mode must not write an active mode while paused");
} else if (scenario === "restart-check") {
  // This launch reads the configuration written by pause-disk.
  const current = await state();
  const disk = readDiskConfig().selection.mode;
  result.restart = {
    inMemory: current.selection.mode,
    disk,
    clearPending: current.connection.clearPending,
  };
  console.log(JSON.stringify(result));
  assert.equal(disk, "paused", "the persisted mode must remain paused across restart");
  assert.equal(current.selection.mode, "paused", "startup must restore the emergency pause");
} else {
  throw new Error(`Unknown scenario: ${scenario}`);
}

console.log(JSON.stringify(result));
process.exit(0);
