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
    param([scriptblock]$Condition, [string]$Message)
    for ($attempt = 0; $attempt -lt 60; $attempt++) {
        if (& $Condition) { return }
        Start-Sleep -Milliseconds 500
    }
    throw $Message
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
    $stdoutTask = $null
    $stderrTask = $null
    try {
        $app.StartInfo = $psi
        if (-not $app.Start()) { throw 'The installed application did not start.' }
        $started = $true
        $stdoutTask = $app.StandardOutput.ReadToEndAsync()
        $stderrTask = $app.StandardError.ReadToEndAsync()
        Wait-For {
            -not $app.HasExited -and (Test-Path -LiteralPath (Join-Path $webviewDir 'EBWebView')) -and
                (Test-Path -LiteralPath $log) -and
                (Select-String -LiteralPath $log -SimpleMatch 'SIGNAL starting' -Quiet)
        } 'The installed application did not start with WebView2 on the runner.'
    } catch {
        if ($started -and -not $app.HasExited) {
            Write-Host "SIGNAL stayed alive in runner session $($app.SessionId)."
            Stop-Process -Id $app.Id -ErrorAction SilentlyContinue
            if (-not $app.WaitForExit(10000)) { Write-Host 'Runner app process did not stop.' }
        } elseif ($started) {
            Write-Host "SIGNAL exited with code $($app.ExitCode)."
        } else {
            Write-Host 'SIGNAL process did not start.'
        }
        Write-Host "WebView2 profile created: $(Test-Path -LiteralPath (Join-Path $webviewDir 'EBWebView'))"
        if ($null -ne $stdoutTask) {
            try {
                $stdout = $stdoutTask.GetAwaiter().GetResult()
                if ($stdout) { Write-Host 'signal.exe stdout:'; $stdout.TrimEnd().Split("`n") | ForEach-Object { Write-Host $_ } }
            } catch { Write-Host "stdout capture failed: $($_.Exception.Message)" }
        }
        if ($null -ne $stderrTask) {
            try {
                $stderr = $stderrTask.GetAwaiter().GetResult()
                if ($stderr) { Write-Host 'signal.exe stderr:'; $stderr.TrimEnd().Split("`n") | ForEach-Object { Write-Host $_ } }
            } catch { Write-Host "stderr capture failed: $($_.Exception.Message)" }
        }
        if (Test-Path -LiteralPath $log) {
            Write-Host 'signal.log tail:'
            Get-Content -LiteralPath $log -Tail 20 | ForEach-Object { Write-Host $_ }
        }
        throw
    } finally {
        if ($started -and -not $app.HasExited) {
            Stop-Process -Id $app.Id -ErrorAction SilentlyContinue
            [void]$app.WaitForExit(10000)
        }
        if ($started) { $app.Dispose() }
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
Invoke-Setup $Uninstaller @('/S')
Wait-For { -not (Test-Path -LiteralPath $UninstallKey) -and -not (Test-Path -LiteralPath $InstalledExe) } 'Normal uninstall did not remove SIGNAL.'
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
Assert-That ((Get-FileHash -LiteralPath $ConfigPath).Hash -eq $savedHash) 'Upgrade changed the configuration file.'
Assert-That ((Get-StartupValue) -eq $savedStartup) 'Upgrade changed the startup registry value.'
Invoke-Probe verify
Write-Host "Passed: synthetic $BaselineVersion to $Version upgrade preserved configuration and startup registration."

Invoke-Setup $Uninstaller @('/S', '/DELETEAPPDATA')
Wait-For {
    -not (Test-Path -LiteralPath $UninstallKey) -and -not (Test-Path -LiteralPath $InstalledExe) -and
        -not (Test-Path -LiteralPath $ConfigPath) -and
        -not (Test-Path -LiteralPath (Join-Path $env:LOCALAPPDATA 'SIGNAL/profiles'))
} 'Explicit data removal did not complete.'
Assert-That (-not (Get-StartupValue)) 'Explicit uninstall left a startup value.'
Assert-That (-not (Test-Path -LiteralPath (Join-Path (Split-Path -Parent $InstalledExe) 'notices'))) 'Uninstall left license files.'
Write-Host 'Passed: explicit uninstall removed configuration, application files, notices, and startup registration.'
Write-Host 'Scope: silent installer, launch smoke check, and native registry and config operations; no interactive app or installer UI or actual sign-in cycle.'
