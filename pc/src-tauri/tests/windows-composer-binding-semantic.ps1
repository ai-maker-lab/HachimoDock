# Run under pwsh in a fresh process. All windows, UIA elements, time and
# actions are simulated. No desktop assembly, process launch or keyboard input.
$ErrorActionPreference = 'Stop'
. (& (Join-Path $PSScriptRoot 'windows-composer-functions.ps1') -Names @(
  'Get-UniqueVoiceOwner','Assert-VoiceWindowIdentity','Assert-RetainedVoiceBinding',
  'Get-NativeVoiceValueHash','Get-ComposerProperty','Normalize-Label','Test-FiniteWindowRectangle','Get-ElementRuntimeId',
  'Assert-ComposerHasText','Assert-DeepSeekDraft','Test-DeepSeekCommand','Invoke-DeepSeekVoiceSubmit',
  'Invoke-SendButton'
))

Add-Type -TypeDefinition @'
using System;
namespace System.Windows.Automation {
  public static class InvokePattern { public static readonly object Pattern = new object(); }
}
public class WorkBuddyUiaElement {
  public object Current, Pattern, Enabled = true, Offscreen = false;
  public int[] GetRuntimeId() { return new[] {12,34}; }
  public object GetCurrentPropertyValue(int id) {
    return id == 30010 ? Enabled : id == 30022 ? Offscreen : null;
  }
  public bool TryGetCurrentPattern(object kind, out object pattern) {
    pattern = kind == System.Windows.Automation.InvokePattern.Pattern ? Pattern : null;
    return pattern != null;
  }
}
public static class CodexVoiceNative {
  public static int[] Pages = {0};
  public static int Index, Activations, OwnerChecks;
  public static int Pid = 5;
  public static bool Foreground = true, Ambiguous;
  public static int GetWindowProcessId(IntPtr h) { return Pid; }
  public static bool IsForeground(IntPtr h) { return h.ToInt64() == 88 && Foreground; }
  public static bool ActivateWindow(IntPtr h) { ++Activations; return Foreground; }
  public static IntPtr[] VoiceMainWindows(int[] ids) {
    ++OwnerChecks;
    return Ambiguous ? new[] { new IntPtr(88), new IntPtr(99) } : new[] { new IntPtr(88) };
  }
  public static int VoiceWindowStatus(IntPtr h, int pid) {
    return Pages[Math.Min(Index++, Pages.Length-1)];
  }
}
public static class WorkBuddyUia {
  public static object[] Buttons = new object[0];
  public static bool Empty;
  public static object FocusedElement() { return Empty ? null : new object(); }
  public static object[] VoiceMatches(IntPtr h, int property, object value, int cap, int budget) {
    if (h.ToInt64() != 88 || property != 30003 || (int)value != 50000 || cap <= 0 || budget <= 0)
      throw new InvalidOperationException("Unexpected search");
    return Buttons;
  }
}
'@
$script:clock = 0
$script:passed = 0
function Get-MonotonicMilliseconds { return $script:clock }
function Start-Sleep([int]$Milliseconds) {
  $script:clock += $Milliseconds
  if ($Milliseconds -le 0 -or $script:clock -gt 10000) { throw 'Unbounded simulated wait' }
}
$proc = [pscustomobject]@{Id=5; SessionId=4; StartTime=100; HasExited=$false}
$proc | Add-Member ScriptMethod Refresh {}
function Get-VoiceProcesses($names,$sid) {
  if ($sid -ne 4 -or $names -notcontains 'target') { throw 'Unexpected process query' }
  return $proc
}
function Get-BoundComposerRoot($state) { if ($script:changeRoot) { throw 'changed' }; return $state.Root }
function Test-NativeVoiceEditorIdentity($state) { return !$script:editorChanged }
function Assert-NativeVoiceConversation($state,$root) { if ($script:anchorChanged) { throw 'changed' } }
function Test-ComposerSameOrDescendant($editor,$focused) { return !$script:otherFocus }
function Test-ComposerElementOwner($root,$element) { return !$script:wrongOwner }
function Get-NativeComposerInputPattern($editor) { return 'validated' }
function Get-ComposerText($editor) { return @($null,$script:draft) }

