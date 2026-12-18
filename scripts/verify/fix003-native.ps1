param(
    [ValidateSet("clear-resume", "clear-active", "pause-disk", "all")]
    [string]$Scenario = "all",
    [string]$Exe = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if (-not $Exe) {
    $Exe = Join-Path $root "target/sigfix003/x86_64-pc-windows-msvc/release/signal.exe"
}
if (-not (Test-Path -LiteralPath $Exe)) {
    throw "Candidate executable not found: $Exe"
}
if (Get-Process -Name signal -ErrorAction SilentlyContinue) {
    throw "An existing SIGNAL instance is running; SIG-FIX-003 native checks cannot be isolated"
}

$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$evidence = Join-Path $root (".sigfix003/runtime-" + $stamp)
$null = New-Item -ItemType Directory -Path $evidence -Force

function Get-FreePort {
    $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $port = $listener.LocalEndpoint.Port
    $listener.Stop()
    return $port
}

function Wait-Cdp([int]$Port, $Process) {
    $deadline = (Get-Date).AddSeconds(20)
    while ((Get-Date) -lt $deadline) {
        $Process.Refresh()
        if ($Process.HasExited) { throw "SIGNAL exited during startup" }
        try {
            $version = Invoke-RestMethod -Uri "http://127.0.0.1:$Port/json/version" -TimeoutSec 1
            if ($version.webSocketDebuggerUrl) { return }
        } catch {
            Start-Sleep -Milliseconds 80
        }
    }
    throw "Isolated WebView2 endpoint did not start"
}

function Start-Signal([string]$Directory, [string]$SeedConfig = "") {
    $roaming = Join-Path $Directory "roaming"
    $local = Join-Path $Directory "local"
    $null = New-Item -ItemType Directory -Path (Join-Path $roaming "SIGNAL"), $local -Force
    $configFile = Join-Path $roaming "SIGNAL/config.json"
    if (-not (Test-Path -LiteralPath $configFile) -and $SeedConfig -and (Test-Path -LiteralPath $SeedConfig)) {
        Copy-Item -LiteralPath $SeedConfig -Destination $configFile -Force
    }
    if (-not (Test-Path -LiteralPath $configFile)) {
        $config = @{
            discord = @{ mode = "mock"; clearOnExit = $true }
            idle = @{ enabled = $false }
            selection = @{ mode = "pinned"; pinnedProfileId = "audit-fixture" }
            privacy = @{ showAppNames = $false; showModelNames = $false; showReasoning = $false; showTaskState = $false }
            tray = @{ closeToTray = $false; startMinimized = $false }
            startup = @{ enabled = $false }
            customProfiles = @(@{
                id = "audit-fixture"
                displayName = "Audit local app"
                processNames = @("signal.exe")
                details = "{model}"
                activityLabel = "Audit activity"
            })
        }
        [System.IO.File]::WriteAllText(
            $configFile,
            ($config | ConvertTo-Json -Depth 8 -Compress),
            [System.Text.UTF8Encoding]::new($false)
        )
    }

    $port = Get-FreePort
    $saved = @{
        APPDATA = $env:APPDATA
        LOCALAPPDATA = $env:LOCALAPPDATA
        WEBVIEW2_USER_DATA_FOLDER = $env:WEBVIEW2_USER_DATA_FOLDER
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS
    }
    $env:APPDATA = $roaming
    $env:LOCALAPPDATA = $local
    $env:WEBVIEW2_USER_DATA_FOLDER = (Join-Path $Directory "webview")
    $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-address=127.0.0.1 --remote-debugging-port=$port"
    try {
        $process = Start-Process -FilePath $Exe -PassThru -WindowStyle Hidden
    } finally {
        $env:APPDATA = $saved.APPDATA
        $env:LOCALAPPDATA = $saved.LOCALAPPDATA
        $env:WEBVIEW2_USER_DATA_FOLDER = $saved.WEBVIEW2_USER_DATA_FOLDER
        $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $saved.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS
    }
    Wait-Cdp $port $process
    return @{ Process = $process; Port = $port; Directory = $Directory }
}

function Stop-Signal($Launch) {
    if (-not $Launch.Process.HasExited) {
        & cmd.exe /d /c "node `"$PSScriptRoot\native-quit.mjs`" $($Launch.Port)" 2>&1 | Out-Null
        if (-not $Launch.Process.WaitForExit(8000)) {
            & taskkill.exe /PID $Launch.Process.Id /T /F 2>&1 | Out-Null
            $null = $Launch.Process.WaitForExit(5000)
        }
    }
    $Launch.Process.Dispose()
}

function Invoke-Check([string]$Name, [string]$CheckScenario) {
    $directory = Join-Path $evidence $Name
    $null = New-Item -ItemType Directory -Path $directory -Force
    $launch = Start-Signal $directory
    try {
        $output = & cmd.exe /d /c "node `"$PSScriptRoot\fix003-native.mjs`" $($launch.Port) $CheckScenario `"$directory`" 2>&1"
        $code = $LASTEXITCODE
        $output | Set-Content -LiteralPath (Join-Path $directory "checks.txt")
        $launch.Process.Refresh()
        $result = [ordered]@{
            name = $Name
            scenario = $CheckScenario
            exit = $code
            pid = $launch.Process.Id
            output = ($output | Select-Object -Last 1)
        }
        $result | ConvertTo-Json -Depth 8 -Compress | Tee-Object -FilePath (Join-Path $evidence "result.jsonl") -Append
        if ($code -ne 0) { throw "Native check failed: $Name (see $($directory)\checks.txt)" }
    } finally {
        Stop-Signal $launch
    }
}

$requested = if ($Scenario -eq "all") { @("clear-resume", "clear-active", "pause-disk") } else { @($Scenario) }
foreach ($name in $requested) {
    Invoke-Check $name $name
}

if ($requested -contains "pause-disk") {
    # Restart the same isolated profile and verify the persisted pause survives.
    $directory = Join-Path $evidence "restart-check"
    $null = New-Item -ItemType Directory -Path $directory -Force
    $seed = Join-Path $evidence "pause-disk/roaming/SIGNAL/config.json"
    $launch = Start-Signal $directory $seed
    try {
        $output = & cmd.exe /d /c "node `"$PSScriptRoot\fix003-native.mjs`" $($launch.Port) restart-check `"$directory`" 2>&1"
        $code = $LASTEXITCODE
        $output | Set-Content -LiteralPath (Join-Path $directory "checks.txt")
        $result = [ordered]@{
            name = "restart-check"
            scenario = "restart-check"
            exit = $code
            pid = $launch.Process.Id
            output = ($output | Select-Object -Last 1)
        }
        $result | ConvertTo-Json -Depth 8 -Compress | Tee-Object -FilePath (Join-Path $evidence "result.jsonl") -Append
        if ($code -ne 0) { throw "Native restart check failed (see $($directory)\checks.txt)" }
    } finally {
        Stop-Signal $launch
    }
}

Write-Output "EVIDENCE=$evidence"
