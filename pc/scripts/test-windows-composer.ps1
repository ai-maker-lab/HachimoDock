# Cross-platform parser and mocked policy tests; never accesses desktop UI.
# Run with PowerShell 7+. Native UIA/Windows 5.1 integration still needs Windows.
$ErrorActionPreference = 'Stop'
$source = [IO.File]::ReadAllText((Join-Path $PSScriptRoot '../src-tauri/src/codex_composer.rs'))
$script = [regex]::Match($source, '(?s)const SCRIPT: &str = r#"(.*?)"#;').Groups[1].Value
if (-not $script) { throw 'Embedded production script missing' }
$tokens = $null; $errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseInput($script, [ref]$tokens, [ref]$errors)
if ($errors.Count) { throw ($errors | Out-String) }
$native = [regex]::Match($script, '(?s)Add-Type @"\r?\n(.*?)\r?\n"@').Groups[1].Value
# Match the build-voice-uia.ps1 guard before compiling the unexpanded test fixture.
if ($native.Contains('$') -or $native.Contains([char]96)) {
  throw 'Inline voice C# must be independent of PowerShell interpolation'
}
if (-not $native.Contains('public static class WorkBuddyUia {')) { throw 'Native WorkBuddy UIA adapter missing' }
# The COM UIA adapter (interfaces, wrappers and walkers) compiles as-is; only
# its static entry point is renamed so the fixture below can stand in for it.
Add-Type ([regex]::Replace($native.Replace('class CodexVoiceNative', 'class CompileOnlyNative'),
  '\bWorkBuddyUia\b', 'CompileOnlyWorkBuddyUia'))
# Compile the real P/Invoke declarations but never invoke them on this host.
Add-Type @'
namespace System.Windows {
  public struct Point {
    public double X, Y;
    public Point(double x, double y) { X = x; Y = y; }
  }
}
namespace System.Windows.Automation {
  // A managed element would hide Chromium's native provider for the whole
  // helper process, so any WorkBuddy use of it fails these tests.
  public class AutomationElement {
    public static object Hit;
    public static object FromPoint(System.Windows.Point point) { return Hit; }
    public static object FocusedElement { get { throw new System.InvalidOperationException("managed UIA used"); } }
    public static object FromHandle(System.IntPtr window) { throw new System.InvalidOperationException("managed UIA used"); }
  }
  public class TreeWalker {
    public static TreeWalker ControlViewWalker = new TreeWalker();
    public static System.Collections.Generic.Dictionary<object, object> Parents = new System.Collections.Generic.Dictionary<object, object>();
    public object GetParent(object element) { return Parents.ContainsKey(element) ? Parents[element] : null; }
  }
  public class InvokePattern { public static object Pattern = new object(); }
  public class ValuePattern { public ValueState Current = new ValueState(); }
  public class ValueState { public bool IsReadOnly; }
  public class TextPattern {
    public static object IsReadOnlyAttribute = new object();
    public TextRange DocumentRange = new TextRange();
  }
  public class TextRange { public object ReadOnly; public object GetAttributeValue(object a) { return ReadOnly; } }
  public class AutomationProperty { public static object LookupById(int id) { return id; } }
  public class ControlType {
    public int Id;
    public ControlType(int id) { Id = id; }
    public static ControlType Edit = new ControlType(50004);
    public static ControlType Group = new ControlType(50026);
    public static ControlType Custom = new ControlType(50025);
    public static ControlType Document = new ControlType(50030);
    public static ControlType Button = new ControlType(50000);
  }
}
public static class CodexVoiceNative {
  public static bool LastInputRejectedBeforeSend = false;
  public static int Clicks;
  public static int Enters;
  public static int ClickX, ClickY;
  public static bool ThrowClick;
  public static string ReplacedText;
  public static int Replacements;
  public static void ReplaceFocusedText(string text) { Replacements++; ReplacedText = text; }
  public static void ClickSubmit(System.IntPtr window, int x, int y) {
    Clicks++; ClickX = x; ClickY = y;
    if (ThrowClick) { throw new System.InvalidOperationException("uncertain native input"); }
  }
  public static void PressEnter() { Enters++; }
  public static bool OnlyMiMoWindow = true;
  public static bool IsOnlyMiMoWindow(System.IntPtr window, int pid) {
    return OnlyMiMoWindow && window.ToInt64() == 10 && pid == 20;
  }
  public static int Appends;
  public static System.Action<string> Append;
  public static void AppendFocusedText(System.IntPtr window, int pid, string text) {
    if (!Foreground || window.ToInt64() != 10 || pid != 20) throw new System.InvalidOperationException("bad target");
    Appends++; Append(text);
  }
  public static bool IsWindow(System.IntPtr window) { return window.ToInt64() == 10; }
  public static int GetWindowProcessId(System.IntPtr window) { return IsWindow(window) ? 20 : 0; }
  public static bool InTray;
  public static System.IntPtr[] Mains = new[] { new System.IntPtr(10) };
  public static System.IntPtr[] VoiceMainWindows(int[] ids) { return Mains; }
  public static int Status, Restores, Activations;
  public static int VoiceWindowStatus(System.IntPtr h, int pid) { return InTray ? 2 : Status; }
  public static bool RestoreWindow(System.IntPtr h) { Restores++; return true; }
  public static int MiniMaxConflicts;
  public static bool MiniMaxEnabled = true;
  public static bool CanWakeVoiceWindow(System.IntPtr h, string agent) {
    return agent == "codex" || agent == "workbuddy" || (agent == "minimax" && IsWindow(h) && MiniMaxEnabled);
  }
  public static bool IsOnlyTaskWindow(System.IntPtr h, int pid, bool miniMax) {
    if (!miniMax || GetWindowProcessId(h) != pid) return false;
    if (MiniMaxConflicts <= 0) return true;
    MiniMaxConflicts--;
    return false;
  }
  public static bool Foreground = true;
  public static bool ThrowRequest;
  public static int Response = 3;
  public static object ActivatedEditor;
  public static System.IntPtr[] Children = new System.IntPtr[0];
  public static System.Collections.Generic.List<System.IntPtr> Requests = new System.Collections.Generic.List<System.IntPtr>();
  public static bool PackageVerified;
  public static bool IsCodexPackage(int id) { return id == 20 && PackageVerified; }
  public static int ActiveHandle;
  public static bool IsForeground(System.IntPtr window) { return Foreground && (ActiveHandle == 0 || ActiveHandle == window.ToInt64()); }
  public static bool ActivateWindow(System.IntPtr window) { Activations++; return Foreground; }
  public static bool IsOwnedWindow(System.IntPtr parent, System.IntPtr child) {
    return parent == child || (child.ToInt64() != 999 && System.Array.IndexOf(Children, child) >= 0);
  }
  public static System.IntPtr[] FindChildWindowsByClass(System.IntPtr parent, string className) { return Children; }
  public static int RequestClientAccessibility(System.IntPtr parent, System.IntPtr window, int processId) {
    Requests.Add(window);
    if (ThrowRequest) { throw new System.InvalidOperationException("fixture rejected"); }
    if (ActivatedEditor != null) { WorkBuddyUia.Focused = ActivatedEditor; }
    return Response;
  }
}
// Stands in for the native COM UIA entry point. The production WorkBuddy path
// must never touch System.Windows.Automation.AutomationElement.
public static class WorkBuddyUia {
  public static bool SharedComposer;
  public static bool ShareComposer(object editor, object button, string marker) { return SharedComposer; }
  public static object Focused;
  public static object Root;
  public static int RootReads;
  public static object FromHandle(System.IntPtr window) { RootReads++; return Root; }
  public static object FocusedElement() { return Focused; }
  public static int AncestorReads;
  public static object[] FocusedAncestors(System.IntPtr window) { AncestorReads++; return new object[] { Focused }; }
  public static object[] VoiceMatches(System.IntPtr h, int property, object value, int cap, int budget) {
    if (h.ToInt64() != 10 || property != 30003 || (int)value != 50000 || cap <= 0 || budget <= 0)
      throw new System.InvalidOperationException("Unexpected voice search");
    return Buttons;
  }
  public static object[] Editable = new object[0];
  public static object[] FindEditable(System.IntPtr window, int budgetMs, int cap) { return Editable; }
  public static string DiagnosticSummary() { return "fixture"; }
  public static object[] Buttons = new object[0];
  public static object[] DoubaoSendButtons = new object[0];
  public static object[] MiMoEditors = new object[0];
  public static string DocumentId = "main";
  public static object FindUniqueByAutomationId(System.IntPtr window, string id, int budgetMs) {
    return window.ToInt64() == 10 && id == "composer-input" && MiMoEditors.Length == 1 ? MiMoEditors[0] : null;
  }
  public static string MiMoDocument(System.IntPtr window, object control) { return DocumentId; }
  public static string OrcaDocument(System.IntPtr window, object control) { return DocumentId; }
  public static string MiniMaxDocument(System.IntPtr window, object control) { return DocumentId; }
  public static object[] FindByAutomationId(System.IntPtr window, string id, int budgetMs, int cap) {
    return window.ToInt64() == 10 && id == "flow-end-msg-send" ? DoubaoSendButtons : new object[0];
  }
  public static object[] FindBounded(System.IntPtr window, bool rawView, int budgetMs, int maxNodes) { return Buttons; }
  public static object[] FindAtPoints(System.IntPtr window, double[] xRatios, double[] yRatios, int budgetMs) { return new object[0]; }
}
'@
$names = @('Normalize-Label', 'Normalize-ComposerText', 'Test-AllowedComposerValue',
  'Resolve-VoiceLauncher', 'Request-TrayPage',
  'Get-CodexVoiceWindow', 'Get-VoiceProcesses', 'Get-UniqueVoiceOwner', 'Assert-VoiceWindowIdentity', 'Restore-VoicePage',
  'Test-FiniteWindowRectangle', 'Test-WorkBuddyWritablePattern', 'Get-ComposerCandidates',
  'Test-CurrentElectronAgent','Get-ComposerProperty','Record-ComposerReject','Get-ElementRuntimeId', 'Select-WorkBuddyComposer', 'Find-WorkBuddyFocusedComposer',
  'Initialize-WorkBuddyAccessibility', 'Get-WorkBuddyTarget', 'Get-CurrentVisibleTarget',
  'Assert-MiMoVoiceWindow', 'Get-MiMoVoiceEditor', 'Assert-MiMoVoiceEditor', 'Test-MiMoVoiceSendButton', 'Assert-MiMoVoiceAppend',
  'Test-MiniMaxEditor', 'Get-MiniMaxEditor', 'Assert-MiniMaxEditor',
  'Get-ComposerSubmitLabelScore', 'Test-CodexSubmitPoint', 'Invoke-CodexTaskSubmit', 'Invoke-SendButton',
  'Get-TaskDraftSnapshot', 'Assert-TaskDraftSnapshot', 'Set-ComposerText', 'Join-VoiceDraft')
