# Run in a fresh PowerShell process. All UIA nodes, input, clicks and time
# are synthetic. Load only production functions, never the desktop helper.
$ErrorActionPreference = 'Stop'
$production = & (Join-Path $PSScriptRoot 'windows-composer-functions.ps1') -Names @(
  'Normalize-ComposerText','Get-ElementRuntimeId','Get-NativeVoiceValueHash',
  'Test-FiniteWindowRectangle','Get-MiCoVoiceAction','Test-MiCoEmptyEditor',
  'Get-MiCoVoiceDraft','Test-MiCoVoiceAppend','Read-NativeVoiceOwnedDraft',
  'Append-ComposerVoiceText','Assert-NativeVoiceOwnedDraft','Invoke-MiCoVoiceSubmit',
  'Wait-NativeVoiceSubmitClear'
)
# Some PowerShell hosts preload the real UIAutomationClient. Bind references
# explicitly to test types so type lookup cannot fall through to the desktop.
. ([scriptblock]::Create($production.ToString().Replace('System.Windows.Automation.', 'MiCoSynthetic.')))
Add-Type -TypeDefinition @'
namespace MiCoSynthetic {
  public enum TreeScope { Children }
  public static class Automation { public static int ControlViewCondition = 1; }
  public static class AutomationElement {
    public static object FocusedElement;
    public static int ControlTypeProperty = 30003;
  }
  public static class ControlType { public static int Button = 50000; }
  public class PropertyCondition { public PropertyCondition(int id, int kind) {} }
  public static class InvokePattern { public static int Pattern = 10000; }
}
public static class CodexVoiceNative {
  public static int Writes;
  public static bool IsForeground(System.IntPtr window) { return window.ToInt64() == 88; }
  public static void AppendFocusedText(System.IntPtr window, int pid, string text) { ++Writes; }
}
'@

$script:passed = 0
$script:clock = 0
$script:clicks = 0
function Check($name, $ok) {
  if ($ok -isnot [bool] -or !$ok) { throw "MiCo check failed: $name" }
  $script:passed++
}
function Get-MonotonicMilliseconds { return $script:clock }
function Start-Sleep([int]$Milliseconds) {
  $script:clock += $Milliseconds
  if ($Milliseconds -le 0 -or $script:clock -gt 10000) { throw 'Unbounded simulated wait' }
  if ($script:changeAt -and $script:clock -ge $script:changeAt) {
    $script:editor.Value = $script:nextValue
    $script:editor.Nodes = @()
    $script:button.Current.IsEnabled = $true
    $script:changeAt = 0
  }
}
function Get-ComposerText($editor) { return @('pattern', (Normalize-ComposerText $editor.Value)) }
function Get-MiCoViewport($editor) { return $view }
function Get-BoundComposerRoot($state) { return $state.Root }
function Test-NativeVoiceEditorIdentity($state) { return $true }
function Assert-NativeVoiceComposer($state) { if ($script:changed) { throw 'DESKTOP_TASK_TARGET_CHANGED' } }
function Test-ComposerElementOwner($root,$element) { return $root -eq 1 -and $element -eq $script:editor }
function Test-ComposerSameOrDescendant($ancestor,$focused) { return $ancestor -eq $focused }
function New-TextNode($name,$class) {
  return @{Current=@{Name=$name; ClassName=$class; ControlType=@{Id=50020}}}
}
$editor = [pscustomobject]@{
  Value=''; Nodes=@()
  Current=@{HasKeyboardFocus=$true; BoundingRectangle=@{Left=20; Width=400; Right=420; Top=50; Bottom=110}}
}
$editor | Add-Member ScriptMethod FindAll { return ,$this.Nodes }
$editor | Add-Member ScriptMethod GetRuntimeId { return @(2,3) }
[MiCoSynthetic.AutomationElement]::FocusedElement = $editor
$button = [pscustomobject]@{Current=@{
  Name='发送'; IsEnabled=$false; IsOffscreen=$false
  BoundingRectangle=@{Left=380; Top=120; Right=410; Width=30; Height=30}
}}
$button | Add-Member ScriptMethod GetCurrentPattern { return $this }
$button | Add-Member ScriptMethod Invoke { $script:clicks++ }
$view = [pscustomobject]@{Nodes=@($button)}
$view | Add-Member ScriptMethod FindAll { return $this.Nodes }
$hint = '发送消息，/ 使用技能和快捷功能，@ 添加资料…'
$flat = @((New-TextNode $hint ''), (New-TextNode '' 'ProseMirror-trailingBreak'))
function Check-Draft($label,[string]$expected) {
  $draft = @(Get-MiCoVoiceDraft $editor)
  Check $label ($draft.Count -eq 2 -and $draft[0] -eq 'pattern' -and
    [string]::Equals($draft[1], $expected, [StringComparison]::Ordinal))
}
function New-VoiceState {
  return @{
    Agent='mico'; Composer=$editor; ComposerRuntimeId='2.3'; Root=1; WindowHandle=88; ProcessId=42
    BaseValue=[string](Get-MiCoVoiceDraft $editor)[1]; NativeVoiceAppendOnly=$true
  }
}
function Check-SubmitBlocked($label, $reason) {
  $before = $script:clicks
  $errorText = ''
  try { [void](Invoke-MiCoVoiceSubmit $state) } catch { $errorText = $_.Exception.Message }
  Check $label ($errorText -match $reason -and $script:clicks -eq $before)
}

