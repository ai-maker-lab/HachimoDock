# Run in a fresh PowerShell: pwsh -NoProfile -File windows-composer-tray-semantic.ps1
# Load only the wake state machine from the embedded script. Every OS boundary
# below is synthetic. No production launcher, UI automation or input code runs.
param([string]$Source = (Join-Path $PSScriptRoot '../src/codex_composer.rs'))
$ErrorActionPreference = 'Stop'

$sourceText = [IO.File]::ReadAllText((Resolve-Path $Source))
$scriptText = [regex]::Match($sourceText,'(?s)const SCRIPT: &str = r#"(.*?)"#;').Groups[1].Value
$native = [regex]::Match($scriptText,'(?ms)^  public static IntPtr\[\] VoiceMainWindows\(.*?(?=^  public static IntPtr FindBestAgentWindow\()').Value
$miniTitle = [regex]::Match($scriptText,'(?ms)^  public static bool MiniMaxWindowTitle\(.*?^  \}').Value
if (!$native -or !$miniTitle -or ($native + $miniTitle) -match 'DllImport|extern ') { throw 'Unexpected production window helpers' }
$native += $miniTitle
$mock = @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Text;

public static class CodexVoiceNative {
  public static int Now, Initial, ReadyAt, Restores, RestoredAt, Activations;
  public static string Scenario, Title = "WorkBuddy";
  public static readonly IntPtr Main = new IntPtr(201);
  public static bool Changed { get { return Now >= 80; } }
  public static int State {
    get {
      if (Now >= ReadyAt) return 0;
      if (Changed && Scenario == "to-shell") return 3;
      return Initial;
    }
  }

  /* native */

  // Top-level fixture includes a popup, tool, nonactivating window, a different
  // class, a floating ball and a matching window in another Windows session.
  struct RECT { public int Left, Top, Right, Bottom; }
  static bool EnumWindows(Func<IntPtr, IntPtr, bool> visit, IntPtr unused) {
    if (Scenario != "no-window")
      visit(Changed && Scenario == "new-handle" ? new IntPtr(203) : Main, unused);
    if (Scenario == "multiple" || (Changed && Scenario == "second-window"))
      visit(new IntPtr(202), unused);
    for (int id = 204; id <= 209; ++id) visit(new IntPtr(id), unused);
    return true;
  }
  static IntPtr GetWindow(IntPtr h, uint cmd) {
    return (int)h == 204 && cmd == 4 ? Main : IntPtr.Zero;
  }
  static int GetWindowLong(IntPtr h, int index) {
    if (index != -20) return 0;
    return (int)h == 205 ? 0x80 : (int)h == 206 ? 0x08000000 : 0;
  }
  static void GetClassName(IntPtr h, StringBuilder name, int size) {
    name.Append((int)h == 207 ? "Chrome_WidgetWin_0" : "Chrome_WidgetWin_1");
  }
  static bool GetWindowRect(IntPtr h, out RECT rect) {
    bool small = IsIconic(h) || (int)h == 208;
    rect = new RECT { Left=0, Top=0, Right=small?157:960, Bottom=small?25:680 };
    return true;
  }
  public static int GetWindowProcessId(IntPtr h) {
    if ((int)h == 209) return 103;
    if (h == Main && Changed && Scenario == "new-owner") return 102;
    if ((int)h == 301 && Scenario == "foreign-renderer") return 102;
    return 101;
  }
  static bool IsWindow(IntPtr h) { return h == Main && !(Changed && Scenario == "destroyed"); }
  static bool IsIconic(IntPtr h) { return h == Main && State == 1; }
  static bool IsWindowVisible(IntPtr h) {
    if ((int)h == 301) return Scenario != "hidden-renderer";
    return h == Main && State != 2;
  }
  static IntPtr[] FindChildWindowsByClass(IntPtr h, string name) {
    return h == Main && name == "Chrome_RenderWidgetHostHWND" && State == 0
      ? new [] { new IntPtr(301) } : new IntPtr[0];
  }
  static void GetWindowText(IntPtr h, StringBuilder title, int size) {
    title.Append(Scenario == "wrong-title" ? "Not WorkBuddy" : Title);
  }
  static bool IsWindowEnabled(IntPtr h) { return h == Main && Scenario != "blocked"; }
  public static bool RestoreWindow(IntPtr h) {
    if (h != Main) throw new Exception("Wrong restore handle");
    RestoredAt = Now;
    ++Restores;
    return true;
  }
  public static bool ActivateWindow(IntPtr h) {
    if (h != Main) throw new Exception("Wrong activation handle");
    ++Activations;
    return true;
  }
}

