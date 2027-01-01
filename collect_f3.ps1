$ErrorActionPreference = 'Stop'
$root     = 'C:\video_indirici_desktop'
$mainPath = Join-Path $root 'src\main.rs'
$uiPath   = Join-Path $root 'ui\index.html'
$outPath  = Join-Path $root 'f3_context.txt'

$utf8      = New-Object System.Text.UTF8Encoding($false)
$mainLines = [System.IO.File]::ReadAllLines($mainPath, $utf8)
$uiLines   = [System.IO.File]::ReadAllLines($uiPath, $utf8)

$sb = New-Object System.Text.StringBuilder
function Add-Line([string]$s) { [void]$sb.AppendLine($s) }

function Dump-File([string]$title, [string]$path, [int]$maxLines = 180) {
  Add-Line "=== $title ($path) ==="
  if (!(Test-Path $path)) {
    Add-Line "(DOSYA BULUNAMADI)"
    Add-Line ""
    return
  }
  $lines = [System.IO.File]::ReadAllLines($path, $utf8)
  $lim = [Math]::Min($lines.Length, $maxLines)
  for ($i = 0; $i -lt $lim; $i++) {
    Add-Line ("{0,5}: {1}" -f ($i + 1), $lines[$i])
  }
  if ($lines.Length -gt $lim) {
    Add-Line "... ($($lines.Length - $lim) satir kesildi)"
  }
  Add-Line ""
}

function Dump-Matches([string]$title, [string[]]$lines, [string]$pattern, [int]$before = 0, [int]$after = 0) {
  Add-Line "=== $title ==="
  $hits = New-Object 'System.Collections.Generic.SortedSet[int]'
  for ($i = 0; $i -lt $lines.Length; $i++) {
    if ($lines[$i] -match $pattern) {
      $s = [Math]::Max(0, $i - $before)
      $e = [Math]::Min($lines.Length - 1, $i + $after)
      for ($k = $s; $k -le $e; $k++) { [void]$hits.Add($k) }
    }
  }
  $prev = -2
  foreach ($idx in $hits) {
    if ($idx -gt $prev + 1) { Add-Line "---" }
    Add-Line ("{0,5}: {1}" -f ($idx + 1), $lines[$idx])
    $prev = $idx
  }
  Add-Line ""
}

function Dump-Block([string]$title, [string[]]$lines, [string]$startPattern, [int]$maxLines = 220) {
  Add-Line "=== $title ==="
  for ($i = 0; $i -lt $lines.Length; $i++) {
    if ($lines[$i] -match $startPattern) {
      $depth = 0; $opened = $false
      $end = [Math]::Min($lines.Length - 1, $i + $maxLines - 1)
      for ($j = $i; $j -le $end; $j++) {
        $l = $lines[$j]
        Add-Line ("{0,5}: {1}" -f ($j + 1), $l)
        $depth += ([regex]::Matches($l, '\{')).Count - ([regex]::Matches($l, '\}')).Count
        if ($l -match '\{') { $opened = $true }
        if ($opened -and $depth -le 0) { break }
      }
      Add-Line "---"
    }
  }
  Add-Line ""
}

Add-Line "=== F2 CHECK ==="
Add-Line ("main_bak_f2={0} ui_bak_f2={1}" -f (Test-Path "$mainPath.bak_f2"), (Test-Path "$uiPath.bak_f2"))
Add-Line ("main_has_set_download_limits={0}" -f ([bool]($mainLines -match 'set_download_limits')))
Add-Line ("ui_has_dl_limits_panel={0}" -f ([bool]($uiLines -match 'dl-limits-panel')))
Add-Line ""

Add-Line "=== SRC FILES ==="
Get-ChildItem (Join-Path $root 'src') -File | ForEach-Object { Add-Line ("- {0} ({1} byte)" -f $_.Name, $_.Length) }
Add-Line ""

Dump-File "Cargo.toml" (Join-Path $root 'Cargo.toml') 200
Dump-File "tauri.conf.json" (Join-Path $root 'tauri.conf.json') 200

$capDir = Join-Path $root 'capabilities'
if (Test-Path $capDir) {
  Get-ChildItem $capDir -Filter '*.json' | ForEach-Object {
    Dump-File ("CAP: " + $_.Name) $_.FullName 120
  }
} else {
  Add-Line "=== CAPABILITIES ===`r`n(capabilities klasoru yok)`r`n"
}

Dump-Matches "MAIN: notif/focus/window/tray/plugin refs" $mainLines '(notification|notify|toast|balloon|is_focused|is_minimized|is_visible|tauri_plugin|Builder::default|TrayIcon|get_webview_window|get_window\("main"\)|show_main_window|reveal_window)' 0 1
Dump-Block "MAIN: AppSettings" $mainLines '^\s*(pub\s+)?struct\s+AppSettings\b' 55
Dump-Block "MAIN: Default for AppSettings" $mainLines '^\s*impl\s+Default\s+for\s+AppSettings\b' 35
Dump-Block "MAIN: load_app_settings & set_download_limits" $mainLines '^\s*fn\s+(load_app_settings|set_download_limits)\b' 55
Dump-Block "MAIN: start_queue_worker" $mainLines '^\s*fn\s+start_queue_worker\b' 250
Dump-Matches "MAIN: builder plugins & invoke_handler" $mainLines '(tauri::Builder::default|set_download_limits,)' 15 35

Dump-Matches "UI: dl-limits-panel & hooks" $uiLines '(id="dl-limits-panel"|syncDownloadLimitsI18n\(\)|async function loadAppSettings|async function saveDownloadLimits)' 0 32

$text = $sb.ToString()
[System.IO.File]::WriteAllText($outPath, $text, $utf8)
try { Set-Clipboard -Value $text } catch {}
Write-Host ("Hazir: {0} ({1} satir, {2} byte). Panoya kopyalandi." -f $outPath, ($text -split "`n").Length, $utf8.GetByteCount($text)) -ForegroundColor Green
