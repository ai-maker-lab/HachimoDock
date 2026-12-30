# Exercise the real Import-VoiceUia + inline fallback in isolated processes.
# Pass absolute -Source codex_composer.rs and -Library Hachimodock.VoiceUIA.dll.
# No UI Automation, native input call, or other part of the helper is run.
[CmdletBinding()]
param(
  [Parameter(Mandatory=$true)][string]$Source,
  [Parameter(Mandatory=$true)][string]$Library,
  [string]$Case,
  [string]$Fixture
)
$ErrorActionPreference = 'Stop'
foreach ($path in @($Source,$Library)) {
  if (![IO.Path]::IsPathRooted($path) -or ![IO.File]::Exists($path)) { throw 'Expected two absolute input file paths' }
}
function Get-Digest([byte[]]$Bytes) {
  $sha = [Security.Cryptography.SHA256]::Create()
  try { return [BitConverter]::ToString($sha.ComputeHash($Bytes)).Replace('-','').ToLowerInvariant() }
  finally { $sha.Dispose() }
}
$bytes = [IO.File]::ReadAllBytes($Library)
$hash = Get-Digest $bytes
$leaf = 'Hachimodock.VoiceUIA.dll'
$tests = [ordered]@{
  match='dll'
  missing='source'
  noDirectory='source'
  relative='source'
  noHash='source'
  uppercase='source'
  malformed='source'
  wrongHash='source'
  modified='source'
  invalidImage='dll,source'
  loaderError='dll,source'
}
if ([IO.Path]::DirectorySeparatorChar -eq '/') { $tests['symlink']='source' }

if (!$Case) {
  # A loaded assembly cannot be unloaded by Windows PowerShell. Launch a new
  # host for each case, then release its disposable DLL copy after it exits.
  $hostExe = [Diagnostics.Process]::GetCurrentProcess().MainModule.FileName
  $root = [IO.Path]::Combine([IO.Path]::GetTempPath(), 'voice uia [test] '+[Guid]::NewGuid().ToString('N'))
  [void][IO.Directory]::CreateDirectory($root)
  $dll = [IO.Path]::Combine($root,$leaf)
  try {
    $rows = foreach ($id in $tests.Keys) {
      if ($id -eq 'symlink') {
        [void][IO.File]::CreateSymbolicLink($dll,$Library)
      } elseif ($id -eq 'invalidImage') {
        [IO.File]::WriteAllBytes($dll,[Text.Encoding]::UTF8.GetBytes('Invalid managed image'))
      } elseif ($id -eq 'modified') {
        [byte[]]$copy = $bytes.Clone()
        $copy[$copy.Length-1] = $copy[$copy.Length-1] -bxor 1
        [IO.File]::WriteAllBytes($dll,$copy)
      } elseif ($id -ne 'missing') {
        [IO.File]::WriteAllBytes($dll,$bytes)
      }
      try {
        $raw = & $hostExe -NoLogo -NoProfile -NonInteractive -File $PSCommandPath -Source $Source -Library $Library -Case $id -Fixture $root
        if ($LASTEXITCODE -ne 0 -or @($raw).Count -ne 1) { throw "Voice loader case failed $id" }
        $row = $raw | ConvertFrom-Json
        if ($row.case -cne $id -or $row.trace -cne $tests[$id] -or $row.dllSha256 -cne $hash) { throw "Unexpected loader trace $id" }
        $row
      } finally { [IO.File]::Delete($dll) }
    }
    foreach ($row in $rows) {
      if ($row.apiSha256 -cne $rows[0].apiSha256 -or $row.sourceSha256 -cne $rows[0].sourceSha256) {
        throw ('Precompiled public API differs from the production fallback in '+$row.case)
      }
    }
    if ((Get-Digest ([IO.File]::ReadAllBytes($Library))) -cne $hash) { throw 'Library changed during tests' }
    [ordered]@{
      passed=$rows.Count
      hostVersion=$PSVersionTable.PSVersion.ToString()
      sourceSha256=$rows[0].sourceSha256
      dllSha256=$hash
      apiSha256=$rows[0].apiSha256
      cases=@($rows | Select-Object case,trace)
    } | ConvertTo-Json -Depth 4
  } finally {
    [IO.File]::Delete($dll)
    [IO.Directory]::Delete($root)
  }
  return
}
if (!$tests.Contains($Case) -or ![IO.Path]::IsPathRooted($Fixture)) { throw 'Invalid fixture' }

