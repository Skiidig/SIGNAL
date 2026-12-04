import assert from "node:assert/strict";
import { test } from "node:test";
import { extract, mapState, sanitizeReport } from "./signal-bridge.mjs";

test("extracts only whitelisted fields", () => {
  const fields = extract(
    {
      session_id: "abc-123",
      model: { id: "gpt-5.2", display_name: "GPT-5.2" },
      hook_event_name: "PreToolUse",
      cwd: "C:\\secret\\project",
      transcript_path: "C:\\transcripts\\session.jsonl",
      prompt: "SECRET PROMPT",
      tool_input: { command: "secret" },
    },
    {},
  );
  assert.equal(fields.session, "abc-123");
  assert.equal(fields.model, "GPT-5.2");
  assert.equal(fields.state, "working");
  const report = sanitizeReport("opencode", fields);
  assert.deepEqual(Object.keys(report).sort(), [
    "adapter",
    "model",
    "sessionId",
    "state",
    "updatedAt",
    "v",
  ]);
  assert.equal(JSON.stringify(report).includes("SECRET"), false);
  assert.equal(JSON.stringify(report).includes("C:\\"), false);
});

test("maps Claude-style nested model and reasoning fields", () => {
  const fields = extract(
    {
      hook_event_name: "Notification",
      model: { display_name: "Sonnet Fixture" },
      effort: "xhigh",
      sessionId: "session_1",
    },
    {},
  );
  assert.equal(fields.model, "Sonnet Fixture");
  assert.equal(fields.reasoning, "extra-high");
  assert.equal(fields.state, "waiting");
});

test("explicit arguments win and states normalize", () => {
  const fields = extract(
    { hook_event_name: "Stop", model: "ignored" },
    { state: "working", model: "fixture-model", reasoning: "medium" },
  );
  assert.equal(fields.state, "working");
  assert.equal(fields.model, "fixture-model");
  assert.equal(fields.reasoning, "medium");
});

test("state mapping is conservative", () => {
  assert.equal(mapState("SessionStart"), "working");
  assert.equal(mapState("PermissionRequest"), "waiting");
  assert.equal(mapState("SessionEnd"), "idle");
  assert.equal(mapState("something-new"), undefined);
});

test("sanitizes control characters and lengths", () => {
  const fields = extract({ model: "a\u0000b\nc", session_id: "x".repeat(300) }, {});
  assert.equal(fields.model, "a b c");
  assert.equal(fields.session.length, 128);
});
