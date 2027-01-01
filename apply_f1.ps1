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

$mainPath = 'C:\video_indirici_desktop\src\main.rs'
$uiPath   = 'C:\video_indirici_desktop\ui\index.html'

if (!(Test-Path "$mainPath.bak_f1") -or !(Test-Path "$uiPath.bak_f1")) {
  throw "HATA: .bak_f1 yedek dosyalari bulunamadi! Islem durduruldu."
}
$bakMainCheck = Read-Utf8 "$mainPath.bak_f1"
if ($bakMainCheck.Contains("load_from_disk")) {
  throw "HATA: .bak_f1 zaten yamalanmis gorunuyor, manuel kontrol gerekli."
}

Copy-Item "$mainPath.bak_f1" $mainPath -Force
Copy-Item "$uiPath.bak_f1"   $uiPath   -Force
Write-Host "Temiz .bak_f1 yedekleri geri yuklendi." -ForegroundColor Cyan

$main = Read-Utf8 $mainPath
$ui   = Read-Utf8 $uiPath
$mnl  = if ($main.Contains("`r`n")) { "`r`n" } else { "`n" }
$unl  = if ($ui.Contains("`r`n"))   { "`r`n" } else { "`n" }

# ==================== SRC\MAIN.RS ====================
Write-Host "=== src\main.rs yamalaniyor ==="

Replace-Once ([ref]$main) "#[derive(Serialize, Clone)]${mnl}struct QueueItem {" "#[derive(Serialize, Deserialize, Clone)]${mnl}struct QueueItem {" 'QueueItem derive'

Replace-Once ([ref]$main) "#[derive(Clone)]${mnl}struct DownloadOptions {" "#[derive(Serialize, Deserialize, Clone, Default)]${mnl}#[serde(default)]${mnl}struct DownloadOptions {" 'DownloadOptions derive'

$qiPat = 'struct QueueInner \{\s*items: Vec<QueueItem>,\s*pending: VecDeque<u64>,\s*jobs: HashMap<u64, DownloadOptions>,\s*waiters: HashMap<u64, SyncSender<Result<String, String>>>,\s*active_id: Option<u64>,\s*active_pid: Option<u32>,\s*cancel_requested_id: Option<u64>,\s*history_opts: HashMap<u64, DownloadOptions>,\s*paused: bool,\s*paused_pids: Vec<u32>,\s*next_id: u64,\s*\}\s*impl QueueInner \{\s*fn new\(\) -> Self \{\s*Self \{\s*items: Vec::new\(\),\s*pending: VecDeque::new\(\),\s*jobs: HashMap::new\(\),\s*waiters: HashMap::new\(\),\s*active_id: None,\s*active_pid: None,\s*cancel_requested_id: None,\s*history_opts: HashMap::new\(\),\s*paused: false,\s*paused_pids: Vec::new\(\),\s*next_id: 1,\s*\}\s*\}\s*\}'

$newQueueInner = @"
struct QueueInner {
    items: Vec<QueueItem>,
    pending: VecDeque<u64>,
    jobs: HashMap<u64, DownloadOptions>,
    waiters: HashMap<u64, SyncSender<Result<String, String>>>,
    active_id: Option<u64>,
    active_pid: Option<u32>,
    cancel_requested_id: Option<u64>,
    history_opts: HashMap<u64, DownloadOptions>,
    resume_video_paths: HashMap<u64, String>,
    resume_ids: std::collections::HashSet<u64>,
    active_is_resume: bool,
    shutting_down: bool,
    save_rev: u64,
    paused: bool,
    paused_pids: Vec<u32>,
    next_id: u64,
}

#[derive(Serialize, Deserialize, Clone)]
struct PersistedQueueOpt {
    id: u64,
    opts: DownloadOptions,
    #[serde(default)]
    resume_video_path: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct PersistedQueueData {
    next_id: u64,
    items: Vec<QueueItem>,
    opts: Vec<PersistedQueueOpt>,
}

static QUEUE_IO_LOCK: std::sync::OnceLock<Mutex<()>> = std::sync::OnceLock::new();
static QUEUE_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
static QUEUE_LAST_SAVED_REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn queue_file_path() -> PathBuf {
    app_data_dir().join("queue.json")
}

fn queue_backup_path() -> PathBuf {
    app_data_dir().join("queue.json.bak")
}

fn save_queue_atomic(data: &PersistedQueueData) -> Result<(), String> {
    use std::io::Write;
    let dir = app_data_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Kuyruk klas\u{00F6}r\u{00FC} olu\u{015F}turulamad\u{0131}: {}", e))?;
    let target = queue_file_path();
    let bak = queue_backup_path();
    let seq = QUEUE_TMP_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = dir.join(format!("queue.json.tmp.{}.{}", std::process::id(), seq));

    let bytes = serde_json::to_vec_pretty(data)
        .map_err(|e| format!("Kuyruk JSON olu\u{015F}turulamad\u{0131}: {}", e))?;

    {
        let mut f = fs::File::create(&tmp)
            .map_err(|e| format!("Ge\u{00E7}ici kuyruk dosyas\u{0131} olu\u{015F}turulamad\u{0131}: {}", e))?;
        if let Err(e) = f.write_all(&bytes) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("Ge\u{00E7}ici kuyruk dosyas\u{0131}na yaz\u{0131}lamad\u{0131}: {}", e));
        }
        if let Err(e) = f.sync_all() {
            let _ = fs::remove_file(&tmp);
            return Err(format!("Ge\u{00E7}ici kuyruk dosyas\u{0131} diske yaz\u{0131}lamad\u{0131}: {}", e));
        }
    }

    if let Ok(existing) = fs::read(&target) {
        if serde_json::from_slice::<PersistedQueueData>(&existing).is_ok() {
            let _ = fs::copy(&target, &bak);
        }
    }

    if let Err(e) = fs::rename(&tmp, &target) {
        let _ = fs::remove_file(&target);
        if let Err(e2) = fs::rename(&tmp, &target) {
            let _ = fs::remove_file(&tmp);
            if !target.is_file() && bak.is_file() {
                let _ = fs::copy(&bak, &target);
            }
            return Err(format!("Kuyruk dosyas\u{0131} g\u{00FC}ncellenemedi: {} / {}", e, e2));
        }
    }
    Ok(())
}

