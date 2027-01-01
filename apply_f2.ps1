$ErrorActionPreference = 'Stop'
Set-Location 'C:\video_indirici_desktop'

$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
function Read-Utf8([string]$path) {
  return [System.IO.File]::ReadAllText($path, $utf8NoBom)
}
function Write-Utf8([string]$path, [string]$text) {
  [System.IO.File]::WriteAllText($path, $text, $utf8NoBom)
}
function Replace-Once([ref]$content, [string]$pattern, [string]$replacement, [string]$label, [bool]$isRegex = $false) {
  $src = $content.Value
  if ($isRegex) {
    $m = [regex]::Matches($src, $pattern)
    if ($m.Count -ne 1) { throw "HATA [$label]: Regex $($m.Count) kez eslesti (1 olmali)." }
    $content.Value = [regex]::Replace($src, $pattern, { param($x) $replacement }, 1)
  } else {
    $idx = $src.IndexOf($pattern, [System.StringComparison]::Ordinal)
    if ($idx -lt 0) { throw "HATA [$label]: Metin bulunamadi." }
    $idx2 = $src.IndexOf($pattern, $idx + $pattern.Length, [System.StringComparison]::Ordinal)
    if ($idx2 -ge 0) { throw "HATA [$label]: Metin birden fazla kez geciyor." }
    $content.Value = $src.Substring(0, $idx) + $replacement + $src.Substring($idx + $pattern.Length)
  }
  Write-Host "  [OK] $label"
}
function Find-MatchingBrace([string]$src, [int]$braceIdx) {
  $depth = 0
  $i = $braceIdx
  $inStr = $false; $inChar = $false; $inLineC = $false; $inBlockC = $false
  while ($i -lt $src.Length) {
    $ch = $src[$i]
    $nx = if ($i + 1 -lt $src.Length) { $src[$i + 1] } else { [char]0 }
    if ($inLineC) {
      if ($ch -eq "`n") { $inLineC = $false }
      $i++; continue
    }
    if ($inBlockC) {
      if ($ch -eq '*' -and $nx -eq '/') { $inBlockC = $false; $i += 2; continue }
      $i++; continue
    }
    if ($inStr) {
      if ($ch -eq '\') { $i += 2; continue }
      if ($ch -eq '"') { $inStr = $false }
      $i++; continue
    }
    if ($inChar) {
      if ($ch -eq '\') { $i += 2; continue }
      if ($ch -eq "'") { $inChar = $false }
      $i++; continue
    }
    if ($ch -eq '/' -and $nx -eq '/') { $inLineC = $true; $i += 2; continue }
    if ($ch -eq '/' -and $nx -eq '*') { $inBlockC = $true; $i += 2; continue }
    if ($ch -eq '"') { $inStr = $true; $i++; continue }
    if ($ch -eq "'" -and $nx -ne '_') {
      $c2 = if ($i + 2 -lt $src.Length) { $src[$i + 2] } else { [char]0 }
      $c3 = if ($i + 3 -lt $src.Length) { $src[$i + 3] } else { [char]0 }
      if ($nx -eq '\' -or $c2 -eq "'" -or ($c3 -eq "'" -and $nx -eq '\')) {
        $inChar = $true; $i++; continue
      }
    }
    if ($ch -eq '{') { $depth++ }
    elseif ($ch -eq '}') {
      $depth--
      if ($depth -eq 0) { return $i }
    }
    $i++
  }
  return -1
}
function Replace-BalancedFn([ref]$content, [string]$sigRegex, [string]$replacement, [string]$label) {
  $src = $content.Value
  $m = [regex]::Matches($src, $sigRegex)
  if ($m.Count -ne 1) { throw "HATA [$label]: Imza $($m.Count) kez eslesti (1 olmali)." }
  $start = $m[0].Index
  $braceIdx = $src.IndexOf('{', $start + $m[0].Length - 1)
  if ($braceIdx -lt 0) { throw "HATA [$label]: Acilis { bulunamadi." }
  $endIdx = Find-MatchingBrace $src $braceIdx
  if ($endIdx -lt 0) { throw "HATA [$label]: Kapanis } bulunamadi." }
  $content.Value = $src.Substring(0, $start) + $replacement + $src.Substring($endIdx + 1)
  Write-Host "  [OK] $label"
}

$mainPath = 'C:\video_indirici_desktop\src\main.rs'
$uiPath   = 'C:\video_indirici_desktop\ui\index.html'

$origMain = Read-Utf8 $mainPath
$origUi   = Read-Utf8 $uiPath

if ($origMain.Contains('set_download_limits') -or $origUi.Contains('dl-limits-panel')) {
  throw "HATA: 2. ozellik zaten uygulanmis gorunuyor. Tekrar calistirmadan once .bak_f2 yedegini kontrol edin."
}
if (!$origMain.Contains('load_from_disk') -or !$origUi.Contains('resume-all-btn')) {
  throw "HATA: 1. ozellik eksik gorunuyor. Once apply_f1.ps1 uygulanmis olmali."
}

if (!(Test-Path "$mainPath.bak_f2")) { Copy-Item $mainPath "$mainPath.bak_f2" -Force }
if (!(Test-Path "$uiPath.bak_f2"))   { Copy-Item $uiPath   "$uiPath.bak_f2"   -Force }
Write-Host ".bak_f2 yedekleri hazir." -ForegroundColor Cyan

$main = $origMain
$ui   = $origUi
$mnl  = if ($main.Contains("`r`n")) { "`r`n" } else { "`n" }
$unl  = if ($ui.Contains("`r`n"))   { "`r`n" } else { "`n" }

# ==================== SRC\MAIN.RS ====================
Write-Host "=== src\main.rs yamalaniyor (F2) ==="

# 1) QueueInner struct
$newQueueInnerStruct = (@"
struct QueueInner {
    items: Vec<QueueItem>,
    pending: VecDeque<u64>,
    jobs: HashMap<u64, DownloadOptions>,
    waiters: HashMap<u64, SyncSender<Result<String, String>>>,
    active_ids: std::collections::HashSet<u64>,
    active_pids: HashMap<u64, u32>,
    cancel_requested_ids: std::collections::HashSet<u64>,
    history_opts: HashMap<u64, DownloadOptions>,
    resume_video_paths: HashMap<u64, String>,
    resume_ids: std::collections::HashSet<u64>,
    active_is_resume_ids: std::collections::HashSet<u64>,
    shutting_down: bool,
    save_rev: u64,
    paused: bool,
    paused_pids_by_job: HashMap<u64, Vec<u32>>,
    max_concurrent: usize,
    speed_limit_mbps: f64,
    next_id: u64,
}
"@) -replace "`r?`n", $mnl
Replace-Once ([ref]$main) 'struct QueueInner \{[\s\S]*?next_id: u64,\s*\}' $newQueueInnerStruct 'QueueInner struct' $true

# 2) Limit + compression-slot helpers & is_job_resume
$newHelpers = (@"
fn default_max_concurrent() -> u32 {
    1
}

fn normalize_max_concurrent(v: u32) -> u32 {
    v.clamp(1, 5)
}

fn normalize_speed_limit_mbps(v: f64) -> f64 {
    if v.is_finite() && v > 0.0 {
        ((v.clamp(0.0, 1000.0)) * 10.0).round() / 10.0
    } else {
        0.0
    }
}

fn format_ytdlp_rate_limit(total_mbps: f64, active_count: usize) -> Option<String> {
    if !total_mbps.is_finite() || total_mbps <= 0.0 {
        return None;
    }
    let divisor = active_count.max(1) as f64;
    let per_job_mbps = total_mbps / divisor;
    let kb_per_sec = (per_job_mbps * 1024.0).round() as u64;
    Some(format!("{}K", kb_per_sec.max(16)))
}

fn active_rate_limit_arg(queue: &SharedQueue) -> Option<String> {
    let g = queue.inner.lock().ok()?;
    let active_n = g.active_ids.len().max(1);
    format_ytdlp_rate_limit(g.speed_limit_mbps, active_n)
}

static COMPRESS_SLOT: std::sync::OnceLock<(Mutex<Option<u64>>, Condvar)> = std::sync::OnceLock::new();

fn compress_slot() -> &'static (Mutex<Option<u64>>, Condvar) {
    COMPRESS_SLOT.get_or_init(|| (Mutex::new(None), Condvar::new()))
}

fn is_compress_active_job(job_id: u64) -> bool {
    let (lock, _) = compress_slot();
    lock.lock().map(|g| *g == Some(job_id)).unwrap_or(false)
}

struct CompressSlotGuard {
    job_id: u64,
}

impl Drop for CompressSlotGuard {
    fn drop(&mut self) {
        let (lock, cvar) = compress_slot();
        if let Ok(mut g) = lock.lock() {
            if *g == Some(self.job_id) {
                *g = None;
                cvar.notify_all();
            }
        }
    }
}

fn acquire_compress_slot(
    app: &AppHandle,
    bridge: &SharedBridgeStatus,
    queue: &SharedQueue,
    job_id: u64,
) -> Result<CompressSlotGuard, String> {
    let (lock, cvar) = compress_slot();
    let mut waited = false;
    loop {
        if is_shutting_down(queue) {
            return Err("Uygulama kapat\u{0131}l\u{0131}yor.".to_string());
        }
        if is_job_cancelled(queue, job_id) {
            return Err("\u{0130}ptal edildi.".to_string());
        }
        let mut g = lock
            .lock()
            .map_err(|_| "S\u{0131}k\u{0131}\u{015F}t\u{0131}rma kilidi al\u{0131}namad\u{0131}.".to_string())?;
        if g.is_none() {
            *g = Some(job_id);
            return Ok(CompressSlotGuard { job_id });
        }
        if !waited {
            waited = true;
            drop(g);
            update_job_progress(
                app,
                bridge,
                queue,
                job_id,
                "S\u{0131}k\u{0131}\u{015F}t\u{0131}rma s\u{0131}ras\u{0131} bekleniyor...",
                0.0,
                "-",
                "-",
                true,
            );
            continue;
        }
        let _ = cvar.wait_timeout(g, std::time::Duration::from_millis(350));
    }
}

fn is_job_resume(queue: &SharedQueue, job_id: u64) -> bool {
    queue
        .inner
        .lock()
        .map(|g| g.active_is_resume_ids.contains(&job_id))
        .unwrap_or(false)
}
"@) -replace "`r?`n", $mnl
Replace-BalancedFn ([ref]$main) 'fn is_job_resume\(queue: &SharedQueue, job_id: u64\) -> bool \{' $newHelpers 'helpers + is_job_resume'

# 3) shutdown_queue_and_processes PID collection
$oldShutPids = (@"
        let mut pids = std::mem::take(&mut q.paused_pids);
        if let Some(apid) = q.active_pid.take() {
            if apid > 0 && !pids.contains(&apid) {
                pids.push(apid);
            }
        }
"@) -replace "`r?`n", $mnl
$newShutPids = (@"
        let mut pids: Vec<u32> = Vec::new();
        for (_, list) in q.paused_pids_by_job.drain() {
            for p in list {
                if p > 0 && !pids.contains(&p) {
                    pids.push(p);
                }
            }
        }
        for (_, apid) in q.active_pids.drain() {
            if apid > 0 && !pids.contains(&apid) {
                pids.push(apid);
            }
        }
"@) -replace "`r?`n", $mnl
Replace-Once ([ref]$main) $oldShutPids $newShutPids 'shutdown_queue_and_processes pids'

# 4) QueueInner::new
$newQueueNew = (@"
    fn new() -> Self {
        Self {
            items: Vec::new(),
            pending: VecDeque::new(),
            jobs: HashMap::new(),
            waiters: HashMap::new(),
            active_ids: std::collections::HashSet::new(),
            active_pids: HashMap::new(),
            cancel_requested_ids: std::collections::HashSet::new(),
            history_opts: HashMap::new(),
            resume_video_paths: HashMap::new(),
            resume_ids: std::collections::HashSet::new(),
            active_is_resume_ids: std::collections::HashSet::new(),
            shutting_down: false,
            save_rev: 0,
            paused: false,
            paused_pids_by_job: HashMap::new(),
            max_concurrent: 1,
            speed_limit_mbps: 0.0,
            next_id: 1,
        }
    }
"@) -replace "`r?`n", $mnl
Replace-Once ([ref]$main) '(?<=impl QueueInner \{\r?\n)[\s]*fn new\(\) -> Self \{\s*Self \{[\s\S]*?next_id: 1,\s*\}\s*\}' $newQueueNew 'QueueInner::new' $true

# 5) AppSettings fields
$newAppSettingsTail = (@"
    extension_dir: String,
    #[serde(default = "default_max_concurrent")]
    max_concurrent: u32,
    #[serde(default)]
    speed_limit_mbps: f64,
}
"@) -replace "`r?`n", $mnl
Replace-Once ([ref]$main) 'extension_dir: String,\s*\}' $newAppSettingsTail 'AppSettings new fields' $true

# 6) impl Default for AppSettings (balanced brace insert)
$defMatch = [regex]::Matches($main, 'impl Default for AppSettings \{')
if ($defMatch.Count -ne 1) { throw "HATA [Default for AppSettings]: $($defMatch.Count) eslesme." }
$bImpl = $main.IndexOf('{', $defMatch[0].Index)
$bFn   = $main.IndexOf('{', $bImpl + 1)
$bSelf = $main.IndexOf('{', $bFn + 1)
$eSelf = Find-MatchingBrace $main $bSelf
if ($eSelf -lt 0) { throw "HATA [Default for AppSettings]: Self kapanisi bulunamadi." }
$innerSelf = $main.Substring($bSelf + 1, $eSelf - $bSelf - 1)
$trimmedRight = $innerSelf.TrimEnd()
$lastNl = $trimmedRight.LastIndexOf("`n")
$lastLine = if ($lastNl -ge 0) { $trimmedRight.Substring($lastNl + 1) } else { $trimmedRight }
$codeOnly = ($lastLine -replace '//.*$', '').TrimEnd()
$commaFix = if ($codeOnly.Length -gt 0 -and !$codeOnly.EndsWith(',') -and !$codeOnly.EndsWith('{')) { ',' } else { '' }
$insertPos = $bSelf + 1 + ($trimmedRight.Length - $lastLine.Length) + $codeOnly.Length
$toInsert = "${commaFix}${mnl}            max_concurrent: default_max_concurrent(),${mnl}            speed_limit_mbps: 0.0,"
$main = $main.Substring(0, $insertPos) + $toInsert + $main.Substring($insertPos)
Write-Host "  [OK] Default for AppSettings"

# 7) load_app_settings normalize
$newLoadSettings = (@"
fn load_app_settings() -> AppSettings {
    let path = settings_file_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(mut parsed) = serde_json::from_str::<AppSettings>(&raw) {
            parsed.max_concurrent = normalize_max_concurrent(parsed.max_concurrent);
            parsed.speed_limit_mbps = normalize_speed_limit_mbps(parsed.speed_limit_mbps);
            return parsed;
        }
    }
    AppSettings::default()
}
"@) -replace "`r?`n", $mnl
Replace-BalancedFn ([ref]$main) 'fn load_app_settings\(\) -> AppSettings \{' $newLoadSettings 'load_app_settings'

# 8) get_app_settings + set_download_limits
$newGetAndSetLimits = (@"
fn get_app_settings(settings: State<'_, SharedAppSettings>) -> AppSettings {
    settings.lock().map(|g| g.clone()).unwrap_or_default()
}

#[tauri::command]
fn set_download_limits(
    settings: State<'_, SharedAppSettings>,
    queue: State<'_, SharedQueue>,
    max_concurrent: u32,
    speed_limit_mbps: f64,
) -> Result<AppSettings, String> {
    let mc = normalize_max_concurrent(max_concurrent);
    let sl = normalize_speed_limit_mbps(speed_limit_mbps);
    let updated = {
        let mut g = settings
            .lock()
            .map_err(|_| "Ayar kilidi al\u{0131}namad\u{0131}.".to_string())?;
        g.max_concurrent = mc;
        g.speed_limit_mbps = sl;
        save_app_settings(&g)?;
        g.clone()
    };
    if let Ok(mut q) = queue.inner.lock() {
        q.max_concurrent = mc as usize;
        q.speed_limit_mbps = sl;
    }
    queue.cvar.notify_all();
    append_log(
        "INFO",
        &format!(
            "\u{0130}ndirme limitleri g\u{00FC}ncellendi: e\u{015F}zamanl\u{0131}={}, toplam h\u{0131}z={}",
            mc,
            if sl > 0.0 {
                format!("{} MB/s", sl)
            } else {
                "s\u{0131}n\u{0131}rs\u{0131}z".to_string()
            }
        ),
    );
    Ok(updated)
}
"@) -replace "`r?`n", $mnl
Replace-BalancedFn ([ref]$main) 'fn get_app_settings\(settings: State<''_, SharedAppSettings>\) -> AppSettings \{' $newGetAndSetLimits 'set_download_limits command'

# 9) is_job_cancelled & set_active_pid
$newIsCancelled = (@"
fn is_job_cancelled(queue: &SharedQueue, job_id: u64) -> bool {
    queue
        .inner
        .lock()
        .map(|g| g.cancel_requested_ids.contains(&job_id))
        .unwrap_or(false)
}
"@) -replace "`r?`n", $mnl
Replace-BalancedFn ([ref]$main) 'fn is_job_cancelled\(queue: &SharedQueue, job_id: u64\) -> bool \{' $newIsCancelled 'is_job_cancelled'

$newSetActivePid = (@"
fn set_active_pid(queue: &SharedQueue, job_id: u64, pid: Option<u32>) -> bool {
    let (cancelled, should_suspend) = if let Ok(mut g) = queue.inner.lock() {
        if g.active_ids.contains(&job_id) {
            if let Some(p) = pid {
                g.active_pids.insert(job_id, p);
            } else {
                g.active_pids.remove(&job_id);
                g.paused_pids_by_job.remove(&job_id);
            }
        }
        let c = g.cancel_requested_ids.contains(&job_id) || g.shutting_down;
        let s = !c && g.paused && g.active_ids.contains(&job_id);
        (c, s)
    } else {
        (false, false)
    };
    if should_suspend {
        if let Some(p) = pid {
            if p > 0 {
                let suspended = suspend_process_tree(p);
                if let Ok(mut g) = queue.inner.lock() {
                    if g.paused
                        && g.active_ids.contains(&job_id)
                        && g.active_pids.get(&job_id).copied() == Some(p)
                    {
                        let entry = g.paused_pids_by_job.entry(job_id).or_default();
                        for sp in suspended {
                            if !entry.contains(&sp) {
                                entry.push(sp);
                            }
                        }
                    } else {
                        drop(g);
                        resume_process_pids(&suspended);
                    }
                }
            }
        }
    }
    cancelled
}
"@) -replace "`r?`n", $mnl
Replace-BalancedFn ([ref]$main) 'fn set_active_pid\(queue: &SharedQueue, job_id: u64, pid: Option<u32>\) -> bool \{' $newSetActivePid 'set_active_pid'

# 10) compress_video_after_download single compression slot
$newCompressReset = (@"
    let _compress_guard = acquire_compress_slot(app, bridge, queue, job_id)?;
    get_compress_cancel().reset();
    if is_shutting_down(queue) {
        return Err("Uygulama kapat\u{0131}l\u{0131}yor.".to_string());
    }
    if is_job_cancelled(queue, job_id) {
        return Err("\u{0130}ptal edildi.".to_string());
    }
"@) -replace "`r?`n", $mnl
Replace-Once ([ref]$main) '    get_compress_cancel().reset();' $newCompressReset 'compress_video_after_download slot'

# 11) Music yt-dlp --limit-rate
$oldMusicArgs = (@"
    if is_job_resume(queue, job_id) {
        ycmd.args(["--continue", "--part"]);
    } else {
        ycmd.arg("--part");
    }
    ycmd.args([
"@) -replace "`r?`n", $mnl
$newMusicArgs = (@"
    if is_job_resume(queue, job_id) {
        ycmd.args(["--continue", "--part"]);
    } else {
        ycmd.arg("--part");
    }
    if let Some(rate) = active_rate_limit_arg(queue) {
        ycmd.args(["--limit-rate", &rate]);
    }
    ycmd.args([
"@) -replace "`r?`n", $mnl
Replace-Once ([ref]$main) $oldMusicArgs $newMusicArgs 'music yt-dlp limit-rate'

# 12) Main yt-dlp --limit-rate
$oldMainArgs = (@"
    if is_job_resume(queue, job_id) {
        cmd.args(["--continue", "--part"]);
    } else {
        cmd.args(["--force-overwrites", "--part"]);
    }
"@) -replace "`r?`n", $mnl
$newMainArgs = (@"
    if is_job_resume(queue, job_id) {
        cmd.args(["--continue", "--part"]);
    } else {
        cmd.args(["--force-overwrites", "--part"]);
    }
    if let Some(rate) = active_rate_limit_arg(queue) {
        cmd.args(["--limit-rate", &rate]);
    }
"@) -replace "`r?`n", $mnl
Replace-Once ([ref]$main) $oldMainArgs $newMainArgs 'main yt-dlp limit-rate'

# 13) Concurrent start_queue_worker
$newWorker = (@"
fn start_queue_worker(app: AppHandle, bridge: SharedBridgeStatus, queue: SharedQueue) {
    let init_cfg = load_app_settings();
    if let Ok(mut q) = queue.inner.lock() {
        q.max_concurrent = normalize_max_concurrent(init_cfg.max_concurrent) as usize;
        q.speed_limit_mbps = normalize_speed_limit_mbps(init_cfg.speed_limit_mbps);
    }

    std::thread::spawn(move || loop {
        let (claimed, snap_start, q_len_start, persist_start) = {
            let mut q = match queue.inner.lock() {
                Ok(g) => g,
                Err(_) => break,
            };
            while !q.shutting_down
                && (q.pending.is_empty()
                    || q.paused
                    || q.active_ids.len() >= q.max_concurrent.max(1))
            {
                q = match queue.cvar.wait(q) {
                    Ok(g) => g,
                    Err(_) => return,
                };
            }
            if q.shutting_down {
                return;
            }
            let max_c = q.max_concurrent.max(1);
            let mut claimed = Vec::new();
            while q.active_ids.len() < max_c && !q.pending.is_empty() {
                let Some(id) = q.pending.pop_front() else {
                    break;
                };
                let Some(opts) = q.jobs.remove(&id) else {
                    continue;
                };
                let still_queued = q
                    .items
                    .iter()
                    .any(|it| it.id == id && it.status == "queued");
                if !still_queued {
                    continue;
                }
                let is_resume = q.resume_ids.remove(&id);
                let resume_cmp_path = q
                    .resume_video_paths
                    .get(&id)
                    .cloned()
                    .filter(|p| Path::new(p).is_file());
                if let Some(it) = q.items.iter_mut().find(|it| it.id == id) {
                    it.status = "active".to_string();
                    if resume_cmp_path.is_some() {
                        it.stage = "S\u{0131}k\u{0131}\u{015F}t\u{0131}rma ba\u{015F}tan ba\u{015F}lat\u{0131}l\u{0131}yor...".to_string();
                        it.percent = 0.0;
                    } else if is_resume {
                        it.stage = "S\u{00FC}rd\u{00FC}r\u{00FC}l\u{00FC}yor...".to_string();
                    } else {
                        it.stage = "Ba\u{015F}lat\u{0131}l\u{0131}yor...".to_string();
                        it.percent = 0.0;
                    }
                    it.speed = "-".to_string();
                    it.eta = "-".to_string();
                    it.error.clear();
                    it.message.clear();
                }
                q.active_ids.insert(id);
                q.active_pids.remove(&id);
                q.paused_pids_by_job.remove(&id);
                q.cancel_requested_ids.remove(&id);
                if is_resume {
                    q.active_is_resume_ids.insert(id);
                } else {
                    q.active_is_resume_ids.remove(&id);
                }
                let waiter = q.waiters.remove(&id);
                claimed.push((id, opts, waiter, resume_cmp_path));
            }
            if claimed.is_empty() {
                continue;
            }
            let q_len = q.pending.len();
            let snap = q.items.clone();
            let persist_start = q.to_persisted_snapshot();
            (claimed, snap, q_len, persist_start)
        };

        if let Ok(mut b) = bridge.lock() {
            let was_active = b.active;
            b.active = true;
            if !was_active {
                if let Some((first_id, _, _, _)) = claimed.first() {
                    b.active_id = Some(*first_id);
                }
                b.stage = "Ba\u{015F}lat\u{0131}l\u{0131}yor...".to_string();
                b.percent = 0.0;
                b.speed = "-".to_string();
                b.eta = "-".to_string();
                b.last_ok = false;
                b.last_msg.clear();
                b.last_error.clear();
            }
            b.queue_len = q_len_start;
        }
        persist_queue_sync(persist_start.0, &persist_start.1);
        emit_queue_snapshot(&app, &snap_start);

        for (job_id, opts, waiter, resume_cmp_path) in claimed {
            let app_w = app.clone();
            let bridge_w = bridge.clone();
            let queue_w = queue.clone();
            std::thread::spawn(move || {
                let result = if let Some(ref cmp_p) = resume_cmp_path {
                    run_resume_compress_only(
                        &app_w,
                        &bridge_w,
                        &queue_w,
                        job_id,
                        Path::new(cmp_p),
                        &opts,
                    )
                } else {
                    run_download_local(&app_w, &bridge_w, &queue_w, job_id, &opts)
                };

                let (snap_end, q_len_end, still_active_id, final_res) = {
                    let mut q = match queue_w.inner.lock() {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                    let was_cancelled = q.cancel_requested_ids.remove(&job_id);
                    q.active_ids.remove(&job_id);
                    q.active_pids.remove(&job_id);
                    q.active_is_resume_ids.remove(&job_id);
                    q.paused_pids_by_job.remove(&job_id);
                    if q.shutting_down {
                        if let Some(tx) = waiter {
                            let _ = tx.send(Err("Uygulama kapat\u{0131}ld\u{0131}.".to_string()));
                        }
                        return;
                    }
                    q.resume_video_paths.remove(&job_id);
                    q.resume_ids.remove(&job_id);

                    let final_res = if was_cancelled {
                        Err("\u{0130}ptal edildi.".to_string())
                    } else {
                        result
                    };

                    if let Some(it) = q.items.iter_mut().find(|it| it.id == job_id) {
                        it.speed = "-".to_string();
                        match &final_res {
                            Ok(msg) => {
                                it.status = "done".to_string();
                                it.stage = "Tamamland\u{0131}!".to_string();
                                it.percent = 100.0;
                                it.eta = "0s".to_string();
                                it.message = msg.clone();
                                it.error.clear();
                            }
                            Err(err) => {
                                it.status = if was_cancelled {
                                    "cancelled".to_string()
                                } else {
                                    "error".to_string()
                                };
                                it.stage = if was_cancelled {
                                    "\u{0130}ptal edildi".to_string()
                                } else {
                                    "Hata".to_string()
                                };
                                it.eta = "-".to_string();
                                it.error = err.clone();
                            }
                        }
                    }

                    let finished_count = q
                        .items
                        .iter()
                        .filter(|it| matches!(it.status.as_str(), "done" | "error" | "cancelled"))
                        .count();
                    if finished_count > MAX_FINISHED_QUEUE_ITEMS {
                        let mut to_remove = finished_count - MAX_FINISHED_QUEUE_ITEMS;
                        let mut pruned_ids: Vec<u64> = Vec::new();
                        q.items.retain(|it| {
                            if to_remove > 0
                                && matches!(it.status.as_str(), "done" | "error" | "cancelled")
                            {
                                pruned_ids.push(it.id);
                                to_remove -= 1;
                                false
                            } else {
                                true
                            }
                        });
                        for pid in pruned_ids {
                            q.history_opts.remove(&pid);
                            q.resume_video_paths.remove(&pid);
                            q.resume_ids.remove(&pid);
                        }
                    }

                    let q_len = q.pending.len();
                    let next_active = q.active_ids.iter().next().copied();
                    let snap = q.items.clone();
                    (snap, q_len, next_active, final_res)
                };

                queue_w.cvar.notify_all();

                if let Ok(mut b) = bridge_w.lock() {
                    b.active = still_active_id.is_some();
                    b.active_id = still_active_id;
                    b.queue_len = q_len_end;
                    match &final_res {
                        Ok(msg) => {
                            if still_active_id.is_none() {
                                b.stage = "Tamamland\u{0131}!".to_string();
                                b.percent = 100.0;
                            }
                            b.last_ok = true;
                            b.last_msg = msg.clone();
                            b.last_error.clear();
                        }
                        Err(err) => {
                            if still_active_id.is_none() {
                                b.stage = "Hata".to_string();
                            }
                            b.last_ok = false;
                            b.last_error = err.clone();
                        }
                    }
                }

                persist_queue_from_state(&queue_w);
                emit_queue_snapshot(&app_w, &snap_end);
                if let Some(tx) = waiter {
                    let _ = tx.send(final_res);
                }
            });
        }
    });
}
"@) -replace "`r?`n", $mnl
Replace-BalancedFn ([ref]$main) 'fn start_queue_worker\(app: AppHandle, bridge: SharedBridgeStatus, queue: SharedQueue\) \{' $newWorker 'start_queue_worker concurrent'

# 14) cancel_queue_item
$newCancel = (@"
fn cancel_queue_item(
    app: AppHandle,
    queue: State<'_, SharedQueue>,
    bridge: State<'_, SharedBridgeStatus>,
    id: u64,
) -> Result<String, String> {
    enum CancelAction {
        KillActive(u64, u32, Vec<u32>),
        RemovedQueued(Option<SyncSender<Result<String, String>>>, usize),
        NotFound,
    }

    let (action, snap) = {
        let mut q = queue
            .inner
            .lock()
            .map_err(|_| "Kuyruk kilidi al\u{0131}namad\u{0131}.".to_string())?;
        if q.active_ids.contains(&id) {
            q.cancel_requested_ids.insert(id);
            if let Some(it) = q.items.iter_mut().find(|it| it.id == id) {
                it.stage = "\u{0130}ptal ediliyor...".to_string();
            }
            let pid = q.active_pids.get(&id).copied().unwrap_or(0);
            let paused_pids = q.paused_pids_by_job.remove(&id).unwrap_or_default();
            (
                CancelAction::KillActive(id, pid, paused_pids),
                Some(q.items.clone()),
            )
        } else if q.items.iter().any(|it| it.id == id && it.status == "queued") {
            q.pending.retain(|&x| x != id);
            q.jobs.remove(&id);
            q.resume_video_paths.remove(&id);
            q.resume_ids.remove(&id);
            let waiter = q.waiters.remove(&id);
            if let Some(it) = q.items.iter_mut().find(|it| it.id == id) {
                it.status = "cancelled".to_string();
                it.stage = "\u{0130}ptal edildi".to_string();
                it.error = "\u{0130}ptal edildi.".to_string();
                it.speed = "-".to_string();
                it.eta = "-".to_string();
            }
            let q_len = q.pending.len();
            (CancelAction::RemovedQueued(waiter, q_len), Some(q.items.clone()))
        } else {
            (CancelAction::NotFound, None)
        }
    };

    if let Some(items) = snap {
        persist_queue_from_state(queue.inner());
        emit_queue_snapshot(&app, &items);
    }

    match action {
        CancelAction::KillActive(job_id, pid, paused_pids) => {
            if is_compress_active_job(job_id) {
                get_compress_cancel().cancel();
            }
            resume_process_pids(&paused_pids);
            if pid > 0 {
                resume_process_tree(pid);
                kill_process_tree(pid);
            }
            Ok("Aktif indirme iptal ediliyor...".to_string())
        }
        CancelAction::RemovedQueued(waiter, q_len) => {
            if let Ok(mut b) = bridge.lock() {
                b.queue_len = q_len;
            }
            if let Some(tx) = waiter {
                let _ = tx.send(Err("\u{0130}ptal edildi.".to_string()));
            }
            Ok("Kuyruktan iptal edildi.".to_string())
        }
        CancelAction::NotFound => Err("\u{0130}ptal edilecek \u{00F6}\u{011F}e bulunamad\u{0131}.".to_string()),
    }
}
"@) -replace "`r?`n", $mnl
Replace-BalancedFn ([ref]$main) 'fn cancel_queue_item\(\s*app: AppHandle,\s*queue: State<''_, SharedQueue>,\s*bridge: State<''_, SharedBridgeStatus>,\s*id: u64,\s*\) -> Result<String, String> \{' $newCancel 'cancel_queue_item'

# 15) remove_queue_item active check
Replace-Once ([ref]$main) '        if q.active_id == Some(id) {' '        if q.active_ids.contains(&id) {' 'remove_queue_item active check'

# 16) toggle_queue_pause (fixes encoding too)
$newPause = (@"
fn toggle_queue_pause(app: AppHandle, queue: State<'_, SharedQueue>) -> Result<bool, String> {
    use tauri::Emitter;
    let (next_paused, active_jobs, prev_paused_all, snap) = {
        let mut q = queue
            .inner
            .lock()
            .map_err(|_| "Kuyruk kilidi al\u{0131}namad\u{0131}.".to_string())?;
        let next = !q.paused;
        q.paused = next;
        let active_ids: Vec<u64> = q.active_ids.iter().copied().collect();
        for aid in &active_ids {
            if let Some(it) = q.items.iter_mut().find(|it| it.id == *aid) {
                if next {
                    it.stage = "Duraklat\u{0131}ld\u{0131}".to_string();
                    it.speed = "-".to_string();
                } else {
                    it.stage = "S\u{00FC}rd\u{00FC}r\u{00FC}l\u{00FC}yor...".to_string();
                }
            }
        }
        let jobs: Vec<(u64, u32)> = active_ids
            .into_iter()
            .filter_map(|aid| q.active_pids.get(&aid).copied().map(|p| (aid, p)))
            .collect();
        let prev_paused: Vec<u32> = if next {
            Vec::new()
        } else {
            q.paused_pids_by_job
                .drain()
                .flat_map(|(_, v)| v.into_iter())
                .collect()
        };
        (next, jobs, prev_paused, q.items.clone())
    };

    if next_paused {
        for (aid, pid) in active_jobs {
            if pid > 0 {
                let suspended = suspend_process_tree(pid);
                if let Ok(mut q) = queue.inner.lock() {
                    if q.paused
                        && q.active_ids.contains(&aid)
                        && q.active_pids.get(&aid).copied() == Some(pid)
                    {
                        let entry = q.paused_pids_by_job.entry(aid).or_default();
                        for sp in suspended {
                            if !entry.contains(&sp) {
                                entry.push(sp);
                            }
                        }
                    } else {
                        drop(q);
                        resume_process_pids(&suspended);
                    }
                }
            }
        }
    } else {
        resume_process_pids(&prev_paused_all);
        for (_, pid) in active_jobs {
            if pid > 0 {
                resume_process_tree(pid);
            }
        }
        queue.cvar.notify_all();
    }

    persist_queue_from_state(queue.inner());
    emit_queue_snapshot(&app, &snap);
    let _ = app.emit("queue-paused", next_paused);
    Ok(next_paused)
}
"@) -replace "`r?`n", $mnl
Replace-BalancedFn ([ref]$main) 'fn toggle_queue_pause\(app: AppHandle, queue: State<''_, SharedQueue>\) -> Result<bool, String> \{' $newPause 'toggle_queue_pause'

# 17) is_any_download_busy
$newBusy = (@"
fn is_any_download_busy(bridge: &SharedBridgeStatus, queue: &SharedQueue) -> bool {
    let q_busy = queue
        .inner
        .lock()
        .map(|g| !g.active_ids.is_empty() || !g.pending.is_empty())
        .unwrap_or(false);
    let b_busy = bridge.lock().map(|g| g.active).unwrap_or(false);
    q_busy || b_busy
}
"@) -replace "`r?`n", $mnl
Replace-BalancedFn ([ref]$main) 'fn is_any_download_busy\(bridge: &SharedBridgeStatus, queue: &SharedQueue\) -> bool \{' $newBusy 'is_any_download_busy'

# 18) invoke_handler
Replace-Once ([ref]$main) '            set_close_to_tray,' "            set_close_to_tray,${mnl}            set_download_limits," 'invoke_handler set_download_limits'

# Safety verification: zero stray singular references outside BridgeStatus
$strayLines = ($main -split "`r?`n") | Where-Object {
  $_ -match '\b(q|g|self)\.(active_id|active_pid|cancel_requested_id|active_is_resume|paused_pids)\b' -and
  $_ -notmatch 'b\.active_id' -and
  $_ -notmatch '^\s*active_id:\s*Option<u64>,'
}
if ($strayLines) {
  throw ("HATA: Eski tekil alan referansi kaldi:`n" + ($strayLines -join "`n"))
}
Write-Host "  [OK] Tekil alan taramasi temiz." -ForegroundColor Cyan

# ==================== UI\INDEX.HTML ====================
Write-Host "=== ui\index.html yamalaniyor (F2) ==="

# 1) Settings panel HTML right after #lang-settings-panel
$panelHtml = (@"
      <div class="panel" id="dl-limits-panel">
        <h3 id="dl-limits-title">&#304;ndirme Limitleri</h3>
        <div style="display:flex;flex-direction:column;gap:12px;">
          <div>
            <div id="dl-conc-label" style="font-weight:600;font-size:13.5px;margin-bottom:6px;">E&#351;zamanl&#305; indirme say&#305;s&#305; (1&#8211;5)</div>
            <div class="row" style="align-items:center;gap:8px;flex-wrap:wrap;">
              <label class="extw-chip"><input type="radio" name="opt-max-concurrent" id="opt-mc-1" value="1" checked onchange="saveDownloadLimits(1)" style="accent-color:var(--accent, #0F7B6C);cursor:pointer;" /><span><b>1</b></span></label>
              <label class="extw-chip"><input type="radio" name="opt-max-concurrent" id="opt-mc-2" value="2" onchange="saveDownloadLimits(2)" style="accent-color:var(--accent, #0F7B6C);cursor:pointer;" /><span><b>2</b></span></label>
              <label class="extw-chip"><input type="radio" name="opt-max-concurrent" id="opt-mc-3" value="3" onchange="saveDownloadLimits(3)" style="accent-color:var(--accent, #0F7B6C);cursor:pointer;" /><span><b>3</b></span></label>
              <label class="extw-chip"><input type="radio" name="opt-max-concurrent" id="opt-mc-4" value="4" onchange="saveDownloadLimits(4)" style="accent-color:var(--accent, #0F7B6C);cursor:pointer;" /><span><b>4</b></span></label>
              <label class="extw-chip"><input type="radio" name="opt-max-concurrent" id="opt-mc-5" value="5" onchange="saveDownloadLimits(5)" style="accent-color:var(--accent, #0F7B6C);cursor:pointer;" /><span><b>5</b></span></label>
            </div>
            <div id="dl-conc-hint" style="font-size:12px;opacity:0.78;margin-top:5px;">S&#305;k&#305;&#351;t&#305;rma i&#351;lemleri her zaman tekli kuyrukta s&#305;rayla &#231;al&#305;&#351;&#305;r.</div>
          </div>
          <div>
            <div id="dl-speed-label" style="font-weight:600;font-size:13.5px;margin-bottom:6px;">Toplam h&#305;z limiti (MB/sn, 0 = s&#305;n&#305;rs&#305;z)</div>
            <div class="row" style="align-items:center;gap:10px;flex-wrap:wrap;">
              <input type="number" id="opt-speed-limit" min="0" max="1000" step="0.5" value="0" style="width:110px;padding:6px 10px;border-radius:8px;border:1px solid rgba(128,128,128,0.35);background:rgba(128,128,128,0.08);color:inherit;font:inherit;" onkeydown="if(event.key==='Enter'){saveDownloadLimits();}" />
              <button type="button" id="dl-limits-save-btn" class="btn btn-sm btn-primary" onclick="saveDownloadLimits()">Kaydet</button>
              <span id="dl-speed-hint" style="font-size:12px;opacity:0.78;">Aktif indirme say&#305;s&#305;na b&#246;l&#252;nerek yeni ba&#351;layan i&#351;lere uygulan&#305;r.</span>
            </div>
          </div>
        </div>
        <div id="dl-limits-status" class="status">0 = s&#305;n&#305;rs&#305;z h&#305;z. Taray&#305;c&#305; eklentisinden gelen indirmeler de ayn&#305; kuyruk ve limitlere uyar.</div>
      </div>
"@) -replace "`r?`n", $unl
$langCloseMatches = [regex]::Matches($ui, '<div id="lang-status"[^>]*>[^<]*</div>\s*</div>')
if ($langCloseMatches.Count -ne 1) { throw "HATA [ui dl-limits-panel]: lang-status kapanisi $($langCloseMatches.Count) kez eslesti." }
$insUiPos = $langCloseMatches[0].Index + $langCloseMatches[0].Length
$ui = $ui.Substring(0, $insUiPos) + "${unl}${unl}" + $panelHtml + $ui.Substring($insUiPos)
Write-Host "  [OK] ui dl-limits-panel HTML"

# 2) applyAppLanguage hook
Replace-Once ([ref]$ui) 'appTrStaticUI\(\);\s*appRefreshTraySummary\(\);' "appTrStaticUI();${unl}  appRefreshTraySummary();${unl}  if (typeof syncDownloadLimitsI18n === 'function') syncDownloadLimitsI18n();" 'ui applyAppLanguage hook' $true

# 3) renderQueue counts: active vs queued separately
$rqPat = 'const activeCount = queueItems\.filter\(\(it\) => it\.status === ''active'' \|\| it\.status === ''queued''\)\.length;\s*const interruptedCount = queueItems\.filter\(\(it\) => it\.status === ''interrupted''\)\.length;\s*const finishedCount = queueItems\.filter\(\(it\) => it\.status === ''done'' \|\| it\.status === ''error'' \|\| it\.status === ''cancelled''\)\.length;\s*const resumeAllBtn = document\.getElementById\(''resume-all-btn''\);\s*const en = appIsEn\(\);\s*if \(countEl\) \{[\s\S]*?\}'
$newRq = (@"
const runningCount = queueItems.filter((it) => it.status === 'active').length;
  const queuedCount = queueItems.filter((it) => it.status === 'queued').length;
  const activeCount = runningCount + queuedCount;
  const interruptedCount = queueItems.filter((it) => it.status === 'interrupted').length;
  const finishedCount = queueItems.filter((it) => it.status === 'done' || it.status === 'error' || it.status === 'cancelled').length;
  const resumeAllBtn = document.getElementById('resume-all-btn');
  const en = appIsEn();
  if (countEl) {
    const parts = [];
    if (runningCount > 0) parts.push(en ? (runningCount + ' active') : (runningCount + ' aktif'));
    if (queuedCount > 0) parts.push(en ? (queuedCount + ' queued') : (queuedCount + ' s\u0131rada'));
    if (interruptedCount > 0) parts.push(en ? (interruptedCount + ' interrupted') : (interruptedCount + ' yar\u0131m'));
    if (activeCount > 0 && finishedCount > 0) parts.push(en ? (finishedCount + ' finished') : (finishedCount + ' biten'));
    if (activeCount > 0) {
      countEl.textContent = (en ? 'Queue: ' : 'Kuyruk: ') + parts.join(' \u00b7 ');
    } else {
      const intPart = interruptedCount > 0 ? (en ? (' \u00b7 ' + interruptedCount + ' interrupted') : (' \u00b7 ' + interruptedCount + ' yar\u0131m')) : '';
      countEl.textContent = (en ? 'Queue: ' : 'Kuyruk: ') + queueItems.length + intPart;
    }
  }
"@) -replace "`r?`n", $unl
Replace-Once ([ref]$ui) $rqPat $newRq 'ui renderQueue active/queued counts' $true

# 4) loadAppSettings hook
Replace-Once ([ref]$ui) "syncButtonStyleUI((cfg && cfg.button_style) || 'classic');" "syncButtonStyleUI((cfg && cfg.button_style) || 'classic');${unl}    if (typeof syncDownloadLimitsUI === 'function') syncDownloadLimitsUI(cfg && cfg.max_concurrent != null ? cfg.max_concurrent : 1, cfg && cfg.speed_limit_mbps != null ? cfg.speed_limit_mbps : 0);" 'ui loadAppSettings hook'

# 5) JS functions for download limits
$dlJs = (@"
window.__dlMaxConc = 1;
window.__dlSpeedMbps = 0;

function formatDownloadLimitsSummary(mc, sl, en, savedPrefix) {
  const pref = savedPrefix ? (en ? 'Saved: ' : 'Kaydedildi: ') : '';
  const concTxt = en
    ? ('up to ' + mc + ' concurrent')
    : ('en fazla ' + mc + ' e\u015fzamanl\u0131');
  if (sl > 0) {
    const perJob = Math.round((sl / Math.max(1, mc)) * 100) / 100;
    const shareTxt = mc > 1
      ? (en ? (' (~' + perJob + ' MB/s each at full load)') : (' (tam y\u00fckte ~' + perJob + ' MB/sn / indirme)'))
      : '';
    return pref + concTxt + ', ' + (en ? 'total ' : 'toplam ') + sl + ' MB/s' + (en ? '' : 'n') + shareTxt + '.';
  }
  return pref + concTxt + ', ' + (en ? 'unlimited speed.' : 's\u0131n\u0131rs\u0131z h\u0131z.');
}

function syncDownloadLimitsI18n() {
  const en = typeof appIsEn === 'function' && appIsEn();
  const setTxt = (id, txt) => { const el = document.getElementById(id); if (el) el.textContent = txt; };
  setTxt('dl-limits-title', en ? 'Download Limits' : '\u0130ndirme Limitleri');
  setTxt('dl-conc-label', en ? 'Concurrent downloads (1\u20135)' : 'E\u015fzamanl\u0131 indirme say\u0131s\u0131 (1\u20135)');
  setTxt('dl-conc-hint', en ? 'Compression always runs sequentially in a single queue.' : 'S\u0131k\u0131\u015ft\u0131rma i\u015flemleri her zaman tekli kuyrukta s\u0131rayla \u00e7al\u0131\u015f\u0131r.');
  setTxt('dl-speed-label', en ? 'Total speed limit (MB/s, 0 = unlimited)' : 'Toplam h\u0131z limiti (MB/sn, 0 = s\u0131n\u0131rs\u0131z)');
  setTxt('dl-limits-save-btn', en ? 'Save' : 'Kaydet');
  setTxt('dl-speed-hint', en ? 'Divided across active downloads when each new job starts.' : 'Aktif indirme say\u0131s\u0131na b\u00f6l\u00fcnerek yeni ba\u015flayan i\u015flere uygulan\u0131r.');
  const st = document.getElementById('dl-limits-status');
  if (st && !st.classList.contains('err')) {
    st.textContent = formatDownloadLimitsSummary(window.__dlMaxConc || 1, window.__dlSpeedMbps || 0, en, false)
      + (en ? ' Browser extension downloads share the same queue and limits.' : ' Taray\u0131c\u0131 eklentisinden gelen indirmeler de ayn\u0131 kuyruk ve limitlere uyar.');
  }
}

function syncDownloadLimitsUI(maxConc, speedMbps) {
  const mc = Math.min(5, Math.max(1, Math.round(Number(maxConc) || 1)));
  const rawSl = Number(speedMbps);
  const sl = Number.isFinite(rawSl) && rawSl > 0 ? Math.min(1000, Math.round(rawSl * 10) / 10) : 0;
  window.__dlMaxConc = mc;
  window.__dlSpeedMbps = sl;
  const radio = document.getElementById('opt-mc-' + mc);
  if (radio) radio.checked = true;
  const spEl = document.getElementById('opt-speed-limit');
  if (spEl) spEl.value = String(sl);
  syncDownloadLimitsI18n();
}

async function saveDownloadLimits(overrideConc) {
  const en = typeof appIsEn === 'function' && appIsEn();
  const st = document.getElementById('dl-limits-status');
  const btn = document.getElementById('dl-limits-save-btn');
  const checked = document.querySelector('input[name="opt-max-concurrent"]:checked');
  const mc = Math.min(5, Math.max(1, Math.round(Number(overrideConc != null ? overrideConc : (checked ? checked.value : 1)) || 1)));
  const spEl = document.getElementById('opt-speed-limit');
  const rawText = spEl ? String(spEl.value || '').trim().replace(',', '.') : '0';
  const parsed = rawText === '' ? 0 : Number(rawText);
  if (!Number.isFinite(parsed) || parsed < 0) {
    if (st) {
      st.className = 'status err';
      st.textContent = en ? 'Enter a valid speed limit (0 or higher).' : 'Ge\u00e7erli bir h\u0131z limiti gir (0 veya daha b\u00fcy\u00fck).';
    }
    return;
  }
  const sl = Math.min(1000, Math.round(parsed * 10) / 10);
  if (btn) btn.disabled = true;
  try {
    const u = await callTauri('set_download_limits', { maxConcurrent: mc, speedLimitMbps: sl });
    const savedMc = u && u.max_concurrent != null ? u.max_concurrent : mc;
    const savedSl = u && u.speed_limit_mbps != null ? u.speed_limit_mbps : sl;
    syncDownloadLimitsUI(savedMc, savedSl);
    if (st) {
      st.className = 'status ok';
      st.textContent = formatDownloadLimitsSummary(savedMc, savedSl, en, true);
    }
  } catch (e) {
    syncDownloadLimitsUI(window.__dlMaxConc || 1, window.__dlSpeedMbps || 0);
    if (st) {
      st.className = 'status err';
      st.textContent = (en ? 'Could not save limits: ' : 'Limitler kaydedilemedi: ') + String(e);
    }
  }
  if (btn) btn.disabled = false;
}

async function saveCloseToTray() {
"@) -replace "`r?`n", $unl
Replace-Once ([ref]$ui) 'async function saveCloseToTray() {' $dlJs 'ui download limits JS'

# Write both atomically after all checks passed
Write-Utf8 $mainPath $main
Write-Utf8 $uiPath   $ui
Write-Host "`nTAMAMLANDI: 2. ozellik basariyla uygulandi!" -ForegroundColor Green
