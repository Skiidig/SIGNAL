param(
    [ValidateSet('x64', 'arm64')]
    [string]$Arch
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Resolve-BuildArch {
    param([string]$Requested)
    if ($Requested) { return $Requested }
    switch ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()) {
        'X64' { return 'x64' }
        'Arm64' { return 'arm64' }
        default { throw 'Unsupported host architecture for Windows installer acceptance.' }
    }
}

function Get-ReleaseVersion {
    param([string]$Path)
    $parsedConfig = Get-Content -LiteralPath $Path -Raw | ConvertFrom-Json
    $property = $parsedConfig.PSObject.Properties['version']
    if ($null -eq $property -or $property.Value -isnot [string]) {
        throw "Missing string version in $Path"
    }
    $value = $property.Value
    if ($value -notmatch '^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$') {
        throw "Invalid version '$value' in $Path"
    }
    return $value
}

$Arch = Resolve-BuildArch $Arch
$ExpectedRunnerArch = if ($Arch -eq 'x64') { 'X64' } else { 'ARM64' }
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:RUNNER_OS -ne 'Windows' -or $env:RUNNER_ARCH -ne $ExpectedRunnerArch) {
    throw "Installer acceptance requires a disposable GitHub-hosted Windows $Arch runner."
}

$Repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$Version = Get-ReleaseVersion (Join-Path $Repo 'src-tauri/tauri.conf.json')
$BaselineConfig = Join-Path $Repo 'packaging/upgrade-baseline.json'
$BaselineVersion = Get-ReleaseVersion $BaselineConfig
$Output = Join-Path $Repo 'target/windows-release'
$Installer = Join-Path $Output "assets/SIGNAL_${Version}_${Arch}-setup.exe"
$Baseline = Join-Path $Output "fixtures/SIGNAL_${BaselineVersion}_${Arch}-setup.exe"
$Probe = Join-Path $Output 'fixtures/ci_release_probe.exe'
$RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run'
$RunValueName = 'SIGNAL V2.1 Preview'
$UninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\SIGNAL'
$ConfigPath = Join-Path $env:LOCALAPPDATA 'SIGNAL/profiles/profile-daily/config/config.json'
$InstalledExe = Join-Path $env:LOCALAPPDATA 'SIGNAL/signal.exe'
$Uninstaller = Join-Path $env:LOCALAPPDATA 'SIGNAL/uninstall.exe'

function Assert-That {
    param([bool]$Condition, [string]$Message)
    if (-not $Condition) { throw $Message }
}

