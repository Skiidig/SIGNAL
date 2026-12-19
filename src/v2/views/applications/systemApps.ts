// Recognises operating-system shell helpers and a few applications that are
// never useful as Discord activity (Task Manager, Discord itself). This is a
// generic exe/display-name matcher over discovery data, not a fixture list.
// Matching rows stay reachable in the Running tab as soon as the user searches.

export interface SystemNoiseCandidate {
  displayName: string;
  exeName: string;
  packageFamily?: string | null;
}

const SYSTEM_EXECUTABLES = new Set([
  "taskmgr.exe",
  "amwin-richpresence.exe",
  "discord.exe",
  "discordptb.exe",
  "discordcanary.exe",
  "explorer.exe",
  "systemsettings.exe",
  "searchhost.exe",
  "searchapp.exe",
  "searchui.exe",
  "shellexperiencehost.exe",
  "startmenuexperiencehost.exe",
  "applicationframehost.exe",
  "textinputhost.exe",
  "runtimebroker.exe",
  "dwm.exe",
  "winlogon.exe",
  "csrss.exe",
  "smss.exe",
  "services.exe",
  "lsass.exe",
  "wininit.exe",
  "svchost.exe",
  "fontdrvhost.exe",
  "ctfmon.exe",
  "taskhostw.exe",
  "sihost.exe",
  "dllhost.exe",
  "spoolsv.exe",
  "lockapp.exe",
  "consent.exe",
  "userinit.exe",
  "smartscreen.exe",
  "securityhealthsystray.exe",
  "securityhealthservice.exe",
  "searchindexer.exe",
  "audiodg.exe",
  "widgets.exe",
  "widgetservice.exe",
  "gamebar.exe",
  "gamebarftserver.exe",
  "yourphone.exe",
  "phoneexperiencehost.exe",
  "system.exe",
  "registry",
  "backgroundtaskhost.exe",
  "wudfhost.exe",
  "sppsvc.exe",
  "msmpeng.exe",
  "openwith.exe",
  "shellhost.exe",
  "pickerhost.exe",
  "signal.exe",
  "signal v2 preview.exe",
]);

const SYSTEM_DISPLAY_NAMES = new Set([
  "task manager",
  "amwin-richpresence",
  "amwin richpresence",
  "discord",
  "discord ptb",
  "discord canary",
  "program manager",
  "windows explorer",
  "file explorer",
  "explorer",
  "search",
  "search host",
  "search app",
  "shell experience host",
  "start menu experience host",
  "start",
  "application frame host",
  "text input host",
  "runtime broker",
  "windows input experience",
  "windows widgets",
  "widgets",
  "lock app",
  "windows security notification icon",
  "windows security health service",
  "security health systray",
  "microsoft text input application",
  "system",
  "system idle process",
  "registry",
  "service host",
  "client server runtime process",
]);

const SYSTEM_PACKAGE_PREFIXES = [
  "microsoft.windows.shellexperiencehost_",
  "microsoft.windows.startmenuexperiencehost_",
  "microsoft.windows.search_",
  "microsoft.windows.lockapp_",
  "microsoft.windows.systemsettings_",
  "windows.immersivecontrolpanel_",
  "microsoftwindows.client.cbs_",
  "microsoftwindows.client.webexperience_",
];

function executableName(value: string): string {
  const normalized = value.trim().toLowerCase();
  if (!normalized) return "";
  const base = normalized.split(/[\\/]/).pop() ?? normalized;
  return base.endsWith(".exe") ? base : `${base}.exe`;
}

export function isSystemNoiseApp(app: SystemNoiseCandidate): boolean {
  const rawExe = app.exeName.trim().toLowerCase();
  const exe = executableName(app.exeName);
  if (rawExe && (SYSTEM_EXECUTABLES.has(rawExe) || SYSTEM_EXECUTABLES.has(exe))) {
    return true;
  }

  const name = app.displayName.trim().toLowerCase().replace(/\s+/g, " ");
  if (name && SYSTEM_DISPLAY_NAMES.has(name)) return true;

  const family = app.packageFamily?.trim().toLowerCase() ?? "";
  if (family && SYSTEM_PACKAGE_PREFIXES.some((prefix) => family.startsWith(prefix))) {
    return true;
  }
  return false;
}
