$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$app = @(Get-Process -Name DoubaoWork -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -ne 0)
if ($app.Count -ne 1) { return }
$root = [Windows.Automation.AutomationElement]::FromHandle($app[0].MainWindowHandle)
$walker = [Windows.Automation.TreeWalker]::ControlViewWalker
function Find-Node($node, $test, [int]$limit) {
  $queue = New-Object Collections.Queue
  $queue.Enqueue($node)
  for ($i = 0; $i -lt $limit -and $queue.Count; $i++) {
    $item = $queue.Dequeue()
    if (& $test $item) { return $item }
    $next = $walker.GetFirstChild($item)
    while ($next -and $queue.Count -lt $limit) {
      $queue.Enqueue($next)
      $next = $walker.GetNextSibling($next)
    }
  }
}
$doc = Find-Node $root { param($n) $n.Current.ControlType -eq [Windows.Automation.ControlType]::Document } 100
if (!$doc) { return }
$legacy = $null
if (!$doc.TryGetCurrentPattern([Windows.Automation.LegacyIAccessiblePattern]::Pattern, [ref]$legacy)) { return }
if ($legacy.Current.Value -notmatch '^chrome://[^/]+/chat/([a-zA-Z0-9_-]{1,128})/?(?:[?#].*)?$') { return }
$chat = $Matches[1]
$list = Find-Node $doc { param($n) $n.Current.ClassName -match '(^| )list_items( |$)' } 400
if (!$list) { return }
$row = $walker.GetLastChild($list)
$complete = $false
for ($i=0; $row -and $i -lt 6; $i++) {
  $end = Find-Node $row { param($n) $n.Current.ControlType -eq [Windows.Automation.ControlType]::Button -and $n.Current.Name -in @('朗读','Read aloud') } 96
  $complete = $complete -or $null -ne $end
  $response = Find-Node $row { param($n) $n.Current.ClassName -match 'mergedSelectionScope' } 30
  $user = Find-Node $row { param($n) $n.Current.ClassName -match 'message-action-bar-' } 30
  if ($response -or $user) {
    $state = if (!$response) { 'working' } elseif ($complete) { 'done' } else { 'speaking' }
    $scope = if ($response) { $response } else { $row }
    $text = Find-Node $scope { param($n) $n.Current.ControlType -eq [Windows.Automation.ControlType]::Text -and $n.Current.Name } 96
    $body = if ($text) { $text.Current.Name } else { '' }
    @{sessionId=$chat;state=$state;content=$body.Substring(0,[Math]::Min(240,$body.Length))} | ConvertTo-Json -Compress
    return
  }
  $row = $walker.GetPreviousSibling($row)
}