function Assert-LiveDiscordBinary {
    param([Parameter(Mandatory)][string]$Exe)
    if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) {
        throw "Live Discord assertion failed: binary not found: $Exe"
    }
    $tag = [guid]::NewGuid().ToString('N').Substring(0, 8)
    $out = Join-Path $env:TEMP "signal-live-gate-$PID-$tag.out.txt"
    $err = Join-Path $env:TEMP "signal-live-gate-$PID-$tag.err.txt"
    try {
        $proc = Start-Process -FilePath $Exe -ArgumentList @('--isolation-report') -Wait -PassThru `
            -NoNewWindow -RedirectStandardOutput $out -RedirectStandardError $err
        if ($proc.ExitCode -ne 0) {
            $stderr = if (Test-Path -LiteralPath $err) { (Get-Content -LiteralPath $err -Raw).Trim() } else { '' }
            throw "Live Discord assertion failed for $Exe (exit $($proc.ExitCode)): $stderr"
        }
        $report = (Get-Content -LiteralPath $out -Raw) | ConvertFrom-Json
        if ($report.live_publication_available -ne $true) {
            throw "Live Discord assertion failed for $Exe : live_publication_available is not true."
        }
        if ($report.capability_transport -cne 'live') {
            throw "Live Discord assertion failed for $Exe : capability_transport is '$($report.capability_transport)', expected 'live'."
        }
        if ("$($report.publication_scope)" -notlike 'Live publication build*') {
            throw "Live Discord assertion failed for $Exe : publication_scope is '$($report.publication_scope)'."
        }
        Write-Host "[ok] live Discord binary verified: $Exe"
    } finally {
        Remove-Item -LiteralPath $out, $err -Force -ErrorAction SilentlyContinue
    }
}

function Get-StartupValue {
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($RunKey)
    if ($null -eq $key) { return }
    try {
        $key.GetValue($RunValueName, $null)
    } finally {
        $key.Dispose()
    }
}

function Wait-For {
    param(
        [scriptblock]$Condition,
        [string]$Message,
        [int]$TimeoutSeconds = 30,
        [scriptblock]$OnTimeout = $null
    )
    $stopwatch = [System.Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        if (& $Condition) { return }
        if ($stopwatch.Elapsed.TotalSeconds -ge $TimeoutSeconds) { break }
        Start-Sleep -Milliseconds 500
    }
    $elapsed = [math]::Round($stopwatch.Elapsed.TotalSeconds, 1)
    if ($null -ne $OnTimeout) {
        try {
            & $OnTimeout $elapsed
        } catch {
            Write-Host "Timeout diagnostic failed: $($_.Exception.Message)"
        }
    }
    throw "$Message (timed out after ${elapsed}s)"
}

function Format-ProcessSummary {
    param($Process)
    $cmd = if ($null -ne $Process.CommandLine) { [string]$Process.CommandLine } else { '<none>' }
    if ($cmd.Length -gt 220) { $cmd = $cmd.Substring(0, 217) + '...' }
    $created = 'unknown'
    if ($null -ne $Process.CreationDate) {
        try {
            $created = ([datetime]$Process.CreationDate).ToUniversalTime().ToString('HH:mm:ss.fffZ')
        } catch {
            $created = [string]$Process.CreationDate
        }
    }
    return "pid=$($Process.ProcessId) ppid=$($Process.ParentProcessId) name=$($Process.Name) started=$created cmd=$cmd"
}

function Get-SignalWebView2Processes {
    param([int]$ParentPid = 0)
    $signalRoot = Join-Path $env:LOCALAPPDATA 'SIGNAL'
    $candidates = @(Get-CimInstance -ClassName Win32_Process -Filter "Name = 'signal.exe' OR Name = 'msedgewebview2.exe'" -ErrorAction SilentlyContinue)
    if ($candidates.Count -eq 0) { return @() }
    $matchedPids = [System.Collections.Generic.HashSet[int]]::new()
    if ($ParentPid -gt 0) { [void]$matchedPids.Add($ParentPid) }
    foreach ($proc in $candidates) {
        $procId = [int]$proc.ProcessId
        if ($proc.Name -ieq 'signal.exe') {
            [void]$matchedPids.Add($procId)
        } elseif ($null -ne $proc.CommandLine -and
            $proc.CommandLine.IndexOf($signalRoot, [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
            [void]$matchedPids.Add($procId)
        }
    }
    $expanded = $true
    while ($expanded) {
        $expanded = $false
        foreach ($proc in $candidates) {
            $procId = [int]$proc.ProcessId
            $parentId = [int]$proc.ParentProcessId
            if (-not $matchedPids.Contains($procId) -and $matchedPids.Contains($parentId)) {
                [void]$matchedPids.Add($procId)
                $expanded = $true
            }
        }
    }
    return @($candidates | Where-Object { $matchedPids.Contains([int]$_.ProcessId) })
}

function Stop-SignalProcesses {
    param([int]$PrimaryPid = 0)
    if ($PrimaryPid -gt 0) {
        Stop-Process -Id $PrimaryPid -Force -ErrorAction SilentlyContinue
    }
    $grace = [System.Diagnostics.Stopwatch]::StartNew()
    while ($grace.Elapsed.TotalSeconds -lt 5) {
        $remaining = @(Get-SignalWebView2Processes -ParentPid $PrimaryPid)
        if ($remaining.Count -eq 0) { return }
        Start-Sleep -Milliseconds 250
    }
    $stragglers = @(Get-SignalWebView2Processes -ParentPid $PrimaryPid)
    if ($stragglers.Count -gt 0) {
        Write-Host "Stopping $($stragglers.Count) lingering SIGNAL/WebView2 process(es) before continuing:"
        foreach ($proc in $stragglers) {
            Write-Host "  $(Format-ProcessSummary $proc)"
            Stop-Process -Id ([int]$proc.ProcessId) -Force -ErrorAction SilentlyContinue
        }
        Wait-For {
            @(Get-SignalWebView2Processes -ParentPid $PrimaryPid).Count -eq 0
        } -Message 'Lingering SIGNAL/WebView2 processes did not exit.' -TimeoutSeconds 15 -OnTimeout {
            param($elapsed)
            Write-Host "Remaining SIGNAL/WebView2 processes after ${elapsed}s:"
            foreach ($proc in @(Get-SignalWebView2Processes -ParentPid $PrimaryPid)) {
                Write-Host "  $(Format-ProcessSummary $proc)"
            }
        }
    }
}

function Write-DirectorySnapshot {
    param([string]$Label, [string]$Path, [int]$Limit = 50)
    if (-not (Test-Path -LiteralPath $Path)) {
        Write-Host "${Label}: absent ($Path)"
        return
    }
    $items = @(Get-ChildItem -LiteralPath $Path -Recurse -Force -ErrorAction SilentlyContinue)
    Write-Host "${Label}: present ($Path, $($items.Count) entries)"
    foreach ($item in @($items | Select-Object -First $Limit)) {
        $kind = if ($item.PSIsContainer) { 'dir ' } else { 'file' }
        Write-Host "  [$kind] $($item.FullName)"
    }
    if ($items.Count -gt $Limit) {
        Write-Host "  ... ($($items.Count - $Limit) more entries omitted)"
    }
}

function Write-StartupDiagnostics {
    param([string]$ProfileRoot, [string]$WebviewDir)
    $versions = [System.Collections.Generic.List[string]]::new()
    foreach ($hiveName in @('HKLM', 'HKCU')) {
        $hive = if ($hiveName -eq 'HKCU') {
            [Microsoft.Win32.RegistryHive]::CurrentUser
        } else {
            [Microsoft.Win32.RegistryHive]::LocalMachine
        }
        foreach ($viewName in @('Registry32', 'Registry64')) {
            $view = [Microsoft.Win32.RegistryView]::$viewName
            $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey($hive, $view)
            try {
                $key = $base.OpenSubKey('Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}')
                if ($null -ne $key) {
                    try {
                        $pv = $key.GetValue('pv', $null)
                        if ($pv) { $versions.Add("$hiveName/$viewName=$pv") }
                    } finally {
                        $key.Dispose()
                    }
                }
            } finally {
                $base.Dispose()
            }
        }
    }
    if ($versions.Count -eq 0) {
        Write-Host 'WebView2 Runtime registry diagnostic: not found.'
    } else {
        Write-Host "WebView2 Runtime registry diagnostic: $($versions -join '; ')"
    }
    $procs = @(Get-CimInstance -ClassName Win32_Process -Filter "Name = 'signal.exe' OR Name = 'msedgewebview2.exe'" -ErrorAction SilentlyContinue)
    Write-Host "Live signal/msedgewebview2 processes before teardown: $($procs.Count)"
    foreach ($proc in $procs) {
        Write-Host "  $(Format-ProcessSummary $proc)"
    }
    Write-DirectorySnapshot -Label 'Profile root snapshot' -Path $ProfileRoot
    Write-DirectorySnapshot -Label 'WebView2 dir snapshot' -Path $WebviewDir
}

function Write-UninstallDiagnostics {
    param([string]$Stage, [double]$ElapsedSeconds)
    $localRoot = Join-Path $env:LOCALAPPDATA 'SIGNAL'
    $roamingRoot = Join-Path $env:APPDATA 'SIGNAL'
    $profilesDir = Join-Path $localRoot 'profiles'
    $startupVal = Get-StartupValue
    Write-Host "Uninstall timeout diagnostics ($Stage, elapsed=${ElapsedSeconds}s):"
    Write-Host "  UninstallKey present: $(Test-Path -LiteralPath $UninstallKey)"
    Write-Host "  InstalledExe present: $(Test-Path -LiteralPath $InstalledExe)"
    Write-Host "  Uninstaller present:  $(Test-Path -LiteralPath $Uninstaller)"
    Write-Host "  ConfigPath present:   $(Test-Path -LiteralPath $ConfigPath)"
    Write-Host "  ProfilesDir present:  $(Test-Path -LiteralPath $profilesDir)"
    Write-Host "  StartupValue present: $([bool]$startupVal)"
    Write-DirectorySnapshot -Label 'LocalAppData SIGNAL snapshot' -Path $localRoot
    Write-DirectorySnapshot -Label 'AppData SIGNAL snapshot' -Path $roamingRoot
    $relevant = @(Get-CimInstance -ClassName Win32_Process -ErrorAction SilentlyContinue | Where-Object {
        ($_.Name -imatch '^(signal|msedgewebview2|uninstall|Au_.*|Un_.*)\.exe$') -or
            ($null -ne $_.ExecutablePath -and (
                $_.ExecutablePath.IndexOf($localRoot, [System.StringComparison]::OrdinalIgnoreCase) -ge 0 -or
                $_.ExecutablePath.IndexOf('~nsu.tmp', [System.StringComparison]::OrdinalIgnoreCase) -ge 0
            ))
    })
    Write-Host "Relevant running processes at uninstall timeout: $($relevant.Count)"
    foreach ($proc in $relevant) {
        Write-Host "  $(Format-ProcessSummary $proc)"
    }
}

function Invoke-Setup {
    param([string]$File, [string[]]$Arguments)
    $child = Start-Process -FilePath $File -ArgumentList $Arguments -WindowStyle Hidden -PassThru
    if (-not $child.WaitForExit(120000)) {
        Stop-Process -Id $child.Id -ErrorAction SilentlyContinue
        throw 'NSIS exceeded the runner time limit.'
    }
    Assert-That ($child.ExitCode -eq 0) "NSIS returned exit code $($child.ExitCode)."
}

function Assert-Installed {
    param([string]$Version)
    $entry = Get-ItemProperty -LiteralPath $UninstallKey
    Assert-That ($entry.DisplayVersion -eq $Version) 'Unexpected installer registry version.'
    Assert-That ($entry.InstallLocation.Trim('"') -eq (Split-Path -Parent $InstalledExe)) 'Wrong per-user installation directory.'
    Assert-That ((Get-FileHash -LiteralPath $InstalledExe).Hash -eq
        (Get-FileHash -LiteralPath "$Output/portable/signal.exe").Hash) 'Installed executable differs from the build.'
    foreach ($notice in Get-ChildItem -LiteralPath "$Output/portable/notices" -File) {
        $installed = Join-Path (Split-Path -Parent $InstalledExe) "notices/$($notice.Name)"
        Assert-That ((Get-FileHash -LiteralPath $installed).Hash -eq
            (Get-FileHash -LiteralPath $notice.FullName).Hash) "Installed notice differs: $($notice.Name)"
    }
}

function Invoke-Probe {
    param([string]$Operation)
    & $Probe $Operation
    if ($LASTEXITCODE) { throw "Native acceptance probe failed: $Operation" }
}

function Write-WebView2OverrideDiagnostics {
    $entries = [System.Collections.Generic.List[string]]::new()
    foreach ($scope in @('Process', 'User', 'Machine')) {
        $variables = [Environment]::GetEnvironmentVariables($scope)
        foreach ($name in @($variables.Keys | Where-Object { $_ -imatch '^WEBVIEW2' } | Sort-Object)) {
            $value = [string]$variables[$name]
            if ($value.Length -gt 160) { $value = $value.Substring(0, 157) + '...' }
            $entries.Add("$scope/$name=$value")
        }
    }
    foreach ($hiveName in @('HKCU', 'HKLM')) {
        $hive = if ($hiveName -eq 'HKCU') {
            [Microsoft.Win32.RegistryHive]::CurrentUser
        } else {
            [Microsoft.Win32.RegistryHive]::LocalMachine
        }
        foreach ($viewName in @('Registry32', 'Registry64')) {
            $view = [Microsoft.Win32.RegistryView]::$viewName
            $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey($hive, $view)
            try {
                foreach ($policy in @('UserDataFolder', 'BrowserExecutableFolder', 'AdditionalBrowserArguments', 'ChannelSearchKind', 'ReleaseChannels')) {
                    $key = $base.OpenSubKey("Software\Policies\Microsoft\Edge\WebView2\$policy")
                    if ($null -ne $key) {
                        try {
                            $names = @($key.GetValueNames() | Sort-Object)
                            if ($names.Count -gt 0) {
                                $entries.Add("$hiveName/$viewName/$policy=[$($names -join ',')]")
                            }
                        } finally {
                            $key.Dispose()
                        }
                    }
                }
            } finally {
                $base.Dispose()
            }
        }
    }
    if ($entries.Count -eq 0) {
        Write-Host 'WebView2 override diagnostic: none (env and policy registry).'
    } else {
        Write-Host "WebView2 override diagnostic: $($entries -join '; ')"
    }
}

function Clear-WebView2PolicyOverrides {
    $checkedNames = @('com.signal', 'com.signal.v21.preview', 'signal.exe', 'signal', '*')
    foreach ($hiveName in @('HKCU', 'HKLM')) {
        $hive = if ($hiveName -eq 'HKCU') {
            [Microsoft.Win32.RegistryHive]::CurrentUser
        } else {
            [Microsoft.Win32.RegistryHive]::LocalMachine
        }
        foreach ($viewName in @('Registry32', 'Registry64')) {
            $view = [Microsoft.Win32.RegistryView]::$viewName
            $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey($hive, $view)
            try {
                foreach ($policy in @('UserDataFolder', 'BrowserExecutableFolder', 'AdditionalBrowserArguments', 'ChannelSearchKind', 'ReleaseChannels')) {
                    $key = $base.OpenSubKey("Software\Policies\Microsoft\Edge\WebView2\$policy", $true)
                    if ($null -eq $key) { continue }
                    try {
                        foreach ($valueName in @($key.GetValueNames())) {
                            if ($checkedNames -contains $valueName) {
                                $key.DeleteValue($valueName, $false)
                                Write-Host "Removed runner WebView2 policy override: $hiveName/$viewName/$policy/$valueName"
                            }
                        }
                    } finally {
                        $key.Dispose()
                    }
                }
            } finally {
                $base.Dispose()
            }
        }
    }
}

function Assert-AppStarts {
    $profileRoot = Join-Path $env:LOCALAPPDATA 'SIGNAL/profiles/profile-daily'
    $webviewDir = Join-Path $profileRoot 'webview'
    $log = Join-Path $profileRoot 'logs/signal.log'
    Write-WebView2OverrideDiagnostics
    Clear-WebView2PolicyOverrides

    $psi = [System.Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = $InstalledExe
    $psi.WorkingDirectory = Split-Path -Parent $InstalledExe
    $psi.UseShellExecute = $false
    $psi.WindowStyle = [System.Diagnostics.ProcessWindowStyle]::Hidden
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    foreach ($name in @($psi.Environment.Keys)) {
        if ($name -imatch '^WEBVIEW2') {
            [void]$psi.Environment.Remove($name)
        }
    }
    $remaining = @($psi.Environment.Keys | Where-Object { $_ -imatch '^WEBVIEW2' })
    Write-Host "Child WebView2 environment entries: $($remaining.Count)"

    $app = [System.Diagnostics.Process]::new()
    $started = $false
    $failed = $false
    $stdoutTask = $null
    $stderrTask = $null
    try {
        $app.StartInfo = $psi
        if (-not $app.Start()) { throw 'The installed application did not start.' }
        $started = $true
        $stdoutTask = $app.StandardOutput.ReadToEndAsync()
        $stderrTask = $app.StandardError.ReadToEndAsync()
        Wait-For {
            if ($app.HasExited) {
                throw "SIGNAL exited early with code $($app.ExitCode) before creating the WebView2 profile."
            }
            (Test-Path -LiteralPath (Join-Path $webviewDir 'EBWebView')) -and
                (Test-Path -LiteralPath $log) -and
                (Select-String -LiteralPath $log -SimpleMatch 'SIGNAL starting' -Quiet)
        } -Message 'The installed application did not start with WebView2 on the runner.' -TimeoutSeconds 90
    } catch {
        $failed = $true
        Write-StartupDiagnostics -ProfileRoot $profileRoot -WebviewDir $webviewDir
        if ($started -and -not $app.HasExited) {
            Write-Host "SIGNAL stayed alive in runner session $($app.SessionId)."
            Stop-Process -Id $app.Id -Force -ErrorAction SilentlyContinue
            if (-not $app.WaitForExit(10000)) { Write-Host 'Runner app process did not stop.' }
        } elseif ($started) {
            Write-Host "SIGNAL exited with code $($app.ExitCode)."
        } else {
            Write-Host 'SIGNAL process did not start.'
        }
        Write-Host "WebView2 profile created: $(Test-Path -LiteralPath (Join-Path $webviewDir 'EBWebView'))"
        if ($null -ne $stdoutTask) {
            try {
                if ($stdoutTask.Wait(2000)) {
                    $stdout = $stdoutTask.GetAwaiter().GetResult()
                    if ($stdout) { Write-Host 'signal.exe stdout:'; $stdout.TrimEnd().Split("`n") | ForEach-Object { Write-Host $_ } }
                } else {
                    Write-Host 'stdout capture timed out while waiting for stream close.'
                }
            } catch { Write-Host "stdout capture failed: $($_.Exception.Message)" }
        }
        if ($null -ne $stderrTask) {
            try {
                if ($stderrTask.Wait(2000)) {
                    $stderr = $stderrTask.GetAwaiter().GetResult()
                    if ($stderr) { Write-Host 'signal.exe stderr:'; $stderr.TrimEnd().Split("`n") | ForEach-Object { Write-Host $_ } }
                } else {
                    Write-Host 'stderr capture timed out while waiting for stream close.'
                }
            } catch { Write-Host "stderr capture failed: $($_.Exception.Message)" }
        }
        if (Test-Path -LiteralPath $log) {
            Write-Host 'signal.log tail:'
            Get-Content -LiteralPath $log -Tail 20 | ForEach-Object { Write-Host $_ }
        }
        throw
    } finally {
        if ($started) {
            $primaryPid = $app.Id
            if (-not $app.HasExited) {
                Stop-Process -Id $primaryPid -Force -ErrorAction SilentlyContinue
                [void]$app.WaitForExit(10000)
            }
            $app.Dispose()
            if ($failed) {
                try {
                    Stop-SignalProcesses -PrimaryPid $primaryPid
                } catch {
                    Write-Host "Post-failure WebView2 teardown warning: $($_.Exception.Message)"
                }
            } else {
                Stop-SignalProcesses -PrimaryPid $primaryPid
            }
        }
    }
}

