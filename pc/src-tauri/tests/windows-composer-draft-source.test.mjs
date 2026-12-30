// Portable source/ABI guards, separate from actual PowerShell mock execution.
import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import assert from 'node:assert/strict';
const source=readFileSync(new URL('../src/codex_composer.rs',import.meta.url),'utf8');
const between=(start,end)=>{
  const at=source.indexOf(start);assert.ok(at>=0);
  const stop=source.indexOf(end,at+start.length);assert.ok(stop>at);
  return source.slice(at,stop);
};
test('shared reader prefers authoritative values and never clears matching prompt text',()=>{
  const read=between('function Get-ComposerText($element) {','function Get-NativeLegacyComposerSnapshot(');
  assert.ok(read.indexOf('ValuePattern]::Pattern')<read.indexOf('UIA_LegacyIAccessiblePatternId'));
  assert.ok(read.indexOf('UIA_LegacyIAccessiblePatternId')<read.indexOf('TextPattern]::Pattern'));
  for(const forbidden of ['Current.Name','HelpText','CurrentComposerAgent','MiCo','TrimStart','GetText(-1)','ask anything','type / for commands']){
    assert.ok(!read.includes(forbidden),forbidden);
  }
  assert.ok(read.includes('Read-ComposerTextPattern $element $pattern'));
});
test('MiCo alone normalizes a marked empty paragraph or a verified flattened TipTap hint',()=>{
  const empty=between('function Test-MiCoEmptyEditor(', 'function Get-MiCoVoiceDraft(');
  assert.ok(empty.includes('TreeScope]::Children'));
  const paragraph=between('if ($nodes.Count -eq 1) {','if ($nodes.Count -ne 2)');
  for(const marker of ['is-editor-empty','is-empty']){
    assert.ok(paragraph.includes("$nodes[0].Current.ClassName -match '(^|\\s)"+marker+"(\\s|$)'"));
  }
  assert.doesNotMatch(paragraph,/Current\.Name|HelpText|Current\.Value|-or\b/);
  for(const evidence of ['if ($nodes.Count -ne 2) { return $false }','ProseMirror-trailingBreak',
    '$hint.Name + [char]10','Get-MiCoVoiceAction','!$action.Current.IsEnabled']){
    assert.ok(empty.includes(evidence),evidence);
  }
  const draft=between('function Get-MiCoVoiceDraft(', 'function Test-MiCoVoiceAppend(');
  assert.ok(draft.includes('Test-MiCoEmptyEditor $editor $draft[1]'));
  const readback=between('function Read-NativeVoiceOwnedDraft(', 'function Assert-NativeVoiceOwnedDraft(');
  assert.match(readback,/if \(\$state\.Agent -eq 'mico'\) \{[^}]+Get-MiCoVoiceDraft [^}]+Test-MiCoVoiceAppend/);
  assert.match(readback,/elseif \(\$state\.Agent -eq 'orca'\) \{[^}]+Get-ComposerText [^}]+\$state\.BaseValue/);
});
test('Codex voice restores only an existing window and keeps the bound identity on write',()=>{
  const select=between('function Get-CodexVoiceWindow(', 'function Get-WorkBuddyTarget(');
  assert.doesNotMatch(select,/Request-TrayPage|Start-Process|Get-OrLaunch|SendInput|PressEnter/);
  assert.ok(select.includes('VoiceMainWindows([int[]]$peers.Id)'));
  assert.ok(select.includes('IsForeground($_)'));
  for(const field of ['ProcessStartTicks','ProcessId','WindowHandle']){
    assert.ok(select.includes('$bound.'+field));
  }
  const recheck=between('function Get-BoundComposerRoot(', 'function Reacquire-BoundComposer(');
  assert.ok(recheck.includes("if ($state.Agent -eq 'codex' -and $state.CurrentVisible) { $null = Get-CodexVoiceWindow $false $state }"));
});
test('TextPattern requires editor ownership and fails closed on mixed/unknown ranges',()=>{
  const read=between('function Read-ComposerTextPattern(', 'function Get-ComposerText(');
  for(const evidence of ['GetEnclosingElement()', 'GetRuntimeId()', 'Assert-ComposerEditableRange $range',
    '$pattern.RangeFromChild($child)', 'ControlType]::Button.Id', 'GetText(65537)', '$children.Count -gt 64']){
    assert.ok(read.includes(evidence),evidence);
  }
  const gate=between('function Assert-ComposerEditableRange(', 'function Read-ComposerTextPattern(');
  assert.ok(gate.includes('IsReadOnlyAttribute')&&gate.includes('IsHiddenAttribute'));
  assert.ok(gate.includes('$readOnly -isnot [bool]')&&gate.includes('$hidden -isnot [bool]'));
  assert.ok(read.includes('-cne $text'));
  const candidates=between('function Get-ComposerCandidates(', 'function Find-Composer(');
  assert.ok(candidates.includes('Get-ComposerText $element'));
});
test('native COM interfaces preserve SDK vtable slots for Legacy value and child ranges',()=>{
  const methods=(name,end)=>[...between(name,end).matchAll(/^  (?:\w+\s+)+(\w+)\([^\n]*\);$/gm)].map(x=>x[1]);
  assert.deepEqual(methods('internal interface IWorkBuddyUiaLegacyPattern {','[ComImport, Guid("fb377fbe-'),[
    'Select','DoDefaultAction','SetValue','GetCurrentChildId','GetCurrentName',
    'GetCurrentValue','GetCurrentDescription','GetCurrentRole','GetCurrentState',
  ]);
  assert.deepEqual(methods('internal interface IWorkBuddyUiaTextRange {','[ComImport, Guid("14314595-'),[
    'Clone','Compare','CompareEndpoints','ExpandToEnclosingUnit','FindAttribute','FindText',
    'GetAttributeValue','GetBoundingRectangles','GetEnclosingElement','GetText','Move',
    'MoveEndpointByUnit','MoveEndpointByRange','Select','AddToSelection','RemoveFromSelection','ScrollIntoView','GetChildren',
  ]);
  assert.ok(source.includes('Guid("828055ad-355b-4435-86d5-3b51c14a9b1b")'));
  assert.ok(source.includes('patternId == 10018'));
});

