$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:RUNNER_OS -ne 'Windows' -or $env:RUNNER_ARCH -ne 'X64') {
    throw 'Installer acceptance requires a disposable GitHub-hosted Windows x64 runner.'
}

$Repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$Output = Join-Path $Repo 'target/windows-release'
$Installer = Join-Path $Output 'assets/SIGNAL_1.0.0_x64-setup.exe'
$Baseline = Join-Path $Output 'fixtures/SIGNAL_0.9.0_x64-setup.exe'
$RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run'
$UninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\SIGNAL'
$ConfigPath = Join-Path $env:APPDATA 'SIGNAL/config.json'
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
        $key.GetValue('SIGNAL', $null)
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

function Invoke-App {
    param([int]$Port, [string]$Operation)
    $result = & node (Join-Path $PSScriptRoot 'runner-app.mjs') $Port $Operation
    if ($LASTEXITCODE) { throw "Installed application operation failed: $Operation" }
    $result | ConvertFrom-Json
}

function Test-App {
    param([scriptblock]$Check)
    $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $Port = $listener.LocalEndpoint.Port
    $listener.Stop()
    $previous = $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS
    $previousData = $env:WEBVIEW2_USER_DATA_FOLDER
    $profile = Join-Path $env:RUNNER_TEMP ("signal-webview-" + [Guid]::NewGuid().ToString('N'))
    $startupError = "$profile-stderr.txt"
    try {
        $env:WEBVIEW2_USER_DATA_FOLDER = $profile
        $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-address=127.0.0.1 --remote-debugging-port=$Port --disable-gpu"
        $app = Start-Process -FilePath $InstalledExe -WorkingDirectory (Split-Path -Parent $InstalledExe) -PassThru -WindowStyle Hidden -RedirectStandardError $startupError
    } finally {
        $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $previous
        $env:WEBVIEW2_USER_DATA_FOLDER = $previousData
    }
    try {
        & $Check $Port
        $null = Invoke-App $Port quit
        Assert-That ($app.WaitForExit(15000)) 'SIGNAL did not quit on the runner.'
        Assert-That ($app.ExitCode -eq 0) 'SIGNAL quit with an error.'
    } catch {
        if ($app.HasExited) { Write-Host "SIGNAL exited with code $($app.ExitCode)." }
        else { Write-Host "SIGNAL stayed alive in runner session $($app.SessionId)." }
        Write-Host "WebView2 profile created: $(Test-Path -LiteralPath $profile)"
        Get-Content -LiteralPath $startupError -ErrorAction SilentlyContinue | Select-Object -Last 12 | Write-Host
        $log = Join-Path $env:LOCALAPPDATA 'SIGNAL/logs/signal.log'
        if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log -Tail 10 | Write-Host }
        throw
    } finally {
        if (-not $app.HasExited) { Stop-Process -Id $app.Id -ErrorAction SilentlyContinue }
    }
}

Assert-That ((Get-Process -Id $PID).SessionId -gt 0) 'The runner has no interactive desktop session for WebView2.'
Assert-That (-not (Test-Path -LiteralPath $UninstallKey) -and -not (Test-Path -LiteralPath $ConfigPath) -and
    -not (Test-Path -LiteralPath $InstalledExe) -and -not (Get-StartupValue)) 'The runner is not clean.'
Assert-That (-not (Get-Process -Name signal,Discord -ErrorAction SilentlyContinue)) 'An unrelated app is running on the runner.'

Invoke-Setup $Installer @('/S')
Assert-Installed '1.0.0'
Assert-That (-not (Get-StartupValue)) 'Clean setup registered startup without consent.'
Write-Host 'Passed: clean per-user installation, installed notice hashes, and no unsolicited startup registration.'
Test-App {
    param($Port)
    $state = Invoke-App $Port defaults
    Assert-That ($state.mode -eq 'mock' -and -not $state.startup) 'Unexpected first-launch defaults.'
    $null = Invoke-App $Port configure
    Assert-That ((Get-StartupValue) -eq ('"{0}"' -f $InstalledExe)) 'Startup did not register the installed binary.'
    $null = Invoke-App $Port disable
    Assert-That (-not (Get-StartupValue)) 'Disabling startup left the registry value.'
    $null = Invoke-App $Port enable
    Assert-That ((Get-StartupValue) -eq ('"{0}"' -f $InstalledExe)) 'Re-enabling startup did not restore the registry value.'
}
Write-Host 'Passed: installed application launch, explicit startup registration, and removal when disabled.'

Invoke-Setup $Uninstaller @('/S')
Wait-For { -not (Test-Path -LiteralPath $UninstallKey) -and -not (Test-Path -LiteralPath $InstalledExe) } 'Normal uninstall did not remove SIGNAL.'
Assert-That (-not (Get-StartupValue)) 'Normal uninstall left a startup value.'
$settings = Get-Content -LiteralPath $ConfigPath -Raw | ConvertFrom-Json
Assert-That ($settings.selection.switchDebounceMs -eq 2345) 'Normal uninstall did not retain configuration.'
Write-Host 'Passed: default uninstall retained configuration and removed startup registration.'

Invoke-Setup $Baseline @('/S')
Assert-Installed '0.9.0'
Test-App {
    param($Port)
    $null = Invoke-App $Port disable
    $null = Invoke-App $Port configure
}
$savedHash = (Get-FileHash -LiteralPath $ConfigPath).Hash
$savedStartup = Get-StartupValue
Assert-That ($savedStartup -eq ('"{0}"' -f $InstalledExe)) 'Upgrade baseline lacks startup registration.'

Invoke-Setup $Installer @('/S')
Assert-Installed '1.0.0'
Assert-That ((Get-FileHash -LiteralPath $ConfigPath).Hash -eq $savedHash) 'Upgrade changed the configuration file.'
Assert-That ((Get-StartupValue) -eq $savedStartup) 'Upgrade changed the startup registry value.'
Test-App {
    param($Port)
    $state = Invoke-App $Port persisted
    Assert-That ($state.mode -eq 'mock' -and $state.startup -and $state.debounce -eq 2345) 'SIGNAL did not reload the saved configuration.'
}
Write-Host 'Passed: synthetic 0.9.0 to 1.0.0 upgrade preserved configuration and startup registration.'

Invoke-Setup $Uninstaller @('/S', '/DELETEAPPDATA')
Wait-For {
    -not (Test-Path -LiteralPath $UninstallKey) -and -not (Test-Path -LiteralPath $InstalledExe) -and
        -not (Test-Path -LiteralPath $ConfigPath)
} 'Explicit data removal did not complete.'
Assert-That (-not (Get-StartupValue)) 'Explicit uninstall left a startup value.'
Assert-That (-not (Test-Path -LiteralPath (Join-Path (Split-Path -Parent $InstalledExe) 'notices'))) 'Uninstall left license files.'
Write-Host 'Passed: explicit uninstall removed configuration, application files, notices, and startup registration.'
Write-Host 'Scope: silent operation and registry state on an isolated Windows runner; no actual sign-in cycle or interactive installer screens.'