fn persist_queue_sync(rev: u64, data: &PersistedQueueData) {
    let lock = QUEUE_IO_LOCK.get_or_init(|| Mutex::new(()));
    let Ok(_guard) = lock.lock() else {
        return;
    };
    if rev <= QUEUE_LAST_SAVED_REV.load(Ordering::SeqCst) {
        return;
    }
    match save_queue_atomic(data) {
        Ok(()) => {
            QUEUE_LAST_SAVED_REV.store(rev, Ordering::SeqCst);
        }
        Err(e) => {
            append_log("WARN", &format!("Kuyruk diske kaydedilemedi: {}", e));
        }
    }
}

fn persist_queue_from_state(queue: &SharedQueue) {
    let snap = queue.inner.lock().ok().map(|mut q| q.to_persisted_snapshot());
    if let Some((rev, data)) = snap {
        persist_queue_sync(rev, &data);
    }
}

fn is_shutting_down(queue: &SharedQueue) -> bool {
    queue
        .inner
        .lock()
        .map(|g| g.shutting_down)
        .unwrap_or(false)
}

fn is_job_resume(queue: &SharedQueue, job_id: u64) -> bool {
    queue
        .inner
        .lock()
        .map(|g| g.active_id == Some(job_id) && g.active_is_resume)
        .unwrap_or(false)
}

fn set_resume_video_path(queue: &SharedQueue, job_id: u64, path: &Path) {
    let p_str = path.to_string_lossy().to_string();
    let persist = if let Ok(mut q) = queue.inner.lock() {
        if q.shutting_down {
            None
        } else if q.resume_video_paths.get(&job_id).map(|s| s.as_str()) == Some(p_str.as_str()) {
            None
        } else {
            q.resume_video_paths.insert(job_id, p_str);
            Some(q.to_persisted_snapshot())
        }
    } else {
        None
    };
    if let Some((rev, data)) = persist {
        persist_queue_sync(rev, &data);
    }
}

fn run_resume_compress_only(
    app: &AppHandle,
    bridge: &SharedBridgeStatus,
    queue: &SharedQueue,
    job_id: u64,
    input_path: &Path,
    opts: &DownloadOptions,
) -> Result<String, String> {
    if is_shutting_down(queue) {
        return Err("Uygulama kapat\u{0131}l\u{0131}yor.".to_string());
    }
    if is_job_cancelled(queue, job_id) {
        return Err("\u{0130}ptal edildi.".to_string());
    }
    append_log(
        "INFO",
        &format!(
            "[{}] (#{}) Yar\u{0131}m kalan s\u{0131}k\u{0131}\u{015F}t\u{0131}rma ba\u{015F}tan ba\u{015F}lat\u{0131}l\u{0131}yor: {}",
            opts.source,
            job_id,
            input_path.display()
        ),
    );
    update_job_progress(
        app,
        bridge,
        queue,
        job_id,
        "S\u{0131}k\u{0131}\u{015F}t\u{0131}rma ba\u{015F}tan ba\u{015F}lat\u{0131}l\u{0131}yor...",
        0.0,
        "-",
        "-",
        true,
    );
    let (final_path, cmp_msg) = compress_video_after_download(
        app,
        bridge,
        queue,
        job_id,
        input_path,
        &opts.compress_preset,
        opts.compress_target_mb,
        &opts.compress_codec,
    )?;
    if is_shutting_down(queue) {
        return Err("Uygulama kapat\u{0131}l\u{0131}yor.".to_string());
    }
    record_download_history(&final_path, "video", &opts.title, &opts.url, &opts.source);
    let ok_msg = format!("{} | {}", cmp_msg, final_path.display());
    append_log(
        "INFO",
        &format!(
            "[{}] (#{}) S\u{0131}k\u{0131}\u{015F}t\u{0131}rma tamamland\u{0131}: {}",
            opts.source,
            job_id,
            final_path.display()
        ),
    );
    emit_progress(app, "download", "Tamamland\u{0131}!", 100.0, "-", "0s");
    Ok(ok_msg)
}

fn shutdown_queue_and_processes(app: &AppHandle) {
    let Some(queue_state) = app.try_state::<SharedQueue>() else {
        return;
    };
    let queue = queue_state.inner();
    let (pids_to_kill, persist_data) = {
        let mut q = match queue.inner.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if q.shutting_down {
            return;
        }
        q.shutting_down = true;
        for it in q.items.iter_mut() {
            if matches!(it.status.as_str(), "active" | "queued") {
                it.status = "interrupted".to_string();
                it.stage = "Yar\u{0131}m kald\u{0131}".to_string();
                it.speed = "-".to_string();
                it.eta = "-".to_string();
                it.error.clear();
            }
        }
        q.pending.clear();
        q.jobs.clear();
        let mut pids = std::mem::take(&mut q.paused_pids);
        if let Some(apid) = q.active_pid.take() {
            if apid > 0 && !pids.contains(&apid) {
                pids.push(apid);
            }
        }
        let snap = q.to_persisted_snapshot();
        (pids, snap)
    };
    queue.cvar.notify_all();
    persist_queue_sync(persist_data.0, &persist_data.1);
    resume_process_pids(&pids_to_kill);
    for pid in pids_to_kill {
        if pid > 0 {
            resume_process_tree(pid);
            kill_process_tree(pid);
        }
    }
    get_compress_cancel().cancel();
    append_log(
        "INFO",
        "Uygulama kapan\u{0131}\u{015F}\u{0131}: aktif s\u{00FC}re\u{00E7}ler sonland\u{0131}r\u{0131}ld\u{0131} ve kuyruk diske kaydedildi.",
    );
}

impl QueueInner {
    fn new() -> Self {
        Self {
            items: Vec::new(),
            pending: VecDeque::new(),
            jobs: HashMap::new(),
            waiters: HashMap::new(),
            active_id: None,
            active_pid: None,
            cancel_requested_id: None,
            history_opts: HashMap::new(),
            resume_video_paths: HashMap::new(),
            resume_ids: std::collections::HashSet::new(),
            active_is_resume: false,
            shutting_down: false,
            save_rev: 0,
            paused: false,
            paused_pids: Vec::new(),
            next_id: 1,
        }
    }