# Both empty TipTap representations, plus genuine text that looks like a hint.
Check-Draft empty ''
$editor.Value = "$hint`n"
$editor.Nodes = @((New-TextNode '' 'is-editor-empty is-empty'))
Check-Draft oldParagraph ''
$editor.Nodes = @((New-TextNode $hint 'is-empty'))
Check-Draft incompleteMarker $editor.Value
$editor.Nodes = $flat
Check-Draft disabledSend ''
$button.Current.IsEnabled = $true
Check-Draft sameTextWithSendEnabled $editor.Value
$button.Current.IsEnabled = $false
$view.Nodes = @($button, $button)
Check-Draft ambiguousButtons $editor.Value
$view.Nodes = @($button)
$flat[1].Current.ClassName = ''
Check-Draft missingBreak $editor.Value
$flat[1].Current.ClassName = 'ProseMirror-trailingBreak'
$flat[0].Current.ControlType.Id = 50004
Check-Draft wrongNodeType $editor.Value
$flat[0].Current.ControlType.Id = 50020
$editor.Value = $hint
Check-Draft noProviderNewline $editor.Value
$editor.Value = "$hint`nextra"
Check-Draft additionalText $editor.Value

# Replacing the original draft or losing focus before append must not write.
$state = New-VoiceState
$editor.Value = 'new draft'
$blocked = $false
try { Append-ComposerVoiceText $state 'segment' } catch { $blocked = $_.Exception.Message -match '草稿或焦点已变化' }
Check changedBeforeAppend ($blocked -and [CodexVoiceNative]::Writes -eq 0)
$state = New-VoiceState
$editor.Current.HasKeyboardFocus = $false
$blocked = $false
try { Append-ComposerVoiceText $state 'segment' } catch { $blocked = $_.Exception.Message -match '草稿或焦点已变化' }
Check focusLost ($blocked -and [CodexVoiceNative]::Writes -eq 0)
$editor.Current.HasKeyboardFocus = $true

# Simulate a delayed provider update after a single append, then explicit confirm.
$editor.Value = "$hint`r`n"
$state = New-VoiceState
$script:nextValue = 'segment'
$script:changeAt = 80
Append-ComposerVoiceText $state 'segment'
Check freshWrite ($state.NativeVoiceWritten -and $state.BaseValue -ceq '' -and
  $state.NativeVoiceOwnedValue -ceq 'segment' -and [CodexVoiceNative]::Writes -eq 1)
Append-ComposerVoiceText $state 'segment'
Check noReplay ([CodexVoiceNative]::Writes -eq 1 -and $script:clicks -eq 0)
$editor.Value = 'edited'
Check-SubmitBlocked edited 'draft changed'
$editor.Value = 'segment'
$button.Current.Name = '停止'
Check-SubmitBlocked neverClickStop '发送按钮不可用'
$button.Current.Name = '发送'
Check sentOnce ((Invoke-MiCoVoiceSubmit $state) -eq 'button' -and $script:clicks -eq 1)
Check-SubmitBlocked duplicate 'DESKTOP_TASK_SEND_UNAVAILABLE'

# An API ACK alone is insufficient. Require stable empty + a matching action.
Check oldValuePending (!(Wait-NativeVoiceSubmitClear $state 200))
$editor.Value = "$hint`n"
$editor.Nodes = $flat
Check enabledNotReceipt (!(Wait-NativeVoiceSubmitClear $state 200))
foreach ($name in '停止','Pause','Send') {
  $button.Current.Name = $name
  $button.Current.IsEnabled = $name -ne 'Send'
  $start = $script:clock
  Check "clear-$name" ((Wait-NativeVoiceSubmitClear $state 350) -and $script:clock - $start -ge 150)
}
$script:changed = $true
Check changedConversation (!(Wait-NativeVoiceSubmitClear $state 350))
$script:changed = $false
$script:changeAt = $script:clock + 100
$script:nextValue = 'next draft'
Check newDraftPreserved (!(Wait-NativeVoiceSubmitClear $state 350) -and $editor.Value -ceq 'next draft')

# A repeated utterance already matches the stale suffix. Wait for the full
# original prefix plus the new segment, then two identical readbacks.
$editor.Value = "  first`nsegment"
$state = New-VoiceState
$expected = $editor.Value + 'segment'
$script:nextValue = "$expected`n"
$script:changeAt = $script:clock + 120
$stableAt = $script:changeAt + 40
Append-ComposerVoiceText $state 'segment'
Check repeatedSuffix ($script:clock -ge $stableAt -and $state.NativeVoiceOwnedValue -ceq $script:nextValue)
Check exactPrefix (Test-MiCoVoiceAppend $state $expected)
foreach ($bad in @('segment', "othersegment", "$expected`n`n", "$expected ", ([char]0xfeff + $expected))) {
  Check invalidPrefixOrFormatting (!(Test-MiCoVoiceAppend $state $bad))
}

# A stale provider that never catches up must not trigger another input batch
# or permit a later confirm. Keep the old value even if it ends in this text.
$state = New-VoiceState
foreach ($attempt in 1,2) {
  $failure = ''
  try { Append-ComposerVoiceText $state 'segment' } catch { $failure = $_.Exception.Message }
  Check "unconfirmed-$attempt" ($failure -match '^COMPOSER_WRITE_ACK_UNKNOWN' -and
    !$state.NativeVoiceWritten -and !$state.NativeVoiceOwnedHash -and [CodexVoiceNative]::Writes -eq 3)
}
Check-SubmitBlocked unverified 'DESKTOP_TASK_SEND_UNAVAILABLE'
Check noExtraActions ($editor.Value -ceq $state.BaseValue -and $script:clicks -eq 1)
Write-Output "MiCo offline checks passed: $script:passed"