foreach ($name in $names) {
  $function = $ast.Find({ param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq $name }.GetNewClosure(), $true)
  if (-not $function) { throw "Production function missing: $name" }
  Invoke-Expression $function.Extent.Text
}
# UIA adapters are fixtures; filtering and selection above are production code.
$script:ComposerRejects = @{}
function Test-ComposerElementOwner($root,$element,[bool]$forEditor=$false) {
  if ($forEditor) {
    foreach ($classes in @($element.Current.ClassName) + @($element.SurfaceClasses)) {
      if ([CompileOnlyWorkBuddyUia]::IsAuxiliaryEditorClass([string]$classes)) { return $false }
    }
  }
  return $element.Owned
}
function Test-WorkBuddyElementOwner($root, $element) { return $element.Owned }
function Get-ComposerText($element) { return @($element.Pattern, $element.Value) }
function Assert($condition, $label) { if (-not $condition) { throw "FAILED: $label" }; Write-Output "PASS: $label" }
# Exercise the launcher allowlist without depending on the host OS, registry,
# installed apps, or the console user's actual install paths.
& {
  $local = 'C:\Users\Sample [Test]\AppData\Local'
  $programs = "$local\Programs"
  $pf = 'C:\Program Files'
  $custom = 'D:\Apps (user)\WorkBuddy'
  $wb = "$programs\WorkBuddy"
  $doubao = "$local\DoubaoWork\Application"
  $store = "$pf\WindowsApps"
  $codex = 'shell:AppsFolder\OpenAI.Codex_2p2nqsd0c76g0!App'
  foreach ($case in @(
    @('workbuddy', "$wb\versions\5.13.2\WorkBuddy-app.exe", "$wb\WorkBuddy.exe"),
    @('workbuddy', "$custom\versions\5.13.2\WorkBuddy-app.exe", "$custom\WorkBuddy.exe"),
    @('workbuddy', "$pf\WorkBuddy\WorkBuddy.exe", "$pf\WorkBuddy\WorkBuddy.exe"),
    @('deepseek-harness', "$programs\DeepSeek Harness\DeepSeek Harness.exe"),
    @('mimocode', "$programs\Xiaomi MiMo\Xiaomi MiMo.exe"),
    @('mimocode', "$pf\xiaomi-mimo-desktop\Xiaomi MiMo.exe"),
    @('minimax', "$programs\MiniMax Code\MiniMax Code.exe"),
    @('minimax', "$pf\MiniMax Agent\MiniMax Agent.exe"),
    @('minimax', "$programs\MiniMax Code\MiniMax Agent.exe", $null),
    @('minimax', "$programs\MiniMax Code\MiniMax.exe", $null),
    @('minimax', 'D:\temp\MiniMax Code.exe', $null),
    @('orca', "$programs\orca\Orca.exe"),
    @('orca', "$pf\Orca\Orca.exe"),
    @('orca', 'D:\temp\Orca.exe', $null),
    @('orca', "$pf\Orca\Orca Menu Bar.exe", $null),
    @('doubao-work', "$doubao\1.0\DoubaoWork.exe", "$doubao\DoubaoWork.exe"),
    @('qianwen-work', "$programs\QwenWorkCN\1.0\QwenWorkCN.exe", "$programs\QwenWorkCN\Launcher.exe"),
    @('trae', "$programs\Trae\Trae.exe"),
    @('antigravity', "$programs\Antigravity\Antigravity.exe"),
    @('codex', "$store\OpenAI.Codex_1.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe", $codex),
    @('codex', "$store\OpenAI.Codex_1.0_x64__2p2nqsd0c76g0\app\Codex.exe", $codex),
    @('codex', "$store\OpenAI.Codex_1.0_x64__2p2nqsd0c76g0\app\resources\codex.exe", $null),
    @('codex', "$local\OpenAI\Codex\bin\codex.exe", $null),
    @('claude', "$local\AnthropicClaude\claude.exe"),
    @('claude', "$store\Claude_1.0_x64__pzs8sxrjxfjjc\app\claude.exe", 'shell:AppsFolder\Claude_pzs8sxrjxfjjc!Claude'),
    @('workbuddy', "$wb\versions\..\WorkBuddy-app.exe", $null),
    @('workbuddy', "$wb\versions\1.0\extra\WorkBuddy-app.exe", $null),
    @('workbuddy', "$custom-copy\WorkBuddy.exe", $null),
    @('workbuddy', 'WorkBuddy.exe', $null),
    @('deepseek-harness', 'D:\temp\DeepSeek Harness.exe', $null),
    @('codex', "$store\OpenAI.Codex_1.0_x64__other\app\ChatGPT.exe", $null),
    @('qoder', "$programs\Qoder\Qoder.exe", $null),
    @('devin', "$programs\Devin\Devin.exe", $null)
  )) {
    $expected = if ($case.Count -eq 2) { $case[1] } else { $case[2] }
    $resolved = Resolve-VoiceLauncher $case[0] $case[1] $local $pf "$custom\"
    Assert ($resolved -ceq $expected) "Tray launcher for $($case[0]) matches the verified installation or fails closed"
  }
  # Stub all external effects. Only the Store route should receive an argument.
  $calls = [Collections.Generic.List[object]]::new()
  function Resolve-VoiceLauncher { return $entryFixture }
  function Test-Path { param($LiteralPath,$PathType) return $present -and $LiteralPath -eq $entryFixture -and $PathType -eq 'Leaf' }
  function Start-Process {
    [CmdletBinding()]param($FilePath,$ArgumentList,$WorkingDirectory)
    $calls.Add(@($FilePath,$ArgumentList,$WorkingDirectory))
  }
  $owner = [pscustomobject]@{Path='mock';HasExited=$false}
  $entryFixture = Join-Path $PSScriptRoot 'WorkBuddy.exe'
  $present = $false
  Assert (!(Request-TrayPage 'workbuddy' $owner) -and !$calls.Count) 'Missing launcher cannot start'
  $present = $true
  Assert ((Request-TrayPage 'workbuddy' $owner) -and $calls.Count -eq 1 -and
    $calls[0][0] -eq $entryFixture -and !$calls[0][1] -and $calls[0][2] -eq $PSScriptRoot) 'No arguments to existing desktop instance'
  $entryFixture = $codex
  Assert ((Request-TrayPage 'codex' $owner) -and $calls.Count -eq 2 -and
    $calls[1][0] -eq "$env:WINDIR\explorer.exe" -and $calls[1][1] -ceq $codex) 'Only the fixed Store ID reaches Explorer'
  $owner.HasExited = $true
  Assert (!(Request-TrayPage 'codex' $owner) -and $calls.Count -eq 2) 'No cold launch after exit'
}
function Rect($x, $y, $w, $h) { return [pscustomobject]@{Left=$x; Top=$y; Width=$w; Height=$h; Right=($x+$w); Bottom=($y+$h); IsEmpty=$false} }
$root = [pscustomobject]@{Current=[pscustomobject]@{NativeWindowHandle=10;BoundingRectangle=(Rect 0 0 1200 900)}}
function Editor($type, $role = '', $name = '') {
  $e = [pscustomobject]@{
    Current=[pscustomobject]@{IsEnabled=$true; IsOffscreen=$false; IsKeyboardFocusable=$true; HasKeyboardFocus=$false;
      BoundingRectangle=(Rect 320 510 600 120); ClassName=''; Name=$name; ControlType=$type}
    Pattern=[System.Windows.Automation.ValuePattern]::new(); Value=''; Owned=$true; AriaRole=$role; Identity=1; AutomationId=''
  }
  $e | Add-Member ScriptMethod GetCurrentPropertyValue {
    param($property)
    switch ($property) {
      30011 { return $this.AutomationId }
      30010 { return $this.Current.IsEnabled }
      30022 { return $this.Current.IsOffscreen }
      default { return $this.AriaRole }
    }
  }
  $e | Add-Member ScriptMethod GetRuntimeId { return @(42, $this.Identity) }
  return $e
}
$document = Editor ([System.Windows.Automation.ControlType]::Document) 'textbox'
Assert (@((Get-ComposerCandidates $root @($document) $null $true).Candidates).Count -eq 1) 'editable textbox Document accepted for WorkBuddy'
Assert (@((Get-ComposerCandidates $root @($document) $null).Candidates).Count -eq 1) 'explicit textbox Document accepted through the shared candidate filter'
$document.Pattern.Current.IsReadOnly = $true
Assert (@((Get-ComposerCandidates $root @($document) $null $true).Candidates).Count -eq 0) 'readonly document excluded'
$document.Pattern.Current.IsReadOnly = $false
$document.AriaRole = ''; $document.Current.Name = '聊天消息'
Assert (@((Get-ComposerCandidates $root @($document) $null $true).Candidates).Count -eq 0) 'chat transcript excluded even with message label'
$edit = Editor ([System.Windows.Automation.ControlType]::Edit)
Assert (@((Get-ComposerCandidates $root @($edit) $null $true).Candidates).Count -eq 1) 'anonymous writable Edit accepted'
$edit.AriaRole = 'searchbox'
Assert (@((Get-ComposerCandidates $root @($edit) $null $true).Candidates).Count -eq 0) 'search excluded'
$edit.AriaRole = ''; $edit.Owned = $false
Assert (@((Get-ComposerCandidates $root @($edit) $null $true).Candidates).Count -eq 0) 'foreign window excluded'
# An embedded browser shares the main HWND. Keyboard focus must never
# override an explicit search role or a foreign window, even for rich editors.
$previousAgent = $script:CurrentComposerAgent
try {
  foreach ($agentId in @('workbuddy','codex','claude-code','deepseek-harness','devin','trae','qoder','antigravity','doubao-work','qianwen-work','mimocode')) {
    $script:CurrentComposerAgent = $agentId
    $page = Editor ([System.Windows.Automation.ControlType]::Edit) 'searchbox' 'Message input'
    $page.Current.HasKeyboardFocus = $true
    $page.Current.ClassName = 'ProseMirror'
    $page.Current.BoundingRectangle = Rect 840 640 334 110
    [WorkBuddyUia]::Focused = $page
    Assert ($null -eq (Find-WorkBuddyFocusedComposer $root $null)) "$agentId rejects a focused search box in the same window"
    $page.AriaRole = 'textbox'
    $page.Owned = $false
    Assert ($null -eq (Find-WorkBuddyFocusedComposer $root $null)) "$agentId rejects a focused external web editor"
  }
} finally {
  [WorkBuddyUia]::Focused = $null
  $script:CurrentComposerAgent = $previousAgent
}
$edit.Owned = $true; $edit.Value = 'changed'
$set = Get-ComposerCandidates $root @($edit) @('original') $true
$refused = $false; try { Select-WorkBuddyComposer $set } catch { $refused = $true }
Assert $refused 'externally edited draft refused'
$edit.Value = ''
$set = Get-ComposerCandidates $root @($edit, $edit) $null $true
Assert ($null -ne (Select-WorkBuddyComposer $set)) 'same UIA identity deduplicated'
$second = Editor ([System.Windows.Automation.ControlType]::Edit); $second.Identity = 2
$set = Get-ComposerCandidates $root @($edit, $second) $null $true
$refused = $false; try { Select-WorkBuddyComposer $set } catch { $refused = $true }
Assert $refused 'multiple editors refused rather than ranked'
$pattern = [System.Windows.Automation.TextPattern]::new()
$pattern.DocumentRange.ReadOnly = $false
Assert (Test-WorkBuddyWritablePattern $pattern) 'editable TextPattern accepted'
$pattern.DocumentRange.ReadOnly = [object]::new()
Assert (-not (Test-WorkBuddyWritablePattern $pattern)) 'unknown or mixed writability refused'
$focused = Editor ([System.Windows.Automation.ControlType]::Edit)
$focused.Current.HasKeyboardFocus = $true
[WorkBuddyUia]::Focused = $focused
Assert ($null -ne (Find-WorkBuddyFocusedComposer $root $null)) 'focused writable owned editor is accepted without a full tree scan'
$focused.Owned = $false
Assert ($null -eq (Find-WorkBuddyFocusedComposer $root $null)) 'focused foreign editor is refused'
$focused.Owned = $true; $focused.Pattern.Current.IsReadOnly = $true
Assert ($null -eq (Find-WorkBuddyFocusedComposer $root $null)) 'focused readonly editor is refused'
$focused.Pattern.Current.IsReadOnly = $false; $focused.Current.HasKeyboardFocus = $false
Assert ($null -eq (Find-WorkBuddyFocusedComposer $root $null)) 'stale focus is refused'
$focused.Current.HasKeyboardFocus = $true; $focused.Value = 'user changed draft'
$refused = $false; try { Find-WorkBuddyFocusedComposer $root @('original') } catch { $refused = $true }
Assert $refused 'focused editor cannot bypass draft change protection'
[WorkBuddyUia]::Focused = $null
Assert ($null -eq (Find-WorkBuddyFocusedComposer $root $null)) 'absent focus falls back to bounded semantic lookup'
# Only trusted, writable textbox candidates get the direct voice lookup.
& {
  function Get-NativeComposerInputPattern($element) { return $element.Pattern }
  function Test-ComposerEditor($element) { return $element.Current.IsKeyboardFocusable }
  $identityCheck = $ast.Find({param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq 'Test-NativeVoiceEditorIdentity'}, $true)
  Invoke-Expression $identityCheck.Extent.Text
  $previousVoice = $script:NativeVoiceAppendOnly
  $script:NativeVoiceAppendOnly = $true
  try {
    foreach ($agent in 'workbuddy','codex','deepseek-harness') {
      $script:CurrentComposerAgent = $agent
      $direct = Editor ([System.Windows.Automation.ControlType]::Edit) 'textbox' 'Message'
      $direct.Current.HasKeyboardFocus = $true
      [WorkBuddyUia]::Focused = $direct
      [WorkBuddyUia]::AncestorReads = 0
      $candidate = Find-WorkBuddyFocusedComposer $root $null
      Assert ($candidate.Element -eq $direct -and [WorkBuddyUia]::AncestorReads -eq 0) "$agent direct voice lookup skips ancestor scan"
      $side = Editor ([System.Windows.Automation.ControlType]::Edit) 'textbox'
      $side.Identity = 3
      $side.Current.HasKeyboardFocus = $true
      $side.Current.BoundingRectangle = Rect 840 640 334 110
      $side | Add-Member NoteProperty SurfaceClasses @()
      [WorkBuddyUia]::Focused = $side
      foreach ($marker in '[--diffs-min-number-column-width:initial]', 'pt-(--right-panel-composer-overlay-top-reserve)',
          'pb-(--right-panel-composer-overlay-reserve)', 'monaco-diff-editor', 'xterm-helper-textarea', 'ghostty-helper-textarea') {
        $side.SurfaceClasses = @('group',('flex '+$marker+' relative'))
        Assert ($null -eq (Find-WorkBuddyFocusedComposer $root $null)) "$agent refuses focused non-chat surface $marker"
        $winner = Select-WorkBuddyComposer (Get-ComposerCandidates $root @($side,$direct) $null $true)
        Assert ($winner.Element -eq $direct) "$agent accepts chat beside $marker"
      }
      $side.SurfaceClasses = @('monaco-workbench','after:h-(--thread-composer-bottom-inset)')
      $side.Current.Name = 'diff comment'
      $side.Value = '[--diffs-min-number-column-width:initial]'
      $side.Current.ClassName = 'ProseMirror'
      Assert ((Find-WorkBuddyFocusedComposer $root $null).Element -eq $side) "$agent does not exclude real chat by content, location or IDE shell"
      $binding = @{Root=$root; Composer=$side; ComposerRuntimeId=(Get-ElementRuntimeId $side)}
      Assert (Test-NativeVoiceEditorIdentity $binding) "$agent retains the bound thread composer"
      $side.SurfaceClasses = @('[--diffs-min-number-column-width:initial]')
      Assert (!(Test-NativeVoiceEditorIdentity $binding)) "$agent refuses a bound editor reparented into diff during recording"
      [WorkBuddyUia]::Focused = $direct
      $direct.Owned = $false
      Assert ($null -eq (Find-WorkBuddyFocusedComposer $root $null)) "$agent direct voice lookup rejects foreign editors"
      $direct.Owned = $true
      $direct.Current.Name = 'Search'
      Assert ($null -eq (Find-WorkBuddyFocusedComposer $root $null)) "$agent direct voice lookup rejects a search textbox"
      $direct.Current.Name = 'Message'
      $direct.Pattern.Current.IsReadOnly = $true
      Assert ($null -eq (Find-WorkBuddyFocusedComposer $root $null)) "$agent direct voice lookup rejects a read-only textbox"
    }
    $script:CurrentComposerAgent = 'antigravity'
    $chat = Editor ([System.Windows.Automation.ControlType]::Edit) 'textbox'
    $chat.Current.HasKeyboardFocus = $true
    [WorkBuddyUia]::Focused = $chat
    foreach ($label in 'Message input','消息输入','消息输入框','聊天输入框') {
      $chat.Current.Name = $label
      Assert ((Find-WorkBuddyFocusedComposer $root $null).Element -eq $chat) "Antigravity accepts exact chat label [$label]"
    }
    foreach ($label in '搜索消息输入框','消息输入框设置','Message input search','') {
      $chat.Current.Name = $label
      Assert ($null -eq (Find-WorkBuddyFocusedComposer $root $null)) "Antigravity excludes unrelated label [$label]"
    }
    $chat.Current.Name = '消息输入框'
    $chat.AriaRole = 'searchbox'
    Assert ($null -eq (Find-WorkBuddyFocusedComposer $root $null)) 'Antigravity exact label cannot override a search role'
  } finally {
    [WorkBuddyUia]::Focused = $null
    $script:CurrentComposerAgent = $previousAgent
    $script:NativeVoiceAppendOnly = $previousVoice
  }
}
# Run the real initialization and target-lookup orchestration with stubbed OS
# adapters. No P/Invoke is called, and no live desktop text is read or written.
function Write-ComposerProgress([string]$stage) { $script:Stages.Add($stage) }
function Get-MonotonicMilliseconds { $script:Clock += 25; return $script:Clock }
function Start-Sleep {
  param($Milliseconds)
  if ($script:DeferredForeground -and $Milliseconds -eq 50) {
    [CodexVoiceNative]::Foreground = $true
    $script:DeferredForeground = $false
  }
}
function Reset-ActivationFixture {
  $script:WorkBuddyAccessibilityRequests = @{}
  $script:Stages = [System.Collections.Generic.List[string]]::new()
  $script:Clock = 0
  [CodexVoiceNative]::Requests.Clear()
  [CodexVoiceNative]::Children = @([IntPtr]11, [IntPtr]999, [IntPtr]11)
  [CodexVoiceNative]::Foreground = $true
  [CodexVoiceNative]::ThrowRequest = $false
  [CodexVoiceNative]::Response = 3
  [CodexVoiceNative]::ActivatedEditor = $null
}
Reset-ActivationFixture
$info = Initialize-WorkBuddyAccessibility ([IntPtr]10) 20 5000
Assert ($info.Requested -eq 2 -and $info.Renderers -eq 1 -and $info.Msaa -eq 2) 'activation probes only owned unique windows and reports responses'
$again = Initialize-WorkBuddyAccessibility ([IntPtr]10) 20 5000
Assert ([CodexVoiceNative]::Requests.Count -eq 2 -and [object]::ReferenceEquals($info, $again)) 'activation runs once per recording and target'
Reset-ActivationFixture
[CodexVoiceNative]::Children = 11..20 | ForEach-Object { [IntPtr]$_ }
$info = Initialize-WorkBuddyAccessibility ([IntPtr]10) 20 5000
Assert ($info.Requested -eq 5 -and $info.Renderers -eq 4) 'activation caps renderer probes at four'
Reset-ActivationFixture
[CodexVoiceNative]::Foreground = $false
$info = Initialize-WorkBuddyAccessibility ([IntPtr]10) 20 5000
Assert ($info.Requested -eq 0) 'activation stops after foreground changes'
Reset-ActivationFixture
$info = Initialize-WorkBuddyAccessibility ([IntPtr]10) 20 0
Assert ($info.Requested -eq 0) 'activation respects lookup deadline'
Reset-ActivationFixture
[CodexVoiceNative]::ThrowRequest = $true
$info = Initialize-WorkBuddyAccessibility ([IntPtr]10) 20 5000
$again = Initialize-WorkBuddyAccessibility ([IntPtr]10) 20 5000
Assert ($info.Msaa -eq 0 -and [CodexVoiceNative]::Requests.Count -eq 2) 'rejected activation is not success and does not spin'
Reset-ActivationFixture
[CodexVoiceNative]::Response = 0
$info = Initialize-WorkBuddyAccessibility ([IntPtr]10) 20 5000
Assert ($info.Msaa -eq 0 -and $info.Detected -eq 0) 'lack of activation response is recorded without inventing success'

