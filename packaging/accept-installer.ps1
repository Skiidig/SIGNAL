$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:RUNNER_OS -ne 'Windows' -or $env:RUNNER_ARCH -ne 'X64') {
    throw 'Installer acceptance requires a disposable GitHub-hosted Windows x64 runner.'
}

$Repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$Output = Join-Path $Repo 'target/windows-release'
$Installer = Join-Path $Output 'assets/SIGNAL_2.1.0_x64-setup.exe'
$Baseline = Join-Path $Output 'fixtures/SIGNAL_0.9.0_x64-setup.exe'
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

function Assert-AppStarts {
    $webviewVars = @(
        'WEBVIEW2_USER_DATA_FOLDER',
        'WEBVIEW2_BROWSER_EXECUTABLE_FOLDER',
        'WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER',
        'WEBVIEW2_CHANNEL_SEARCH_KIND',
        'WEBVIEW2_RELEASE_CHANNELS',
        'WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'
    )
    $savedEnv = @{}
    $startupError = Join-Path $env:RUNNER_TEMP ("signal-stderr-" + [Guid]::NewGuid().ToString('N') + ".txt")
    $profileRoot = Join-Path $env:LOCALAPPDATA 'SIGNAL/profiles/profile-daily'
    $webviewDir = Join-Path $profileRoot 'webview'
    $log = Join-Path $profileRoot 'logs/signal.log'
    try {
        foreach ($name in $webviewVars) {
            $savedEnv[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
            [Environment]::SetEnvironmentVariable($name, $null, 'Process')
        }
        $app = Start-Process -FilePath $InstalledExe -WorkingDirectory (Split-Path -Parent $InstalledExe) -PassThru -WindowStyle Hidden -RedirectStandardError $startupError
    } finally {
        foreach ($name in $webviewVars) {
            [Environment]::SetEnvironmentVariable($name, $savedEnv[$name], 'Process')
        }
    }
    try {
        Wait-For {
            -not $app.HasExited -and (Test-Path -LiteralPath (Join-Path $webviewDir 'EBWebView')) -and
                (Test-Path -LiteralPath $log) -and
                (Select-String -LiteralPath $log -SimpleMatch 'SIGNAL starting' -Quiet)
        } 'The installed application did not start with WebView2 on the runner.'
    } catch {
        if ($app.HasExited) { Write-Host "SIGNAL exited with code $($app.ExitCode)." }
        else { Write-Host "SIGNAL stayed alive in runner session $($app.SessionId)." }
        Write-Host "WebView2 profile created: $(Test-Path -LiteralPath (Join-Path $webviewDir 'EBWebView'))"
        Get-Content -LiteralPath $startupError -ErrorAction SilentlyContinue | Select-Object -Last 12 | Write-Host
        if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log -Tail 10 | Write-Host }
        throw
    } finally {
        if (-not $app.HasExited) {
            Stop-Process -Id $app.Id -ErrorAction SilentlyContinue
            if (-not $app.WaitForExit(10000)) { throw 'Runner app process did not stop.' }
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
Assert-Installed '2.1.0'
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
Assert-Installed '0.9.0'
Set-UpgradeFixture
$savedHash = (Get-FileHash -LiteralPath $ConfigPath).Hash
$savedStartup = Get-StartupValue
Assert-That ($savedStartup -eq ('"{0}" --profile daily' -f $InstalledExe)) 'Upgrade baseline lacks startup registration.'

Invoke-Setup $Installer @('/S')
Assert-Installed '2.1.0'
Assert-That ((Get-FileHash -LiteralPath $ConfigPath).Hash -eq $savedHash) 'Upgrade changed the configuration file.'
Assert-That ((Get-StartupValue) -eq $savedStartup) 'Upgrade changed the startup registry value.'
Invoke-Probe verify
Write-Host 'Passed: synthetic 0.9.0 to 2.1.0 upgrade preserved configuration and startup registration.'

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