    fn to_persisted_snapshot(&mut self) -> (u64, PersistedQueueData) {
        self.save_rev = self.save_rev.saturating_add(1);
        let mut opts_list = Vec::with_capacity(self.history_opts.len());
        for (&id, opts) in &self.history_opts {
            if self.items.iter().any(|it| it.id == id) {
                opts_list.push(PersistedQueueOpt {
                    id,
                    opts: opts.clone(),
                    resume_video_path: self.resume_video_paths.get(&id).cloned(),
                });
            }
        }
        (
            self.save_rev,
            PersistedQueueData {
                next_id: self.next_id,
                items: self.items.clone(),
                opts: opts_list,
            },
        )
    }

    fn load_from_disk() -> Self {
        let mut q = Self::new();
        let candidates = [queue_file_path(), queue_backup_path()];
        let mut loaded: Option<PersistedQueueData> = None;
        for p in &candidates {
            if let Ok(bytes) = fs::read(p) {
                if let Ok(parsed) = serde_json::from_slice::<PersistedQueueData>(&bytes) {
                    loaded = Some(parsed);
                    break;
                }
            }
        }
        let Some(data) = loaded else {
            return q;
        };

        let mut max_id = 0u64;
        let mut converted = 0usize;
        for mut it in data.items {
            if it.id > max_id {
                max_id = it.id;
            }
            if matches!(it.status.as_str(), "active" | "queued") {
                it.status = "interrupted".to_string();
                it.stage = "Yar\u{0131}m kald\u{0131}".to_string();
                it.speed = "-".to_string();
                it.eta = "-".to_string();
                it.error.clear();
                converted += 1;
            }
            q.items.push(it);
        }
        for entry in data.opts {
            if entry.id > max_id {
                max_id = entry.id;
            }
            q.history_opts.insert(entry.id, entry.opts);
            if let Some(vp) = entry.resume_video_path {
                if !vp.trim().is_empty() {
                    q.resume_video_paths.insert(entry.id, vp);
                }
            }
        }
        q.next_id = data.next_id.max(max_id.saturating_add(1)).max(1);
        if converted > 0 {
            let (rev, snap) = q.to_persisted_snapshot();
            persist_queue_sync(rev, &snap);
            append_log(
                "INFO",
                &format!(
                    "{} yar\u{0131}m kalan indirme kuyruktan y\u{00FC}klendi.",
                    converted
                ),
            );
        }
        q
    }
}
"@ -replace "`r?`n", $mnl

Replace-Once ([ref]$main) $qiPat $newQueueInner 'QueueInner + persistence helpers' $true

# quit_app
Replace-Once ([ref]$main) 'fn quit_app\(app: AppHandle, exit_flag: State<''_, SharedExitFlag>\) \{\s*exit_flag\.store\(true, Ordering::SeqCst\);\s*app\.exit\(0\);\s*\}' @"
fn quit_app(app: AppHandle, exit_flag: State<'_, SharedExitFlag>) {
    shutdown_queue_and_processes(&app);
    exit_flag.store(true, Ordering::SeqCst);
    app.exit(0);
}
"@.Replace("`r`n", "`n").Replace("`n", $mnl) 'quit_app' $true

# set_active_pid
Replace-Once ([ref]$main) "let c = g.cancel_requested_id == Some(job_id);" "let c = g.cancel_requested_id == Some(job_id) || g.shutting_down;" 'set_active_pid shutting_down check'

# compress_video_after_download
Replace-Once ([ref]$main) 'let preset_norm = normalize_compress_preset\(Some\(preset\)\);\s*let codec_norm = normalize_compress_codec\(Some\(codec\)\);' @"
if is_shutting_down(queue) {
        return Err("Uygulama kapat\u{0131}l\u{0131}yor.".to_string());
    }
    set_resume_video_path(queue, job_id, input_path);
    get_compress_cancel().reset();

    let preset_norm = normalize_compress_preset(Some(preset));
    let codec_norm = normalize_compress_codec(Some(codec));
"@.Replace("`r`n", "`n").Replace("`n", $mnl) 'compress_video_after_download record path' $true

# music temp filename & resume flags & keep raw file on shutdown
Replace-Once ([ref]$main) 'let raw_prefix = format!("bdv_music_raw_{}_{}", ts, job_id);' 'let raw_prefix = format!("bdv_music_raw_{}_", job_id);' 'music raw_prefix stable'