function Get-Process {
  [CmdletBinding()] param($Name)
  $process = [pscustomobject]@{ MainWindowHandle = [IntPtr]10; Id = 20; SessionId = [System.Diagnostics.Process]::GetCurrentProcess().SessionId; HasExited = $false }
  $process | Add-Member ScriptMethod Refresh {}
  return $process
}
[WorkBuddyUia]::Root = $root
Reset-ActivationFixture
$ready = Editor ([System.Windows.Automation.ControlType]::Edit)
$ready.Current.HasKeyboardFocus = $true
[CodexVoiceNative]::ActivatedEditor = $ready
[WorkBuddyUia]::Focused = $null
[WorkBuddyUia]::RootReads = 0
$target = Get-WorkBuddyTarget $null
Assert ($target.Composer.Element -eq $ready -and [WorkBuddyUia]::RootReads -ge 2) 'empty tree is initialized then re-read before binding the editor'
Assert ($script:Stages.Contains('enable_accessibility') -and $script:Stages.Contains('validate')) 'activation still passes normal validation before returning a target'
Reset-ActivationFixture
[WorkBuddyUia]::Focused = $ready
$target = Get-WorkBuddyTarget $null
Assert ([CodexVoiceNative]::Requests.Count -eq 0) 'healthy focused editor does not trigger activation'
# Run the complete initial lookup, then a normal recheck with no wake permission.
& {
  [CodexVoiceNative]::InTray = $true
  $requests = [Collections.Generic.List[int]]::new()
  function Request-TrayPage($agent,$owner) {
    $requests.Add($owner.Id)
    [CodexVoiceNative]::InTray = $false
    return $true
  }
  function Get-Process {
    [CmdletBinding()] param($Name)
    $p = [pscustomobject]@{Id=20; SessionId=[Diagnostics.Process]::GetCurrentProcess().SessionId;
      StartTime=[datetime]'2026-01-01'; MainWindowHandle=[IntPtr]::Zero; HasExited=$false}
    $p | Add-Member ScriptMethod Refresh {
      if (![CodexVoiceNative]::InTray) { $this.MainWindowHandle = [IntPtr]10 }
    }
    $p.Refresh()
    return $p
  }
  $waits = [Collections.Generic.List[int]]::new()
  function Start-Sleep([int]$Milliseconds) { $waits.Add($Milliseconds) }
  $first = Get-CurrentVisibleTarget 'workbuddy' $null $true
  Assert (($waits -join ',') -eq '40,25,25') 'Recovered focused editor uses the short initial settling intervals'
  $waits.Clear()
  $again = Get-CurrentVisibleTarget 'workbuddy' $null
  Assert (($waits -join ',') -eq '120,120') 'Ordinary recheck keeps the original settling intervals'
  Assert ($first.Composer.Element -eq $ready -and $again.Composer.Element -eq $ready -and
    $requests.Count -eq 1 -and $requests[0] -eq 20) 'A tray wake reuses the editor without a second launch on recheck'
}
[CodexVoiceNative]::Foreground = $false
$script:DeferredForeground = $true
$target = Get-WorkBuddyTarget $null
Assert ($target.Composer.Element -eq $ready -and -not $script:DeferredForeground) 'first recording waits for asynchronous foreground transfer'
Reset-ActivationFixture
[WorkBuddyUia]::Focused = $null
$failure = ''
try { Get-WorkBuddyTarget $null } catch { $failure = $_.Exception.Message }
Assert ($failure -match '输入框未就绪' -and $failure -match 'MSAA应答=2') 'activation response alone never authorizes writing into an absent editor'
Assert ([CodexVoiceNative]::Requests.Count -eq 2) 'unavailable tree exhausts bounded lookup without repeatedly activating'

