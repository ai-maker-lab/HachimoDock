param([int]$ParentId = 0, [switch]$Once)
# Read only MiCo controls and the current assistant's public reply while followed.
# Never focus/invoke controls or access the clipboard, editor value or tool output.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$ae = [Windows.Automation.AutomationElement]
$tree = [Windows.Automation.TreeScope]::Descendants
$walker = [Windows.Automation.TreeWalker]::ControlViewWalker
$link = [Windows.Automation.PropertyCondition]::new($ae::ControlTypeProperty, [Windows.Automation.ControlType]::Hyperlink)
$sidebar = [Windows.Automation.OrCondition]::new([Windows.Automation.Condition[]]@(
  foreach ($caption in @('单聊','Direct messages','Direct chat','Direct chats')) {
    [Windows.Automation.PropertyCondition]::new($ae::NameProperty, $caption)
  }
))

$threadClass = [Windows.Automation.PropertyCondition]::new($ae::ClassNameProperty, 'mico-task-thread group/mico-comment')
$children = [Windows.Automation.TreeScope]::Children
$controlView = [Windows.Automation.Automation]::ControlViewCondition
$textOnly = [Windows.Automation.PropertyCondition]::new($ae::ControlTypeProperty, [Windows.Automation.ControlType]::Text)
$group = [Windows.Automation.PropertyCondition]::new($ae::ControlTypeProperty, [Windows.Automation.ControlType]::Group)
$sha = [Security.Cryptography.SHA256]::Create()
$tracks = @{}
$owners = @{}
$previousKey = ''

function Get-Key([string]$value) {
  $bytes = $sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($value))
  return [BitConverter]::ToString($bytes,0,12).Replace('-','').ToLowerInvariant()
}

function Get-ChatLinkKey($item) {
  # Read the sidebar link only, never the value of a text input.
  $href = $item.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value
  if ($href -notmatch '[?&]agent=([a-f0-9-]{36})(?:&|$)') {return ''}
  $agentId = $Matches[1]
  if ($href -notmatch '[?&]conversation=([a-f0-9-]{36})(?:&|$)') {return ''}
  return Get-Key "$agentId/$($Matches[1])"
}

function Get-MiCoSnapshot {
  $apps = @(Get-Process -Name MiCo -ErrorAction SilentlyContinue | Where-Object {
    $_.MainWindowHandle -ne 0 -and $_.Path -and
    (Split-Path -Leaf $_.Path) -eq 'MiCo.exe' -and
    (Test-Path -LiteralPath (Join-Path (Split-Path -Parent $_.Path) 'resources\bin\mico.exe') -PathType Leaf)
  })
  if ($apps.Count -ne 1) {return @{phase='absent'}}
  $root = $ae::FromHandle($apps[0].MainWindowHandle)
  if (!$root -or $root.Current.ProcessId -ne $apps[0].Id) {return @{phase='unknown'}}
  $title = $root.Current.Name
  if (!$title -or $title.Length -gt 180) {return @{phase='unknown'}}
  $panel = $root.FindFirst($tree, $sidebar)
  if (!$panel) {return @{phase='unknown'}}
  $active = $null
  $background = @{}
  foreach ($item in $panel.FindAll($tree,$link)) {
    if ($item.Current.ClassName -notmatch '\bmico-sidebar-task-row\b') {continue}
    $caption = [string]$item.Current.Name
    $key = Get-ChatLinkKey $item
    if (!$key) {continue}
    $split = $caption.LastIndexOf(' · ',[StringComparison]::Ordinal)
    $suffix = if ($split -gt 0) {$caption.Substring($split + 3)} else {''}
    $activity = switch ($suffix) {
      {$_ -in @('执行中','等待执行','Running','Queued')} {'working'}
      {$_ -in @('待你确认','目标已暂停','Awaiting confirmation','Paused')} {'attention'}
      {$_ -in @('最近执行已完成','Last run completed')} {'done'}
      {$_ -in @('最近执行失败','Last run failed')} {'error'}
      {$_ -in @('最近执行已取消','Last run cancelled')} {'cancelled'}
      default {''}
    }
    $name = if ($activity) {$caption.Substring(0,$split)} else {$caption}
    if ($name -ceq $title) {
      # A title alone is ambiguous for identically named chats. Fail closed.
      if ($active -and $active.key -ne $key) {return @{phase='unknown'}}
      $active = @{phase=if ($activity) {$activity} else {'ready'}; title=$title; key=$key; root=$root; selected=$item}
    } elseif ($activity -and $tracks.ContainsKey($key)) {
      $background[$key]=$activity
    }
  }
  if (!$active) {return @{phase='unknown'}}
  $active.background=$background
  return $active
}