function Set-UpgradeFixture {
    Invoke-Probe seed
    $null = New-ItemProperty -LiteralPath "HKCU:\$RunKey" -Name $RunValueName -PropertyType String -Value ('"{0}" --profile daily' -f $InstalledExe) -Force
}

Assert-That ((Get-Process -Id $PID).SessionId -gt 0) 'The runner has no interactive desktop session for WebView2.'
Assert-That (-not (Test-Path -LiteralPath $UninstallKey) -and -not (Test-Path -LiteralPath $ConfigPath) -and
    -not (Test-Path -LiteralPath $InstalledExe) -and -not (Get-StartupValue)) 'The runner is not clean.'
Assert-That (-not (Get-Process -Name signal,Discord -ErrorAction SilentlyContinue)) 'An unrelated app is running on the runner.'

Invoke-Setup $Installer @('/S')
Assert-Installed $Version
Assert-LiveDiscordBinary -Exe $InstalledExe
Assert-That (-not (Get-StartupValue)) 'Clean setup registered startup without consent.'
Write-Host 'Passed: clean per-user installation, installed notice hashes, and no unsolicited startup registration.'
Assert-AppStarts
Invoke-Probe enable
try {
    Assert-That ((Get-StartupValue) -eq ('"{0}" --profile daily' -f $Probe)) 'The native startup code did not register its executable.'
} finally {
    Invoke-Probe disable
    Assert-That (-not (Get-StartupValue)) 'Disabling startup left the registry value.'
}
Write-Host 'Passed: installed application launch and programmatic startup registration and removal through the production Windows code.'