# Codex.exe can be a CLI, a renderer or the desktop process. Exercise the real
# current_voice selection and foreground checks without ever touching Win32.
& {
  $previousVoice=$script:NativeVoiceAppendOnly; $previousAgent=$script:CurrentComposerAgent
  $script:NativeVoiceAppendOnly=$true; $script:CurrentComposerAgent='codex'
  $sid=[Diagnostics.Process]::GetCurrentProcess().SessionId
  $owner=[pscustomobject]@{ Id=20; SessionId=$sid; StartTime=[datetime]'2026-01-01'; HasExited=$false
    Path='packaged'; MainWindowHandle=[IntPtr]::Zero }
  $owner | Add-Member ScriptMethod Refresh {}
  $helper=[pscustomobject]@{ Id=22; SessionId=$sid; Path='cli'; MainWindowHandle=[IntPtr]::Zero }
  $other=[pscustomobject]@{ Id=23; SessionId=($sid+1); Path='packaged'; MainWindowHandle=[IntPtr]10 }
  $fixture=@{ Processes=@($helper,$owner,$other); Tick={}; Launches=0 }
  function Get-Process { [CmdletBinding()]param($Name) return $fixture.Processes }
  function Start-Sleep([int]$Milliseconds) { & $fixture.Tick }
  function Resolve-VoiceLauncher($agent,$image) { if ($image -eq 'packaged') { return 'trusted' } }
  function Start-Process { $fixture.Launches++; throw 'Unexpected launch' }
  function Request-TrayPage { $fixture.Launches++; throw 'Unexpected launcher' }
  function Get-NativeComposerInputPattern($element) { return $element.Pattern }
  function Expect-Closed($needle,$label) {
    $failure=''
    try { $null=Get-CurrentVisibleTarget 'codex' $null $true } catch { $failure=$_.Exception.Message }
    Assert ($failure.Contains($needle)) "Codex rejects $label"
  }
  try {
    Reset-ActivationFixture
    $root.Current | Add-Member NoteProperty ProcessId 20 -Force
    [WorkBuddyUia]::Focused=$ready
    [CodexVoiceNative]::Mains=[IntPtr[]]@()
    [CodexVoiceNative]::Activations=0
    $fixture.Processes=@($other)
    Expect-Closed '未检测到 Codex' 'a desktop in another Windows session'
    $fixture.Processes=@($helper)
    Expect-Closed '没有可用的桌面窗口' 'a lone CLI with zero MainWindowHandle'
    $fixture.Processes=@($owner,$helper,$other)
    [CodexVoiceNative]::Mains=[IntPtr[]]@(10)
    $owner.Path='D:\Portable\Codex.exe'
    [CodexVoiceNative]::Status=2
    Expect-Closed '无法确认托盘' 'an untrusted hidden window owner'
    [CodexVoiceNative]::Status=0
    $portable=Get-CurrentVisibleTarget 'codex' $null $true
    Assert ($portable.WindowHandle -eq 10 -and $portable.Composer.Element -eq $ready) 'Codex retains a validated visible non-Store desktop'
    $owner.Path='D:\WindowsApps\OpenAI.Codex_1.0_x64__2p2nqsd0c76g0\app\Codex.exe'
    [CodexVoiceNative]::Status=2
    Expect-Closed '无法确认托盘' 'a copied secondary volume path without the real package identity'
    [CodexVoiceNative]::PackageVerified=$true
    $fixture.Tick={ [CodexVoiceNative]::Status=0 }
    $secondDisk=Get-CurrentVisibleTarget 'codex' $null $true
    Assert ($secondDisk.WindowHandle -eq 10 -and [CodexVoiceNative]::Restores -eq 1) 'Codex accepts verified Store family on a secondary disk'
    [CodexVoiceNative]::PackageVerified=$false
    [CodexVoiceNative]::Activations=0
    $owner.Path='packaged'
    [CodexVoiceNative]::Mains=[IntPtr[]]@(10,11)
    [CodexVoiceNative]::ActiveHandle=99
    Expect-Closed '多个 Codex' 'multiple windows without a foreground target'
    [CodexVoiceNative]::ActiveHandle=10
    $chosen=Get-CurrentVisibleTarget 'codex' $null $true
    Assert ($chosen.WindowHandle -eq 10 -and $chosen.ProcessId -eq 20 -and [CodexVoiceNative]::Activations -eq 0) 'Codex keeps explicit foreground among multiple windows without activation'
    [CodexVoiceNative]::Mains=[IntPtr[]]@(10)
    foreach ($status in @(1,2)) {
      [CodexVoiceNative]::Restores=0
      [CodexVoiceNative]::Status=$status
      $fixture.Tick={ [CodexVoiceNative]::Status=0 }
      $chosen=Get-CurrentVisibleTarget 'codex' $null $true
      Assert ($chosen.Composer.Element -eq $ready -and [CodexVoiceNative]::Restores -eq 1) "Codex restores the same HWND once even when MainWindowHandle remains zero, status $status"
    }
    [CodexVoiceNative]::Status=3
    $chosen=Get-CurrentVisibleTarget 'codex' $null $true
    Assert ($chosen.Composer.Element -eq $ready -and !$fixture.Launches) 'Codex waits for the existing renderer without relaunch'
    $bound=Get-CodexVoiceWindow $false
    [CodexVoiceNative]::Status=2
    [CodexVoiceNative]::Restores=0
    $refused=$false
    try { $null=Get-CodexVoiceWindow $false $bound } catch { $refused=$_.Exception.Message.Contains('变化') }
    Assert ($refused -and ![CodexVoiceNative]::Restores) 'Codex cannot restore a hidden window during a bound write'
    [CodexVoiceNative]::Status=0
    $owner.StartTime=$owner.StartTime.AddSeconds(1)
    $refused=$false
    try { $null=Get-CodexVoiceWindow $false $bound } catch { $refused=$_.Exception.Message.Contains('变化') }
    Assert $refused 'Codex rejects PID reuse after admission'
    $root.Current.ProcessId=22
    Expect-Closed '输入页面' 'a foreign UIA root'
    $root.Current.ProcessId=20
    [CodexVoiceNative]::Status=2
    [CodexVoiceNative]::Restores=0
    $fixture.Tick={}
    Expect-Closed '尚未恢复' 'a hidden window which never comes back'
    Assert ([CodexVoiceNative]::Restores -eq 1 -and !$fixture.Launches -and ![CodexVoiceNative]::Appends -and ![CodexVoiceNative]::Enters) 'Codex never launches a replacement process, types or submits during recovery'
  } finally {
    [CodexVoiceNative]::Status=0; [CodexVoiceNative]::ActiveHandle=0
    [CodexVoiceNative]::Mains=[IntPtr[]]@(10)
    $root.Current.PSObject.Properties.Remove('ProcessId')
    $script:NativeVoiceAppendOnly=$previousVoice; $script:CurrentComposerAgent=$previousAgent
  }
}

# Current-task submission uses production selection and guards, with a synthetic
# desktop tree and counted input. Never reads or sends to a real Agent window.
function Assert-TargetCurrent($state, $checkSession) {
  if ($script:TargetChanged) { throw 'DESKTOP_TASK_TARGET_CHANGED' }
}
function Find-BoundedComposerElements($root) { return $script:Buttons }
function Reset-SubmitFixture {
  $script:TargetChanged = $false
  $script:Invokes = 0
  [CodexVoiceNative]::Clicks = 0
  [CodexVoiceNative]::Enters = 0
  [CodexVoiceNative]::ThrowClick = $false
  [CodexVoiceNative]::Foreground = $true
  [System.Windows.Automation.TreeWalker]::Parents.Clear()
  $script:SubmitRoot = Editor ([System.Windows.Automation.ControlType]::Group)
  $script:SubmitRoot.Identity = 10
  $script:SubmitRoot.Current.BoundingRectangle = Rect 0 0 1200 900
  $script:SubmitEditor = Editor ([System.Windows.Automation.ControlType]::Edit)
  $script:SubmitEditor.Value = 'exact task'
  $script:SubmitButton = Editor ([System.Windows.Automation.ControlType]::Button) '' 'Send'
  $script:SubmitButton.Identity = 11
  $script:SubmitButton.Current.BoundingRectangle = Rect 880 640 40 40
  $script:Pattern = [pscustomobject]@{}
  $script:Pattern | Add-Member ScriptMethod Invoke { $script:Invokes++ }
  $script:SubmitButton | Add-Member ScriptMethod TryGetCurrentPattern {
    param($kind, $output) $output.Value = $script:Pattern; return $true
  }
  $script:Buttons = @($script:SubmitButton)
  [System.Windows.Automation.AutomationElement]::Hit = $script:SubmitButton
  [System.Windows.Automation.TreeWalker]::Parents[$script:SubmitButton] = $script:SubmitRoot
  $script:SubmitState = [pscustomobject]@{
    Agent='codex'; CurrentTask=$true; WriteAttempted=$false; WindowHandle=10; Root=$script:SubmitRoot
    Composer=$script:SubmitEditor; LastValue='exact task'
    ProcessId=20; RootHandle=10; ComposerRuntimeId='42,1'; TaskIdentity='current-thread'
  }
}
function Assert-SubmitRejected($expected, $label) {
  $failure = ''
  try { Invoke-SendButton $script:SubmitState $true $true } catch { $failure = $_.Exception.Message }
  Assert ($failure.Contains($expected) -and [CodexVoiceNative]::Clicks -eq 0 -and
    $script:Invokes -eq 0 -and [CodexVoiceNative]::Enters -eq 0) $label
}
Reset-SubmitFixture
Assert ((Invoke-SendButton $SubmitState $true $true) -eq 'send') 'strict ChatGPT task reports send attempt'
Assert ([CodexVoiceNative]::Clicks -eq 1 -and $Invokes -eq 0 -and [CodexVoiceNative]::Enters -eq 0 -and
  [CodexVoiceNative]::ClickX -eq 900 -and [CodexVoiceNative]::ClickY -eq 660) 'one native button-center click, no Invoke or Enter replay'
foreach ($mode in @('queue','steer')) {
  Reset-SubmitFixture
  $SubmitButton.Current.Name = $mode
  Assert ((Invoke-SendButton $SubmitState $true $true) -eq $mode -and [CodexVoiceNative]::Clicks -eq 1) "$mode mode preserved"
}
Reset-SubmitFixture
$SubmitButton | Add-Member ScriptMethod TryGetCurrentPattern { param($kind, $output) return $false } -Force
Assert ((Invoke-SendButton $SubmitState $true $true) -eq 'send' -and [CodexVoiceNative]::Clicks -eq 1) 'semantic native button does not require InvokePattern'
Reset-SubmitFixture
$SubmitState.CurrentTask = $false
Assert ((Invoke-SendButton $SubmitState $true $true) -eq 'send' -and $Invokes -eq 1 -and [CodexVoiceNative]::Clicks -eq 0) 'ordinary voice-confirm path unchanged'
Reset-SubmitFixture
$SubmitState.Agent = 'claude'
Assert ((Invoke-SendButton $SubmitState $true $true) -eq 'send' -and $Invokes -eq 1 -and [CodexVoiceNative]::Clicks -eq 0) 'other Agent submission path unchanged'
Reset-SubmitFixture
$TargetChanged = $true
Assert-SubmitRejected 'DESKTOP_TASK_TARGET_CHANGED' 'changed target fails before input'
Reset-SubmitFixture
[CodexVoiceNative]::Foreground = $false
Assert-SubmitRejected 'DESKTOP_TASK_TARGET_CHANGED' 'lost foreground fails before input'
Reset-SubmitFixture
$SubmitEditor.Value = 'user edited draft'
Assert-SubmitRejected 'DESKTOP_TASK_READBACK_CHANGED' 'changed draft fails before input'
Reset-SubmitFixture
$SubmitButton.Current.IsEnabled = $false
Assert-SubmitRejected 'DESKTOP_TASK_SEND_UNAVAILABLE' 'disabled button does not fall back to Enter'
Reset-SubmitFixture
$SubmitButton.Current.Name = 'Stop'
Assert-SubmitRejected 'DESKTOP_TASK_SEND_UNAVAILABLE' 'stop button is never clicked'
Reset-SubmitFixture
$Buttons = @($SubmitButton, $SubmitButton)
Assert-SubmitRejected 'Expected one enabled send button' 'ambiguous buttons fail closed'
Reset-SubmitFixture
$SubmitButton.Current.BoundingRectangle = Rect 880 910 40 40
Assert-SubmitRejected 'DESKTOP_TASK_SEND_UNAVAILABLE' 'button outside composer is refused'
Reset-SubmitFixture
[System.Windows.Automation.AutomationElement]::Hit = $SubmitRoot
Assert-SubmitRejected 'DESKTOP_TASK_SEND_UNAVAILABLE' 'covered button is refused'
Reset-SubmitFixture
[System.Windows.Automation.TreeWalker]::Parents.Clear()
Assert-SubmitRejected 'DESKTOP_TASK_SEND_UNAVAILABLE' 'hit without target-root ancestry is refused'
Reset-SubmitFixture
$icon = Editor ([System.Windows.Automation.ControlType]::Custom)
$icon.Identity = 12
[System.Windows.Automation.AutomationElement]::Hit = $icon
[System.Windows.Automation.TreeWalker]::Parents[$icon] = $SubmitButton
Assert ((Invoke-SendButton $SubmitState $true $true) -eq 'send' -and [CodexVoiceNative]::Clicks -eq 1) 'button icon hit accepts only the same button ancestry'
Reset-SubmitFixture
[CodexVoiceNative]::ThrowClick = $true
$failure = ''
try { Invoke-SendButton $SubmitState $true $true } catch { $failure = $_.Exception.Message }
Assert ($failure.Contains('uncertain native input') -and [CodexVoiceNative]::Clicks -eq 1 -and
  $Invokes -eq 0 -and [CodexVoiceNative]::Enters -eq 0) 'uncertain click propagates without any retry'
