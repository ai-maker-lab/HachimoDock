# The cross-built installer supplies a complete, private payload and an HKCU receipt.
# Only update owned files. Never recursively remove an installation directory.
param(
    [Parameter(Mandatory)][string]$InstallDir,
    [Parameter(Mandatory)][ValidateSet('Install','Uninstall')][string]$Operation,
    [string]$Payload,
    [string]$Registered = '',
    [string]$Receipt = '',
    [switch]$UseRegistration,
    [switch]$CheckRuntime,
    [string]$FallbackDir = '',
    [string]$PayloadDigest = '',
    [string]$PackageVersion = '',
    [int]$InstalledKiB = 0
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
    try {
        $inputStream = [IO.File]::OpenRead($path)
        try { return [BitConverter]::ToString($sha.ComputeHash($inputStream)).Replace('-','') }
        finally { $inputStream.Dispose() }
    } finally { $sha.Dispose() }
}
function Read-InstalledDigest([string]$path) {
    # Exclusive handles can prevent even a read before the process check.
    # Only operations before the first mutation may request an in-place retry.
    try { return Digest $path }
    catch [IO.IOException], [UnauthorizedAccessException] {
        if ($allowFallback) { throw }
        exit 12
    }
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

function Hash-Bytes([byte[]]$data) {
    $sha = [Security.Cryptography.SHA256]::Create()
    try { return [BitConverter]::ToString($sha.ComputeHash($data)).Replace('-','') }
    finally { $sha.Dispose() }
}

# Commit registration after verification, while we can still restore the old files.
function Set-InstallRegistration([string]$path, [string]$digest) {
    $values = [ordered]@{
        DisplayName='Hachimodock'; DisplayVersion=$PackageVersion; Publisher='Hachimodock'
        DisplayIcon=(Join-Path $path 'Hachimodock.exe')
        UninstallString=('"'+(Join-Path $path 'Uninstall.exe')+'"')
        QuietUninstallString=('"'+(Join-Path $path 'Uninstall.exe')+'" /S')
        NoModify=1; NoRepair=1; EstimatedSize=$InstalledKiB
        InstallReceipt=$digest; InstallLocation=$path
    }
    $hive = [Microsoft.Win32.RegistryKey]::OpenBaseKey('CurrentUser','Registry64')
    $key = $null
    $previous = @{}
    $changed = [Collections.Generic.Stack[string]]::new()
    try {
        $key = $hive.CreateSubKey($registrationPath)
        if ($key.GetValue('InstallLocation','') -ne $Registered -or $key.GetValue('InstallReceipt','') -ne $Receipt) {
            throw 'Registration changed during setup.'
        }
        foreach ($name in $values.Keys) {
            $value = $key.GetValue($name,$null,'DoNotExpandEnvironmentNames')
            if ($null -ne $value) { $previous[$name] = @($key.GetValueKind($name),$value) }
            else { $previous[$name] = $null }
            $key.SetValue($name,$values[$name])
            $changed.Push($name)
            if ($key.GetValue($name) -ne $values[$name]) { throw 'Could not verify registration.' }
        }
    } catch {
        # A value can be persistently read-only. Undo completed writes in
        # reverse order, continuing even when a different value is now locked.
        while ($changed.Count) {
            $name = $changed.Pop()
            try {
                $old = $previous[$name]
                if ($null -eq $old) { $key.DeleteValue($name,$false) }
                else { $key.SetValue($name,$old[1],$old[0]) }
            } catch { continue }
        }
        throw
    } finally {
        if ($key) { $key.Dispose() }
        $hive.Dispose()
    }
}

$registrationPath = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\com.petmanager.desktop'
if ($UseRegistration) {
    $hive = [Microsoft.Win32.RegistryKey]::OpenBaseKey('CurrentUser','Registry64')
    try {
        $key = $hive.OpenSubKey($registrationPath)
        if ($key) {
            $Registered = $key.GetValue('InstallLocation','')
            $Receipt = $key.GetValue('InstallReceipt','')
            $key.Dispose()
        }
    } finally { $hive.Dispose() }
}

$install = $Operation -eq 'Install'
$allowFallback = $install -and $FallbackDir
$requested = [IO.Path]::GetFullPath($InstallDir).TrimEnd($sep)
$canRetry = $true
$registrationFailed = $false
$newFiles = @{}
if ($install) {
    Assert-Plain $Payload
    Add-Payload $Payload ''
    foreach ($required in 'Hachimodock.exe','Uninstall.exe','bridge/runtime/node.exe') {
        if (!$newFiles.ContainsKey($required)) { throw "Incomplete extraction: $required" }
    }
    if ($newFiles.ContainsKey($marker)) { throw 'Unexpected install record in payload.' }
    # The NSIS-generated uninstaller is verified on copy. All other bytes
    # must match the exact build inventory before attempting either location.
    if ($UseRegistration -and (!$PackageVersion -or !$PayloadDigest)) { throw 'Missing package identity.' }
    if ($PayloadDigest) {
        [string[]]$names = @($newFiles.Keys | Where-Object { $_ -ne 'Uninstall.exe' })
        [Array]::Sort($names,[StringComparer]::Ordinal)
        $lines = foreach ($name in $names) { $newFiles[$name] + '  ' + $name }
        if ((Hash-Bytes ([Text.Encoding]::UTF8.GetBytes(($lines -join "`n")))) -ne $PayloadDigest) {
            throw 'Incomplete or modified package.'
        }
    }
    $meta = @{ product='com.petmanager.desktop'; files=$newFiles } | ConvertTo-Json -Depth 3 -Compress
    $recordBytes = [Text.Encoding]::UTF8.GetBytes($meta)
    $newFiles.Add($marker,(Hash-Bytes $recordBytes))
}

function Invoke-FileTransaction([string]$root, [bool]$separate) {
    if (!$root -or ![IO.Path]::IsPathRooted($root) -or
        $root -eq [IO.Path]::GetPathRoot($root).TrimEnd($sep)) { throw 'Invalid install directory.' }
    for ($d = [IO.DirectoryInfo]::new($root); $null -ne $d; $d = $d.Parent) { Assert-Plain $d.FullName }
    if ($separate) {
        foreach ($other in @($requested,$Registered,$Payload)) {
            if (!$other) { continue }
            $base = [IO.Path]::GetFullPath($other).TrimEnd($sep) + $sep
            if (($root + $sep).StartsWith($base,[StringComparison]::OrdinalIgnoreCase)) {
                throw 'Fallback must be independent.'
            }
        }
        if ([IO.Directory]::Exists($root) -or [IO.File]::Exists($root)) { throw 'Fallback already exists.' }
    }
    $exists = [IO.Directory]::Exists($root) -and [IO.Directory]::GetFileSystemEntries($root).Length -gt 0
    $prior = $Registered -and [IO.Path]::GetFullPath($Registered).TrimEnd($sep) -eq $root
    $receiptFile = Target $root $marker
    $oldFiles = @{}
    $legacy = $false
    if ($exists -or !$install) {
        if (!$prior) { throw 'Choose an empty folder or the registered Hachimodock folder.' }
        if ($Receipt) {
            if (![IO.File]::Exists($receiptFile) -or (Read-InstalledDigest $receiptFile) -ne $Receipt) {
                throw 'Install record changed. Files were not removed.'
            }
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
    $replace = [Collections.Generic.List[string]]::new()
    foreach ($name in $newFiles.Keys) {
        $path = Target $root $name
        if ([IO.Directory]::Exists($path)) { throw "Folder conflicts with an application file: $name" }
        if ([IO.File]::Exists($path) -and !$oldFiles.ContainsKey($name)) {
            if (!$legacy) { throw "File not owned by Hachimodock: $name" }
            $replace.Add($name)
        }
    }
    # Editor integrations can still use our Node after the desktop closes.
    # Leave runtime files in place only if the registered receipt, installed
    # bytes and incoming payload agree for the full Node stack. Independent
    # authoring compilers still follow the ordinary file replacement transaction.
    $runtime = '^(bridge|dsh-bridge|tools|voice-service)/'
    $keepRuntime = $install -and $prior -and $Receipt -and $oldFiles.ContainsKey('bridge/runtime/node.exe')
    $reuse = @{}
    foreach ($name in $oldFiles.Keys) {
        $path = Target $root $name
        if (![IO.File]::Exists($path)) {
            if ($name -match $runtime) { $keepRuntime = $false }
            continue
        }
        if ((Read-InstalledDigest $path) -eq $oldFiles[$name]) {
            if ($name -match $runtime) {
                if ($newFiles[$name] -eq $oldFiles[$name]) { $reuse[$name] = $true }
                else { $keepRuntime = $false }
            }
            $replace.Add($name)
        } elseif ($newFiles.ContainsKey($name)) { throw "Modified file would be replaced: $name" }
        elseif ($name -match $runtime) { $keepRuntime = $false }
    }
    foreach ($name in $newFiles.Keys) {
        if ($name -match $runtime -and !$reuse.ContainsKey($name)) { $keepRuntime = $false }
    }

    # A second executable signals the original tray owner and exits, even
    # when installed in a new directory. Never redirect around an active app.
    # Keep file/Node blockers separate so an independent copy is still safe.
    if ($UseRegistration -or $CheckRuntime) {
        $guard = Join-Path $PSScriptRoot 'pet-manager-stop-owned-runtimes.ps1'
        if ($allowFallback -and !$exists) {
            # A different folder may have been selected, or the registered
            # copy may have an unreadable receipt. Check its desktop, not its
            # files. As before, missing CIM alone cannot block an empty target.
            $watch = if ($Registered) { $Registered } else { $root }
            & $guard -InstallDir $watch -Installing -DesktopOnly
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        } else {
            & $guard -InstallDir $root -KeepRuntime:$keepRuntime -Installing:$install
            if ($LASTEXITCODE -ne 0) {
                if ($LASTEXITCODE -eq 10) { exit 10 }
                if ($allowFallback) { throw 'Active or inaccessible installation.' }
                exit $LASTEXITCODE
            }
        }
    }
    # Keep originals on the same volume until all new files have landed.
    # A legacy release has no hashes. Preserve its differing originals instead
    # of assuming every name colliding with the new release was owned by it.
    $prefix = if ($legacy) { '.legacy-backup-' } else { '.rollback-' }
    $backup = [IO.Path]::Combine($root,$prefix+[Guid]::NewGuid().ToString('N'))
    $saved = [Collections.Generic.List[string]]::new()
    $written = [Collections.Generic.List[string]]::new()
    $script:canRetry = $false
    try {
        foreach ($name in $replace) {
            if ($keepRuntime -and $reuse.ContainsKey($name)) { continue }
            Move-File (Target $root $name) (Target $backup $name)
            $saved.Add($name)
        }
        foreach ($name in $newFiles.Keys) {
            if ($keepRuntime -and $reuse.ContainsKey($name)) { continue }
            $destination = Target $root $name

            # Keep the extracted payload intact for rollback, retries and cross-volume copies.
            [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($destination))
            $out = [IO.File]::Open($destination,'CreateNew','Write','None')
            try {
                $written.Add($name)
                if ($name -eq $marker) { $out.Write($recordBytes,0,$recordBytes.Length) }
                else {
                    $source = [IO.File]::OpenRead((Target $Payload $name))
                    try { $source.CopyTo($out) } finally { $source.Dispose() }
                }
            } finally { $out.Dispose() }
            if ((Digest $destination) -ne $newFiles[$name]) { throw "Copy failed: $name" }
        }
        if ($install -and $UseRegistration) {
            try { Set-InstallRegistration $root $newFiles[$marker] }
            catch { $script:registrationFailed = $true; throw }
        }
    } catch {
        foreach ($name in $written) { [IO.File]::Delete((Target $root $name)) }
        foreach ($name in $saved) { Move-File (Target $backup $name) (Target $root $name) }
        Remove-EmptyParents $backup $saved
        Remove-EmptyParents $root $written
        try { [IO.Directory]::Delete($backup,$false) } catch {}
        if ($separate) { try { [IO.Directory]::Delete($root,$false) } catch {} }
        $script:canRetry = $true
        throw
    }
    foreach ($name in $saved) {
        try {
            if ($legacy -and (Digest (Target $backup $name)) -ne $newFiles[$name]) { continue }
            [IO.File]::Delete((Target $backup $name))
        } catch { Write-Warning "Retained backup: $backup" -WarningAction SilentlyContinue }
    }
    # Delete only empty parents of tracked files, never an arbitrary subtree.
    try {
        Remove-EmptyParents $backup $saved
        Remove-EmptyParents $root $saved
    } catch { # An obsolete empty directory may have become inaccessible after commit.
    }
    try { [IO.Directory]::Delete($backup,$false) } catch {}
}

if (![IO.Path]::IsPathRooted($InstallDir)) { throw 'Invalid install directory.' }
$redirected = $false
try {
    try { Invoke-FileTransaction $requested $false }
    catch {
        if (!$allowFallback -or !$canRetry -or $registrationFailed -or ![IO.Path]::IsPathRooted($FallbackDir)) { throw }
        Invoke-FileTransaction ([IO.Path]::GetFullPath($FallbackDir).TrimEnd($sep)) $true
        $redirected = $true
    }
} catch {
    if ($registrationFailed) { exit 14 }
    throw
}
if ($install) {
    if ($redirected) { [Console]::Write('F:') }
    [Console]::Write($newFiles[$marker])
}
exit 0