public class MockVoiceProcess {
  public int Id, SessionId;
  public DateTime StartTime;
  public string ProcessName = "WorkBuddy-app";
  public MockVoiceProcess(int id, int session) {
    Id = id;
    SessionId = session;
    StartTime = new DateTime(2026,1,1);
    if (CodexVoiceNative.Changed && CodexVoiceNative.Scenario == "pid-reused")
      StartTime = StartTime.AddSeconds(1);
  }
  public void Refresh() {}
  public bool HasExited {
    get { return CodexVoiceNative.Changed && CodexVoiceNative.Scenario == "exited"; }
  }
  public IntPtr MainWindowHandle {
    get {
      if (Id != 101 || CodexVoiceNative.State == 2) return IntPtr.Zero;
      if (CodexVoiceNative.Changed && CodexVoiceNative.Scenario == "different-main")
        return new IntPtr(203);
      return CodexVoiceNative.Main;
    }
  }
}
'@
Add-Type -TypeDefinition ($mock.Replace('/* native */', $native))

$sessionId = [System.Diagnostics.Process]::GetCurrentProcess().SessionId
function Get-Process([string[]]$Name, [int]$Id) {
  if ([CodexVoiceNative]::Scenario -eq 'no-process') { return }
  # Owner, renderer without a main window, and a peer in another Windows session.
  if ($Name -contains 'WorkBuddy-app' -or $Id -eq 101) {
    $ownerSession = $sessionId
    if ([CodexVoiceNative]::Scenario -eq 'foreign' -or
        ([CodexVoiceNative]::Changed -and [CodexVoiceNative]::Scenario -eq 'session-changed')) { $ownerSession++ }
    [MockVoiceProcess]::new(101, $ownerSession)
  }
  if ($Name) {
    [MockVoiceProcess]::new(102, $sessionId)
    [MockVoiceProcess]::new(103, $sessionId + 1)
  }
}
function Get-MonotonicMilliseconds { return [CodexVoiceNative]::Now }
function Start-Sleep([int]$Milliseconds) {
  [CodexVoiceNative]::Now += $Milliseconds
  if ($Milliseconds -le 0 -or [CodexVoiceNative]::Now -gt 5000) {
    throw 'Unbounded wake loop'
  }
}
# This suite drives WorkBuddy only, so a stray MiniMax validation must fail.
function Assert-MiniMaxProcess { throw 'Unexpected MiniMax validation on WorkBuddy wake' }
function Request-TrayPage([string]$agent, $owner) {
  $script:requests++
  $script:requestedAt = [CodexVoiceNative]::Now
  if ($args.Count -or $agent -ne 'workbuddy' -or $owner.Id -ne 101 -or $owner.SessionId -ne $sessionId) {
    $script:invalidRequest = $true
    throw 'Unexpected launcher target or extra arguments'
  }
  if ([CodexVoiceNative]::Scenario -eq 'launch-error') { throw 'Synthetic launch exception' }
  return [CodexVoiceNative]::Scenario -ne 'no-launcher'
}