Reset-SubmitFixture
$SubmitEditor.Value = 'manually revised existing draft'
$SubmitState.LastValue = $SubmitEditor.Value
$snapshot = Get-TaskDraftSnapshot $SubmitState
Assert ($snapshot.text -ceq $SubmitEditor.Value) 'snapshot uses the current manually edited draft, not a cached payload'
Assert-TaskDraftSnapshot $SubmitState ([pscustomobject]$snapshot)
Assert ([CodexVoiceNative]::Clicks -eq 0 -and $Invokes -eq 0) 'snapshot verification is read-only'
$SubmitEditor.Value = 'edit made during dispatch'
$failure = ''
try { Assert-TaskDraftSnapshot $SubmitState ([pscustomobject]$snapshot) } catch { $failure = $_.Exception.Message }
Assert ($failure.Contains('DESKTOP_TASK_READBACK_CHANGED')) 'edit after snapshot prevents stale replacement'
$SubmitEditor.Value = $snapshot.text
$SubmitState.TaskIdentity = 'another-thread'
$failure = ''
try { Assert-TaskDraftSnapshot $SubmitState ([pscustomobject]$snapshot) } catch { $failure = $_.Exception.Message }
Assert ($failure.Contains('DESKTOP_TASK_TARGET_CHANGED')) 'snapshot cannot be appended to another conversation'
Reset-SubmitFixture
function Get-BoundComposerRoot($state) { Assert-TargetCurrent $state $true; return $state.Root }
function Focus-Composer($state) {}
function Wait-ComposerText($state, $text, $timeoutMs) { return $true }
$SubmitState | Add-Member NoteProperty BaseValue ''
$SubmitState | Add-Member NoteProperty LastSessionCheck 0
$exact = "  user indentation`n    preserved`n`nnew request"
Set-ComposerText $SubmitState $exact $true $true
Assert ([CodexVoiceNative]::ReplacedText -ceq $exact -and $SubmitState.LastValue -ceq $exact) 'task dispatch preserves leading indentation and line breaks exactly'

