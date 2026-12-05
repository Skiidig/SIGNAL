import assert from "node:assert/strict";
import { setTimeout as delay } from "node:timers/promises";

const [port, operation] = process.argv.slice(2);
assert.equal(process.env.RUNNER_ENVIRONMENT, "github-hosted");
assert.equal(process.env.GITHUB_ACTIONS, "true");
assert.match(port, /^\d{2,5}$/);
const actions = {
  defaults: 'const { config } = await invoke("get_dashboard_state"); return { mode: config.discord.mode, startup: config.startup.enabled };',
  configure: 'const { config } = await invoke("get_dashboard_state"); if (config.discord.mode !== "mock") throw Error("Expected preview mode"); config.selection.switchDebounceMs = 2345; await invoke("update_config", { config }); await invoke("set_startup_enabled", { enabled: true }); return true;',
  disable: 'await invoke("set_startup_enabled", { enabled: false }); return true;',
  enable: 'await invoke("set_startup_enabled", { enabled: true }); return true;',
  persisted: 'const { config } = await invoke("get_dashboard_state"); return { mode: config.discord.mode, startup: config.startup.enabled, debounce: config.selection.switchDebounceMs };',
  quit: 'setTimeout(() => void invoke("quit_app"), 200); return true;',
};
assert(Object.hasOwn(actions, operation), "Unsupported runner app operation");

let endpoint;
let lastResponse = "No response from the WebView2 debugging port";
const deadline = Date.now() + 30000;
while (!endpoint && Date.now() < deadline) {
  try {
    const response = await fetch("http://127.0.0.1:" + port + "/json/list", {
      signal: AbortSignal.timeout(1500),
    });
    lastResponse = "HTTP " + response.status + " from the WebView2 debugging port";
    const tabs = await response.json();
    endpoint = tabs.find((tab) => tab.type === "page" && /^(https?|tauri):\/\/(tauri\.)?localhost(?:[/:]|$)/.test(tab.url))
      ?.webSocketDebuggerUrl;
    if (Array.isArray(tabs)) {
      const targets = tabs.map((tab) => {
        try {
          const url = new URL(tab.url);
          return tab.type + " " + url.protocol + "//" + url.host;
        } catch {
          return tab.type;
        }
      });
      lastResponse += "; targets: " + (targets.join(", ") || "none");
    }
  } catch {
    // WebView2 may still be initializing.
  }
  if (!endpoint) await delay(350);
}
assert(endpoint, "The runner could not attach to the application WebView2 target. " + lastResponse);
const url = new URL(endpoint);
assert(url.protocol === "ws:" && ["127.0.0.1", "localhost"].includes(url.hostname) && url.port === port);
const socket = new WebSocket(url);
try {
  const result = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(Error("WebView2 command timed out: " + operation)), 10000);
    socket.addEventListener("error", () => {
      clearTimeout(timer);
      reject(Error("Could not connect to the runner WebView2 target"));
    });
    socket.addEventListener("open", () => socket.send(JSON.stringify({
      id: 1,
      method: "Runtime.evaluate",
      params: {
        expression: "(async () => { const invoke = window.__TAURI_INTERNALS__.invoke; " + actions[operation] + " })()",
        awaitPromise: true,
        returnByValue: true,
      },
    })));
    socket.addEventListener("message", ({ data }) => {
      const message = JSON.parse(data);
      if (message.id !== 1) return;
      clearTimeout(timer);
      if (message.error || message.result.exceptionDetails) {
        reject(Error(message.result?.result?.description ?? "WebView2 command rejected"));
      } else {
        resolve(message.result.result.value);
      }
    });
  });
  console.log(JSON.stringify(result));
} finally {
  socket.close();
}