Replace-Once ([ref]$main) @"
    ycmd.args([
        "--newline",
        "--progress",
        "--no-playlist",
        "--no-warnings",
        "--concurrent-fragments",
        "4",
"@.Replace("`r`n", "`n").Replace("`n", $mnl) @"
    if is_job_resume(queue, job_id) {
        ycmd.args(["--continue", "--part"]);
    } else {
        ycmd.arg("--part");
    }
    ycmd.args([
        "--newline",
        "--progress",
        "--no-playlist",
        "--no-warnings",
        "--concurrent-fragments",
        "4",
"@.Replace("`r`n", "`n").Replace("`n", $mnl) 'music yt-dlp continue'

Replace-Once ([ref]$main) @"
    if !status.success() || raw_file_opt.is_none() {
        if let Some(rf) = raw_file_opt {
            let _ = fs::remove_file(rf);
        }
"@.Replace("`r`n", "`n").Replace("`n", $mnl) @"
    if !status.success() || raw_file_opt.is_none() {
        if !is_shutting_down(queue) {
            if let Some(rf) = raw_file_opt {
                let _ = fs::remove_file(rf);
            }
        }
"@.Replace("`r`n", "`n").Replace("`n", $mnl) 'music keep raw on shutdown'

# gif temp filename stable & keep on shutdown
Replace-Once ([ref]$main) 'let temp_gif_src = std::env::temp_dir().join(format!("bdv_gif_src_{}_{}.mp4", ts, job_id));' 'let temp_gif_src = std::env::temp_dir().join(format!("bdv_gif_src_{}.mp4", job_id));' 'gif temp stable'

Replace-Once ([ref]$main) @"
    cmd.args([
        "--newline",
        "--progress",
        "--no-playlist",
        "--force-overwrites",
        "--concurrent-fragments",
        "8",
    ]);
"@.Replace("`r`n", "`n").Replace("`n", $mnl) @"
    cmd.args([
        "--newline",
        "--progress",
        "--no-playlist",
        "--concurrent-fragments",
        "8",
    ]);
    if is_job_resume(queue, job_id) {
        cmd.args(["--continue", "--part"]);
    } else {
        cmd.args(["--force-overwrites", "--part"]);
    }
"@.Replace("`r`n", "`n").Replace("`n", $mnl) 'yt-dlp continue/part flag'

Replace-Once ([ref]$main) @"
            let ff_res = run_ffmpeg_cancellable(ff_cmd, queue, job_id);
            let _ = fs::remove_file(&temp_gif_src);
"@.Replace("`r`n", "`n").Replace("`n", $mnl) @"
            let ff_res = run_ffmpeg_cancellable(ff_cmd, queue, job_id);
            if !is_shutting_down(queue) {
                let _ = fs::remove_file(&temp_gif_src);
            }
"@.Replace("`r`n", "`n").Replace("`n", $mnl) 'gif keep temp on shutdown'

# enqueue_job: reject during shutdown & persist
$enqStartPat = 'let \(item, snapshot, queue_len, rx_opt\) = \{\s*let mut q = queue\s*\.inner\s*\.lock\(\)\s*\.map_err\([^;]+;\s*let id = q\.next_id;'
$enqStartMatch = [regex]::Matches($main, $enqStartPat)
if ($enqStartMatch.Count -ne 1) { throw "HATA [enqueue_job shutting_down guard]: Regex $($enqStartMatch.Count) kez eslesti (1 olmali)." }
$enqRep = $enqStartMatch[0].Value -replace 'let id = q\.next_id;', "if q.shutting_down {${mnl}            return Err(""Uygulama kapat\u{0131}l\u{0131}yor."".to_string());${mnl}        }${mnl}        let id = q.next_id;"
$main = $main.Substring(0, $enqStartMatch[0].Index) + $enqRep + $main.Substring($enqStartMatch[0].Index + $enqStartMatch[0].Length)
Write-Host "  [OK] enqueue_job shutting_down guard"

Replace-Once ([ref]$main) "    emit_queue_snapshot(app, &snapshot);${mnl}    queue.cvar.notify_one();" "    persist_queue_from_state(queue);${mnl}    emit_queue_snapshot(app, &snapshot);${mnl}    queue.cvar.notify_one();" 'enqueue_job persist'

# start_queue_worker
$workerHeadPat = 'while q\.pending\.is_empty\(\) \|\| q\.paused \{\s*q = match queue\.cvar\.wait\(q\) \{\s*Ok\(g\) => g,\s*Err\(_\) => return,\s*\};\s*\}\s*let Some\(id\) = q\.pending\.pop_front\(\) else \{\s*continue;\s*\};\s*let Some\(opts\) = q\.jobs\.remove\(&id\) else \{\s*continue;\s*\};\s*let still_queued = q\s*\.items\s*\.iter\(\)\s*\.any\(\|it\| it\.id == id && it\.status == "queued"\);\s*if !still_queued \{\s*continue;\s*\}\s*if let Some\(it\) = q\.items\.iter_mut\(\)\.find\(\|it\| it\.id == id\) \{\s*it\.status = "active"\.to_string\(\);\s*it\.stage = "[^"]*"\.to_string\(\);\s*it\.percent = 0\.0;\s*it\.speed = "-"\.to_string\(\);\s*it\.eta = "-"\.to_string\(\);\s*it\.error\.clear\(\);\s*it\.message\.clear\(\);\s*\}\s*q\.active_id = Some\(id\);\s*q\.active_pid = None;\s*q\.paused_pids\.clear\(\);\s*q\.cancel_requested_id = None;\s*let waiter = q\.waiters\.remove\(&id\);\s*let q_len = q\.pending\.len\(\);\s*let snap = q\.items\.clone\(\);\s*\(id, opts, waiter, snap, q_len\)'
$newWorkerHead = @"
while !q.shutting_down && (q.pending.is_empty() || q.paused) {
                q = match queue.cvar.wait(q) {
                    Ok(g) => g,
                    Err(_) => return,
                };
            }
            if q.shutting_down {
                return;
            }
            let Some(id) = q.pending.pop_front() else {
                continue;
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
            q.active_id = Some(id);
            q.active_pid = None;
            q.active_is_resume = is_resume;
            q.paused_pids.clear();
            q.cancel_requested_id = None;
            let waiter = q.waiters.remove(&id);
            let q_len = q.pending.len();
            let snap = q.items.clone();
            let persist_start = q.to_persisted_snapshot();
            (id, opts, waiter, snap, q_len, resume_cmp_path, persist_start)
"@ -replace "`r?`n", $mnl

Replace-Once ([ref]$main) $workerHeadPat $newWorkerHead 'start_queue_worker head' $true

Replace-Once ([ref]$main) "let (job_id, opts, waiter, snap_start, q_len_start) = {" "let (job_id, opts, waiter, snap_start, q_len_start, resume_cmp_path, persist_start) = {" 'start_queue_worker tuple'

Replace-Once ([ref]$main) "        emit_queue_snapshot(&app, &snap_start);${mnl}${mnl}        let result = run_download_local(&app, &bridge, &queue, job_id, &opts);" @"
        persist_queue_sync(persist_start.0, &persist_start.1);
        emit_queue_snapshot(&app, &snap_start);

        let result = if let Some(ref cmp_p) = resume_cmp_path {
            run_resume_compress_only(&app, &bridge, &queue, job_id, Path::new(cmp_p), &opts)
        } else {
            run_download_local(&app, &bridge, &queue, job_id, &opts)
        };
"@.Replace("`r`n", "`n").Replace("`n", $mnl) 'start_queue_worker run dispatch'

Replace-Once ([ref]$main) @"
            let was_cancelled = q.cancel_requested_id == Some(job_id);
            q.active_id = None;
            q.active_pid = None;
            q.paused_pids.clear();
            q.cancel_requested_id = None;
"@.Replace("`r`n", "`n").Replace("`n", $mnl) @"
            let was_cancelled = q.cancel_requested_id == Some(job_id);
            q.active_id = None;
            q.active_pid = None;
            q.active_is_resume = false;
            q.paused_pids.clear();
            q.cancel_requested_id = None;
            if q.shutting_down {
                if let Some(tx) = waiter {
                    let _ = tx.send(Err("Uygulama kapat\u{0131}ld\u{0131}.".to_string()));
                }
                return;
            }
            q.resume_video_paths.remove(&job_id);
            q.resume_ids.remove(&job_id);
"@.Replace("`r`n", "`n").Replace("`n", $mnl) 'start_queue_worker end shutdown guard'

Replace-Once ([ref]$main) @"
                for pid in pruned_ids {
                    q.history_opts.remove(&pid);
                }
"@.Replace("`r`n", "`n").Replace("`n", $mnl) @"
                for pid in pruned_ids {
                    q.history_opts.remove(&pid);
                    q.resume_video_paths.remove(&pid);
                    q.resume_ids.remove(&pid);
                }
"@.Replace("`r`n", "`n").Replace("`n", $mnl) 'start_queue_worker prune resume maps'

Replace-Once ([ref]$main) "        emit_queue_snapshot(&app, &snap_end);${mnl}        if let Some(tx) = waiter {" "        persist_queue_from_state(&queue);${mnl}        emit_queue_snapshot(&app, &snap_end);${mnl}        if let Some(tx) = waiter {" 'start_queue_worker end persist'

# cancel_queue_item
Replace-Once ([ref]$main) @"
            q.pending.retain(|&x| x != id);
            q.jobs.remove(&id);
            let waiter = q.waiters.remove(&id);
"@.Replace("`r`n", "`n").Replace("`n", $mnl) @"
            q.pending.retain(|&x| x != id);
            q.jobs.remove(&id);
            q.resume_video_paths.remove(&id);
            q.resume_ids.remove(&id);
            let waiter = q.waiters.remove(&id);
"@.Replace("`r`n", "`n").Replace("`n", $mnl) 'cancel_queue_item clear resume'

Replace-Once ([ref]$main) "    if let Some(items) = snap {${mnl}        emit_queue_snapshot(&app, &items);${mnl}    }${mnl}${mnl}    match action {" "    if let Some(items) = snap {${mnl}        persist_queue_from_state(queue.inner());${mnl}        emit_queue_snapshot(&app, &items);${mnl}    }${mnl}${mnl}    match action {" 'cancel_queue_item persist'

# remove_queue_item
Replace-Once ([ref]$main) @"
        q.pending.retain(|&x| x != id);
        q.jobs.remove(&id);
        q.history_opts.remove(&id);
        q.items.retain(|it| it.id != id);
        q.items.clone()
    };
    emit_queue_snapshot(&app, &snap);
    Ok(())
"@.Replace("`r`n", "`n").Replace("`n", $mnl) @"
        q.pending.retain(|&x| x != id);
        q.jobs.remove(&id);
        q.history_opts.remove(&id);
        q.resume_video_paths.remove(&id);
        q.resume_ids.remove(&id);
        q.items.retain(|it| it.id != id);
        q.items.clone()
    };
    persist_queue_from_state(queue.inner());
    emit_queue_snapshot(&app, &snap);
    Ok(())
"@.Replace("`r`n", "`n").Replace("`n", $mnl) 'remove_queue_item persist'

# clear_finished_queue (regex anchored, CRLF/LF safe)
$cfqPat = '(fn clear_finished_queue\(app: AppHandle, queue: State<''_, SharedQueue>\) \{[\s\S]{1,900}?if let Some\(items\) = snap \{\s*)(emit_queue_snapshot\(&app, &items\);)(\s*\}\s*\})'
$cfqMatches = [regex]::Matches($main, $cfqPat)
if ($cfqMatches.Count -ne 1) { throw "HATA [clear_finished_queue persist]: Regex $($cfqMatches.Count) kez eslesti (1 olmali)." }
$main = [regex]::Replace($main, $cfqPat, {
  param($m)
  $m.Groups[1].Value + "persist_queue_from_state(queue.inner());${mnl}        " + $m.Groups[2].Value + $m.Groups[3].Value
}, 1)
Write-Host "  [OK] clear_finished_queue persist"

# toggle_queue_pause
Replace-Once ([ref]$main) "    emit_queue_snapshot(&app, &snap);${mnl}    let _ = app.emit(""queue-paused""" "    persist_queue_from_state(queue.inner());${mnl}    emit_queue_snapshot(&app, &snap);${mnl}    let _ = app.emit(""queue-paused""" 'toggle_queue_pause persist'

# retry_queue_item + new commands resume_queue_item & resume_all_interrupted
Replace-Once ([ref]$main) 'matches!(it.status.as_str(), "error" | "cancelled")' 'matches!(it.status.as_str(), "error" | "cancelled" | "interrupted")' 'retry_queue_item allow interrupted'

Replace-Once ([ref]$main) @"
        q.items.retain(|it| it.id != id);
        q.history_opts.remove(&id);
        Some(q.items.clone())
    } else {
        None
    };
    if let Some(items) = snap {
        emit_queue_snapshot(&app, &items);
    }
    Ok(item)
}
"@.Replace("`r`n", "`n").Replace("`n", $mnl) @"
        q.items.retain(|it| it.id != id);
        q.history_opts.remove(&id);
        q.resume_video_paths.remove(&id);
        q.resume_ids.remove(&id);
        Some(q.items.clone())
    } else {
        None
    };
    if let Some(items) = snap {
        persist_queue_from_state(queue.inner());
        emit_queue_snapshot(&app, &items);
    }
    Ok(item)
}

#[tauri::command]
fn resume_queue_item(
    app: AppHandle,
    queue: State<'_, SharedQueue>,
    bridge: State<'_, SharedBridgeStatus>,
    id: u64,
) -> Result<QueueItem, String> {
    let (item, snap, q_len, persist) = {
        let mut q = queue
            .inner
            .lock()
            .map_err(|_| "Kuyruk kilidi al\u{0131}namad\u{0131}.".to_string())?;
        if q.shutting_down {
            return Err("Uygulama kapat\u{0131}l\u{0131}yor.".to_string());
        }
        let ok = q
            .items
            .iter()
            .any(|it| it.id == id && it.status == "interrupted");
        if !ok {
            return Err("Yaln\u{0131}zca yar\u{0131}m kalan indirmeler s\u{00FC}rd\u{00FC}r\u{00FC}lebilir.".to_string());
        }
        let opts = q
            .history_opts
            .get(&id)
            .cloned()
            .ok_or_else(|| "Orijinal ayarlar bulunamad\u{0131}; linki yeniden ekle.".to_string())?;
        if let Some(vp) = q.resume_video_paths.get(&id) {
            if !Path::new(vp).is_file() {
                q.resume_video_paths.remove(&id);
            }
        }
        let ret_item = {
            let it = q
                .items
                .iter_mut()
                .find(|it| it.id == id)
                .ok_or_else(|| "Yar\u{0131}m kalan indirme bulunamad\u{0131}.".to_string())?;
            it.status = "queued".to_string();
            it.stage = "S\u{0131}rada".to_string();
            it.speed = "-".to_string();
            it.eta = "-".to_string();
            it.error.clear();
            it.clone()
        };
        if !q.pending.contains(&id) {
            q.pending.push_back(id);
        }
        q.jobs.insert(id, opts);
        q.resume_ids.insert(id);
        let q_len = q.pending.len();
        let snap = q.items.clone();
        let persist = q.to_persisted_snapshot();
        (ret_item, snap, q_len, persist)
    };
    if let Ok(mut b) = bridge.lock() {
        b.queue_len = q_len;
    }
    persist_queue_sync(persist.0, &persist.1);
    emit_queue_snapshot(&app, &snap);
    queue.cvar.notify_one();
    Ok(item)
}

#[tauri::command]
fn resume_all_interrupted(
    app: AppHandle,
    queue: State<'_, SharedQueue>,
    bridge: State<'_, SharedBridgeStatus>,
) -> Result<usize, String> {
    let (count, snap, q_len, persist) = {
        let mut q = queue
            .inner
            .lock()
            .map_err(|_| "Kuyruk kilidi al\u{0131}namad\u{0131}.".to_string())?;
        if q.shutting_down {
            return Err("Uygulama kapat\u{0131}l\u{0131}yor.".to_string());
        }
        let target_ids: Vec<u64> = q
            .items
            .iter()
            .filter(|it| it.status == "interrupted" && q.history_opts.contains_key(&it.id))
            .map(|it| it.id)
            .collect();
        if target_ids.is_empty() {
            return Ok(0);
        }
        let mut count = 0usize;
        for id in target_ids {
            let Some(opts) = q.history_opts.get(&id).cloned() else {
                continue;
            };
            if let Some(vp) = q.resume_video_paths.get(&id) {
                if !Path::new(vp).is_file() {
                    q.resume_video_paths.remove(&id);
                }
            }
            if let Some(it) = q.items.iter_mut().find(|it| it.id == id) {
                it.status = "queued".to_string();
                it.stage = "S\u{0131}rada".to_string();
                it.speed = "-".to_string();
                it.eta = "-".to_string();
                it.error.clear();
            }
            if !q.pending.contains(&id) {
                q.pending.push_back(id);
            }
            q.jobs.insert(id, opts);
            q.resume_ids.insert(id);
            count += 1;
        }
        let q_len = q.pending.len();
        let snap = q.items.clone();
        let persist = q.to_persisted_snapshot();
        (count, snap, q_len, persist)
    };
    if let Ok(mut b) = bridge.lock() {
        b.queue_len = q_len;
    }
    persist_queue_sync(persist.0, &persist.1);
    emit_queue_snapshot(&app, &snap);
    queue.cvar.notify_all();
    Ok(count)
}
"@.Replace("`r`n", "`n").Replace("`n", $mnl) 'resume_queue_item & resume_all_interrupted'

# apply_update_and_restart
$updBusyPat = 'if is_any_download_busy\(bridge\.inner\(\), queue\.inner\(\)\) \{\r?\n\s*return Err\([^;]+;\r?\n\s*\}'
Replace-Once ([ref]$main) $updBusyPat "let _ = (bridge, queue);" 'apply_update_and_restart allow busy' $true

Replace-Once ([ref]$main) "    exit_flag.store(true, Ordering::SeqCst);${mnl}${mnl}    let app_exit = app.clone();" "    shutdown_queue_and_processes(&app);${mnl}    exit_flag.store(true, Ordering::SeqCst);${mnl}${mnl}    let app_exit = app.clone();" 'apply_update_and_restart shutdown'

# main(): load persisted queue
Replace-Once ([ref]$main) "inner: Mutex::new(QueueInner::new())," "inner: Mutex::new(QueueInner::load_from_disk())," 'main load_from_disk'

# tray quit
Replace-Once ([ref]$main) @"
                    "quit" => {
                        if let Some(flag) = app.try_state::<SharedExitFlag>() {
                            flag.store(true, Ordering::SeqCst);
                        }
                        app.exit(0);
                    }
"@.Replace("`r`n", "`n").Replace("`n", $mnl) @"
                    "quit" => {
                        shutdown_queue_and_processes(app);
                        if let Some(flag) = app.try_state::<SharedExitFlag>() {
                            flag.store(true, Ordering::SeqCst);
                        }
                        app.exit(0);
                    }
"@.Replace("`r`n", "`n").Replace("`n", $mnl) 'tray quit shutdown'

# CloseRequested
Replace-Once ([ref]$main) @"
                if !exiting && close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                    append_log("INFO", "Pencere sistem tepsisine gizlendi.");
                }