# Use parser boundaries around the production code. Exclude the helper's
# control loop, Windows-specific assembly loads and all device commands.
$lf = [string][char]10
$text = [IO.File]::ReadAllText($Source).Replace(([string][char]13 + $lf),$lf)
$marker = $lf+'function Import-VoiceUia {'
$start = $text.IndexOf($marker,[StringComparison]::Ordinal)
if ($start -lt 0 -or $text.LastIndexOf($marker,[StringComparison]::Ordinal) -ne $start) { throw 'Expected one voice loader' }
$stop = $text.IndexOf(($lf+"Write-ComposerProgress 'ready_runtime'"),$start,[StringComparison]::Ordinal)
if ($stop -le $start) { throw 'Voice loader boundary missing' }
$block = $text.Substring($start,$stop-$start)
$tokens = $null
$errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseInput($block,[ref]$tokens,[ref]$errors)
$parts = $ast.EndBlock.Statements
if ($errors.Count -ne 0 -or $parts.Count -ne 2 -or
    $parts[0] -isnot [System.Management.Automation.Language.FunctionDefinitionAst] -or
    $parts[0].Name -cne 'Import-VoiceUia' -or
    $parts[1] -isnot [System.Management.Automation.Language.IfStatementAst]) {
  throw 'Unexpected production voice loader structure'
}
$marker = 'Add-Type @"'+$lf
$i = $block.IndexOf($marker,[StringComparison]::Ordinal)
if ($i -lt 0 -or $block.LastIndexOf($marker,[StringComparison]::Ordinal) -ne $i) { throw 'Expected one source fallback' }
$i += $marker.Length
$j = $block.IndexOf(($lf+'"@'),$i,[StringComparison]::Ordinal)
$cs = $block.Substring($i,$j-$i)
if (!$cs.Contains('VoiceMatches(') -or $cs.Contains('$') -or $cs.Contains([char]96)) { throw 'Unexpected C# source content' }
$sourceHash = Get-Digest ([Text.Encoding]::UTF8.GetBytes($cs))
$expectedFile = [IO.Path]::Combine($Fixture,$leaf)
$env:HACHIMODOCK_VOICE_BIN = $Fixture
$env:HACHIMODOCK_VOICE_SHA256 = $hash
switch ($Case) {
  noDirectory { $env:HACHIMODOCK_VOICE_BIN = $null }
  relative {
    [Environment]::CurrentDirectory = [IO.Path]::GetDirectoryName($Fixture)
    $env:HACHIMODOCK_VOICE_BIN = [IO.Path]::GetFileName($Fixture)
  }
  noHash { $env:HACHIMODOCK_VOICE_SHA256 = $null }
  uppercase { $env:HACHIMODOCK_VOICE_SHA256 = $hash.ToUpperInvariant() }
  malformed { $env:HACHIMODOCK_VOICE_SHA256 = 'zz'+$hash.Substring(2) }
  wrongHash { $env:HACHIMODOCK_VOICE_SHA256 = ('0'*64) }
  invalidImage { $env:HACHIMODOCK_VOICE_SHA256 = Get-Digest ([IO.File]::ReadAllBytes($expectedFile)) }
}
$script:trace = [Collections.Generic.List[string]]::new()
$script:realAddType = Get-Command Add-Type -CommandType Cmdlet
# Record both branches, forwarding the original arguments to the actual
# Add-Type cmdlet. Inject one terminating error to cover the loader catch.
function Add-Type {
  [CmdletBinding()]
  param([string]$LiteralPath,[Parameter(Position=0)][string]$TypeDefinition)
  if ($PSBoundParameters.ContainsKey('LiteralPath')) {
    $script:trace.Add('dll')
    if ($LiteralPath -cne $expectedFile) { throw 'Unexpected library path' }
    if ($Case -eq 'loaderError') { throw 'Injected load failure' }
  } else {
    $script:trace.Add('source')
    if ($TypeDefinition -cne $cs) { throw 'Fallback compiled different C#' }
  }
  & $script:realAddType @PSBoundParameters
}
$out = @(& ([scriptblock]::Create($block)))
$actual = $script:trace -join ','
if ($actual -cne $tests[$Case] -or $out.Count -ne 0) { throw "Wrong loader behavior in $Case ($actual)" }
$assembly = [WorkBuddyUia].Assembly
if ($assembly -ne [CodexVoiceNative].Assembly -or $assembly -ne [WorkBuddyUiaElement].Assembly -or
    ![WorkBuddyUia].GetMethod('VoiceMatches') -or ![CodexVoiceNative].GetMethod('VoiceMainWindows')) { throw 'Incomplete voice types' }
if ($Case -eq 'match') {
  if ($assembly.GetName().Name -cne 'Hachimodock.VoiceUIA' -or
      (Get-Digest ([IO.File]::ReadAllBytes($assembly.Location))) -cne $hash) { throw 'Precompiled DLL not used' }
} elseif ($assembly.GetName().Name -ceq 'Hachimodock.VoiceUIA') { throw 'Unexpected use of cached DLL' }
$api = foreach ($type in $assembly.GetExportedTypes()) {
  $type.FullName
  foreach ($member in $type.GetMembers([Reflection.BindingFlags]'Public,Static,Instance,DeclaredOnly')) {
    $type.FullName+' '+$member.MemberType.ToString()+' '+$member.ToString()
  }
}
$apiHash = Get-Digest ([Text.Encoding]::UTF8.GetBytes((($api | Sort-Object) -join $lf)))
[ordered]@{case=$Case;trace=$actual;sourceSha256=$sourceHash;dllSha256=$hash;apiSha256=$apiHash} | ConvertTo-Json -Compress
