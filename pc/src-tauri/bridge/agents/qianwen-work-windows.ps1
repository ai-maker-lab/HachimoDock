$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes

$all = @(Get-Process -Name QwenWorkCN, QwenWork -ErrorAction SilentlyContinue)
if ($all.Count -eq 0) { return }
$apps = @($all | Where-Object MainWindowHandle -ne 0)
$appPid = if ($apps.Count -eq 1) { $apps[0].Id } else { 0 }
# App is running but no chat is readable: report it so the monitor can
# distinguish "chat closed" from "app exited".
function Write-Closed {
  $closed = @{ appRunning = $true }
  if ($appPid) { $closed.pid = $appPid }
  $closed | ConvertTo-Json -Compress
}
if ($apps.Count -ne 1) { Write-Closed; return }
$proc = $apps[0]
$root = [Windows.Automation.AutomationElement]::FromHandle($proc.MainWindowHandle)
$walker = [Windows.Automation.TreeWalker]::ControlViewWalker

$stopLabels = @('停止生成', '停止', '停止执行', 'stop generating', 'stop', 'stop execution')
$submittingLabels = @('正在提交', '正在停止', 'submitting', 'stopping')
$sendLabels = @('发送消息', '傳送訊息', 'メッセージを送信', '发送', 'send message', 'send')
$allowLabels = @('允许一次', '允许本次', '始终允许', '批准计划', '确认执行', 'allow once', 'always allow', 'approve', 'approve plan')
$denyLabels = @('拒绝', 'deny', 'reject')
$confirmTexts = @('需要你的确认', '等待确认计划', 'waiting for permission response', 'waiting for askuser answer')
$thinkingTexts = @('正在准备', '正在理解需求', '正在思考', '仍在思考中，请稍候', '正在处理…', '正在处理...', '思考中', 'thinking', 'working on it…', 'working on it...')
$ignoreActionTexts = @('复制', 'copy', '重新生成', 'regenerate', '赞', '踩', '分享', 'share', '编辑', 'edit')
$genericTitles = @('千问办公', 'qwenworkcn', 'qwenwork', '新任务', 'new task', '')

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

function Get-NodeText($node, [int]$limit) {
  $parts = New-Object Collections.Generic.List[string]
  $queue = New-Object Collections.Queue
  $queue.Enqueue($node)
  for ($i = 0; $i -lt $limit -and $queue.Count; $i++) {
    $item = $queue.Dequeue()
    $type = $item.Current.ControlType
    if ($type -eq [Windows.Automation.ControlType]::Button) { continue }
    if ($type -eq [Windows.Automation.ControlType]::Text) {
      $val = ([string]$item.Current.Name).Trim()
      if ($val -and ($ignoreActionTexts -notcontains $val.ToLowerInvariant())) {
        $parts.Add($val.Substring(0, [Math]::Min(240, $val.Length)))
        if (($parts -join ' ').Length -ge 240) { break }
      }
      continue
    }
    $next = $walker.GetFirstChild($item)
    while ($next -and $queue.Count -lt $limit) {
      $queue.Enqueue($next)
      $next = $walker.GetNextSibling($next)
    }
  }
  $joined = (($parts -join ' ') -replace '\s+', ' ').Trim()
  return $joined.Substring(0, [Math]::Min(240, $joined.Length))
}

function Get-Fnv1aHex([string]$text) {
  [uint32]$hash = 2166136261
  foreach ($ch in $text.ToCharArray()) {
    $hash = $hash -bxor ([uint32][int]$ch)
    $hash = [uint32](([uint64]$hash * 16777619UL) -band 0xffffffffUL)
  }
  return $hash.ToString('x8')
}

$doc = Find-Node $root { param($n) $n.Current.ControlType -eq [Windows.Automation.ControlType]::Document } 100
if (!$doc) { Write-Closed; return }

$composer = $null
$hasStop = $false
$hasSubmitting = $false
$hasSend = $false
$hasAllow = $false
$hasDeny = $false
$confirmText = ''
$statusText = ''
$lastAssistant = $null
$lastAssistantOrder = -1
$lastUser = $null
$lastUserOrder = -1
$order = 0

