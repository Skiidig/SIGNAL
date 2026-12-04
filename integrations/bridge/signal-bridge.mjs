#!/usr/bin/env node
/**
 * SIGNAL bridge reporter.
 *
 * This is an optional, user-installed helper. SIGNAL never installs it or edits
 * agent configuration. It accepts a hook payload on stdin, extracts only the
 * whitelisted fields below, and writes a small JSON report to
 * %LOCALAPPDATA%\SIGNAL\bridge\<profile>.json.
 *
 * It never reads transcripts, workspace paths, prompts, tool output, or
 * environment secrets. Input is held only long enough to extract the allowed
 * fields; nothing is logged.
 *
 * Usage:
 *   node signal-bridge.mjs --profile opencode [--state working|waiting|idle]
 *   ... | node signal-bridge.mjs --profile claude-code
 *   node signal-bridge.mjs --profile opencode --remove
 *   ... | node signal-bridge.mjs --profile opencode --dry-run
 */
import { mkdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const MAX_STDIN = 256 * 1024;
const MAX_MODEL = 64;
const MAX_SESSION = 128;
const PROFILE_RE = /^[a-z0-9][a-z0-9-]{1,39}$/;
const STATES = new Set(["working", "waiting", "idle"]);
const REASONING = new Map([
  ["low", "low"],
  ["medium", "medium"],
  ["med", "medium"],
  ["high", "high"],
  ["xhigh", "extra-high"],
  ["extra-high", "extra-high"],
  ["extrahigh", "extra-high"],
]);

function parseArgs(argv) {
  const result = { dryRun: false, remove: false };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--dry-run") result.dryRun = true;
    else if (arg === "--remove") result.remove = true;
    else if (arg === "--profile") result.profile = argv[++i];
    else if (arg === "--state") result.state = argv[++i];
    else if (arg === "--model") result.model = argv[++i];
    else if (arg === "--session-id") result.sessionId = argv[++i];
    else if (arg === "--reasoning") result.reasoning = argv[++i];
    else if (arg === "--help" || arg === "-h") result.help = true;
    else throw new Error(`Unknown argument: ${arg}`);
  }
  return result;
}

function text(value, limit) {
  if (typeof value !== "string") return undefined;
  const cleaned = value
    .replace(/[\u0000-\u001f\u007f]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  if (!cleaned) return undefined;
  return [...cleaned].slice(0, limit).join("");
}

function nested(object, path) {
  let current = object;
  for (const part of path.split(".")) {
    if (!current || typeof current !== "object") return undefined;
    current = current[part];
  }
  return current;
}

function first(object, paths) {
  for (const path of paths) {
    const value = nested(object, path);
    if (typeof value === "string" && value.trim()) return value;
  }
  return undefined;
}

function mapState(value) {
  if (!value) return undefined;
  const lower = String(value).toLowerCase();
  if (STATES.has(lower)) return lower;
  if (lower.includes("permission") || lower.includes("notification")) return "waiting";
  if (lower.includes("stop") || lower.includes("end") || lower.includes("idle")) return "idle";
  if (lower.includes("start") || lower.includes("prompt") || lower.includes("tool") || lower.includes("invoke")) {
    return "working";
  }
  return undefined;
}

function extract(payload, args) {
  const state = mapState(args.state ?? first(payload, ["hook_event_name", "hookEventName", "event", "type"]));
  const model = text(
    args.model ??
      first(payload, ["model.display_name", "model.id", "model", "modelName"]),
    MAX_MODEL,
  );
  const session = text(
    args.sessionId ?? first(payload, ["session_id", "sessionId", "conversationId", "thread_id", "threadId"]),
    MAX_SESSION,
  );
  const reasoning = REASONING.get(String(args.reasoning ?? first(payload, ["reasoning", "effort", "reasoning_effort"]) ?? "").toLowerCase());
  return { state, model, session, reasoning };
}

function readStdin() {
  return new Promise((resolve, reject) => {
    if (process.stdin.isTTY) return resolve({});
    const chunks = [];
    let size = 0;
    process.stdin.on("data", (chunk) => {
      size += chunk.length;
      if (size > MAX_STDIN) {
        reject(new Error("Hook payload is too large; nothing was written."));
        process.stdin.destroy();
        return;
      }
      chunks.push(chunk);
    });
    process.stdin.on("end", () => {
      if (size === 0) return resolve({});
      try {
        const parsed = JSON.parse(Buffer.concat(chunks).toString("utf8"));
        resolve(parsed && typeof parsed === "object" ? parsed : {});
      } catch {
        reject(new Error("Hook payload was not valid JSON; nothing was written."));
      }
    });
    process.stdin.on("error", () => reject(new Error("Could not read the hook payload.")));
  });
}

function bridgeDir() {
  const local = process.env.LOCALAPPDATA || join(homedir(), "AppData", "Local");
  return join(local, "SIGNAL", "bridge");
}

function sanitizeReport(profile, fields) {
  const report = { v: 1, adapter: profile, updatedAt: Date.now() };
  if (fields.model) report.model = fields.model;
  if (fields.reasoning) report.reasoning = fields.reasoning;
  if (fields.state) report.state = fields.state;
  if (fields.session) report.sessionId = fields.session;
  return report;
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  if (args.help) {
    console.log("Usage: node signal-bridge.mjs --profile <id> [--state working|waiting|idle] [--dry-run|--remove]");
    return;
  }
  if (!args.profile || !PROFILE_RE.test(args.profile)) {
    throw new Error("A valid --profile id is required.");
  }
  const file = join(bridgeDir(), `${args.profile}.json`);
  if (args.remove) {
    rmSync(file, { force: true });
    return;
  }
  const payload = await readStdin();
  const fields = extract(payload, args);
  const report = sanitizeReport(args.profile, fields);
  if (args.dryRun) {
    console.log(JSON.stringify(report, null, 2));
    return;
  }
  mkdirSync(bridgeDir(), { recursive: true });
  const temp = `${file}.tmp-${process.pid}`;
  writeFileSync(temp, JSON.stringify(report), { encoding: "utf8", mode: 0o600 });
  renameSync(temp, file);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((error) => {
    console.error(error instanceof Error ? error.message : "Bridge reporter failed.");
    process.exitCode = 1;
  });
}

export { extract, sanitizeReport, mapState };