function Get-PublicText($nodes,$start) {
  # Chromium flattens normal prose to sibling Text nodes. Ignore nested groups
  # (reasoning, tools, cards, code, citations) and all interactive controls.
  $out = [Text.StringBuilder]::new()
  for ($i=$start; $i -lt $nodes.Count -and $out.Length -lt 24000; $i++) {
    $c = $nodes[$i].Current
    if ($c.ControlType -eq [Windows.Automation.ControlType]::Text) {
      $value = $c.Name
      if (!$value -or $value -match '^(正在思考[. …]*|思考中[. …]*|完成思考|等待你的确认|Thinking[. …]*|\d{1,2}:\d{2})$') {continue}
      [void]$out.AppendLine($value)
    } elseif ($c.ControlType -eq [Windows.Automation.ControlType]::List) {
      foreach ($item in $nodes[$i].FindAll($children, $controlView)) {
        if ($item.Current.ControlType -ne [Windows.Automation.ControlType]::ListItem) {continue}
        # Chromium sometimes exposes a whole Markdown bullet as a leaf ListItem.
        $texts=$item.FindAll($children, $textOnly)
        if (!$texts.Count -and !$walker.GetFirstChild($item)) {
          [void]$out.AppendLine($item.Current.Name)
        } else {
          foreach ($t in $texts) {[void]$out.AppendLine($t.Current.Name)}
        }
        if ($out.Length -ge 24000) {break}
      }
    }
  }
  return $out.ToString(0,[Math]::Min($out.Length,24000)).Trim()
}

function Get-ReplyParts($row) {
  # In 0.5.48 the streaming header is a different button from the completed
  # record. An expanded live header is normal. Never read its progress ticker.
  $nodes = $row.FindAll($children, $controlView)
  $result = @{role='unknown'; start=0; nodes=$nodes; live=$false; blocked=$false}
  for ($i=0; $i -lt $nodes.Count; $i++) {
    $c = $nodes[$i].Current
    if ($c.ControlType -ne [Windows.Automation.ControlType]::Button) {continue}
    if ($c.Name -in @('编辑','Edit')) {return @{role='user'}}
    if ($c.Name -in @('分支到新聊天','Branch to new chat')) {$result.role='assistant'}
    if ($c.ClassName -match '\bmico-task-execution-(live-header|record)-trigger\b') {
      $result.role='assistant'
      $result.live=$Matches[1] -eq 'live-header'
      $result.start=$i+1
      $result.blocked=!$result.live -and $c.Name -match '收起|Collapse'
    }
  }
  return $result
}

function Get-MiCoReply($parts) {
  if ($parts.role -ne 'assistant' -or $parts.blocked) {return ''}
  $direct = Get-PublicText $parts.nodes $parts.start
  if (!$parts.live) {return $direct}
  # The exact nested region contains public paragraphs next to the process
  # button. Do not flatten its descendants (tools / thinking / status).
  $pieces = @()
  foreach ($child in $parts.nodes) {
    if ($child.Current.ControlType -ne [Windows.Automation.ControlType]::Group) {continue}
    foreach ($region in $child.FindAll($children,$group)) {
      if ($region.Current.ClassName -notmatch '\bmico-ask-conversation\b' -or
          $region.Current.AutomationId -notlike 'mico-task-execution-history-*') {continue}
      $blocks = $region.FindAll($children,$controlView)
      $start = 0
      for ($i=0; $i -lt $blocks.Count; $i++) {
        $c=$blocks[$i].Current
        if ($c.ClassName -match '\bmico-task-execution-process-trigger\b') {
          if ($c.Name -match '收起|Collapse') {return $direct}
          $start=$i+1
        }
      }
      $part = Get-PublicText $blocks $start
      if ($part) {$pieces+=$part}
    }
  }
  if ($direct) {$pieces+=$direct}
  $text=($pieces -join [Environment]::NewLine)
  return $text.Substring(0,[Math]::Min(24000,$text.Length))
}