$tokens = $null
$errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseInput($scriptText,[ref]$tokens,[ref]$errors)
if ($errors.Count) { throw "Embedded PowerShell parse error: $($errors[0].Message)" }
$helpers = 'Get-VoiceProcesses','Get-UniqueVoiceOwner','Assert-VoiceWindowIdentity','Restore-VoicePage'
$allowed = $helpers + @('Get-Process','Where-Object','ForEach-Object','Start-Sleep',
                        'Request-TrayPage','Get-MonotonicMilliseconds','Assert-MiniMaxProcess')
foreach ($name in $helpers) {
  $helper = $ast.Find({param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq $name},$true)
  if (!$helper) { throw "Missing production helper $name" }
  foreach ($cmd in $helper.FindAll({param($n) $n -is [System.Management.Automation.Language.CommandAst]},$true)) {
    if ($cmd.GetCommandName() -notin $allowed) { throw "Unexpected dependency: $($cmd.Extent.Text)" }
  }
  . ([scriptblock]::Create($helper.Extent.Text))
}

$script:passed = 0
function Test-Wake($case, $initial, $readyAt, $expected, $launches, $restores = 0, $activations = 0) {
  [CodexVoiceNative]::Scenario = $case
  [CodexVoiceNative]::Initial = $initial
  [CodexVoiceNative]::ReadyAt = $readyAt
  [CodexVoiceNative]::Now = 0
  [CodexVoiceNative]::Restores = 0
  [CodexVoiceNative]::Activations = 0
  $script:requests = 0
  $script:requestedAt = -1
  $script:invalidRequest = $false
  $actual = 'skip'
  try {
    $result = @(Restore-VoicePage 'workbuddy' @('WorkBuddy','WorkBuddy-app'))
    if ($result.Count -eq 1 -and $result[0].Id -eq 101 -and
        $result[0].MainWindowHandle -eq [CodexVoiceNative]::Main -and
        [CodexVoiceNative]::Now -ge $readyAt) { $actual = 'ready' }
    elseif ($result.Count) { $actual = 'unexpected output or premature readiness' }
  } catch {
    # A missing stub, binding error or unexpected command is never a safe rejection.
    if ($_.CategoryInfo.Category -ne 'OperationStopped' -or
        $_.ScriptStackTrace -notmatch '^[^\r\n]*\b(Restore-VoicePage|Assert-VoiceWindowIdentity|Get-UniqueVoiceOwner)\b') { throw }
    $actual = 'reject'
  }
  $elapsed = [CodexVoiceNative]::Now
  if ($script:invalidRequest -or $actual -ne $expected -or $script:requests -ne $launches -or
      [CodexVoiceNative]::Restores -ne $restores -or [CodexVoiceNative]::Activations -ne $activations) {
    throw "$case got $actual at $elapsed ms, requests=$script:requests restores=$([CodexVoiceNative]::Restores) activations=$([CodexVoiceNative]::Activations)"
  }
  if ($case -eq 'hidden' -and $script:requestedAt -ne 0) { throw 'Hidden tray wake was delayed' }
  if ($case -eq 'slow-hidden' -and [CodexVoiceNative]::RestoredAt -lt 1200) { throw 'Restored before tray grace period' }
  if ($case -eq 'delayed' -and $script:requestedAt -lt 550) { throw 'Launched before renderer grace period' }
  if ($case -eq 'timeout' -and ($elapsed -lt 3800 -or $elapsed -gt 3900)) { throw "Wrong timeout: $elapsed" }
  $script:passed++
}

