<#
 [Input] Pet Manager installation directory supplied by the Windows installer.
 [Output] Waits for a normal exit before replacing the application or its runtime, and
          fails when an owned release file remains locked.
 [Pos] Shared pre-install/pre-uninstall runtime cleanup for Windows packages.
#>
param(
    [Parameter(Mandatory = $true)]
    [string]$InstallDir,
    # Only the verified file transaction can leave the complete runtime in place.
    [switch]$KeepRuntime,
    # Check the per-user tray owner even if it started from another version's directory.
    [switch]$Installing,
    # Separate destinations never replace the registered copy's runtime or files.
    [switch]$DesktopOnly
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

function Resolve-NormalizedPath {
    param([Parameter(Mandatory = $true)][string]$Path)

    try {
        return [System.IO.Path]::GetFullPath($Path).TrimEnd('\')
    } catch {
        return ""
    }
}

function Test-ExclusiveWriteAccess {
    param([Parameter(Mandatory = $true)][string]$Path)

    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        return $true
    }

    try {
        $stream = [System.IO.File]::Open(
            $Path,
            [System.IO.FileMode]::Open,
            [System.IO.FileAccess]::ReadWrite,
            [System.IO.FileShare]::None
        )
        $stream.Dispose()
        return $true
    } catch {
        return $false
    }
}

# Match windows_login::instance::claim. A second launch in this session
# signals the original owner regardless of executable path. Only open the
# existing event briefly: creating or signalling one would affect the app.
function Test-DesktopOwner {
    if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT -or !$env:USERPROFILE) { return $false }
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        $bytes = [Text.Encoding]::UTF8.GetBytes($env:USERPROFILE.ToLowerInvariant())
        $id = [BitConverter]::ToString($sha.ComputeHash($bytes)).Replace('-','').ToLowerInvariant()
    } finally { $sha.Dispose() }
    $name = 'Local\com.petmanager.desktop.show.' + $id
    [Threading.EventWaitHandle]$signal = $null
    try {
        return [Threading.EventWaitHandle]::TryOpenExisting($name,[ref]$signal)
    } finally { if ($null -ne $signal) { $signal.Dispose() } }
}

# Exit codes consumed by hooks.nsh. Only the app can safely decide when
# recordings, firmware uploads and unsaved work are ready for a normal exit.
function Get-RuntimeStatus {
    if ($Installing -and (Test-DesktopOwner)) { return 10 }
    if ($DesktopOnly -and ![IO.Directory]::Exists($root)) { return 0 }
    $bridgeRunning = $false
    try {
        $processes = Get-CimInstance Win32_Process -Property ExecutablePath -Filter $filter -OperationTimeoutSec 5 -ErrorAction Stop
    } catch {
        # The named event was checked independently. Missing WMI alone need
        # not prevent a fresh install that touches no existing program files.
        if ($DesktopOnly) { return 0 }
        throw
    }
    foreach ($process in $processes) {
        if (-not $process.ExecutablePath) { continue }
        $path = Resolve-NormalizedPath $process.ExecutablePath
        if ($desktop.Contains($path)) { return 10 }
        if (-not $KeepRuntime -and $path -eq $bridge) { $bridgeRunning = $true }
    }
    if ($DesktopOnly) { return 0 }
    if ($bridgeRunning) { return 11 }
    foreach ($path in $ownedPaths) {
        if (-not (Test-ExclusiveWriteAccess $path)) { return 12 }
    }
    return 0
}

try {
    $root = Resolve-NormalizedPath $InstallDir
    if (-not $root) { exit 13 }
    $desktop = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    $names = @('pet-manager-tauri.exe', 'Pet Manager.exe', 'HachimiDock.exe', 'Hachimodock.exe')
    foreach ($name in $names) { [void]$desktop.Add((Join-Path $root $name)) }
    $bridge = Join-Path $root 'bridge\runtime\node.exe'
    $ownedPaths = @($desktop)
    if (-not $KeepRuntime) { $ownedPaths += $bridge }
    # Limit each query to candidate names. Ownership still requires the full path.
    $filter = (($names + 'node.exe') | ForEach-Object { "Name = '$_'" }) -join ' OR '
    # A running editor hook can outlive the desktop by a few seconds.
    for ($attempt = 0; $attempt -le 20; $attempt++) {
        if ($attempt) { Start-Sleep -Milliseconds 500 }
        $status = Get-RuntimeStatus
        if ($status -eq 0) { exit 0 }
        if ($status -ne 11 -and $attempt -ge 6) { break }
    }
    exit $status
} catch {
    # Never send machine paths or a PowerShell exception to the installer UI.
    exit 13
}
