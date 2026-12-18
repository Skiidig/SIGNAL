param(
    [ValidateSet("close", "quit", "tray", "persistence", "quit-clearing", "idle")]
    [string]$Scenario = "close",
    [int]$Repeat = 1,
    [string]$Exe = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if (-not $Exe) {
    $Exe = Join-Path $root "target/sigfix002/x86_64-pc-windows-msvc/release/signal.exe"
}
if (-not (Test-Path -LiteralPath $Exe)) {
    throw "Candidate executable not found: $Exe"
}
if (Get-Process -Name signal -ErrorAction SilentlyContinue) {
    throw "An existing SIGNAL instance is running; native lifecycle cannot be isolated"
}

$evidence = Join-Path $root (".sigfix002/runtime-" + (Get-Date -Format "yyyyMMdd-HHmmss"))
$null = New-Item -ItemType Directory -Path $evidence -Force

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class SignalFixWindows {
    private delegate bool WindowCallback(IntPtr window, IntPtr parameter);
    [DllImport("user32.dll")]
    private static extern bool EnumWindows(WindowCallback callback, IntPtr parameter);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetWindowText(IntPtr window, StringBuilder title, int max);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetClassName(IntPtr window, StringBuilder name, int max);
    [DllImport("user32.dll", SetLastError = true)]
    public static extern bool PostMessageW(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll")]
    public static extern bool IsWindowVisible(IntPtr window);
    public static IntPtr FindDashboard(uint pid) {
        IntPtr match = IntPtr.Zero;
        EnumWindows((window, parameter) => {
            uint owner;
            GetWindowThreadProcessId(window, out owner);
            if (owner != pid || !IsWindowVisible(window)) return true;
            StringBuilder title = new StringBuilder(128);
            GetWindowText(window, title, title.Capacity);
            StringBuilder cls = new StringBuilder(128);
            GetClassName(window, cls, cls.Capacity);
            if (title.ToString() != "SIGNAL" || cls.ToString() != "Tauri Window") return true;
            match = window;
            return false;
        }, IntPtr.Zero);
        return match;
    }
}
"@

function Get-OwnedChildren([int]$Parent) {
    $queue = [Collections.Generic.Queue[int]]::new()
    $list = [Collections.Generic.List[int]]::new()
    $queue.Enqueue($Parent)
    while ($queue.Count -gt 0) {
        $current = $queue.Dequeue()
        foreach ($child in (Get-CimInstance Win32_Process -Filter "ParentProcessId=$current" -ErrorAction SilentlyContinue)) {
            $id = [int]$child.ProcessId
            if (!$list.Contains($id) -and $id -ne $Parent) {
                $list.Add($id)
                $queue.Enqueue($id)
            }
        }
    }
    return $list.ToArray()
}

function Invoke-Run([string]$Label, [string]$Mode) {
    $dir = Join-Path $evidence $Label
    $roaming = Join-Path $dir "roaming"
    $local = Join-Path $dir "local"
    $null = New-Item -ItemType Directory -Path (Join-Path $roaming "SIGNAL"), $local -Force
    $closeToTray = $Mode -eq "tray"
    $selectionMode = if ($Mode -eq "idle") { "paused" } else { "pinned" }
    $config = @{
        discord = @{ mode = "mock"; clearOnExit = $true }
        idle = @{ enabled = $false }
        selection = @{ mode = $selectionMode; pinnedProfileId = "audit-fixture" }
        privacy = @{ showAppNames = $false; showModelNames = $false; showReasoning = $false; showTaskState = $false }
        tray = @{ closeToTray = $closeToTray; startMinimized = $false }
        startup = @{ enabled = $false }
        customProfiles = @(@{
            id = "audit-fixture"
            displayName = "Audit local app"
            processNames = @("signal.exe")
            details = "{model}"
            activityLabel = "Audit activity"
        })
    }
    $config | ConvertTo-Json -Depth 8 -Compress | Set-Content -LiteralPath (Join-Path $roaming "SIGNAL/config.json")

    $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $port = $listener.LocalEndpoint.Port
    $listener.Stop()

    $saved = @{
        APPDATA = $env:APPDATA
        LOCALAPPDATA = $env:LOCALAPPDATA
        WEBVIEW2_USER_DATA_FOLDER = $env:WEBVIEW2_USER_DATA_FOLDER
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS
    }
    $env:APPDATA = $roaming
    $env:LOCALAPPDATA = $local
    $env:WEBVIEW2_USER_DATA_FOLDER = (Join-Path $dir "webview")
    $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-address=127.0.0.1 --remote-debugging-port=$port"
    $launch = [Diagnostics.Stopwatch]::StartNew()
    try {
        $process = Start-Process -FilePath $Exe -PassThru -WindowStyle Hidden
    } finally {
        $env:APPDATA = $saved.APPDATA
        $env:LOCALAPPDATA = $saved.LOCALAPPDATA
        $env:WEBVIEW2_USER_DATA_FOLDER = $saved.WEBVIEW2_USER_DATA_FOLDER
        $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $saved.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS
    }

    $result = [ordered]@{
        name = $Label
        scenario = $Mode
        pid = $process.Id
        graceful = $false
        exit = $null
        error = $null
    }
    try {
        $window = [IntPtr]::Zero
        while ($launch.ElapsedMilliseconds -lt 15000) {
            $process.Refresh()
            if ($process.HasExited) { throw "SIGNAL exited during startup" }
            $window = [SignalFixWindows]::FindDashboard([uint32]$process.Id)
            if ($window -ne [IntPtr]::Zero) { break }
            Start-Sleep -Milliseconds 60
        }
        if ($window -eq [IntPtr]::Zero) { throw "No visible SIGNAL dashboard window" }
        $result.windowMs = $launch.ElapsedMilliseconds

        $ready = $false
        while (!$ready -and $launch.ElapsedMilliseconds -lt 15000) {
            try {
                $ready = [bool](Invoke-RestMethod -Uri "http://127.0.0.1:$port/json/version" -TimeoutSec 1).webSocketDebuggerUrl
            } catch {
                Start-Sleep -Milliseconds 60
            }
        }
        if (!$ready) { throw "Isolated WebView2 endpoint did not start" }

        $checksFile = Join-Path $dir "checks.txt"
        & cmd.exe /d /c "node `"$PSScriptRoot\native-checks.mjs`" $port $Mode `"$dir`" > `"$checksFile`" 2>&1"
        $checksCode = $LASTEXITCODE
        $checks = Get-Content -LiteralPath $checksFile -ErrorAction SilentlyContinue
        if ($checksCode -ne 0) { throw "Native checks failed; see checks.txt" }
        $result.checks = ($checks | Select-Object -Last 1) | ConvertFrom-Json
        $result.threadCount = $process.Threads.Count
        $result.handleCount = $process.HandleCount
        $result.childPids = @(Get-OwnedChildren $process.Id)
        $result.windowTitle = "SIGNAL"

        $quit = [Diagnostics.Stopwatch]::StartNew()
        if ($Mode -eq "quit" -or $Mode -eq "quit-clearing" -or $Mode -eq "idle") {
            & cmd.exe /d /c "node `"$PSScriptRoot\native-quit.mjs`" $port"
            if ($LASTEXITCODE -ne 0) { throw "Explicit quit command failed" }
        } elseif ($Mode -eq "tray") {
            if (![SignalFixWindows]::PostMessageW($window, 0x0010, 0, 0)) { throw "Could not post WM_CLOSE" }
            Start-Sleep -Milliseconds 650
            $process.Refresh()
            $visible = [SignalFixWindows]::IsWindowVisible($window)
            $result.traySurvived = !$process.HasExited -and !$visible
            if ($process.HasExited) { throw "Close-to-tray exited SIGNAL" }
            $quit.Restart()
            & cmd.exe /d /c "node `"$PSScriptRoot\native-quit.mjs`" $port"
            if ($LASTEXITCODE -ne 0) { throw "Explicit quit command failed" }
        } elseif ($Mode -eq "persistence") {
            & cmd.exe /d /c "node `"$PSScriptRoot\native-quit.mjs`" $port"
            if ($LASTEXITCODE -ne 0) { throw "Explicit quit command failed" }
        } else {
            if (![SignalFixWindows]::PostMessageW($window, 0x0010, 0, 0)) { throw "Could not post WM_CLOSE" }
        }

        $result.graceful = $process.WaitForExit(8000)
        $result.quitMs = $quit.ElapsedMilliseconds
        if ($result.graceful) { $result.exit = $process.ExitCode }
        else { throw "SIGNAL did not exit within 8 s" }
    } catch {
        $result.error = $_.Exception.Message
    } finally {
        if (!$process.HasExited) {
            & taskkill.exe /PID $process.Id /T /F 2>&1 | Out-Null
            $null = $process.WaitForExit(5000)
            $result.cleanupKill = $true
        }
        Start-Sleep -Milliseconds 350
        $log = Join-Path $local "SIGNAL/logs/signal.log"
        $result.shutdownMarker = (Test-Path -LiteralPath $log) -and [bool](Select-String -LiteralPath $log -Pattern "SIGNAL engine shutting down" -Quiet)
        $result.cleanMarker = (Test-Path -LiteralPath $log) -and [bool](Select-String -LiteralPath $log -Pattern "shutdown result: clean=true" -Quiet)
        $result.incompleteMarker = (Test-Path -LiteralPath $log) -and [bool](Select-String -LiteralPath $log -Pattern "incomplete within the grace period|shutdown result: clean=false" -Quiet)
        $result.signalGone = !(Get-Process -Id $process.Id -ErrorAction SilentlyContinue)
        $result.remainingChildPids = @($result.childPids | Where-Object { $_ -and (Get-Process -Id $_ -ErrorAction SilentlyContinue) })
        if (Test-Path -LiteralPath $log) {
            Copy-Item -LiteralPath $log -Destination (Join-Path $dir "signal.log") -Force
        }
        $result | ConvertTo-Json -Depth 12 -Compress | Tee-Object -FilePath (Join-Path $evidence "result.jsonl") -Append
        if ($result.error) { Write-Output ("ERROR: " + $result.error) }
        $process.Dispose()
    }
}

for ($index = 1; $index -le $Repeat; $index++) {
    $suffix = if ($Repeat -gt 1) { "-$index" } else { "" }
    Invoke-Run "$Scenario$suffix" $Scenario
}

Write-Output "EVIDENCE=$evidence"
