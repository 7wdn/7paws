[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Installer,

    [Parameter(Mandatory = $true)]
    [string]$Version,

    [ValidateSet("x64", "arm64")]
    [string]$Arch = "x64",

    [switch]$SkipShortcutChecks
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$installer = (Resolve-Path -LiteralPath $Installer).Path
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\7paws Native"
$appKey = "HKCU:\Software\7paws Native"
$startMenuLink = Join-Path ([Environment]::GetFolderPath("Programs")) "7paws Native.lnk"
$desktopLink = Join-Path ([Environment]::GetFolderPath("Desktop")) "7paws Native.lnk"

if (Test-Path -LiteralPath $uninstallKey) {
    throw "A 7paws uninstall entry already exists; refusing to overwrite a real installation during the smoke test."
}
if (Test-Path -LiteralPath $appKey) {
    throw "A 7paws application registry key already exists; refusing to overwrite it during the smoke test."
}

$tempRoot = [IO.Path]::GetFullPath($env:RUNNER_TEMP)
if ($tempRoot -eq "") {
    throw "RUNNER_TEMP is required for the installer smoke test."
}
$installDir = Join-Path $tempRoot ("7paws-native-smoke-" + [Guid]::NewGuid().ToString("N"))
$backupDir = Join-Path $tempRoot ("7paws-native-shortcut-backup-" + [Guid]::NewGuid().ToString("N"))
$shortcutBackups = @()
New-Item -ItemType Directory -Force -Path $backupDir | Out-Null
$shortcutIndex = 0
if (-not $SkipShortcutChecks) {
    foreach ($shortcut in @($startMenuLink, $desktopLink)) {
        if (Test-Path -LiteralPath $shortcut -PathType Leaf) {
            $backup = Join-Path $backupDir ("$shortcutIndex-" + [IO.Path]::GetFileName($shortcut))
            Copy-Item -LiteralPath $shortcut -Destination $backup -Force
            $shortcutBackups += [pscustomobject]@{
                Original = $shortcut
                Backup = $backup
            }
        }
        $shortcutIndex++
    }
}
$installed = $false

function Assert-PeMachine {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Path,
        [Parameter(Mandatory = $true)]
        [UInt16]$Expected
    )

    $bytes = [IO.File]::ReadAllBytes($Path)
    $peOffset = [BitConverter]::ToInt32($bytes, 0x3C)
    $machine = [BitConverter]::ToUInt16($bytes, $peOffset + 4)
    if ($machine -ne $Expected) {
        throw ("Unexpected PE machine 0x{0:X4} in {1}; expected 0x{2:X4}" -f $machine, $Path, $Expected)
    }
}

function Invoke-UninstallerAndWait {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Path
    )

    $process = Start-Process -FilePath $Path -ArgumentList "/S" -Wait -PassThru
    if ($process.ExitCode -ne 0) {
        throw "Native uninstaller failed with exit code $($process.ExitCode)"
    }

    $deadline = [DateTime]::UtcNow.AddSeconds(30)
    while ([DateTime]::UtcNow -lt $deadline) {
        if (-not (Test-Path -LiteralPath $uninstallKey) -and
            -not (Test-Path -LiteralPath (Join-Path $installDir "7paws.exe"))) {
            return
        }
        Start-Sleep -Milliseconds 250
    }
    throw "Native uninstaller did not finish within 30 seconds."
}