foreach ($id in @('deepseek-harness','doubao-work','qianwen-work','antigravity','trae','qoder','mimocode')) {
  Reset-SubmitFixture
  $SubmitState.Agent = $id
  [WorkBuddyUia]::Buttons = @($SubmitButton)
  $snapshot = Get-TaskDraftSnapshot $SubmitState
  Assert ($snapshot.target.agent -ceq $id) "$id pins its own target"
  Assert-TaskDraftSnapshot $SubmitState ([pscustomobject]$snapshot)
  Assert ((Invoke-SendButton $SubmitState $true $true) -ceq 'send' -and $Invokes -eq 1) "$id invokes Send exactly once"
  $SubmitState.Agent = 'codex'
  $failure = ''
  try { Assert-TaskDraftSnapshot $SubmitState ([pscustomobject]$snapshot) } catch { $failure = $_.Exception.Message }
  Assert ($failure.Contains('DESKTOP_TASK_TARGET_CHANGED')) "$id cannot reuse a snapshot after switching"
}
Reset-SubmitFixture
$SubmitState.Agent = 'doubao-work'
[WorkBuddyUia]::Buttons = @()
[WorkBuddyUia]::DoubaoSendButtons = @($SubmitButton)
Assert ((Invoke-SendButton $SubmitState $true $true) -ceq 'send' -and $Invokes -eq 1) 'Doubao resolves its owned Send button by automation ID'
[WorkBuddyUia]::DoubaoSendButtons = @()
foreach ($id in @('trae','mimocode','qianwen-work')) {
  Reset-SubmitFixture
  $SubmitState.Agent = $id
  $SubmitButton.Current.Name = ''
  $SubmitButton.Current.ClassName = if ($id -eq 'trae') { 'chat-input-v2-send-button' } elseif ($id -eq 'qianwen-work') { 'SendButton-send' } else { 'send-btn' }
  [WorkBuddyUia]::Buttons = @($SubmitButton)
  [WorkBuddyUia]::SharedComposer = $false
  Assert-SubmitRejected 'DESKTOP_TASK_SEND_UNAVAILABLE' "$id rejects an unlabeled button outside the pinned editor"
  [WorkBuddyUia]::SharedComposer = $true
  Assert ((Invoke-SendButton $SubmitState $true $true) -ceq 'send' -and $Invokes -eq 1) "$id recognizes the exact editor-owned Send button"
  $SubmitButton.Current.Name = 'Stop'
  $failure = ''
  try { Invoke-SendButton $SubmitState $true $true } catch { $failure = $_.Exception.Message }
  Assert ($failure.Contains('DESKTOP_TASK_SEND_UNAVAILABLE') -and $Invokes -eq 1) "$id rejects a Stop control even if its class is unchanged"
}
[WorkBuddyUia]::Buttons = @()
Reset-SubmitFixture
$SubmitState.Agent = 'workbuddy'
$SubmitEditor.Value = "  manually edited WorkBuddy draft`n    keep indentation"
$SubmitState.LastValue = $SubmitEditor.Value
$snapshot = Get-TaskDraftSnapshot $SubmitState
Assert ($snapshot.target.agent -ceq 'workbuddy' -and $snapshot.text -ceq $SubmitEditor.Value) 'WorkBuddy uses the same read-only snapshot protocol'
Assert-TaskDraftSnapshot $SubmitState ([pscustomobject]$snapshot)
$SubmitState.Agent = 'codex'
$failure = ''
try { Assert-TaskDraftSnapshot $SubmitState ([pscustomobject]$snapshot) } catch { $failure = $_.Exception.Message }
Assert ($failure.Contains('DESKTOP_TASK_TARGET_CHANGED')) 'a WorkBuddy draft cannot cross into the Codex adapter'
$SubmitState.Agent = 'workbuddy'
$SubmitEditor.Value = 'changed after snapshot'
$failure = ''
try { Assert-TaskDraftSnapshot $SubmitState ([pscustomobject]$snapshot) } catch { $failure = $_.Exception.Message }
Assert ($failure.Contains('DESKTOP_TASK_READBACK_CHANGED')) 'WorkBuddy edits during a transaction prevent overwrite'
Reset-SubmitFixture
$SubmitState.Agent = 'workbuddy'
$SubmitState | Add-Member NoteProperty BaseValue 'existing prefix'
$SubmitState | Add-Member NoteProperty LastSessionCheck 0
[CodexVoiceNative]::Replacements = 0
Set-ComposerText $SubmitState $exact $true $true
Assert ([CodexVoiceNative]::Replacements -eq 1 -and [CodexVoiceNative]::ReplacedText -ceq $exact) 'WorkBuddy exact payload is written once without duplicating BaseValue'
function Wait-ComposerText($state, $text, $timeoutMs) { return $false }
[CodexVoiceNative]::Replacements = 0
$failure = ''
try { Set-ComposerText $SubmitState 'another request' $true $true } catch { $failure = $_.Exception.Message }
Assert ($failure.Contains('COMPOSER_WRITE_ACK_UNKNOWN') -and [CodexVoiceNative]::Replacements -eq 1) 'uncertain WorkBuddy writes are never retried'
function Test-MiMoVoiceFixtures {
  # Reload the production checks overridden by the current-task fixtures above.
  # Only process/UIA providers and actual keyboard/button effects are synthetic.
  foreach ($name in @('Get-BoundComposerRoot','Get-TaskWindowIdentity','Test-NativeVoiceEditorIdentity',
      'Assert-NativeVoiceComposer','Assert-WorkBuddyVoiceBinding','Assert-RetainedVoiceBinding','Reacquire-BoundComposer','Get-NativeVoiceValueHash',
      'Read-NativeVoiceOwnedDraft','Append-ComposerVoiceText','Assert-NativeVoiceOwnedDraft',
      'Assert-ComposerHasText','Clear-ComposerVoiceText','Focus-Composer','Wait-NativeVoiceSubmitClear')) {
    $definition = $ast.Find({ param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq $name }.GetNewClosure(), $true)
    if (-not $definition) { throw "Missing production function $name" }
    Invoke-Expression $definition.Extent.Text
  }
  function Test-ComposerEditor($element) { return $element.Current.IsEnabled -and -not $element.Current.IsOffscreen }
  function Test-ComposerSameOrDescendant($element, $focused) { return $element -eq $focused }
  function Get-NativeComposerInputPattern($element) { return $element.Pattern }
  function Get-NativeVoiceConversationAnchor($root, $agent) { return $null } # new task page
  function Get-Process {
    [CmdletBinding()] param($Name, $Id)
    if ($Name -and $Name -cne 'Xiaomi MiMo') { throw "Unexpected process probe" }
    if ($Id -and $Id -ne 20) { throw "Unexpected pid" }
    return $processes
  }
  $script:CurrentComposerAgent = 'mimocode'
  $script:NativeVoiceAppendOnly = $true
  foreach ($url in @('https://www.baidu.com/s','about:blank','https://example.com/?x=app://-/renderer/static/index.html',
      'app://-/renderer/static/index.html.evil','app://-/renderer/pages/overlay/index.html')) {
    Assert (-not [CompileOnlyWorkBuddyUia]::MiMoTaskPage($url, 1)) "MiMo rejects an external document [$url] even if it is the only page"
  }
  Assert ([CompileOnlyWorkBuddyUia]::MiMoTaskPage('app://-/renderer/static/index.html#/tasks', 2)) 'MiMo recognizes its explicit app renderer alongside a web panel'
  Assert ([CompileOnlyWorkBuddyUia]::MiMoTaskPage('', 1)) 'MiMo permits one owned document with no URL'
  Assert (-not [CompileOnlyWorkBuddyUia]::MiMoTaskPage('', 2)) 'MiMo refuses split panes with no document URL'
  Assert (-not [CompileOnlyWorkBuddyUia]::MiMoTaskPage('', 0)) 'MiMo refuses an unknown document owner'
  Reset-ActivationFixture
  Reset-SubmitFixture
  $process = [pscustomobject]@{ MainWindowHandle=[IntPtr]10; Id=20; ProcessName='Xiaomi MiMo'
    SessionId=[System.Diagnostics.Process]::GetCurrentProcess().SessionId; HasExited=$false; StartTime=[datetime]::UtcNow }
  $process | Add-Member ScriptMethod Refresh {}
  $processes = @($process)
  $root = [pscustomobject]@{Current=[pscustomobject]@{NativeWindowHandle=10;ProcessId=20;Name='Xiaomi MiMo';BoundingRectangle=(Rect 0 0 1200 900)}}
  [WorkBuddyUia]::Root = $root
  $editor = Editor ([System.Windows.Automation.ControlType]::Edit) 'textbox'
  $editor.Current.HasKeyboardFocus = $true
  $editor.AutomationId = 'composer-input'
  [WorkBuddyUia]::MiMoEditors = @($editor)
  [WorkBuddyUia]::Focused = $editor
  [WorkBuddyUia]::Buttons = @()
  [CodexVoiceNative]::Appends = 0
  [CodexVoiceNative]::Replacements = 0
  [CodexVoiceNative]::Append = { param($text) $editor.Value += $text }
  $target = Get-CurrentVisibleTarget 'mimocode' $null
  Assert ($target.Composer.Element -eq $editor -and $target.Composer.Value -ceq '') 'MiMo new task binds its exact editor without a session, placeholder or CSS hint'
  $editor.Current.Name = '描述任务，输入/调用技能'
  Assert ($null -ne (Get-MiMoVoiceEditor $root $null)) 'MiMo also accepts the measured new-task placeholder'
  foreach ($invalid in @('Composer-input', 'search','address', '')) {
    $editor.AutomationId = $invalid
    $editor.Current.ClassName = 'ProseMirror composer-input'
    $editor.Current.Name = '描述任务，输入/调用技能'
    Assert ($null -eq (Get-MiMoVoiceEditor $root $null)) "MiMo refuses mimicked editor markup with id [$invalid]"
  }
  $editor.AutomationId = 'composer-input'
  $editor.Current.ControlType = [System.Windows.Automation.ControlType]::Document
  Assert ($null -eq (Get-MiMoVoiceEditor $root $null)) 'MiMo refuses the transcript even with an identical id'
  $editor.Current.ControlType = [System.Windows.Automation.ControlType]::Edit
  $editor.Owned = $false
  Assert ($null -eq (Get-MiMoVoiceEditor $root $null)) 'MiMo refuses a foreign matching editor'
  $editor.Owned = $true
  [WorkBuddyUia]::DocumentId = ''
  Assert ($null -eq (Get-MiMoVoiceEditor $root $null)) 'MiMo refuses a nested or foreign web renderer with an identical id'
  [WorkBuddyUia]::DocumentId = 'main'
  $editor.Pattern.Current.IsReadOnly = $true
  Assert ($null -eq (Get-MiMoVoiceEditor $root $null)) 'MiMo refuses a read-only editor'
  $editor.Pattern.Current.IsReadOnly = $false
  $other = Editor ([System.Windows.Automation.ControlType]::Edit) 'searchbox'
  [WorkBuddyUia]::Focused = $other
  $refused = $false
  try { Get-MiMoVoiceEditor $root $null } catch { $refused = $true }
  Assert $refused 'MiMo does not redirect focus from a search field'
  [WorkBuddyUia]::Focused = $editor
  [WorkBuddyUia]::MiMoEditors = @($editor,$other)
  $refused = $false
  try { Get-CurrentVisibleTarget 'mimocode' $null } catch { $refused = $_.Exception.Message -match '唯一可写' }
  Assert $refused 'MiMo duplicate editors cannot fall through to the generic focused editor'
  [WorkBuddyUia]::MiMoEditors = @($editor)
  foreach ($scenario in @('absent','multiple','popup','foreign','other-session')) {
    $processes = @($process)
    if ($scenario -eq 'absent') { $processes = @() }
    if ($scenario -eq 'multiple') { $processes = @($process,$process) }
    if ($scenario -eq 'popup') { [CodexVoiceNative]::OnlyMiMoWindow = $false }
    if ($scenario -eq 'foreign') { $process.ProcessName = 'chrome' }
    if ($scenario -eq 'other-session') { $process.SessionId++ }
    $refused = $false
    try { Get-CurrentVisibleTarget 'mimocode' $null } catch { $refused = $_.Exception.Message -match '唯一' }
    Assert $refused "MiMo rejects $scenario window without another Agent fallback"
    [CodexVoiceNative]::OnlyMiMoWindow = $true
    $process.ProcessName = 'Xiaomi MiMo'
    $process.SessionId = [System.Diagnostics.Process]::GetCurrentProcess().SessionId
  }
  $editor.Value = "  原稿，`n    保留。"
  $editor.Current.Name = ''
  $editor.Current.ClassName = ''
  $target = Get-CurrentVisibleTarget 'mimocode' $null
  $state = @{
    Agent='mimocode'; CurrentVisible=$true; NativeVoiceAppendOnly=$true; NativeUia=$true
    ProcessId=20; WindowHandle=10; RootHandle=10; Root=$root; ProcessStartTicks=$process.StartTime.Ticks
    Composer=$editor; ComposerRuntimeId=(Get-ElementRuntimeId $editor); BaseValue=$target.Composer.Value
    MiMoDocument='main'; TaskIdentity=(Get-TaskWindowIdentity $root 'mimocode')
    NativeVoiceAttempted=$false; NativeVoiceWritten=$false; NativeVoiceSubmitAttempted=$false
  }
  foreach ($scenario in @('changed-draft','lost-focus','another-window','recycled-editor','new-page','new-task','new-process')) {
    if ($scenario -eq 'changed-draft') { $editor.Value = '用户刚改了原稿' }
    if ($scenario -eq 'lost-focus') { [WorkBuddyUia]::Focused = $other }
    if ($scenario -eq 'another-window') { [CodexVoiceNative]::Foreground = $false }
    if ($scenario -eq 'recycled-editor') { $editor.Identity++ }
    if ($scenario -eq 'new-page') { [WorkBuddyUia]::DocumentId = 'second' }
    if ($scenario -eq 'new-task') { $root.Current.Name = 'another task' }
    if ($scenario -eq 'new-process') { $state.ProcessStartTicks++ }
    $refused = $false
    try { Append-ComposerVoiceText $state '不应写入' } catch { $refused = $true }
    Assert ($refused -and [CodexVoiceNative]::Appends -eq 0) "MiMo aborts $scenario before input"
    $editor.Value = $state.BaseValue
    [WorkBuddyUia]::Focused = $editor
    [CodexVoiceNative]::Foreground = $true
    $editor.Identity = 1
    [WorkBuddyUia]::DocumentId = 'main'
    $root.Current.Name = 'Xiaomi MiMo'
    $state.ProcessStartTicks = $process.StartTime.Ticks
  }
  Append-ComposerVoiceText $state '追加一段！'
  Assert-MiMoVoiceAppend $state
  Append-ComposerVoiceText $state '追加一段！'
  foreach ($bad in @($state.BaseValue, $state.NativeVoiceText, ($state.NativeVoiceOwnedValue + $state.NativeVoiceText))) {
    $corrupt = $state.Clone()
    $corrupt.NativeVoiceOwnedValue = $bad
    $refused = $false
    try { Assert-MiMoVoiceAppend $corrupt } catch { $refused = $_.Exception.Message -match 'COMPOSER_WRITE_ACK_UNKNOWN' }
    Assert ($refused -and -not $corrupt.NativeVoiceWritten) 'MiMo rejects a lost original, missing append or duplicated segment before confirmation'
  }
  Clear-ComposerVoiceText $state
  Assert ($editor.Value -ceq "  原稿，`n    保留。追加一段！" -and [CodexVoiceNative]::Appends -eq 1 -and
    $state.NativeVoiceWritten -and $Invokes -eq 0 -and [CodexVoiceNative]::Replacements -eq 0 -and
    [CodexVoiceNative]::Enters -eq 0) 'MiMo appends once, preserves the original on release, never auto-submits'
  $SubmitButton.Current.Name = ''
  $SubmitButton.AutomationId = 'send-btn'
  [WorkBuddyUia]::Buttons = @($SubmitButton)
  foreach ($scenario in @('no-button','mic','stop','wrong-owner','multiple','edited-draft','lost-focus')) {
    if ($scenario -eq 'no-button') { [WorkBuddyUia]::Buttons = @() }
    if ($scenario -eq 'mic') { $SubmitButton.AutomationId = 'mic-btn' }
    if ($scenario -eq 'stop') { $SubmitButton.Current.Name = 'Stop' }
    if ($scenario -eq 'wrong-owner') { $SubmitButton.Owned = $false }
    if ($scenario -eq 'multiple') { [WorkBuddyUia]::Buttons = @($SubmitButton,$SubmitButton) }
    if ($scenario -eq 'edited-draft') { $editor.Value = '手改稿' }
    if ($scenario -eq 'lost-focus') { [WorkBuddyUia]::Focused = $other }
    $refused = $false
    try { Invoke-SendButton $state } catch { $refused = $true }
    Assert ($refused -and $Invokes -eq 0 -and [CodexVoiceNative]::Enters -eq 0) "MiMo confirmation refuses $scenario without Enter"
    [WorkBuddyUia]::Buttons = @($SubmitButton)
    $SubmitButton.AutomationId = 'send-btn'
    $SubmitButton.Current.Name = ''
    $SubmitButton.Owned = $true
    $editor.Value = $state.NativeVoiceOwnedValue
    [WorkBuddyUia]::Focused = $editor
  }
  Assert-ComposerHasText $state
  Assert ((Invoke-SendButton $state) -eq 'send' -and $Invokes -eq 1) 'MiMo explicit confirmation invokes its exact send control once'
  $refused = $false
  try { Invoke-SendButton $state } catch { $refused = $true }
  Assert ($refused -and $Invokes -eq 1 -and [CodexVoiceNative]::Enters -eq 0) 'MiMo never repeats a confirmation'
  $editor.Value = ''
  $SubmitButton.Current.IsEnabled = $false
  Assert (Wait-NativeVoiceSubmitClear $state) 'MiMo observes empty editor and disabled icon without sending again'

  # Reuse the isolated UIA provider to exercise WorkBuddy's live editor path.
  Reset-ActivationFixture
  Reset-SubmitFixture
  $script:CurrentComposerAgent = 'workbuddy'
  $script:NativeVoiceAppendOnly = $true
  $process.ProcessName = 'WorkBuddy'
  $root.Current.Name = 'WorkBuddy'
  [WorkBuddyUia]::Root = $root
  [WorkBuddyUia]::MiMoEditors = @()
  $editor.AutomationId = ''
  $editor.Value = "  原稿，`n    保留。"
  $editor.Current.HasKeyboardFocus = $true
  [CodexVoiceNative]::Appends = 0
  [CodexVoiceNative]::Replacements = 0
  [CodexVoiceNative]::Append = { param($text) $editor.Value += $text }
  $state = @{
    Agent='workbuddy'; CurrentVisible=$true; NativeVoiceAppendOnly=$true; NativeUia=$true
    ProcessId=20; WindowHandle=10; RootHandle=10; Root=$root; ProcessStartTicks=$process.StartTime.Ticks
    Composer=$editor; ComposerRuntimeId=(Get-ElementRuntimeId $editor); BaseValue=$editor.Value
    NativeVoiceAttempted=$false; NativeVoiceWritten=$false; NativeVoiceSubmitAttempted=$false
  }
  foreach ($scenario in @('lost-focus','another-window')) {
    $script:Stages.Clear()
    $failed = $state.Clone()
    [WorkBuddyUia]::Focused = if ($scenario -eq 'lost-focus') { $other } else { $editor }
    [CodexVoiceNative]::Foreground = $scenario -ne 'another-window'
    $refused = $false
    try { Append-ComposerVoiceText $failed '不应写入' } catch { $refused = $_.Exception.Message -eq 'DESKTOP_TASK_TARGET_CHANGED' }
    Assert ($refused -and -not $failed.NativeVoiceAttempted -and [CodexVoiceNative]::Appends -eq 0 -and
      -not $script:Stages.Contains('sendinput_begin') -and $editor.Value -ceq $state.BaseValue) "WorkBuddy aborts $scenario before input"
  }
  [WorkBuddyUia]::Focused = $editor
  [CodexVoiceNative]::Foreground = $true
  [WorkBuddyUia]::RootReads = 0
  $script:Stages.Clear()
  $rootReadsByStage = [System.Collections.Generic.List[int]]::new()
  function Write-ComposerProgress([string]$stage) {
    $script:Stages.Add($stage)
    $rootReadsByStage.Add([WorkBuddyUia]::RootReads)
  }
  Append-ComposerVoiceText $state '追加一段！'
  Assert ($state.NativeVoiceWritten -and [CodexVoiceNative]::Appends -eq 1 -and
    $editor.Value -ceq ($state.BaseValue + '追加一段！') -and $state.NativeVoiceOwnedValue -ceq $editor.Value) 'WorkBuddy appends once and reads back the intact original draft'
  $expectedStages = 'prewrite_validate_begin,prewrite_validate_end,focus_begin,focus_end,sendinput_begin,sendinput_end,readback_first_match,readback_stable'
  Assert (($script:Stages -join ',') -ceq $expectedStages) 'WorkBuddy records all eight native append stages in order'
  Assert ([WorkBuddyUia]::RootReads -eq 1 -and ($rootReadsByStage -join ',') -ceq '0,0,0,0,0,0,0,1') 'WorkBuddy reopens the live root only once for final validation'
  Append-ComposerVoiceText $state '追加一段！'
  Assert ([CodexVoiceNative]::Appends -eq 1 -and [WorkBuddyUia]::RootReads -eq 1 -and
    ($script:Stages -join ',') -ceq $expectedStages -and $editor.Value -ceq $state.NativeVoiceOwnedValue -and
    [CodexVoiceNative]::Replacements -eq 0 -and [CodexVoiceNative]::Enters -eq 0 -and
    $Invokes -eq 0 -and -not $state.NativeVoiceSubmitAttempted) 'WorkBuddy ignores duplicate final callbacks without rewriting or submitting'

  # A confirmed current voice fallback must not reclaim focus. Even a stale
  # HasKeyboardFocus value cannot authorize Enter on the user's next page.
  & {
    function Focus-Composer($state) { throw 'Unexpected refocus after binding' }
    function Start-WorkBuddyVoiceReceipt($state) {} # Real marker tested separately.
    function Get-VoiceProcesses($names,$sid) {
      if ($names -notcontains 'Codex' -or $sid -ne $process.SessionId) { throw 'Unexpected Codex voice owner' }
      return $process
    }
    function Resolve-VoiceLauncher($agent) { if ($agent -eq 'codex') { return 'trusted' } }
    [WorkBuddyUia]::Buttons = @()
    foreach ($agent in 'workbuddy','codex') {
      $script:CurrentComposerAgent = $agent
      $confirm = $state.Clone()
      $confirm.Agent = $agent
      [CodexVoiceNative]::Enters = 0
      [WorkBuddyUia]::Focused = $other
      $failure = ''
      try { Invoke-SendButton $confirm } catch { $failure = $_.Exception.Message }
      Assert ($failure -ceq 'DESKTOP_TASK_TARGET_CHANGED' -and
        !$confirm.NativeVoiceSubmitAttempted -and [CodexVoiceNative]::Enters -eq 0) "$agent refuses Enter after focus leaves the editor"
      [WorkBuddyUia]::Focused = $editor
      Assert ((Invoke-SendButton $confirm) -ceq 'enter' -and $confirm.NativeVoiceSubmitAttempted -and
        [CodexVoiceNative]::Enters -eq 1) "$agent explicit confirmation keeps the validated Enter fallback"
    }
  }
  $script:CurrentComposerAgent = 'workbuddy'
  $state.NativeVoiceSubmitAttempted = $true
  $editor.Value = ''
  $SubmitButton.Current.Name = '发送消息'
  $SubmitButton.Current.IsEnabled = $false
  [WorkBuddyUia]::Buttons = @($SubmitButton)
  Assert (Wait-NativeVoiceSubmitClear $state) 'WorkBuddy without a Hook receipt still checks empty editor and stable disabled send'
  $SubmitButton.Current.IsEnabled = $true
  Assert (!(Wait-NativeVoiceSubmitClear $state)) 'WorkBuddy without a Hook receipt refuses enabled send as proof'
}
Test-MiMoVoiceFixtures
function Test-MiniMaxVoiceInput($root, $editor) {
  foreach ($name in @('Get-BoundComposerRoot','Test-NativeVoiceEditorIdentity','Test-MiniMaxSelectedSession','Assert-ComposerFallbackText',
      'Assert-MiniMaxWindow','Assert-NativeVoiceConversation','Assert-RetainedVoiceBinding',
      'Assert-NativeVoiceComposer','Get-NativeVoiceValueHash','Read-NativeVoiceOwnedDraft','Append-ComposerVoiceText')) {
    $definition = $ast.Find({ param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq $name }.GetNewClosure(), $true)
    if (-not $definition) { throw "Missing production function $name" }
    Invoke-Expression $definition.Extent.Text
  }
  $process = [pscustomobject]@{ MainWindowHandle=[IntPtr]10; Id=20; StartTime=[datetime]::UtcNow; Refreshes=0 }
  $process | Add-Member ScriptMethod Refresh { $this.Refreshes++ }
  function Get-Process { [CmdletBinding()] param($Id) if ($Id -ne 20) { throw 'Wrong PID' }; return $process }
  function Assert-MiniMaxProcess($p) { if ($p.Id -ne 20) { throw 'Wrong MiniMax process' } }
  function Test-ComposerEditor($element) { return $element.Current.IsEnabled -and -not $element.Current.IsOffscreen }
  function Test-ComposerSameOrDescendant($element, $focused) { return $element -eq $focused }
  function Focus-Composer { throw 'MiniMax must not redirect focus after begin' }
  Reset-ActivationFixture
  Reset-SubmitFixture
  $root.Current | Add-Member NoteProperty ProcessId 20
  $editor.Current.HasKeyboardFocus = $true
  $editor.Current.Name = '输入消息'
  $editor.Current | Add-Member NoteProperty HelpText ''
  $editor | Add-Member ScriptMethod GetCurrentPropertyValue {
    param($property)
    switch ($property) {
      30005 { return $this.Current.Name }
      30013 { return $this.Current.HelpText }
      30101 { return 'group' }
    }
  } -Force
  Assert-ComposerFallbackText $editor "输入消息`n" $true
  foreach ($case in @('unverified-range','hint-only','matching-help','no-focus','different-agent')) {
    if ($case -eq 'matching-help') { $editor.Current.HelpText = $editor.Current.Name }
    if ($case -eq 'no-focus') { $editor.Current.HasKeyboardFocus = $false }
    if ($case -eq 'different-agent') { $script:CurrentComposerAgent = 'workbuddy' }
    $text = if ($case -eq 'hint-only') { '输入消息' } else { "输入消息`n" }
    $refused = $false
    try { Assert-ComposerFallbackText $editor $text ($case -ne 'unverified-range') }
    catch { $refused = $_.Exception.Message -match 'COMPOSER_DRAFT_SEMANTICS_UNKNOWN' }
    Assert $refused "MiniMax Name match is not draft proof for $case"
    $editor.Current.HelpText = ''
    $editor.Current.HasKeyboardFocus = $true
    $script:CurrentComposerAgent = 'minimax'
  }
  [WorkBuddyUia]::Root = $root
  [WorkBuddyUia]::Focused = $editor
  [WorkBuddyUia]::DocumentId = 'main'
  [CodexVoiceNative]::Appends = 0
  [CodexVoiceNative]::Append = { param($text) $editor.Value += $text }
  $item = Editor ([System.Windows.Automation.ControlType]::Button) '' '当前会话'
  $active = 'mavis-sidebar-item bg-bg_interaction_tertiary_hover'
  $item.Current.ClassName = $active
  $state = @{
    Agent='minimax'; CurrentVisible=$true; NativeVoiceAppendOnly=$true; NativeUia=$true
    ProcessId=20; WindowHandle=10; RootHandle=10; Root=$root; ProcessStartTicks=$process.StartTime.Ticks
    Composer=$editor; ComposerRuntimeId=(Get-ElementRuntimeId $editor); MiniMaxDocument='main'
    NativeVoiceAnchor=@{Element=$item;RuntimeId=(Get-ElementRuntimeId $item);Name=$item.Current.Name}
  }
  # Exercise the real initial focus wait in its own scope. During append,
  # the outer mock still rejects any second focus request.
  & {
    $focus = $ast.Find({ param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq 'Focus-Composer' }, $true)
    Invoke-Expression $focus.Extent.Text
    $delay = @{ requests=0; ticks=0; readyAt=4 }
    $editor | Add-Member ScriptMethod SetFocus { $delay.requests++ } -Force
    function Start-Sleep([int]$Milliseconds) {
      $delay.ticks++
      if ($delay.ticks -eq $delay.readyAt) { $editor.Current.HasKeyboardFocus = $true }
    }
    $editor.Current.HasKeyboardFocus = $false
    Focus-Composer $state
    Assert ($delay.requests -eq 1 -and $delay.ticks -eq 4) 'MiniMax waits for delayed keyboard focus in the original editor'
    $delay.readyAt = 100
    $editor.Current.HasKeyboardFocus = $false
    $refused = $false
    try { Focus-Composer $state } catch { $refused = $_.Exception.Message -match 'MiniMax 输入框未能取得焦点' }
    Assert ($refused -and $delay.requests -eq 2 -and [CodexVoiceNative]::Appends -eq 0) 'MiniMax times out without reacquisition or input'
    $editor.Current.HasKeyboardFocus = $true
  }
  foreach ($case in @('popup','disabled','wrong-hwnd','new-process','switched-chat','lost-focus','changed-document')) {
    $process.Refreshes = 0
    if ($case -eq 'popup') { [CodexVoiceNative]::MiniMaxConflicts = 5 }
    if ($case -eq 'disabled') { [CodexVoiceNative]::MiniMaxEnabled = $false }
    if ($case -eq 'wrong-hwnd') { $process.MainWindowHandle = [IntPtr]11 }
    if ($case -eq 'new-process') { $state.ProcessStartTicks++ }
    if ($case -eq 'switched-chat') { $item.Current.ClassName = 'mavis-sidebar-item hover:bg-bg_interaction_tertiary_hover' }
    if ($case -eq 'lost-focus') { [WorkBuddyUia]::Focused = $item }
    if ($case -eq 'changed-document') { [WorkBuddyUia]::DocumentId = 'preview' }
    $refused = $false
    try { Append-ComposerVoiceText $state '不应写入' } catch { $refused = $true }
    Assert ($refused -and [CodexVoiceNative]::Appends -eq 0 -and $process.Refreshes -le 3) "MiniMax rejects $case before typing"
    [CodexVoiceNative]::MiniMaxConflicts = 0
    [CodexVoiceNative]::MiniMaxEnabled = $true
    $process.MainWindowHandle = [IntPtr]10
    $state.ProcessStartTicks = $process.StartTime.Ticks
    $item.Current.ClassName = $active
    [WorkBuddyUia]::Focused = $editor
    [WorkBuddyUia]::DocumentId = 'main'
  }
  $process.Refreshes = 0
  [CodexVoiceNative]::MiniMaxConflicts = 2
  Append-ComposerVoiceText $state '追加测试'
  Append-ComposerVoiceText $state '追加测试'
  Assert ($process.Refreshes -eq 2 -and $state.NativeVoiceOwnedValue -ceq '原文追加测试' -and
    $state.NativeVoiceWritten -and [CodexVoiceNative]::Appends -eq 1 -and [CodexVoiceNative]::Enters -eq 0 -and
    $Invokes -eq 0) 'MiniMax recovers a brief window conflict, appends once and never sends'
  $editor.Value = ''
  $state.NativeVoiceText = $editor.Current.Name
  Assert (!(Read-NativeVoiceOwnedDraft $state 100)) 'MiniMax never counts the placeholder as draft readback'
}

