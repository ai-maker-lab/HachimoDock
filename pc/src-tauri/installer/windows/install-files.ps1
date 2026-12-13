# The cross-built installer supplies a complete, private payload and an HKCU receipt.
# Only update owned files. Never recursively remove an installation directory.
param(
    [Parameter(Mandatory)][string]$InstallDir,
    [Parameter(Mandatory)][ValidateSet('Install','Uninstall')][string]$Operation,
    [string]$Payload,
    [string]$Registered = '',
    [string]$Receipt = '',
    [switch]$UseRegistration
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$sep = [IO.Path]::DirectorySeparatorChar
$marker = '.hachimodock-install.json'
function Assert-Plain([string]$path) {
    if ([IO.File]::Exists($path) -or [IO.Directory]::Exists($path)) {
        if (([IO.File]::GetAttributes($path) -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw "Installer does not follow links: $path"
        }
    }
}
function Digest([string]$path) {
    $sha = [Security.Cryptography.SHA256]::Create()
    $inputStream = [IO.File]::OpenRead($path)
    try { return [BitConverter]::ToString($sha.ComputeHash($inputStream)).Replace('-','') }
    finally { $inputStream.Dispose(); $sha.Dispose() }
}
function Target([string]$base, [string]$name) {
    $path = $base
    foreach ($part in ($name -split '[/\\]')) {
        if (!$part -or $part -match '[:*?"<>|]|[. ]$') { throw "Invalid package path: $name" }
        $path = [IO.Path]::Combine($path,$part)
        Assert-Plain $path
    }
    return $path
}
function Add-Payload([string]$folder, [string]$prefix) {
    foreach ($item in [IO.Directory]::EnumerateFileSystemEntries($folder)) {
        Assert-Plain $item
        $name = $prefix + [IO.Path]::GetFileName($item)
        if ([IO.Directory]::Exists($item)) { Add-Payload $item ($name+'/') }
        else { $newFiles.Add($name,(Digest $item)) }
    }
}
function Move-File([string]$from,[string]$to) {
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($to))
    [IO.File]::Move($from,$to)
}
function Remove-EmptyParents([string]$base, $names) {
    foreach ($name in $names) {
        $parent = [IO.Path]::GetDirectoryName((Target $base $name))
        while ($parent -and $parent -ne $base) {
            if (![IO.Directory]::Exists($parent)) { break }
            try { [IO.Directory]::Delete($parent,$false) } catch { break }
            $parent = [IO.Path]::GetDirectoryName($parent)
        }
    }
}
if ($UseRegistration) {
    $hive = [Microsoft.Win32.RegistryKey]::OpenBaseKey('CurrentUser','Registry64')
    try {
        $key = $hive.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\Uninstall\com.petmanager.desktop')
        if ($key) {
            $Registered = $key.GetValue('InstallLocation','')
            $Receipt = $key.GetValue('InstallReceipt','')
            $key.Dispose()
        }
    } finally { $hive.Dispose() }
}
$root = [IO.Path]::GetFullPath($InstallDir).TrimEnd($sep)
if (!$root -or ![IO.Path]::IsPathRooted($InstallDir) -or
    $root -eq [IO.Path]::GetPathRoot($InstallDir).TrimEnd($sep)) { throw 'Invalid install directory.' }
for ($d = [IO.DirectoryInfo]::new($root); $null -ne $d; $d = $d.Parent) { Assert-Plain $d.FullName }
$install = $Operation -eq 'Install'
$exists = [IO.Directory]::Exists($root) -and [IO.Directory]::GetFileSystemEntries($root).Length -gt 0
$prior = $Registered -and [IO.Path]::GetFullPath($Registered).TrimEnd($sep) -eq $root
$receiptFile = Target $root $marker
$oldFiles = @{}
$newFiles = @{}
$legacy = $false
if ($exists -or !$install) {
    if (!$prior) { throw 'Choose an empty folder or the registered Hachimodock folder.' }
    if ($Receipt) {
        if ((Digest $receiptFile) -ne $Receipt) { throw 'Install record changed. Files were not removed.' }
        $record = [IO.File]::ReadAllText($receiptFile) | ConvertFrom-Json
        if ($record.product -ne 'com.petmanager.desktop') { throw 'Unrecognized installation.' }
        foreach ($property in $record.files.PSObject.Properties) {
            $oldFiles.Add($property.Name,$property.Value)
        }
        $oldFiles.Add($marker,$Receipt)
    } elseif ($install -and ![IO.File]::Exists($receiptFile) -and
        [IO.File]::Exists((Target $root 'Hachimodock.exe')) -and
        [IO.File]::Exists((Target $root 'Uninstall.exe')) -and
        [IO.File]::Exists((Target $root 'bridge/runtime/node.exe'))) {
        # Pre-receipt releases. Only replace exact paths in the new payload.
        $legacy = $true
    } else { throw 'Install record is missing. Choose a new empty folder.' }
}
if ($install) {
    Assert-Plain $Payload
    Add-Payload $Payload ''
    foreach ($required in 'Hachimodock.exe','Uninstall.exe','bridge/runtime/node.exe') {
        if (!$newFiles.ContainsKey($required)) { throw "Incomplete extraction: $required" }
    }
    $meta = @{ product='com.petmanager.desktop'; files=$newFiles } | ConvertTo-Json -Depth 3 -Compress
    $file = Target $Payload $marker
    [IO.File]::WriteAllText($file,$meta)
    $newFiles.Add($marker,(Digest $file))
}
$replace = [Collections.Generic.List[string]]::new()
foreach ($name in $newFiles.Keys) {
    $path = Target $root $name
    if ([IO.Directory]::Exists($path)) { throw "Folder conflicts with an application file: $name" }
    if ([IO.File]::Exists($path) -and !$oldFiles.ContainsKey($name)) {
        if (!$legacy) { throw "File not owned by Hachimodock: $name" }
        $replace.Add($name)
    }
}
foreach ($name in $oldFiles.Keys) {
    $path = Target $root $name
    if (![IO.File]::Exists($path)) { continue }
    if ((Digest $path) -eq $oldFiles[$name]) { $replace.Add($name) }
    elseif ($newFiles.ContainsKey($name)) { throw "Modified file would be replaced: $name" }
}
# Keep originals on the same volume until all new files have landed.
# A legacy release has no hashes. Preserve its differing originals instead
# of assuming every name colliding with the new release was owned by it.
$prefix = if ($legacy) { '.legacy-backup-' } else { '.rollback-' }
$backup = [IO.Path]::Combine($root,$prefix+[Guid]::NewGuid().ToString('N'))
$saved = [Collections.Generic.List[string]]::new()
$written = [Collections.Generic.List[string]]::new()
try {
    foreach ($name in $replace) {
        Move-File (Target $root $name) (Target $backup $name)
        $saved.Add($name)
    }
    foreach ($name in $newFiles.Keys) {
        $destination = Target $root $name
        Move-File (Target $Payload $name) $destination
        $written.Add($name)
        if ((Digest $destination) -ne $newFiles[$name]) { throw "Copy failed: $name" }
    }
} catch {
    foreach ($name in $written) { [IO.File]::Delete((Target $root $name)) }
    foreach ($name in $saved) { Move-File (Target $backup $name) (Target $root $name) }
    Remove-EmptyParents $backup $saved
    try { [IO.Directory]::Delete($backup,$false) } catch {}
    throw
}
foreach ($name in $saved) {
    try {
        if ($legacy -and (Digest (Target $backup $name)) -ne $newFiles[$name]) { continue }
        [IO.File]::Delete((Target $backup $name))
    } catch { Write-Warning "Retained backup: $backup" -WarningAction SilentlyContinue }
}
# Delete only empty parents of tracked files, never an arbitrary subtree.
Remove-EmptyParents $backup $saved
Remove-EmptyParents $root $saved
try { [IO.Directory]::Delete($backup,$false) } catch {}
if ($install) { [Console]::Write($newFiles[$marker]) }
