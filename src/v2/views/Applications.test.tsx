import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ConnectionInfo } from "../../lib/types";
import type { UiCatalogEntry, UiRule, UiRunningApp, UiSettings, UiTrace } from "../types";
import { ApplicationsView } from "./Applications";

const { sanitizeActivityPreview } = vi.hoisted(() => ({
  sanitizeActivityPreview: vi.fn(
    async (input: {
      displayName: string | null;
      details: string | null;
      state: string | null;
      largeText: string | null;
      smallText: string | null;
      buttons?: Array<{ label: string; url: string }> | null;
    }) => ({
      displayName: input.displayName,
      details: input.details,
      state: input.state,
      largeText: input.largeText,
      smallText: input.smallText,
      buttons: (input.buttons ?? []).map((button) => ({
        label: button.label.replace(/[A-Za-z]:\\[^\s"']*/g, "[path hidden]"),
        url: button.url,
      })),
    }),
  ),
}));

vi.mock("../../lib/bridge", () => ({
  commands: {
    sanitizeActivityPreview,
    getAppIcon: vi.fn(async () => ({ dataUrl: null })),
  },
}));

function makeSettings(overrides: Partial<UiSettings> = {}): UiSettings {
  return {
    selectionMode: "foreground",
    pinnedProfileId: null,
    discordMode: "mock",
    livePublicationAvailable: false,
    showRunningApps: true,
    allowBridgeMetadata: true,
    showModelNames: true,
    showReasoning: false,
    showTaskState: false,
    richContextEnabled: false,
    showProjectName: false,
    showFileName: false,
    showActivityDetail: false,
    switchDebounceMs: 1200,
    fallbackToPriority: true,
    smartAfkEnabled: false,
    smartAfkTimeoutMinutes: 15,
    mutedApps: [],
    autoShowMode: "smart",
    smartAutoIncludeBrowsers: false,
    autoShowOverrides: {},
    density: "compact",
    reducedMotion: false,
    neutralArtwork: { largeImage: null, largeText: null, smallImage: null, smallText: null },
    discordAppId: null,
    usingBuiltinDiscordAppId: true,
    effectiveDiscordAppId: "000000000000000000",
    clearOnExit: true,
    maxRunningApps: 60,
    maxCatalogEntries: 500,
    trayAvailable: true,
    liveConsentGranted: false,
    publisherLeaseHeld: false,
    competingPublisherDetected: false,
    ownsRuntime: true,
    closeToTray: true,
    startMinimized: false,
    startupEnabled: false,
    startupRegistered: false,
    startupChangeAllowed: true,
    automaticConnectionIntent: "off",
    logLevel: "info",
    retainEntries: 200,
    checkForUpdates: true,
    ...overrides,
  };
}

function makeRule(
  overrides: Partial<UiRule> & Pick<UiRule, "id" | "displayName" | "category">,
): UiRule {
  const { id, displayName, category, ...rest } = overrides;
  return {
    id,
    key: `exe:${id}.exe`,
    displayName,
    exeNames: [`${id}.exe`],
    exeName: `${id}.exe`,
    company: null,
    category,
    packageFamily: null,
    identity: "basenameOnly",
    source: "builtin",
    enabled: true,
    priority: 50,
    details: "",
    state: "",
    showSessionTimer: true,
    bridgeSupported: false,
    bridgeEnabled: false,
    artwork: { largeImage: null, largeText: null, smallImage: null, smallText: null },
    iconUrl: null,
    buttons: [],
    discordAppId: null,
    capability: "L1",
    activityLabel: "In use",
    addedAtMs: 0,
    running: false,
    sessionStartMs: null,
    shownStatus: "explicit",
    ...rest,
  };
}

function makeCatalogEntry(
  key: string,
  displayName: string,
  exeName: string,
  category: UiCatalogEntry["category"],
  company = "Test Publisher",
): UiCatalogEntry {
  return {
    key,
    displayName,
    exeName,
    company,
    productName: displayName,
    packageFamily: null,
    category,
    identity: "verifiedMetadata",
    sourceLabel: "Start Menu",
  };
}

function makeRunningApp(
  overrides: Partial<UiRunningApp> & Pick<UiRunningApp, "key" | "displayName" | "exeName" | "category">,
): UiRunningApp {
  return {
    company: null,
    packageFamily: null,
    identity: "verifiedMetadata",
    foreground: false,
    profileId: null,
    windowCount: 1,
    processCount: 1,
    configured: false,
    enabled: false,
    sessionStartMs: null,
    shownStatus: "off",
    ...overrides,
  };
}

const emptyTrace: UiTrace = {
  selectedRule: null,
  selectedRunning: null,
  selectedSessionStartMs: null,
  reason: "No activity",
  source: null,
  previewBlockedReason: null,
  fallbackName: null,
  idle: false,
  amwinAutoPaused: false,
};

const mockConnection: ConnectionInfo = {
  state: "mockReady",
  mode: "mock",
  appIdConfigured: true,
  connectedAppId: "000000000000000000",
  lastError: null,
  nextAttemptAt: null,
  queued: false,
  rateLimited: false,
  reconnectAttempt: 0,
  lastSentAt: null,
  clearPending: false,
  clearUnconfirmed: false,
  clearRequestedAt: null,
  clearAckAt: null,
  clearNoopAt: null,
  publicationPending: false,
  dynamicName: "unknown",
};

const rulesFixture: UiRule[] = [
  makeRule({ id: "opencode", displayName: "OpenCode", category: "agent", key: "exe:opencode.exe", enabled: true, shownStatus: "explicit" }),
  makeRule({ id: "vscode", displayName: "Visual Studio Code", category: "development", key: "exe:vscode.exe", enabled: true, shownStatus: "explicit" }),
  makeRule({ id: "blender", displayName: "Blender", category: "creative", key: "exe:blender.exe", enabled: false, shownStatus: "muted" }),
];

const catalogFixture: UiCatalogEntry[] = [
  makeCatalogEntry("exe:opencode.exe", "OpenCode", "OpenCode.exe", "agent", "OpenCode"),
  makeCatalogEntry("exe:vscode.exe", "Visual Studio Code", "Code.exe", "development", "Microsoft"),
  makeCatalogEntry("exe:blender.exe", "Blender", "blender.exe", "creative", "Blender Foundation"),
  makeCatalogEntry("exe:zen.exe", "Zen Browser", "zen.exe", "browser", "Mozilla"),
  makeCatalogEntry("exe:chrome.exe", "Google Chrome", "chrome.exe", "browser", "Google"),
  makeCatalogEntry("exe:obs64.exe", "OBS Studio", "obs64.exe", "other", "OBS Project"),
  makeCatalogEntry("exe:figma.exe", "Figma", "Figma.exe", "creative", "Figma"),
];

function renderApplications(options: {
  settings?: Partial<UiSettings>;
  rules?: UiRule[];
  runningApps?: UiRunningApp[];
  catalog?: UiCatalogEntry[];
  initialRuleId?: string | null;
  initialTab?: "running" | "installed" | "configured" | null;
  initialPendingRule?: UiRule | null;
} = {}) {
  const settings = makeSettings(options.settings);
  const rules = options.rules ?? rulesFixture;
  const runningApps = options.runningApps ?? [];
  const catalog = options.catalog ?? catalogFixture;
  const props = {
    connection: mockConnection,
    settings,
    rules,
    runningApps,
    catalog,
    catalogScanning: false,
    catalogPartial: false,
    catalogError: null,
    trace: emptyTrace,
    initialRuleId: options.initialRuleId ?? null,
    initialTab: options.initialTab ?? null,
    initialPendingRule: options.initialPendingRule ?? null,
    onClearInitialRule: vi.fn(),
    onToggleEnabled: vi.fn(async () => true),
    onSaveRule: vi.fn(async () => true),
    onSaveNewRule: vi.fn(async () => true),
    onResetRule: vi.fn(),
    onAddAppRule: vi.fn(() => makeRule({ id: "new-rule", displayName: "New", category: "other" })),
    onCreateCustomRule: vi.fn(async () => null),
    onDeleteRule: vi.fn(),
    onPin: vi.fn(),
    onSetObservedAppMuted: vi.fn(),
    onMoveProfilePriority: vi.fn(async () => true),
    onRescanCatalog: vi.fn(),
    onUpdateSettings: vi.fn(),
    onSetAutoShowOverride: vi.fn(async () => true),
  };
  return { ...render(<ApplicationsView {...props} />), props };
}

function listPane() {
  return within(screen.getByRole("region", { name: "Applications list" }));
}

function listedNames() {
  return listPane()
    .getAllByRole("listitem")
    .map((item) => item.querySelector(".app-row-name")?.textContent ?? "");
}

afterEach(() => {
  cleanup();
  sanitizeActivityPreview.mockClear();
  Reflect.deleteProperty(window, "matchMedia");
});

describe("Applications UX", () => {
  it("supports fast search, category/status chips, clear-filter empty states, and tab reset", async () => {
    const user = userEvent.setup();
    renderApplications();

    // Running empty state is clear and offers a path to Installed.
    expect(screen.getByText("No apps running right now")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Browse installed" }));
    expect(screen.getByRole("radio", { name: "Installed" })).toHaveAttribute("aria-checked", "true");
    expect(listedNames()).toHaveLength(7);

    // Smart Auto state is visible in the status chips with faceted counts.
    expect(screen.getByRole("button", { name: /^Hidden by Smart Auto 2$/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Browsers 2$/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Active 2$/ })).toBeInTheDocument();

    // Search narrows the 65+ app list and reports the result count.
    await user.type(screen.getByLabelText("Search applications"), "zen");
    expect(listedNames()).toEqual(["Zen Browser"]);
    expect(screen.getByText(/Showing/)).toHaveTextContent("Showing 1 of 7 installed apps");
    await user.click(screen.getByRole("button", { name: "Clear search" }));
    expect(screen.getByLabelText("Search applications")).toHaveValue("");
    expect(listedNames()).toHaveLength(7);

    // Category + status chips combine and show a clear empty state with reset.
    await user.click(screen.getByRole("button", { name: /^Browsers 2$/ }));
    expect(listedNames()).toEqual(["Zen Browser", "Google Chrome"]);
    await user.click(screen.getByRole("button", { name: /^Hidden by Smart Auto 2$/ }));
    expect(listedNames()).toEqual(["Zen Browser", "Google Chrome"]);
    expect(listPane().getAllByText("Hidden by Smart Auto")).toHaveLength(2);

    await user.click(screen.getByRole("button", { name: /^Active 0$/ }));
    expect(screen.getByText("No matching installed apps")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Clear filters" }));
    expect(listedNames()).toHaveLength(7);
    expect(screen.getByRole("button", { name: /^Browsers 2$/ })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    expect(screen.getAllByRole("button", { name: /^All 7$/ })).toHaveLength(2);
  });

  it("renders bundled Tier-2 logos (not monograms) for installed and configured built-ins", async () => {
    const user = userEvent.setup();
    const catalog: UiCatalogEntry[] = [
      makeCatalogEntry("exe:firefox.exe", "Firefox", "firefox.exe", "browser", "Mozilla"),
      makeCatalogEntry("exe:excel.exe", "Microsoft Excel", "EXCEL.EXE", "other", "Microsoft"),
      makeCatalogEntry(
        "exe:t3-code-beta.exe",
        "T3 Code (Beta)",
        "T3 Code (Beta).exe",
        "agent",
        "T3 Tools",
      ),
    ];
    const rules: UiRule[] = [
      makeRule({
        id: "firefox",
        displayName: "Firefox",
        category: "browser",
        key: "firefox",
        exeName: "firefox.exe",
        exeNames: ["firefox.exe"],
        running: false,
      }),
      makeRule({
        id: "microsoft-excel",
        displayName: "Microsoft Excel",
        category: "other",
        key: "microsoft-excel",
        exeName: "EXCEL.EXE",
        exeNames: ["EXCEL.EXE"],
        running: false,
      }),
    ];
    renderApplications({ catalog, rules });

    // Installed tab: no rule is attached to catalog rows, so the icon must
    // resolve from the exe name to the bundled Tier-2 PNG.
    await user.click(screen.getByRole("button", { name: "Browse installed" }));
    expect(screen.getByRole("radio", { name: "Installed" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    const pane = screen.getByRole("region", { name: "Applications list" });
    expect(pane.querySelector('img[src="/assets/icons/firefox.png"]')).not.toBeNull();
    expect(pane.querySelector('img[src="/assets/icons/microsoft-excel.png"]')).not.toBeNull();
    expect(pane.querySelector('img[src="/assets/icons/t3-code.png"]')).not.toBeNull();
    expect(pane.textContent).not.toContain("FI");
    expect(pane.textContent).not.toContain("MI");

    // Configured tab: not-running Tier-2 built-ins render their bundled PNG.
    await user.click(screen.getByRole("radio", { name: "Configured" }));
    expect(pane.querySelector('img[src="/assets/icons/firefox.png"]')).not.toBeNull();
    expect(pane.querySelector('img[src="/assets/icons/microsoft-excel.png"]')).not.toBeNull();
  });

  it("distinguishes Smart Auto on running rows and filters hidden apps", async () => {
    const user = userEvent.setup();
    const rules: UiRule[] = [
      makeRule({
        id: "opencode",
        displayName: "OpenCode",
        category: "agent",
        key: "exe:opencode.exe",
        enabled: true,
        shownStatus: "auto",
        running: true,
      }),
    ];
    const runningApps: UiRunningApp[] = [
      makeRunningApp({
        key: "exe:opencode.exe",
        displayName: "OpenCode",
        exeName: "OpenCode.exe",
        category: "agent",
        profileId: "opencode",
        configured: true,
        enabled: true,
        foreground: true,
        shownStatus: "auto",
      }),
      makeRunningApp({
        key: "exe:zen.exe",
        displayName: "Zen Browser",
        exeName: "zen.exe",
        category: "browser",
        configured: false,
        enabled: false,
        shownStatus: "blocked",
      }),
    ];
    renderApplications({ rules, runningApps });

    const openCodeRow = listPane().getByText("OpenCode").closest("li") as HTMLElement;
    const zenRow = listPane().getByText("Zen Browser").closest("li") as HTMLElement;
    expect(within(openCodeRow).getByText("Shown automatically")).toBeInTheDocument();
    expect(within(openCodeRow).getByText("Shown automatically").closest(".status-line")).toHaveClass(
      "is-smart-auto",
    );
    expect(within(zenRow).getByText("Hidden by Smart Auto")).toBeInTheDocument();
    expect(within(zenRow).getByText("Hidden by Smart Auto").closest(".status-line")).toHaveClass(
      "is-smart-hidden",
    );

    // "/" focuses the search field for fast navigation.
    fireEvent.keyDown(document.body, { key: "/" });
    expect(screen.getByLabelText("Search applications")).toHaveFocus();

    await user.click(screen.getByRole("button", { name: /^Hidden by Smart Auto 1$/ }));
    expect(listedNames()).toEqual(["Zen Browser"]);
  });

  it("opens on Running with a configured running app selected for a deep link", async () => {
    const rules: UiRule[] = [
      makeRule({
        id: "opencode",
        displayName: "OpenCode",
        category: "agent",
        key: "exe:opencode.exe",
        enabled: true,
        running: true,
      }),
    ];
    const runningApps: UiRunningApp[] = [
      makeRunningApp({
        key: "exe:opencode.exe",
        displayName: "OpenCode",
        exeName: "OpenCode.exe",
        category: "agent",
        profileId: "opencode",
        configured: true,
        enabled: true,
        foreground: true,
      }),
    ];
    renderApplications({ rules, runningApps, initialRuleId: "opencode" });

    expect(screen.getByRole("radio", { name: "Running" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    expect(screen.queryByText("Select an app")).not.toBeInTheDocument();
    expect(await screen.findByRole("switch", { name: "Show on Discord" })).toBeInTheDocument();
    expect(screen.getByLabelText("Display name")).toHaveValue("OpenCode");
  });

  it("opens the inspector directly for an unconfigured running app deep link", async () => {
    const pending = makeRule({
      id: "new:exe:applemusic.exe",
      displayName: "Apple Music",
      category: "other",
      key: "exe:applemusic.exe",
      exeName: "AppleMusic.exe",
      exeNames: ["AppleMusic.exe"],
      source: "universal",
      enabled: false,
    });
    const runningApps: UiRunningApp[] = [
      makeRunningApp({
        key: "exe:applemusic.exe",
        displayName: "Apple Music",
        exeName: "AppleMusic.exe",
        category: "other",
        profileId: null,
      }),
    ];
    renderApplications({
      rules: [],
      runningApps,
      initialRuleId: pending.id,
      initialTab: "running",
      initialPendingRule: pending,
    });

    expect(screen.getByRole("radio", { name: "Running" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    expect(listedNames()).toContain("Apple Music");
    expect(screen.queryByText("Select an app")).not.toBeInTheDocument();
    expect(await screen.findByRole("switch", { name: "Show on Discord" })).toBeInTheDocument();
    expect(screen.getByLabelText("Display name")).toHaveValue("Apple Music");
  });

  it("hides the Smart Auto status chip in manual mode and labels unconfigured apps", async () => {
    const user = userEvent.setup();
    renderApplications({ settings: { autoShowMode: "manual" } });
    await user.click(screen.getByRole("radio", { name: "Installed" }));
    expect(screen.queryByRole("button", { name: /Hidden by Smart Auto/ })).not.toBeInTheDocument();
    const zenRow = listPane().getByText("Zen Browser").closest("li") as HTMLElement;
    expect(within(zenRow).getByText("Not shown")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Not configured 4$/ })).toBeInTheDocument();
  });

  it("matches a built-in on Installed by exe and toggles it instead of creating a duplicate (P0 #3)", async () => {
    const user = userEvent.setup();
    const rules = [
      makeRule({
        id: "gimp",
        displayName: "GIMP",
        category: "creative",
        key: "exe:gimp.exe",
        exeNames: [],
        exeName: "",
        enabled: false,
        shownStatus: "off",
      }),
    ];
    const catalog = [
      makeCatalogEntry("exe:gimp-3.0.exe#gimp-project", "GIMP 3", "GIMP-3.0.exe", "other", "GIMP Project"),
    ];
    const { props } = renderApplications({ rules, catalog, initialTab: "installed" });

    const row = listPane().getByText("GIMP").closest("li") as HTMLElement;
    const toggle = within(row).getByRole("switch", { name: "Show on Discord: GIMP" });
    expect(toggle).toHaveAttribute("aria-checked", "false");
    await user.click(toggle);
    expect(props.onToggleEnabled).toHaveBeenCalledWith("gimp", true);
    expect(props.onAddAppRule).not.toHaveBeenCalled();
    expect(props.onSaveNewRule).not.toHaveBeenCalled();

    await user.click(within(row).getByRole("button", { name: "Customize" }));
    expect(props.onAddAppRule).not.toHaveBeenCalled();
    expect(screen.getByLabelText("Display name")).toHaveValue("GIMP");
  });

  it("populates Installed category counts and Smart Auto status from overrides (P1 #17a)", async () => {
    const catalog: UiCatalogEntry[] = [
      makeCatalogEntry("exe:code.exe#microsoft", "Visual Studio Code", "Code.exe", "other", "Microsoft"),
      makeCatalogEntry("exe:figma.exe#figma", "Figma", "Figma.exe", "other", "Figma"),
      makeCatalogEntry("exe:zen.exe#mozilla", "Zen Browser", "zen.exe", "other", "Mozilla"),
      makeCatalogEntry("exe:chrome.exe#google", "Google Chrome", "chrome.exe", "other", "Google"),
      makeCatalogEntry("exe:obs64.exe#obs", "OBS Studio", "obs64.exe", "other", "OBS Project"),
    ];
    renderApplications({
      rules: [],
      catalog,
      initialTab: "installed",
      settings: {
        autoShowMode: "smart",
        autoShowOverrides: {
          "exe:zen.exe#mozilla": "allow",
          "exe:figma.exe#figma": "mute",
        },
      },
    });

    // Category chips resolve real categories, not the catalog's "other".
    expect(screen.getByRole("button", { name: /^Development 1$/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Creative 1$/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Browsers 2$/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Other 1$/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Hidden by Smart Auto 1$/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Active 1$/ })).toBeInTheDocument();

    const zenRow = listPane().getByText("Zen Browser").closest("li") as HTMLElement;
    expect(within(zenRow).getByText("Auto when open")).toBeInTheDocument();
    expect(within(zenRow).getByRole("switch", { name: "Show on Discord: Zen Browser" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    const figmaRow = listPane().getByText("Figma").closest("li") as HTMLElement;
    expect(within(figmaRow).getByText("Muted")).toBeInTheDocument();
    expect(within(figmaRow).getByRole("switch", { name: "Show on Discord: Figma" })).toHaveAttribute(
      "aria-checked",
      "false",
    );
    const chromeRow = listPane().getByText("Google Chrome").closest("li") as HTMLElement;
    expect(within(chromeRow).getByText("Hidden by Smart Auto")).toBeInTheDocument();
    const codeRow = listPane().getByText("Visual Studio Code").closest("li") as HTMLElement;
    expect(within(codeRow).getByText("Auto when open")).toBeInTheDocument();
  });

  it("disables the Display name for built-ins with helper text (P1 #16)", async () => {
    renderApplications({ initialRuleId: "opencode" });
    const name = await screen.findByLabelText("Display name");
    expect(name).toHaveValue("OpenCode");
    expect(name).toBeDisabled();
    expect(screen.getByText("Built-in app names can't be changed.")).toBeInTheDocument();
  });

  it("accepts Selection priority up to 1000 (P1 #16)", async () => {
    const user = userEvent.setup();
    const { props } = renderApplications({ initialRuleId: "opencode" });
    await screen.findByLabelText("Display name");
    await user.click(screen.getByText("Advanced & technical details"));
    const priority = screen.getByLabelText("Selection priority");
    expect(priority).toHaveAttribute("min", "0");
    expect(priority).toHaveAttribute("max", "1000");
    fireEvent.change(priority, { target: { value: "1000" } });
    fireEvent.blur(priority);
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(props.onSaveRule).toHaveBeenCalledWith(expect.objectContaining({ id: "opencode", priority: 1000 }));
  });

  it("resyncs the draft on Reset defaults (P1 #16)", async () => {
    const user = userEvent.setup();
    const rules = [
      makeRule({
        id: "opencode",
        displayName: "OpenCode",
        category: "agent",
        details: "Original details",
        enabled: true,
      }),
    ];
    const { props } = renderApplications({ rules, initialRuleId: "opencode" });
    const details = await screen.findByLabelText("Activity details");
    fireEvent.change(details, { target: { value: "Edited details" } });
    expect(screen.getByText("Unsaved changes")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Reset defaults" }));
    expect(props.onResetRule).toHaveBeenCalledWith("opencode");
    expect(details).toHaveValue("Original details");
    expect(screen.queryByText("Unsaved changes")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Save changes" })).toBeDisabled();
  });

  it("resyncs trimmed fields after saving and when the saved rule arrives (P1 #16)", async () => {
    const user = userEvent.setup();
    const rules = [
      makeRule({
        id: "opencode",
        displayName: "OpenCode",
        category: "agent",
        details: "",
        state: "",
        enabled: true,
      }),
    ];
    const view = renderApplications({ rules, initialRuleId: "opencode" });
    const details = await screen.findByLabelText("Activity details");
    const state = screen.getByLabelText("Activity state (optional)");
    fireEvent.change(details, { target: { value: "  Trimmed details  " } });
    fireEvent.change(state, { target: { value: "  Trimmed state  " } });
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(view.props.onSaveRule).toHaveBeenCalled();
    expect(details).toHaveValue("Trimmed details");
    expect(state).toHaveValue("Trimmed state");

    // Backend-canonical rule arrives: draft must be clean, not phantom-dirty.
    const savedRules = [
      { ...rules[0], details: "Trimmed details", state: "Trimmed state" },
    ];
    view.rerender(<ApplicationsView {...view.props} rules={savedRules} />);
    expect(screen.queryByText("Unsaved changes")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Save changes" })).toBeDisabled();
  });

  it("resyncs priority after an external move while clean (P1 #16)", async () => {
    const user = userEvent.setup();
    const rules = [
      makeRule({
        id: "opencode",
        displayName: "OpenCode",
        category: "agent",
        priority: 50,
        enabled: true,
      }),
    ];
    const view = renderApplications({ rules, initialRuleId: "opencode" });
    await screen.findByLabelText("Display name");
    await user.click(screen.getByText("Advanced & technical details"));
    const priority = screen.getByLabelText("Selection priority");
    expect(priority).toHaveValue(50);

    view.rerender(
      <ApplicationsView {...view.props} rules={[{ ...rules[0], priority: 999 }]} />,
    );
    expect(priority).toHaveValue(999);
    expect(screen.queryByText("Unsaved changes")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Save changes" })).toBeDisabled();
  });

  it("guards unsaved edits on new-rule customize and tab switches (P1 #16)", async () => {
    const user = userEvent.setup();
    const rules = [
      makeRule({
        id: "opencode",
        displayName: "OpenCode",
        category: "agent",
        details: "Original",
        enabled: true,
      }),
    ];
    const catalog = [
      makeCatalogEntry("exe:unknowntool.exe#vendor", "Unknown Tool", "unknowntool.exe", "other", "Vendor"),
    ];
    const { props } = renderApplications({
      rules,
      catalog,
      initialRuleId: "opencode",
      initialTab: "installed",
    });
    const details = await screen.findByLabelText("Activity details");
    fireEvent.change(details, { target: { value: "Unsaved edit" } });

    // Internal tab switches keep the draft.
    await user.click(screen.getByRole("radio", { name: "Configured" }));
    await user.click(screen.getByRole("radio", { name: "Installed" }));
    expect(details).toHaveValue("Unsaved edit");

    const row = listPane().getByText("Unknown Tool").closest("li") as HTMLElement;
    await user.click(within(row).getByRole("button", { name: "Customize" }));

    // The new rule is queued, not applied: the guard shows over OpenCode.
    const guard = await screen.findByRole("alertdialog", { name: "Unsaved changes confirmation" });
    expect(screen.getByLabelText("Display name")).toHaveValue("OpenCode");
    expect(details).toHaveValue("Unsaved edit");

    await user.click(within(guard).getByRole("button", { name: "Stay" }));
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    expect(screen.getByLabelText("Display name")).toHaveValue("OpenCode");
    expect(details).toHaveValue("Unsaved edit");

    await user.click(within(row).getByRole("button", { name: "Customize" }));
    const guard2 = await screen.findByRole("alertdialog", { name: "Unsaved changes confirmation" });
    await user.click(within(guard2).getByRole("button", { name: "Discard changes" }));
    expect(props.onAddAppRule).toHaveBeenCalled();
    expect(await screen.findByLabelText("Display name")).toHaveValue("New");
    expect(screen.getByRole("button", { name: "Add application" })).toBeInTheDocument();
  });

  it("withholds raw draft buttons from the preview until sanitized, then shows sanitized buttons", async () => {
    const rules = [
      makeRule({
        id: "opencode",
        displayName: "OpenCode",
        category: "agent",
        buttons: [
          { label: "C:\\Users\\me\\secret-plan", url: "https://example.com/secret" },
          { label: "Docs", url: "https://example.com/docs" },
        ],
      }),
    ];
    renderApplications({ rules });

    const card = document.querySelector<HTMLElement>(".discord-card");
    expect(card).not.toBeNull();
    // Pending: raw draft buttons (label and URL) never reach the preview.
    expect(card!.querySelector(".discord-buttons")).toBeNull();
    expect(card!.textContent).not.toContain("secret-plan");
    expect(card!.querySelector('[title="https://example.com/secret"]')).toBeNull();

    // Ready: the sanitizer received the raw buttons and the preview shows
    // only its sanitized return values.
    await waitFor(() => {
      expect(within(card!).getByText("[path hidden]")).toBeInTheDocument();
    });
    expect(within(card!).getByText("Docs")).toBeInTheDocument();
    expect(card!.textContent).not.toContain("secret-plan");
    expect(card!.querySelector('[title="https://example.com/docs"]')).not.toBeNull();
    expect(sanitizeActivityPreview).toHaveBeenCalledWith(
      expect.objectContaining({
        buttons: [
          { label: "C:\\Users\\me\\secret-plan", url: "https://example.com/secret" },
          { label: "Docs", url: "https://example.com/docs" },
        ],
      }),
    );
  });

  it("withholds raw draft buttons when sanitization errors", async () => {
    sanitizeActivityPreview.mockRejectedValueOnce(new Error("sanitizer unavailable"));
    const rules = [
      makeRule({
        id: "opencode",
        displayName: "OpenCode",
        category: "agent",
        buttons: [{ label: "C:\\Users\\me\\secret-plan", url: "https://example.com/secret" }],
      }),
    ];
    renderApplications({ rules });

    expect(await screen.findByText(/Draft preview unavailable/)).toBeInTheDocument();
    const card = document.querySelector<HTMLElement>(".discord-card")!;
    expect(card.querySelector(".discord-buttons")).toBeNull();
    expect(card.textContent).not.toContain("secret-plan");
    expect(card.querySelector('[title="https://example.com/secret"]')).toBeNull();
  });

  it("closes the inspector drawer on widen across 1080px and keeps the desktop inspector", () => {
    let narrow = true;
    const listeners = new Map<string, Set<(event: { matches: boolean }) => void>>();
    const matchesFor = (query: string) => (query.includes("1079") ? narrow : false);
    window.matchMedia = ((query: string) => {
      if (!listeners.has(query)) listeners.set(query, new Set());
      const set = listeners.get(query)!;
      return {
        get matches() {
          return matchesFor(query);
        },
        media: query,
        onchange: null,
        addEventListener: (_type: string, cb: (event: { matches: boolean }) => void) => set.add(cb),
        removeEventListener: (_type: string, cb: (event: { matches: boolean }) => void) => set.delete(cb),
        addListener: (cb: (event: { matches: boolean }) => void) => set.add(cb),
        removeListener: (cb: (event: { matches: boolean }) => void) => set.delete(cb),
        dispatchEvent: () => true,
      };
    }) as unknown as typeof window.matchMedia;
    const setNarrow = (next: boolean) => {
      narrow = next;
      for (const [query, set] of listeners) {
        if (query.includes("1079")) set.forEach((cb) => cb({ matches: next }));
      }
    };

    try {
      const rules = [
        makeRule({ id: "opencode", displayName: "OpenCode", category: "agent", running: true }),
      ];
      renderApplications({ rules, initialRuleId: "opencode" });

      // Narrow: the inspector lives in the drawer dialog.
      expect(screen.getByRole("dialog", { name: "Application inspector" })).toBeInTheDocument();
      expect(screen.getByLabelText("Display name")).toHaveValue("OpenCode");

      // Widen across 1080px: drawer closes, desktop inspector takes over.
      act(() => setNarrow(false));
      expect(screen.queryByRole("dialog", { name: "Application inspector" })).not.toBeInTheDocument();
      expect(screen.getByLabelText("Display name")).toHaveValue("OpenCode");
      expect(document.querySelector(".desktop-inspector-pane")).not.toBeNull();

      // Narrowing again must not resurrect the stale drawer state.
      act(() => setNarrow(true));
      expect(screen.queryByRole("dialog", { name: "Application inspector" })).not.toBeInTheDocument();
      expect(screen.getByLabelText("Display name")).toHaveValue("OpenCode");
    } finally {
      Reflect.deleteProperty(window, "matchMedia");
    }
  });
});