"@.Replace("`r`n", "`n").Replace("`n", $mnl) @"
                if !exiting && close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                    append_log("INFO", "Pencere sistem tepsisine gizlendi.");
                } else {
                    shutdown_queue_and_processes(app);
                }
"@.Replace("`r`n", "`n").Replace("`n", $mnl) 'CloseRequested shutdown'

# invoke_handler
Replace-Once ([ref]$main) "            retry_queue_item," "            retry_queue_item,${mnl}            resume_queue_item,${mnl}            resume_all_interrupted," 'invoke_handler'

# .run(...) -> .build(...).run(...)
Replace-Once ([ref]$main) ".run(tauri::generate_context!())" @"
.build(tauri::generate_context!())
        .expect("Tauri uygulamas\u{0131} ba\u{015F}lat\u{0131}lamad\u{0131}")
        .run(|app_handle, event| {
            if matches!(event, tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit) {
                shutdown_queue_and_processes(app_handle);
            }
        });
"@.Replace("`r`n", "`n").Replace("`n", $mnl) 'RunEvent shutdown hook'

# ==================== UI\INDEX.HTML ====================
Write-Host "=== ui\index.html yamalaniyor ==="

Replace-Once ([ref]$ui) '          <button type="button" id="clear-finished-btn" class="link-btn hidden" onclick="clearFinishedQueue()">Bitenleri temizle</button>' @"
          <div style="display:flex;align-items:center;gap:10px;flex-shrink:0;">
            <button type="button" id="resume-all-btn" class="link-btn hidden" onclick="resumeAllInterrupted()">Hepsini s&#252;rd&#252;r</button>
            <button type="button" id="clear-finished-btn" class="link-btn hidden" onclick="clearFinishedQueue()">Bitenleri temizle</button>
          </div>