$binding = @{Id=5; SessionId=4; StartTime=100; MainWindowHandle=[IntPtr]88; Names=@('target')}
$state = @{
  Agent='deepseek-harness'; NativeUia=$true; CurrentVisible=$true; NativeVoiceAppendOnly=$true
  WindowHandle=88; ProcessId=5; Root=1; NativeVoiceAnchor=1
  Composer=[pscustomobject]@{Current=[pscustomobject]@{HasKeyboardFocus=$true}}
}
function Test-Guard($label, [scriptblock]$probe, $expectedError = '') {
  $reason = ''
  try { & $probe } catch { $reason = $_.Exception.Message }
  if ((!$expectedError -and $reason) -or ($expectedError -and $reason -notmatch $expectedError)) {
    throw "$label expected '$expectedError', got '$reason'"
  }
  $script:passed++
  Write-Output "PASS: $label"
}
$window = { Assert-VoiceWindowIdentity $binding $proc ([IntPtr]88) }
$editor = { Assert-RetainedVoiceBinding $state }
Test-Guard ready $window
[CodexVoiceNative]::Pages = @(3,3,0,0)
[CodexVoiceNative]::Index = 0
Test-Guard transientPage $window
if ([CodexVoiceNative]::OwnerChecks -ne 1) { throw 'Missing owner recheck after renderer returned' }
[CodexVoiceNative]::Pages = @(3,0)
[CodexVoiceNative]::Index = 0
[CodexVoiceNative]::Ambiguous = $true
Test-Guard ambiguousOwner $window '多个目标主窗口'
[CodexVoiceNative]::Ambiguous = $false
[CodexVoiceNative]::Pages = @(3)
Test-Guard persistentPageLoss $window '输入页面尚未恢复'
[CodexVoiceNative]::Pages = @(2)
Test-Guard hiddenAgain $window '原窗口已隐藏'
[CodexVoiceNative]::Pages = @(0)
[CodexVoiceNative]::Pid = 9
Test-Guard processChanged $window '进程或窗口已变更'
[CodexVoiceNative]::Pid = 5
Test-Guard windowChanged { Assert-VoiceWindowIdentity $binding $proc ([IntPtr]99) } '进程或窗口已变更'
$proc.StartTime = 200
Test-Guard restarted $window '进程或窗口已变更'
$proc.StartTime = 100
Test-Guard focused $editor
[CodexVoiceNative]::Foreground = $false
Test-Guard foregroundChanged $editor '离开前台'
[CodexVoiceNative]::Foreground = $true
foreach ($case in @(
  @('otherFocus','焦点已移出'), @('wrongOwner','焦点已移出'), @('editorChanged','原输入框已变化'),
  @('changeRoot','无法确认原应用窗口'), @('anchorChanged','无法确认原对话')
)) {
  Set-Variable -Name $case[0] -Value $true -Scope Script
  Test-Guard $case[0] $editor $case[1]
  Set-Variable -Name $case[0] -Value $false -Scope Script
}
[WorkBuddyUia]::Empty = $true
Test-Guard noFocus $editor '未能保持焦点'
[WorkBuddyUia]::Empty = $false
$script:samples = 0
$state.Composer.Current = [pscustomobject]@{}
$state.Composer.Current | Add-Member ScriptProperty HasKeyboardFocus { $script:samples++; return $script:samples -gt 1 }
Test-Guard focusSettles $editor
if ([CodexVoiceNative]::Activations -ne 0 -or $script:samples -ne 2) { throw 'Focus retry reactivated or did not resample' }