try {
    $installArgs = @("/S", "/D=$installDir")
    if ($SkipShortcutChecks) {
        $installArgs = @("/S", "/NO_SHORTCUTS", "/D=$installDir")
    }
    $installProcess = Start-Process -FilePath $installer -ArgumentList $installArgs -Wait -PassThru
    if ($installProcess.ExitCode -ne 0) {
        throw "Native installer failed with exit code $($installProcess.ExitCode)"
    }
    $installed = $true

    foreach ($name in @("7paws.exe", "7paws-settings.exe", "7paws.ico", "LICENSE", "uninstall.exe")) {
        $path = Join-Path $installDir $name
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
            throw "Installed file is missing: $path"
        }
    }

    $expectedMachine = if ($Arch -eq "x64") { 0x8664 } else { 0xAA64 }
    Assert-PeMachine -Path (Join-Path $installDir "7paws.exe") -Expected $expectedMachine
    Assert-PeMachine -Path (Join-Path $installDir "7paws-settings.exe") -Expected $expectedMachine

    $registration = Get-ItemProperty -LiteralPath $uninstallKey
    if ($registration.DisplayName -ne "7paws Native") {
        throw "Unexpected DisplayName: $($registration.DisplayName)"
    }
    if ($registration.DisplayVersion -ne $Version) {
        throw "Unexpected DisplayVersion: $($registration.DisplayVersion)"
    }
    if ([IO.Path]::GetFullPath($registration.InstallLocation) -ne [IO.Path]::GetFullPath($installDir)) {
        throw "Unexpected InstallLocation: $($registration.InstallLocation)"
    }
    if (-not $registration.UninstallString.Contains("uninstall.exe")) {
        throw "UninstallString does not point at uninstall.exe"
    }

    $appRegistration = Get-ItemProperty -LiteralPath $appKey
    if ($appRegistration.Architecture -ne $Arch) {
        throw "Unexpected installer architecture: $($appRegistration.Architecture)"
    }
    if (-not $SkipShortcutChecks -and -not (Test-Path -LiteralPath $startMenuLink -PathType Leaf)) {
        throw "The Start menu shortcut was not created."
    }

    $settingsProbe = Start-Process -FilePath (Join-Path $installDir "7paws-settings.exe") -Wait -PassThru
    if ($settingsProbe.ExitCode -ne 2) {
        throw "Installed settings helper returned $($settingsProbe.ExitCode) for missing arguments; expected 2."
    }

    $lockedProcess = $null
    try {
        $startInfo = [Diagnostics.ProcessStartInfo]::new((Join-Path $installDir "7paws.exe"))
        $startInfo.ArgumentList.Add("--mcp")
        $startInfo.UseShellExecute = $false
        $startInfo.RedirectStandardInput = $true
        $startInfo.RedirectStandardOutput = $true
        $startInfo.RedirectStandardError = $true
        $lockedProcess = [Diagnostics.Process]::Start($startInfo)
        Start-Sleep -Milliseconds 750
        if ($lockedProcess.HasExited) {
            throw "The MCP process exited before the file-lock test."
        }

        $lockedInstall = Start-Process -FilePath $installer -ArgumentList $installArgs -Wait -PassThru
        if ($lockedInstall.ExitCode -eq 0) {
            throw "The installer did not reject a running 7paws MCP process."
        }
    }
    finally {
        if ($null -ne $lockedProcess -and -not $lockedProcess.HasExited) {
            $lockedProcess.StandardInput.Close()
            if (-not $lockedProcess.WaitForExit(10000)) {
                $lockedProcess.Kill()
                $lockedProcess.WaitForExit()
            }
        }
    }

    $uninstaller = Join-Path $installDir "uninstall.exe"
    Invoke-UninstallerAndWait -Path $uninstaller
    $installed = $false

    if (Test-Path -LiteralPath $uninstallKey) {
        throw "The uninstall registry entry was not removed."
    }
    if (-not $SkipShortcutChecks -and (Test-Path -LiteralPath $startMenuLink)) {
        throw "The Start menu shortcut was not removed."
    }
    if (Test-Path -LiteralPath (Join-Path $installDir "7paws.exe")) {
        throw "The installed pet executable was not removed."
    }
}
finally {
    if ($installed -and (Test-Path -LiteralPath (Join-Path $installDir "uninstall.exe"))) {
        try {
            Invoke-UninstallerAndWait -Path (Join-Path $installDir "uninstall.exe")
        } catch {
            Write-Warning "Could not run installer cleanup: $_"
        }
    }

    $resolvedTemp = $tempRoot.TrimEnd("\") + "\"
    $resolvedInstall = [IO.Path]::GetFullPath($installDir)
    if ($resolvedInstall.StartsWith($resolvedTemp, [StringComparison]::OrdinalIgnoreCase) -and
        (Test-Path -LiteralPath $resolvedInstall)) {
        Remove-Item -LiteralPath $resolvedInstall -Recurse -Force
    }

    foreach ($entry in $shortcutBackups) {
        $same = (Test-Path -LiteralPath $entry.Original -PathType Leaf) -and
            ((Get-FileHash -LiteralPath $entry.Backup).Hash -eq
                (Get-FileHash -LiteralPath $entry.Original).Hash)
        if (-not $same) {
            Copy-Item -LiteralPath $entry.Backup -Destination $entry.Original -Force
        }
    }
    $resolvedBackup = [IO.Path]::GetFullPath($backupDir)
    if ($resolvedBackup.StartsWith($resolvedTemp, [StringComparison]::OrdinalIgnoreCase) -and
        (Test-Path -LiteralPath $resolvedBackup)) {
        Remove-Item -LiteralPath $resolvedBackup -Recurse -Force
    }
}

Write-Host "Native Windows installer smoke test passed."


