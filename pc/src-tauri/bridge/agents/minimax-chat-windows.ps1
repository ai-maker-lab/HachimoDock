param([Parameter(Mandatory)][string]$Keys, [int]$ParentId = 0, [switch]$Once)
# Only sample a selected, generating MiniMax conversation. No editor access,
# focus changes, clipboard, tool panels, code documents or transcript search.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$ae = [Windows.Automation.AutomationElement]
$tree = [Windows.Automation.TreeScope]::Descendants
$children = [Windows.Automation.TreeScope]::Children
$view = [Windows.Automation.Automation]::ControlViewCondition
$walker = [Windows.Automation.TreeWalker]::ControlViewWalker
$button = [Windows.Automation.PropertyCondition]::new($ae::ControlTypeProperty, [Windows.Automation.ControlType]::Button)
$group = [Windows.Automation.PropertyCondition]::new($ae::ControlTypeProperty, [Windows.Automation.ControlType]::Group)
$cache = [Windows.Automation.CacheRequest]::new()
$cache.Add($ae::ClassNameProperty)
$cache.Add($ae::ControlTypeProperty)
$textCache = $cache.Clone()
$textCache.Add($ae::NameProperty)
$allowed = $Keys -split ','
$sha = [Security.Cryptography.SHA256]::Create()

function Get-ActiveKey($root) {
  $cache.Push()
  try { $buttons = $root.FindAll($tree, $button) } finally { $cache.Pop() }
  $selected = $null
  $stop = $false
  foreach ($item in $buttons) {
    $class = $item.Cached.ClassName
    if ($class -cmatch '(?:^|\s)mavis-sidebar-item(?:\s|$)' -and
        $class -cmatch '(?:^|\s)bg-bg_interaction_tertiary_hover(?:\s|$)') {
      if ($selected) { return }
      $selected = $item
    }
    if ($class -match '(?:^|\s)rounded-full(?:\s|$)' -and
        $item.Current.Name -in @('停止生成','停止回答','Stop generating','Stop response','Stop') -and
        $item.Current.IsEnabled -and !$item.Current.IsOffscreen) { $stop = $true }
  }
  if (!$selected -or !$stop -or !$selected.Current.IsEnabled) { return }
  $title = $selected.Current.Name.Trim()
  if (!$title) { return }
  $key = [BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($title))).Replace('-','').ToLowerInvariant()
  if ($key -cin $allowed) { return $key }
}

function Get-ReplyProse($nodes) {
  # In MiniMax 3.x a streaming paragraph is exposed as adjacent Text
  # controls, often one per character. The grid holds the previous tool
  # steps and the button starts the next status. Never enter either.
  $text = [Text.StringBuilder]::new()
  $run = [Text.StringBuilder]::new()
  $count = 0
  foreach ($node in $nodes) {
    $c = $node.Cached
    if ($c.ControlType -eq [Windows.Automation.ControlType]::Text) {
      if ($c.ClassName -match 'think|activity|tool|code|status') { continue }
      if ($run.Length + $c.Name.Length -gt 24000) { return }
      [void]$run.Append($c.Name)
      $count++
      continue
    }
    if ($count -ge 2) { [void]$text.AppendLine($run.ToString()) }
    [void]$run.Clear()
    $count = 0
    if ($c.ClassName -match '(^|\s)(grid|group/turn-process)(\s|$)') {
      # The next tool can appear immediately after a completed paragraph.
      # Keep the last characters even if this is the first frame we see.
      if ($text.Length) { break }
    } elseif ($c.ControlType -eq [Windows.Automation.ControlType]::Button -and $c.ClassName -match 'inline-flex min-w-0') {
      break
    }
  }
  if ($count -ge 2) { [void]$text.Append($run.ToString()) }
  if (!$text.Length -or $text.Length -gt 24000) { return }
  $value = $text.ToString().Trim()
  # Before the activity grid mounts, its timer and busy indicator can be
  # adjacent direct Text nodes. They are not a streaming paragraph.
  if ($value.Length -le 64 -and $value -match '^(已执行|已用时|已思考|执行中|思考中|正在思考|Working|Thinking|Ran)\s*\d?.*(?:\.{3}|…)$') { return }
  return $value
}

function Get-Preview {
  $apps = @(Get-Process -Name 'MiniMax Code','MiniMax Agent' -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -ne 0)
  if ($apps.Count -ne 1 -or $apps[0].MainWindowTitle -notmatch '^(?:.+ [—-] )?MiniMax (Code|Agent)$') { return }
  $root = $ae::FromHandle($apps[0].MainWindowHandle)
  if ($root.Current.ProcessId -ne $apps[0].Id -or $root.Current.ClassName -ne 'Chrome_WidgetWin_1') { return }
  $key = Get-ActiveKey $root
  if (!$key) { return }
  $cache.Push()
  try { $groups = $root.FindAll($tree, $group) } finally { $cache.Pop() }
  $chat = @($groups | Where-Object { $_.Cached.ClassName -match '(^|\s)message-container-chat-content(\s|$)' })
  if ($chat.Count -ne 1) { return }
  # A new user message may have arrived before its reply row exists.
  # Never walk back to a previous assistant row.
  $row = $walker.GetLastChild($chat[0])
  if (!$row -or $row.Current.ClassName -cne 'w-full message-animate-in group/msg-row relative') { return }
  $textCache.Push()
  try { $nodes = $row.FindAll($children, $view) } finally { $textCache.Pop() }
  $prose = Get-ReplyProse $nodes
  if (!$prose -or (Get-ActiveKey $root) -cne $key -or
      ![Windows.Automation.Automation]::Compare($row, $walker.GetLastChild($chat[0]))) { return }
  return @{ key = $key; text = $prose }
}

$last = ''
$sent = [datetime]::MinValue
do {
  if ($ParentId -gt 0 -and !(Get-Process -Id $ParentId -ErrorAction SilentlyContinue)) { break }
  try { $sample = Get-Preview } catch { $sample = $null }
  $line = if ($sample) { ConvertTo-Json -Compress -InputObject $sample } else { '{}' }
  if ($line -cne $last -or $Once -or ([datetime]::UtcNow - $sent).TotalSeconds -ge 5) {
    [Console]::WriteLine($line)
    $last = $line
    $sent = [datetime]::UtcNow
  }
  if ($Once) { break }
  Start-Sleep -Milliseconds 320
} while ($true)
