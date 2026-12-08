[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet("x64", "arm64")]
    [string]$Arch,

    [string]$Target = "",

    [string]$Makensis = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$nativeRoot = Join-Path $root "native"
$cargoToml = Join-Path $nativeRoot "Cargo.toml"
$installerScript = Join-Path $nativeRoot "windows/installer.nsi"

if ($Target -eq "") {
    $Target = if ($Arch -eq "x64") {
        "x86_64-pc-windows-msvc"
    } else {
        "aarch64-pc-windows-msvc"
    }
}

$versionMatch = [regex]::Match(
    [IO.File]::ReadAllText($cargoToml),
    '(?m)^version = "(?<version>[0-9]+\.[0-9]+\.[0-9]+)"\s*$'
)
if (-not $versionMatch.Success) {
    throw "Could not read the native workspace version from $cargoToml"
}
$version = $versionMatch.Groups["version"].Value

$releaseDir = Join-Path $nativeRoot "target/$Target/release"
$mainExe = Join-Path $releaseDir "7paws.exe"
$settingsExe = Join-Path $releaseDir "7paws-settings.exe"
foreach ($path in @($mainExe, $settingsExe, $installerScript)) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        throw "Required native installer input is missing: $path"
    }
}

function Assert-PeMachine {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Path,
        [Parameter(Mandatory = $true)]
        [UInt16]$Expected
    )

    $bytes = [IO.File]::ReadAllBytes($Path)
    if ($bytes.Length -lt 64) {
        throw "PE file is too small: $Path"
    }
    $peOffset = [BitConverter]::ToInt32($bytes, 0x3C)
    if ($peOffset -lt 0 -or $peOffset + 6 -gt $bytes.Length) {
        throw "PE header is outside the file: $Path"
    }
    $machine = [BitConverter]::ToUInt16($bytes, $peOffset + 4)
    if ($machine -ne $Expected) {
        throw ("Unexpected PE machine 0x{0:X4} in {1}; expected 0x{2:X4}" -f $machine, $Path, $Expected)
    }
}

$expectedMachine = if ($Arch -eq "x64") { 0x8664 } else { 0xAA64 }
Assert-PeMachine -Path $mainExe -Expected $expectedMachine
Assert-PeMachine -Path $settingsExe -Expected $expectedMachine

$stage = Join-Path $nativeRoot "target/native-installer-payload-$Arch"
$outputDir = Join-Path $nativeRoot "target/native-bundle"
New-Item -ItemType Directory -Force -Path $stage, $outputDir | Out-Null

$iconSource = Join-Path $root "src-tauri/icons/icon.ico"
$licenseSource = Join-Path $root "LICENSE"
foreach ($path in @($iconSource, $licenseSource)) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        throw "Required installer support file is missing: $path"
    }
}

Copy-Item -LiteralPath $mainExe -Destination (Join-Path $stage "7paws.exe") -Force
Copy-Item -LiteralPath $settingsExe -Destination (Join-Path $stage "7paws-settings.exe") -Force
Copy-Item -LiteralPath $iconSource -Destination (Join-Path $stage "7paws.ico") -Force
Copy-Item -LiteralPath $licenseSource -Destination (Join-Path $stage "LICENSE") -Force

if ($Makensis -eq "") {
    $command = Get-Command "makensis.exe" -ErrorAction SilentlyContinue
    if ($null -ne $command) {
        $Makensis = $command.Source
    }
}
if ($Makensis -eq "") {
    $candidates = @(
        (Join-Path $env:LOCALAPPDATA "tauri/NSIS/makensis.exe"),
        (Join-Path $env:ProgramFiles "NSIS/makensis.exe"),
        (Join-Path ${env:ProgramFiles(x86)} "NSIS/makensis.exe")
    )
    $Makensis = $candidates |
        Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } |
        Select-Object -First 1
}
if (-not (Test-Path -LiteralPath $Makensis -PathType Leaf)) {
    throw "makensis.exe was not found. Install NSIS or pass -Makensis <path>."
}

$output = Join-Path $outputDir "7paws_${version}_${Arch}-native-setup.exe"
$versionParts = $version.Split(".")
$versionQuad = "$($versionParts[0]).$($versionParts[1]).$($versionParts[2]).0"

$defines = @(
    "/V3",
    "/WX",
    "/INPUTCHARSET",
    "UTF8",
    "/DVERSION=$version",
    "/DVERSION_QUAD=$versionQuad",
    "/DAPP_ARCH=$Arch",
    "/DPACKAGE_DIR=$stage",
    "/DOUTPUT_PATH=$output",
    "/DICON_PATH=$iconSource",
    "/DLICENSE_PATH=$licenseSource"
)

& $Makensis @defines $installerScript
if ($LASTEXITCODE -ne 0) {
    throw "makensis failed with exit code $LASTEXITCODE"
}
if (-not (Test-Path -LiteralPath $output -PathType Leaf)) {
    throw "The native installer was not created: $output"
}

# NSIS itself is a 32-bit executable even when it carries an ARM64 payload.
Assert-PeMachine -Path $output -Expected 0x014C
Write-Host "Native Windows installer: $output"
