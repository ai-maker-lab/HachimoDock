param(
    [Parameter(Mandatory = $true)]
    [string]$InstallDir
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

$normalizedInstallDir = Resolve-NormalizedPath -Path $InstallDir
if (-not $normalizedInstallDir) {
    throw "Invalid Pet Manager installation directory."
}

$ownedPaths = @(
    (Join-Path $normalizedInstallDir "pet-manager-tauri.exe"),
    (Join-Path $normalizedInstallDir "Pet Manager.exe"),
    (Join-Path $normalizedInstallDir "HachimiDock.exe"),
    (Join-Path $normalizedInstallDir "Hachimodock.exe"),
    (Join-Path $normalizedInstallDir "bridge\runtime\node.exe")
)

# Only the application knows whether an OTA, a recording or an edit is pending.
# Check one snapshot, then require a normal tray exit; never terminate a process tree.
$targets = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
foreach ($path in $ownedPaths) { [void]$targets.Add($path) }
foreach ($process in Get-CimInstance Win32_Process -ErrorAction Stop) {
    if ($process.ExecutablePath -and $targets.Contains((Resolve-NormalizedPath $process.ExecutablePath))) {
        throw "Hachimodock is open. Quit from its tray menu and retry."
    }
}
foreach ($path in $ownedPaths) {
    if (-not (Test-ExclusiveWriteAccess $path)) { throw "A release file is in use: $path" }
}