"@.Replace("`r`n", "`n").Replace("`n", $unl) 'ui queue-bar resume-all-btn'

Replace-Once ([ref]$ui) "appSetEl('#clear-finished-btn', en ? 'Clear finished' : 'Bitenleri temizle');" "appSetEl('#clear-finished-btn', en ? 'Clear finished' : 'Bitenleri temizle');${unl}  appSetEl('#resume-all-btn', en ? 'Resume all' : 'Hepsini s\u00fcrd\u00fcr');" 'ui i18n resume-all-btn'

$rqCountPat = 'const activeCount = queueItems\.filter\(\(it\) => it\.status === ''active'' \|\| it\.status === ''queued''\)\.length;\s*const finishedCount = queueItems\.filter\(\(it\) => it\.status === ''done'' \|\| it\.status === ''error'' \|\| it\.status === ''cancelled''\)\.length;\s*const en = appIsEn\(\);\s*if \(countEl\) \{[\s\S]*?\}\s*if \(clearBtn\) clearBtn\.classList\.toggle\(''hidden'', finishedCount === 0\);'
$newRqCounts = @"
const activeCount = queueItems.filter((it) => it.status === 'active' || it.status === 'queued').length;
  const interruptedCount = queueItems.filter((it) => it.status === 'interrupted').length;
  const finishedCount = queueItems.filter((it) => it.status === 'done' || it.status === 'error' || it.status === 'cancelled').length;
  const resumeAllBtn = document.getElementById('resume-all-btn');
  const en = appIsEn();
  if (countEl) {
    const intPart = interruptedCount > 0 ? (en ? (' \u00b7 ' + interruptedCount + ' interrupted') : (' \u00b7 ' + interruptedCount + ' yar\u0131m')) : '';
    countEl.textContent = en
      ? (activeCount > 0
        ? ('Queue: ' + activeCount + ' active/queued' + intPart + (finishedCount ? (' \u00b7 ' + finishedCount + ' finished') : ''))
        : ('Queue: ' + queueItems.length + intPart))
      : (activeCount > 0
        ? ('Kuyruk: ' + activeCount + ' aktif/s\u0131rada' + intPart + (finishedCount ? (' \u00b7 ' + finishedCount + ' biten') : ''))
        : ('Kuyruk: ' + queueItems.length + intPart));
  }
  if (resumeAllBtn) resumeAllBtn.classList.toggle('hidden', interruptedCount === 0);
  if (clearBtn) clearBtn.classList.toggle('hidden', finishedCount === 0);