test('Windows bridge never resolves the nonexistent managed LegacyIAccessiblePattern type',()=>{
  assert.ok(!source.includes('[System.Windows.Automation.LegacyIAccessiblePattern]'));
  const input=between('function Get-NativeComposerInputPattern(', 'function Get-NativeVoiceConversationAnchor(');
  assert.ok(input.includes('@(10002, 10018, 10014)'));
  const lookup=between('function Get-ComposerPattern(', 'function Test-ComposerEditor(');
  assert.ok(lookup.includes('[WorkBuddyUiaElement]'));
  assert.ok(lookup.includes('AutomationPattern]::LookupById($id)'));
});

test('Windows voice append propagates readback failures and handles DoubaoWork window, UIA -25 wakeup, and icon send',()=>{
  const append=between('function Append-ComposerVoiceText(', 'function Test-AllowedComposerValue(');
  // Readback verification must run outside the SendInput catch block so real readback failures are not masked as partial sends.
  assert.ok(append.indexOf('Native append may be partial') < append.indexOf('Read-NativeVoiceOwnedDraft $state'));

  const readDraft=between('function Read-NativeVoiceOwnedDraft(', 'function Assert-NativeVoiceOwnedDraft(');
  assert.ok(readDraft.includes('[int]$budgetMs = 1400'));
  assert.ok(readDraft.includes("[\\u200B\\u200C\\u200D\\uFEFF\\r\\n \\t]+$'"));
  assert.ok(!readDraft.includes('.TrimEnd("`n", " ", "`t")'), 'multi-string TrimEnd throws MethodException in Windows PowerShell 5.1');

  const requestAcc=between('public static int RequestClientAccessibility(', 'public static IntPtr[] FindChildWindowsByClass(');
  assert.ok(requestAcc.includes('new IntPtr(1)'));
  assert.ok(requestAcc.includes('new IntPtr(-25)'));

  const findBest=between('public static IntPtr FindBestAgentWindow(', 'public static int GetWindowProcessId(');
  assert.ok(findBest.includes('IsIconic(hWnd)'));
  assert.ok(findBest.includes('Chrome_WidgetWin'));

  const wbTarget=between('function Get-WorkBuddyTarget(', 'function Get-CurrentVisibleTarget(');
  assert.ok(wbTarget.includes('FindBestAgentWindow'));
  assert.ok(wbTarget.includes("($agent -ne 'doubao-work' -and [IntPtr]$process.MainWindowHandle -ne $handle)"));

  const sendBtn=between('function Invoke-SendButton(', '$state = $null');
  assert.ok(sendBtn.includes("FindByAutomationId([IntPtr]$state.WindowHandle, 'flow-end-msg-send'"));
  assert.ok(sendBtn.includes("$autoId -ceq 'flow-end-msg-send'"));

  const waitClear=between('function Wait-NativeVoiceSubmitClear(', 'function Invoke-SendButton(');
  assert.ok(waitClear.includes("FindByAutomationId([IntPtr]$state.RootHandle, 'flow-end-msg-send'"));
  assert.ok(waitClear.includes("elseif ($state.Agent -eq 'doubao-work' -and $buttons.Count -eq 0)"));
  assert.ok(waitClear.includes('if ($buttons.Count -eq 1) {'));
});
