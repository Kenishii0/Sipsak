$ErrorActionPreference = 'Stop'
$root      = 'C:\video_indirici_desktop'
$mainPath  = Join-Path $root 'src\main.rs'
$gpuPath   = Join-Path $root 'src\gpu_encode.rs'
$hwPath    = Join-Path $root 'src\hardware.rs'
$uiPath    = Join-Path $root 'ui\index.html'
$cargoPath = Join-Path $root 'Cargo.toml'
$outPath   = Join-Path $root 'f4_context.txt'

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

function Dump-Block([string]$title, [string[]]$lines, [string]$startPattern, [int]$maxLines = 480) {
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

Add-Line "=== F3 CHECK ==="
Add-Line ("bak_f3: cargo={0} main={1} ui={2}" -f (Test-Path "$cargoPath.bak_f3"), (Test-Path "$mainPath.bak_f3"), (Test-Path "$uiPath.bak_f3"))
Add-Line ("main_has_set_notification_settings={0}" -f ([bool]($mainLines -match 'set_notification_settings')))
Add-Line ("ui_has_notif_settings_panel={0}" -f ([bool]($uiLines -match 'notif-settings-panel')))
Add-Line ""

Dump-Block "MAIN: DownloadOptions struct" $mainLines '^\s*(pub\s+)?struct\s+DownloadOptions\b' 80
Dump-Matches "MAIN: DownloadOptions constructors" $mainLines '\bDownloadOptions\s*\{' 1 32
Dump-Matches "MAIN: compress/target/ffprobe refs" $mainLines '(compress_mode|compress_preset|compress_quality|compress_crf|target_size|target_mb|max_size|bitrate_kbps|probe_duration|ffprobe_duration|get_video_duration|compress_video_after_download\(|run_resume_compress_only\()' 0 2
Dump-Block "MAIN: run_resume_compress_only" $mainLines '^\s*fn\s+run_resume_compress_only\b' 90
Dump-Block "MAIN: compress_video_after_download" $mainLines '^\s*fn\s+compress_video_after_download\b' 520
Dump-Matches "MAIN: duration/probe fns" $mainLines '^\s*(pub\s+)?fn\s+\w*(probe|duration|video_info|media_info)\w*\b' 0 25

if (Test-Path $gpuPath) {
  $gpuLines = [System.IO.File]::ReadAllLines($gpuPath, $utf8)
  Add-Line ("=== GPU_ENCODE.RS ({0} satir) ===" -f $gpuLines.Length)
  Dump-Block "GPU: structs" $gpuLines '^\s*(pub(\([^)]*\))?\s+)?struct\s+' 45
  Dump-Matches "GPU: enums & fns" $gpuLines '^\s*(pub(\([^)]*\))?\s+)?(enum|fn)\s+' 0 3
  Dump-Matches "GPU: rate control & ffmpeg args" $gpuLines '(-b:v|-maxrate|-bufsize|-crf|-cq|-qp|-rc\b|-b:a|bitrate|target|two_pass|passlog|video_kbps|audio_kbps)' 1 2
} else {
  Add-Line "=== GPU_ENCODE.RS ===`r`n(BULUNAMADI)`r`n"
}

if (Test-Path $hwPath) {
  $hwLines = [System.IO.File]::ReadAllLines($hwPath, $utf8)
  Add-Line ("=== HARDWARE.RS ({0} satir) ===" -f $hwLines.Length)
  Dump-Matches "HW: structs & fns" $hwLines '^\s*(pub(\([^)]*\))?\s+)?(struct|enum|fn)\s+' 0 1
}

Dump-Matches "UI: compress HTML elements" $uiLines '(id="[^"]*(compress|target|cmp-|bitrate|sikistir)[^"]*"|name="[^"]*(compress|target|cmp)[^"]*"|onchange="[^"]*compress[^"]*"|oninput="[^"]*compress[^"]*")' 1 3
Dump-Matches "UI: updateCompressEstimate" $uiLines 'function\s+updateCompressEstimate\b' 0 65
Dump-Matches "UI: enqueueFromUI" $uiLines '(async\s+)?function\s+enqueueFromUI\b' 0 55
Dump-Matches "UI: compress JS refs" $uiLines '(compress_enabled|compressEnabled|compress_preset|compressPreset|compress_mode|compressMode|target_mb|targetMb|enqueue_download|download_local)' 0 10

$text = $sb.ToString()
[System.IO.File]::WriteAllText($outPath, $text, $utf8)
try { Set-Clipboard -Value $text } catch {}
Write-Host ("Hazir: {0} ({1} satir, {2} byte). Panoya kopyalandi." -f $outPath, ($text -split "`n").Length, $utf8.GetByteCount($text)) -ForegroundColor Green