$queue = New-Object Collections.Queue
$queue.Enqueue($doc)
for ($i = 0; $i -lt 2200 -and $queue.Count; $i++) {
  $item = $queue.Dequeue()
  $cls = [string]$item.Current.ClassName
  $type = $item.Current.ControlType
  $name = ([string]$item.Current.Name).Trim()
  $lower = $name.ToLowerInvariant()

  if ($null -eq $composer -and $cls -match '(^| )group/composer( |$)') {
    $composer = $item
  }
  if ($cls -match '@container/assistant-message' -or ($cls -match '(^| )qw-im-message( |$)' -and $cls -notmatch '(^| )qw-im-message-own( |$)')) {
    $lastAssistant = $item
    $lastAssistantOrder = $order
    $order += 1
  } elseif ($cls -match '(^| )qw-im-message-own( |$)' -or ($cls -match '(^| )justify-end( |$)' -and $cls -match 'max-w-\[752px\]')) {
    $lastUser = $item
    $lastUserOrder = $order
    $order += 1
  }

  if ($type -eq [Windows.Automation.ControlType]::Button -and $lower) {
    if ($allowLabels -contains $lower) { $hasAllow = $true }
    if ($denyLabels -contains $lower) { $hasDeny = $true }
  } elseif ($type -eq [Windows.Automation.ControlType]::Text -and $name) {
    foreach ($needle in $confirmTexts) {
      if ($lower.Contains($needle)) { $confirmText = $name.Substring(0, [Math]::Min(240, $name.Length)); break }
    }
    if ($thinkingTexts -contains $lower) {
      $statusText = $name.Substring(0, [Math]::Min(240, $name.Length))
    }
  }

  $next = $walker.GetFirstChild($item)
  while ($next -and $queue.Count -lt 2200) {
    $queue.Enqueue($next)
    $next = $walker.GetNextSibling($next)
  }
}

if ($null -ne $composer) {
  $cQueue = New-Object Collections.Queue
  $cQueue.Enqueue($composer)
  for ($i = 0; $i -lt 200 -and $cQueue.Count; $i++) {
    $item = $cQueue.Dequeue()
    if ($item.Current.ControlType -eq [Windows.Automation.ControlType]::Button) {
      $label = ([string]$item.Current.Name).Trim().ToLowerInvariant()
      if ($stopLabels -contains $label) { $hasStop = $true }
      if ($submittingLabels -contains $label) { $hasSubmitting = $true }
      if ($sendLabels -contains $label) { $hasSend = $true }
    }
    $next = $walker.GetFirstChild($item)
    while ($next -and $cQueue.Count -lt 200) {
      $cQueue.Enqueue($next)
      $next = $walker.GetNextSibling($next)
    }
  }
}

$rawTitle = ([string]$root.Current.Name).Trim()
$cleanTitle = ($rawTitle -replace '\s*[-—–]\s*(千问办公|QwenWorkCN|QwenWork)\s*$', '').Trim()
if ($genericTitles -contains $cleanTitle.ToLowerInvariant()) { $cleanTitle = '' }
elseif ($cleanTitle.Length -gt 120) { $cleanTitle = $cleanTitle.Substring(0, 120) }

$sessionId = if ($cleanTitle) { "qw_$(Get-Fnv1aHex $cleanTitle)" } else { 'qianwen-work-active' }
$assistantText = if ($null -ne $lastAssistant) { Get-NodeText $lastAssistant 180 } else { '' }
$userText = if ($null -ne $lastUser) { Get-NodeText $lastUser 120 } else { '' }
$userAfterAssistant = $lastUserOrder -gt $lastAssistantOrder
$isGenerating = $hasStop -or $hasSubmitting
$waitingUser = ($hasAllow -and $hasDeny) -or (($confirmText -ne '') -and ($hasAllow -or $isGenerating -or $hasSend))
$pureThinking = ($assistantText -ne '') -and ($thinkingTexts -contains $assistantText.ToLowerInvariant())

$state = ''
$content = ''
if ($waitingUser) {
  $state = 'waiting_user'
  $content = if ($confirmText) { $confirmText } elseif ($assistantText) { $assistantText } else { '等待确认' }
} elseif ($isGenerating) {
  if ($null -ne $lastAssistant -and -not $userAfterAssistant -and $assistantText -ne '' -and -not $pureThinking) {
    $state = 'speaking'
    $content = $assistantText
  } else {
    $state = 'working'
    $content = if ($statusText) { $statusText } elseif ($userText) { $userText } else { $assistantText }
  }
} elseif ($hasSend -and $null -ne $lastAssistant) {
  $state = 'done'
  $content = $assistantText
} elseif ($hasSend) {
  $state = 'idle'
  $content = ''
} else {
  Write-Closed
  return
}

$out = @{ sessionId = $sessionId; state = $state; content = $content; pid = $appPid }
if ($cleanTitle) { $out.sessionTitle = $cleanTitle }
$out | ConvertTo-Json -Compress