function Test-MiniMaxFixtures {
  $script:CurrentComposerAgent = 'minimax'
  $script:NativeVoiceAppendOnly = $true
  function Get-NativeComposerInputPattern($element) { return $element.Pattern }
  Assert (Test-CurrentElectronAgent 'minimax') 'MiniMax uses the current Electron editor'
  $image = 'C:\Program Files\MiniMax Code\MiniMax Code.exe'
  foreach ($title in @('MiniMax Code', 'MiniMax Agent', '计划 — MiniMax Code')) {
    Assert ([CompileOnlyNative]::MiniMaxWindowTitle($title)) "MiniMax admits the owned title $title"
  }
  foreach ($title in @('MiniMax Code - Chrome', 'MiniMax Code Help', 'MiniMax', 'Xiaomi MiMo', '')) {
    Assert (-not [CompileOnlyNative]::MiniMaxWindowTitle($title)) "MiniMax refuses unrelated title [$title]"
  }
  foreach ($url in @('app://./archon', 'app://./archon/', 'app://./archon?view=chat', 'app://./archon/#/project')) {
    Assert ([CompileOnlyWorkBuddyUia]::MiniMaxTaskPage($url, 2, $null)) "MiniMax admits exact main renderer $url with a separate preview"
  }
  foreach ($url in @('https://agent.minimax.io/chat','about:blank','app://-/renderer/static/index.html',
      'app://./archon-mini-chat', 'app://./archon/login', 'app://./login', 'app://./webview-host',
      'app://./archon/../login', 'app://./archon%2F..%2Flogin', 'app://./archon#/login',
      'app://./archon?redirect=https://example.com', 'app://./archon.exe', 'app://other/archon',
      'app://./archon?view=chat#/login', 'app://./archon/#/project/../login', ('app://./archon' + [char]10),
      'app://.@example.org/archon', 'https://example.org/?page=app://./archon', '  ',
      'file:///C:/Program%20Files/MiniMax%20Code/resources/app.asar/dist/webview-host/index.html',
      'file:///C:/Program%20Files/MiniMax%20Code/resources/app.asar/out/login/index.html',
      'file:///C:/Program%20Files/MiniMax%20Code/resources/app.asar/out/archon-mini-chat/index.html',
      'file:///C:/Program%20Files/MiniMax%20Code/resources/app.asar/out/login/../archon/index.html',
      'file:///C:/Program%20Files/MiniMax%20Code/resources/app.asar/out/login/%2e%2E/index.html',
      'file:///C:/Program%20Files/MiniMax%20Code%2Fresources/app.asar/out/index.html',
      'file:///C:/Program%20Files/MiniMax%20Code/resources/app.asar/out/index.html#/login',
      'file:///D:/Program%20Files/MiniMax%20Code/resources/app.asar/out/index.html',
      'file:///C:/Users/Test/Downloads/MiniMax%20Code/resources/app.asar/out/index.html',
      'file:///C:/Users/Test/Downloads/index.html', 'file://host/MiniMax%20Code/resources/app.asar/out/index.html')) {
    Assert (-not [CompileOnlyWorkBuddyUia]::MiniMaxTaskPage($url, 1, $image)) "MiniMax refuses external document $url"
  }
  $localPage = 'file:///C:/Program%20Files/MiniMax%20Code/resources/app.asar/out/archon/index.html'
  Assert ([CompileOnlyWorkBuddyUia]::MiniMaxTaskPage($localPage, 2, $image)) 'MiniMax distinguishes a packaged renderer from a web panel'
  Assert (-not [CompileOnlyWorkBuddyUia]::MiniMaxTaskPage($localPage, 1, $null)) 'MiniMax file renderer requires an admitted process image'
  Assert ([CompileOnlyWorkBuddyUia]::MiniMaxTaskPage('file:///C:/Program%20Files/MiniMax%20Agent/resources/app.asar/out/index.html', 1, 'C:\Program Files\MiniMax Agent\MiniMax Agent.exe')) 'MiniMax retains the earlier packaged desktop renderer'
  Assert ([CompileOnlyWorkBuddyUia]::MiniMaxTaskPage('', 1, $null)) 'MiniMax permits exactly one URL-less provider document'
  Assert (-not [CompileOnlyWorkBuddyUia]::MiniMaxTaskPage('', 2, $null)) 'MiniMax refuses ambiguous URL-less documents'
  $root = [pscustomobject]@{Current=[pscustomobject]@{NativeWindowHandle=10;BoundingRectangle=(Rect 0 0 1200 900)}}
  $editor = Editor ([System.Windows.Automation.ControlType]::Group) '' '输入消息... (输入 / 唤起命令)'
  $editor.Current.ClassName = 'tiptap ProseMirror rich-text-editor'
  $editor.Pattern = [System.Windows.Automation.TextPattern]::new()
  $editor.Pattern.DocumentRange.ReadOnly = $false
  [WorkBuddyUia]::DocumentId = 'main'
  [WorkBuddyUia]::Editable = @($editor)
  Assert ((Get-MiniMaxEditor $root $null).Element -eq $editor) 'MiniMax accepts the measured Group and TextPattern without ValuePattern'
  $editor.Current.Name = ''
  $editor.Current.ClassName += ' ProseMirror-focused'
  $editor.Value = '原文'
  $search = Editor ([System.Windows.Automation.ControlType]::Edit) 'searchbox' '输入消息'
  $search.Current.HasKeyboardFocus = $true
  [WorkBuddyUia]::Editable = @($editor,$search)
  Assert ((Get-MiniMaxEditor $root $null).Element -eq $editor -and $editor.Value -ceq '原文') 'MiniMax keeps an existing draft and ignores focused browser search'
  [WorkBuddyUia]::DocumentId = ''
  Assert ($null -eq (Get-MiniMaxEditor $root $null)) 'MiniMax refuses even identical markup outside its desktop document'
  [WorkBuddyUia]::DocumentId = 'main'
  $editor.Pattern.DocumentRange.ReadOnly = $true
  Assert ($null -eq (Get-MiniMaxEditor $root $null)) 'MiniMax rejects a read-only Group'
  $editor.Pattern.DocumentRange.ReadOnly = $false
  $other = Editor ([System.Windows.Automation.ControlType]::Group)
  $other.Current.ClassName = $editor.Current.ClassName
  $other.Identity = 77
  [WorkBuddyUia]::Editable = @($editor,$other)
  $refused = $false
  try { Get-MiniMaxEditor $root $null } catch { $refused = $true }
  Assert $refused 'MiniMax never selects from two matching composers'
  [WorkBuddyUia]::Editable = @()
  $state = @{WindowHandle=10; MiniMaxDocument='main'; Composer=$editor; ComposerRuntimeId=(Get-ElementRuntimeId $editor)}
  Assert-MiniMaxEditor $state $root
  [WorkBuddyUia]::DocumentId = 'another'
  $refused = $false
  try { Assert-MiniMaxEditor $state $root } catch { $refused = $true }
  Assert $refused 'MiniMax refuses to transfer a draft across provider documents'
  foreach ($scenario in @('missing','browser','stop')) {
    Reset-SubmitFixture
    $SubmitState.Agent = 'minimax'
    $SubmitState | Add-Member NoteProperty MiniMaxDocument 'main'
    [WorkBuddyUia]::DocumentId = if ($scenario -eq 'browser') { 'preview' } else { 'main' }
    [WorkBuddyUia]::Buttons = @($SubmitButton)
    if ($scenario -eq 'missing') { [WorkBuddyUia]::Buttons = @() }
    if ($scenario -eq 'stop') { $SubmitButton.Current.Name = 'Stop' }
    $failure = ''
    try { Invoke-SendButton $SubmitState } catch { $failure = $_.Exception.Message }
    Assert ($failure -ceq 'DESKTOP_TASK_SEND_UNAVAILABLE' -and $Invokes -eq 0 -and
      [CodexVoiceNative]::Clicks -eq 0 -and [CodexVoiceNative]::Enters -eq 0) "MiniMax refuses $scenario control without Enter"
  }
  Test-MiniMaxVoiceInput $root $editor
}
Test-MiniMaxFixtures
function Test-OrcaFixtures {
  foreach ($name in @('Get-OrcaVoiceEditor','Get-OrcaVoiceTarget',
      'Get-BoundComposerRoot','Test-NativeVoiceEditorIdentity','Assert-NativeVoiceConversation',
      'Assert-NativeVoiceComposer','Get-NativeVoiceValueHash','Read-NativeVoiceOwnedDraft','Append-ComposerVoiceText',
      'Clear-ComposerVoiceText')) {
    $definition = $ast.Find({ param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq $name }.GetNewClosure(), $true)
    if (!$definition) { throw "Missing production function $name" }
    Invoke-Expression $definition.Extent.Text
  }
  Reset-ActivationFixture
  Reset-SubmitFixture
  $script:NativeVoiceAppendOnly = $true
  $script:CurrentComposerAgent = 'orca'
  $process = [pscustomobject]@{Id=20; StartTime=[datetime]::UtcNow}
  function Get-Process { [CmdletBinding()] param($Id) if ($Id -ne 20) { throw 'Wrong PID' }; return $process }
  function Get-VoiceProcesses { return $process }
  function Assert-OrcaWindow($p,$h) { if ($p.Id -ne 20 -or $h -ne 10) { throw 'Wrong Orca window' } }
  function Test-ComposerEditor($element) { return $element.Current.IsEnabled -and !$element.Pattern.Current.IsReadOnly }
  function Test-ComposerSameOrDescendant($element,$focused) { return $element -eq $focused }
  function Get-NativeComposerInputPattern($element) { return $element.Pattern }
  function Focus-Composer { throw 'Orca must never redirect focus after begin' }
  $image = 'C:\Program Files\Orca\Orca.exe'
  $page = 'file:///C:/Program%20Files/Orca/resources/app.asar/out/renderer/index.html'
  Assert ([CompileOnlyWorkBuddyUia]::OrcaTaskPage($page,$image)) 'Orca admits the packaged renderer of this installed image'
  foreach ($bad in @('','https://example.invalid/index.html','about:blank',$page.Replace('index','popout'),
      $page.Replace('renderer/','renderer/%2e%2e/renderer/'),$page.Replace('C:/','D:/'),$page.Replace('renderer/','renderer%2F'))) {
    Assert (![CompileOnlyWorkBuddyUia]::OrcaTaskPage($bad,$image)) "Orca rejects foreign or ambiguous page [$bad]"
  }
  $root = [pscustomobject]@{Current=[pscustomobject]@{ProcessId=20;NativeWindowHandle=10;Name='Session';BoundingRectangle=(Rect 0 0 1200 900)}}
  $edit = [System.Windows.Automation.ControlType]::Edit
  $chat = Editor $edit 'textbox' '随心输入，@ 引用文件，/ 使用命令'
  $chat.Current.ClassName = 'tiptap ProseMirror text-chat-foreground-strong break-words'
  $chat.Current.HasKeyboardFocus = $true
  $chat.Value = '原草稿'
  $search = Editor $edit 'searchbox' 'Find'
  $search.Current.ClassName = $chat.Current.ClassName
  $search.Identity = 2
  $term = Editor $edit 'textbox' 'Terminal input'
  $term.Identity = 3
  $term.Current.ClassName = 'xterm-helper-textarea'
  $term.Current.HasKeyboardFocus = $true
  [WorkBuddyUia]::Root=$root
  [WorkBuddyUia]::Focused=$chat
  [WorkBuddyUia]::DocumentId='renderer'
  [WorkBuddyUia]::Editable=@($term,$chat,$search)
  $bound = Get-OrcaVoiceTarget
  Assert ($bound.Composer.Element -eq $chat) 'Orca chooses only the native chat prompt among unrelated controls'
  $originalName = $chat.Current.Name
  $originalClass = $chat.Current.ClassName
  foreach ($label in @('编辑消息','Edit message','Search','Terminal input','')) {
    $chat.Current.Name=$label
    Assert ($null -eq (Get-OrcaVoiceEditor $root)) "Orca excludes non-chat label [$label] despite matching editor classes"
  }
  $chat.Current.ClassName='tiptap ProseMirror text-foreground placeholder:text-muted-foreground'
  foreach ($label in @('Ask anything, @ to mention files, / for commands','隨心輸入，@ 引用檔案，/ 使用命令')) {
    $chat.Current.Name=$label
    Assert ((Get-OrcaVoiceEditor $root).Element -eq $chat) "Orca recognizes compact chat layout [$label]"
  }
  $chat.Current.Name=$originalName
  $chat.Current.ClassName=$originalClass
  $state = @{
    Agent='orca'; CurrentVisible=$true; NativeVoiceAppendOnly=$true; NativeUia=$true
    ProcessId=20; WindowHandle=10; RootHandle=10; Root=$root; ProcessStartTicks=$process.StartTime.Ticks
    Composer=$chat; ComposerRuntimeId=(Get-ElementRuntimeId $chat); BaseValue=$chat.Value; NativeVoiceAnchor=$bound.Anchor
  }
  [CodexVoiceNative]::Appends=0
  [CodexVoiceNative]::Append={param($text) $chat.Value += $text}
  foreach ($case in @('search','other-page','readonly','two-chats','other-draft','other-title','other-editor','line-break')) {
    if ($case -eq 'search') { [WorkBuddyUia]::Focused=$search }
    if ($case -eq 'other-page') { [WorkBuddyUia]::DocumentId='' }
    if ($case -eq 'readonly') { $chat.Pattern.Current.IsReadOnly=$true }
    if ($case -eq 'two-chats') { [WorkBuddyUia]::Editable=@($chat,$chat) }
    if ($case -eq 'other-draft') { $chat.Value='正在编辑' }
    if ($case -eq 'other-title') { $root.Current.Name='Other' }
    if ($case -eq 'other-editor') { $chat.Identity=11 }
    $segment = if ($case -eq 'line-break') { 'bad' + [char]13 } else { '测试' }
    $refused=$false
    try { Append-ComposerVoiceText $state $segment } catch { $refused=$true }
    Assert ($refused -and [CodexVoiceNative]::Appends -eq 0) "Orca refuses $case before append"
    [WorkBuddyUia]::DocumentId='renderer'
    [WorkBuddyUia]::Focused=$chat
    [WorkBuddyUia]::Editable=@($chat)
    $chat.Pattern.Current.IsReadOnly=$false
    $chat.Value='原草稿'; $chat.Identity=1; $root.Current.Name='Session'
  }
  Append-ComposerVoiceText $state '补充'
  Append-ComposerVoiceText $state '补充'
  Clear-ComposerVoiceText $state
  Assert ($state.NativeVoiceOwnedValue -ceq '原草稿补充' -and $chat.Value -ceq '原草稿补充' -and
    [CodexVoiceNative]::Appends -eq 1) 'Orca Chat appends once and cancellation preserves the original draft'
  $chat.Value='补充'
  Assert (!(Read-NativeVoiceOwnedDraft $state 100)) 'Orca rejects partial readback missing the original draft'
  [WorkBuddyUia]::Focused=$term
  [WorkBuddyUia]::Editable=@($term)
  $refused=$false
  try { Get-OrcaVoiceTarget } catch { $refused=$true }
  Assert ($refused -and [CodexVoiceNative]::Appends -eq 1) 'Orca refuses a terminal and does not redirect input'
  $refused=$false
  try { Invoke-SendButton $state } catch { $refused=$_.Exception.Message -match 'DESKTOP_TASK_SEND_UNAVAILABLE' }
  Assert ($refused -and [CodexVoiceNative]::Enters -eq 0 -and [CodexVoiceNative]::Clicks -eq 0) 'Orca never dispatches a submit action'
}
Test-OrcaFixtures
Write-Output 'Embedded PowerShell parse, native C# compile and mocked policy/orchestration cases passed. No native Windows UI tested.'