# Exercise the actual explicit-confirm dispatch. The sole available Invoke
# pattern counts calls in memory, including an uncertain first action.
$rect = [pscustomobject]@{Top=20; Right=420; Bottom=100; Left=20; Width=400; Height=80}
$script:actions = 0
$script:pattern = [pscustomobject]@{}
$script:pattern | Add-Member ScriptMethod Invoke {
  $script:actions++
  if ($script:unknown) { throw 'uncertain mock action' }
}
$button = [WorkBuddyUiaElement]::new()
$button.Pattern = $script:pattern
$button.Current = [pscustomobject]@{
  ControlType=[pscustomobject]@{Id=50000}; IsEnabled=$true; IsOffscreen=$false
  BoundingRectangle=$rect; Name='发送消息'
}
[WorkBuddyUia]::Buttons = @($button)
$state.Composer.Current = [pscustomobject]@{HasKeyboardFocus=$true; BoundingRectangle=$rect}
$state.NativeVoiceWritten = $true
$state.NativeVoiceText = 'draft'
$state.NativeVoiceOwnedValue = $script:draft = 'draft'
$state.NativeVoiceOwnedHash = Get-NativeVoiceValueHash $script:draft
$state.NativeVoiceOwnedRuntimeId = $state.ComposerRuntimeId = 'editor'
function Test-Confirm($label, $errorPattern = '', [int]$expectedActions = 0) {
  $before = $script:actions
  Test-Guard $label {
    Assert-ComposerHasText $state
    if ((Invoke-SendButton $state) -cne 'send') { throw 'Unexpected dispatch result' }
  } $errorPattern
  if ($script:actions - $before -ne $expectedActions) { throw "Unexpected action count for $label" }
}
Test-Confirm explicitConfirm '' 1
Test-Confirm noReplay '草稿或编辑器已变化'
$state.NativeVoiceSubmitAttempted = $false
$script:unknown = $true
Test-Confirm uncertainAction 'uncertain mock action' 1
$script:unknown = $false
Test-Confirm noReplayAfterUncertain '草稿或编辑器已变化'
$state.NativeVoiceSubmitAttempted = $false
$script:draft = 'other'
Test-Confirm draftChanged '草稿内容已改变'
$script:draft = 'draft'
$state.NativeVoiceOwnedHash = 'incorrect'
Test-Confirm hashChanged '草稿内容已改变'
$state.NativeVoiceOwnedHash = Get-NativeVoiceValueHash $script:draft
$state.ComposerRuntimeId = 'changed'
Test-Confirm editorChanged '草稿或编辑器已变化'
$state.ComposerRuntimeId = 'editor'
$unavailable = '暂无可用的发送按钮'
$button.Current.Name = '继续生成'
Test-Confirm neverResume $unavailable
$button.Current.Name = '停止'
Test-Confirm neverStop $unavailable
$button.Current.Name = '发送消息'
$button.Enabled = $button.Current.IsEnabled = $false
Test-Confirm disabled $unavailable
$button.Enabled = $button.Current.IsEnabled = $true
$button.Offscreen = $button.Current.IsOffscreen = $true
Test-Confirm hidden $unavailable
$button.Offscreen = $button.Current.IsOffscreen = $false
# Raw UIA properties must be known booleans even if Current looks usable.
$button.Enabled = $null
Test-Confirm missingEnabled $unavailable
$button.Enabled = 1
Test-Confirm nonBooleanEnabled $unavailable
$button.Enabled = $true
$button.Offscreen = $null
Test-Confirm missingOffscreen $unavailable
$button.Offscreen = 0
Test-Confirm nonBooleanOffscreen $unavailable
$button.Offscreen = $false
[WorkBuddyUia]::Buttons = @($button,$button)
Test-Confirm duplicateButtons '多个可用发送操作'
[WorkBuddyUia]::Buttons = @()
Test-Confirm noGlobalEnter $unavailable
[WorkBuddyUia]::Buttons = @($button)
[CodexVoiceNative]::Foreground = $false
Test-Confirm wrongWindow '离开前台'
[CodexVoiceNative]::Foreground = $true
$button.Current.Name = 'Send message'
Test-Confirm englishSend '' 1
if ($script:passed -ne 36) { throw 'Voice-binding test coverage changed' }
Write-Output "Window, editor and DeepSeek confirmation checks passed: $script:passed"
