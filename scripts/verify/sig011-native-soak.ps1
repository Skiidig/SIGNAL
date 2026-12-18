param(
    [string]$Exe = "",
    [int]$VisibleSoakSeconds = 45,
    [int]$HiddenSoakSeconds = 20,
    [string]$ScreenshotDir = "",
    [string]$ArtworkSourceDir = "",
    [string]$OmitArtworkProfile = "",
    [string]$SummaryPath = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)

if (-not $Exe) {
    $candidates = @(
        (Join-Path $root "src-tauri\target\release\signal.exe"),
        (Join-Path $root "target\release\signal.exe")
    )
    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate) {
            $Exe = $candidate
            break
        }
    }
    if (-not $Exe) {
        $Exe = $candidates[0]
    }
}

if (-not (Test-Path -LiteralPath $Exe)) {
    throw "SIGNAL executable not found: $Exe"
}
if (Get-Process -Name signal -ErrorAction SilentlyContinue) {
    throw "An existing SIGNAL instance is already running; SIG-011 native soak cannot run in isolation"
}

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Sig011Win32 {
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

function Get-FreePort {
    $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $port = $listener.LocalEndpoint.Port
    $listener.Stop()
    return $port
}

function Get-AmWinRpSnapshot {
    $procs = Get-Process -Name @("AMWin-RP*", "AMWin-RichPresence*") -ErrorAction SilentlyContinue | Sort-Object Id -Unique
    return @($procs | ForEach-Object {
        $startStr = $null
        try { $startStr = $_.StartTime.ToUniversalTime().ToString("o") } catch {}
        [ordered]@{
            pid = $_.Id
            name = $_.ProcessName
            startTime = $startStr
        }
    })
}

function Get-OwnedDescendantProcesses([int]$RootPid) {
    $all = Get-CimInstance Win32_Process -ErrorAction SilentlyContinue
    $childrenByParent = @{}
    foreach ($item in $all) {
        $ppid = [int]$item.ParentProcessId
        if (-not $childrenByParent.ContainsKey($ppid)) {
            $childrenByParent[$ppid] = [Collections.Generic.List[object]]::new()
        }
        $childrenByParent[$ppid].Add($item)
    }

    $queue = [Collections.Generic.Queue[int]]::new()
    $visited = [Collections.Generic.HashSet[int]]::new()
    $descendantPids = [Collections.Generic.List[int]]::new()
    $queue.Enqueue($RootPid)
    $null = $visited.Add($RootPid)

    while ($queue.Count -gt 0) {
        $current = $queue.Dequeue()
        if ($childrenByParent.ContainsKey($current)) {
            foreach ($child in $childrenByParent[$current]) {
                $cid = [int]$child.ProcessId
                if ($visited.Add($cid)) {
                    $queue.Enqueue($cid)
                    $descendantPids.Add($cid)
                }
            }
        }
    }

    $procs = @()
    foreach ($dpid in $descendantPids) {
        $p = Get-Process -Id $dpid -ErrorAction SilentlyContinue
        if ($p) { $procs += $p }
    }
    return $procs
}

function Get-SoakSample([int]$RootPid, [hashtable]$PrevState) {
    $now = [DateTime]::UtcNow
    $main = Get-Process -Id $RootPid -ErrorAction Stop
    $mainCpu = $main.TotalProcessorTime.TotalSeconds
    $mainCpuDelta = if ($PrevState.ContainsKey("mainCpu")) {
        [math]::Max(0, $mainCpu - $PrevState.mainCpu)
    } else { 0.0 }

    $descendants = @(Get-OwnedDescendantProcesses $RootPid)
    $wvProcs = @($descendants | Where-Object { $_.ProcessName -ieq "msedgewebview2" })
    $wvPrivateBytes = 0L
    $wvWorkingSetBytes = 0L
    $wvCpuMap = @{}
    $wvCpuDelta = 0.0

    foreach ($wp in $wvProcs) {
        try {
            $wvPrivateBytes += $wp.PrivateMemorySize64
            $wvWorkingSetBytes += $wp.WorkingSet64
            $cpu = $wp.TotalProcessorTime.TotalSeconds
            $wvCpuMap[$wp.Id] = $cpu
            if ($PrevState.ContainsKey("wvCpuMap") -and $PrevState.wvCpuMap.ContainsKey($wp.Id)) {
                $wvCpuDelta += [math]::Max(0, $cpu - $PrevState.wvCpuMap[$wp.Id])
            }
        } catch {
            # Child process may exit between enumeration and property read.
        }
    }

    $treeProcs = @($main) + $descendants
    $treePrivateBytes = 0L
    $treeWorkingSetBytes = 0L
    $treeCpuMap = @{}
    $treeCpuDelta = 0.0

    foreach ($tp in $treeProcs) {
        try {
            $treePrivateBytes += $tp.PrivateMemorySize64
            $treeWorkingSetBytes += $tp.WorkingSet64
            $cpu = $tp.TotalProcessorTime.TotalSeconds
            $treeCpuMap[$tp.Id] = $cpu
            if ($PrevState.ContainsKey("treeCpuMap") -and $PrevState.treeCpuMap.ContainsKey($tp.Id)) {
                $treeCpuDelta += [math]::Max(0, $cpu - $PrevState.treeCpuMap[$tp.Id])
            }
        } catch {
            # Child process may exit between enumeration and property read.
        }
    }

    $elapsedSeconds = if ($PrevState.ContainsKey("timestamp")) {
        ($now - $PrevState.timestamp).TotalSeconds
    } else { 0.0 }

    $PrevState.timestamp = $now
    $PrevState.mainCpu = $mainCpu
    $PrevState.wvCpuMap = $wvCpuMap
    $PrevState.treeCpuMap = $treeCpuMap

    return [ordered]@{
        timestamp = $now.ToString("o")
        elapsedSincePrevSec = [math]::Round($elapsedSeconds, 3)
        rust = [ordered]@{
            pid = $RootPid
            cpuTotalSec = [math]::Round($mainCpu, 4)
            cpuDeltaSec = [math]::Round($mainCpuDelta, 4)
            privateMemoryMB = [math]::Round($main.PrivateMemorySize64 / 1MB, 2)
            workingSetMB = [math]::Round($main.WorkingSet64 / 1MB, 2)
            threads = $main.Threads.Count
            handles = $main.HandleCount
        }
        webview2 = [ordered]@{
            processCount = $wvProcs.Count
            cpuDeltaSec = [math]::Round($wvCpuDelta, 4)
            privateMemoryMB = [math]::Round($wvPrivateBytes / 1MB, 2)
            workingSetMB = [math]::Round($wvWorkingSetBytes / 1MB, 2)
        }
        processTree = [ordered]@{
            processCount = $treeProcs.Count
            cpuDeltaSec = [math]::Round($treeCpuDelta, 4)
            privateMemoryMB = [math]::Round($treePrivateBytes / 1MB, 2)
            workingSetMB = [math]::Round($treeWorkingSetBytes / 1MB, 2)
        }
    }
}

function Invoke-SoakPhase([int]$RootPid, [int]$DurationSeconds, [string]$PhaseName) {
    $samples = [Collections.Generic.List[object]]::new()
    $prevState = @{}
    $samples.Add((Get-SoakSample $RootPid $prevState))

    $sampleIntervalMs = if ($DurationSeconds -le 90) { 5000 } else { 10000 }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.Elapsed.TotalSeconds -lt $DurationSeconds) {
        $remainingMs = [int][math]::Max(0, ($DurationSeconds - $sw.Elapsed.TotalSeconds) * 1000)
        $sleepMs = [math]::Min($sampleIntervalMs, $remainingMs)
        if ($sleepMs -gt 0) {
            Start-Sleep -Milliseconds $sleepMs
        }
        $proc = Get-Process -Id $RootPid -ErrorAction SilentlyContinue
        if (-not $proc -or $proc.HasExited) {
            throw "SIGNAL process (PID $RootPid) exited unexpectedly during $PhaseName soak"
        }
        $samples.Add((Get-SoakSample $RootPid $prevState))
    }

    $rustPriv = @($samples | ForEach-Object { $_.rust.privateMemoryMB })
    $wvPriv = @($samples | ForEach-Object { $_.webview2.privateMemoryMB })
    $treePriv = @($samples | ForEach-Object { $_.processTree.privateMemoryMB })
    $treeWs = @($samples | ForEach-Object { $_.processTree.workingSetMB })
    $rustCpuTotal = ($samples[-1].rust.cpuTotalSec - $samples[0].rust.cpuTotalSec)
    $wvCpuSum = ($samples | Select-Object -Skip 1 | ForEach-Object { $_.webview2.cpuDeltaSec } | Measure-Object -Sum).Sum
    if ($null -eq $wvCpuSum) { $wvCpuSum = 0.0 }
    $treeCpuSum = ($samples | Select-Object -Skip 1 | ForEach-Object { $_.processTree.cpuDeltaSec } | Measure-Object -Sum).Sum
    if ($null -eq $treeCpuSum) { $treeCpuSum = 0.0 }
    $totalElapsed = ([DateTime]::Parse($samples[-1].timestamp) - [DateTime]::Parse($samples[0].timestamp)).TotalSeconds
    if ($totalElapsed -le 0) { $totalElapsed = 1.0 }

    return [ordered]@{
        phase = $PhaseName
        durationSeconds = $DurationSeconds
        sampleIntervalSec = [math]::Round($sampleIntervalMs / 1000, 1)
        sampleCount = $samples.Count
        summary = [ordered]@{
            rustAvgCpuPct = [math]::Round(($rustCpuTotal / $totalElapsed) * 100, 3)
            rustPrivateMemoryStartMB = $rustPriv[0]
            rustPrivateMemoryEndMB = $rustPriv[-1]
            rustPrivateMemoryMaxMB = ($rustPriv | Measure-Object -Maximum).Maximum
            rustThreadsMax = ($samples | ForEach-Object { $_.rust.threads } | Measure-Object -Maximum).Maximum
            rustHandlesMax = ($samples | ForEach-Object { $_.rust.handles } | Measure-Object -Maximum).Maximum
            webview2AvgCpuPct = [math]::Round(($wvCpuSum / $totalElapsed) * 100, 3)
            webview2PrivateMemoryStartMB = $wvPriv[0]
            webview2PrivateMemoryEndMB = $wvPriv[-1]
            webview2PrivateMemoryMaxMB = ($wvPriv | Measure-Object -Maximum).Maximum
            webview2ProcessCountMax = ($samples | ForEach-Object { $_.webview2.processCount } | Measure-Object -Maximum).Maximum
            processTreeAvgCpuPct = [math]::Round(($treeCpuSum / $totalElapsed) * 100, 3)
            processTreePrivateMemoryStartMB = $treePriv[0]
            processTreePrivateMemoryEndMB = $treePriv[-1]
            processTreePrivateMemoryMaxMB = ($treePriv | Measure-Object -Maximum).Maximum
            processTreeWorkingSetStartMB = $treeWs[0]
            processTreeWorkingSetEndMB = $treeWs[-1]
            processTreeWorkingSetMaxMB = ($treeWs | Measure-Object -Maximum).Maximum
            processTreeProcessCountMax = ($samples | ForEach-Object { $_.processTree.processCount } | Measure-Object -Maximum).Maximum
        }
        samples = $samples
    }
}

