<#
 [Input] P4 tooling action, optional serial port, and optional ASCII PlatformIO core path.
 [Output] Reproducible UTF-8 P4 test/build/flash/factory/monitor workflows with guarded device writes.
 [Pos] Canonical Windows entry point for ESP32-P4 development and recovery.
 [Sync] If this file changes, update firmware/.folder.md and README.md.
#>
param(
    [Parameter(Position = 0)]
    [ValidateSet("doctor", "setup", "test", "build", "flash", "factory", "factory-flash", "monitor")]
    [string]$Action = "doctor",
    [string]$Port = "",
    [string]$RecoveryBuildDir = "",
    [string]$PlatformIoCoreDir = "",
    [switch]$SkipBuild,
    [switch]$FactoryReset,
    [switch]$NoVerify
)

$ErrorActionPreference = "Stop"
$projectRoot = Split-Path -Parent $PSScriptRoot
$repoRoot = Split-Path -Parent $projectRoot
$environmentScript = Join-Path $repoRoot "pc\scripts\windows-utf8.ps1"

if (-not (Test-Path -LiteralPath $environmentScript)) {
    throw "Shared Windows environment helper is missing: $environmentScript"
}

. $environmentScript
Initialize-HachimoUtf8Environment -RepoRoot $repoRoot
$coreDir = Resolve-HachimoPlatformIoCoreDir `
    -RepoRoot $repoRoot `
    -RequestedPath $PlatformIoCoreDir
$python = Get-HachimoPythonPath
if ($Action -eq "flash" -and $RecoveryBuildDir.Trim()) {
    $RecoveryBuildDir = (Resolve-Path -LiteralPath $RecoveryBuildDir).Path
}

function Invoke-CheckedCommand {
    param(
        [Parameter(Mandatory = $true)][string]$Label,
        [Parameter(Mandatory = $true)][scriptblock]$Command
    )

    & $Command
    if ($LASTEXITCODE -ne 0) {
        throw "$Label failed with exit code $LASTEXITCODE."
    }
}

function Invoke-PlatformIo {
    param([Parameter(Mandatory = $true)][string[]]$Arguments)

    Invoke-CheckedCommand -Label "PlatformIO" -Command {
        & $python -m platformio @Arguments
    }
}

function Invoke-ProtocolTests {
    Invoke-CheckedCommand -Label "P4 protocol tests" -Command {
        & $python (Join-Path $projectRoot "tests\protocol_contract_test.py")
    }
}

function Invoke-FirmwareBuild {
    $lockPath = Join-Path $projectRoot "dependencies.lock"
    $originalLock = $null
    if (Test-Path -LiteralPath $lockPath) {
        $originalLock = [System.IO.File]::ReadAllBytes($lockPath)
    }
    try {
        Invoke-PlatformIo -Arguments @("run", "-e", "esp32_p4_evboard")
    } finally {
        if ($null -ne $originalLock) {
            [System.IO.File]::WriteAllBytes($lockPath, $originalLock)
        }
    }
}

function Read-P4HelloVersion {
    param(
        [Parameter(Mandatory = $true)][string]$SerialPort,
        [Parameter(Mandatory = $true)][string]$ExpectedVersion
    )

    Start-Sleep -Seconds 2
    $available = [System.IO.Ports.SerialPort]::GetPortNames()
    if ($available -notcontains $SerialPort) {
        throw "$SerialPort did not re-enumerate after flashing."
    }

    $serial = [System.IO.Ports.SerialPort]::new(
        $SerialPort,
        4000000,
        [System.IO.Ports.Parity]::None,
        8,
        [System.IO.Ports.StopBits]::One
    )
    $serial.ReadTimeout = 200
    $serial.DtrEnable = $false
    $serial.RtsEnable = $false
    $serial.Encoding = [System.Text.Encoding]::UTF8
    $serial.Open()
    try {
        $deadline = [DateTime]::UtcNow.AddSeconds(18)
        $buffer = [System.Text.StringBuilder]::new()
        while ([DateTime]::UtcNow -lt $deadline) {
            $chunk = $serial.ReadExisting()
            if ($chunk) {
                [void]$buffer.Append($chunk)
                if ($buffer.ToString() -match '"fw":"([^"]+)"') {
                    $actual = $Matches[1]
                    if ($actual -ne $ExpectedVersion) {
                        throw "Device reported firmware $actual; expected $ExpectedVersion."
                    }
                    Write-Host "Verified device firmware $actual on $SerialPort."
                    return
                }
            }
            Start-Sleep -Milliseconds 100
        }
        throw "No P4 hello with a firmware version was received from $SerialPort."
    } finally {
        if ($serial.IsOpen) {
            $serial.Close()
        }
        $serial.Dispose()
    }
}

function Invoke-PreservingFlash {
    if (-not $Port.Trim() -or -not $RecoveryBuildDir.Trim() -or $FactoryReset) {
        throw "Preserving recovery requires -Port and -RecoveryBuildDir for an exact board build. Do not combine with -FactoryReset."
    }
    $target = (Resolve-Path -LiteralPath $RecoveryBuildDir).Path
    $image = Join-Path $target "firmware.bin"
    $descriptor = [System.IO.File]::ReadAllBytes($image)
    $version = [System.Text.Encoding]::ASCII.GetString($descriptor, 48, 32).Split([char]0)[0]
    Invoke-CheckedCommand -Label "Preserving P4 recovery" -Command {
        & $python (Join-Path $PSScriptRoot "preserving_flash.py") --port $Port --build-dir $target
    }
    if (-not $NoVerify) {
        Read-P4HelloVersion -SerialPort $Port -ExpectedVersion $version
    }
}

Push-Location $projectRoot
try {
    switch ($Action.ToLowerInvariant()) {
        "doctor" {
            Write-Host "Repository:      $repoRoot"
            Write-Host "Project:         $projectRoot"
            Write-Host "PlatformIO core: $coreDir"
            Write-Host "Temporary files: $env:TEMP"
            Write-Host "Python:          $python"
            Invoke-CheckedCommand -Label "PlatformIO version check" -Command {
                & $python -m platformio --version
            }
            Write-Host "UTF-8 and ASCII path checks passed."
        }
        "setup" {
            Set-HachimoUserToolEnvironment -PlatformIoCoreDir $coreDir
            Write-Host "Saved UTF-8 and PlatformIO settings for the current Windows user."
            Write-Host "New terminals will use: $coreDir"
        }
        "test" {
            Invoke-ProtocolTests
        }
        "build" {
            Invoke-ProtocolTests
            Invoke-FirmwareBuild
        }
        "flash" {
            Invoke-PreservingFlash
        }
        "factory" {
            Invoke-PlatformIo -Arguments @("run", "-e", "esp32_p4_evboard", "-t", "factory")
        }
        "factory-flash" {
            if (-not $FactoryReset) {
                throw "factory-flash erases device configuration, components, and appearances. Re-run with -FactoryReset."
            }
            if (-not $Port.Trim()) {
                throw "factory-flash requires -Port COMx."
            }
            Invoke-PlatformIo -Arguments @(
                "run",
                "-e",
                "esp32_p4_evboard",
                "-t",
                "factory_upload",
                "--upload-port",
                $Port
            )
        }
        "monitor" {
            if (-not $Port.Trim()) {
                throw "monitor requires -Port COMx."
            }
            Invoke-PlatformIo -Arguments @(
                "device",
                "monitor",
                "--port",
                $Port,
                "--baud",
                "4000000"
            )
        }
    }
} finally {
    Pop-Location
}