function Add-MiCoReply($snap) {
  if (!$snap.key -or !$snap.root) {return}
  $key=$snap.key
  $now=[DateTime]::UtcNow
  $changed=$script:previousKey -ne $key
  $script:previousKey=$key
  if (!$tracks.ContainsKey($key)) {
    if ($tracks.Count -ge 64) {$tracks.Clear()}
    $tracks[$key]=@{baseline=''; anchor=''; until=[DateTime]::MinValue}
  }
  $track=$tracks[$key]
  if ($snap.phase -eq 'working') {$track.until=$now.AddSeconds(4)}
  $rows=$snap.root.FindAll($tree,$threadClass)
  if ($rows.Count -lt 2) {return}
  $row=$rows[$rows.Count-1]
  $view=$walker.GetParent($row)
  if (!$view -or $view.Current.ClassName -notmatch '\bmico-agent-conversation-viewport\b') {return}
  $parts=Get-ReplyParts $row
  if ($parts.role -ne 'assistant') {return}
  $prior=$rows[$rows.Count-2]
  $id=$prior.Current.AutomationId
  if ($id -notmatch '^conversation-message-[a-zA-Z0-9_-]+$') {return}
  $anchor=Get-Key $id
  # During React navigation the window caption and the viewport can commit
  # in different frames. Do not bind a message until the view has settled.
  if ($changed -or ($owners.ContainsKey($anchor) -and $owners[$anchor] -ne $key)) {return}
  if ($snap.root.Current.Name -cne $snap.title -or (Get-ChatLinkKey $snap.selected) -ne $key) {return}
  if ($owners.Count -ge 512) {$owners.Clear()}
  $owners[$anchor]=$key
  if ($track.until -lt $now) {
    $track.baseline=$anchor
    $track.anchor=''
    return
  }
  if ($anchor -eq $track.baseline -or $snap.phase -notin 'working','ready','done') {return}
  if ($track.anchor -ne $anchor) {
    if ($snap.phase -ne 'working' -and $track.anchor) {return}
    # Only bind an existing row on re-entry if it is actually streaming.
    if (!$parts.live -and !$track.baseline) {return}
    $track.anchor=$anchor
  }
  $prose=Get-MiCoReply $parts
  if ($snap.root.Current.Name -cne $snap.title -or (Get-ChatLinkKey $snap.selected) -ne $key -or
      $prior.Current.AutomationId -ne $id -or $walker.GetParent($row).Current.ClassName -notmatch '\bmico-agent-conversation-viewport\b') {return}
  $snap.anchor=$anchor
  if ($prose) {
    $snap.reply=$prose
    $signature=Get-Key $prose
    if ($signature -ne $track.signature) {
      $track.until=$now.AddSeconds(4)
      $track.signature=$signature
    }
  }
}

$owner = if ($ParentId) {Get-Process -Id $ParentId -ErrorAction Stop}
do {
  try { $snap = Get-MiCoSnapshot } catch { $snap = @{phase='unknown'} }
  try {Add-MiCoReply $snap} catch { } finally {$snap.Remove('root'); $snap.Remove('selected')}
  [Console]::WriteLine(($snap | ConvertTo-Json -Compress -Depth 3))
  if ($Once -or !$owner) {break}
  Start-Sleep -Milliseconds $(if ($snap.phase -eq 'absent') {2000} else {300})
} while (!$owner.HasExited)