$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$runtimeDir = Join-Path $root (".sig011/runtime-" + $stamp)
$roaming = Join-Path $runtimeDir "roaming"
$local = Join-Path $runtimeDir "local"
$webviewDir = Join-Path $runtimeDir "webview"
$null = New-Item -ItemType Directory -Path (Join-Path $roaming "SIGNAL"), $local, $webviewDir -Force

if (-not $ScreenshotDir) {
    $ScreenshotDir = Join-Path $root "docs/verification/sig-010-evidence/native-webview"
}
$testResultsDir = Join-Path $root "test-results"
$null = New-Item -ItemType Directory -Path $ScreenshotDir, $testResultsDir -Force
$inspectMetricsPath = Join-Path $runtimeDir "inspect-metrics.json"
$resolvedSummaryPath = if ($SummaryPath) {
    if ([System.IO.Path]::IsPathRooted($SummaryPath)) { $SummaryPath } else { Join-Path $root $SummaryPath }
} else {
    Join-Path $testResultsDir "sig011-native-summary.json"
}
$summaryParent = Split-Path -Parent $resolvedSummaryPath
if ($summaryParent) {
    $null = New-Item -ItemType Directory -Path $summaryParent -Force
}

$artworkCopiedCount = 0
if ($ArtworkSourceDir) {
    if (-not (Test-Path -LiteralPath $ArtworkSourceDir)) {
        throw "ArtworkSourceDir not found: $ArtworkSourceDir"
    }
    $artworkDest = Join-Path $local "SIGNAL\artwork"
    $null = New-Item -ItemType Directory -Path $artworkDest -Force
    $omitFileName = if ($OmitArtworkProfile) { "$OmitArtworkProfile.png" } else { "" }
    foreach ($png in Get-ChildItem -LiteralPath $ArtworkSourceDir -Filter "*.png" -File) {
        if ($omitFileName -and $png.Name -ieq $omitFileName) {
            continue
        }
        Copy-Item -LiteralPath $png.FullName -Destination (Join-Path $artworkDest $png.Name) -Force
        $artworkCopiedCount++
    }
}