"@ -replace "`r?`n", $unl
Replace-Once ([ref]$ui) $rqCountPat $newRqCounts 'ui renderQueue counts' $true

# renderQueue interrupted status (ayri regex - sadece renderQueue icinde eslesir)
$rqIntPat = '\} else if \(it\.status === ''cancelled''\) \{\s*fillCls \+= '' muted'';\s*stText = ''[^'']*'';\s*\}\s*else \{\s*stCls \+= '' err'';'
$rqIntRep = @"
} else if (it.status === 'cancelled') {
      fillCls += ' muted';
      stText = en ? 'Cancelled' : '\u0130ptal edildi';
    } else if (it.status === 'interrupted') {
      stCls += ' warn';
      fillCls += ' warn';
      stText = pct > 0
        ? (en ? ('Interrupted \u00b7 ' + pct.toFixed(0) + '%') : ('Yar\u0131m kald\u0131 \u00b7 %' + pct.toFixed(0)))
        : (en ? 'Interrupted' : 'Yar\u0131m kald\u0131');
    } else {
      stCls += ' err';
"@ -replace "`r?`n", $unl
Replace-Once ([ref]$ui) $rqIntPat $rqIntRep 'ui renderQueue interrupted status' $true

Replace-Once ([ref]$ui) @"
      if (it.status === 'error' || it.status === 'cancelled') {
        const rbtn = document.createElement('button');
        rbtn.type = 'button';
        rbtn.className = 'btn btn-sm';
        rbtn.textContent = en ? 'Retry' : 'Tekrar dene';
        rbtn.onclick = () => retryQueueItem(it.id, rbtn);
        right.appendChild(rbtn);
      }
"@.Replace("`r`n", "`n").Replace("`n", $unl) @"
      if (it.status === 'interrupted') {
        const rbtn = document.createElement('button');
        rbtn.type = 'button';
        rbtn.className = 'btn btn-sm btn-primary';
        rbtn.textContent = en ? 'Resume' : 'Devam et';
        rbtn.onclick = () => resumeQueueItem(it.id, rbtn);
        right.appendChild(rbtn);
      } else if (it.status === 'error' || it.status === 'cancelled') {
        const rbtn = document.createElement('button');
        rbtn.type = 'button';
        rbtn.className = 'btn btn-sm';
        rbtn.textContent = en ? 'Retry' : 'Tekrar dene';
        rbtn.onclick = () => retryQueueItem(it.id, rbtn);
        right.appendChild(rbtn);
      }
"@.Replace("`r`n", "`n").Replace("`n", $unl) 'ui renderQueue interrupted button'

Replace-Once ([ref]$ui) "async function clearFinishedQueue() {" @"
async function resumeQueueItem(id, btnEl) {
  if (btnEl) btnEl.disabled = true;
  try {
    await callTauri('resume_queue_item', { id: id });
    setLocalStatus(appIsEn() ? 'Download resumed in queue.' : '\u0130ndirme kuyru\u011fa geri eklendi.', 'ok');
  } catch (e) {
    setLocalStatus((appIsEn() ? 'Resume error: ' : 'S\u00fcrd\u00fcrme hatas\u0131: ') + shortError(String(e)), 'err');
    if (btnEl) btnEl.disabled = false;
  }
}
async function resumeAllInterrupted() {
  const btn = document.getElementById('resume-all-btn');
  if (btn) btn.disabled = true;
  try {
    const cnt = Number(await callTauri('resume_all_interrupted')) || 0;
    setLocalStatus(
      appIsEn()
        ? (cnt > 0 ? (cnt + ' download(s) queued to resume.') : 'No interrupted downloads found.')
        : (cnt > 0 ? (cnt + ' indirme kuyru\u011fa al\u0131nd\u0131.') : 'Yar\u0131m kalan indirme bulunamad\u0131.'),
      cnt > 0 ? 'ok' : ''
    );
  } catch (e) {
    setLocalStatus((appIsEn() ? 'Resume error: ' : 'S\u00fcrd\u00fcrme hatas\u0131: ') + shortError(String(e)), 'err');
  }
  if (btn) btn.disabled = false;
}
async function clearFinishedQueue() {
"@.Replace("`r`n", "`n").Replace("`n", $unl) 'ui resume JS actions'

Replace-Once ([ref]$ui) @"
    const bucket = (it.status === 'queued' || it.status === 'active')
      ? ('live|' + (en ? 'en' : 'tr'))
      : ((it.status === 'error' || it.status === 'cancelled')
        ? ('retry|' + (en ? 'en' : 'tr'))
        : ('done|' + (en ? 'en' : 'tr')));
"@.Replace("`r`n", "`n").Replace("`n", $unl) @"
    const bucket = (it.status === 'queued' || it.status === 'active')
      ? ('live|' + (en ? 'en' : 'tr'))
      : (it.status === 'interrupted'
        ? ('interrupted|' + (en ? 'en' : 'tr'))
        : ((it.status === 'error' || it.status === 'cancelled')
          ? ('retry|' + (en ? 'en' : 'tr'))
          : ('done|' + (en ? 'en' : 'tr'))));
"@.Replace("`r`n", "`n").Replace("`n", $unl) 'ui main-anim bucket'

Replace-Once ([ref]$ui) @"
      if (it.status === 'error' || it.status === 'cancelled') {
        const rbtn = document.createElement('button');
        rbtn.type = 'button';
        rbtn.className = 'btn btn-sm';
        rbtn.textContent = en ? 'Retry' : 'Tekrar dene';
        rbtn.onclick = () => retryQueueItem(it.id, rbtn);
        entry.actionsEl.appendChild(rbtn);
      }
"@.Replace("`r`n", "`n").Replace("`n", $unl) @"
      if (it.status === 'interrupted') {
        const rbtn = document.createElement('button');
        rbtn.type = 'button';
        rbtn.className = 'btn btn-sm btn-primary';
        rbtn.textContent = en ? 'Resume' : 'Devam et';
        rbtn.onclick = () => resumeQueueItem(it.id, rbtn);
        entry.actionsEl.appendChild(rbtn);
      } else if (it.status === 'error' || it.status === 'cancelled') {
        const rbtn = document.createElement('button');
        rbtn.type = 'button';
        rbtn.className = 'btn btn-sm';
        rbtn.textContent = en ? 'Retry' : 'Tekrar dene';
        rbtn.onclick = () => retryQueueItem(it.id, rbtn);
        entry.actionsEl.appendChild(rbtn);
      }
"@.Replace("`r`n", "`n").Replace("`n", $unl) 'ui main-anim interrupted button'

# main-anim interrupted status (ayri regex - sadece main-anim icinde eslesir)
$maIntPat = '\} else if \(it\.status === ''cancelled''\) \{\s*fillCls \+= '' muted'';\s*stText = ''\\u0130ptal edildi'';\s*\}\s*else \{\s*entry\.row\.classList\.add\(''q-is-err''\);'
$maIntRep = @"
} else if (it.status === 'cancelled') {
      fillCls += ' muted';
      stText = (typeof appIsEn === 'function' && appIsEn()) ? 'Cancelled' : '\u0130ptal edildi';
    } else if (it.status === 'interrupted') {
      const enI = (typeof appIsEn === 'function') && appIsEn();
      entry.row.classList.add('q-is-paused');
      stCls += ' warn';
      fillCls += ' warn';
      stText = pct > 0
        ? (enI ? ('Interrupted \u00b7 ' + pct.toFixed(0) + '%') : ('Yar\u0131m kald\u0131 \u00b7 %' + pct.toFixed(0)))
        : (enI ? 'Interrupted' : 'Yar\u0131m kald\u0131');
    } else {
      entry.row.classList.add('q-is-err');
"@ -replace "`r?`n", $unl
Replace-Once ([ref]$ui) $maIntPat $maIntRep 'ui main-anim interrupted status' $true

Replace-Once ([ref]$ui) @"
            } else if (st === 'error' || st === 'failed') {
              row.classList.add('q-is-err');
            }
"@.Replace("`r`n", "`n").Replace("`n", $unl) @"
            } else if (st === 'interrupted') {
              row.classList.add('q-is-paused');
            } else if (st === 'error' || st === 'failed') {
              row.classList.add('q-is-err');
            }
