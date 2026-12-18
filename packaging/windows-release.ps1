param(
    [ValidateSet('x64', 'arm64')]
    [string]$Arch
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Invoke-Checked {
    param([string]$Command, [string[]]$Arguments)
    & $Command @Arguments
    if ($LASTEXITCODE) { throw "$Command exited with code $LASTEXITCODE" }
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

function Resolve-BuildArch {
    param([string]$Requested)
    if ($Requested) { return $Requested }
    switch ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()) {
        'X64' { return 'x64' }
        'Arm64' { return 'arm64' }
        default { throw 'Unsupported host architecture for Windows release builds.' }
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
$Target = switch ($Arch) {
    'x64' { 'x86_64-pc-windows-msvc' }
    'arm64' { 'aarch64-pc-windows-msvc' }
}
$Repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location -LiteralPath $Repo
$Output = Join-Path $Repo 'target/windows-release'
$Notices = Join-Path $Repo 'src-tauri/release-notices'
$Config = Join-Path $Repo 'src-tauri/tauri.release.conf.json'
$BaselineConfig = Join-Path $Repo 'packaging/upgrade-baseline.json'
$Version = Get-ReleaseVersion (Join-Path $Repo 'src-tauri/tauri.conf.json')
$BaselineVersion = Get-ReleaseVersion $BaselineConfig
$BinaryDir = Join-Path $Repo "target/$Target/release"
$InstallerDir = Join-Path $BinaryDir 'bundle/nsis'
$Installer = "SIGNAL_${Version}_${Arch}-setup.exe"
$BaselineInstaller = "SIGNAL_${BaselineVersion}_${Arch}-setup.exe"
$Portable = "SIGNAL_${Version}_${Arch}-portable.zip"
$Cli = 'node_modules/@tauri-apps/cli/tauri.js'

if (Test-Path -LiteralPath $Output) { throw 'Use a fresh output directory for each release build.' }
$null = New-Item -ItemType Directory -Path "$Output/assets", "$Output/portable", "$Output/fixtures"
$env:CARGO_ENCODED_RUSTFLAGS = @(
    "--remap-path-prefix=$Repo=/build/signal"
    "--remap-path-prefix=$env:USERPROFILE=/build/user"
) -join [char]31
$env:CARGO_TARGET_DIR = Join-Path $Repo 'target'

Invoke-Checked node @('packaging/release-notices.mjs', '--target', $Target)
Invoke-Checked node @($Cli, 'build', '--ci', '--target', $Target, '--no-bundle', '--features', 'live-discord', '--', '--locked')
Invoke-Checked cargo @('build', '--locked', '--release', '-p', 'signal', '--target', $Target,
    '--features', 'tauri/custom-protocol,live-discord', '--example', 'ci_release_probe')
Copy-Item -LiteralPath "$BinaryDir/examples/ci_release_probe.exe" -Destination "$Output/fixtures/"
Copy-Item -LiteralPath "$BinaryDir/signal.exe" -Destination "$Output/portable/signal.exe"
Assert-LiveDiscordBinary -Exe "$Output/portable/signal.exe"
Copy-Item -LiteralPath $Notices -Destination "$Output/portable/notices" -Recurse

$bundleArgs = @($Cli, 'bundle', '--ci', '--target', $Target, '--bundles', 'nsis',
    '--features', 'live-discord', '--no-sign', '--no-binary-patching', '--config', $Config)
Invoke-Checked node $bundleArgs
Copy-Item -LiteralPath "$InstallerDir/$Installer" -Destination "$Output/assets/$Installer"

# Use the exact same app binary with earlier installer metadata. This is a
# synthetic upgrade baseline because there is no previously published build.
Invoke-Checked node ($bundleArgs + @('--config', $BaselineConfig))
Copy-Item -LiteralPath "$InstallerDir/$BaselineInstaller" -Destination "$Output/fixtures/"
Compress-Archive -Path "$Output/portable/*" -DestinationPath "$Output/assets/$Portable"

Expand-Archive -LiteralPath "$Output/assets/$Portable" -DestinationPath "$Output/portable-check"
$expected = @(Get-ChildItem -LiteralPath "$Output/portable" -Recurse -File)
$expanded = @(Get-ChildItem -LiteralPath "$Output/portable-check" -Recurse -File)
if ($expected.Count -ne $expanded.Count) { throw 'Portable archive entry count differs.' }
foreach ($file in $expected) {
    $relative = [IO.Path]::GetRelativePath("$Output/portable", $file.FullName)
    $copy = Join-Path "$Output/portable-check" $relative
    if ((Get-FileHash -LiteralPath $copy).Hash -ne (Get-FileHash -LiteralPath $file.FullName).Hash) {
        throw "Portable archive entry changed: $relative"
    }
}
foreach ($file in @("$Output/assets/$Installer", "$Output/portable/signal.exe")) {
    if ((Get-AuthenticodeSignature -LiteralPath $file).Status -ne 'NotSigned') {
        throw 'Expected an unsigned artifact.'
    }
}
@($Installer, $Portable) | ForEach-Object {
    "$((Get-FileHash -LiteralPath "$Output/assets/$_").Hash)  $_"
} | Set-Content -LiteralPath "$Output/assets/SHA256SUMS.txt" -Encoding ascii
git rev-parse HEAD | Set-Content -LiteralPath "$Output/SOURCE-COMMIT.txt" -Encoding ascii
if ($LASTEXITCODE -or (git status --porcelain)) { throw 'The release build changed tracked source.' }
