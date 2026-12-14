# Remove the registered installation's exact Startup command on uninstall,
# or retarget it after a verified side-by-side install. Never enable login.
param(
    [Parameter(Mandatory)][string]$InstallDir,
    [ValidateNotNullOrEmpty()][string]$ReplacementDir
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath($InstallDir).TrimEnd([IO.Path]::DirectorySeparatorChar)
function Plain-File([string]$file, [long]$limit) {
    if (![IO.File]::Exists($file)) { return $false }
    $item = [IO.FileInfo]::new($file)
    if ($item.Length -gt $limit -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { return $false }
    for ($parent = $item.Directory; $null -ne $parent; $parent = $parent.Parent) {
        if ($parent.Attributes -band [IO.FileAttributes]::ReparsePoint) { return $false }
    }
    return $true
}
# Match windows_login.rs byte for byte, including CRLF, no BOM and cmd escapes.
function Login-Command([string]$folder, [string]$name) {
    $exe = [IO.Path]::Combine($folder, $name).Replace('%','%%')
    return "@echo off`r`nsetlocal DisableDelayedExpansion`r`nchcp 65001 >nul`r`nstart `"`" `"$exe`" --bridge-login`r`n"
}
$startup = [IO.Path]::Combine($env:APPDATA, 'Microsoft', 'Windows', 'Start Menu', 'Programs', 'Startup', 'Pet Manager Status Bridge.cmd')
if (!(Plain-File $startup 32768)) { return }
$utf8 = [Text.UTF8Encoding]::new($false)
$content = $utf8.GetString([IO.File]::ReadAllBytes($startup))
$owned = $false
foreach ($name in @('pet-manager-tauri.exe','Pet Manager.exe','HachimiDock.exe','Hachimodock.exe')) {
    if ($content.Equals((Login-Command $root $name), [StringComparison]::OrdinalIgnoreCase)) { $owned = $true; break }
}
if (!$owned) {
    $launcher = [IO.Path]::Combine($env:USERPROFILE, '.claw-pet', 'run-status-bridge.ps1')
    $legacy = "@echo off`r`nstart `"`" /min powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$launcher`"`r`n"
    if (!$content.Equals($legacy, [StringComparison]::OrdinalIgnoreCase) -or !(Plain-File $launcher 262144)) { return }
    $node = [IO.Path]::Combine($root, 'bridge', 'runtime', 'node.exe').Replace("'", "''")
    $lines = [IO.File]::ReadAllLines($launcher)
    if ($lines -notcontains "`$nodePath = '$node'" -or $lines -notcontains "`$env:PET_MANAGER_MANAGED_BRIDGE = '1'") { return }
}
if (!$PSBoundParameters.ContainsKey('ReplacementDir')) {
    [IO.File]::Delete($startup)
    return
}
$next = [IO.Path]::GetFullPath($ReplacementDir)
if (![IO.Path]::IsPathRooted($ReplacementDir) -or $next -match '[\x00-\x1f"]' -or
    !(Plain-File ([IO.Path]::Combine($next,'Hachimodock.exe')) ([long]::MaxValue))) {
    throw 'Invalid replacement installation.'
}
$command = Login-Command $next 'Hachimodock.exe'
if ($content.Equals($command)) { return }

# Keep the Startup filename and its Windows enable/disable preference. Never
# delete first or fall back to a non-atomic overwrite when the file is locked.
$temp = [IO.Path]::Combine([IO.Path]::GetDirectoryName($startup),[IO.Path]::GetRandomFileName())
$stream = [IO.File]::Open($temp,'CreateNew','Write','None')
try {
    try {
        $bytes = $utf8.GetBytes($command)
        $stream.Write($bytes,0,$bytes.Length)
        $stream.Flush($true)
    } finally { $stream.Dispose() }
    if (!(Plain-File $startup 32768) -or !$content.Equals($utf8.GetString([IO.File]::ReadAllBytes($startup)))) { return }
    [IO.File]::Replace($temp,$startup,[NullString]::Value)
} finally {
    if ([IO.File]::Exists($temp)) { [IO.File]::Delete($temp) }
}
