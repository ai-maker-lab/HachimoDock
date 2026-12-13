# Only remove an exact Startup command for this installation. Leave edited
# commands, other installations, reparse points and user settings alone.
param([Parameter(Mandatory)][string]$InstallDir)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath($InstallDir).TrimEnd([IO.Path]::DirectorySeparatorChar)
function Plain-File([string]$file, [long]$limit) {
    if (![IO.File]::Exists($file)) { return $false }
    $item = [IO.FileInfo]::new($file)
    return $item.Length -le $limit -and (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -eq 0)
}
$startup = [IO.Path]::Combine($env:APPDATA, 'Microsoft', 'Windows', 'Start Menu', 'Programs', 'Startup', 'Pet Manager Status Bridge.cmd')
if (!(Plain-File $startup 32768)) { return }
$content = [IO.File]::ReadAllText($startup)
$owned = $false
foreach ($name in @('pet-manager-tauri.exe','Pet Manager.exe','HachimiDock.exe','Hachimodock.exe')) {
    $exe = [IO.Path]::Combine($root, $name).Replace('%','%%')
    $command = "@echo off`r`nsetlocal DisableDelayedExpansion`r`nchcp 65001 >nul`r`nstart `"`" `"$exe`" --bridge-login`r`n"
    if ($content -eq $command) { $owned = $true; break }
}
if (!$owned) {
    $launcher = [IO.Path]::Combine($env:USERPROFILE, '.claw-pet', 'run-status-bridge.ps1')
    $legacy = "@echo off`r`nstart `"`" /min powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$launcher`"`r`n"
    if ($content -ne $legacy -or !(Plain-File $launcher 262144)) { return }
    $node = [IO.Path]::Combine($root, 'bridge', 'runtime', 'node.exe').Replace("'", "''")
    $lines = [IO.File]::ReadAllLines($launcher)
    if ($lines -notcontains "`$nodePath = '$node'" -or $lines -notcontains "`$env:PET_MANAGER_MANAGED_BRIDGE = '1'") { return }
}
[IO.File]::Delete($startup)