# Initial state: 0 ready, 1 minimized, 2 hidden, 3 visible without renderer.
Test-Wake 'visible'       0    0 ready  0
Test-Wake 'no-process'    2   80 reject 0
Test-Wake 'no-window'     2   80 skip   0
Test-Wake 'foreign'       2   80 skip   0
Test-Wake 'hidden'        2   80 ready  1
Test-Wake 'slow-hidden'   2 1800 ready  1 1
Test-Wake 'to-shell'      2 1800 ready  1 0 1
Test-Wake 'to-shell'      1  360 ready  0 1 1
Test-Wake 'minimized'     1   80 ready  0 1
Test-Wake 'covered'       3  200 ready  0 0 1
Test-Wake 'delayed'       3  800 ready  1 0 1
Test-Wake 'timeout'       3 9999 reject 1 0 1
Test-Wake 'blocked'       2   80 reject 0
Test-Wake 'wrong-title'   2   80 reject 0
Test-Wake 'no-launcher'   2   80 reject 1
Test-Wake 'launch-error'  2   80 reject 1
Test-Wake 'timeout'       2 9999 reject 1 1
Test-Wake 'near-limit'    3 3760 ready  1 0 1
Test-Wake 'timeout'       3 3800 reject 1 0 1
Test-Wake 'foreign-renderer' 0 0 reject 1 0 1
Test-Wake 'hidden-renderer'  0 0 reject 1 0 1
Test-Wake 'multiple'      2   80 reject 0
Test-Wake 'multiple'      0    0 reject 0
foreach ($case in 'second-window','new-handle','different-main','new-owner','destroyed','exited','pid-reused','session-changed') {
  Test-Wake $case 2 80 reject 1
}
# A window can change during the grace period, or between the first tray
# request and the one permitted ShowWindow fallback. No action on a new owner.
foreach ($case in 'second-window','new-handle','pid-reused','session-changed') {
  Test-Wake $case 3 800 reject 0 0 1
  Test-Wake $case 2 1800 reject 1
}
[CodexVoiceNative]::Scenario = 'title'
foreach ($test in @(
  @('mimocode','Xiaomi MiMo',$true),
  @('mimocode','Xiaomi MiMo Help',$false),
  @('deepseek-harness','Chat - DeepSeek Harness',$true),
  @('deepseek-harness','DeepSeek Harness Settings',$false),
  @('workbuddy','',$false)
)) {
  [CodexVoiceNative]::Title = $test[1]
  if ([CodexVoiceNative]::CanWakeVoiceWindow([CodexVoiceNative]::Main,$test[0]) -ne $test[2]) {
    throw "Unexpected title policy for $($test[0])"
  }
  $script:passed++
}
# Inspect (never invoke) the actual UI entry points. Only current_voice at
# begin opts in. Task resolution and editor revalidation omit that argument.
function Get-Calls($name) {
  $ast.FindAll({param($n) $n -is [System.Management.Automation.Language.CommandAst] -and
                           $n.GetCommandName() -eq $name},$true)
}
$wakeCalls = @(Get-Calls 'Restore-VoicePage')
if ($wakeCalls.Count -ne 2 -or @(Get-Calls 'Request-TrayPage').Count -ne 1) {
  throw 'Unexpected tray wake entry point'
}
foreach ($call in $wakeCalls) {
  $guard = $call.Parent.Parent.Parent
  if ($guard -isnot [System.Management.Automation.Language.IfStatementAst] -or
      $guard.Clauses[0].Item1.Extent.Text -ne '$initialVoice' -or $guard.ElseClause) {
    throw 'Wake call is not guarded by initialVoice'
  }
  $script:passed++
}
foreach ($name in 'Get-CurrentVisibleTarget','Get-WorkBuddyTarget') {
  $fn = $ast.Find({param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq $name},$true)
  $arg = $fn.Parameters[-1]
  if ($arg.Name.VariablePath.UserPath -ne 'initialVoice' -or $arg.DefaultValue.Extent.Text -ne '$false') {
    throw "$name must not wake the tray by default"
  }
  $optIn = @(Get-Calls $name | Where-Object { $_.CommandElements.Count -gt 3 })
  $expected = if ($name -eq 'Get-WorkBuddyTarget') { '$initialVoice' } else { '($purpose -eq ''current_voice'')' }
  if ($optIn.Count -ne 1 -or $optIn[0].CommandElements[3].Extent.Text -ne $expected) {
    throw "Unexpected $name call requesting tray wake"
  }
  $script:passed++
}
Write-Output "Tray wake checks passed: $script:passed"