"@.Replace("`r`n", "`n").Replace("`n", $unl) 'ui main-anim wrapper class'

Replace-Once ([ref]$ui) "      hadFirstQueueSync = true;" @"
      const intCntMa = arr.filter((x) => x && x.status === 'interrupted').length;
      const raBtnMa = document.getElementById('resume-all-btn');
      if (raBtnMa) raBtnMa.classList.toggle('hidden', intCntMa === 0);
      const cntElMa = document.getElementById('queue-count');
      if (cntElMa && intCntMa > 0 && !/yar\u0131m|interrupted/i.test(cntElMa.textContent || '')) {
        const enMa = (typeof appIsEn === 'function') && appIsEn();
        cntElMa.appendChild(document.createTextNode(enMa ? (' \u00b7 ' + intCntMa + ' interrupted') : (' \u00b7 ' + intCntMa + ' yar\u0131m')));
      }
      hadFirstQueueSync = true;
"@.Replace("`r`n", "`n").Replace("`n", $unl) 'ui main-anim resume-all sync'

# Her kontrol gectikten sonra atomik yaz
Write-Utf8 $mainPath $main
Write-Utf8 $uiPath   $ui
Write-Host "`nTAMAMLANDI: 1. ozellik sifirdan ve hatasiz uygulandi!" -ForegroundColor Green
