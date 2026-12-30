# Offline WorkBuddy integration. The production composer owns a disposable
# marker. The production Hook gets simulated stdin, clock and bridge only.
param([string]$NodePath = 'node')
$ErrorActionPreference = 'Stop'
. (& (Join-Path $PSScriptRoot 'windows-composer-functions.ps1') -Names @(
  'Get-NativeVoiceValueHash','Get-ElementRuntimeId',
  'Start-WorkBuddyVoiceReceipt','Close-WorkBuddyVoiceReceipt','Read-WorkBuddyVoiceReceipt',
  'Test-WorkBuddyVoiceClear','Wait-WorkBuddyVoiceReceipt','Wait-NativeVoiceSubmitClear'
))
$hook = (Resolve-Path (Join-Path $PSScriptRoot '../bridge/hooks/workbuddy-pet-manager-hook.js')).Path
$script:clock = 0
$script:passed = 0
function Get-MonotonicMilliseconds { return $script:clock }
function Start-Sleep([int]$Milliseconds) {
  $script:clock += $Milliseconds
  if ($Milliseconds -le 0 -or $script:clock -gt 10000) { throw 'Unbounded simulated wait' }
}
function Assert-NativeVoiceComposer($state) { if ($script:changed) { throw 'Wrong editor' } }
function Get-BoundComposerRoot($state) { if ($script:other) { throw 'Wrong window' }; return 1 }
function Get-ComposerText($editor) {
  $script:reads++
  if ($script:reads -eq 2 -and $script:newText) { return @(1,'next') }
  return @(1,$script:value)
}
function Confirm-Proof($name, $ok) {
  if ($ok -isnot [bool] -or !$ok) { throw "Unexpected proof: $name" }
  $script:passed++
  Write-Output "PASS: $name"
}