Set-UpgradeFixture
Stop-SignalProcesses
Invoke-Setup $Uninstaller @('/S')
Wait-For {
    -not (Test-Path -LiteralPath $UninstallKey) -and
        -not (Test-Path -LiteralPath $InstalledExe) -and
        -not (Test-Path -LiteralPath $Uninstaller) -and
        -not (Get-StartupValue)
} -Message 'Normal uninstall did not remove SIGNAL.' -TimeoutSeconds 90 -OnTimeout {
    param($elapsed)
    Write-UninstallDiagnostics -Stage 'default uninstall' -ElapsedSeconds $elapsed
}
Assert-That (-not (Get-StartupValue)) 'Normal uninstall left a startup value.'
Invoke-Probe verify
Write-Host 'Passed: default uninstall retained configuration and removed startup registration.'

Invoke-Setup $Baseline @('/S')
Assert-Installed $BaselineVersion
Set-UpgradeFixture
$savedHash = (Get-FileHash -LiteralPath $ConfigPath).Hash
$savedStartup = Get-StartupValue
Assert-That ($savedStartup -eq ('"{0}" --profile daily' -f $InstalledExe)) 'Upgrade baseline lacks startup registration.'

Invoke-Setup $Installer @('/S')
Assert-Installed $Version
Assert-LiveDiscordBinary -Exe $InstalledExe
Assert-That ((Get-FileHash -LiteralPath $ConfigPath).Hash -eq $savedHash) 'Upgrade changed the configuration file.'
Assert-That ((Get-StartupValue) -eq $savedStartup) 'Upgrade changed the startup registry value.'
Invoke-Probe verify
Write-Host "Passed: synthetic $BaselineVersion to $Version upgrade preserved configuration and startup registration."

Stop-SignalProcesses
Invoke-Setup $Uninstaller @('/S', '/DELETEAPPDATA')
Wait-For {
    -not (Test-Path -LiteralPath $UninstallKey) -and
        -not (Test-Path -LiteralPath $InstalledExe) -and
        -not (Test-Path -LiteralPath $Uninstaller) -and
        -not (Test-Path -LiteralPath $ConfigPath) -and
        -not (Test-Path -LiteralPath (Join-Path $env:LOCALAPPDATA 'SIGNAL/profiles'))
} -Message 'Explicit data removal did not complete.' -TimeoutSeconds 90 -OnTimeout {
    param($elapsed)
    Write-UninstallDiagnostics -Stage 'explicit uninstall' -ElapsedSeconds $elapsed
}
Assert-That (-not (Get-StartupValue)) 'Explicit uninstall left a startup value.'
Assert-That (-not (Test-Path -LiteralPath (Join-Path (Split-Path -Parent $InstalledExe) 'notices'))) 'Uninstall left license files.'
Write-Host 'Passed: explicit uninstall removed configuration, application files, notices, and startup registration.'
Write-Host 'Scope: silent installer, launch smoke check, and native registry and config operations; no interactive app or installer UI or actual sign-in cycle.'
