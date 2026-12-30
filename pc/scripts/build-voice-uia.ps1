# Compile the inline C# only. Never evaluate the source file or run the composer.
# Windows PowerShell 5.1 uses the system .NET Framework compiler. Cross builds
# use pwsh 7 + Roslyn and a pinned, local reference package (no network calls).
# https://api.nuget.org/v3-flatcontainer/microsoft.netframework.referenceassemblies.net48/1.0.3/microsoft.netframework.referenceassemblies.net48.1.0.3.nupkg
[CmdletBinding()]
param(
  [Parameter(Mandatory=$true)][string]$Source,
  [Parameter(Mandatory=$true)][string]$Output,
  [string]$ReferencePackage = $env:HACHIMODOCK_NET48_NUPKG
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2.0

function Assert-Absolute([string]$Path) {
  if (![IO.Path]::IsPathRooted($Path) -or
      ([IO.Path]::DirectorySeparatorChar -eq '\' -and $Path -notmatch '^(?:[a-z]:[\\/]|\\\\)')) {
    throw 'Voice compiler requires absolute filesystem paths'
  }
}
function Get-Digest([byte[]]$Bytes) {
  $h = [Security.Cryptography.SHA256]::Create()
  try { return [BitConverter]::ToString($h.ComputeHash($Bytes)).Replace('-','').ToLowerInvariant() }
  finally { $h.Dispose() }
}
function Read-NativeSource([string]$Path) {
  $lf = [string][char]10
  $text = [IO.File]::ReadAllText($Path,[Text.UTF8Encoding]::new($false,$true)).Replace(([string][char]13 + $lf),$lf)
  $marker = 'Add-Type @"' + $lf
  $pos = $text.IndexOf($marker,[StringComparison]::Ordinal)
  if ($pos -lt 0 -or $pos -ne $text.LastIndexOf($marker,[StringComparison]::Ordinal)) {
    throw 'Expected one inline voice Add-Type block'
  }
  $start = $pos + $marker.Length
  $end = $text.IndexOf(($lf + '"@'),$start,[StringComparison]::Ordinal)
  if ($end -lt $start) { throw 'Unterminated inline voice Add-Type block' }
  $cs = $text.Substring($start,$end-$start)
  if ($cs.Contains('$') -or $cs.Contains([char]96) -or $cs.Contains([char]13) -or
      !$cs.Contains('class CodexVoiceNative') -or !$cs.Contains('class WorkBuddyUia') -or !$cs.Contains('VoiceMatches(')) {
    throw 'Unexpected or interpolated inline voice C# source'
  }
  return $cs
}
function Build-Framework([string]$Code,[string]$Dir) {
  $fx = [IO.Path]::Combine([Environment]::GetFolderPath('Windows'),'Microsoft.NET','Framework64','v4.0.30319')
  $csc = [IO.Path]::Combine($fx,'csc.exe')
  if (![IO.File]::Exists($csc)) { throw 'Windows .NET Framework 4.x compiler missing' }
  # The legacy compiler cannot emit deterministic output. Pin the actual bytes
  # in the parent build and never reuse an expected hash from a different host.
  $work = [IO.Path]::Combine($Dir,'voice-compile-'+[Guid]::NewGuid().ToString('N'))
  $src = [IO.Path]::Combine($work,'VoiceUIA.cs')
  $lib = [IO.Path]::Combine($work,'Hachimodock.VoiceUIA.dll')
  [void][IO.Directory]::CreateDirectory($work)
  try {
    [IO.File]::WriteAllText($src,$Code,[Text.UTF8Encoding]::new($true))
    $flags = @('/nologo','/noconfig','/nostdlib+','/target:library','/optimize+','/debug-','/platform:anycpu',"/out:$lib")
    foreach ($name in 'mscorlib.dll','System.dll','System.Core.dll') { $flags += '/reference:' + [IO.Path]::Combine($fx,$name) }
    $report = & $csc @flags $src
    if ($LASTEXITCODE -ne 0 -or ![IO.File]::Exists($lib)) { throw ('C# compilation failed ' + ($report -join ' ')) }
    return ,([IO.File]::ReadAllBytes($lib))
  } finally {
    [IO.File]::Delete($src)
    [IO.File]::Delete($lib)
    [IO.Directory]::Delete($work)
  }
}
function Build-Roslyn([string]$Code,[string]$Package) {
  if (!$Package) { throw 'Set HACHIMODOCK_NET48_NUPKG to the local net48 1.0.3 reference package' }
  Assert-Absolute $Package
  $bytes = [IO.File]::ReadAllBytes($Package)
  if ((Get-Digest $bytes) -cne '8a7e348538e7eb91351696911689f49e3d4f63f8bab517432bbe159b8b1104a2') {
    throw 'Unexpected Microsoft.NETFramework.ReferenceAssemblies.net48 1.0.3 package hash'
  }
  $inputStream = [IO.MemoryStream]::new($bytes,$false)
  $archive = [IO.Compression.ZipArchive]::new($inputStream,[IO.Compression.ZipArchiveMode]::Read)
  try {
    [Microsoft.CodeAnalysis.MetadataReference[]]$refs = foreach ($name in 'mscorlib.dll','System.dll','System.Core.dll') {
      $entry = $archive.GetEntry('build/.NETFramework/v4.8/'+$name)
      if (!$entry) { throw 'Missing framework reference' }
      $stream = $entry.Open()
      $meta = [IO.MemoryStream]::new()
      try {
        $stream.CopyTo($meta)
        $meta.Position = 0
        [Microsoft.CodeAnalysis.MetadataReference]::CreateFromStream($meta)
      } finally { $stream.Dispose(); $meta.Dispose() }
    }
  } finally { $archive.Dispose(); $inputStream.Dispose() }
  $parse = [Microsoft.CodeAnalysis.CSharp.CSharpParseOptions]::Default.WithLanguageVersion([Microsoft.CodeAnalysis.CSharp.LanguageVersion]::CSharp5)
  $tree = [Microsoft.CodeAnalysis.CSharp.CSharpSyntaxTree]::ParseText($Code,$parse,'VoiceUIA.cs',[Text.Encoding]::UTF8)
  $opts = [Microsoft.CodeAnalysis.CSharp.CSharpCompilationOptions]::new([Microsoft.CodeAnalysis.OutputKind]::DynamicallyLinkedLibrary)
  $opts = $opts.WithDeterministic($true).WithOptimizationLevel([Microsoft.CodeAnalysis.OptimizationLevel]::Release).WithConcurrentBuild($false)
  $opts = $opts.WithPlatform([Microsoft.CodeAnalysis.Platform]::AnyCpu)
  $compilation = [Microsoft.CodeAnalysis.CSharp.CSharpCompilation]::Create('Hachimodock.VoiceUIA',[Microsoft.CodeAnalysis.SyntaxTree[]]@($tree),$refs,$opts)
  $buf = [IO.MemoryStream]::new()
  try {
    $result = $compilation.Emit($buf)
    if (!$result.Success) { throw ('Roslyn compilation failed ' + ($result.Diagnostics -join ' ')) }
    return ,$buf.ToArray()
  } finally { $buf.Dispose() }
}
Assert-Absolute $Source
Assert-Absolute $Output
if ([IO.Path]::GetExtension($Output) -ine '.dll' -or $Source -ieq $Output) { throw 'Expected a separate DLL output path' }
$cs = Read-NativeSource $Source
$sourceHash = Get-Digest ([Text.Encoding]::UTF8.GetBytes($cs))
if ($PSVersionTable.PSEdition -eq 'Desktop') {
  $compiler = 'Framework64/v4.0.30319/csc'
  [byte[]]$dll = Build-Framework $cs ([IO.Path]::GetDirectoryName($Output))
} else {
  $compiler = 'Roslyn/' + [Microsoft.CodeAnalysis.CSharp.CSharpCompilation].Assembly.GetName().Version.ToString()
  [byte[]]$dll = Build-Roslyn $cs $ReferencePackage
}
# Metadata/type loading only. Do not instantiate UI Automation or call native APIs.
$assembly = [Reflection.Assembly]::Load($dll)
if ($assembly.GetName().Name -cne 'Hachimodock.VoiceUIA' -or $assembly.ImageRuntimeVersion -cne 'v4.0.30319') { throw 'Unexpected CLR metadata' }
$references = @($assembly.GetReferencedAssemblies() | Sort-Object Name | ForEach-Object { $_.FullName })
if ($references.Count -ne 3) { throw 'Unexpected number of voice library references' }
foreach ($name in 'mscorlib','System','System.Core') {
  if ($references -cnotcontains ($name+', Version=4.0.0.0, Culture=neutral, PublicKeyToken=b77a5c561934e089')) {
    throw ('Unexpected voice framework reference for '+$name)
  }
}
$types = @($assembly.GetExportedTypes() | ForEach-Object { $_.FullName } | Sort-Object)
foreach ($name in 'CodexVoiceNative','WorkBuddyUia','WorkBuddyUiaElement') {
  if ($types -cnotcontains $name) { throw ('Missing public type '+$name) }
}
if (!$assembly.GetType('WorkBuddyUia').GetMethod('VoiceMatches') -or
    !$assembly.GetType('CodexVoiceNative').GetMethod('VoiceMainWindows')) { throw 'Voice API missing' }
$hash = Get-Digest $dll
if (![IO.File]::Exists($Output) -or (Get-Digest ([IO.File]::ReadAllBytes($Output))) -cne $hash) {
  [IO.File]::WriteAllBytes($Output,$dll)
}
if ((Get-Digest ([IO.File]::ReadAllBytes($Output))) -cne $hash) { throw 'Voice DLL output changed' }
[ordered]@{sourceSha256=$sourceHash;dllSha256=$hash;compiler=$compiler;references=$references;types=$types;bytes=$dll.Length} | ConvertTo-Json -Depth 3 -Compress
