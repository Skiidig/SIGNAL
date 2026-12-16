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
Invoke-Checked node @($Cli, 'build', '--ci', '--target', $Target, '--no-bundle', '--', '--locked')
Invoke-Checked cargo @('build', '--locked', '--release', '-p', 'signal', '--target', $Target,
    '--features', 'tauri/custom-protocol', '--example', 'ci_release_probe')
Copy-Item -LiteralPath "$BinaryDir/examples/ci_release_probe.exe" -Destination "$Output/fixtures/"
Copy-Item -LiteralPath "$BinaryDir/signal.exe" -Destination "$Output/portable/signal.exe"
Copy-Item -LiteralPath $Notices -Destination "$Output/portable/notices" -Recurse

$bundleArgs = @($Cli, 'bundle', '--ci', '--target', $Target, '--bundles', 'nsis',
    '--no-sign', '--no-binary-patching', '--config', $Config)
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