$config = @{
    discord = @{ mode = "mock"; clearOnExit = $true }
    idle = @{ enabled = $false }
    tray = @{ closeToTray = $true; startMinimized = $false }
    startup = @{ enabled = $false }
}
[System.IO.File]::WriteAllText(
    (Join-Path $roaming "SIGNAL/config.json"),
    ($config | ConvertTo-Json -Depth 8),
    [System.Text.UTF8Encoding]::new($false)
)

$amWinBefore = Get-AmWinRpSnapshot
$port = Get-FreePort

$summary = [ordered]@{
    timestamp = (Get-Date).ToUniversalTime().ToString("o")
    exe = $Exe
    cdpPort = $port
    amWinRpBefore = $amWinBefore
    amWinRpAfter = $null
    amWinRpUntouched = $false
    startupToCdpMs = $null
    startupToWindowMs = $null
    inspect = $null
    visibleSoak = $null
    singleInstance = [ordered]@{
        exitCode = $null
        durationMs = $null
        lingeringCount = $null
        passed = $false
    }
    closeToTray = [ordered]@{
        survived = $false
        windowHidden = $false
    }
    hiddenSoak = $null
    gracefulQuit = [ordered]@{
        exited = $false
        exitCode = $null
        quitMs = $null
        logPresent = $false
        cleanTrue = $false
        monitorJoinedTrue = $false
        engineJoinedTrue = $false
    }
    lingeringSignalProcesses = $null
    passed = $false
    error = $null
}

