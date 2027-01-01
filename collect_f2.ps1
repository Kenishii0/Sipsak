$ErrorActionPreference = 'Stop'
$root     = 'C:\video_indirici_desktop'
$mainPath = Join-Path $root 'src\main.rs'
$uiPath   = Join-Path $root 'ui\index.html'
$outPath  = Join-Path $root 'f2_context.txt'

$utf8      = New-Object System.Text.UTF8Encoding($false)
$mainLines = [System.IO.File]::ReadAllLines($mainPath, $utf8)
$uiLines   = [System.IO.File]::ReadAllLines($uiPath, $utf8)

$sb = New-Object System.Text.StringBuilder
function Add-Line([string]$s) { [void]$sb.AppendLine($s) }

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

function Dump-Block([string]$title, [string[]]$lines, [string]$startPattern, [int]$maxLines = 100) {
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

Add-Line "=== F1 CHECK ==="
Add-Line ("main_bak_f1={0} ui_bak_f1={1}" -f (Test-Path "$mainPath.bak_f1"), (Test-Path "$uiPath.bak_f1"))
Add-Line ("main_has_load_from_disk={0}" -f ([bool]($mainLines -match 'load_from_disk')))
Add-Line ("main_has_resume_all={0}" -f ([bool]($mainLines -match 'resume_all_interrupted')))
Add-Line ("main_has_shutdown_fn={0}" -f ([bool]($mainLines -match 'shutdown_queue_and_processes')))
Add-Line ("ui_has_resume_all_btn={0}" -f ([bool]($uiLines -match 'resume-all-btn')))
Add-Line ""

Dump-Matches "MAIN: active/pid/cancel/pause refs" $mainLines '(active_id|active_pid|cancel_requested_id|active_is_resume|paused_pids|is_any_download_busy|is_job_cancelled|is_job_resume|set_active_pid|get_compress_cancel|run_ffmpeg_cancellable)' 0 0
Dump-Matches "MAIN: yt-dlp concurrent & compress/bridge callers" $mainLines '(--concurrent-fragments|compress_video_after_download\(|run_resume_compress_only\(|enqueue_job\(|start_queue_worker\(|start_local_bridge\(|"/(status|download|enqueue|queue))' 1 4
Dump-Matches "MAIN: settings/app_settings refs" $mainLines '(AppSettings|SharedAppSettings|fn\s+\w*(setting|config)\w*|close_to_tray|autostart_minimized|settings\.json|config\.json)' 0 0

Dump-Block "MAIN: AppSettings & BridgeStatus & QueueState" $mainLines '^\s*(pub\s+)?struct\s+(AppSettings|BridgeStatus|QueueState)\b' 45
Dump-Block "MAIN: Settings load/save/cmd fns" $mainLines '^\s*(pub\s+)?fn\s+(load|save|get|set|update|normalize)_\w*(setting|config)\w*\b' 90
Dump-Block "MAIN: queue/job helpers" $mainLines '^\s*(pub\s+)?fn\s+(update_job_progress|music_set_progress|is_any_download_busy|is_job_cancelled|is_job_resume|set_active_pid|toggle_queue_pause|cancel_queue_item|clear_finished_queue|shutdown_queue_and_processes|run_ffmpeg_cancellable)\b' 105
Dump-Block "MAIN: start_queue_worker" $mainLines '^\s*fn\s+start_queue_worker\b' 210

Dump-Matches "UI: settings HTML & JS hooks" $uiLines '(id="tab-settings"|id="[^"]*(tray|autostart|setting|lang|queue-bar|queue-count|pause-btn)[^"]*"|callTauri\(''[^'']*(setting|config|queue)[^'']*''\))' 1 2
Dump-Matches "UI: setting/lang/pause JS bodies" $uiLines 'function\s+(loadAppSettings|saveAppSettings|applyAppLang|applyAppLanguage|syncPauseUI)\b' 0 45

$text = $sb.ToString()
[System.IO.File]::WriteAllText($outPath, $text, $utf8)
try { Set-Clipboard -Value $text } catch {}
Write-Host ("Hazir: {0} ({1} satir, {2} byte). Panoya kopyalandi." -f $outPath, ($text -split "`n").Length, $utf8.GetByteCount($text)) -ForegroundColor Green