# Run the checked-in Hook unchanged, including main() and stateForHook().
# Never import the live server or profile readers. Use host path conventions
# for the temporary directory even when simulating win32 on another OS.
$runner = @'
const [source, test, root] = process.argv.slice(2);
const fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const assert = require('node:assert/strict');
const dir = path.join(root, 'com.petmanager.desktop');
const file = path.join(dir, 'workbuddy-voice-v1.pending');
const before = fs.readFileSync(file, 'ascii');
const start = Number(before.slice(0, 13));
assert.ok(Number.isSafeInteger(start) && start > 0);
const opens = [];
let racing = false;
const localFs = {
  constants: fs.constants,
  lstatSync(name) {
    assert.ok(name === file || name === dir);
    return fs.lstatSync(name);
  },
  openSync(name, flags) {
    assert.equal(name, file);
    opens.push(flags);
    assert.equal(flags, fs.constants.O_RDWR | fs.constants.O_APPEND);
    return fs.openSync(name, flags);
  },
  fstatSync: fs.fstatSync, readSync: fs.readSync, closeSync: fs.closeSync,
  writeSync(...args) {
    // Both independent Hooks read the pending marker before either appends.
    if (test === 'race' && !racing) { racing = true; runHook(); }
    return fs.writeSync(...args);
  },
};
let posted = 0, finished = 0;
function runHook() {
  const entry = { exports: {} };
  const localRequire = id => {
    if (id === './server-config') return {
      postStateToRunningServer(body, options, done) {
        assert.equal(JSON.parse(body).agent_id, 'workbuddy');
        posted++;
        done();
      },
    };
    if (id === './workbuddy-display') return { hookDisplay(){}, readCompletionReceipt(){}, readSessionTitle(){} };
    if (id === 'node:fs') return localFs;
    if (id === 'node:path' || id === 'node:crypto') return require(id);
    throw Error('Unexpected dependency ' + id);
  };
  localRequire.main = entry;
  const stdin = new (require('node:events').EventEmitter)();
  const proc = {
    platform: 'win32', env: { LOCALAPPDATA: root }, stdin,
    uptime: () => test === 'old' ? 600 : 0.01,
    stdout: { write(s) { assert.equal(s, '{}\n'); } },
    exit(code) { assert.equal(code, 0); finished++; },
  };
  const now = start + 100;
  vm.runInNewContext(fs.readFileSync(source, 'utf8'), {
    require: localRequire, module: entry, process: proc, Buffer, setTimeout(){}, Date: { now: () => now },
  }, { filename: source, timeout: 2000, codeGeneration: { strings: false, wasm: false } });
  stdin.emit('data', Buffer.from(JSON.stringify({
    session_id: test === 'session' ? 'other' : 'one',
    hook_event_name: test === 'working' ? 'PreToolUse' : 'UserPromptSubmit',
    generation_id: test === 'missing' ? '' : 'turn',
    prompt: test === 'text' ? 'new' : '  existing \u4f60\u597d new  ',
  })));
  stdin.emit('end');
}
runHook();
const count = test === 'race' ? 2 : 1;
assert.equal(posted, count);
assert.equal(finished, count);
const expectedOpens = ['working','missing'].includes(test) ? 0 : count;
assert.deepEqual(opens, Array(expectedOpens).fill(fs.constants.O_RDWR | fs.constants.O_APPEND));
const added = ['match','race'].includes(test) ? '1'.repeat(count) : '';
assert.equal(fs.readFileSync(file, 'ascii'), before + added);
'@
function Invoke-SyntheticHook([string]$case) {
  $runner | & $NodePath --input-type=commonjs - $hook $case $tmp
  if ($LASTEXITCODE -ne 0) { throw "Synthetic Hook failed: $case" }
}
function Reset-Proof {
  Close-WorkBuddyVoiceReceipt $state
  $state.NativeVoiceSubmitAttempted = $false
  Start-WorkBuddyVoiceReceipt $state
  $state.NativeVoiceSubmitAttempted = $true
  if ((Read-WorkBuddyVoiceReceipt $state) -ne 48) { throw 'Fresh marker missing' }
}
function Test-RejectedProof($label) {
  # False rejects contradictory evidence. Null would permit the UIA fallback.
  $proof = Wait-WorkBuddyVoiceReceipt $state
  Confirm-Proof $label ($proof -is [bool] -and !$proof)
}
$previous = $env:LOCALAPPDATA
$tmp = Join-Path ([IO.Path]::GetTempPath()) ('composer-' + [Guid]::NewGuid().ToString('N'))
$dir = Join-Path $tmp 'com.petmanager.desktop'
$path = Join-Path $dir 'workbuddy-voice-v1.pending'
$state = @{
  Agent='workbuddy'; NativeUia=$true; NativeVoiceAppendOnly=$true; CurrentVisible=$true
  NativeVoiceWritten=$true; NativeVoiceOwnedRuntimeId='4.2'; ComposerRuntimeId='4.2'
  SessionId='one'; NativeVoiceOwnedValue='  existing 你好 new  '; Composer=[pscustomobject]@{}
}
$script:editorId = @(4,2)
$state.Composer | Add-Member ScriptMethod GetRuntimeId { return $script:editorId }
$script:value = ''
[void][IO.Directory]::CreateDirectory($dir)
try {
  $env:LOCALAPPDATA = $tmp
  $state.CurrentTask = $true
  Start-WorkBuddyVoiceReceipt $state
  Confirm-Proof ordinaryTaskSkipped (!(Test-Path -LiteralPath $path))
  $state.CurrentTask = $false
  Start-WorkBuddyVoiceReceipt $state
  Confirm-Proof armed ((Read-WorkBuddyVoiceReceipt $state) -eq 48)
  $copy = $state.Clone()
  $copy.VoiceReceipt = $null
  try {
    Start-WorkBuddyVoiceReceipt $copy
    Confirm-Proof exclusive (!$copy.VoiceReceipt)
  } finally { Close-WorkBuddyVoiceReceipt $copy }
  foreach ($case in 'working','text','session','missing','old') {
    Reset-Proof
    Invoke-SyntheticHook $case
    Confirm-Proof $case ((Read-WorkBuddyVoiceReceipt $state) -eq 48)
  }
  Confirm-Proof noReceiptFallback ($null -eq (Wait-WorkBuddyVoiceReceipt $state))
  Reset-Proof
  Invoke-SyntheticHook match
  $script:reads = 0
  $proof = Wait-NativeVoiceSubmitClear $state
  Confirm-Proof matchingPrompt ($proof -is [bool] -and $proof -and $script:reads -eq 2)
  $script:value = 'next'
  Test-RejectedProof nonempty
  $script:value = ''
  $script:reads = 0
  $script:newText = $true
  Test-RejectedProof unstable
  $script:newText = $false
  $script:changed = $true
  Test-RejectedProof editorChanged
  $script:changed = $false
  $script:other = $true
  Test-RejectedProof focusLost
  $script:other = $false
  $script:editorId = @(4,3)
  Test-RejectedProof runtimeChanged
  $script:editorId = @(4,2)
  Reset-Proof
  Invoke-SyntheticHook match
  Invoke-SyntheticHook match
  Test-RejectedProof ambiguous
  Reset-Proof
  Invoke-SyntheticHook race
  Test-RejectedProof overlappingHooks
  Close-WorkBuddyVoiceReceipt $state
  Confirm-Proof cleanup (!(Test-Path -LiteralPath $path))
  $state.SessionId = ''
  Reset-Proof
  Invoke-SyntheticHook match
  Confirm-Proof currentVoice (Wait-WorkBuddyVoiceReceipt $state)
} finally {
  Close-WorkBuddyVoiceReceipt $state
  $env:LOCALAPPDATA = $previous
  [IO.Directory]::Delete($dir)
  [IO.Directory]::Delete($tmp)
}
if ($script:passed -ne 19) { throw 'WorkBuddy receipt test coverage changed' }
Write-Output "WorkBuddy receipt checks passed: $script:passed"