$process = $null
$savedEnv = @{
    APPDATA = $env:APPDATA
    LOCALAPPDATA = $env:LOCALAPPDATA
    WEBVIEW2_USER_DATA_FOLDER = $env:WEBVIEW2_USER_DATA_FOLDER
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS
}

try {
    $env:APPDATA = $roaming
    $env:LOCALAPPDATA = $local
    $env:WEBVIEW2_USER_DATA_FOLDER = $webviewDir
    $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-address=127.0.0.1 --remote-debugging-port=$port"

    $launchSw = [Diagnostics.Stopwatch]::StartNew()
    $process = Start-Process -FilePath $Exe -PassThru
    $env:APPDATA = $savedEnv.APPDATA
    $env:LOCALAPPDATA = $savedEnv.LOCALAPPDATA
    $env:WEBVIEW2_USER_DATA_FOLDER = $savedEnv.WEBVIEW2_USER_DATA_FOLDER
    $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $savedEnv.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS

    $window = [IntPtr]::Zero
    while ($launchSw.ElapsedMilliseconds -lt 20000) {
        $process.Refresh()
        if ($process.HasExited) { throw "SIGNAL exited during startup (exit code $($process.ExitCode))" }
        $window = [Sig011Win32]::FindDashboard([uint32]$process.Id)
        if ($window -ne [IntPtr]::Zero) {
            $summary.startupToWindowMs = $launchSw.ElapsedMilliseconds
            break
        }
        Start-Sleep -Milliseconds 60
    }
    if ($window -eq [IntPtr]::Zero) { throw "No visible SIGNAL dashboard window within 20s" }

    $cdpReady = $false
    while (-not $cdpReady -and $launchSw.ElapsedMilliseconds -lt 20000) {
        $process.Refresh()
        if ($process.HasExited) { throw "SIGNAL exited while waiting for CDP" }
        try {
            $ver = Invoke-RestMethod -Uri "http://127.0.0.1:$port/json/version" -TimeoutSec 1
            if ($ver.webSocketDebuggerUrl) {
                $cdpReady = $true
                $summary.startupToCdpMs = $launchSw.ElapsedMilliseconds
            }
        } catch {
            Start-Sleep -Milliseconds 80
        }
    }
    if (-not $cdpReady) { throw "Isolated WebView2 CDP endpoint did not become ready within 20s" }

    # Run WebView2 inspection and capture screenshots across all 5 views.
    & node "$PSScriptRoot\sig011-native-inspect.mjs" $port "$ScreenshotDir" "$inspectMetricsPath"
    $inspectCode = $LASTEXITCODE
    if (Test-Path -LiteralPath $inspectMetricsPath) {
        $summary.inspect = Get-Content -LiteralPath $inspectMetricsPath -Raw | ConvertFrom-Json
    }
    if ($inspectCode -ne 0) {
        throw "sig011-native-inspect.mjs failed with exit code $inspectCode"
    }

    # Visible soak.
    $summary.visibleSoak = Invoke-SoakPhase $process.Id $VisibleSoakSeconds "visible"

    # Single-instance check: launch a second instance with the same isolated APPDATA/LOCALAPPDATA.
    $env:APPDATA = $roaming
    $env:LOCALAPPDATA = $local
    $env:WEBVIEW2_USER_DATA_FOLDER = $webviewDir
    $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-address=127.0.0.1 --remote-debugging-port=$port"
    $siSw = [Diagnostics.Stopwatch]::StartNew()
    $second = Start-Process -FilePath $Exe -PassThru
    $env:APPDATA = $savedEnv.APPDATA
    $env:LOCALAPPDATA = $savedEnv.LOCALAPPDATA
    $env:WEBVIEW2_USER_DATA_FOLDER = $savedEnv.WEBVIEW2_USER_DATA_FOLDER
    $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $savedEnv.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS

    $secondExited = $second.WaitForExit(8000)
    $summary.singleInstance.durationMs = $siSw.ElapsedMilliseconds
    if (-not $secondExited) {
        & taskkill.exe /PID $second.Id /T /F 2>&1 | Out-Null
        $second.Dispose()
        throw "Second SIGNAL instance did not exit within 8s (single-instance check failed)"
    }
    $summary.singleInstance.exitCode = $second.ExitCode
    $second.Dispose()

    $runningSignals = @(Get-Process -Name signal -ErrorAction SilentlyContinue)
    $summary.singleInstance.lingeringCount = $runningSignals.Count
    if ($summary.singleInstance.exitCode -ne 0 -or $runningSignals.Count -ne 1 -or $runningSignals[0].Id -ne $process.Id) {
        throw "Single-instance check failed: exitCode=$($summary.singleInstance.exitCode), runningCount=$($runningSignals.Count)"
    }
    $summary.singleInstance.passed = $true

    # Close-to-tray via WM_CLOSE (0x0010).
    if (-not [Sig011Win32]::PostMessageW($window, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)) {
        throw "Failed to post WM_CLOSE to SIGNAL dashboard window"
    }
    Start-Sleep -Milliseconds 750
    $process.Refresh()
    $summary.closeToTray.survived = (-not $process.HasExited)
    $summary.closeToTray.windowHidden = (-not [Sig011Win32]::IsWindowVisible($window))
    if ($process.HasExited) {
        throw "SIGNAL exited on WM_CLOSE instead of closing to tray"
    }
    if (-not $summary.closeToTray.windowHidden) {
        throw "SIGNAL window remained visible after WM_CLOSE with closeToTray=true"
    }

    # Hidden/tray soak.
    $summary.hiddenSoak = Invoke-SoakPhase $process.Id $HiddenSoakSeconds "hidden-tray"

    # Graceful quit via native-quit.mjs (invokes quit_app over Tauri internals).
    $quitSw = [Diagnostics.Stopwatch]::StartNew()
    & node "$PSScriptRoot\native-quit.mjs" $port
    if ($LASTEXITCODE -ne 0) {
        throw "native-quit.mjs failed with exit code $LASTEXITCODE"
    }
    $exited = $process.WaitForExit(8000)
    $summary.gracefulQuit.quitMs = $quitSw.ElapsedMilliseconds
    $summary.gracefulQuit.exited = $exited
    if (-not $exited) {
        throw "SIGNAL did not exit gracefully within 8s"
    }
    $summary.gracefulQuit.exitCode = $process.ExitCode
    if ($process.ExitCode -ne 0) {
        throw "SIGNAL exited with non-zero exit code: $($process.ExitCode)"
    }

    Start-Sleep -Milliseconds 350
    $logFile = Join-Path $local "SIGNAL/logs/signal.log"
    $summary.gracefulQuit.logPresent = Test-Path -LiteralPath $logFile
    if (-not $summary.gracefulQuit.logPresent) {
        throw "Expected log file not found: $logFile"
    }
    $summary.gracefulQuit.cleanTrue = [bool](Select-String -LiteralPath $logFile -Pattern "clean=true" -Quiet)
    $summary.gracefulQuit.monitorJoinedTrue = [bool](Select-String -LiteralPath $logFile -Pattern "monitor_joined=true" -Quiet)
    $summary.gracefulQuit.engineJoinedTrue = [bool](Select-String -LiteralPath $logFile -Pattern "engine_joined=true" -Quiet)

    if (-not ($summary.gracefulQuit.cleanTrue -and $summary.gracefulQuit.monitorJoinedTrue -and $summary.gracefulQuit.engineJoinedTrue)) {
        throw "Shutdown log missing required markers (clean=true, monitor_joined=true, engine_joined=true)"
    }

    $amWinAfter = Get-AmWinRpSnapshot
    $summary.amWinRpAfter = $amWinAfter
    $beforeJson = ($amWinBefore | ConvertTo-Json -Depth 4 -Compress)
    $afterJson = ($amWinAfter | ConvertTo-Json -Depth 4 -Compress)
    $summary.amWinRpUntouched = ($beforeJson -eq $afterJson)
    if (-not $summary.amWinRpUntouched) {
        throw "AMWin-RP state changed during soak: before=$beforeJson after=$afterJson"
    }

    $lingering = @(Get-Process -Name signal -ErrorAction SilentlyContinue)
    $summary.lingeringSignalProcesses = $lingering.Count
    if ($lingering.Count -ne 0) {
        throw "Lingering signal.exe processes detected after quit: $($lingering.Count)"
    }

    $summary.passed = $true
} catch {
    $summary.error = $_.Exception.Message
    throw
} finally {
    $env:APPDATA = $savedEnv.APPDATA
    $env:LOCALAPPDATA = $savedEnv.LOCALAPPDATA
    $env:WEBVIEW2_USER_DATA_FOLDER = $savedEnv.WEBVIEW2_USER_DATA_FOLDER
    $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $savedEnv.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS

    if ($process) {
        try {
            $process.Refresh()
            if (-not $process.HasExited) {
                & taskkill.exe /PID $process.Id /T /F 2>&1 | Out-Null
                $null = $process.WaitForExit(5000)
            }
        } catch {}
        $process.Dispose()
    }

    if (-not $summary.amWinRpAfter) {
        $summary.amWinRpAfter = Get-AmWinRpSnapshot
    }
    $beforeJson = ($amWinBefore | ConvertTo-Json -Depth 4 -Compress)
    $afterJson = ($summary.amWinRpAfter | ConvertTo-Json -Depth 4 -Compress)
    $summary.amWinRpUntouched = ($beforeJson -eq $afterJson)
    if ($null -eq $summary.lingeringSignalProcesses) {
        $summary.lingeringSignalProcesses = @(Get-Process -Name signal -ErrorAction SilentlyContinue).Count
    }

    $summary | ConvertTo-Json -Depth 16 | Set-Content -LiteralPath $resolvedSummaryPath -Encoding UTF8

    Start-Sleep -Milliseconds 300
    if (Test-Path -LiteralPath $runtimeDir) {
        Remove-Item -LiteralPath $runtimeDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Write-Output "SIG011_SUMMARY=$resolvedSummaryPath"
