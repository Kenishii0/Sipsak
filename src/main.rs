#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Condvar, Mutex};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
mod gpu_encode;

use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};


const CREATE_NO_WINDOW: u32 = 0x08000000;
const CURRENT_VERSION: &str = "1.12.67";
const GITHUB_REPO: &str = "Kenishii0/Sipsak";
const BRIDGE_ADDR: &str = "127.0.0.1:45820";
const MAX_FINISHED_QUEUE_ITEMS: usize = 60;

const EXT_MANIFEST: &str = include_str!("../extension/manifest.json");
const EXT_BACKGROUND: &str = include_str!("../extension/background.js");
const EXT_CONTENT_CSS: &str = include_str!("../extension/content.css");
const EXT_CONTENT_JS: &str = include_str!("../extension/content.js");
const EXT_POPUP_HTML: &str = include_str!("../extension/popup.html");
const EXT_POPUP_JS: &str = include_str!("../extension/popup.js");
const EXT_ICON_32: &[u8] = include_bytes!("../icons/32x32.png");
const EXT_ICON_128: &[u8] = include_bytes!("../icons/128x128.png");
const EXT_FONT_CSS: &[u8] = include_bytes!("../extension/fonts/ibm-plex-sans.css");
const EXT_FONT_400_LATIN_EXT: &[u8] = include_bytes!("../extension/fonts/ibm-plex-sans-400-latin-ext.woff2");
const EXT_FONT_400_LATIN: &[u8] = include_bytes!("../extension/fonts/ibm-plex-sans-400-latin.woff2");
const EXT_FONT_600_LATIN_EXT: &[u8] = include_bytes!("../extension/fonts/ibm-plex-sans-600-latin-ext.woff2");
const EXT_FONT_600_LATIN: &[u8] = include_bytes!("../extension/fonts/ibm-plex-sans-600-latin.woff2");

#[derive(Serialize, Clone)]
struct ProgressPayload {
    kind: String, // "download" | "install" | "update"
    stage: String,
    percent: f32,
    speed: String,
    eta: String,
}

#[derive(Serialize, Clone, Default)]
struct BridgeStatus {
    active: bool,
    active_id: Option<u64>,
    queue_len: usize,
    stage: String,
    percent: f32,
    speed: String,
    eta: String,
    last_ok: bool,
    last_msg: String,
    last_error: String,
}

type SharedBridgeStatus = Arc<Mutex<BridgeStatus>>;

#[derive(Serialize, Clone)]
struct SubtitleOption {
    lang: String,
    name: String,
    is_auto: bool,
}

#[derive(Serialize, Clone)]
struct VideoPreview {
    url: String,
    title: String,
    uploader: String,
    platform: String,
    duration: u64,
    thumbnail: String,
    is_live: bool,
    qualities: Vec<u32>,
    width: u32,
    height: u32,
    fps: f64,
    subtitles: Vec<SubtitleOption>,
}

#[derive(Serialize, Deserialize, Clone)]
struct QueueItem {
    id: u64,
    url: String,
    title: String,
    thumbnail: String,
    format: String,
    quality: String,
    fps: String,
    bitrate: String,
    trim_start: String,
    trim_end: String,
    sub_lang: String,
    sub_mode: String,
    sub_auto: bool,
    source: String,
    status: String, // "queued" | "active" | "done" | "error" | "cancelled"
    stage: String,
    percent: f32,
    speed: String,
    eta: String,
    message: String,
    error: String,
    created_at: u64,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct DownloadOptions {
    url: String,
    title: String,
    thumbnail: String,
    format: String,
    quality: String,
    fps: String,
    bitrate: String,
    trim_start: String,
    trim_end: String,
    sub_lang: String,
    sub_mode: String, // "none" | "file" | "embed"
    sub_auto: bool,
    compress_enabled: bool,
    compress_preset: String, // "crf23" | "crf28" | "crf32" | "target_mb"
    compress_target_mb: u32,
    compress_codec: String, // "h264" | "h265"
    music_artist: String,
    music_album: String,
    music_duration: u64,
    format_mode: String,
    source: String,
}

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

struct QueueState {
    inner: Mutex<QueueInner>,
    cvar: Condvar,
}

type SharedQueue = Arc<QueueState>;

#[derive(Deserialize)]
struct BridgeDownloadReq {
    url: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    thumbnail: Option<String>,
    #[serde(default = "default_format")]
    format: String,
    #[serde(default = "default_quality")]
    quality: String,
    #[serde(default = "default_best")]
    fps: String,
    #[serde(default = "default_bitrate")]
    bitrate: String,
    #[serde(default)]
    trim_start: Option<String>,
    #[serde(default)]
    trim_end: Option<String>,
    #[serde(default)]
    sub_lang: Option<String>,
    #[serde(default)]
    sub_mode: Option<String>,
    #[serde(default)]
    sub_auto: Option<bool>,
    #[serde(default)]
    compress_enabled: Option<bool>,
    #[serde(default)]
    compress_preset: Option<String>,
    #[serde(default)]
    compress_target_mb: Option<f64>,
    #[serde(default)]
    compress_codec: Option<String>,
    #[serde(default)]
    music_artist: Option<String>,
    #[serde(default)]
    music_album: Option<String>,
    #[serde(default)]
    music_duration: Option<u64>,
    #[serde(default, alias = "formatMode")]
    format_mode: Option<String>,
    #[serde(default = "default_bridge_source")]
    source: String,
}

#[derive(Deserialize)]
struct EnqueueReq {
    url: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    thumbnail: Option<String>,
    #[serde(default = "default_format")]
    format: String,
    #[serde(default = "default_quality")]
    quality: String,
    #[serde(default = "default_best")]
    fps: String,
    #[serde(default = "default_bitrate")]
    bitrate: String,
    #[serde(default)]
    trim_start: Option<String>,
    #[serde(default)]
    trim_end: Option<String>,
    #[serde(default)]
    sub_lang: Option<String>,
    #[serde(default)]
    sub_mode: Option<String>,
    #[serde(default)]
    sub_auto: Option<bool>,
    #[serde(default)]
    compress_enabled: Option<bool>,
    #[serde(default)]
    compress_preset: Option<String>,
    #[serde(default)]
    compress_target_mb: Option<f64>,
    #[serde(default)]
    compress_codec: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default, alias = "formatMode")]
    format_mode: Option<String>,
}

fn default_format() -> String {
    "video".to_string()
}
fn default_quality() -> String {
    "1080".to_string()
}
fn default_best() -> String {
    "best".to_string()
}
fn default_bitrate() -> String {
    "320K".to_string()
}
fn default_bridge_source() -> String {
    "eklenti".to_string()
}

#[derive(Serialize)]
struct UpdateCheckResult {
    current: String,
    latest: String,
    has_update: bool,
    download_url: String,
    notes: String,
}

#[derive(Default)]
struct VideoMeta {
    vcodec: String,
    pix_fmt: String,
    width: u32,
    height: u32,
    fps: f64,
    acodec: Option<String>,
    has_subs: bool,
}

impl VideoMeta {
    fn short_side(&self) -> u32 {
        match (self.width, self.height) {
            (0, h) => h,
            (w, 0) => w,
            (w, h) => w.min(h),
        }
    }
}

fn silent_cmd(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

fn kill_process_tree(pid: u32) {
    let _ = silent_cmd("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .status();
}

#[cfg(windows)]
mod win_pause {
    use std::collections::{HashMap, HashSet, VecDeque};
    use std::ffi::c_void;

    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const PROCESS_SUSPEND_RESUME: u32 = 0x0800;
    const INVALID_HANDLE_VALUE: *mut c_void = -1isize as *mut c_void;

    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; 260],
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> *mut c_void;
        fn Process32FirstW(h_snapshot: *mut c_void, lppe: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(h_snapshot: *mut c_void, lppe: *mut ProcessEntry32W) -> i32;
        fn OpenProcess(dw_desired_access: u32, b_inherit_handle: i32, dw_process_id: u32) -> *mut c_void;
        fn CloseHandle(h_object: *mut c_void) -> i32;
        fn GetModuleHandleA(lp_module_name: *const u8) -> *mut c_void;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *mut c_void;
    }

    type NtProcFn = unsafe extern "system" fn(*mut c_void) -> i32;

    fn get_nt_fn(name: &[u8]) -> Option<NtProcFn> {
        unsafe {
            let h = GetModuleHandleA(b"ntdll.dll\0".as_ptr());
            if h.is_null() { return None; }
            let p = GetProcAddress(h, name.as_ptr());
            if p.is_null() { return None; }
            Some(std::mem::transmute::<*mut c_void, NtProcFn>(p))
        }
    }

    fn collect_tree_pids(root_pid: u32) -> Vec<u32> {
        if root_pid == 0 { return Vec::new(); }
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if !snap.is_null() && snap != INVALID_HANDLE_VALUE {
                let mut entry: ProcessEntry32W = std::mem::zeroed();
                entry.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
                let mut ok = Process32FirstW(snap, &mut entry);
                while ok != 0 {
                    children.entry(entry.th32_parent_process_id).or_default().push(entry.th32_process_id);
                    ok = Process32NextW(snap, &mut entry);
                }
                CloseHandle(snap);
            }
        }
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut q = VecDeque::new();
        q.push_back(root_pid);
        seen.insert(root_pid);
        while let Some(pid) = q.pop_front() {
            out.push(pid);
            if let Some(list) = children.get(&pid) {
                for &child in list {
                    if seen.insert(child) { q.push_back(child); }
                }
            }
        }
        out
    }

    pub fn suspend_tree(root_pid: u32) -> Vec<u32> {
        let Some(nt_suspend) = get_nt_fn(b"NtSuspendProcess\0") else { return Vec::new(); };
        let mut suspended = Vec::new();
        for pid in collect_tree_pids(root_pid) {
            unsafe {
                let h = OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid);
                if !h.is_null() {
                    if nt_suspend(h) >= 0 { suspended.push(pid); }
                    CloseHandle(h);
                }
            }
        }
        suspended
    }

    pub fn resume_pids(pids: &[u32]) {
        let Some(nt_resume) = get_nt_fn(b"NtResumeProcess\0") else { return; };
        for &pid in pids {
            if pid == 0 { continue; }
            unsafe {
                let h = OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid);
                if !h.is_null() {
                    let _ = nt_resume(h);
                    CloseHandle(h);
                }
            }
        }
    }

    pub fn resume_tree(root_pid: u32) {
        resume_pids(&collect_tree_pids(root_pid));
    }
}

#[cfg(windows)]
fn suspend_process_tree(pid: u32) -> Vec<u32> { win_pause::suspend_tree(pid) }
#[cfg(windows)]
fn resume_process_tree(pid: u32) { win_pause::resume_tree(pid) }
#[cfg(windows)]
fn resume_process_pids(pids: &[u32]) { win_pause::resume_pids(pids) }
#[cfg(not(windows))]
fn suspend_process_tree(_pid: u32) -> Vec<u32> { Vec::new() }
#[cfg(not(windows))]
fn resume_process_tree(_pid: u32) {}
#[cfg(not(windows))]
fn resume_process_pids(_pids: &[u32]) {}

fn app_data_dir() -> PathBuf {
    std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\"))
        .join("VideoIndirici")
}

const AUTOSTART_REG_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const AUTOSTART_REG_NAME: &str = "Sipsak";
const LEGACY_AUTOSTART_REG_NAME: &str = "BazenDeVideo";

#[derive(Serialize, Deserialize, Clone)]
struct ThemeCfg {
    #[serde(default = "default_theme_preset")]
    preset: String,
    #[serde(default = "default_theme_bg")]
    bg: String,
    #[serde(default = "default_theme_panel")]
    panel: String,
    #[serde(default = "default_theme_accent")]
    accent: String,
}

fn default_theme_preset() -> String { "acik".to_string() }
fn default_theme_bg() -> String { "#FFFFFF".to_string() }
fn default_theme_panel() -> String { "#FFFFFF".to_string() }
fn default_theme_accent() -> String { "#0F7B6C".to_string() }

impl Default for ThemeCfg {
    fn default() -> Self {
        Self {
            preset: default_theme_preset(),
            bg: default_theme_bg(),
            panel: default_theme_panel(),
            accent: default_theme_accent(),
        }
    }
}

fn normalize_theme_preset(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "acik" | "koyu" | "lacivert" | "siyah" | "mavi" | "mor" | "yesil" | "turuncu" | "yilbasi" | "ozel" => lower,
        _ => default_theme_preset(),
    }
}

fn normalize_hex_color(raw: &str, fallback: &str) -> String {
    let s = raw.trim();
    let hex = s.strip_prefix('#').unwrap_or(s);
    if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        format!("#{}", hex.to_ascii_uppercase())
    } else {
        fallback.to_string()
    }
}

fn normalize_theme_cfg(cfg: ThemeCfg) -> ThemeCfg {
    ThemeCfg {
        preset: normalize_theme_preset(&cfg.preset),
        bg: normalize_hex_color(&cfg.bg, "#FFFFFF"),
        panel: normalize_hex_color(&cfg.panel, "#FFFFFF"),
        accent: normalize_hex_color(&cfg.accent, "#0F7B6C"),
    }
}

#[derive(Serialize, Deserialize, Clone)]
struct AppSettings {
    #[serde(default = "default_true")]
    close_to_tray: bool,
    #[serde(default)]
    autostart: bool,
    #[serde(default = "default_true")]
    autostart_minimized: bool,
    #[serde(default)]
    ext_setup_done: bool,
    #[serde(default = "default_button_style")]
    button_style: String,
    #[serde(default)]
    theme_cfg: ThemeCfg,
    #[serde(default = "default_language")]
    language: String,
    #[serde(default)]
    download_dir: String,
    #[serde(default)]
    organize_by_type: bool,
    #[serde(default)]
        extension_dir: String,
    #[serde(default = "default_max_concurrent")]
    max_concurrent: u32,
    #[serde(default)]
        speed_limit_mbps: f64,
    #[serde(default = "default_true")]
    notify_on_complete: bool,
    #[serde(default = "default_true")]
    notify_on_error: bool,
    #[serde(default = "default_true")]
    notify_only_background: bool,
}

fn default_true() -> bool {
    true
}

fn default_button_style() -> String {
    "classic".to_string()
}

fn normalize_button_style(raw: &str) -> String {
    if raw.trim().eq_ignore_ascii_case("sliding") {
        "sliding".to_string()
    } else {
        "classic".to_string()
    }
}

fn default_language() -> String {
    "tr".to_string()
}

fn normalize_language(raw: &str) -> String {
    if raw.trim().eq_ignore_ascii_case("en") {
        "en".to_string()
    } else {
        "tr".to_string()
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            close_to_tray: true,
            autostart: false,
            autostart_minimized: true,
            ext_setup_done: false,
            button_style: default_button_style(),
            theme_cfg: ThemeCfg::default(),
            language: default_language(),
            download_dir: String::new(),
            organize_by_type: false,
            extension_dir: String::new(),
            max_concurrent: default_max_concurrent(),
            speed_limit_mbps: 0.0,
            notify_on_complete: true,
            notify_on_error: true,
            notify_only_background: true,
        }
    }
}

type SharedAppSettings = Arc<Mutex<AppSettings>>;
type SharedExitFlag = Arc<AtomicBool>;

fn settings_file_path() -> PathBuf {
    app_data_dir().join("settings.json")
}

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

fn save_app_settings(cfg: &AppSettings) -> Result<(), String> {
    let dir = app_data_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Ayar klasörü oluşturulamadı: {}", e))?;
    let raw = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("Ayarlar serileştirilemedi: {}", e))?;
    fs::write(settings_file_path(), raw)
        .map_err(|e| format!("Ayar dosyası yazılamadı: {}", e))?;
    Ok(())
}

fn apply_autostart_registry(enabled: bool, minimized: bool) -> Result<(), String> {
    if enabled {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Uygulama yolu alınamadı: {}", e))?;
        let cmd_val = if minimized {
            format!("\"{}\" --autostart", exe.to_string_lossy())
        } else {
            format!("\"{}\"", exe.to_string_lossy())
        };
        let out = Command::new("reg")
            .args([
                "add",
                AUTOSTART_REG_KEY,
                "/v",
                AUTOSTART_REG_NAME,
                "/t",
                "REG_SZ",
                "/d",
                &cmd_val,
                "/f",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("reg.exe çalıştırılamadı: {}", e))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() {
                "Windows başlangıç kaydı oluşturulamadı.".to_string()
            } else {
                format!("Windows başlangıç kaydı oluşturulamadı: {}", err)
            });
        }
    } else {
        let exists = Command::new("reg")
            .args(["query", AUTOSTART_REG_KEY, "/v", AUTOSTART_REG_NAME])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if exists {
            let out = Command::new("reg")
                .args(["delete", AUTOSTART_REG_KEY, "/v", AUTOSTART_REG_NAME, "/f"])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(|e| format!("reg.exe çalıştırılamadı: {}", e))?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(if err.is_empty() {
                    "Windows başlangıç kaydı silinemedi.".to_string()
                } else {
                    format!("Windows başlangıç kaydı silinemedi: {}", err)
                });
            }
        }
    }
    let legacy_exists = Command::new("reg")
        .args(["query", AUTOSTART_REG_KEY, "/v", LEGACY_AUTOSTART_REG_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if legacy_exists {
        let _ = Command::new("reg")
            .args(["delete", AUTOSTART_REG_KEY, "/v", LEGACY_AUTOSTART_REG_NAME, "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
    Ok(())
}

struct BootTiming {
    started: std::time::Instant,
    shown: AtomicBool,
}

fn parse_hex_color_rgba(raw: &str) -> tauri::window::Color {
    let s = raw.trim();
    let hex = s.strip_prefix('#').unwrap_or(s);
    if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        let r = u8::from_str_radix(&hex[0..2], 16).unwrap_or(255);
        let g = u8::from_str_radix(&hex[2..4], 16).unwrap_or(255);
        let b = u8::from_str_radix(&hex[4..6], 16).unwrap_or(255);
        return tauri::window::Color(r, g, b, 255);
    }
    tauri::window::Color(255, 255, 255, 255)
}

fn show_main_window(app: &AppHandle) {
    if let Some(boot) = app.try_state::<BootTiming>() {
        boot.shown.store(true, Ordering::SeqCst);
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

#[tauri::command]
fn show_boot_window(
    app: AppHandle,
    boot: State<'_, BootTiming>,
    flag: State<'_, StartMinimizedFlag>,
) {
    if flag.0 {
        return;
    }
    if !boot.shown.swap(true, Ordering::SeqCst) {
        let ms = boot.started.elapsed().as_millis();
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.show();
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
        append_log("PERF", &format!("İlk pencere gösterildi: {} ms", ms));
    }
}

#[tauri::command]
fn log_boot_step(boot: State<'_, BootTiming>, label: String) {
    let clean: String = label.trim().chars().take(160).collect();
    if !clean.is_empty() {
        append_log(
            "PERF",
            &format!("{} ({} ms)", clean, boot.started.elapsed().as_millis()),
        );
    }
}

struct StartMinimizedFlag(bool);

#[tauri::command]
fn was_started_minimized(flag: State<'_, StartMinimizedFlag>) -> bool {
    flag.0
}

#[tauri::command]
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

fn truncate_notif_text(s: &str, max_chars: usize) -> String {
    let cleaned = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = cleaned.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}\u{2026}", prefix.trim_end())
    } else {
        prefix
    }
}

fn build_notif_body(title: &str, detail: &str) -> String {
    let t = truncate_notif_text(title, 80);
    let d = truncate_notif_text(detail, 120);
    if t.is_empty() {
        d
    } else if d.is_empty() {
        t
    } else {
        format!("{} \u{2014} {}", t, d)
    }
}

fn is_main_window_in_background(app: &AppHandle) -> bool {
    let Some(w) = app.get_webview_window("main") else {
        return true;
    };
    if !w.is_visible().unwrap_or(false) {
        return true;
    }
    if w.is_minimized().unwrap_or(false) {
        return true;
    }
    !w.is_focused().unwrap_or(false)
}

fn send_desktop_notification_checked(
    app: &AppHandle,
    kind: &str,
    detail: &str,
) -> Result<(), String> {
    use tauri_plugin_notification::NotificationExt;
    let is_en = app
        .try_state::<SharedAppSettings>()
        .and_then(|s| s.lock().ok().map(|g| g.language == "en"))
        .unwrap_or(false);
    let (title, fallback_body) = match (kind, is_en) {
        ("done", true) => ("\u{015E}ip\u{015F}ak \u{2014} Download complete", "Your file is ready."),
        ("done", false) => ("\u{015E}ip\u{015F}ak \u{2014} \u{0130}ndirme tamamland\u{0131}", "Dosyan\u{0131}z haz\u{0131}r."),
        ("error", true) => ("\u{015E}ip\u{015F}ak \u{2014} Download failed", "An error occurred during download."),
        ("error", false) => ("\u{015E}ip\u{015F}ak \u{2014} \u{0130}ndirme ba\u{015F}ar\u{0131}s\u{0131}z", "\u{0130}ndirme s\u{0131}ras\u{0131}nda bir hata olu\u{015F}tu."),
        ("test", true) => ("\u{015E}ip\u{015F}ak \u{2014} Test notification", "Desktop notifications are working."),
        _ => ("\u{015E}ip\u{015F}ak \u{2014} Test bildirimi", "Masa\u{00FC}st\u{00FC} bildirimleri \u{00E7}al\u{0131}\u{015F}\u{0131}yor."),
    };
    let body = if detail.trim().is_empty() {
        fallback_body.to_string()
    } else {
        truncate_notif_text(detail, 180)
    };
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|e| e.to_string())
}

fn send_desktop_notification(app: &AppHandle, kind: &str, detail: &str, force: bool) {
    if !force {
        let (enabled, only_bg) = app
            .try_state::<SharedAppSettings>()
            .and_then(|s| {
                s.lock().ok().map(|g| {
                    let on = match kind {
                        "done" => g.notify_on_complete,
                        "error" => g.notify_on_error,
                        _ => true,
                    };
                    (on, g.notify_only_background)
                })
            })
            .unwrap_or((true, true));
        if !enabled {
            return;
        }
        if only_bg && !is_main_window_in_background(app) {
            return;
        }
    }
    if let Err(e) = send_desktop_notification_checked(app, kind, detail) {
        append_log("WARN", &format!("Bildirim g\u{00F6}nderilemedi: {}", e));
    }
}

#[tauri::command]
fn set_notification_settings(
    settings: State<'_, SharedAppSettings>,
    notify_on_complete: bool,
    notify_on_error: bool,
    notify_only_background: bool,
) -> Result<AppSettings, String> {
    let updated = {
        let mut g = settings
            .lock()
            .map_err(|_| "Ayar kilidi al\u{0131}namad\u{0131}.".to_string())?;
        g.notify_on_complete = notify_on_complete;
        g.notify_on_error = notify_on_error;
        g.notify_only_background = notify_only_background;
        save_app_settings(&g)?;
        g.clone()
    };
    append_log(
        "INFO",
        &format!(
            "Bildirim ayarlar\u{0131} g\u{00FC}ncellendi: tamamland\u{0131}={}, hata={}, arka_plan={}",
            notify_on_complete, notify_on_error, notify_only_background
        ),
    );
    Ok(updated)
}

#[tauri::command]
fn send_test_notification(app: AppHandle) -> Result<(), String> {
    send_desktop_notification_checked(&app, "test", "")
}

#[tauri::command]
fn set_close_to_tray(
    settings: State<'_, SharedAppSettings>,
    enabled: bool,
) -> Result<AppSettings, String> {
    let updated = {
        let mut g = settings
            .lock()
            .map_err(|_| "Ayar kilidi alınamadı.".to_string())?;
        g.close_to_tray = enabled;
        g.clone()
    };
    save_app_settings(&updated)?;
    append_log(
        "INFO",
        &format!(
            "Kapatınca sistem tepsisine küçültme: {}",
            if enabled { "Açık" } else { "Kapalı" }
        ),
    );
    Ok(updated)
}

#[tauri::command]
fn set_autostart(
    settings: State<'_, SharedAppSettings>,
    enabled: bool,
    minimized: bool,
) -> Result<AppSettings, String> {
    apply_autostart_registry(enabled, minimized)?;
    let updated = {
        let mut g = settings
            .lock()
            .map_err(|_| "Ayar kilidi alınamadı.".to_string())?;
        g.autostart = enabled;
        g.autostart_minimized = minimized;
        g.clone()
    };
    save_app_settings(&updated)?;
    append_log(
        "INFO",
        &format!(
            "Windows başlangıçta açma: {} (gizli: {})",
            if enabled { "Açık" } else { "Kapalı" },
            if minimized { "Evet" } else { "Hayır" }
        ),
    );
    Ok(updated)
}

#[tauri::command]
fn hide_to_tray(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
}

#[tauri::command]
fn quit_app(app: AppHandle, exit_flag: State<'_, SharedExitFlag>) {
    shutdown_queue_and_processes(&app);
    exit_flag.store(true, Ordering::SeqCst);
    app.exit(0);
}

fn app_bin_dir() -> PathBuf {
    app_data_dir().join("bin")
}

fn is_reddit_url(url: &str) -> bool {
    let after_scheme = url
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(url);
    let host = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    host == "reddit.com"
        || host.ends_with(".reddit.com")
        || host == "redd.it"
        || host == "v.redd.it"
}

fn has_firefox_profile() -> bool {
    let Ok(appdata) = std::env::var("APPDATA") else {
        return false;
    };
    let prof_dir = PathBuf::from(appdata).join("Mozilla").join("Firefox").join("Profiles");
    if let Ok(entries) = fs::read_dir(prof_dir) {
        return entries
            .flatten()
            .any(|e| e.path().join("cookies.sqlite").is_file());
    }
    false
}

fn find_cookies_file() -> Option<PathBuf> {
    let cand = app_data_dir().join("cookies.txt");
    if cand
        .metadata()
        .map(|m| m.is_file() && m.len() > 0)
        .unwrap_or(false)
    {
        Some(cand)
    } else {
        None
    }
}

fn bundled_bin_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            dirs.push(exe_dir.join("resources").join("bin"));
            dirs.push(exe_dir.join("bin"));
            dirs.push(exe_dir.to_path_buf());
        }
    }
    dirs
}

fn log_file_path() -> PathBuf {
    app_data_dir().join("app.log")
}

fn append_log(level: &str, msg: &str) {
    let dir = app_data_dir();
    let _ = fs::create_dir_all(&dir);
    let path = log_file_path();

    // 2 MB üstüne çıkarsa dosyayı sıfırla (diskte yer kaplamasın)
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > 2 * 1024 * 1024 {
            let _ = fs::write(&path, "");
        }
    }

    let ts = now_secs();
    let line = format!(
        "[ts:{}] [{}] {}\n",
        ts,
        level,
        msg.replace('\r', " ").replace('\n', " | ")
    );
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
    }
}

fn find_tool_dir() -> Option<PathBuf> {
    let local_bin = app_bin_dir();
    if local_bin.join("yt-dlp.exe").exists()
        && local_bin.join("ffmpeg.exe").exists()
        && local_bin.join("ffprobe.exe").exists()
    {
        return Some(local_bin);
    }

    for d in bundled_bin_dirs() {
        if d.join("yt-dlp.exe").exists() {
            return Some(d);
        }
    }

    if local_bin.join("yt-dlp.exe").exists() {
        return Some(local_bin);
    }

    let server_dir = PathBuf::from(r"C:\video_indirici");
    if server_dir.join("yt-dlp.exe").exists() {
        return Some(server_dir);
    }
    None
}

fn find_node_path() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = vec![
        PathBuf::from(r"C:\Program Files\nodejs\node.exe"),
        PathBuf::from(r"C:\Program Files (x86)\nodejs\node.exe"),
    ];
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in path_var.split(';') {
            let trimmed = dir.trim().trim_matches('"');
            if !trimmed.is_empty() {
                candidates.push(PathBuf::from(trimmed).join("node.exe"));
            }
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn find_js_runtime_arg(tool_dir: &Path) -> Option<String> {
    if let Some(deno_path) = find_deno_path(tool_dir) {
        return Some(format!("deno:{}", deno_path.display()));
    }
    if let Some(node_path) = find_node_path() {
        return Some(format!("node:{}", node_path.display()));
    }
    None
}

fn find_deno_path(tool_dir: &Path) -> Option<PathBuf> {
    let direct = tool_dir.join("deno.exe");
    if direct.exists() {
        return Some(direct);
    }
    let local = app_bin_dir().join("deno.exe");
    if local.exists() {
        return Some(local);
    }
    for d in bundled_bin_dirs() {
        let cand = d.join("deno.exe");
        if cand.exists() {
            return Some(cand);
        }
    }
    None
}

fn expand_win_env(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == '%') {
                let end = i + 1 + rel_end;
                if end > i + 1 {
                    let var: String = chars[i + 1..end].iter().collect();
                    if let Ok(val) = std::env::var(&var) {
                        out.push_str(&val);
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn default_videos_dir() -> PathBuf {
    static CACHED: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    CACHED
        .get_or_init(|| {
            if let Ok(out) = silent_cmd("reg")
                .args([
                    "query",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
                    "/v",
                    "My Video",
                ])
                .output()
            {
                if out.status.success() {
                    let text = String::from_utf8_lossy(&out.stdout);
                    for line in text.lines() {
                        let trimmed = line.trim();
                        if trimmed.to_ascii_lowercase().starts_with("my video") {
                            if let Some(pos) = trimmed.find("REG_") {
                                let after = &trimmed[pos..];
                                if let Some(ws) = after.find(char::is_whitespace) {
                                    let raw_path = after[ws..].trim();
                                    if !raw_path.is_empty() {
                                        let expanded = expand_win_env(raw_path);
                                        if !expanded.contains('\u{FFFD}') {
                                            let p = PathBuf::from(expanded);
                                            if p.is_absolute() {
                                                return p;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Ok(prof) = std::env::var("USERPROFILE") {
                let v = PathBuf::from(&prof).join("Videos");
                if v.is_dir() {
                    return v;
                }
                let d = PathBuf::from(&prof).join("Downloads");
                if d.is_dir() {
                    return d;
                }
                return v;
            }
            PathBuf::from(r"C:\")
        })
        .clone()
}

fn downloads_dir() -> PathBuf {
    let cfg = load_app_settings();
    let raw = cfg.download_dir.trim().trim_matches('"');
    if raw.is_empty() {
        default_videos_dir()
    } else {
        PathBuf::from(raw)
    }
}

fn media_output_dir(kind: &str) -> PathBuf {
    let cfg = load_app_settings();
    let raw = cfg.download_dir.trim().trim_matches('"');
    let base = if raw.is_empty() {
        default_videos_dir()
    } else {
        PathBuf::from(raw)
    };
    if !cfg.organize_by_type {
        return base;
    }
    let is_en = normalize_language(&cfg.language) == "en";
    let sub = match kind {
        "audio" => if is_en { "Music" } else { "Müzik" },
        "gif" => "GIF",
        _ => if is_en { "Videos" } else { "Videolar" },
    };
    base.join(sub)
}

fn default_extension_dir(for_firefox: bool) -> PathBuf {
    app_data_dir().join(if for_firefox {
        "extension-firefox"
    } else {
        "extension"
    })
}

fn resolve_extension_dir_from(raw_custom: &str, for_firefox: bool) -> PathBuf {
    let trimmed = raw_custom.trim().trim_matches('"');
    if trimmed.is_empty() {
        return default_extension_dir(for_firefox);
    }
    let p = PathBuf::from(trimmed);
    let low_name = p
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if for_firefox {
        if low_name == "sipsak-eklenti-firefox" || low_name == "extension-firefox" {
            p
        } else if low_name == "sipsak-eklenti" || low_name == "extension" {
            p.parent()
                .map(|par| par.join("Sipsak-Eklenti-Firefox"))
                .unwrap_or_else(|| p.join("firefox"))
        } else {
            p.join("Sipsak-Eklenti-Firefox")
        }
    } else if low_name == "sipsak-eklenti" || low_name == "extension" {
        p
    } else {
        p.join("Sipsak-Eklenti")
    }
}

fn resolve_extension_dir(for_firefox: bool) -> PathBuf {
    let cfg = load_app_settings();
    resolve_extension_dir_from(&cfg.extension_dir, for_firefox)
}

fn legacy_downloads_ext_exists() -> bool {
    std::env::var("USERPROFILE")
        .map(|p| PathBuf::from(p).join("Downloads").join("Sipsak-Eklenti").is_dir())
        .unwrap_or(false)
}

fn verify_dir_writable(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir)
        .map_err(|e| format!("Klasör oluşturulamadı ({}): {}", dir.display(), e))?;
    let probe = dir.join(format!(".sipsak_write_test_{}", now_secs()));
    fs::write(&probe, b"ok")
        .map_err(|e| format!("Bu klasöre yazma izni yok ({}): {}", dir.display(), e))?;
    let _ = fs::remove_file(&probe);
    Ok(())
}

fn pick_folder_windows(title: &str, initial_dir: Option<&str>) -> Result<Option<String>, String> {
    let esc_title = title.replace(['\r', '\n'], " ").replace('\'', "''");
    let esc_init = initial_dir
        .map(|s| s.trim().replace(['\r', '\n'], "").replace('\'', "''"))
        .unwrap_or_default();
    let script = format!(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
         Add-Type -AssemblyName System.Windows.Forms; \
         $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
         $d.Description = '{}'; \
         $d.ShowNewFolderButton = $true; \
         $init = '{}'; \
         if ($init -and (Test-Path -LiteralPath $init)) {{ $d.SelectedPath = $init }}; \
         $top = New-Object System.Windows.Forms.Form; \
         $top.TopMost = $true; $top.Opacity = 0; $top.ShowInTaskbar = $false; \
         $top.StartPosition = 'CenterScreen'; $top.Width = 1; $top.Height = 1; \
         $top.Show(); $top.Activate(); \
         $res = $d.ShowDialog($top); \
         $top.Close(); $top.Dispose(); \
         if ($res -eq [System.Windows.Forms.DialogResult]::OK -and $d.SelectedPath) {{ \
             Write-Output $d.SelectedPath \
         }}",
        esc_title, esc_init
    );
    let out = silent_cmd("powershell")
        .stdin(std::process::Stdio::null())
        .args(["-NoProfile", "-STA", "-WindowStyle", "Hidden", "-Command", &script])
        .output()
        .map_err(|e| format!("Klasör seçici açılamadı: {}", e))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "Klasör seçici çalıştırılamadı.".to_string()
        } else {
            format!("Klasör seçici hatası: {}", err)
        });
    }
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if path.is_empty() {
        Ok(None)
    } else {
        Ok(Some(path))
    }
}

#[derive(Serialize, Clone)]
struct StoragePathsInfo {
    download_dir: String,
    default_download_dir: String,
    download_is_custom: bool,
    organize_by_type: bool,
    extension_dir: String,
    extension_firefox_dir: String,
    default_extension_dir: String,
    extension_is_custom: bool,
    legacy_downloads_ext_exists: bool,
}

fn build_storage_paths_info(cfg: &AppSettings) -> StoragePathsInfo {
    let def_dl = default_videos_dir();
    let raw_dl = cfg.download_dir.trim().trim_matches('"');
    let cur_dl = if raw_dl.is_empty() {
        def_dl.clone()
    } else {
        PathBuf::from(raw_dl)
    };
    let def_ext = default_extension_dir(false);
    let cur_ext = resolve_extension_dir_from(&cfg.extension_dir, false);
    let cur_ff = resolve_extension_dir_from(&cfg.extension_dir, true);
    StoragePathsInfo {
        download_dir: strip_win_verbatim(&cur_dl),
        default_download_dir: strip_win_verbatim(&def_dl),
        download_is_custom: !raw_dl.is_empty(),
        organize_by_type: cfg.organize_by_type,
        extension_dir: strip_win_verbatim(&cur_ext),
        extension_firefox_dir: strip_win_verbatim(&cur_ff),
        default_extension_dir: strip_win_verbatim(&def_ext),
        extension_is_custom: !cfg.extension_dir.trim().is_empty(),
        legacy_downloads_ext_exists: legacy_downloads_ext_exists(),
    }
}

#[tauri::command]
fn get_storage_paths(settings: State<'_, SharedAppSettings>) -> StoragePathsInfo {
    let cfg = settings
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| load_app_settings());
    build_storage_paths_info(&cfg)
}

#[tauri::command]
async fn pick_folder_dialog(
    title: Option<String>,
    initial_dir: Option<String>,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let t = title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Klasör seç");
        pick_folder_windows(t, initial_dir.as_deref())
    })
    .await
    .map_err(|_| "Klasör seçici iptal edildi.".to_string())?
}

#[tauri::command]
fn set_download_dir(
    settings: State<'_, SharedAppSettings>,
    path: Option<String>,
) -> Result<StoragePathsInfo, String> {
    let raw = path.unwrap_or_default().trim().trim_matches('"').to_string();
    let def_str = strip_win_verbatim(&default_videos_dir());
    let saved = if raw.is_empty() || raw.eq_ignore_ascii_case(&def_str) {
        let _ = fs::create_dir_all(default_videos_dir());
        String::new()
    } else {
        let p = PathBuf::from(&raw);
        if !p.is_absolute() {
            return Err("Geçerli bir klasör yolu seç.".to_string());
        }
        verify_dir_writable(&p)?;
        strip_win_verbatim(&p)
    };
    let updated = {
        let mut g = settings
            .lock()
            .map_err(|_| "Ayar kilidi alınamadı.".to_string())?;
        g.download_dir = saved;
        save_app_settings(&g)?;
        g.clone()
    };
    let info = build_storage_paths_info(&updated);
    append_log("INFO", &format!("İndirme klasörü güncellendi: {}", info.download_dir));
    Ok(info)
}

#[tauri::command]
fn set_organize_by_type(
    settings: State<'_, SharedAppSettings>,
    enabled: bool,
) -> Result<StoragePathsInfo, String> {
    let updated = {
        let mut g = settings
            .lock()
            .map_err(|_| "Ayar kilidi alınamadı.".to_string())?;
        g.organize_by_type = enabled;
        save_app_settings(&g)?;
        g.clone()
    };
    Ok(build_storage_paths_info(&updated))
}

#[tauri::command]
fn set_extension_dir(
    settings: State<'_, SharedAppSettings>,
    path: Option<String>,
    write_now: Option<bool>,
    browser: Option<String>,
) -> Result<StoragePathsInfo, String> {
    let raw = path.unwrap_or_default().trim().trim_matches('"').to_string();
    let for_firefox = browser
        .as_deref()
        .map(|s| s.trim().eq_ignore_ascii_case("firefox"))
        .unwrap_or(false);
    let def_str = strip_win_verbatim(&default_extension_dir(false));
    let (saved, target_check) = if raw.is_empty() || raw.eq_ignore_ascii_case(&def_str) {
        (String::new(), default_extension_dir(for_firefox))
    } else {
        let p = PathBuf::from(&raw);
        if !p.is_absolute() {
            return Err("Geçerli bir klasör yolu seç.".to_string());
        }
        let resolved_cr = resolve_extension_dir_from(&raw, false);
        let check = if for_firefox {
            resolve_extension_dir_from(&raw, true)
        } else {
            resolved_cr.clone()
        };
        (strip_win_verbatim(&resolved_cr), check)
    };
    verify_dir_writable(&target_check)?;
    let updated = {
        let mut g = settings
            .lock()
            .map_err(|_| "Ayar kilidi alınamadı.".to_string())?;
        g.extension_dir = saved;
        save_app_settings(&g)?;
        g.clone()
    };
    if write_now.unwrap_or(true) {
        let target = resolve_extension_dir_from(&updated.extension_dir, for_firefox);
        let _ = write_extension_files(&target, for_firefox)?;
    }
    let info = build_storage_paths_info(&updated);
    append_log("INFO", &format!("Eklenti klasörü güncellendi: {}", info.extension_dir));
    Ok(info)
}

fn dir_size_mb(dir: &PathBuf) -> f64 {
    let mut total: u64 = 0;
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            if let Ok(m) = e.metadata() {
                if m.is_file() {
                    total += m.len();
                }
            }
        }
    }
    (total as f64) / (1024.0 * 1024.0)
}

fn emit_progress(app: &AppHandle, kind: &str, stage: &str, percent: f32, speed: &str, eta: &str) {
    let _ = app.emit(
        "progress",
        ProgressPayload {
            kind: kind.to_string(),
            stage: stage.to_string(),
            percent,
            speed: speed.to_string(),
            eta: eta.to_string(),
        },
    );
}

fn emit_queue_snapshot(app: &AppHandle, items: &[QueueItem]) {
    let _ = app.emit("queue_update", items);
}

fn parse_ver(v: &str) -> Vec<u32> {
    v.trim()
        .trim_start_matches('v')
        .split('.')
        .map(|s| s.parse::<u32>().unwrap_or(0))
        .collect()
}

fn is_newer(latest: &str, current: &str) -> bool {
    parse_ver(latest) > parse_ver(current)
}

fn parse_ytdlp_progress(line: &str) -> Option<(f32, Option<String>, Option<String>)> {
    if !line.contains("[download]") {
        return None;
    }
    let pct_idx = line.find('%')?;
    let pct_str = line[..pct_idx].split_whitespace().last()?;
    let pct = pct_str.parse::<f32>().ok()?;
    let speed = line
        .split(" at ")
        .nth(1)
        .and_then(|s| s.split_whitespace().next().map(|v| v.to_string()));
    let eta = line
        .split(" ETA ")
        .nth(1)
        .and_then(|s| s.split_whitespace().next().map(|v| v.to_string()));
    Some((pct, speed, eta))
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn parse_timestamp_secs(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let parts: Vec<&str> = s.split(':').collect();
    let total = match parts.as_slice() {
        [sec] => sec.trim().parse::<f64>().ok()?,
        [min, sec] => {
            let m = min.trim().parse::<u64>().ok()?;
            let s_val = sec.trim().parse::<f64>().ok()?;
            if !s_val.is_finite() || s_val < 0.0 {
                return None;
            }
            (m as f64) * 60.0 + s_val
        }
        [hr, min, sec] => {
            let h = hr.trim().parse::<u64>().ok()?;
            let m = min.trim().parse::<u64>().ok()?;
            let s_val = sec.trim().parse::<f64>().ok()?;
            if !s_val.is_finite() || s_val < 0.0 {
                return None;
            }
            (h as f64) * 3600.0 + (m as f64) * 60.0 + s_val
        }
        _ => return None,
    };
    if !total.is_finite() || total < 0.0 {
        None
    } else {
        Some(total)
    }
}

fn resolve_trim_bounds(
    trim_start: &str,
    trim_end: &str,
) -> Result<(Option<f64>, Option<f64>), String> {
    let start_raw = trim_start.trim();
    let end_raw = trim_end.trim();

    let start = if start_raw.is_empty() {
        None
    } else {
        Some(parse_timestamp_secs(start_raw).ok_or_else(|| {
            "Geçersiz kırpma başlangıç zamanı (örnek: 15, 01:20 veya 00:01:20).".to_string()
        })?)
    };

    let end = if end_raw.is_empty() {
        None
    } else {
        Some(parse_timestamp_secs(end_raw).ok_or_else(|| {
            "Geçersiz kırpma bitiş zamanı (örnek: 45, 02:10 veya 00:02:10).".to_string()
        })?)
    };

    if let (Some(st), Some(en)) = (start, end) {
        if en <= st {
            return Err("Kırpma bitiş zamanı başlangıçtan büyük olmalı.".to_string());
        }
    }

    Ok((start, end))
}

fn format_ffmpeg_secs(secs: f64) -> String {
    format!("{:.3}", secs.max(0.0))
}

fn sanitize_sub_lang(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ','))
        .collect::<String>()
        .trim_matches(',')
        .to_string()
}

fn normalize_sub_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "file" | "srt" => "file".to_string(),
        "embed" => "embed".to_string(),
        _ => "none".to_string(),
    }
}

fn normalize_format(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "audio" => "audio".to_string(),
        "gif" => "gif".to_string(),
        _ => "video".to_string(),
    }
}

fn is_direct_gif_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let base = lower.split('?').next().unwrap_or(&lower);
    base.ends_with(".gif")
}

fn is_audio_ext_path(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "m4a" | "mp3" | "opus" | "ogg" | "aac" | "wav" | "flac"
    )
}

fn is_subtitle_or_meta_ext(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "srt"
            | "vtt"
            | "ass"
            | "ssa"
            | "lrc"
            | "json"
            | "jpg"
            | "jpeg"
            | "png"
            | "webp"
            | "description"
            | "part"
            | "ytdl"
    )
}

fn parse_moved_path(line: &str) -> Option<PathBuf> {
    let rest = line.strip_prefix("[MoveFiles] Moving file ")?;
    let (_, dst_part) = rest.rsplit_once("\" to \"")?;
    let dst = dst_part.strip_suffix('"')?;
    if dst.is_empty() {
        None
    } else {
        Some(PathBuf::from(dst))
    }
}

fn is_invalid_ig_collection_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    if !lower.contains("instagram.com/") {
        return false;
    }
    let after_scheme = lower.split_once("://").map(|(_, r)| r).unwrap_or(&lower);
    let path_raw = match after_scheme.find('/') {
        Some(idx) => &after_scheme[idx..],
        None => return false,
    };
    let path_only = path_raw.split('?').next().unwrap_or(path_raw);
    let path_only = path_only.split('#').next().unwrap_or(path_only);
    let path_only = path_only.trim_end_matches('/');
    path_only == "/reels"
        || path_only == "/reel"
        || path_only.starts_with("/reels/audio")
        || path_only.starts_with("/reels/videos")
        || path_only.starts_with("/reels/effects")
        || path_only.starts_with("/reels/trending")
        || path_only.starts_with("/reels/saved")
}

fn normalize_instagram_url(url: &str) -> String {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !lower.contains("instagram.com/") {
        return trimmed.to_string();
    }
    let after_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(trimmed);
    let path_raw = match after_scheme.find('/') {
        Some(idx) => &after_scheme[idx..],
        None => return trimmed.to_string(),
    };
    let path_only = path_raw.split('?').next().unwrap_or(path_raw);
    let path_only = path_only.split('#').next().unwrap_or(path_only);
    let segs: Vec<&str> = path_only.split('/').filter(|s| !s.is_empty()).collect();

    let pair = if segs.len() >= 2
        && matches!(segs[0].to_ascii_lowercase().as_str(), "reel" | "reels" | "p")
    {
        Some((segs[0].to_ascii_lowercase(), segs[1]))
    } else if segs.len() >= 3
        && matches!(segs[1].to_ascii_lowercase().as_str(), "reel" | "reels" | "p")
    {
        Some((segs[1].to_ascii_lowercase(), segs[2]))
    } else {
        None
    };

    if let Some((kind, code)) = pair {
        let code_lower = code.to_ascii_lowercase();
        if code.len() >= 5
            && !matches!(
                code_lower.as_str(),
                "audio" | "videos" | "effects" | "trending" | "saved"
            )
            && code
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            let norm_kind = if kind == "p" { "p" } else { "reel" };
            return format!("https://www.instagram.com/{}/{}/", norm_kind, code);
        }
    }
    trimmed.to_string()
}

fn is_job_cancelled(queue: &SharedQueue, job_id: u64) -> bool {
    queue
        .inner
        .lock()
        .map(|g| g.cancel_requested_ids.contains(&job_id))
        .unwrap_or(false)
}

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

fn update_job_progress(
    app: &AppHandle,
    bridge: &SharedBridgeStatus,
    queue: &SharedQueue,
    job_id: u64,
    stage: &str,
    percent: f32,
    speed: &str,
    eta: &str,
    force_emit_queue: bool,
) {
    let safe_pct = if percent.is_finite() {
        percent.clamp(0.0, 100.0)
    } else {
        0.0
    };
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    static EMIT_TRACK: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<u64, (f32, u64)>>,
    > = std::sync::OnceLock::new();

    let (effective_pct, snapshot) = {
        let mut eff = safe_pct;
        let snap = if let Ok(mut q) = queue.inner.lock() {
            let mut should_emit = force_emit_queue;
            if let Some(item) = q.items.iter_mut().find(|it| it.id == job_id) {
                let stage_changed = item.stage != stage;
                if !stage_changed && safe_pct < item.percent {
                    let drop = item.percent - safe_pct;
                    if drop < 20.0 {
                        eff = item.percent;
                    }
                }
                let meta_changed = item.speed != speed || item.eta != eta;
                let completed_now = eff >= 100.0 && item.percent < 100.0;
                if stage_changed || completed_now {
                    should_emit = true;
                } else if !should_emit {
                    if let Ok(mut em) = EMIT_TRACK
                        .get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
                        .lock()
                    {
                        if let Some(&(last_pct, last_ms)) = em.get(&job_id) {
                            let elapsed = now_ms.saturating_sub(last_ms);
                            let delta = (eff - last_pct).abs();
                            if (delta >= 0.25 && elapsed >= 120)
                                || (meta_changed && elapsed >= 450)
                            {
                                should_emit = true;
                            }
                        } else {
                            should_emit = true;
                        }
                    } else if (eff - item.percent).abs() >= 0.5 {
                        should_emit = true;
                    }
                }
                item.stage = stage.to_string();
                item.percent = eff;
                item.speed = speed.to_string();
                item.eta = eta.to_string();
            }
            if should_emit {
                if let Ok(mut em) = EMIT_TRACK
                    .get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
                    .lock()
                {
                    if em.len() > 256 {
                        em.clear();
                    }
                    em.insert(job_id, (eff, now_ms));
                }
                Some(q.items.clone())
            } else {
                None
            }
        } else {
            None
        };
        (eff, snap)
    };

    if let Ok(mut b) = bridge.lock() {
        b.active = true;
        b.active_id = Some(job_id);
        b.stage = stage.to_string();
        b.percent = effective_pct;
        b.speed = speed.to_string();
        b.eta = eta.to_string();
    }
    emit_progress(app, "download", stage, effective_pct, speed, eta);

    if let Some(items) = snapshot {
        emit_queue_snapshot(app, &items);
    }
}

fn probe_video_meta(ffprobe_path: &Path, file_path: &Path) -> Option<VideoMeta> {
    if !ffprobe_path.exists() || !file_path.exists() {
        return None;
    }

    let v_out = silent_cmd(ffprobe_path)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=codec_name,pix_fmt,width,height,r_frame_rate,avg_frame_rate",
            "-of",
            "default=noprint_wrappers=1",
        ])
        .arg(file_path)
        .output()
        .ok()?;
    if !v_out.status.success() {
        return None;
    }

    let parse_frac_fps = |raw: &str| -> f64 {
        let s = raw.trim();
        if let Some((num, den)) = s.split_once('/') {
            let n = num.parse::<f64>().unwrap_or(0.0);
            let d = den.parse::<f64>().unwrap_or(0.0);
            if d > 0.0 && n > 0.0 && n / d <= 240.0 {
                return n / d;
            }
        } else if let Ok(v) = s.parse::<f64>() {
            if v > 0.0 && v <= 240.0 {
                return v;
            }
        }
        0.0
    };

    let mut meta = VideoMeta::default();
    let mut r_fps = 0.0;
    let mut avg_fps = 0.0;
    let v_txt = String::from_utf8_lossy(&v_out.stdout);
    for line in v_txt.lines() {
        let trimmed = line.trim();
        if let Some(v) = trimmed.strip_prefix("codec_name=") {
            meta.vcodec = v.trim().to_ascii_lowercase();
        } else if let Some(v) = trimmed.strip_prefix("pix_fmt=") {
            meta.pix_fmt = v.trim().to_ascii_lowercase();
        } else if let Some(v) = trimmed.strip_prefix("width=") {
            meta.width = v.trim().parse::<u32>().unwrap_or(0);
        } else if let Some(v) = trimmed.strip_prefix("height=") {
            meta.height = v.trim().parse::<u32>().unwrap_or(0);
        } else if let Some(v) = trimmed.strip_prefix("avg_frame_rate=") {
            avg_fps = parse_frac_fps(v);
        } else if let Some(v) = trimmed.strip_prefix("r_frame_rate=") {
            r_fps = parse_frac_fps(v);
        }
    }
    meta.fps = if avg_fps > 1.0 { avg_fps } else { r_fps };

    if let Ok(a_out) = silent_cmd(ffprobe_path)
        .args([
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=codec_name",
            "-of",
            "csv=p=0",
        ])
        .arg(file_path)
        .output()
    {
        if a_out.status.success() {
            let a_txt = String::from_utf8_lossy(&a_out.stdout)
                .trim()
                .to_ascii_lowercase();
            if !a_txt.is_empty() {
                meta.acodec = Some(a_txt.lines().next().unwrap_or("").trim().to_string());
            }
        }
    }

    if let Ok(s_out) = silent_cmd(ffprobe_path)
        .args([
            "-v",
            "error",
            "-select_streams",
            "s:0",
            "-show_entries",
            "stream=codec_name",
            "-of",
            "csv=p=0",
        ])
        .arg(file_path)
        .output()
    {
        if s_out.status.success() {
            let s_txt = String::from_utf8_lossy(&s_out.stdout);
            meta.has_subs = !s_txt.trim().is_empty();
        }
    }

    Some(meta)
}

fn tail_utf8(text: &str, max_bytes: usize) -> &str {
    let trimmed = text.trim();
    if trimmed.len() <= max_bytes {
        return trimmed;
    }
    let mut idx = trimmed.len() - max_bytes;
    while idx < trimmed.len() && !trimmed.is_char_boundary(idx) {
        idx += 1;
    }
    &trimmed[idx..]
}

fn run_ffmpeg_cancellable(
    mut cmd: Command,
    queue: &SharedQueue,
    job_id: u64,
) -> Result<(bool, String), String> {
    if is_job_cancelled(queue, job_id) {
        return Err("İptal edildi.".to_string());
    }

    cmd.stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("ffmpeg başlatılamadı: {}", e))?;

    let stderr = child.stderr.take();
    let err_handle = std::thread::spawn(move || {
        let mut buf = String::new();
        if let Some(e) = stderr {
            let _ = BufReader::new(e).read_to_string(&mut buf);
        }
        buf
    });

    let pid = child.id();
    if set_active_pid(queue, job_id, Some(pid)) {
        kill_process_tree(pid);
    }

    let status = child
        .wait()
        .map_err(|e| format!("ffmpeg beklenirken hata: {}", e))?;
    let _ = set_active_pid(queue, job_id, None);
    let stderr_text = err_handle.join().unwrap_or_default();

    if is_job_cancelled(queue, job_id) {
        return Err("İptal edildi.".to_string());
    }

    Ok((status.success(), stderr_text))
}

fn transcode_or_trim_video(
    app: &AppHandle,
    bridge: &SharedBridgeStatus,
    queue: &SharedQueue,
    job_id: u64,
    ffmpeg_path: &Path,
    input_path: &Path,
    copy_video: bool,
    copy_audio: bool,
    has_audio: bool,
    has_subs: bool,
    trim_start: Option<f64>,
    trim_end: Option<f64>,
) -> Result<PathBuf, String> {
    transcode_or_trim_video_ex(
        app,
        bridge,
        queue,
        job_id,
        ffmpeg_path,
        input_path,
        copy_video,
        copy_audio,
        has_audio,
        has_subs,
        trim_start,
        trim_end,
        "",
        "",
        false,
    )
}

fn transcode_or_trim_video_ex(
    app: &AppHandle,
    bridge: &SharedBridgeStatus,
    queue: &SharedQueue,
    job_id: u64,
    ffmpeg_path: &Path,
    input_path: &Path,
    copy_video: bool,
    copy_audio: bool,
    has_audio: bool,
    has_subs: bool,
    trim_start: Option<f64>,
    trim_end: Option<f64>,
    input_vcodec: &str,
    input_pix_fmt: &str,
    even_dims: bool,
) -> Result<PathBuf, String> {
    let parent = input_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = input_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "Sipsak".to_string());
    let tmp_out = parent.join(format!("{}_bdv_tmp.mp4", stem));
    let final_out = parent.join(format!("{}.mp4", stem));
    let bak = parent.join(format!("{}_orig_bak", stem));
    let has_trim = trim_start.is_some() || trim_end.is_some();

    let do_copy_video = copy_video && !has_trim;
    let do_copy_audio = copy_audio && !has_trim;
    let primary_backend = if do_copy_video {
        gpu_encode::GpuBackend::Cpu
    } else {
        gpu_encode::detect_gpu_backend(ffmpeg_path, false)
    };
    let can_hw_dec = if !do_copy_video && !input_vcodec.is_empty() {
        hardware::build_hardware_profile(ffmpeg_path, Vec::new()).can_hw_decode(input_vcodec)
    } else {
        false
    };
    let allow_zero_copy_cuda = primary_backend == gpu_encode::GpuBackend::Nvenc
        && can_hw_dec
        && input_pix_fmt == "yuv420p"
        && even_dims
        && !do_copy_video;
    if !do_copy_video {
        append_log(
            "INFO",
            &format!(
                "[transcode] encoder={} vcodec={} pix={} hwdec={} zero_copy_cuda={} even_dims={}",
                primary_backend.label(),
                if input_vcodec.is_empty() { "?" } else { input_vcodec },
                if input_pix_fmt.is_empty() { "?" } else { input_pix_fmt },
                can_hw_dec,
                allow_zero_copy_cuda,
                even_dims
            ),
        );
    }

    let stage_text = if has_trim && !copy_video {
        if primary_backend != gpu_encode::GpuBackend::Cpu {
            format!("Kırpılıyor ve H.264'e çevriliyor ({})...", primary_backend.label())
        } else {
            "Kırpılıyor ve H.264'e çevriliyor...".to_string()
        }
    } else if has_trim {
        if primary_backend != gpu_encode::GpuBackend::Cpu {
            format!("Video kırpılıyor ({})...", primary_backend.label())
        } else {
            "Video kırpılıyor...".to_string()
        }
    } else if !copy_video {
        if primary_backend != gpu_encode::GpuBackend::Cpu {
            format!("H.264'e çevriliyor ({})...", primary_backend.label())
        } else {
            "H.264'e çevriliyor...".to_string()
        }
    } else if has_audio && !copy_audio {
        "Ses AAC'ye çevriliyor...".to_string()
    } else {
        "MP4 kapsayıcıya alınıyor...".to_string()
    };

    update_job_progress(app, bridge, queue, job_id, &stage_text, 97.0, "-", "-", true);

    let run_with_mode = |backend: gpu_encode::GpuBackend, zero_copy_cuda: bool| -> Result<(bool, String), String> {
        let mut cmd = silent_cmd(ffmpeg_path);
        cmd.arg("-y");
        if let Some(st) = trim_start {
            cmd.args(["-ss", &format_ffmpeg_secs(st)]);
        }
        if !do_copy_video && backend != gpu_encode::GpuBackend::Cpu {
            let hw_in = gpu_encode::build_hwaccel_input_args(backend, can_hw_dec, zero_copy_cuda);
            cmd.args(&hw_in);
        }
        cmd.arg("-i").arg(input_path);
        if let Some(en) = trim_end {
            let dur = match trim_start {
                Some(st) => (en - st).max(0.1),
                None => en.max(0.1),
            };
            cmd.args(["-t", &format_ffmpeg_secs(dur)]);
        }

        cmd.args(["-map", "0:v:0", "-map", "0:a:0?"]);
        if has_subs {
            cmd.args(["-map", "0:s?"]);
        }

        if do_copy_video {
            cmd.args(["-c:v", "copy"]);
        } else if backend == gpu_encode::GpuBackend::Cpu {
            cmd.args([
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                "21",
                "-pix_fmt",
                "yuv420p",
                "-profile:v",
                "high",
            ]);
            if !even_dims {
                cmd.args(["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2"]);
            }
        } else {
            let enc_args = gpu_encode::build_video_encoder_args_ex(
                backend,
                false,
                21,
                None,
                zero_copy_cuda,
            );
            cmd.args(&enc_args);
            if !zero_copy_cuda && !even_dims {
                cmd.args(["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2"]);
            }
        }

        if has_audio {
            if do_copy_audio {
                cmd.args(["-c:a", "copy"]);
            } else {
                cmd.args(["-c:a", "aac", "-b:a", "192k"]);
            }
        }

        if has_subs {
            cmd.args(["-c:s", "mov_text"]);
        }

        cmd.args(["-movflags", "+faststart"]).arg(&tmp_out);
        run_ffmpeg_cancellable(cmd, queue, job_id)
    };
    let run_once = |backend: gpu_encode::GpuBackend| run_with_mode(backend, false);

    let (mut ok, mut err_raw) = if allow_zero_copy_cuda {
        match run_with_mode(primary_backend, true) {
            Ok((true, msg)) if tmp_out.metadata().map(|m| m.len() > 0).unwrap_or(false) => {
                (true, msg)
            }
            Ok((_, zerr)) => {
                let _ = fs::remove_file(&tmp_out);
                append_log(
                    "WARN",
                    &format!(
                        "[transcode] CUDA zero-copy basarisiz, hibrit GPU deneniyor: {}",
                        tail_utf8(&zerr, 160)
                    ),
                );
                match run_with_mode(primary_backend, false) {
                    Ok(res) => res,
                    Err(e) => {
                        let _ = fs::remove_file(&tmp_out);
                        return Err(e);
                    }
                }
            }
            Err(e) if e == "\u{0130}ptal edildi." => {
                let _ = fs::remove_file(&tmp_out);
                return Err(e);
            }
            Err(ze) => {
                let _ = fs::remove_file(&tmp_out);
                append_log(
                    "WARN",
                    &format!(
                        "[transcode] CUDA zero-copy hata verdi, hibrit GPU deneniyor: {}",
                        ze
                    ),
                );
                match run_with_mode(primary_backend, false) {
                    Ok(res) => res,
                    Err(e) => {
                        let _ = fs::remove_file(&tmp_out);
                        return Err(e);
                    }
                }
            }
        }
    } else {
        match run_once(primary_backend) {
            Ok(res) => res,
            Err(e) => {
                let _ = fs::remove_file(&tmp_out);
                return Err(e);
            }
        }
    };

    let mut ok_size = tmp_out.metadata().map(|m| m.len() > 0).unwrap_or(false);
    if (!ok || !ok_size) && !do_copy_video && primary_backend != gpu_encode::GpuBackend::Cpu {
        let _ = fs::remove_file(&tmp_out);
        append_log(
            "WARN",
            &format!(
                "[transcode] {} başarısız oldu, CPU'ya düşülüyor: {}",
                primary_backend.label(),
                tail_utf8(&err_raw, 180)
            ),
        );
        update_job_progress(
            app,
            bridge,
            queue,
            job_id,
            "GPU başarısız, CPU ile H.264'e çevriliyor...",
            97.0,
            "-",
            "-",
            true,
        );
        let fallback_res = match run_once(gpu_encode::GpuBackend::Cpu) {
            Ok(res) => res,
            Err(e) => {
                let _ = fs::remove_file(&tmp_out);
                return Err(e);
            }
        };
        ok = fallback_res.0;
        err_raw = fallback_res.1;
        ok_size = tmp_out.metadata().map(|m| m.len() > 0).unwrap_or(false);
    }

    if !ok || !ok_size {
        let _ = fs::remove_file(&tmp_out);
        let err_tail = tail_utf8(&err_raw, 300);
        return Err(if err_tail.is_empty() {
            "Video işlenemedi.".to_string()
        } else {
            format!("Video işlenemedi: {}", err_tail)
        });
    }

    if final_out.exists() {
        let _ = fs::remove_file(&bak);
        let _ = fs::rename(&final_out, &bak);
    }

    match fs::rename(&tmp_out, &final_out) {
        Ok(_) => {
            if input_path != final_out.as_path() {
                let _ = fs::remove_file(input_path);
            }
            let _ = fs::remove_file(&bak);
            Ok(final_out)
        }
        Err(e) => {
            if bak.exists() {
                let _ = fs::rename(&bak, &final_out);
            }
            let _ = fs::remove_file(&tmp_out);
            Err(format!("İşlenen dosya taşınamadı: {}", e))
        }
    }
}

fn trim_audio_file(
    app: &AppHandle,
    bridge: &SharedBridgeStatus,
    queue: &SharedQueue,
    job_id: u64,
    ffmpeg_path: &Path,
    input_path: &Path,
    bitrate: &str,
    trim_start: Option<f64>,
    trim_end: Option<f64>,
) -> Result<PathBuf, String> {
    let parent = input_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = input_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "Sipsak".to_string());
    let tmp_out = parent.join(format!("{}_trim_tmp.mp3", stem));
    let bak = parent.join(format!("{}_orig_bak.mp3", stem));

    update_job_progress(
        app,
        bridge,
        queue,
        job_id,
        "Ses kırpılıyor...",
        97.0,
        "-",
        "-",
        true,
    );

    let mut cmd = silent_cmd(ffmpeg_path);
    cmd.arg("-y");
    if let Some(st) = trim_start {
        cmd.args(["-ss", &format_ffmpeg_secs(st)]);
    }
    cmd.arg("-i").arg(input_path);
    if let Some(en) = trim_end {
        let dur = match trim_start {
            Some(st) => (en - st).max(0.1),
            None => en.max(0.1),
        };
        cmd.args(["-t", &format_ffmpeg_secs(dur)]);
    }
    cmd.args(["-vn", "-c:a", "libmp3lame", "-b:a", bitrate])
        .arg(&tmp_out);

    let (ok, err_raw) = match run_ffmpeg_cancellable(cmd, queue, job_id) {
        Ok(res) => res,
        Err(e) => {
            let _ = fs::remove_file(&tmp_out);
            return Err(e);
        }
    };

    let ok_size = tmp_out.metadata().map(|m| m.len() > 0).unwrap_or(false);
    if !ok || !ok_size {
        let _ = fs::remove_file(&tmp_out);
        let err_tail = tail_utf8(&err_raw, 260);
        return Err(if err_tail.is_empty() {
            "Ses kırpılamadı.".to_string()
        } else {
            format!("Ses kırpılamadı: {}", err_tail)
        });
    }

    let _ = fs::remove_file(&bak);
    let _ = fs::rename(input_path, &bak);
    match fs::rename(&tmp_out, input_path) {
        Ok(_) => {
            let _ = fs::remove_file(&bak);
            Ok(input_path.to_path_buf())
        }
        Err(e) => {
            if bak.exists() {
                let _ = fs::rename(&bak, input_path);
            }
            let _ = fs::remove_file(&tmp_out);
            Err(format!("Kırpılan ses taşınamadı: {}", e))
        }
    }
}

fn normalize_compress_preset(raw: Option<&str>) -> String {
    match raw.unwrap_or("crf28").trim() {
        "crf23" => "crf23".to_string(),
        "crf27" => "crf27".to_string(),
        "crf28" => "crf28".to_string(),
        "crf32" => "crf32".to_string(),
        "crf23_1080" => "crf23_1080".to_string(),
        "crf27_1080" => "crf27_1080".to_string(),
        "crf28_1080" => "crf28_1080".to_string(),
        "crf32_1080" => "crf32_1080".to_string(),
        "target_mb" => "target_mb".to_string(),
        _ => "crf28".to_string(),
    }
}

fn normalize_compress_mb(raw: Option<f64>) -> u32 {
    match raw {
        Some(v) if v.is_finite() => v.round().clamp(2.0, 10240.0) as u32,
        _ => 50,
    }
}

fn normalize_compress_codec(raw: Option<&str>) -> String {
    match raw.unwrap_or("h264").trim().to_ascii_lowercase().as_str() {
        "h265" | "hevc" | "x265" => "h265".to_string(),
        _ => "h264".to_string(),
    }
}

fn build_even_scale_filter(max_short_side: Option<u32>, orig_w: u32, orig_h: u32) -> String {
    if let Some(cap) = max_short_side {
        let short = match (orig_w, orig_h) {
            (0, h) => h,
            (w, 0) => w,
            (w, h) => w.min(h),
        };
        if short > cap {
            if orig_w > 0 && orig_h > 0 && orig_h > orig_w {
                return format!("scale=min({}\\,iw):-2:flags=lanczos,scale=trunc(iw/2)*2:trunc(ih/2)*2", cap);
            }
            return format!("scale=-2:min({}\\,ih):flags=lanczos,scale=trunc(iw/2)*2:trunc(ih/2)*2", cap);
        }
    }
    "scale=trunc(iw/2)*2:trunc(ih/2)*2".to_string()
}

fn plan_target_mb_encode(
    orig_w: u32,
    orig_h: u32,
    orig_fps: f64,
    video_kbps: u32,
    codec: &str,
) -> (Option<u32>, Option<u32>, &'static str, f64) {
    let w = if orig_w > 0 { orig_w as f64 } else { 1280.0 };
    let h = if orig_h > 0 { orig_h as f64 } else { 720.0 };
    let src_fps = if orig_fps > 1.0 { orig_fps } else { 30.0 };
    let eff_mult = if codec == "h265" { 1.55 } else { 1.0 };

    let calc_bpp = |cw: f64, ch: f64, cfps: f64| -> f64 {
        ((video_kbps as f64) * 1000.0 * eff_mult) / (cw * ch * cfps.max(1.0))
    };

    let scale_dims = |cap: u32| -> (f64, f64) {
        let short = w.min(h);
        if short <= cap as f64 {
            return (w, h);
        }
        let ratio = (cap as f64) / short;
        (w * ratio, h * ratio)
    };

    let mut chosen_short: Option<u32> = None;
    let mut chosen_fps: Option<u32> = None;
    let mut eff_bpp = calc_bpp(w, h, src_fps);

    if eff_bpp < 0.045 && src_fps > 35.0 {
        chosen_fps = Some(30);
        eff_bpp = calc_bpp(w, h, 30.0);
    }

    let fps_now = chosen_fps.map(|f| f as f64).unwrap_or(src_fps);
    for cap in [720u32, 540, 480, 360] {
        if eff_bpp >= 0.045 {
            break;
        }
        if w.min(h) > cap as f64 {
            let (nw, nh) = scale_dims(cap);
            chosen_short = Some(cap);
            eff_bpp = calc_bpp(nw, nh, fps_now);
        }
    }

    let preset = if eff_bpp < 0.085 { "slow" } else { "medium" };
    (chosen_short, chosen_fps, preset, eff_bpp)
}

fn is_video_file_ext(path: &Path) -> bool {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
    {
        Some(ext) => matches!(ext.as_str(), "mp4" | "mkv" | "webm" | "mov" | "m4v" | "avi"),
        None => false,
    }
}

fn probe_duration_secs(ffprobe_path: &Path, input_path: &Path) -> Option<f64> {
    if !ffprobe_path.exists() || !input_path.exists() {
        return None;
    }
    let out = silent_cmd(ffprobe_path)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(input_path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    let secs: f64 = s.trim().parse().ok()?;
    if secs.is_finite() && secs > 0.1 {
        Some(secs)
    } else {
        None
    }
}

fn probe_has_audio_stream(ffprobe_path: &Path, input_path: &Path) -> bool {
    if !ffprobe_path.exists() || !input_path.exists() {
        return false;
    }
    silent_cmd(ffprobe_path)
        .args([
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=index",
            "-of",
            "csv=p=0",
        ])
        .arg(input_path)
        .output()
        .map(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty())
        .unwrap_or(false)
}

fn extract_video_path_from_msg(msg: &str) -> Option<PathBuf> {
    let bytes = msg.as_bytes();
    for i in 0..bytes.len().saturating_sub(2) {
        if bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && (bytes[i + 2] == b'\\' || bytes[i + 2] == b'/')
        {
            let tail = &msg[i..];
            let end_cut = tail.find('|').unwrap_or(tail.len());
            let mut cand = tail[..end_cut]
                .trim()
                .trim_matches('"')
                .trim_matches('\'')
                .to_string();
            if !cand.is_empty() {
                let p = PathBuf::from(&cand);
                if p.is_file() && is_video_file_ext(&p) {
                    return Some(p);
                }
            }
            while let Some(ch) = cand.chars().last() {
                if ch == '.'
                    || ch == ')'
                    || ch == ']'
                    || ch == ','
                    || ch == ';'
                    || ch.is_whitespace()
                {
                    cand.pop();
                    let p = PathBuf::from(&cand);
                    if p.is_file() && is_video_file_ext(&p) {
                        return Some(p);
                    }
                } else {
                    break;
                }
            }
            let lower = tail[..end_cut].to_ascii_lowercase();
            for ext in [".mp4", ".mkv", ".webm", ".mov", ".m4v"] {
                if let Some(pos) = lower.rfind(ext) {
                    let sub = &tail[..pos + ext.len()];
                    let p = PathBuf::from(sub.trim());
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }
        }
    }
    None
}

fn find_newest_video_since(dir: &Path, since: std::time::SystemTime) -> Option<PathBuf> {
    let cutoff = since
        .checked_sub(std::time::Duration::from_secs(3))
        .unwrap_or(since);
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() || !is_video_file_ext(&p) {
            continue;
        }
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name.contains("_bdv_tmp") || name.contains("_cmp_tmp") || name.contains("_orig_bak") {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if let Ok(mtime) = meta.modified() {
                if mtime >= cutoff {
                    match &best {
                        Some((best_t, _)) if mtime <= *best_t => {}
                        _ => best = Some((mtime, p)),
                    }
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

fn compress_video_after_download(
    app: &AppHandle,
    bridge: &SharedBridgeStatus,
    queue: &SharedQueue,
    job_id: u64,
    input_path: &Path,
    preset: &str,
    target_mb: u32,
    codec: &str,
) -> Result<(PathBuf, String), String> {
    let tool_dir = find_tool_dir().ok_or_else(|| "ffmpeg/ffprobe bulunamadı.".to_string())?;
    let ffmpeg_path = tool_dir.join("ffmpeg.exe");
    let ffprobe_path = tool_dir.join("ffprobe.exe");
    if !ffmpeg_path.exists() {
        return Err("ffmpeg.exe bulunamadı.".to_string());
    }

    let orig_bytes = fs::metadata(input_path)
        .map_err(|e| format!("Dosya bilgisi okunamadı: {}", e))?
        .len();
    if orig_bytes == 0 {
        return Err("İndirilen video dosyası boş.".to_string());
    }

    if is_shutting_down(queue) {
        return Err("Uygulama kapat\u{0131}l\u{0131}yor.".to_string());
    }
    set_resume_video_path(queue, job_id, input_path);
    let _compress_guard = acquire_compress_slot(app, bridge, queue, job_id)?;
    get_compress_cancel().reset();
    if is_shutting_down(queue) {
        return Err("Uygulama kapat\u{0131}l\u{0131}yor.".to_string());
    }
    if is_job_cancelled(queue, job_id) {
        return Err("\u{0130}ptal edildi.".to_string());
    }

    let preset_norm = normalize_compress_preset(Some(preset));
    let codec_norm = normalize_compress_codec(Some(codec));
    let use_h265 = codec_norm == "h265";
    let mb_norm = target_mb.clamp(2, 10240);
    let parent = input_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = input_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "Sipsak".to_string());
    let final_out = parent.join(format!("{}.mp4", stem));
    let ts = now_secs();
    let tmp_out = parent.join(format!("{}_cmp_tmp_{}.mp4", stem, ts));
    let bak = parent.join(format!("{}_cmp_bak_{}", stem, ts));
    let probed_meta = probe_video_meta(&ffprobe_path, input_path).unwrap_or_default();
    let has_audio = probed_meta.acodec.is_some() || probe_has_audio_stream(&ffprobe_path, input_path);
    let orig_mb = (orig_bytes as f64) / (1024.0 * 1024.0);
    let mut adj_notes: Vec<String> = Vec::new();
    if use_h265 {
        adj_notes.push("H.265".to_string());
    }
    let gpu_backend = gpu_encode::detect_gpu_backend(&ffmpeg_path, use_h265);
    let mut used_backend = gpu_backend;

    if preset_norm == "target_mb" {
        let target_bytes = (mb_norm as u64).saturating_mul(1024 * 1024);
        if orig_bytes <= target_bytes {
            return Ok((
                input_path.to_path_buf(),
                format!("Sıkıştırma gerekmedi ({:.1} MB ≤ {} MB)", orig_mb, mb_norm),
            ));
        }
        let dur = probe_duration_secs(&ffprobe_path, input_path)
            .ok_or_else(|| "Video süresi okunamadı (ffprobe).".to_string())?;
        let total_kbps = ((mb_norm as f64) * 8192.0 * 0.93) / dur;
        let audio_kbps: u32 = if !has_audio {
            0
        } else if total_kbps >= 1200.0 {
            128
        } else if total_kbps >= 600.0 {
            96
        } else if total_kbps >= 280.0 {
            64
        } else {
            48
        };
        let video_kbps = (total_kbps - audio_kbps as f64).floor().max(50.0) as u32;
        let maxrate_kbps = ((video_kbps as f64) * 1.25).round() as u32;
        let bufsize_kbps = video_kbps.saturating_mul(2);

        let (scale_cap, fps_cap, enc_preset, eff_bpp) = plan_target_mb_encode(
            probed_meta.width,
            probed_meta.height,
            probed_meta.fps,
            video_kbps,
            &codec_norm,
        );
        let vf_filter = build_even_scale_filter(scale_cap, probed_meta.width, probed_meta.height);
        if let Some(sc) = scale_cap {
            adj_notes.push(format!("{}p", sc));
        }
        if let Some(fc) = fps_cap {
            adj_notes.push(format!("{}fps", fc));
        }
        append_log(
            "INFO",
            &format!(
                "[cmp] hedef={}MB dur={:.1}s {}x{}@{:.1}fps -> {}k video / {}k audio codec={} backend={} scale={:?} fps={:?} preset={} eff_bpp={:.3}",
                mb_norm, dur, probed_meta.width, probed_meta.height, probed_meta.fps,
                video_kbps, audio_kbps, codec_norm, gpu_backend.label(), scale_cap, fps_cap, enc_preset, eff_bpp
            ),
        );

        let codec_label = if use_h265 { "H.265" } else { "H.264" };
        let run_cpu_2pass = || -> Result<(), String> {
            let pass_prefix = std::env::temp_dir().join(format!("sipsak_pass_{}_{}", job_id, ts));
            let pass_log_str = pass_prefix.to_string_lossy().to_string();
            let cleanup_pass = || {
                let _ = fs::remove_file(format!("{}-0.log", pass_log_str));
                let _ = fs::remove_file(format!("{}-0.log.mbtree", pass_log_str));
                let _ = fs::remove_file(format!("{}.log", pass_log_str));
                let _ = fs::remove_file(format!("{}.log.cutree", pass_log_str));
            };

            update_job_progress(
                app,
                bridge,
                queue,
                job_id,
                &format!("Sıkıştırılıyor ({} MB {} • CPU 1/2)...", mb_norm, codec_label),
                98.0,
                "-",
                "-",
                true,
            );
            let mut p1 = silent_cmd(&ffmpeg_path);
            p1.arg("-y").arg("-i").arg(input_path).args(["-map", "0:v:0"]);
            if use_h265 {
                let x265_p1 = format!("pass=1:stats={}:log-level=error", pass_log_str.replace('\\', "/").replace(':', "\\:"));
                p1.args([
                    "-c:v", "libx265",
                    "-preset", enc_preset,
                    "-b:v", &format!("{}k", video_kbps),
                    "-maxrate", &format!("{}k", maxrate_kbps),
                    "-bufsize", &format!("{}k", bufsize_kbps),
                    "-x265-params", &x265_p1,
                    "-pix_fmt", "yuv420p",
                    "-vf", &vf_filter,
                ]);
            } else {
                p1.args([
                    "-c:v", "libx264",
                    "-preset", enc_preset,
                    "-b:v", &format!("{}k", video_kbps),
                    "-maxrate", &format!("{}k", maxrate_kbps),
                    "-bufsize", &format!("{}k", bufsize_kbps),
                    "-pix_fmt", "yuv420p",
                    "-vf", &vf_filter,
                    "-pass", "1",
                    "-passlogfile", &pass_log_str,
                ]);
            }
            if let Some(fc) = fps_cap {
                p1.args(["-r", &fc.to_string()]);
            }
            p1.args(["-an", "-f", "null", "NUL"]);
            let (ok1, err1) = match run_ffmpeg_cancellable(p1, queue, job_id) {
                Ok(r) => r,
                Err(e) => {
                    cleanup_pass();
                    return Err(e);
                }
            };
            if !ok1 {
                cleanup_pass();
                return Err(format!("1. geçiş hatası: {}", tail_utf8(&err1, 240)));
            }

            update_job_progress(
                app,
                bridge,
                queue,
                job_id,
                &format!("Sıkıştırılıyor ({} MB {} • CPU 2/2)...", mb_norm, codec_label),
                99.0,
                "-",
                "-",
                true,
            );
            let mut p2 = silent_cmd(&ffmpeg_path);
            p2.arg("-y").arg("-i").arg(input_path).args(["-map", "0:v:0", "-map", "0:a:0?"]);
            if use_h265 {
                let x265_p2 = format!("pass=2:stats={}:log-level=error", pass_log_str.replace('\\', "/").replace(':', "\\:"));
                p2.args([
                    "-c:v", "libx265",
                    "-tag:v", "hvc1",
                    "-preset", enc_preset,
                    "-b:v", &format!("{}k", video_kbps),
                    "-maxrate", &format!("{}k", maxrate_kbps),
                    "-bufsize", &format!("{}k", bufsize_kbps),
                    "-x265-params", &x265_p2,
                    "-pix_fmt", "yuv420p",
                    "-vf", &vf_filter,
                ]);
            } else {
                p2.args([
                    "-c:v", "libx264",
                    "-preset", enc_preset,
                    "-b:v", &format!("{}k", video_kbps),
                    "-maxrate", &format!("{}k", maxrate_kbps),
                    "-bufsize", &format!("{}k", bufsize_kbps),
                    "-pix_fmt", "yuv420p",
                    "-vf", &vf_filter,
                    "-pass", "2",
                    "-passlogfile", &pass_log_str,
                ]);
            }
            if let Some(fc) = fps_cap {
                p2.args(["-r", &fc.to_string()]);
            }
            if has_audio {
                p2.args(["-c:a", "aac", "-b:a", &format!("{}k", audio_kbps)]);
            }
            p2.args(["-movflags", "+faststart"]).arg(&tmp_out);
            let (ok2, err2) = match run_ffmpeg_cancellable(p2, queue, job_id) {
                Ok(r) => r,
                Err(e) => {
                    cleanup_pass();
                    let _ = fs::remove_file(&tmp_out);
                    return Err(e);
                }
            };
            cleanup_pass();
            if !ok2 || !tmp_out.exists() {
                let _ = fs::remove_file(&tmp_out);
                return Err(format!("2. geçiş hatası: {}", tail_utf8(&err2, 240)));
            }
            Ok(())
        };

        if gpu_backend != gpu_encode::GpuBackend::Cpu {
            update_job_progress(
                app,
                bridge,
                queue,
                job_id,
                &format!("Sıkıştırılıyor ({} MB {} • {})...", mb_norm, codec_label, gpu_backend.label()),
                98.0,
                "-",
                "-",
                true,
            );
            let mut gcmd = silent_cmd(&ffmpeg_path);
            gcmd.arg("-y").arg("-i").arg(input_path).args(["-map", "0:v:0", "-map", "0:a:0?"]);
            let enc_args = gpu_encode::build_video_encoder_args(gpu_backend, use_h265, 28, Some(video_kbps));
            gcmd.args(&enc_args);
            gcmd.args(["-vf", &vf_filter]);
            if let Some(fc) = fps_cap {
                gcmd.args(["-r", &fc.to_string()]);
            }
            if has_audio {
                gcmd.args(["-c:a", "aac", "-b:a", &format!("{}k", audio_kbps)]);
            }
            gcmd.args(["-movflags", "+faststart"]).arg(&tmp_out);
            let (gok, gerr) = match run_ffmpeg_cancellable(gcmd, queue, job_id) {
                Ok(r) => r,
                Err(e) => {
                    let _ = fs::remove_file(&tmp_out);
                    return Err(e);
                }
            };
            let gok_size = tmp_out.metadata().map(|m| m.len() > 0).unwrap_or(false);
            if !gok || !gok_size {
                let _ = fs::remove_file(&tmp_out);
                append_log(
                    "WARN",
                    &format!(
                        "[cmp] {} başarısız oldu, CPU 2 geçişe düşülüyor: {}",
                        gpu_backend.label(),
                        tail_utf8(&gerr, 180)
                    ),
                );
                used_backend = gpu_encode::GpuBackend::Cpu;
                run_cpu_2pass()?;
                if enc_preset == "slow" {
                    adj_notes.push("kalite modu".to_string());
                }
            }
        } else {
            used_backend = gpu_encode::GpuBackend::Cpu;
            run_cpu_2pass()?;
            if enc_preset == "slow" {
                adj_notes.push("kalite modu".to_string());
            }
        }
    } else {
        // SIPSAK_SMART_CMP_BLOCK
        let downscale_to_1080 = preset_norm.ends_with("_1080");
        let base_preset = preset_norm
            .strip_suffix("_1080")
            .unwrap_or(preset_norm.as_str());
        let crf_num: u8 = match base_preset {
            "crf23" => 23,
            "crf27" => 27,
            "crf32" => 32,
            _ => 28,
        };
        let codec_label = if use_h265 { "H.265" } else { "H.264" };
        let ffprobe_name = if cfg!(target_os = "windows") { "ffprobe.exe" } else { "ffprobe" };
        let ffprobe_path = if ffmpeg_path.parent().map(|p| !p.as_os_str().is_empty()).unwrap_or(false) {
            ffmpeg_path.with_file_name(ffprobe_name)
        } else {
            PathBuf::from(ffprobe_name)
        };
        let cancel_h = get_compress_cancel();
        cancel_h.reset();
        append_log(
            "INFO",
            &format!(
                "[cmp] smart crf={} codec={} downscale_1080={}",
                crf_num, codec_norm, downscale_to_1080
            ),
        );
        let outcome = gpu_encode::run_smart_compress_to_temp(
            &ffmpeg_path,
            &ffprobe_path,
            input_path,
            &tmp_out,
            crf_num,
            use_h265,
            downscale_to_1080,
            cancel_h,
            |prog| {
                { use tauri::Emitter as _; let _ = app.emit("compress-progress", &prog); }
                let eta_str = match prog.eta_sec {
                    Some(s) if s >= 60 => format!("{} dk {} sn", s / 60, s % 60),
                    Some(s) => format!("{} sn", s),
                    None => "-".to_string(),
                };
                let stage_lbl = format!(
                    "S\u{0131}k\u{0131}\u{015f}t\u{0131}r\u{0131}l\u{0131}yor ({} CRF {} \u{2022} {})...",
                    codec_label, crf_num, prog.encoder
                );
                update_job_progress(
                    app,
                    bridge,
                    queue,
                    job_id,
                    &stage_lbl,
                    prog.pct as f32,
                    &prog.speed,
                    &eta_str,
                    false,
                );
            },
        )?;
        used_backend = outcome.backend();
        if outcome.kept_original {
            return Ok((input_path.to_path_buf(), outcome.message));
        }
    }

    let new_bytes = fs::metadata(&tmp_out).map(|m| m.len()).unwrap_or(0);
    if new_bytes == 0 {
        let _ = fs::remove_file(&tmp_out);
        return Err("Sıkıştırılmış dosya boş oluştu.".to_string());
    }

    let new_mb = (new_bytes as f64) / (1024.0 * 1024.0);
    if new_bytes >= orig_bytes {
        let _ = fs::remove_file(&tmp_out);
        return Ok((
            input_path.to_path_buf(),
            format!("Orijinal daha küçük, korundu ({:.1} MB)", orig_mb),
        ));
    }

    if final_out.exists() {
        let _ = fs::remove_file(&bak);
        let _ = fs::rename(&final_out, &bak);
    }
    match fs::rename(&tmp_out, &final_out) {
        Ok(_) => {
            if input_path != final_out.as_path() {
                let _ = fs::remove_file(input_path);
            }
            let _ = fs::remove_file(&bak);
            adj_notes.push(used_backend.label().to_string());
            let adj_suffix = if adj_notes.is_empty() {
                String::new()
            } else {
                format!(", {}", adj_notes.join(" • "))
            };
            Ok((
                final_out,
                format!("Sıkıştırıldı ({:.1} MB → {:.1} MB{})", orig_mb, new_mb, adj_suffix),
            ))
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp_out);
            if bak.exists() && !final_out.exists() {
                let _ = fs::rename(&bak, &final_out);
            }
            Err(format!("Sıkıştırılan dosya kaydedilemedi: {}", e))
        }
    }
}

fn run_download_local(
    app: &AppHandle,
    bridge: &SharedBridgeStatus,
    queue: &SharedQueue,
    job_id: u64,
    opts: &DownloadOptions,
) -> Result<String, String> {
    let started_at = std::time::SystemTime::now();
    let msg = run_download_local_inner(app, bridge, queue, job_id, opts)?;
    if opts.compress_enabled && normalize_format(&opts.format) == "video" {
        let target_path = extract_video_path_from_msg(&msg)
            .or_else(|| find_newest_video_since(&media_output_dir("video"), started_at));
        match target_path {
            Some(path) => {
                match compress_video_after_download(
                    app,
                    bridge,
                    queue,
                    job_id,
                    &path,
                    &opts.compress_preset,
                    opts.compress_target_mb,
                    &opts.compress_codec,
                ) {
                    Ok((_, note)) => {
                        append_log("INFO", &format!("[{}] (#{}) {}", opts.source, job_id, note));
                        return Ok(format!("{} | {}", msg, note));
                    }
                    Err(e) if e == "İptal edildi." => {
                        return Err(e);
                    }
                    Err(e) => {
                        append_log(
                            "WARN",
                            &format!(
                                "[{}] (#{}) Sıkıştırma atlandı (orijinal korundu): {}",
                                opts.source, job_id, e
                            ),
                        );
                        return Ok(format!(
                            "{} | Sıkıştırma atlandı (orijinal korundu): {}",
                            msg, e
                        ));
                    }
                }
            }
            None => {
                append_log(
                    "WARN",
                    &format!(
                        "[{}] (#{}) Sıkıştırma için video dosyası bulunamadı.",
                        opts.source, job_id
                    ),
                );
            }
        }
    }
    Ok(msg)
}

struct MusicMeta {
    title: String,
    artist: String,
    album: String,
    duration_sec: u64,
    cover_url: String,
}

fn is_music_stream_url(raw: &str) -> bool {
    let low = raw.trim().to_ascii_lowercase();
    low.contains("://open.spotify.com/") || low.contains("://music.apple.com/")
}

fn music_set_progress(
    bridge: &SharedBridgeStatus,
    queue: &SharedQueue,
    job_id: u64,
    stage: &str,
    pct: f32,
) {
    let clamped = pct.clamp(0.0, 100.0);
    if let Ok(mut b) = bridge.lock() {
        b.stage = stage.to_string();
        b.percent = clamped;
        b.speed.clear();
        b.eta.clear();
    }
    if let Ok(mut q) = queue.inner.lock() {
        if let Some(item) = q.items.iter_mut().find(|it| it.id == job_id) {
            item.stage = stage.to_string();
            item.percent = clamped;
            item.speed.clear();
            item.eta.clear();
        }
    }
}

fn curl_fetch_text(url: &str) -> Result<String, String> {
    let out = silent_cmd("curl.exe")
        .args([
            "-fsSL",
            "--max-time",
            "12",
            "-A",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            url,
        ])
        .output()
        .map_err(|e| format!("curl.exe çalıştırılamadı: {}", e))?;
    if !out.status.success() {
        return Err(format!("HTTP hatası ({})", url));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn curl_download_file(url: &str, dest: &Path) -> bool {
    if url.trim().is_empty() {
        return false;
    }
    let ok = silent_cmd("curl.exe")
        .args([
            "-fsSL",
            "--max-time",
            "15",
            "-A",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            "-o",
            &dest.to_string_lossy(),
            url,
        ])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    ok && fs::metadata(dest).map(|m| m.len() > 512).unwrap_or(false)
}

fn upgrade_cover_url(raw: &str) -> String {
    let u = raw.trim();
    if u.contains("i.scdn.co/image/") {
        return u
            .replace("ab67616d000011eb", "ab67616d0000b273")
            .replace("ab67616d00004851", "ab67616d0000b273");
    }
    if u.contains("mzstatic.com/image/thumb/") {
        if let Some(pos) = u.rfind('/') {
            let tail = &u[pos + 1..];
            if let Some(dot) = tail.rfind('.') {
                let stem = &tail[..dot];
                let ext = &tail[dot..];
                if stem.ends_with("bb") && stem.contains('x') {
                    return format!("{}/1000x1000bb{}", &u[..pos], ext);
                }
            }
        }
    }
    u.to_string()
}

fn decode_html_entities(input: &str) -> String {
    let mut s = input
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">");
    while let Some(start) = s.find("&#") {
        let rest = &s[start + 2..];
        let Some(semi) = rest.find(';') else { break };
        if semi == 0 || semi > 8 {
            break;
        }
        let code_str = &rest[..semi];
        let ch_opt = if let Some(hex) = code_str.strip_prefix('x').or_else(|| code_str.strip_prefix('X')) {
            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
        } else {
            code_str.parse::<u32>().ok().and_then(char::from_u32)
        };
        if let Some(ch) = ch_opt {
            s.replace_range(start..start + 2 + semi + 1, &ch.to_string());
        } else {
            break;
        }
    }
    s
}

fn extract_tag_attr(tag: &str, attr_name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let needle_eq = format!("{}=", attr_name.to_ascii_lowercase());
    let mut off = 0;
    while let Some(rel) = lower[off..].find(&needle_eq) {
        let idx = off + rel;
        let prev_ok = idx == 0
            || lower.as_bytes()[idx - 1].is_ascii_whitespace()
            || lower.as_bytes()[idx - 1] == b'<';
        if prev_ok {
            let val_start = idx + needle_eq.len();
            let rest = &tag[val_start..];
            let mut chars = rest.chars();
            let quote = chars.next()?;
            if quote == '"' || quote == '\'' {
                let inner = &rest[quote.len_utf8()..];
                let end = inner.find(quote)?;
                return Some(decode_html_entities(&inner[..end]));
            }
        }
        off = idx + needle_eq.len();
    }
    None
}

fn extract_meta_content(html: &str, prop_name: &str) -> Option<String> {
    let target = prop_name.to_ascii_lowercase();
    let lower = html.to_ascii_lowercase();
    let mut off = 0;
    while let Some(rel) = lower[off..].find("<meta") {
        let start = off + rel;
        let Some(end_rel) = html[start..].find('>') else { break };
        let tag = &html[start..start + end_rel + 1];
        let p = extract_tag_attr(tag, "property").or_else(|| extract_tag_attr(tag, "name"));
        if p.as_deref().map(|v| v.to_ascii_lowercase() == target).unwrap_or(false) {
            if let Some(val) = extract_tag_attr(tag, "content") {
                if !val.trim().is_empty() {
                    return Some(val.trim().to_string());
                }
            }
        }
        off = start + end_rel + 1;
    }
    None
}

fn extract_json_str(src: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\"", key);
    let mut off = 0;
    while let Some(rel) = src[off..].find(&needle) {
        let after_key = off + rel + needle.len();
        let rest = src[after_key..].trim_start();
        if let Some(after_colon) = rest.strip_prefix(':') {
            let val_part = after_colon.trim_start();
            if let Some(inner) = val_part.strip_prefix('"') {
                let mut out = String::new();
                let mut chars = inner.chars();
                while let Some(ch) = chars.next() {
                    if ch == '"' {
                        return Some(out);
                    }
                    if ch == '\\' {
                        match chars.next() {
                            Some('"') => out.push('"'),
                            Some('\\') => out.push('\\'),
                            Some('/') => out.push('/'),
                            Some('n') => out.push('\n'),
                            Some('r') => out.push('\r'),
                            Some('t') => out.push('\t'),
                            Some('u') => {
                                let mut hex = String::with_capacity(4);
                                for _ in 0..4 {
                                    if let Some(h) = chars.next() {
                                        hex.push(h);
                                    }
                                }
                                if let Ok(code) = u32::from_str_radix(&hex, 16) {
                                    if let Some(uch) = char::from_u32(code) {
                                        out.push(uch);
                                    }
                                }
                            }
                            Some(other) => out.push(other),
                            None => break,
                        }
                    } else {
                        out.push(ch);
                    }
                }
            }
        }
        off = after_key;
    }
    None
}

fn extract_json_u64(src: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{}\"", key);
    let mut off = 0;
    while let Some(rel) = src[off..].find(&needle) {
        let after_key = off + rel + needle.len();
        let rest = src[after_key..].trim_start();
        if let Some(after_colon) = rest.strip_prefix(':') {
            let val_part = after_colon.trim_start().trim_start_matches('"');
            let digits: String = val_part.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty() {
                if let Ok(n) = digits.parse::<u64>() {
                    return Some(n);
                }
            }
        }
        off = after_key;
    }
    None
}

fn extract_spotify_embed_artists(html: &str) -> Vec<String> {
    let Some(pos) = html.find("\"artists\":[") else {
        return Vec::new();
    };
    let rest = &html[pos + "\"artists\":".len()..];
    let mut depth = 0i32;
    let mut end_idx = None;
    for (i, ch) in rest.char_indices() {
        if ch == '[' {
            depth += 1;
        } else if ch == ']' {
            depth -= 1;
            if depth == 0 {
                end_idx = Some(i + 1);
                break;
            }
        }
    }
    let slice = match end_idx {
        Some(e) => &rest[..e],
        None => return Vec::new(),
    };
    let mut artists = Vec::new();
    let mut off = 0;
    while let Some(rel) = slice[off..].find("\"name\"") {
        let sub = &slice[off + rel..];
        if let Some(name) = extract_json_str(sub, "name") {
            let trimmed = name.trim();
            if !trimmed.is_empty() && !artists.iter().any(|a: &String| a.eq_ignore_ascii_case(trimmed)) {
                artists.push(trimmed.to_string());
            }
        }
        off += rel + 6;
    }
    artists
}

fn parse_spotify_track_id(url: &str) -> Option<String> {
    let idx = url.find("/track/")?;
    let after = &url[idx + "/track/".len()..];
    let id: String = after.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    if id.len() >= 10 { Some(id) } else { None }
}

fn parse_apple_track_id(url: &str) -> Option<String> {
    if let Some((_, query)) = url.split_once('?') {
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if k == "i" {
                    let digits: String = v.chars().take_while(|c| c.is_ascii_digit()).collect();
                    if !digits.is_empty() {
                        return Some(digits);
                    }
                }
            }
        }
    }
    if let Some(idx) = url.find("/song/") {
        let path_part = url[idx + "/song/".len()..].split('?').next().unwrap_or("");
        let last = path_part.trim_end_matches('/').rsplit('/').next().unwrap_or("");
        if !last.is_empty() && last.chars().all(|c| c.is_ascii_digit()) {
            return Some(last.to_string());
        }
    }
    None
}

fn fetch_spotify_meta(url: &str) -> Result<MusicMeta, String> {
    let track_id = parse_spotify_track_id(url).ok_or_else(|| {
        "Spotify için tek bir şarkı linki (/track/...) yapıştır veya şarkıyı tarayıcıda çalıp ses ikonunun yanındaki İndir butonuna tıkla.".to_string()
    })?;

    let mut meta = MusicMeta {
        title: String::new(),
        artist: String::new(),
        album: String::new(),
        duration_sec: 0,
        cover_url: String::new(),
    };

    let oembed_url = format!(
        "https://open.spotify.com/oembed?url=https://open.spotify.com/track/{}",
        track_id
    );
    if let Ok(raw) = curl_fetch_text(&oembed_url) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(t) = v.get("title").and_then(|x| x.as_str()) {
                meta.title = t.trim().to_string();
            }
            if let Some(img) = v.get("thumbnail_url").and_then(|x| x.as_str()) {
                meta.cover_url = img.trim().to_string();
            }
        }
    }

    let embed_url = format!("https://open.spotify.com/embed/track/{}", track_id);
    if let Ok(html) = curl_fetch_text(&embed_url) {
        if meta.title.is_empty() {
            if let Some(t) = extract_json_str(&html, "name").or_else(|| extract_json_str(&html, "title")) {
                meta.title = t.trim().to_string();
            }
        }
        let artists = extract_spotify_embed_artists(&html);
        if !artists.is_empty() {
            meta.artist = artists.join(", ");
        } else if let Some(sub) = extract_json_str(&html, "subtitle") {
            meta.artist = sub.trim().to_string();
        }
        if let Some(ms) = extract_json_u64(&html, "duration") {
            if ms >= 5000 {
                meta.duration_sec = ms / 1000;
            }
        }
    }

    if meta.title.is_empty() || meta.artist.is_empty() || meta.cover_url.is_empty() {
        let track_url = format!("https://open.spotify.com/track/{}", track_id);
        if let Ok(html) = curl_fetch_text(&track_url) {
            if meta.title.is_empty() {
                if let Some(t) = extract_meta_content(&html, "og:title") {
                    meta.title = t.split(" - song").next().unwrap_or(&t).trim().to_string();
                }
            }
            if meta.cover_url.is_empty() {
                if let Some(img) = extract_meta_content(&html, "og:image") {
                    meta.cover_url = img;
                }
            }
            if meta.artist.is_empty() {
                if let Some(desc) = extract_meta_content(&html, "og:description") {
                    let parts: Vec<&str> = desc.split('·').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
                    if parts.len() >= 2 {
                        let first_low = parts[0].to_ascii_lowercase();
                        if first_low.contains("listen to") || first_low == "song" || first_low == "şarkı" {
                            meta.artist = parts[1].to_string();
                        } else {
                            meta.artist = parts[0].to_string();
                        }
                    }
                }
            }
        }
    }

    if meta.title.is_empty() {
        return Err("Spotify şarkı bilgisi alınamadı. Şarkıyı tarayıcıda çalıp ses ikonunun yanındaki İndir butonunu deneyebilirsin.".to_string());
    }
    Ok(meta)
}

fn fetch_apple_meta(url: &str) -> Result<MusicMeta, String> {
    let track_id = parse_apple_track_id(url).ok_or_else(|| {
        "Apple Music için tek bir şarkı linki yapıştır veya şarkıyı tarayıcıda çalıp ses ikonunun yanındaki İndir butonuna tıkla.".to_string()
    })?;

    let mut meta = MusicMeta {
        title: String::new(),
        artist: String::new(),
        album: String::new(),
        duration_sec: 0,
        cover_url: String::new(),
    };

    for endpoint in [
        format!("https://itunes.apple.com/lookup?id={}&entity=song", track_id),
        format!("https://itunes.apple.com/lookup?id={}&entity=song&country=tr", track_id),
    ] {
        if let Ok(raw) = curl_fetch_text(&endpoint) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(item) = v.get("results").and_then(|x| x.as_array()).and_then(|a| a.first()) {
                    meta.title = item.get("trackName").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                    meta.artist = item.get("artistName").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                    meta.album = item.get("collectionName").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                    meta.duration_sec = item
                        .get("trackTimeMillis")
                        .and_then(|x| x.as_u64())
                        .map(|ms| ms / 1000)
                        .unwrap_or(0);
                    meta.cover_url = item.get("artworkUrl100").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                    if !meta.title.is_empty() {
                        break;
                    }
                }
            }
        }
    }

    if meta.title.is_empty() {
        if let Ok(html) = curl_fetch_text(url) {
            if let Some(t) = extract_meta_content(&html, "og:title") {
                meta.title = t
                    .replace("on Apple Music", "")
                    .replace("Apple Music'te", "")
                    .trim()
                    .to_string();
            }
            if meta.cover_url.is_empty() {
                if let Some(img) = extract_meta_content(&html, "og:image") {
                    meta.cover_url = img;
                }
            }
        }
    }

    if meta.title.is_empty() {
        return Err("Apple Music şarkı bilgisi alınamadı.".to_string());
    }
    Ok(meta)
}

fn norm_match_str(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars().flat_map(|c| c.to_lowercase()) {
        if ch == '\u{0307}' {
            continue;
        }
        let mapped = match ch {
            'ğ' => 'g',
            'ü' => 'u',
            'ş' => 's',
            'ı' => 'i',
            'ö' => 'o',
            'ç' => 'c',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        out.push(mapped);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sanitize_music_filename(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || ch.is_control() {
            cleaned.push(' ');
        } else {
            cleaned.push(ch);
        }
    }
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim().trim_end_matches(|c| c == '.' || c == ' ');
    let limited: String = trimmed.chars().take(130).collect();
    if limited.is_empty() {
        "Sarki".to_string()
    } else {
        limited
    }
}

fn unique_mp3_path(dir: &Path, stem: &str) -> PathBuf {
    let first = dir.join(format!("{}.mp3", stem));
    if !first.exists() {
        return first;
    }
    for n in 2..=999 {
        let cand = dir.join(format!("{} ({}).mp3", stem, n));
        if !cand.exists() {
            return cand;
        }
    }
    dir.join(format!("{} ({}).mp3", stem, now_secs()))
}

fn parse_ytdlp_percent(line: &str) -> Option<f32> {
    let idx = line.find('%')?;
    let bytes = line.as_bytes();
    let mut start = idx;
    while start > 0 {
        let b = bytes[start - 1];
        if b.is_ascii_digit() || b == b'.' {
            start -= 1;
        } else {
            break;
        }
    }
    if start == idx {
        return None;
    }
    line[start..idx].parse::<f32>().ok()
}

fn find_music_raw_file(dir: &Path, prefix: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    let mut best: Option<(u64, PathBuf)> = None;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with(prefix) || name.ends_with(".part") || name.ends_with(".ytdl") {
            continue;
        }
        let path = entry.path();
        if let Ok(md) = entry.metadata() {
            if md.is_file() && md.len() > 0 {
                if best.as_ref().map(|(sz, _)| md.len() > *sz).unwrap_or(true) {
                    best = Some((md.len(), path));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

fn find_best_youtube_audio_match(
    ytdlp_path: &Path,
    tool_dir: &Path,
    deno_opt: Option<&Path>,
    cookies_opt: Option<&Path>,
    meta: &MusicMeta,
) -> Result<(String, String), String> {
    let first_artist = meta
        .artist
        .split([',', '&'])
        .next()
        .unwrap_or(&meta.artist)
        .trim()
        .to_string();

    let query = if first_artist.is_empty() {
        meta.title.clone()
    } else {
        format!("{} - {}", first_artist, meta.title)
    };

    let mut cmd = silent_cmd(ytdlp_path);
    let old_path = std::env::var("PATH").unwrap_or_default();
    cmd.env("PATH", format!("{};{}", tool_dir.display(), old_path));
    cmd.env("PYTHONIOENCODING", "utf-8");
    cmd.args([
        "--dump-json",
        "--flat-playlist",
        "--no-playlist",
        "--no-warnings",
        "--socket-timeout",
        "10",
    ]);
    let _ = deno_opt;
    if let Some(js_rt) = find_js_runtime_arg(tool_dir) {
        cmd.args(["--js-runtimes", js_rt.as_str()]);
    }
    if let Some(cookies_path) = cookies_opt {
        cmd.arg("--cookies").arg(cookies_path);
    }
    cmd.arg(format!("ytsearch6:{}", query));

    let out = cmd
        .output()
        .map_err(|e| format!("YouTube araması başlatılamadı: {}", e))?;
    if !out.status.success() {
        let err_s = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Şarkı eşleştirilemedi: {}", tail_utf8(&err_s, 220)));
    }

    let req_title_norm = norm_match_str(&meta.title);
    let req_artist_norm = norm_match_str(&first_artist);
    let title_tokens: Vec<&str> = req_title_norm
        .split_whitespace()
        .filter(|w| w.len() >= 2)
        .collect();
    let unwanted = [
        "live", "concert", "cover", "karaoke", "instrumental", "slowed",
        "reverb", "nightcore", "sped up", "speed up", "bass boosted",
        "reaction", "tutorial", "lesson", "1 hour", "hour loop", "extended",
        "remix", "acoustic", "parody",
    ];

    let stdout_s = String::from_utf8_lossy(&out.stdout);
    let mut best: Option<(i32, String, String)> = None;

    for line in stdout_s.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            continue;
        };
        let is_live = v.get("is_live").and_then(|x| x.as_bool()).unwrap_or(false)
            || v.get("live_status").and_then(|x| x.as_str()) == Some("is_live");
        if is_live {
            continue;
        }

        let id = v.get("id").and_then(|x| x.as_str()).unwrap_or("");
        let raw_u = v.get("url").and_then(|x| x.as_str()).unwrap_or("");
        let cand_url = if !id.is_empty() {
            format!("https://www.youtube.com/watch?v={}", id)
        } else if raw_u.starts_with("http") {
            raw_u.to_string()
        } else {
            continue;
        };

        let cand_title = v.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let cand_channel = v
            .get("channel")
            .and_then(|x| x.as_str())
            .or_else(|| v.get("uploader").and_then(|x| x.as_str()))
            .unwrap_or("");
        let cand_dur = v
            .get("duration")
            .and_then(|x| x.as_f64())
            .map(|d| d.round() as i64)
            .unwrap_or(0);

        let ct_norm = norm_match_str(&cand_title);
        let ch_norm = norm_match_str(cand_channel);
        let ch_low = cand_channel.to_ascii_lowercase();

        let mut score: i32 = 0;

        if meta.duration_sec > 0 && cand_dur > 0 {
            let diff = (cand_dur - meta.duration_sec as i64).abs();
            score += if diff <= 3 {
                60
            } else if diff <= 8 {
                42
            } else if diff <= 15 {
                20
            } else if diff <= 30 {
                0
            } else if diff <= 60 {
                -45
            } else {
                -120
            };
        }

        if ch_low.ends_with("- topic") {
            score += 36;
        } else if ch_low.contains("vevo") {
            score += 22;
        }
        if !req_artist_norm.is_empty() {
            if ch_norm.contains(&req_artist_norm) {
                score += 20;
            }
            if ct_norm.contains(&req_artist_norm) {
                score += 10;
            }
        }
        if ct_norm.contains("official audio") {
            score += 24;
        } else if ct_norm.contains("audio") {
            score += 10;
        } else if ct_norm.contains("official video") || ct_norm.contains("music video") {
            score += 6;
        }

        if !title_tokens.is_empty() {
            let matched = title_tokens.iter().filter(|w| ct_norm.contains(**w)).count();
            score += ((matched * 30) / title_tokens.len()) as i32;
        }

        for kw in unwanted {
            if !req_title_norm.contains(kw) && ct_norm.contains(kw) {
                score -= 75;
            }
        }

        if best.as_ref().map(|(sc, _, _)| score > *sc).unwrap_or(true) {
            best = Some((score, cand_url, cand_title));
        }
    }

    best.map(|(_, u, t)| (u, t))
        .ok_or_else(|| "Bu şarkı için uygun ses kaynağı bulunamadı.".to_string())
}

fn run_music_download_inner(
    bridge: &SharedBridgeStatus,
    queue: &SharedQueue,
    job_id: u64,
    url: &str,
    opts: &DownloadOptions,
) -> Result<String, String> {
    use std::io::{BufRead, Read};

    let dir = find_tool_dir().ok_or_else(|| {
        "Gerekli araçlar bulunamadı. 'Ayarlar & Kurulum' sekmesinden araçları kur.".to_string()
    })?;
    let ytdlp_path = dir.join("yt-dlp.exe");
    let ffmpeg_path = dir.join("ffmpeg.exe");
    if !ffmpeg_path.is_file() {
        return Err("Müzik dönüştürme ve kapak gömme için ffmpeg.exe gerekli. 'Ayarlar & Kurulum' sekmesinden araçları kur.".to_string());
    }
    let deno_opt = find_deno_path(&dir);
    let cookies_opt = find_cookies_file();

    music_set_progress(bridge, queue, job_id, "Bilgi alınıyor", 5.0);

    let mut meta = MusicMeta {
        title: opts.title.trim().to_string(),
        artist: opts.music_artist.trim().to_string(),
        album: opts.music_album.trim().to_string(),
        duration_sec: opts.music_duration,
        cover_url: opts.thumbnail.trim().to_string(),
    };

    if meta.title.is_empty() || meta.artist.is_empty() {
        let fetched = if url.to_ascii_lowercase().contains("://open.spotify.com/") {
            fetch_spotify_meta(url)
        } else {
            fetch_apple_meta(url)
        };
        match fetched {
            Ok(f) => {
                if meta.title.is_empty() {
                    meta.title = f.title;
                }
                if meta.artist.is_empty() {
                    meta.artist = f.artist;
                }
                if meta.album.is_empty() {
                    meta.album = f.album;
                }
                if meta.duration_sec == 0 {
                    meta.duration_sec = f.duration_sec;
                }
                if meta.cover_url.is_empty() {
                    meta.cover_url = f.cover_url;
                }
            }
            Err(e) => {
                if meta.title.is_empty() {
                    return Err(e);
                }
            }
        }
    }

    if is_job_cancelled(queue, job_id) {
        return Err("İptal edildi.".to_string());
    }

    music_set_progress(bridge, queue, job_id, "Eşleştiriliyor", 12.0);
    let (matched_url, matched_title) = find_best_youtube_audio_match(
        &ytdlp_path,
        &dir,
        deno_opt.as_deref(),
        cookies_opt.as_deref(),
        &meta,
    )?;
    append_log(
        "INFO",
        &format!(
            "[{}] Müzik eşleşti: '{}' ({}) -> '{}' ({})",
            opts.source, meta.title, meta.artist, matched_title, matched_url
        ),
    );

    if is_job_cancelled(queue, job_id) {
        return Err("İptal edildi.".to_string());
    }

    let ts = now_secs();
    let temp_dir = std::env::temp_dir();
    let raw_prefix = format!("bdv_music_raw_{}_", job_id);
    let raw_tpl = temp_dir
        .join(format!("{}.%(ext)s", raw_prefix))
        .to_string_lossy()
        .to_string();

    music_set_progress(bridge, queue, job_id, "İndiriliyor", 20.0);

    let mut ycmd = silent_cmd(&ytdlp_path);
    let old_path = std::env::var("PATH").unwrap_or_default();
    ycmd.env("PATH", format!("{};{}", dir.display(), old_path));
    ycmd.env("PYTHONIOENCODING", "utf-8");
    ycmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    if is_job_resume(queue, job_id) {
        ycmd.args(["--continue", "--part"]);
    } else {
        ycmd.arg("--part");
    }
    if let Some(rate) = active_rate_limit_arg(queue) {
        ycmd.args(["--limit-rate", &rate]);
    }
    ycmd.args([
        "--newline",
        "--progress",
        "--no-playlist",
        "--no-warnings",
        "--concurrent-fragments",
        "4",
        "--ffmpeg-location",
        &dir.to_string_lossy(),
        "-f",
        "bestaudio/best",
        "-o",
        &raw_tpl,
    ]);
    let _ = &deno_opt;
    if let Some(js_rt) = find_js_runtime_arg(&dir) {
        ycmd.args(["--js-runtimes", js_rt.as_str()]);
    }
    if let Some(ref cookies_path) = cookies_opt {
        ycmd.arg("--cookies").arg(cookies_path);
    }
    ycmd.arg(&matched_url);

    let mut child = ycmd
        .spawn()
        .map_err(|e| format!("yt-dlp başlatılamadı: {}", e))?;
    let pid = child.id();
    if set_active_pid(queue, job_id, Some(pid)) {
        kill_process_tree(pid);
    }

    let stderr = child.stderr.take();
    let err_handle = std::thread::spawn(move || {
        let mut buf = String::new();
        if let Some(e) = stderr {
            let _ = std::io::BufReader::new(e).read_to_string(&mut buf);
        }
        buf
    });

    if let Some(stdout) = child.stdout.take() {
        for line in std::io::BufReader::new(stdout).lines().flatten() {
            if is_job_cancelled(queue, job_id) {
                kill_process_tree(pid);
                break;
            }
            if let Some(p) = parse_ytdlp_percent(&line) {
                let mapped = 20.0 + (p.clamp(0.0, 100.0) * 0.65);
                music_set_progress(bridge, queue, job_id, "İndiriliyor", mapped);
            }
        }
    }

    let status = child
        .wait()
        .map_err(|e| format!("yt-dlp beklenirken hata: {}", e))?;
    let _ = set_active_pid(queue, job_id, None);
    let stderr_s = err_handle.join().unwrap_or_default();

    let raw_file_opt = find_music_raw_file(&temp_dir, &raw_prefix);
    if is_job_cancelled(queue, job_id) {
        if let Some(rf) = raw_file_opt {
            let _ = fs::remove_file(rf);
        }
        return Err("İptal edildi.".to_string());
    }
    if !status.success() || raw_file_opt.is_none() {
        if !is_shutting_down(queue) {
            if let Some(rf) = raw_file_opt {
                let _ = fs::remove_file(rf);
            }
        }
        let tail = tail_utf8(&stderr_s, 260);
        return Err(if tail.is_empty() {
            "Ses indirilemedi.".to_string()
        } else {
            format!("Ses indirilemedi: {}", tail)
        });
    }
    let raw_file = raw_file_opt.unwrap();

    music_set_progress(bridge, queue, job_id, "Dönüştürülüyor", 90.0);

    let cov_path = temp_dir.join(format!("bdv_music_cov_{}_{}.img", ts, job_id));
    let mut has_cover = false;
    if !meta.cover_url.is_empty() {
        let hi_res = upgrade_cover_url(&meta.cover_url);
        if curl_download_file(&hi_res, &cov_path) {
            has_cover = true;
        } else if hi_res != meta.cover_url && curl_download_file(&meta.cover_url, &cov_path) {
            has_cover = true;
        }
    }

    let out_dir = media_output_dir("audio");
    let _ = fs::create_dir_all(&out_dir);
    let display_stem = if meta.artist.is_empty() {
        meta.title.clone()
    } else {
        format!("{} - {}", meta.artist, meta.title)
    };
    let safe_stem = sanitize_music_filename(&display_stem);
    let final_mp3 = unique_mp3_path(&out_dir, &safe_stem);

    let run_encode = |with_cover: bool| -> Result<(bool, String), String> {
        let mut ff = silent_cmd(&ffmpeg_path);
        ff.arg("-y").arg("-i").arg(&raw_file);
        if with_cover {
            ff.arg("-i").arg(&cov_path);
            ff.args(["-map", "0:a:0", "-map", "1:v:0"]);
        } else {
            ff.args(["-map", "0:a:0", "-vn"]);
        }
        ff.args(["-c:a", "libmp3lame", "-b:a", "320k", "-id3v2_version", "3"]);
        if with_cover {
            ff.args([
                "-c:v",
                "mjpeg",
                "-q:v",
                "2",
                "-metadata:s:v",
                "title=Album cover",
                "-metadata:s:v",
                "comment=Cover (front)",
                "-disposition:v:0",
                "attached_pic",
            ]);
        }
        ff.args(["-metadata", &format!("title={}", meta.title)]);
        if !meta.artist.is_empty() {
            ff.args(["-metadata", &format!("artist={}", meta.artist)]);
        }
        if !meta.album.is_empty() {
            ff.args(["-metadata", &format!("album={}", meta.album)]);
        }
        ff.args(["-metadata", "comment=Şipşak"]);
        ff.arg(&final_mp3);
        run_ffmpeg_cancellable(ff, queue, job_id)
    };

    let mut enc_res = run_encode(has_cover);
    if has_cover {
        if let Ok((false, _)) = enc_res {
            let _ = fs::remove_file(&final_mp3);
            enc_res = run_encode(false);
        }
    }

    let _ = fs::remove_file(&raw_file);
    let _ = fs::remove_file(&cov_path);

    let (ok, err_tail) = enc_res?;
    if !ok {
        let _ = fs::remove_file(&final_mp3);
        return Err(format!("MP3 dönüştürme hatası: {}", tail_utf8(&err_tail, 240)));
    }

    if final_mp3.is_file() {
        record_download_history(&final_mp3, "audio", &display_stem, url, &opts.source);
    }
    let saved_name = final_mp3
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| format!("{}.mp3", safe_stem));
    append_log("INFO", &format!("[{}] Müzik kaydedildi: {}", opts.source, saved_name));
    Ok(format!("İndirildi (320 kbps MP3): {}", saved_name))
}

fn run_download_local_inner(
    app: &AppHandle,
    bridge: &SharedBridgeStatus,
    queue: &SharedQueue,
    job_id: u64,
    opts: &DownloadOptions,
) -> Result<String, String> {
    let source = opts.source.as_str();
    let raw_url = opts.url.trim().to_string();
    if raw_url.is_empty() {
        append_log("WARN", &format!("[{}] Boş link ile indirme denendi.", source));
        return Err("Lütfen bir video linki yapıştır.".to_string());
    }

    if is_invalid_ig_collection_url(&raw_url) {
        let err_msg = "Geçersiz Instagram Reels sayfa/ses linki yakalandı. Videonun kendi linkiyle (/reel/KOD/) tekrar dene.".to_string();
        append_log("WARN", &format!("[{}] Geçersiz IG linki: {}", source, raw_url));
        return Err(err_msg);
    }

    let (trim_start, trim_end) = resolve_trim_bounds(&opts.trim_start, &opts.trim_end)?;
    let has_trim = trim_start.is_some() || trim_end.is_some();

    let url = normalize_instagram_url(&raw_url);
    let fmt_norm = normalize_format(&opts.format);
    let is_gif = fmt_norm == "gif";
    let sub_mode = normalize_sub_mode(&opts.sub_mode);

    if is_music_stream_url(&url) {
        return run_music_download_inner(bridge, queue, job_id, &url, opts);
    }
    let sub_lang = sanitize_sub_lang(&opts.sub_lang);
    let out_kind = if is_gif {
        "gif"
    } else if matches!(fmt_norm.as_str(), "audio" | "mp3" | "m4a" | "wav" | "flac" | "opus") {
        "audio"
    } else {
        "video"
    };
    let out_dir = media_output_dir(out_kind);
    let _ = fs::create_dir_all(&out_dir);

    update_job_progress(
        app,
        bridge,
        queue,
        job_id,
        "Başlatılıyor...",
        0.0,
        "-",
        "-",
        true,
    );

    if is_job_cancelled(queue, job_id) {
        return Err("İptal edildi.".to_string());
    }

    if is_gif && !has_trim && is_direct_gif_url(&url) {
        append_log("INFO", &format!("[{}] Doğrudan GIF indiriliyor: {}", source, url));
        let gif_out = out_dir.join(format!("Sipsak_{}.gif", now_secs()));
        update_job_progress(
            app,
            bridge,
            queue,
            job_id,
            "GIF indiriliyor...",
            35.0,
            "-",
            "-",
            true,
        );

        let status = silent_cmd("curl.exe")
            .args([
                "-fsSL",
                "--max-time",
                "60",
                "-o",
                &gif_out.to_string_lossy(),
                &url,
            ])
            .status()
            .map_err(|e| format!("GIF indirilemedi: {}", e))?;

        if is_job_cancelled(queue, job_id) {
            let _ = fs::remove_file(&gif_out);
            return Err("İptal edildi.".to_string());
        }

        if status.success() && gif_out.exists() {
            record_download_history(&gif_out, "gif", &opts.title, &url, source);
            let ok_msg = format!("GIF indirildi! Klasör: {}", out_dir.display());
            emit_progress(app, "download", "Tamamlandı!", 100.0, "-", "0s");
            return Ok(ok_msg);
        } else {
            let _ = fs::remove_file(&gif_out);
            return Err("GIF dosyası indirilemedi.".to_string());
        }
    }

    let dir = find_tool_dir().ok_or_else(|| {
        "Gerekli araçlar bulunamadı. Sol menüden 'Ayarlar & Kurulum' sekmesine girip 'Eksik Araçları İndir / Kur' butonuna bas.".to_string()
    })?;

    let ytdlp_path = dir.join("yt-dlp.exe");
    let deno_opt = find_deno_path(&dir);
    let cookies_opt = find_cookies_file();
    let ffmpeg_path = dir.join("ffmpeg.exe");
    let ffprobe_path = dir.join("ffprobe.exe");
    let has_ffmpeg = ffmpeg_path.exists();
    let has_deno = deno_opt.is_some();

    if (is_gif || fmt_norm == "audio" || has_trim) && !has_ffmpeg {
        let label = if is_gif {
            "GIF dönüştürme"
        } else if fmt_norm == "audio" {
            "MP3 dönüştürme"
        } else {
            "Kırpma"
        };
        let err_msg = format!(
            "{} için ffmpeg.exe gerekli. 'Ayarlar & Kurulum' sekmesinden araçları kur.",
            label
        );
        append_log("ERROR", &format!("[{}] {}", source, err_msg));
        return Err(err_msg);
    }

    let ts = now_secs();
    let temp_gif_src = std::env::temp_dir().join(format!("bdv_gif_src_{}.mp4", job_id));
    let out_tpl = if is_gif {
        temp_gif_src.to_string_lossy().to_string()
    } else {
        out_dir
            .join("%(title)s.%(ext)s")
            .to_string_lossy()
            .to_string()
    };

    let mut cmd = silent_cmd(&ytdlp_path);
    let old_path = std::env::var("PATH").unwrap_or_default();
    cmd.env("PATH", format!("{};{}", dir.display(), old_path));
    cmd.env("PYTHONIOENCODING", "utf-8");
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let _ = fs::create_dir_all(&out_dir);
    if out_dir.is_dir() {
        cmd.current_dir(&out_dir);
    } else {
        cmd.current_dir(std::env::temp_dir());
    }
    cmd.env("TEMP", std::env::temp_dir());
    cmd.env("TMP", std::env::temp_dir());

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
    if let Some(rate) = active_rate_limit_arg(queue) {
        cmd.args(["--limit-rate", &rate]);
    }

    if has_ffmpeg {
        cmd.args(["--ffmpeg-location", &dir.to_string_lossy()]);
    }

    let _ = &deno_opt;
    if let Some(js_rt) = find_js_runtime_arg(&dir) {
        cmd.args(["--js-runtimes", js_rt.as_str()]);
    }

    if let Some(ref cookies_path) = cookies_opt {
        cmd.arg("--cookies").arg(cookies_path);
    } else if is_reddit_url(&url) && has_firefox_profile() {
        cmd.args(["--cookies-from-browser", "firefox"]);
        append_log("INFO", &format!("[{}] (#{}) Reddit için Firefox çerezleri otomatik kullanılıyor.", source, job_id));
    }

    let selected_fmt_log: String;
    let mp3_bitrate = match opts.bitrate.as_str() {
        "320K" | "192K" | "128K" => opts.bitrate.as_str(),
        _ => "192K",
    };

    if fmt_norm == "audio" {
        selected_fmt_log = format!("mp3 ({})", mp3_bitrate);
        cmd.args([
            "-x",
            "--audio-format",
            "mp3",
            "--audio-quality",
            mp3_bitrate,
            "-o",
            &out_tpl,
            &url,
        ]);
    } else if is_gif {
        let target_res = if opts.quality == "480" { "480" } else { "720" };
        let sort_expr = format!("res:{},vcodec:h264,acodec:aac,ext:mp4:m4a", target_res);
        let fmt_expr = "bv*[vcodec!=none]+ba/b[vcodec!=none]/bv*[vcodec!=none]";
        selected_fmt_log = format!("-S {} -f {}", sort_expr, fmt_expr);
        cmd.args([
            "-S",
            &sort_expr,
            "-f",
            fmt_expr,
            "--merge-output-format",
            "mp4",
            "-o",
            &out_tpl,
            &url,
        ]);
    } else {
        let fmt_mode = normalize_format_mode(Some(&opts.format_mode));
        let sort_expr = match fmt_mode.as_str() {
            "original" => match (opts.quality.as_str(), opts.fps.as_str()) {
                (q @ ("2160" | "1440" | "1080" | "720" | "480" | "360"), f @ ("60" | "30")) => {
                    format!("res:{},fps:{},acodec:aac,ext:mp4:m4a", q, f)
                }
                (q @ ("2160" | "1440" | "1080" | "720" | "480" | "360"), _) => {
                    format!("res:{},fps,acodec:aac,ext:mp4:m4a", q)
                }
                (_, f @ ("60" | "30")) => format!("res,fps:{},acodec:aac,ext:mp4:m4a", f),
                _ => "res,fps,acodec:aac,ext:mp4:m4a".to_string(),
            },
            "direct_h264" => match (opts.quality.as_str(), opts.fps.as_str()) {
                (q @ ("2160" | "1440" | "1080" | "720" | "480" | "360"), f @ ("60" | "30")) => {
                    format!("vcodec:h264,res:{},fps:{},acodec:aac,ext:mp4:m4a", q, f)
                }
                (q @ ("2160" | "1440" | "1080" | "720" | "480" | "360"), _) => {
                    format!("vcodec:h264,res:{},fps,acodec:aac,ext:mp4:m4a", q)
                }
                (_, f @ ("60" | "30")) => {
                    format!("vcodec:h264,res,fps:{},acodec:aac,ext:mp4:m4a", f)
                }
                _ => "vcodec:h264,res,fps,acodec:aac,ext:mp4:m4a".to_string(),
            },
            _ => match (opts.quality.as_str(), opts.fps.as_str()) {
                (q @ ("2160" | "1440" | "1080" | "720" | "480" | "360"), f @ ("60" | "30")) => {
                    format!("res:{},fps:{},vcodec:h264,acodec:aac,ext:mp4:m4a", q, f)
                }
                (q @ ("2160" | "1440" | "1080" | "720" | "480" | "360"), _) => {
                    format!("res:{},vcodec:h264,fps,acodec:aac,ext:mp4:m4a", q)
                }
                (_, f @ ("60" | "30")) => {
                    format!("res,fps:{},vcodec:h264,acodec:aac,ext:mp4:m4a", f)
                }
                _ => "res,fps,vcodec:h264,acodec:aac,ext:mp4:m4a".to_string(),
            },
        };

        let fmt_expr = if !has_ffmpeg {
            "b[vcodec!=none][ext=mp4]/b[vcodec!=none]/b"
        } else {
            "bv*[vcodec!=none]+ba/b[vcodec!=none]/bv*[vcodec!=none]/b"
        };

        selected_fmt_log = format!("-S {} -f {}", sort_expr, fmt_expr);
        cmd.args(["-S", &sort_expr, "-f", fmt_expr]);
        if has_ffmpeg {
            cmd.args(["--merge-output-format", "mp4"]);
        }

        if sub_mode != "none" && !sub_lang.is_empty() {
            cmd.args(["--sub-langs", &sub_lang, "--write-subs", "--sub-format", "srt/best"]);
            if opts.sub_auto {
                cmd.arg("--write-auto-subs");
            }
            if has_ffmpeg {
                cmd.args(["--convert-subs", "srt"]);
                if sub_mode == "embed" {
                    cmd.arg("--embed-subs");
                }
            }
        }

        let video_out_tpl = match opts.quality.as_str() {
            q @ ("2160" | "1440" | "1080" | "720" | "480" | "360") if out_tpl.contains(".%(ext)s") => {
                out_tpl.replace(".%(ext)s", &format!(" [{}p].%(ext)s", q))
            }
            _ => out_tpl.clone(),
        };
        cmd.args(["-o", &video_out_tpl, &url]);
    }

    append_log(
        "INFO",
        &format!(
            "[{}] (#{}) İndirme başlatıldı: format={} quality={} fps={} trim={:?}-{:?} sub={}:{}(auto={}) ffmpeg={} deno={} cookies={} fmt={} url={}",
            source,
            job_id,
            fmt_norm,
            opts.quality,
            opts.fps,
            trim_start,
            trim_end,
            sub_mode,
            sub_lang,
            opts.sub_auto,
            has_ffmpeg,
            has_deno,
            cookies_opt.is_some(),
            selected_fmt_log,
            url
        ),
    );

    let mut child = cmd.spawn().map_err(|e| {
        let msg = format!("yt-dlp başlatılamadı: {}", e);
        append_log("ERROR", &msg);
        msg
    })?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let source_err = source.to_string();

    let err_handle = std::thread::spawn(move || {
        let mut err_text = String::new();
        if let Some(e) = stderr {
            let reader = BufReader::new(e);
            for line in reader.lines().flatten() {
                if line.contains("WARNING:") {
                    append_log("WARN", &format!("[{}] {}", source_err, line.trim()));
                }
                err_text.push_str(&line);
                err_text.push('\n');
            }
        }
        err_text
    });

    let pid = child.id();
    if set_active_pid(queue, job_id, Some(pid)) {
        kill_process_tree(pid);
    }

    let mut merged_path: Option<PathBuf> = None;
    let mut last_video_dest_path: Option<PathBuf> = None;
    let mut last_audio_dest_path: Option<PathBuf> = None;
    let mut last_dest_path: Option<PathBuf> = None;

    if let Some(out) = stdout {
        let reader = BufReader::new(out);
        for line in reader.lines().flatten() {
            if line.contains("Downloading 1 format")
                || line.contains("[Merger]")
                || line.contains("[VideoRemuxer]")
                || line.contains("[MoveFiles]")
                || line.contains("[EmbedSubtitle]")
                || line.contains("[ExtractAudio]")
                || line.contains("Destination:")
            {
                append_log("INFO", &format!("[{}] (#{}) yt-dlp: {}", source, job_id, line.trim()));
            }

            if let Some(rest) = line.strip_prefix("[Merger] Merging formats into \"") {
                if let Some(p) = rest.strip_suffix('"') {
                    merged_path = Some(PathBuf::from(p));
                }
            } else if let Some(rest) = line.strip_prefix("[EmbedSubtitle] Embedding subtitles in \"") {
                if let Some(p) = rest.strip_suffix('"') {
                    merged_path = Some(PathBuf::from(p));
                }
            } else if let Some(p) = parse_moved_path(&line) {
                if !is_subtitle_or_meta_ext(&p) {
                    merged_path = Some(p);
                }
            } else if line.contains("[VideoRemuxer]") {
                if let Some(idx) = line.find("Destination: ") {
                    let p = line[idx + "Destination: ".len()..].trim();
                    if !p.is_empty() {
                        merged_path = Some(PathBuf::from(p));
                    }
                }
            } else if line.contains("[ExtractAudio]") {
                if let Some(idx) = line.find("Destination: ") {
                    let p = line[idx + "Destination: ".len()..].trim();
                    if !p.is_empty() {
                        let pb = PathBuf::from(p);
                        last_audio_dest_path = Some(pb.clone());
                        last_dest_path = Some(pb);
                    }
                }
            } else if let Some(idx) = line.find("Destination: ") {
                let p = line[idx + "Destination: ".len()..].trim();
                if !p.is_empty() {
                    let pb = PathBuf::from(p);
                    if !is_subtitle_or_meta_ext(&pb) {
                        if is_audio_ext_path(&pb) {
                            last_audio_dest_path = Some(pb.clone());
                        } else {
                            last_video_dest_path = Some(pb.clone());
                        }
                        last_dest_path = Some(pb);
                    }
                }
            } else if let Some(rest) = line.strip_prefix("[download] ") {
                if let Some(p) = rest.strip_suffix(" has already been downloaded") {
                    let pb = PathBuf::from(p.trim());
                    if !is_subtitle_or_meta_ext(&pb) {
                        if is_audio_ext_path(&pb) {
                            last_audio_dest_path = Some(pb.clone());
                        } else {
                            last_video_dest_path = Some(pb.clone());
                        }
                        last_dest_path = Some(pb);
                    }
                }
            }

            if let Some((pct, sp, eta)) = parse_ytdlp_progress(&line) {
                let speed = sp.as_deref().unwrap_or("-");
                let eta_s = eta.as_deref().unwrap_or("-");
                update_job_progress(
                    app,
                    bridge,
                    queue,
                    job_id,
                    "İndiriliyor...",
                    pct,
                    speed,
                    eta_s,
                    false,
                );
            } else if line.contains("[Merger]") {
                update_job_progress(
                    app,
                    bridge,
                    queue,
                    job_id,
                    "Video ve ses birleştiriliyor...",
                    95.0,
                    "-",
                    "-",
                    true,
                );
            } else if line.contains("[ExtractAudio]") {
                update_job_progress(
                    app,
                    bridge,
                    queue,
                    job_id,
                    "MP3'e dönüştürülüyor...",
                    96.0,
                    "-",
                    "-",
                    true,
                );
            } else if line.contains("[EmbedSubtitle]") || line.contains("[SubtitlesConvertor]") {
                update_job_progress(
                    app,
                    bridge,
                    queue,
                    job_id,
                    "Altyazı işleniyor...",
                    96.0,
                    "-",
                    "-",
                    true,
                );
            }
        }
    }

    let status = child
        .wait()
        .map_err(|e| format!("yt-dlp beklenirken hata: {}", e))?;
    let _ = set_active_pid(queue, job_id, None);
    let err_text = err_handle.join().unwrap_or_default();

    if is_job_cancelled(queue, job_id) {
        let _ = fs::remove_file(&temp_gif_src);
        append_log("INFO", &format!("[{}] (#{}) İptal edildi: {}", source, job_id, url));
        return Err("İptal edildi.".to_string());
    }

    if status.success() {
        let mut extra_notes: Vec<String> = Vec::new();

        if is_gif {
            update_job_progress(
                app,
                bridge,
                queue,
                job_id,
                "GIF'e dönüştürülüyor...",
                95.0,
                "-",
                "-",
                true,
            );

            let gif_out = out_dir.join(format!("Sipsak_{}.gif", ts));
            let scale_w = if opts.quality == "480" {
                "480"
            } else if opts.quality == "720" {
                "720"
            } else {
                "min(720\\,iw)"
            };
            let vf = format!(
                "fps=12,scale={}:-1:flags=lanczos,split[s0][s1];[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=5",
                scale_w
            );

            let mut ff_cmd = silent_cmd(&ffmpeg_path);
            ff_cmd.arg("-y");
            if let Some(st) = trim_start {
                ff_cmd.args(["-ss", &format_ffmpeg_secs(st)]);
            }
            ff_cmd.arg("-i").arg(&temp_gif_src);
            if let Some(en) = trim_end {
                let dur = match trim_start {
                    Some(st) => (en - st).max(0.1),
                    None => en.max(0.1),
                };
                ff_cmd.args(["-t", &format_ffmpeg_secs(dur)]);
            }
            ff_cmd.args(["-vf", &vf, "-loop", "0"]).arg(&gif_out);

            let ff_res = run_ffmpeg_cancellable(ff_cmd, queue, job_id);
            if !is_shutting_down(queue) {
                let _ = fs::remove_file(&temp_gif_src);
            }

            match ff_res {
                Ok((true, _)) if gif_out.exists() => {
                    record_download_history(&gif_out, "gif", &opts.title, &url, source);
                    let note = if has_trim { " (kırpıldı)" } else { "" };
                    let ok_msg = format!("GIF hazır!{} Klasör: {}", note, out_dir.display());
                    append_log("INFO", &format!("[{}] (#{}) GIF başarılı: {}", source, job_id, url));
                    emit_progress(app, "download", "Tamamlandı!", 100.0, "-", "0s");
                    return Ok(ok_msg);
                }
                Err(e) if e == "İptal edildi." => {
                    let _ = fs::remove_file(&gif_out);
                    return Err(e);
                }
                _ => {
                    let _ = fs::remove_file(&gif_out);
                    let err_msg = "FFmpeg GIF dönüştürme başarısız oldu.".to_string();
                    append_log("ERROR", &format!("[{}] (#{}) {}", source, job_id, err_msg));
                    return Err(err_msg);
                }
            }
        }

        let mut history_final_path: Option<PathBuf> = if fmt_norm == "audio" {
            last_audio_dest_path
                .clone()
                .filter(|p| p.exists())
                .or_else(|| {
                    last_dest_path.as_ref().and_then(|p| {
                        if p.exists() {
                            Some(p.clone())
                        } else {
                            let mp3 = p.with_extension("mp3");
                            if mp3.exists() { Some(mp3) } else { None }
                        }
                    })
                })
        } else {
            None
        };

        if fmt_norm == "audio" && has_trim {
            if let Some(audio_path) = last_audio_dest_path
                .filter(|p| p.exists())
                .or_else(|| last_dest_path.clone().filter(|p| p.exists()))
            {
                trim_audio_file(
                    app,
                    bridge,
                    queue,
                    job_id,
                    &ffmpeg_path,
                    &audio_path,
                    mp3_bitrate,
                    trim_start,
                    trim_end,
                )?;
                extra_notes.push("kırpıldı".to_string());
            }
        }

        let resolved_downloaded = merged_path
            .filter(|p| p.exists())
            .or_else(|| last_video_dest_path.filter(|p| p.exists()))
            .or_else(|| {
                last_dest_path.map(|p| {
                    if !p.exists() && p.with_extension("mp4").exists() {
                        p.with_extension("mp4")
                    } else {
                        p
                    }
                })
            });

        if history_final_path.is_none() {
            history_final_path = resolved_downloaded
                .as_ref()
                .filter(|p| p.exists())
                .cloned();
        }

        if fmt_norm == "video" {
            if sub_mode == "file" && !sub_lang.is_empty() {
                extra_notes.push(format!("altyazı: {}.srt", sub_lang));
            } else if sub_mode == "embed" && !sub_lang.is_empty() {
                extra_notes.push(format!("altyazı gömüldü: {}", sub_lang));
            }

            if let Some(ref downloaded_path) = resolved_downloaded {
                let ext = downloaded_path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();

                if is_audio_ext_path(downloaded_path) {
                    let err_msg = format!(
                        "Bu video sadece ses olarak indi (.{}). yt-dlp güncel olmayabilir veya bu linkte görüntü akışı yok.",
                        ext
                    );
                    append_log(
                        "ERROR",
                        &format!(
                            "[{}] (#{}) Ses uzantısı yakalandı ({}): {}",
                            source,
                            job_id,
                            downloaded_path.display(),
                            url
                        ),
                    );
                    return Err(err_msg);
                }

                let probed = probe_video_meta(&ffprobe_path, downloaded_path);
                match probed {
                    Some(ref meta) if meta.vcodec.is_empty() => {
                        let err_msg = "İndirilen dosyada görüntü akışı bulunamadı (sadece ses indi). yt-dlp'yi güncelleyip tekrar dene.".to_string();
                        append_log(
                            "ERROR",
                            &format!(
                                "[{}] (#{}) ffprobe görüntü akışı bulamadı: {}",
                                source,
                                job_id,
                                downloaded_path.display()
                            ),
                        );
                        return Err(err_msg);
                    }
                    Some(ref meta) => {
                        let short_side = meta.short_side();
                        let video_ok = meta.vcodec == "h264" && meta.pix_fmt == "yuv420p";
                        let has_audio = meta.acodec.is_some();
                        let audio_ok = match meta.acodec.as_deref() {
                            None => true,
                            Some("aac") => true,
                            Some(_) => false,
                        };
                        let ext_ok = ext == "mp4";

                        if video_ok && audio_ok && ext_ok && !has_trim {
                            append_log(
                                "INFO",
                                &format!(
                                    "[{}] (#{}) Dosya doğrulandı: video={}/{} {}x{} ses={} altyazi={} path={}",
                                    source,
                                    job_id,
                                    meta.vcodec,
                                    meta.pix_fmt,
                                    meta.width,
                                    meta.height,
                                    meta.acodec.as_deref().unwrap_or("yok"),
                                    meta.has_subs,
                                    downloaded_path.display()
                                ),
                            );
                        } else {
                            let fmt_mode = normalize_format_mode(Some(&opts.format_mode));
                            let keep_original_video = !has_trim && !video_ok && fmt_mode == "original";
                            let force_transcode_video = !video_ok && fmt_mode == "transcode_h264";
                            let can_gpu_h264 = has_ffmpeg
                                && gpu_encode::detect_gpu_backend(&ffmpeg_path, false)
                                    != gpu_encode::GpuBackend::Cpu;
                            let can_transcode_video = !keep_original_video
                                && (has_trim
                                    || force_transcode_video
                                    || (short_side > 0
                                        && (short_side <= 1080
                                            || (can_gpu_h264
                                                && short_side <= 2160
                                                && meta.width <= 4096
                                                && meta.height <= 4096))));
                            let effective_copy_video = video_ok || keep_original_video;
                            if keep_original_video && audio_ok && ext_ok {
                                extra_notes.push(format!(
                                    "orijinal {} (d\u{00f6}n\u{00fc}\u{015f}t\u{00fc}r\u{00fc}lmedi)",
                                    meta.vcodec
                                ));
                            } else if has_ffmpeg && (has_trim || effective_copy_video || can_transcode_video) {
                                let even_dims = meta.width > 0
                                    && meta.height > 0
                                    && meta.width % 2 == 0
                                    && meta.height % 2 == 0;
                                match transcode_or_trim_video_ex(
                                    app,
                                    bridge,
                                    queue,
                                    job_id,
                                    &ffmpeg_path,
                                    downloaded_path,
                                    effective_copy_video,
                                    audio_ok,
                                    has_audio,
                                    meta.has_subs,
                                    trim_start,
                                    trim_end,
                                    &meta.vcodec,
                                    &meta.pix_fmt,
                                    even_dims,
                                ) {
                                    Ok(new_path) => {
                                        history_final_path = Some(new_path.clone());
                                        append_log(
                                            "INFO",
                                            &format!(
                                                "[{}] (#{}) Video işlendi: {}",
                                                source,
                                                job_id,
                                                new_path.display()
                                            ),
                                        );
                                        if has_trim {
                                            extra_notes.push("kırpıldı".to_string());
                                        }
                                        if keep_original_video {
                                            extra_notes.push(format!("orijinal {}", meta.vcodec));
                                        } else if !video_ok {
                                            extra_notes.push(format!("{} → H.264", meta.vcodec));
                                        } else if !audio_ok {
                                            extra_notes.push(format!(
                                                "ses {} → AAC",
                                                meta.acodec.as_deref().unwrap_or("?")
                                            ));
                                        } else if !ext_ok {
                                            extra_notes.push("MP4 kapsayıcı".to_string());
                                        }
                                    }
                                    Err(e) if e == "İptal edildi." => return Err(e),
                                    Err(e) => {
                                        append_log("WARN", &format!("[{}] (#{}) {}", source, job_id, e));
                                        if has_trim {
                                            return Err(e);
                                        }
                                        extra_notes.push(format!(
                                            "kodek: {} — siyah açılırsa VLC ile aç",
                                            meta.vcodec
                                        ));
                                    }
                                }
                            } else {
                                extra_notes.push(format!(
                                    "kodek: {} {}p — görüntü gelmezse 1080p seç veya VLC ile aç",
                                    meta.vcodec, short_side
                                ));
                            }
                        }
                    }
                    None => {
                        if has_trim && has_ffmpeg {
                            match transcode_or_trim_video(
                                app,
                                bridge,
                                queue,
                                job_id,
                                &ffmpeg_path,
                                downloaded_path,
                                false,
                                false,
                                true,
                                false,
                                trim_start,
                                trim_end,
                            ) {
                                Ok(new_path) => {
                                    history_final_path = Some(new_path);
                                    extra_notes.push("kırpıldı".to_string());
                                }
                                Err(e) => return Err(e),
                            }
                        }
                    }
                }
            }
        }

        let label = if fmt_norm == "audio" {
            "Ses (MP3)"
        } else {
            "Video (MP4)"
        };
        let suffix = if extra_notes.is_empty() {
            String::new()
        } else {
            format!(" ({})", extra_notes.join(", "))
        };
        if let Some(ref saved_path) = history_final_path {
            if saved_path.is_file() {
                let rec_kind = if fmt_norm == "audio" { "audio" } else { "video" };
                record_download_history(saved_path, rec_kind, &opts.title, &url, source);
            } else {
                append_log("WARN", &format!("[{}] (#{}) Geçmişe kaydedilecek dosya bulunamadı: {}", source, job_id, saved_path.display()));
            }
        } else {
            append_log("WARN", &format!("[{}] (#{}) Geçmişe kaydedilecek dosya yolu tespit edilemedi.", source, job_id));
        }
        let ok_msg = format!("{} indirildi!{} Klasör: {}", label, suffix, out_dir.display());
        append_log("INFO", &format!("[{}] (#{}) İndirme başarılı ({}): {}", source, job_id, fmt_norm, url));
        emit_progress(app, "download", "Tamamlandı!", 100.0, "-", "0s");
        Ok(ok_msg)
    } else {
        let _ = fs::remove_file(&temp_gif_src);
        let err_msg = if err_text.trim().is_empty() {
            "İndirme başarısız oldu.".to_string()
        } else {
            err_text
        };
        append_log(
            "ERROR",
            &format!("[{}] (#{}) İndirme hatası ({}): {}", source, job_id, url, err_msg.trim()),
        );
        Err(err_msg)
    }
}

fn enqueue_job(
    app: &AppHandle,
    queue: &SharedQueue,
    bridge: &SharedBridgeStatus,
    opts: DownloadOptions,
    with_waiter: bool,
) -> Result<(QueueItem, Option<mpsc::Receiver<Result<String, String>>>), String> {
    let raw_url = opts.url.trim();
    if raw_url.is_empty() {
        return Err("Lütfen bir video linki yapıştır.".to_string());
    }
    if is_invalid_ig_collection_url(raw_url) {
        return Err("Geçersiz Instagram Reels sayfa/ses linki yakalandı. Videonun kendi linkiyle (/reel/KOD/) tekrar dene.".to_string());
    }
    resolve_trim_bounds(&opts.trim_start, &opts.trim_end)?;

    let (item, snapshot, queue_len, rx_opt) = {
        let mut q = queue
            .inner
            .lock()
            .map_err(|_| "Kuyruk kilidi alınamadı.".to_string())?;
        if q.shutting_down {
            return Err("Uygulama kapat\u{0131}l\u{0131}yor.".to_string());
        }
        let id = q.next_id;
        q.next_id += 1;

        let item = QueueItem {
            id,
            url: normalize_instagram_url(raw_url),
            title: if opts.title.trim().is_empty() {
                raw_url.to_string()
            } else {
                opts.title.trim().to_string()
            },
            thumbnail: opts.thumbnail.trim().to_string(),
            format: normalize_format(&opts.format),
            quality: opts.quality.clone(),
            fps: opts.fps.clone(),
            bitrate: opts.bitrate.clone(),
            trim_start: opts.trim_start.trim().to_string(),
            trim_end: opts.trim_end.trim().to_string(),
            sub_lang: sanitize_sub_lang(&opts.sub_lang),
            sub_mode: normalize_sub_mode(&opts.sub_mode),
            sub_auto: opts.sub_auto,
            source: opts.source.clone(),
            status: "queued".to_string(),
            stage: "Sırada".to_string(),
            percent: 0.0,
            speed: "-".to_string(),
            eta: "-".to_string(),
            message: String::new(),
            error: String::new(),
            created_at: now_secs(),
        };

        let rx_opt = if with_waiter {
            let (tx, rx) = mpsc::sync_channel::<Result<String, String>>(1);
            q.waiters.insert(id, tx);
            Some(rx)
        } else {
            None
        };

        q.history_opts.insert(id, opts.clone());
        q.items.push(item.clone());
        q.pending.push_back(id);
        q.jobs.insert(id, opts);
        let q_len = q.pending.len();
        let snap = q.items.clone();
        (item, snap, q_len, rx_opt)
    };

    if let Ok(mut b) = bridge.lock() {
        b.queue_len = queue_len;
    }
    persist_queue_from_state(queue);
    emit_queue_snapshot(app, &snapshot);
    queue.cvar.notify_one();

    Ok((item, rx_opt))
}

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

                let (snap_end, q_len_end, still_active_id, was_cancelled_end, notif_title, final_res) = {
                    let mut q = match queue_w.inner.lock() {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                    let was_cancelled = q.cancel_requested_ids.remove(&job_id);
                    let notif_title = q.items.iter().find(|it| it.id == job_id).map(|it| it.title.clone()).unwrap_or_default();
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
                    (snap, q_len, next_active, was_cancelled, notif_title, final_res)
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
                match &final_res {
                    Ok(msg) => {
                        let body = build_notif_body(&notif_title, msg);
                        send_desktop_notification(&app_w, "done", &body, false);
                    }
                    Err(err) => {
                        if !was_cancelled_end {
                            let body = build_notif_body(&notif_title, err);
                            send_desktop_notification(&app_w, "error", &body, false);
                        }
                    }
                }
                if let Some(tx) = waiter {
                    let _ = tx.send(final_res);
                }
            });
        }
    });
}

fn write_http_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Content-Type\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Private-Network: true\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

type QualCacheEntry = (std::time::Instant, serde_json::Value);
static QUAL_CACHE: std::sync::OnceLock<Mutex<std::collections::HashMap<String, QualCacheEntry>>> =
    std::sync::OnceLock::new();

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let h1 = (bytes[i + 1] as char).to_digit(16);
                let h2 = (bytes[i + 2] as char).to_digit(16);
                if let (Some(a), Some(b)) = (h1, h2) {
                    out.push(((a << 4) | b) as u8);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn get_query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(percent_decode(v));
            }
        }
    }
    None
}

fn probe_video_qualities(raw_url: &str) -> Result<serde_json::Value, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || (!trimmed.starts_with("http://") && !trimmed.starts_with("https://")) {
        return Err("Geçersiz link.".to_string());
    }
    if is_invalid_ig_collection_url(trimmed) {
        return Err("Geçersiz Instagram linki.".to_string());
    }
    let norm_url = normalize_instagram_url(trimmed);
    let cache = QUAL_CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    if let Ok(g) = cache.lock() {
        if let Some((ts, val)) = g.get(&norm_url) {
            if ts.elapsed().as_secs() < 600 {
                return Ok(val.clone());
            }
        }
    }

    let dir = find_tool_dir().ok_or_else(|| "Gerekli araçlar bulunamadı.".to_string())?;
    let ytdlp_path = dir.join("yt-dlp.exe");
    let deno_opt = find_deno_path(&dir);
    let cookies_opt = find_cookies_file();

    let mut cmd = silent_cmd(&ytdlp_path);
    let old_path = std::env::var("PATH").unwrap_or_default();
    cmd.env("PATH", format!("{};{}", dir.display(), old_path));
    cmd.env("PYTHONIOENCODING", "utf-8");
    cmd.args([
        "--dump-single-json",
        "--no-download",
        "--no-playlist",
        "--no-warnings",
        "--skip-download",
        "--socket-timeout",
        "8",
    ]);
    let _ = &deno_opt;
    if let Some(js_rt) = find_js_runtime_arg(&dir) {
        cmd.args(["--js-runtimes", js_rt.as_str()]);
    }
    if let Some(ref cookies_path) = cookies_opt {
        cmd.arg("--cookies").arg(cookies_path);
    }
    cmd.arg(&norm_url);

    let output = cmd
        .output()
        .map_err(|e| format!("Kalite alınamadı: {}", e))?;
    if !output.status.success() {
        return Err("Kaliteler okunamadı.".to_string());
    }
    let v: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "Kalite JSON ayrıştırılamadı.".to_string())?;

    let mut q_set = std::collections::BTreeSet::<u32>::new();
    let mut codecs_by_q = std::collections::BTreeMap::<String, Vec<String>>::new();
    let mut h264_by_q = std::collections::BTreeMap::<String, bool>::new();
    let mut fps_by_q = std::collections::BTreeMap::<String, u32>::new();
    let mut has_audio = false;
    let mut saw_audio_info = false;

    if let Some(formats) = v.get("formats").and_then(|x| x.as_array()) {
        for f in formats {
            if let Some(ac) = f.get("acodec").and_then(|x| x.as_str()) {
                saw_audio_info = true;
                if ac != "none" && !ac.is_empty() {
                    has_audio = true;
                }
            }
            let vcodec = f.get("vcodec").and_then(|x| x.as_str()).unwrap_or("");
            if vcodec == "none" {
                continue;
            }
            let w = f.get("width").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            let h = f.get("height").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            let short_side = if w > 0 && h > 0 { w.min(h) } else { h.max(w) };
            if short_side > 0 {
                if let Some(b) = bucket_resolution(short_side) {
                    q_set.insert(b);
                    let qk = b.to_string();
                    let lc = vcodec.to_ascii_lowercase();
                    let norm_vc = if lc.starts_with("avc") || lc.starts_with("h264") {
                        "h264"
                    } else if lc.starts_with("vp09") || lc.starts_with("vp9") {
                        "vp9"
                    } else if lc.starts_with("av01") || lc.starts_with("av1") {
                        "av1"
                    } else if lc.starts_with("hev") || lc.starts_with("hvc") || lc.starts_with("h265") {
                        "hevc"
                    } else {
                        ""
                    };
                    if !norm_vc.is_empty() {
                        let list = codecs_by_q.entry(qk.clone()).or_default();
                        if !list.iter().any(|x| x == norm_vc) {
                            list.push(norm_vc.to_string());
                        }
                        if norm_vc == "h264" {
                            h264_by_q.insert(qk.clone(), true);
                        } else {
                            h264_by_q.entry(qk.clone()).or_insert(false);
                        }
                    }
                    let fps_val = f.get("fps").and_then(|x| x.as_f64()).unwrap_or(0.0).round() as u32;
                    if fps_val > 0 {
                        let cur = fps_by_q.entry(qk).or_insert(0);
                        if fps_val > *cur {
                            *cur = fps_val;
                        }
                    }
                }
            }
        }
    }
    if q_set.is_empty() {
        let w = v.get("width").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        let h = v.get("height").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        let short_side = if w > 0 && h > 0 { w.min(h) } else { h.max(w) };
        if short_side > 0 {
            if let Some(b) = bucket_resolution(short_side) {
                q_set.insert(b);
            }
        }
    }
    if !saw_audio_info {
        has_audio = true;
    }

    let qualities: Vec<u32> = q_set.into_iter().rev().collect();
    let res_val = serde_json::json!({
        "ok": true,
        "url": norm_url,
        "qualities": qualities,
        "has_audio": has_audio,
        "codecs_by_quality": codecs_by_q,
        "has_h264_by_quality": h264_by_q,
        "fps_by_quality": fps_by_q,
    });
    if let Ok(mut g) = cache.lock() {
        if g.len() > 80 {
            g.retain(|_, (ts, _)| ts.elapsed().as_secs() < 600);
            if g.len() > 80 {
                g.clear();
            }
        }
        g.insert(norm_url, (std::time::Instant::now(), res_val.clone()));
    }
    Ok(res_val)
}

#[tauri::command]
fn set_theme_cfg(
    settings: State<'_, SharedAppSettings>,
    preset: String,
    bg: String,
    panel: String,
    accent: String,
) -> Result<AppSettings, String> {
    let norm = normalize_theme_cfg(ThemeCfg { preset, bg, panel, accent });
    let updated = {
        let mut g = settings.lock().map_err(|_| "Ayar kilidi alınamadı.".to_string())?;
        g.theme_cfg = norm;
        save_app_settings(&g)?;
        g.clone()
    };
    Ok(updated)
}

#[tauri::command]
fn set_button_style(
    settings: State<'_, SharedAppSettings>,
    style: String,
) -> Result<AppSettings, String> {
    let norm = normalize_button_style(&style);
    let updated = {
        let mut g = settings
            .lock()
            .map_err(|_| "Ayar kilidi alınamadı.".to_string())?;
        g.button_style = norm;
        save_app_settings(&g)?;
        g.clone()
    };
    append_log(
        "INFO",
        &format!(
            "Eklenti buton stili güncellendi: {}",
            if updated.button_style == "sliding" {
                "Kayan"
            } else {
                "Klasik"
            }
        ),
    );
    Ok(updated)
}

fn start_local_bridge(
    app: AppHandle,
    status: SharedBridgeStatus,
    queue: SharedQueue,
    settings: SharedAppSettings,
) {
    std::thread::spawn(move || {
        let listener = match TcpListener::bind(BRIDGE_ADDR) {
            Ok(l) => l,
            Err(e) => {
                append_log("ERROR", &format!("Köprü başlatılamadı ({}): {}", BRIDGE_ADDR, e));
                return;
            }
        };

        for stream in listener.incoming().flatten() {
            let app_c = app.clone();
            let status_c = status.clone();
            let queue_c = queue.clone();
            let settings_c = settings.clone();
            std::thread::spawn(move || {
                let mut stream = stream;
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));

                let mut buf = Vec::with_capacity(4096);
                let mut tmp = [0u8; 1024];
                let header_end;
                loop {
                    match stream.read(&mut tmp) {
                        Ok(0) => return,
                        Ok(n) => {
                            buf.extend_from_slice(&tmp[..n]);
                            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                header_end = pos + 4;
                                break;
                            }
                            if buf.len() > 32768 {
                                return;
                            }
                        }
                        Err(_) => return,
                    }
                }

                let header_str = String::from_utf8_lossy(&buf[..header_end]).to_string();
                let first_line = header_str.lines().next().unwrap_or("");
                let mut parts = first_line.split_whitespace();
                let method = parts.next().unwrap_or("");
                let raw_path = parts.next().unwrap_or("");
                let (path, query_str) = match raw_path.split_once('?') {
                    Some((p, q)) => (p, q),
                    None => (raw_path, ""),
                };

                if method == "OPTIONS" {
                    write_http_response(&mut stream, "204 No Content", "text/plain", "");
                    return;
                }

                if method == "GET" && path == "/ping" {
                    let body = serde_json::json!({ "ok": true, "version": CURRENT_VERSION }).to_string();
                    write_http_response(&mut stream, "200 OK", "application/json", &body);
                    return;
                }

                if method == "GET" && path == "/api/hardware" {
                    let hw = match find_tool_dir()
                        .map(|d| d.join("ffmpeg.exe"))
                        .filter(|p| p.exists())
                    {
                        Some(ff) => hardware::build_hardware_profile(&ff, get_cached_missing_codecs()),
                        None => hardware::HardwareProfile {
                            gpu: "Unknown GPU".into(),
                            encoder: "libx264".into(),
                            hwaccel: None,
                            tier: "cpu".into(),
                            has_hw_encoder: false,
                            hw_decode: hardware::HwDecodeSupport {
                                h264: false,
                                vp9: false,
                                av1: false,
                            },
                            has_external_player: false,
                            missing_codecs: Vec::new(),
                        },
                    };
                    let body = serde_json::to_string(&hw).unwrap_or_else(|_| "{}".to_string());
                    write_http_response(&mut stream, "200 OK", "application/json", &body);
                    return;
                }

                if method == "GET" && path == "/api/settings" {
                    let (style_val, theme_val, lang_val) = settings_c
                        .lock()
                        .map(|g| (normalize_button_style(&g.button_style), normalize_theme_cfg(g.theme_cfg.clone()), normalize_language(&g.language)))
                        .unwrap_or_else(|_| (default_button_style(), ThemeCfg::default(), default_language()));
                    let body = serde_json::json!({
                        "button_style": style_val,
                        "theme_cfg": theme_val,
                        "language": lang_val
                    }).to_string();
                    write_http_response(&mut stream, "200 OK", "application/json", &body);
                    return;
                }

                if method == "GET" && path == "/api/qualities" {
                    let target_url = get_query_param(query_str, "url").unwrap_or_default();
                    match probe_video_qualities(&target_url) {
                        Ok(val) => {
                            write_http_response(&mut stream, "200 OK", "application/json", &val.to_string());
                        }
                        Err(e) => {
                            let body = serde_json::json!({ "ok": false, "error": e }).to_string();
                            write_http_response(&mut stream, "400 Bad Request", "application/json", &body);
                        }
                    }
                    return;
                }

                if method == "GET" && path == "/api/status" {
                    let (style_val, theme_val, lang_val) = settings_c
                        .lock()
                        .map(|g| (normalize_button_style(&g.button_style), normalize_theme_cfg(g.theme_cfg.clone()), normalize_language(&g.language)))
                        .unwrap_or_else(|_| (default_button_style(), ThemeCfg::default(), default_language()));
                    let theme_json = serde_json::to_value(&theme_val).unwrap_or_else(|_| serde_json::json!({}));
                    let body = status_c
                        .lock()
                        .map(|g| {
                            let mut val = serde_json::to_value(&*g).unwrap_or_else(|_| serde_json::json!({}));
                            if let Some(obj) = val.as_object_mut() {
                                obj.insert("button_style".to_string(), serde_json::Value::String(style_val.clone()));
                                obj.insert("theme_cfg".to_string(), theme_json.clone());
                                obj.insert("language".to_string(), serde_json::Value::String(lang_val.clone()));
                            }
                            val.to_string()
                        })
                        .unwrap_or_else(|_| serde_json::json!({
                            "button_style": style_val,
                            "theme_cfg": theme_val,
                            "language": lang_val
                        }).to_string());
                    write_http_response(&mut stream, "200 OK", "application/json", &body);
                    return;
                }

                if method == "GET" && path == "/api/queue" {
                    let body = queue_c
                        .inner
                        .lock()
                        .map(|g| serde_json::to_string(&g.items).unwrap_or_else(|_| "[]".to_string()))
                        .unwrap_or_else(|_| "[]".to_string());
                    write_http_response(&mut stream, "200 OK", "application/json", &body);
                    return;
                }

                if method == "POST" && path == "/api/download" {
                    let content_length: usize = header_str
                        .lines()
                        .find_map(|l| {
                            let lower = l.to_ascii_lowercase();
                            if lower.starts_with("content-length:") {
                                l.split(':').nth(1)?.trim().parse().ok()
                            } else {
                                None
                            }
                        })
                        .unwrap_or(0);

                    let mut body_bytes = buf[header_end..].to_vec();
                    while body_bytes.len() < content_length && body_bytes.len() < 65536 {
                        match stream.read(&mut tmp) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => body_bytes.extend_from_slice(&tmp[..n]),
                        }
                    }
                    if content_length > 0 && body_bytes.len() > content_length {
                        body_bytes.truncate(content_length);
                    }

                    let req: BridgeDownloadReq = match serde_json::from_slice(&body_bytes) {
                        Ok(r) => r,
                        Err(_) => {
                            write_http_response(
                                &mut stream,
                                "400 Bad Request",
                                "application/json",
                                r#"{"error":"Geçersiz istek verisi."}"#,
                            );
                            return;
                        }
                    };

                    let opts = DownloadOptions {
                        url: req.url,
                        title: req.title.unwrap_or_default(),
                        thumbnail: req.thumbnail.unwrap_or_default(),
                        format: req.format,
                        quality: req.quality,
                        fps: req.fps,
                        bitrate: req.bitrate,
                        trim_start: req.trim_start.unwrap_or_default(),
                        trim_end: req.trim_end.unwrap_or_default(),
                        sub_lang: req.sub_lang.unwrap_or_default(),
                        sub_mode: req.sub_mode.unwrap_or_else(|| "none".to_string()),
                        sub_auto: req.sub_auto.unwrap_or(false),
                        compress_enabled: req.compress_enabled.unwrap_or(false),
                        compress_preset: normalize_compress_preset(req.compress_preset.as_deref()),
                        compress_target_mb: normalize_compress_mb(req.compress_target_mb),
                        compress_codec: normalize_compress_codec(req.compress_codec.as_deref()),
                        music_artist: req.music_artist.unwrap_or_default(),
                        music_album: req.music_album.unwrap_or_default(),
                        music_duration: req.music_duration.unwrap_or(0),
                        format_mode: normalize_format_mode(req.format_mode.as_deref()),
                        source: req.source,
                    };

                    match enqueue_job(&app_c, &queue_c, &status_c, opts, false) {
                        Ok((item, _)) => {
                            let body = serde_json::json!({
                                "ok": true,
                                "queued": true,
                                "queue_id": item.id,
                                "message": "Kuyruğa eklendi."
                            })
                            .to_string();
                            write_http_response(&mut stream, "200 OK", "application/json", &body);
                        }
                        Err(e) => {
                            let body = serde_json::json!({ "error": e }).to_string();
                            write_http_response(&mut stream, "400 Bad Request", "application/json", &body);
                        }
                    }
                    return;
                }

                write_http_response(
                    &mut stream,
                    "404 Not Found",
                    "application/json",
                    r#"{"error":"Bulunamadı"}"#,
                );
            });
        }
    });
}

fn normalize_format_mode(raw: Option<&str>) -> String {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("direct_h264") => "direct_h264".to_string(),
        Some("original") => "original".to_string(),
        Some("transcode_h264") => "transcode_h264".to_string(),
        _ => "auto".to_string(),
    }
}

static MISSING_CODECS_CACHE: std::sync::OnceLock<
    std::sync::Mutex<Option<(std::time::Instant, Vec<String>)>>,
> = std::sync::OnceLock::new();

static COMPRESS_CANCEL: std::sync::OnceLock<std::sync::Arc<gpu_encode::CancelHandle>> =
    std::sync::OnceLock::new();

fn get_compress_cancel() -> std::sync::Arc<gpu_encode::CancelHandle> {
    COMPRESS_CANCEL
        .get_or_init(|| std::sync::Arc::new(gpu_encode::CancelHandle::default()))
        .clone()
}

#[tauri::command]
fn cancel_compress() {
    get_compress_cancel().cancel();
}

fn store_missing_codecs_cache(list: Vec<String>) {
    let cache = MISSING_CODECS_CACHE.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut g) = cache.lock() {
        *g = Some((std::time::Instant::now(), list));
    }
}

fn get_cached_missing_codecs() -> Vec<String> {
    let cache = MISSING_CODECS_CACHE.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(g) = cache.lock() {
        if let Some((ts, ref list)) = *g {
            if ts.elapsed().as_secs() < 600 {
                return list.clone();
            }
        }
    }
    let rep = detect_media_playback_support_sync();
    let mut missing = Vec::new();
    if !rep.vp9_installed {
        missing.push("vp9".to_string());
    }
    if !rep.av1_installed {
        missing.push("av1".to_string());
    }
    if !rep.hevc_installed {
        missing.push("hevc".to_string());
    }
    missing
}

fn bucket_resolution(short_side: u32) -> Option<u32> {
    if short_side >= 2000 {
        Some(2160)
    } else if short_side >= 1300 {
        Some(1440)
    } else if short_side >= 900 {
        Some(1080)
    } else if short_side >= 600 {
        Some(720)
    } else if short_side >= 420 {
        Some(480)
    } else if short_side >= 300 {
        Some(360)
    } else if short_side >= 140 {
        Some(240)
    } else {
        None
    }
}

fn is_common_auto_sub_lang(code: &str) -> bool {
    let lc = code.to_ascii_lowercase();
    if lc.ends_with("-orig") {
        return true;
    }
    matches!(
        lc.as_str(),
        "tr" | "en" | "de" | "fr" | "es" | "ru" | "ja" | "ko" | "ar" | "it" | "pt"
    ) || lc.starts_with("tr-")
        || lc.starts_with("en-")
}

fn extract_sub_name(val: &serde_json::Value, lang: &str) -> String {
    if let Some(arr) = val.as_array() {
        for item in arr {
            if let Some(name) = item.get("name").and_then(|x| x.as_str()) {
                if !name.trim().is_empty() {
                    return name.trim().to_string();
                }
            }
        }
    }
    lang.to_string()
}

fn sub_sort_key(opt: &SubtitleOption) -> (u8, u8, String) {
    let auto_rank = if opt.is_auto { 1 } else { 0 };
    let lc = opt.lang.to_ascii_lowercase();
    let lang_rank = if lc == "tr" || lc.starts_with("tr-") {
        0
    } else if lc == "en" || lc.starts_with("en-") {
        1
    } else {
        2
    };
    (auto_rank, lang_rank, lc)
}

#[tauri::command]
async fn fetch_video_info(url: String) -> Result<VideoPreview, String> {
    let raw_url = url.trim().to_string();
    if raw_url.is_empty() {
        return Err("Önizleme için bir video linki gir.".to_string());
    }
    if is_invalid_ig_collection_url(&raw_url) {
        return Err("Geçersiz Instagram Reels sayfa/ses linki. Videonun kendi linkini (/reel/KOD/) kullan.".to_string());
    }
    let norm_url = normalize_instagram_url(&raw_url);

    tauri::async_runtime::spawn_blocking(move || {
        let dir = find_tool_dir().ok_or_else(|| {
            "Gerekli araçlar bulunamadı. 'Ayarlar & Kurulum' sekmesinden araçları kur.".to_string()
        })?;
        let ytdlp_path = dir.join("yt-dlp.exe");
        let deno_opt = find_deno_path(&dir);
        let cookies_opt = find_cookies_file();

        let mut cmd = silent_cmd(&ytdlp_path);
        let old_path = std::env::var("PATH").unwrap_or_default();
        cmd.env("PATH", format!("{};{}", dir.display(), old_path));
        cmd.env("PYTHONIOENCODING", "utf-8");
        cmd.args([
            "--dump-single-json",
            "--no-download",
            "--no-playlist",
            "--no-warnings",
        ]);
        let _ = &deno_opt;
        if let Some(js_rt) = find_js_runtime_arg(&dir) {
            cmd.args(["--js-runtimes", js_rt.as_str()]);
        }
        if let Some(ref cookies_path) = cookies_opt {
            cmd.arg("--cookies").arg(cookies_path);
        }
        cmd.arg(&norm_url);

        let output = cmd
            .output()
            .map_err(|e| format!("Bilgi alınamadı: {}", e))?;

        if !output.status.success() {
            let err_s = String::from_utf8_lossy(&output.stderr);
            let tail = tail_utf8(&err_s, 300);
            append_log("WARN", &format!("[onizleme] Hata ({}): {}", norm_url, tail));
            return Err(if tail.is_empty() {
                "Video bilgisi alınamadı.".to_string()
            } else {
                format!("Video bilgisi alınamadı: {}", tail)
            });
        }

        let v: serde_json::Value = serde_json::from_slice(&output.stdout)
            .map_err(|_| "Video bilgisi ayrıştırılamadı.".to_string())?;

        let title = v
            .get("title")
            .and_then(|x| x.as_str())
            .unwrap_or("Başlıksız Video")
            .to_string();
        let uploader = v
            .get("uploader")
            .and_then(|x| x.as_str())
            .or_else(|| v.get("channel").and_then(|x| x.as_str()))
            .or_else(|| v.get("extractor_key").and_then(|x| x.as_str()))
            .unwrap_or("")
            .to_string();
        let platform = v
            .get("extractor_key")
            .and_then(|x| x.as_str())
            .or_else(|| v.get("extractor").and_then(|x| x.as_str()))
            .unwrap_or("")
            .to_string();
        let duration = v
            .get("duration")
            .and_then(|x| x.as_f64())
            .map(|d| d.max(0.0).round() as u64)
            .unwrap_or(0);
        let is_live = v.get("is_live").and_then(|x| x.as_bool()).unwrap_or(false);

        let thumbnail = v
            .get("thumbnail")
            .and_then(|x| x.as_str())
            .map(|s| s.to_string())
            .or_else(|| {
                v.get("thumbnails")
                    .and_then(|x| x.as_array())
                    .and_then(|arr| {
                        arr.iter()
                            .rev()
                            .find_map(|t| t.get("url").and_then(|u| u.as_str()).map(|s| s.to_string()))
                    })
            })
            .unwrap_or_default();

        let mut q_set: BTreeSet<u32> = BTreeSet::new();
        let mut max_w: u32 = v.get("width").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        let mut max_h: u32 = v.get("height").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        let mut max_fps: f64 = v.get("fps").and_then(|x| x.as_f64()).unwrap_or(0.0);
        if let Some(formats) = v.get("formats").and_then(|x| x.as_array()) {
            for f in formats {
                let vcodec = f.get("vcodec").and_then(|x| x.as_str()).unwrap_or("none");
                if vcodec == "none" {
                    continue;
                }
                let w = f.get("width").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                let h = f.get("height").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                let fps_v = f.get("fps").and_then(|x| x.as_f64()).unwrap_or(0.0);
                if fps_v > max_fps && fps_v <= 240.0 {
                    max_fps = fps_v;
                }
                if (w as u64) * (h as u64) > (max_w as u64) * (max_h as u64) {
                    max_w = w;
                    max_h = h;
                }
                let short = match (w, h) {
                    (0, hh) => hh,
                    (ww, 0) => ww,
                    (ww, hh) => ww.min(hh),
                };
                if let Some(bucket) = bucket_resolution(short) {
                    q_set.insert(bucket);
                }
            }
        }
        let qualities: Vec<u32> = q_set.into_iter().rev().collect();

        let mut manual_langs: BTreeSet<String> = BTreeSet::new();
        let mut subtitles: Vec<SubtitleOption> = Vec::new();
        if let Some(obj) = v.get("subtitles").and_then(|x| x.as_object()) {
            for (lang, val) in obj {
                if lang == "live_chat" {
                    continue;
                }
                manual_langs.insert(lang.clone());
                subtitles.push(SubtitleOption {
                    lang: lang.clone(),
                    name: extract_sub_name(val, lang),
                    is_auto: false,
                });
            }
        }
        if let Some(obj) = v.get("automatic_captions").and_then(|x| x.as_object()) {
            for (lang, val) in obj {
                if lang == "live_chat" || manual_langs.contains(lang) || !is_common_auto_sub_lang(lang) {
                    continue;
                }
                subtitles.push(SubtitleOption {
                    lang: lang.clone(),
                    name: extract_sub_name(val, lang),
                    is_auto: true,
                });
            }
        }
        subtitles.sort_by_key(sub_sort_key);
        subtitles.truncate(40);

        Ok(VideoPreview {
            url: norm_url,
            title,
            uploader,
            platform,
            duration,
            thumbnail,
            is_live,
            qualities,
            width: max_w,
            height: max_h,
            fps: if max_fps > 1.0 { max_fps } else { 30.0 },
            subtitles,
        })
    })
    .await
    .map_err(|e| format!("Önizleme görevi hatası: {}", e))?
}

#[tauri::command]
fn enqueue_download(
    app: AppHandle,
    queue: State<'_, SharedQueue>,
    bridge: State<'_, SharedBridgeStatus>,
    req: EnqueueReq,
) -> Result<QueueItem, String> {
    let opts = DownloadOptions {
        url: req.url,
        title: req.title.unwrap_or_default(),
        thumbnail: req.thumbnail.unwrap_or_default(),
        format: req.format,
        quality: req.quality,
        fps: req.fps,
        bitrate: req.bitrate,
        trim_start: req.trim_start.unwrap_or_default(),
        trim_end: req.trim_end.unwrap_or_default(),
        sub_lang: req.sub_lang.unwrap_or_default(),
        sub_mode: req.sub_mode.unwrap_or_else(|| "none".to_string()),
        sub_auto: req.sub_auto.unwrap_or(false),
        compress_enabled: req.compress_enabled.unwrap_or(false),
        compress_preset: normalize_compress_preset(req.compress_preset.as_deref()),
        compress_target_mb: normalize_compress_mb(req.compress_target_mb),
        compress_codec: normalize_compress_codec(req.compress_codec.as_deref()),
        music_artist: String::new(),
        music_album: String::new(),
        music_duration: 0,
        format_mode: normalize_format_mode(req.format_mode.as_deref()),
        source: req.source.unwrap_or_else(|| "uygulama".to_string()),
    };
    let (item, _) = enqueue_job(&app, queue.inner(), bridge.inner(), opts, false)?;
    Ok(item)
}

#[tauri::command]
fn get_queue(queue: State<'_, SharedQueue>) -> Vec<QueueItem> {
    queue
        .inner
        .lock()
        .map(|g| g.items.clone())
        .unwrap_or_default()
}

#[tauri::command]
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

#[tauri::command]
fn remove_queue_item(app: AppHandle, queue: State<'_, SharedQueue>, id: u64) -> Result<(), String> {
    let snap = {
        let mut q = queue
            .inner
            .lock()
            .map_err(|_| "Kuyruk kilidi alınamadı.".to_string())?;
        if q.active_ids.contains(&id) {
            return Err("Aktif indirmeyi önce iptal et.".to_string());
        }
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
}

#[tauri::command]
fn clear_finished_queue(app: AppHandle, queue: State<'_, SharedQueue>) {
    let snap = {
        if let Ok(mut q) = queue.inner.lock() {
            let removed: Vec<u64> = q
                .items
                .iter()
                .filter(|it| matches!(it.status.as_str(), "done" | "error" | "cancelled"))
                .map(|it| it.id)
                .collect();
            for rid in removed { q.history_opts.remove(&rid); }
            q.items
                .retain(|it| !matches!(it.status.as_str(), "done" | "error" | "cancelled"));
            Some(q.items.clone())
        } else {
            None
        }
    };
    if let Some(items) = snap {
        persist_queue_from_state(queue.inner());
        emit_queue_snapshot(&app, &items);
    }
}

#[tauri::command]
fn get_queue_paused(queue: State<'_, SharedQueue>) -> bool {
    queue.inner.lock().map(|g| g.paused).unwrap_or(false)
}

#[tauri::command]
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

#[tauri::command]
fn retry_queue_item(
    app: AppHandle,
    queue: State<'_, SharedQueue>,
    bridge: State<'_, SharedBridgeStatus>,
    id: u64,
) -> Result<QueueItem, String> {
    let opts = {
        let q = queue.inner.lock().map_err(|_| "Kuyruk kilidi alinamadi.".to_string())?;
        let ok = q.items.iter().any(|it| it.id == id && matches!(it.status.as_str(), "error" | "cancelled" | "interrupted"));
        if !ok {
            return Err("Yaln?zca hatal? veya iptal edilen indirmeler tekrar denenebilir.".to_string());
        }
        q.history_opts
            .get(&id)
            .cloned()
            .ok_or_else(|| "Orijinal ayarlar bulunamad?; linki yeniden ekle.".to_string())?
    };
    let (item, _) = enqueue_job(&app, queue.inner(), bridge.inner(), opts, false)?;
    let snap = if let Ok(mut q) = queue.inner.lock() {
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

#[tauri::command]
fn get_app_version() -> String {
    CURRENT_VERSION.to_string()
}

#[tauri::command]
fn check_local_tools() -> String {
    let dir = match find_tool_dir() {
        Some(d) => d,
        None => return "Kurulu değil (yt-dlp ve ffmpeg eksik)".to_string(),
    };
    let yt = dir.join("yt-dlp.exe").exists();
    let ff = dir.join("ffmpeg.exe").exists();
    let fp = dir.join("ffprobe.exe").exists();
    let dn = find_deno_path(&dir).is_some();
    let mb = dir_size_mb(&dir);

    if yt && ff && fp {
        if dn {
            format!(
                "Hazır (yt-dlp + ffmpeg + ffprobe + deno, ~{:.0} MB): {}",
                mb,
                dir.display()
            )
        } else {
            format!(
                "Hazır (yt-dlp + ffmpeg + ffprobe, ~{:.0} MB): {}",
                mb,
                dir.display()
            )
        }
    } else {
        format!(
            "Eksik var -> yt-dlp: {}, ffmpeg: {}, ffprobe: {}, deno (opsiyonel): {} ({})",
            if yt { "Var" } else { "Yok" },
            if ff { "Var" } else { "Yok" },
            if fp { "Var" } else { "Yok" },
            if dn { "Var" } else { "Yok" },
            dir.display()
        )
    }
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Serialize, Clone)]
struct UpdateStatus {
    phase: String, // "idle" | "checking" | "downloading" | "ready" | "up_to_date" | "error" | "unsupported"
    current: String,
    latest: String,
    notes: String,
    progress: i16,
    error: String,
    has_ready_update: bool,
}

struct UpdateState {
    phase: String,
    current: String,
    latest: String,
    notes: String,
    progress: i16,
    error: String,
    pending_asset: Option<velopack::VelopackAsset>,
}

impl UpdateState {
    fn new() -> Self {
        Self {
            phase: "idle".to_string(),
            current: CURRENT_VERSION.to_string(),
            latest: String::new(),
            notes: String::new(),
            progress: 0,
            error: String::new(),
            pending_asset: None,
        }
    }

    fn to_dto(&self) -> UpdateStatus {
        UpdateStatus {
            phase: self.phase.clone(),
            current: self.current.clone(),
            latest: self.latest.clone(),
            notes: self.notes.clone(),
            progress: self.progress,
            error: self.error.clone(),
            has_ready_update: self.phase == "ready" && self.pending_asset.is_some(),
        }
    }
}

type SharedUpdateState = Arc<Mutex<UpdateState>>;

fn snapshot_update_status(state: &SharedUpdateState) -> UpdateStatus {
    state
        .lock()
        .map(|g| g.to_dto())
        .unwrap_or_else(|_| UpdateState::new().to_dto())
}

fn emit_update_status(app: &AppHandle, state: &SharedUpdateState) {
    let _ = app.emit("update-status", snapshot_update_status(state));
}

fn create_update_manager() -> Result<velopack::UpdateManager, String> {
    let repo = GITHUB_REPO.trim().trim_matches('/');
    if repo.is_empty() || !repo.contains('/') {
        return Err("GitHub repo adı ayarlanmamış. src/main.rs içindeki GITHUB_REPO satırını güncelle.".to_string());
    }
    let repo_url = format!("https://github.com/{}", repo);
    let source = velopack::sources::GithubSource::new(&repo_url, None, false);
    velopack::UpdateManager::new(source, None, None).map_err(|e| e.to_string())
}

fn is_any_download_busy(bridge: &SharedBridgeStatus, queue: &SharedQueue) -> bool {
    let q_busy = queue
        .inner
        .lock()
        .map(|g| !g.active_ids.is_empty() || !g.pending.is_empty())
        .unwrap_or(false);
    let b_busy = bridge.lock().map(|g| g.active).unwrap_or(false);
    q_busy || b_busy
}

fn run_update_check_and_download(app: &AppHandle, state: &SharedUpdateState, manual: bool) -> UpdateStatus {
    {
        let mut g = match state.lock() {
            Ok(g) => g,
            Err(_) => return UpdateState::new().to_dto(),
        };
        if g.phase == "checking" || g.phase == "downloading" {
            return g.to_dto();
        }
        if g.phase == "ready" && !manual {
            return g.to_dto();
        }
        if g.phase == "ready" && manual && g.pending_asset.is_some() {
            return g.to_dto();
        }
        g.phase = "checking".to_string();
        g.error.clear();
    }
    emit_update_status(app, state);

    let manager = match create_update_manager() {
        Ok(m) => m,
        Err(e) => {
            append_log("WARN", &format!("Velopack kurulumu algılanmadı: {}", e));
            if let Ok(mut g) = state.lock() {
                g.phase = "unsupported".to_string();
                g.error = "Yerinde güncelleme yalnızca Velopack kurulumunda çalışır. Geçiş için GitHub'daki Setup.exe ile tek seferlik kurulum yap.".to_string();
                g.pending_asset = None;
            }
            emit_update_status(app, state);
            return snapshot_update_status(state);
        }
    };

    let installed_ver = manager.get_current_version_as_string();
    if let Ok(mut g) = state.lock() {
        if !installed_ver.trim().is_empty() {
            g.current = installed_ver.clone();
        }
    }

    if let Some(pending) = manager.get_update_pending_restart() {
        let ver = pending.Version.clone();
        append_log("INFO", &format!("Bekleyen Velopack güncellemesi hazır: v{}", ver));
        if let Ok(mut g) = state.lock() {
            g.phase = "ready".to_string();
            g.latest = ver;
            g.notes = pending.NotesMarkdown.clone();
            g.progress = 100;
            g.error.clear();
            g.pending_asset = Some(pending);
        }
        emit_update_status(app, state);
        return snapshot_update_status(state);
    }

    let check_res = manager.check_for_updates();
    let info = match check_res {
        Ok(velopack::UpdateCheck::RemoteIsEmpty) | Ok(velopack::UpdateCheck::NoUpdateAvailable) => {
            append_log("INFO", &format!("Velopack kontrolü: uygulama güncel (v{}).", installed_ver));
            if let Ok(mut g) = state.lock() {
                g.phase = "up_to_date".to_string();
                g.latest = g.current.clone();
                g.progress = 0;
                g.error.clear();
                g.pending_asset = None;
            }
            emit_update_status(app, state);
            return snapshot_update_status(state);
        }
        Ok(velopack::UpdateCheck::UpdateAvailable(info)) => info,
        Err(e) => {
            append_log("WARN", &format!("Velopack güncelleme kontrol hatası: {}", e));
            if let Ok(mut g) = state.lock() {
                g.phase = "error".to_string();
                g.error = format!("Güncelleme kontrol edilemedi: {}", e);
                g.progress = 0;
                g.pending_asset = None;
            }
            emit_update_status(app, state);
            return snapshot_update_status(state);
        }
    };

    let target_ver = info.TargetFullRelease.Version.clone();
    let target_notes = info.TargetFullRelease.NotesMarkdown.clone();
    let fallback_asset = info.TargetFullRelease.clone();

    append_log("INFO", &format!("Yeni sürüm bulundu (v{}), arka planda indiriliyor...", target_ver));
    if let Ok(mut g) = state.lock() {
        g.phase = "downloading".to_string();
        g.latest = target_ver.clone();
        g.notes = target_notes.clone();
        g.progress = 0;
        g.error.clear();
        g.pending_asset = None;
    }
    emit_update_status(app, state);
    emit_progress(
        app,
        "update",
        &format!("v{} arka planda indiriliyor...", target_ver),
        0.0,
        "-",
        "-",
    );

    let (tx, rx) = mpsc::channel::<i16>();
    let app_p = app.clone();
    let state_p = state.clone();
    let ver_p = target_ver.clone();
    let prog_thread = std::thread::spawn(move || {
        let mut last_pct: i16 = -1;
        while let Ok(pct) = rx.recv() {
            let clamped = pct.clamp(0, 100);
            if clamped == last_pct {
                continue;
            }
            last_pct = clamped;
            if let Ok(mut g) = state_p.lock() {
                if g.phase == "downloading" {
                    g.progress = clamped;
                }
            }
            emit_update_status(&app_p, &state_p);
            emit_progress(
                &app_p,
                "update",
                &format!("v{} arka planda indiriliyor...", ver_p),
                clamped as f32,
                "-",
                "-",
            );
        }
    });

    let dl_res = manager.download_updates(&*info, Some(tx));
    let _ = prog_thread.join();

    match dl_res {
        Ok(()) => {
            let ready_asset = manager.get_update_pending_restart().unwrap_or(fallback_asset);
            let ready_ver = ready_asset.Version.clone();
            append_log("INFO", &format!("v{} arka planda indirildi ve kuruluma hazır.", ready_ver));
            if let Ok(mut g) = state.lock() {
                g.phase = "ready".to_string();
                g.latest = ready_ver.clone();
                g.notes = ready_asset.NotesMarkdown.clone();
                g.progress = 100;
                g.error.clear();
                g.pending_asset = Some(ready_asset);
            }
            emit_update_status(app, state);
            emit_progress(
                app,
                "update",
                &format!("v{} hazır — yeniden başlat ve güncelle.", ready_ver),
                100.0,
                "-",
                "0s",
            );
        }
        Err(e) => {
            append_log("ERROR", &format!("Velopack güncelleme indirme hatası: {}", e));
            if let Ok(mut g) = state.lock() {
                g.phase = "error".to_string();
                g.error = format!("Güncelleme indirilemedi: {}", e);
                g.progress = 0;
                g.pending_asset = None;
            }
            emit_update_status(app, state);
        }
    }

    snapshot_update_status(state)
}

fn start_auto_update_check(app: AppHandle, state: SharedUpdateState) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let _ = run_update_check_and_download(&app, &state, false);
    });
}

#[tauri::command]
fn get_update_status(state: State<'_, SharedUpdateState>) -> UpdateStatus {
    snapshot_update_status(state.inner())
}

#[tauri::command]
async fn check_for_update(
    app: AppHandle,
    state: State<'_, SharedUpdateState>,
) -> Result<UpdateStatus, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || run_update_check_and_download(&app, &st, true))
        .await
        .map_err(|e| format!("Güncelleme kontrol görevi hatası: {}", e))
}

#[tauri::command]
fn apply_update_and_restart(
    app: AppHandle,
    state: State<'_, SharedUpdateState>,
    bridge: State<'_, SharedBridgeStatus>,
    queue: State<'_, SharedQueue>,
    exit_flag: State<'_, SharedExitFlag>,
) -> Result<String, String> {
    let _ = (bridge, queue);

    let pending_asset = {
        let g = state.lock().map_err(|_| "Güncelleme durumu okunamadı.".to_string())?;
        if g.phase == "downloading" {
            return Err("Güncelleme hâlâ indiriliyor. Tamamlanmasını bekle.".to_string());
        }
        if g.phase != "ready" {
            return Err("Kuruluma hazır indirilmiş bir güncelleme yok.".to_string());
        }
        g.pending_asset.clone()
    };

    let manager = create_update_manager()
        .map_err(|e| format!("Velopack güncelleme yöneticisi başlatılamadı: {}", e))?;

    let asset = pending_asset
        .or_else(|| manager.get_update_pending_restart())
        .ok_or_else(|| "Kuruluma hazır güncelleme paketi bulunamadı.".to_string())?;

    let ver = asset.Version.clone();
    manager
        .wait_exit_then_apply_updates(&asset, false, true, Vec::<String>::new())
        .map_err(|e| format!("Güncelleme uygulanamadı: {}", e))?;

    append_log("INFO", &format!("v{} güncellemesi uygulanıyor, uygulama yeniden başlatılıyor.", ver));
    shutdown_queue_and_processes(&app);
    exit_flag.store(true, Ordering::SeqCst);

    let app_exit = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(350));
        app_exit.exit(0);
    });

    Ok(format!("v{} kuruluyor, Şipşak yeniden başlatılıyor...", ver))
}

#[tauri::command]
async fn install_local_ytdlp(app: AppHandle, include_deno: Option<bool>) -> Result<String, String> {
    let want_deno = include_deno.unwrap_or(false);
    let existing = find_tool_dir();
    let bundled_ok = existing
        .as_ref()
        .map(|d| {
            d.join("yt-dlp.exe").exists()
                && d.join("ffmpeg.exe").exists()
                && d.join("ffprobe.exe").exists()
        })
        .unwrap_or(false);
    let deno_already = existing
        .as_ref()
        .map(|d| find_deno_path(d).is_some())
        .unwrap_or(false);

    let bin = app_bin_dir();
    fs::create_dir_all(&bin).map_err(|e| format!("Klasör oluşturulamadı: {}", e))?;

    if !bundled_ok {
        let yt_target = bin.join("yt-dlp.exe");
        if !yt_target.exists() {
            emit_progress(&app, "install", "yt-dlp.exe indiriliyor...", 15.0, "-", "-");
            let s = silent_cmd("curl.exe")
                .args([
                    "-fsSL",
                    "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe",
                    "-o",
                    &yt_target.to_string_lossy(),
                ])
                .status()
                .map_err(|e| format!("yt-dlp indirilemedi: {}", e))?;
            if !s.success() || !yt_target.exists() {
                let _ = fs::remove_file(&yt_target);
                return Err("yt-dlp.exe indirilemedi. İnternet bağlantını kontrol et.".to_string());
            }
        }

        let ff_target = bin.join("ffmpeg.exe");
        let fp_target = bin.join("ffprobe.exe");
        if !ff_target.exists() || !fp_target.exists() {
            emit_progress(
                &app,
                "install",
                "ffmpeg ve ffprobe indiriliyor (biraz sürebilir)...",
                65.0,
                "-",
                "-",
            );
            let ff_zip = bin.join("ffmpeg.zip");
            let ff_tmp = bin.join("ff_tmp");
            let s = silent_cmd("curl.exe")
                .args([
                    "-fsSL",
                    "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip",
                    "-o",
                    &ff_zip.to_string_lossy(),
                ])
                .status()
                .map_err(|e| format!("FFmpeg indirilemedi: {}", e))?;
            if !s.success() || !ff_zip.exists() {
                let _ = fs::remove_file(&ff_zip);
                return Err("ffmpeg indirilemedi. İnternet bağlantını kontrol et.".to_string());
            }
            emit_progress(&app, "install", "ffmpeg çıkarılıyor...", 90.0, "-", "-");
            let ps_cmd = format!(
                "Expand-Archive -Path '{}' -DestinationPath '{}' -Force; Get-ChildItem -Path '{}' -Recurse -Filter 'ffmpeg.exe' | Copy-Item -Destination '{}' -Force; Get-ChildItem -Path '{}' -Recurse -Filter 'ffprobe.exe' | Copy-Item -Destination '{}' -Force",
                ff_zip.display(),
                ff_tmp.display(),
                ff_tmp.display(),
                bin.join("ffmpeg.exe").display(),
                ff_tmp.display(),
                bin.join("ffprobe.exe").display()
            );
            let _ = silent_cmd("powershell")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_cmd])
                .status();
            let _ = fs::remove_file(&ff_zip);
            let _ = fs::remove_dir_all(&ff_tmp);
        }
    }

    let deno_target = bin.join("deno.exe");
    if want_deno && !deno_target.exists() && !deno_already {
        emit_progress(&app, "install", "deno.exe indiriliyor...", 40.0, "-", "-");
        let deno_zip = bin.join("deno.zip");
        let s = silent_cmd("curl.exe")
            .args([
                "-fsSL",
                "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip",
                "-o",
                &deno_zip.to_string_lossy(),
            ])
            .status()
            .map_err(|e| format!("Deno indirilemedi: {}", e))?;
        if s.success() && deno_zip.exists() {
            emit_progress(&app, "install", "deno.exe çıkarılıyor...", 55.0, "-", "-");
            let ps_cmd = format!(
                "Expand-Archive -Path '{}' -DestinationPath '{}' -Force",
                deno_zip.display(),
                bin.display()
            );
            let _ = silent_cmd("powershell")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_cmd])
                .status();
        }
        let _ = fs::remove_file(&deno_zip);
    }

    emit_progress(&app, "install", "Kurulum tamamlandı!", 100.0, "-", "0s");
    Ok(check_local_tools())
}

#[tauri::command]
async fn update_local_ytdlp() -> Result<String, String> {
    let dir = find_tool_dir().ok_or_else(|| "Önce araçları kurmalısın.".to_string())?;
    let ytdlp_path = dir.join("yt-dlp.exe");
    let output = silent_cmd(&ytdlp_path)
        .arg("-U")
        .output()
        .map_err(|e| format!("yt-dlp güncellenemedi: {}", e))?;

    let out = String::from_utf8_lossy(&output.stdout).to_string();
    let err = String::from_utf8_lossy(&output.stderr).to_string();
    if output.status.success() {
        Ok(if out.trim().is_empty() {
            "yt-dlp güncel.".to_string()
        } else {
            out.trim().to_string()
        })
    } else {
        Err(if err.trim().is_empty() {
            out.trim().to_string()
        } else {
            err.trim().to_string()
        })
    }
}

#[tauri::command]
async fn download_local(
    app: AppHandle,
    queue: State<'_, SharedQueue>,
    bridge: State<'_, SharedBridgeStatus>,
    url: String,
    format: String,
    quality: String,
    fps: String,
    bitrate: String,
    trim_start: Option<String>,
    trim_end: Option<String>,
    sub_lang: Option<String>,
    sub_mode: Option<String>,
    sub_auto: Option<bool>,
    compress_enabled: Option<bool>,
    compress_preset: Option<String>,
    compress_target_mb: Option<f64>,
    compress_codec: Option<String>,
    title: Option<String>,
    thumbnail: Option<String>,
) -> Result<String, String> {
    let opts = DownloadOptions {
        url,
        title: title.unwrap_or_default(),
        thumbnail: thumbnail.unwrap_or_default(),
        format,
        quality,
        fps,
        bitrate,
        trim_start: trim_start.unwrap_or_default(),
        trim_end: trim_end.unwrap_or_default(),
        sub_lang: sub_lang.unwrap_or_default(),
        sub_mode: sub_mode.unwrap_or_else(|| "none".to_string()),
        sub_auto: sub_auto.unwrap_or(false),
        compress_enabled: compress_enabled.unwrap_or(false),
        compress_preset: normalize_compress_preset(compress_preset.as_deref()),
        compress_target_mb: normalize_compress_mb(compress_target_mb),
        compress_codec: normalize_compress_codec(compress_codec.as_deref()),
        music_artist: String::new(),
        music_album: String::new(),
        music_duration: 0,
        format_mode: "auto".to_string(),
        source: "uygulama".to_string(),
    };
    let (_item, rx_opt) = enqueue_job(&app, queue.inner(), bridge.inner(), opts, true)?;
    let rx = rx_opt.ok_or_else(|| "İç kuyruk hatası.".to_string())?;
    let res = tauri::async_runtime::spawn_blocking(move || rx.recv())
        .await
        .map_err(|e| format!("Kuyruk beklenirken hata: {}", e))?
        .map_err(|_| "İndirme görevi sonlandı.".to_string())?;
    res
}

#[tauri::command]
fn open_downloads() {
    let dir = downloads_dir();
    let _ = fs::create_dir_all(&dir);
    let _ = Command::new("explorer").arg(dir).spawn();
}

#[tauri::command]
fn get_logs() -> String {
    let path = log_file_path();
    match fs::read_to_string(&path) {
        Ok(text) => {
            let lines: Vec<&str> = text.lines().collect();
            let start = lines.len().saturating_sub(150);
            if lines.is_empty() {
                "Henüz log kaydı yok.".to_string()
            } else {
                lines[start..].join("\n")
            }
        }
        Err(_) => "Henüz log dosyası oluşturulmadı.".to_string(),
    }
}

#[tauri::command]
fn open_log_file() {
    let path = log_file_path();
    if !path.exists() {
        append_log("INFO", "Log dosyası oluşturuldu.");
    }
    let _ = Command::new("notepad").arg(&path).spawn();
}

#[tauri::command]
fn clear_logs() -> String {
    let path = log_file_path();
    let _ = fs::write(&path, "");
    append_log("INFO", "Loglar temizlendi.");
    "Log kayıtları temizlendi.".to_string()
}

#[derive(Serialize)]
struct BrowserOpenResult {
    launched: bool,
    browser_found: bool,
    ext_url: String,
    message: String,
}

fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    let escaped = text.replace('\'', "''");
    let status = silent_cmd("powershell")
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &format!("Set-Clipboard -Value '{}'", escaped),
        ])
        .status()
        .map_err(|e| format!("Panoya kopyalanamadı: {}", e))?;
    if status.success() {
        Ok(())
    } else {
        Err("Panoya kopyalama başarısız oldu.".to_string())
    }
}

fn write_extension_files(base: &Path, for_firefox: bool) -> Result<String, String> {
    fs::create_dir_all(base).map_err(|e| format!("Klasör oluşturulamadı: {}", e))?;

    let manifest_owned: String;
    let manifest_content: &str = if for_firefox {
        manifest_owned = EXT_MANIFEST.replace(
            r#""service_worker": "background.js""#,
            r#""scripts": ["background.js"]"#,
        );
        &manifest_owned
    } else {
        EXT_MANIFEST
    };

    let text_files = [
        ("manifest.json", manifest_content),
        ("background.js", EXT_BACKGROUND),
        ("content.css", EXT_CONTENT_CSS),
        ("content.js", EXT_CONTENT_JS),
        ("popup.html", EXT_POPUP_HTML),
        ("popup.js", EXT_POPUP_JS),
    ];

    for (name, content) in text_files {
        fs::write(base.join(name), content)
            .map_err(|e| format!("{} yazılamadı: {}", name, e))?;
    }

    fs::write(base.join("icon32.png"), EXT_ICON_32)
        .map_err(|e| format!("icon32.png yazılamadı: {}", e))?;
    fs::write(base.join("icon128.png"), EXT_ICON_128)
        .map_err(|e| format!("icon128.png yazılamadı: {}", e))?;

    Ok(base.to_string_lossy().to_string())
}

fn env_path_join(var: &str, rel: &str) -> Option<PathBuf> {
    let base = std::env::var_os(var)?;
    let p = PathBuf::from(base).join(rel);
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

fn query_app_path(exe_name: &str) -> Option<PathBuf> {
    for hive in ["HKCU", "HKLM"] {
        let key = format!(
            r"{}\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{}",
            hive, exe_name
        );
        if let Ok(out) = silent_cmd("reg").args(["query", &key, "/ve"]).output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    if let Some(idx) = line.find("REG_SZ") {
                        let val = line[idx + 6..].trim().trim_matches('"');
                        if !val.is_empty() {
                            let p = PathBuf::from(val);
                            if p.is_file() {
                                return Some(p);
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

fn detect_browser_exe(browser: &str) -> Option<PathBuf> {
    let b = browser.trim().to_ascii_lowercase();
    let candidates: &[(&str, &str)] = match b.as_str() {
        "chrome" => &[
            ("ProgramFiles", r"Google\Chrome\Application\chrome.exe"),
            ("ProgramFiles(x86)", r"Google\Chrome\Application\chrome.exe"),
            ("LocalAppData", r"Google\Chrome\Application\chrome.exe"),
        ],
        "edge" => &[
            ("ProgramFiles(x86)", r"Microsoft\Edge\Application\msedge.exe"),
            ("ProgramFiles", r"Microsoft\Edge\Application\msedge.exe"),
        ],
        "opera" => &[
            ("LocalAppData", r"Programs\Opera\opera.exe"),
            ("LocalAppData", r"Programs\Opera\launcher.exe"),
            ("ProgramFiles", r"Opera\opera.exe"),
            ("ProgramFiles", r"Opera\launcher.exe"),
        ],
        "operagx" => &[
            ("LocalAppData", r"Programs\Opera GX\opera.exe"),
            ("LocalAppData", r"Programs\Opera GX\launcher.exe"),
            ("ProgramFiles", r"Opera GX\opera.exe"),
            ("ProgramFiles", r"Opera GX\launcher.exe"),
        ],
        "brave" => &[
            ("ProgramFiles", r"BraveSoftware\Brave-Browser\Application\brave.exe"),
            ("ProgramFiles(x86)", r"BraveSoftware\Brave-Browser\Application\brave.exe"),
            ("LocalAppData", r"BraveSoftware\Brave-Browser\Application\brave.exe"),
        ],
        "vivaldi" => &[
            ("LocalAppData", r"Vivaldi\Application\vivaldi.exe"),
            ("ProgramFiles", r"Vivaldi\Application\vivaldi.exe"),
        ],
        "firefox" => &[
            ("ProgramFiles", r"Mozilla Firefox\firefox.exe"),
            ("ProgramFiles(x86)", r"Mozilla Firefox\firefox.exe"),
            ("LocalAppData", r"Mozilla Firefox\firefox.exe"),
        ],
        _ => return None,
    };

    for (var, rel) in candidates {
        if let Some(p) = env_path_join(var, rel) {
            return Some(p);
        }
    }

    let app_path_exe = match b.as_str() {
        "chrome" => Some("chrome.exe"),
        "edge" => Some("msedge.exe"),
        "opera" => Some("opera.exe"),
        "brave" => Some("brave.exe"),
        "vivaldi" => Some("vivaldi.exe"),
        "firefox" => Some("firefox.exe"),
        _ => None,
    };
    if let Some(exe_name) = app_path_exe {
        if let Some(p) = query_app_path(exe_name) {
            return Some(p);
        }
    }
    None
}

fn browser_extensions_url(browser: &str) -> &'static str {
    match browser.trim().to_ascii_lowercase().as_str() {
        "edge" => "edge://extensions",
        "opera" | "operagx" => "opera://extensions",
        "brave" => "brave://extensions",
        "vivaldi" => "vivaldi://extensions",
        "firefox" => "about:debugging#/runtime/this-firefox",
        _ => "chrome://extensions",
    }
}

fn browser_display_name(browser: &str) -> &'static str {
    match browser.trim().to_ascii_lowercase().as_str() {
        "edge" => "Edge",
        "opera" => "Opera",
        "operagx" => "Opera GX",
        "brave" => "Brave",
        "vivaldi" => "Vivaldi",
        "firefox" => "Firefox",
        _ => "Chrome",
    }
}

#[derive(serde::Serialize, Clone)]
struct MediaCodecItem {
    id: String,
    name: String,
    installed: bool,
    required: bool,
    store_uri: String,
    note: String,
}

#[derive(serde::Serialize, Clone)]
struct MediaPlayerItem {
    id: String,
    name: String,
    path: String,
    is_default_mp4: bool,
}

#[derive(serde::Serialize, Clone)]
struct MediaPlaybackReport {
    codecs: Vec<MediaCodecItem>,
    players: Vec<MediaPlayerItem>,
    default_mp4_prog_id: String,
    default_mp4_label: String,
    vp9_installed: bool,
    av1_installed: bool,
    hevc_installed: bool,
    web_media_installed: bool,
    has_external_player: bool,
    overall_status: String,
    summary_title: String,
    summary_detail: String,
}

fn media_prog_id_info(prog_id: &str) -> (&'static str, Option<&'static str>) {
    let p = prog_id.trim().to_ascii_lowercase();
    if p.is_empty() {
        ("Ayarlı değil", None)
    } else if p.contains("vlc") {
        ("VLC Media Player", Some("vlc"))
    } else if p.contains("mpv") {
        ("mpv", Some("mpv"))
    } else if p.contains("mpc-be") || p.contains("mpcbe") {
        ("MPC-BE", Some("mpc_be"))
    } else if p.contains("mplayerc") || p.contains("mpc-hc") || p.contains("mpchc") {
        ("MPC-HC", Some("mpc_hc"))
    } else if p.contains("potplayer") {
        ("PotPlayer", Some("potplayer"))
    } else if p.contains("kmplayer") {
        ("KMPlayer", Some("kmplayer"))
    } else if p.contains("zunevideo") || p.contains("mediaplayer") || p.contains("photos") {
        ("Windows Medya Oynatıcı / Fotoğraflar", None)
    } else if p.starts_with("appx") {
        ("Windows Uygulaması (Fotoğraflar / Medya)", None)
    } else {
        ("Diğer oynatıcı", None)
    }
}

fn find_exe_in_path(exe_names: &[&str]) -> Option<String> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for exe in exe_names {
            let cand = dir.join(exe);
            if cand.is_file() {
                return Some(cand.to_string_lossy().to_string());
            }
        }
    }
    None
}

fn detect_media_playback_support_sync() -> MediaPlaybackReport {
    let mut pkgs: Vec<String> = Vec::new();
    let mut default_mp4_prog_id = String::new();
    let mut app_paths: std::collections::HashMap<String, String> = std::collections::HashMap::new();

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let ps_script = r#"
$pkgs = @(Get-AppxPackage -ErrorAction SilentlyContinue | Where-Object { $_.Name -match 'VP9Video|AV1Video|HEVCVideo|WebMediaExtensions|VideoLAN\.VLC' } | Select-Object -ExpandProperty Name)
$prog = ''
try { $prog = [string](Get-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.mp4\UserChoice' -Name ProgId -ErrorAction Stop).ProgId } catch {}
$ap = @{}
$names = @('vlc.exe','mpv.exe','mpvnet.exe','mpc-hc64.exe','mpc-hc.exe','mpc-be64.exe','mpc-be.exe','PotPlayerMini64.exe','PotPlayer64.exe','KMPlayer64.exe')
$hives = @('HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\', 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths\', 'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\')
foreach ($n in $names) {
  foreach ($h in $hives) {
    try {
      $v = (Get-ItemProperty -Path ($h + $n) -ErrorAction Stop).'(default)'
      if ($v) {
        $vc = ([string]$v).Trim().Trim('"')
        if ($vc -and (Test-Path -LiteralPath $vc)) { $ap[$n] = $vc; break }
      }
    } catch {}
  }
}
@{ pkgs = $pkgs; prog = $prog; apps = $ap } | ConvertTo-Json -Compress -Depth 3
"#;
        let mut cmd = std::process::Command::new("powershell");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            ps_script,
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x08000000);

        if let Ok(out) = cmd.output() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            if let Some(json_line) = stdout.lines().rev().find(|l| l.trim_start().starts_with('{')) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(json_line.trim()) {
                    if let Some(arr) = v.get("pkgs").and_then(|x| x.as_array()) {
                        for item in arr {
                            if let Some(s) = item.as_str() {
                                pkgs.push(s.to_string());
                            }
                        }
                    }
                    if let Some(p) = v.get("prog").and_then(|x| x.as_str()) {
                        default_mp4_prog_id = p.trim().to_string();
                    }
                    if let Some(obj) = v.get("apps").and_then(|x| x.as_object()) {
                        for (k, val) in obj {
                            if let Some(p) = val.as_str() {
                                app_paths.insert(k.to_ascii_lowercase(), p.to_string());
                            }
                        }
                    }
                }
            }
        }
    }

    let pkgs_low: Vec<String> = pkgs.iter().map(|s| s.to_ascii_lowercase()).collect();
    let vp9_installed = pkgs_low.iter().any(|s| s.contains("vp9video"));
    let av1_installed = pkgs_low.iter().any(|s| s.contains("av1video"));
    let web_media_installed = pkgs_low.iter().any(|s| s.contains("webmediaextensions"));
    let hevc_installed = pkgs_low.iter().any(|s| s.contains("hevcvideo"));
    let store_vlc = pkgs_low.iter().any(|s| s.contains("videolan.vlc"));

    let (default_mp4_label_static, default_player_id) = media_prog_id_info(&default_mp4_prog_id);
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_string());
    let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".to_string());
    let local_app = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let user_prof = std::env::var("USERPROFILE").unwrap_or_default();
    let prog_data = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".to_string());

    let find_player = |candidates: Vec<String>, exe_names: &[&str]| -> Option<String> {
        for c in candidates {
            if !c.is_empty() && std::path::Path::new(&c).is_file() {
                return Some(c);
            }
        }
        for exe in exe_names {
            if let Some(p) = app_paths.get(&exe.to_ascii_lowercase()) {
                if std::path::Path::new(p).is_file() {
                    return Some(p.clone());
                }
            }
        }
        find_exe_in_path(exe_names)
    };

    let mut players: Vec<MediaPlayerItem> = Vec::new();
    let push_if_found = |list: &mut Vec<MediaPlayerItem>, id: &str, name: &str, found: Option<String>| {
        if let Some(path) = found {
            list.push(MediaPlayerItem {
                id: id.to_string(),
                name: name.to_string(),
                path,
                is_default_mp4: default_player_id == Some(id),
            });
        }
    };

    let mut vlc_found = find_player(
        vec![
            format!(r"{}\VideoLAN\VLC\vlc.exe", pf),
            format!(r"{}\VideoLAN\VLC\vlc.exe", pf86),
            format!(r"{}\Programs\VideoLAN\VLC\vlc.exe", local_app),
        ],
        &["vlc.exe"],
    );
    if vlc_found.is_none() && store_vlc {
        vlc_found = Some("Microsoft Store uygulaması".to_string());
    }
    push_if_found(&mut players, "vlc", "VLC Media Player", vlc_found);

    push_if_found(
        &mut players,
        "mpv",
        "mpv / mpv.net",
        find_player(
            vec![
                format!(r"{}\mpv\mpv.exe", pf),
                format!(r"{}\mpv.net\mpvnet.exe", pf),
                format!(r"{}\mpv\mpv.exe", pf86),
                format!(r"{}\Programs\mpv\mpv.exe", local_app),
                format!(r"{}\Programs\mpv.net\mpvnet.exe", local_app),
                format!(r"{}\Microsoft\WinGet\Links\mpv.exe", local_app),
                format!(r"{}\scoop\shims\mpv.exe", user_prof),
                format!(r"{}\scoop\apps\mpv\current\mpv.exe", user_prof),
                format!(r"{}\chocolatey\bin\mpv.exe", prog_data),
            ],
            &["mpv.exe", "mpvnet.exe"],
        ),
    );

    push_if_found(
        &mut players,
        "mpc_hc",
        "MPC-HC",
        find_player(
            vec![
                format!(r"{}\MPC-HC\mpc-hc64.exe", pf),
                format!(r"{}\MPC-HC\mpc-hc.exe", pf86),
                format!(r"{}\K-Lite Codec Pack\MPC-HC64\mpc-hc64.exe", pf86),
                format!(r"{}\K-Lite Codec Pack\MPC-HC\mpc-hc.exe", pf86),
                format!(r"{}\K-Lite Codec Pack\MPC-HC64\mpc-hc64.exe", pf),
            ],
            &["mpc-hc64.exe", "mpc-hc.exe"],
        ),
    );

    push_if_found(
        &mut players,
        "mpc_be",
        "MPC-BE",
        find_player(
            vec![
                format!(r"{}\MPC-BE x64\mpc-be64.exe", pf),
                format!(r"{}\MPC-BE\mpc-be64.exe", pf),
                format!(r"{}\MPC-BE\mpc-be.exe", pf86),
            ],
            &["mpc-be64.exe", "mpc-be.exe"],
        ),
    );

    push_if_found(
        &mut players,
        "potplayer",
        "PotPlayer",
        find_player(
            vec![
                format!(r"{}\DAUM\PotPlayer\PotPlayerMini64.exe", pf),
                format!(r"{}\DAUM\PotPlayer\PotPlayer64.exe", pf),
                format!(r"{}\DAUM\PotPlayer\PotPlayerMini.exe", pf86),
            ],
            &["PotPlayerMini64.exe", "PotPlayer64.exe", "PotPlayerMini.exe"],
        ),
    );

    push_if_found(
        &mut players,
        "kmplayer",
        "KMPlayer",
        find_player(
            vec![
                format!(r"{}\KMPlayer 64X\KMPlayer64.exe", pf),
                format!(r"{}\KMPlayer\KMPlayer.exe", pf),
                format!(r"{}\The KMPlayer\KMPlayer.exe", pf86),
            ],
            &["KMPlayer64.exe", "KMPlayer.exe"],
        ),
    );

    let codecs = vec![
        MediaCodecItem {
            id: "vp9".to_string(),
            name: "VP9 Video Uzantıları".to_string(),
            installed: vp9_installed,
            required: true,
            store_uri: "ms-windows-store://search/?query=VP9%20Video%20Extensions".to_string(),
            note: "4K YouTube videolarını Windows Fotoğraflar'da açmak için temel paket.".to_string(),
        },
        MediaCodecItem {
            id: "av1".to_string(),
            name: "AV1 Video Uzantısı".to_string(),
            installed: av1_installed,
            required: true,
            store_uri: "ms-windows-store://search/?query=AV1%20Video%20Extension".to_string(),
            note: "Yeni 4K/8K YouTube videolarının siyah ekran vermemesi için.".to_string(),
        },
        MediaCodecItem {
            id: "web_media".to_string(),
            name: "Web Medyası Uzantıları".to_string(),
            installed: web_media_installed,
            required: false,
            store_uri: "ms-windows-store://search/?query=Web%20Media%20Extensions".to_string(),
            note: "OGG, Vorbis ve açık web formatları için ek destek.".to_string(),
        },
        MediaCodecItem {
            id: "hevc".to_string(),
            name: "HEVC (H.265) Uzantısı".to_string(),
            installed: hevc_installed,
            required: false,
            store_uri: "ms-windows-store://search/?query=HEVC%20Video%20Extensions".to_string(),
            note: "steğe bağlı; H.265 sıkıştırma çıktılarını Fotoğraflar'da açmak için.".to_string(),
        },
    ];

    let has_external_player = !players.is_empty();
    let (overall_status, summary_title, summary_detail) = if vp9_installed && av1_installed {
        let extra = if let Some(pl) = players.first() {
            format!(" Ayrıca {} da algılandı.", pl.name)
        } else {
            String::new()
        };
        (
            "ready_codecs".to_string(),
            "Sistem hazır".to_string(),
            format!(
                "VP9 ve AV1 uzantıları kurulu. 1080p ve 4K videolar Windows Fotoğraflar ve Medya Oynatıcı'da doğrudan açılır.{}",
                extra
            ),
        )
    } else if has_external_player {
        let best = players
            .iter()
            .find(|p| p.is_default_mp4)
            .unwrap_or(&players[0]);
        let def_note = if best.is_default_mp4 {
            format!("{} zaten varsayılan .mp4 oynatıcın.", best.name)
        } else {
            format!(
                "Windows Fotoğraflar'da yalnızca ses gelirse videoyu {} ile açabilir veya varsayılan oynatıcı yapabilirsin.",
                best.name
            )
        };
        (
            "ready_player".to_string(),
            format!("{} algılandı — hazır", best.name),
            format!(
                "Bazı Microsoft Store uzantıları eksik olsa da {} VP9/AV1/HEVC videoları doğrudan açar. {}",
                best.name, def_note
            ),
        )
    } else if vp9_installed {
        (
            "partial".to_string(),
            "4K VP9 hazır, AV1 uzantısı eksik".to_string(),
            "Çoğu YouTube 4K videosu açılır; bazı yeni AV1 videolarda yalnızca ses gelirse AV1 uzantısını veya VLC'yi kurabilirsin.".to_string(),
        )
    } else {
        (
            "missing".to_string(),
            "Video kodeği veya harici oynatıcı bulunamadı".to_string(),
            "LTSC veya sade Windows kurulumlarında 4K/En iyi YouTube videolarının yalnızca sesi çalabilir. Store'dan VP9/AV1 uzantılarını veya VLC oynatıcıyı kurman yeterli.".to_string(),
        )
    };

    let mut missing_list: Vec<String> = Vec::new();
    if !vp9_installed {
        missing_list.push("vp9".to_string());
    }
    if !av1_installed {
        missing_list.push("av1".to_string());
    }
    if !hevc_installed {
        missing_list.push("hevc".to_string());
    }
    store_missing_codecs_cache(missing_list);

    MediaPlaybackReport {
        codecs,
        players,
        default_mp4_prog_id,
        default_mp4_label: default_mp4_label_static.to_string(),
        vp9_installed,
        av1_installed,
        hevc_installed,
        web_media_installed,
        has_external_player,
        overall_status,
        summary_title,
        summary_detail,
    }
}

#[tauri::command]
async fn check_media_playback_support() -> Result<MediaPlaybackReport, String> {
    tauri::async_runtime::spawn_blocking(detect_media_playback_support_sync)
        .await
        .map_err(|e| format!("Kodek kontrolü çalıştırılamadı: {}", e))
}

#[tauri::command]
fn open_external_uri(uri: String) -> Result<(), String> {
    let u = uri.trim();
    let allowed = u.starts_with("ms-windows-store://")
        || u.starts_with("ms-settings:")
        || u.starts_with("https://")
        || u.starts_with("http://");
    if !allowed || u.len() > 512 || u.chars().any(|c| c.is_control()) {
        return Err("Geçersiz bağlantı adresi.".to_string());
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("powershell");
        cmd.env("SIPSAK_OPEN_URI", u)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                "Start-Process -FilePath $env:SIPSAK_OPEN_URI",
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(0x08000000);
        cmd.spawn()
            .map_err(|e| format!("Bağlantı açılamadı: {}", e))?;
    }
    Ok(())
}

struct TrayMenuItems {
    show: MenuItem<tauri::Wry>,
    hide: MenuItem<tauri::Wry>,
    downloads: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
}

fn apply_tray_language(app: &tauri::AppHandle, lang: &str) {
    if let Some(items) = tauri::Manager::try_state::<TrayMenuItems>(app) {
        let is_en = normalize_language(lang) == "en";
        let _ = items.show.set_text(if is_en { "Show" } else { "Göster" });
        let _ = items.hide.set_text(if is_en { "Hide to Tray" } else { "Tepsiye Gizle" });
        let _ = items.downloads.set_text(if is_en { "Download Folder" } else { "İndirme Klasörü" });
        let _ = items.quit.set_text(if is_en { "Quit" } else { "Çıkış" });
    }
}

#[tauri::command]
fn set_app_language(
    app: tauri::AppHandle,
    settings: State<'_, SharedAppSettings>,
    language: String,
) -> Result<AppSettings, String> {
    let norm = normalize_language(&language);
    let updated = {
        let mut g = settings
            .lock()
            .map_err(|_| "Ayar kilidi alınamadı.".to_string())?;
        g.language = norm.clone();
        save_app_settings(&g)?;
        g.clone()
    };
    apply_tray_language(&app, &norm);
    append_log("INFO", &format!("Uygulama dili güncellendi: {}", norm));
    Ok(updated)
}

#[tauri::command]
fn set_ext_setup_done(
    settings: State<'_, SharedAppSettings>,
    done: bool,
) -> Result<AppSettings, String> {
    let updated = {
        let mut g = settings
            .lock()
            .map_err(|_| "Ayar kilidi alınamadı.".to_string())?;
        g.ext_setup_done = done;
        save_app_settings(&g)?;
        g.clone()
    };
    append_log(
        "INFO",
        &format!(
            "Eklenti kurulum rehberi durumu güncellendi: {}",
            if done { "tamamlandı" } else { "tekrar göster" }
        ),
    );
    Ok(updated)
}

#[tauri::command]
fn detect_installed_browsers() -> Vec<String> {
    let list = ["chrome", "edge", "opera", "operagx", "brave", "vivaldi", "firefox"];
    list.into_iter()
        .filter(|b| detect_browser_exe(b).is_some())
        .map(|b| b.to_string())
        .collect()
}

#[tauri::command]
fn extract_extension_only(
    browser: Option<String>,
    open_explorer: Option<bool>,
    copy_path: Option<bool>,
) -> Result<String, String> {
    let for_firefox = browser
        .as_deref()
        .map(|s| s.trim().eq_ignore_ascii_case("firefox"))
        .unwrap_or(false);
    let base = resolve_extension_dir(for_firefox);
    let path_str = write_extension_files(&base, for_firefox)?;
    if copy_path.unwrap_or(true) {
        let _ = copy_text_to_clipboard(&path_str);
    }
    if open_explorer.unwrap_or(false) {
        let _ = Command::new("explorer").arg(&base).spawn();
    }
    Ok(path_str)
}

#[tauri::command]
fn copy_to_clipboard(text: String) -> Result<(), String> {
    copy_text_to_clipboard(&text)
}

#[tauri::command]
fn open_folder(path: String) -> Result<(), String> {
    let p = PathBuf::from(path.trim());
    if !p.is_dir() {
        return Err("Klasör bulunamadı.".to_string());
    }
    Command::new("explorer")
        .arg(&p)
        .spawn()
        .map_err(|e| format!("Klasör açılamadı: {}", e))?;
    Ok(())
}

#[derive(Serialize, Clone)]
struct LibraryItem {
    path: String,
    file_name: String,
    title: String,
    ext: String,
    kind: String, // "video" | "audio" | "gif"
    size_bytes: u64,
    mtime_sec: u64,
    duration_sec: f64,
    has_thumb: bool,
    probed: bool,
}

#[derive(Serialize, Clone)]
struct LibraryListResult {
    downloads_dir: String,
    items: Vec<LibraryItem>,
}

#[derive(Serialize, Clone)]
struct LibraryMetaResult {
    path: String,
    duration_sec: f64,
    has_thumb: bool,
    thumb_data_url: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct LibraryCacheEntry {
    size: u64,
    mtime: u64,
    duration_sec: f64,
    has_thumb: bool,
    thumb_file: String,
    probed: bool,
}

fn library_cache_lock() -> &'static std::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
}

fn library_cache_path() -> PathBuf {
    app_data_dir().join("library_cache.json")
}

fn library_thumbs_dir() -> PathBuf {
    app_data_dir().join("thumbs")
}

fn load_library_cache() -> HashMap<String, LibraryCacheEntry> {
    let p = library_cache_path();
    let Ok(raw) = fs::read_to_string(&p) else {
        return HashMap::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_library_cache(map: &HashMap<String, LibraryCacheEntry>) {
    let dir = app_data_dir();
    let _ = fs::create_dir_all(&dir);
    if let Ok(json) = serde_json::to_string(map) {
        let _ = fs::write(library_cache_path(), json);
    }
}

fn strip_win_verbatim(p: &Path) -> String {
    let s = p.to_string_lossy().to_string();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{}", rest)
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s
    }
}

fn classify_media_kind(path: &Path) -> Option<(&'static str, String)> {
    let name_low = path.file_name()?.to_string_lossy().to_ascii_lowercase();
    if name_low.starts_with("bdv_gif_src_")
        || name_low.starts_with("bdv_music_raw_")
        || name_low.ends_with(".part")
        || name_low.ends_with(".ytdl")
        || name_low.ends_with(".tmp")
    {
        return None;
    }
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" => Some(("video", ext)),
        "mp3" | "m4a" | "opus" | "ogg" | "flac" | "wav" | "aac" => Some(("audio", ext)),
        "gif" => Some(("gif", ext)),
        _ => None,
    }
}

#[derive(Serialize, Deserialize, Clone)]
struct HistoryEntry {
    path: String,
    file_name: String,
    title: String,
    ext: String,
    kind: String, // "video" | "audio" | "gif"
    size_bytes: u64,
    downloaded_at: u64,
    #[serde(default)]
    source: String,
    #[serde(default)]
    url: String,
}

fn history_lock() -> &'static std::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
}

fn history_next_tmp_seq() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    SEQ.fetch_add(1, Ordering::Relaxed)
}

fn history_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData").join("Roaming"))
        })
        .unwrap_or_else(app_data_dir);
    base.join("\u{015E}ip\u{015F}ak")
}

fn history_file_path() -> PathBuf {
    history_dir().join("history.json")
}

fn load_history_entries() -> Vec<HistoryEntry> {
    let target = history_file_path();
    if let Ok(raw) = fs::read_to_string(&target) {
        if let Ok(parsed) = serde_json::from_str::<Vec<HistoryEntry>>(&raw) {
            return parsed;
        }
    }
    let bak = history_dir().join("history.json.bak");
    if let Ok(raw) = fs::read_to_string(&bak) {
        if let Ok(parsed) = serde_json::from_str::<Vec<HistoryEntry>>(&raw) {
            append_log("WARN", "history.json okunamadı, history.json.bak yedeğinden geri yüklendi.");
            return parsed;
        }
    }
    Vec::new()
}

fn save_history_atomic(entries: &[HistoryEntry]) -> Result<(), String> {
    use std::io::Write;
    let dir = history_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Geçmiş klasörü oluşturulamadı: {}", e))?;
    let target = history_file_path();
    let bak = dir.join("history.json.bak");
    let tmp = dir.join(format!(
        "history.json.tmp.{}.{}",
        std::process::id(),
        history_next_tmp_seq()
    ));

    let data = serde_json::to_vec_pretty(entries)
        .map_err(|e| format!("Geçmiş JSON oluşturulamadı: {}", e))?;

    {
        let mut f = fs::File::create(&tmp)
            .map_err(|e| format!("Geçici geçmiş dosyası oluşturulamadı: {}", e))?;
        if let Err(e) = f.write_all(&data) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("Geçici geçmiş dosyasına yazılamadı: {}", e));
        }
        if let Err(e) = f.sync_all() {
            let _ = fs::remove_file(&tmp);
            return Err(format!("Geçici geçmiş dosyası diske yazılamadı: {}", e));
        }
    }

    if let Ok(existing) = fs::read(&target) {
        if serde_json::from_slice::<Vec<HistoryEntry>>(&existing).is_ok() {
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
            return Err(format!("Geçmiş dosyası güncellenemedi: {} / {}", e, e2));
        }
    }
    Ok(())
}

fn record_download_history(file_path: &Path, kind: &str, raw_title: &str, url: &str, source: &str) {
    if !file_path.is_file() {
        return;
    }
    let clean_path = fs::canonicalize(file_path)
        .map(|p| strip_win_verbatim(&p))
        .unwrap_or_else(|_| strip_win_verbatim(file_path));
    let key = clean_path.to_ascii_lowercase();
    let p_obj = Path::new(&clean_path);
    let file_name = p_obj
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let ext = p_obj
        .extension()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let title = if !raw_title.trim().is_empty() {
        raw_title.trim().to_string()
    } else {
        p_obj
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| file_name.clone())
    };
    let size_bytes = fs::metadata(p_obj).map(|m| m.len()).unwrap_or(0);
    let entry = HistoryEntry {
        path: clean_path,
        file_name,
        title,
        ext,
        kind: kind.to_string(),
        size_bytes,
        downloaded_at: now_secs(),
        source: source.to_string(),
        url: url.to_string(),
    };

    let _guard = history_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut entries = load_history_entries();
    entries.retain(|e| {
        let ek = strip_win_verbatim(Path::new(&e.path)).to_ascii_lowercase();
        ek != key
    });
    entries.insert(0, entry);
    entries.sort_by(|a, b| b.downloaded_at.cmp(&a.downloaded_at));
    if let Err(err) = save_history_atomic(&entries) {
        append_log("WARN", &format!("Geçmiş kaydedilemedi: {}", err));
    }
}

fn remove_history_entry(raw_path: &str) {
    let raw_key = strip_win_verbatim(Path::new(raw_path.trim())).to_ascii_lowercase();
    let canon_key = fs::canonicalize(raw_path.trim())
        .map(|p| strip_win_verbatim(&p).to_ascii_lowercase())
        .unwrap_or_else(|_| raw_key.clone());

    let _guard = history_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut entries = load_history_entries();
    let before = entries.len();
    entries.retain(|e| {
        let ek = strip_win_verbatim(Path::new(&e.path)).to_ascii_lowercase();
        ek != raw_key && ek != canon_key
    });
    if entries.len() != before {
        if let Err(err) = save_history_atomic(&entries) {
            append_log("WARN", &format!("Geçmiş kaydı silinemedi: {}", err));
        }
    }
}

fn validate_library_file(raw_path: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(raw_path.trim());
    if !p.is_file() {
        return Err("Dosya bulunamadı.".to_string());
    }
    let canon_file = fs::canonicalize(&p).map_err(|_| "Dosya yolu çözülemedi.".to_string())?;
    let canon_clean = strip_win_verbatim(&canon_file);
    let canon_key = canon_clean.to_ascii_lowercase();
    let raw_key = strip_win_verbatim(&p).to_ascii_lowercase();

    let entries = {
        let _guard = history_lock().lock().unwrap_or_else(|e| e.into_inner());
        load_history_entries()
    };
    let in_history = entries.iter().any(|e| {
        let ek = strip_win_verbatim(Path::new(&e.path)).to_ascii_lowercase();
        if ek == canon_key || ek == raw_key {
            return true;
        }
        fs::canonicalize(&e.path)
            .map(|ep| strip_win_verbatim(&ep).to_ascii_lowercase() == canon_key)
            .unwrap_or(false)
    });
    if !in_history {
        return Err("Bu dosya Şipşak geçmişinde kayıtlı değil.".to_string());
    }
    Ok(PathBuf::from(canon_clean))
}

fn fnv1a_hex(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{:016x}", h)
}

fn b64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((data.len() + 2) / 3) * 4);
    let mut i = 0;
    while i < data.len() {
        let b0 = data[i];
        let b1 = if i + 1 < data.len() { data[i + 1] } else { 0 };
        let b2 = if i + 2 < data.len() { data[i + 2] } else { 0 };
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if i + 1 < data.len() {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < data.len() {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

fn probe_duration_sec(ffprobe_path: &Path, file_path: &Path) -> f64 {
    if !ffprobe_path.is_file() {
        return 0.0;
    }
    let Ok(out) = silent_cmd(ffprobe_path)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(file_path)
        .output()
    else {
        return 0.0;
    };
    if !out.status.success() {
        return 0.0;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text.lines().next().unwrap_or("").trim();
    match first.parse::<f64>() {
        Ok(v) if v.is_finite() && v > 0.0 => v,
        _ => 0.0,
    }
}

fn extract_media_thumb(
    ffmpeg_path: &Path,
    kind: &str,
    file_path: &Path,
    duration_sec: f64,
    dest_jpg: &Path,
) -> bool {
    if !ffmpeg_path.is_file() {
        return false;
    }
    let run_once = |seek: Option<f64>| -> bool {
        let mut cmd = silent_cmd(ffmpeg_path);
        cmd.args(["-y", "-hide_banner", "-loglevel", "error"]);
        if let Some(s) = seek {
            if s > 0.0 {
                cmd.args(["-ss", &format!("{:.2}", s)]);
            }
        }
        cmd.arg("-i").arg(file_path);
        if kind == "audio" {
            cmd.args(["-an", "-map", "0:v:0", "-frames:v", "1", "-vf", "scale=480:-2", "-q:v", "5"]);
        } else {
            cmd.args(["-frames:v", "1", "-vf", "scale=480:-2", "-q:v", "5"]);
        }
        cmd.arg(dest_jpg);
        let ok = cmd.status().map(|st| st.success()).unwrap_or(false);
        if ok && fs::metadata(dest_jpg).map(|m| m.len() > 200).unwrap_or(false) {
            true
        } else {
            let _ = fs::remove_file(dest_jpg);
            false
        }
    };

    if kind == "video" {
        let seek = if duration_sec > 6.0 {
            Some(2.0)
        } else if duration_sec > 1.0 {
            Some(duration_sec * 0.25)
        } else {
            None
        };
        if run_once(seek) {
            return true;
        }
        if seek.is_some() {
            return run_once(None);
        }
        return false;
    }
    run_once(None)
}

#[tauri::command]
fn list_library() -> LibraryListResult {
    let dl_str = strip_win_verbatim(&downloads_dir());
    let entries = {
        let _guard = history_lock().lock().unwrap_or_else(|e| e.into_inner());
        load_history_entries()
    };
    let cache = {
        let _guard = library_cache_lock().lock().unwrap_or_else(|e| e.into_inner());
        load_library_cache()
    };

    let mut items = Vec::new();
    for entry in entries {
        let p = PathBuf::from(&entry.path);
        if !p.is_file() {
            continue;
        }
        let Ok(md) = fs::metadata(&p) else {
            continue;
        };
        let size_bytes = md.len();
        if size_bytes == 0 {
            continue;
        }
        let file_mtime = md
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let clean_path = strip_win_verbatim(&p);
        let file_name = if !entry.file_name.trim().is_empty() {
            entry.file_name.clone()
        } else {
            p.file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default()
        };
        let title = if !entry.title.trim().is_empty() {
            entry.title.clone()
        } else {
            p.file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| file_name.clone())
        };
        let ext = if !entry.ext.trim().is_empty() {
            entry.ext.to_ascii_lowercase()
        } else {
            p.extension()
                .map(|s| s.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default()
        };
        let kind = match entry.kind.as_str() {
            "video" | "audio" | "gif" => entry.kind.clone(),
            _ => classify_media_kind(&p)
                .map(|(k, _)| k.to_string())
                .unwrap_or_else(|| "video".to_string()),
        };

        let key = clean_path.to_ascii_lowercase();
        let (duration_sec, has_thumb, probed) = match cache.get(&key) {
            Some(c) if c.probed && c.size == size_bytes && c.mtime == file_mtime => {
                (c.duration_sec, c.has_thumb, true)
            }
            _ => (0.0, false, false),
        };
        let display_time = if entry.downloaded_at > 0 {
            entry.downloaded_at
        } else {
            file_mtime
        };

        items.push(LibraryItem {
            path: clean_path,
            file_name,
            title,
            ext,
            kind,
            size_bytes,
            mtime_sec: display_time,
            duration_sec,
            has_thumb,
            probed,
        });
    }

    items.sort_by(|a, b| {
        b.mtime_sec
            .cmp(&a.mtime_sec)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });

    LibraryListResult {
        downloads_dir: dl_str,
        items,
    }
}

#[tauri::command]
async fn get_library_item_meta(path: String) -> Result<LibraryMetaResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let target = validate_library_file(&path)?;
        let (kind, _) =
            classify_media_kind(&target).ok_or_else(|| "Desteklenmeyen dosya türü.".to_string())?;
        let md = fs::metadata(&target).map_err(|_| "Dosya okunamadı.".to_string())?;
        let size = md.len();
        let mtime = md
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let clean_path = strip_win_verbatim(&target);
        let key = clean_path.to_ascii_lowercase();
        let thumbs_dir = library_thumbs_dir();

        let cached_opt = {
            let _guard = library_cache_lock().lock().unwrap_or_else(|e| e.into_inner());
            load_library_cache().get(&key).cloned()
        };

        if let Some(c) = cached_opt {
            if c.probed && c.size == size && c.mtime == mtime {
                if !c.has_thumb {
                    return Ok(LibraryMetaResult {
                        path: clean_path,
                        duration_sec: c.duration_sec,
                        has_thumb: false,
                        thumb_data_url: String::new(),
                    });
                }
                let tp = thumbs_dir.join(&c.thumb_file);
                if let Ok(bytes) = fs::read(&tp) {
                    if bytes.len() > 200 {
                        return Ok(LibraryMetaResult {
                            path: clean_path,
                            duration_sec: c.duration_sec,
                            has_thumb: true,
                            thumb_data_url: format!("data:image/jpeg;base64,{}", b64_encode(&bytes)),
                        });
                    }
                }
            }
        }

        let Some(tool_dir) = find_tool_dir() else {
            return Ok(LibraryMetaResult {
                path: clean_path,
                duration_sec: 0.0,
                has_thumb: false,
                thumb_data_url: String::new(),
            });
        };
        let ffmpeg_path = tool_dir.join("ffmpeg.exe");
        let ffprobe_path = tool_dir.join("ffprobe.exe");
        if !ffmpeg_path.is_file() {
            return Ok(LibraryMetaResult {
                path: clean_path,
                duration_sec: 0.0,
                has_thumb: false,
                thumb_data_url: String::new(),
            });
        }

        let _ = fs::create_dir_all(&thumbs_dir);
        let duration_sec = probe_duration_sec(&ffprobe_path, &target);
        let thumb_file = format!("{}.jpg", fnv1a_hex(&format!("{}|{}|{}", key, size, mtime)));
        let thumb_path = thumbs_dir.join(&thumb_file);
        let has_thumb = extract_media_thumb(&ffmpeg_path, kind, &target, duration_sec, &thumb_path);

        let thumb_data_url = if has_thumb {
            fs::read(&thumb_path)
                .ok()
                .filter(|b| b.len() > 200)
                .map(|b| format!("data:image/jpeg;base64,{}", b64_encode(&b)))
                .unwrap_or_default()
        } else {
            String::new()
        };

        {
            let _guard = library_cache_lock().lock().unwrap_or_else(|e| e.into_inner());
            let mut map = load_library_cache();
            if let Some(old) = map.get(&key) {
                if !old.thumb_file.is_empty() && old.thumb_file != thumb_file {
                    let _ = fs::remove_file(thumbs_dir.join(&old.thumb_file));
                }
            }
            map.insert(
                key,
                LibraryCacheEntry {
                    size,
                    mtime,
                    duration_sec,
                    has_thumb: !thumb_data_url.is_empty(),
                    thumb_file: if !thumb_data_url.is_empty() { thumb_file } else { String::new() },
                    probed: true,
                },
            );
            save_library_cache(&map);
        }

        Ok(LibraryMetaResult {
            path: clean_path,
            duration_sec,
            has_thumb: !thumb_data_url.is_empty(),
            thumb_data_url,
        })
    })
    .await
    .map_err(|e| format!("Önizleme alınamadı: {}", e))?
}

#[tauri::command]
fn open_media_file(path: String) -> Result<(), String> {
    let target = validate_library_file(&path)?;
    let clean = strip_win_verbatim(&target);
    silent_cmd("powershell")
        .env("BDV_TARGET", &clean)
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-Command",
            "Invoke-Item -LiteralPath $env:BDV_TARGET",
        ])
        .spawn()
        .map_err(|e| format!("Dosya açılamadı: {}", e))?;
    Ok(())
}

#[tauri::command]
fn reveal_media_file(path: String) -> Result<(), String> {
    let target = validate_library_file(&path)?;
    let clean = strip_win_verbatim(&target);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", clean))
            .spawn()
            .map_err(|e| format!("Klasör açılamadı: {}", e))?;
    }
    #[cfg(not(windows))]
    {
        Command::new("explorer")
            .arg(&clean)
            .spawn()
            .map_err(|e| format!("Klasör açılamadı: {}", e))?;
    }
    Ok(())
}

#[tauri::command]
async fn delete_media_file(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let target = validate_library_file(&path)?;
        let clean = strip_win_verbatim(&target);
        let key = clean.to_ascii_lowercase();

        let status = silent_cmd("powershell")
            .env("BDV_TARGET", &clean)
            .args([
                "-NoProfile",
                "-WindowStyle",
                "Hidden",
                "-Command",
                "Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($env:BDV_TARGET, 'OnlyErrorDialogs', 'SendToRecycleBin')",
            ])
            .status()
            .map_err(|e| format!("Silme başlatılamadı: {}", e))?;

        if !status.success() || target.exists() {
            return Err("Dosya Çöp Kutusu'na taşınamadı. Açık bir programda kullanılıyorsa kapatıp tekrar dene.".to_string());
        }

        let thumbs_dir = library_thumbs_dir();
        {
            let _guard = library_cache_lock().lock().unwrap_or_else(|e| e.into_inner());
            let mut map = load_library_cache();
            if let Some(old) = map.remove(&key) {
                if !old.thumb_file.is_empty() {
                    let _ = fs::remove_file(thumbs_dir.join(&old.thumb_file));
                }
            }
            save_library_cache(&map);
        }
        remove_history_entry(&clean);

        Ok(())
    })
    .await
    .map_err(|e| format!("Silme hatası: {}", e))?
}

#[tauri::command]
fn open_browser_extensions(browser: String) -> Result<BrowserOpenResult, String> {
    let b = browser.trim().to_ascii_lowercase();
    let ext_url = browser_extensions_url(&b).to_string();
    let label = browser_display_name(&b);

    match detect_browser_exe(&b) {
        Some(exe) => {
            let mut cmd = Command::new(&exe);
            if b == "firefox" {
                cmd.args(["-new-tab", &ext_url]);
            } else {
                cmd.arg(&ext_url);
            }
            match cmd.spawn() {
                Ok(_) => Ok(BrowserOpenResult {
                    launched: true,
                    browser_found: true,
                    ext_url: ext_url.clone(),
                    message: format!(
                        "{} açıldı. Güvenlik gereği sayfa otomatik gelmezse \"Adresi Kopyala\" ile {} adresini adres çubuğuna yapıştır.",
                        label, ext_url
                    ),
                }),
                Err(e) => Ok(BrowserOpenResult {
                    launched: false,
                    browser_found: true,
                    ext_url: ext_url.clone(),
                    message: format!(
                        "{} başlatılamadı ({}). Tarayıcıyı elle açıp {} adresine git.",
                        label, e, ext_url
                    ),
                }),
            }
        }
        None => Ok(BrowserOpenResult {
            launched: false,
            browser_found: false,
            ext_url: ext_url.clone(),
            message: format!(
                "{} bilgisayarda otomatik bulunamadı. Tarayıcıyı elle açıp \"Adresi Kopyala\" ile {} adresine git.",
                label, ext_url
            ),
        }),
    }
}

#[tauri::command]
fn prepare_extension() -> Result<String, String> {
    let base = resolve_extension_dir(false);
    let path_str = write_extension_files(&base, false)?;
    let _ = copy_text_to_clipboard(&path_str);
    let _ = Command::new("explorer").arg(&base).spawn();

    Ok(format!(
        "Eklenti klasörü hazırlandı, yolu panoya kopyalandı ve açıldı:\n{}\n\nChrome/Edge'de chrome://extensions → Geliştirici Modu → Paketlenmemiş öğe yükle → bu klasörü seç.",
        path_str
    ))
}

mod hardware;

#[tauri::command]
async fn get_hardware_profile() -> hardware::HardwareProfile {
    tauri::async_runtime::spawn_blocking(|| {
        let Some(ffmpeg_path) = find_tool_dir()
            .map(|d| d.join("ffmpeg.exe"))
            .filter(|p| p.exists())
        else {
            return hardware::HardwareProfile {
                gpu: "Unknown GPU".into(),
                encoder: "libx264".into(),
                hwaccel: None,
                tier: "cpu".into(),
                has_hw_encoder: false,
                hw_decode: hardware::HwDecodeSupport {
                    h264: false,
                    vp9: false,
                    av1: false,
                },
                has_external_player: false,
                missing_codecs: Vec::new(),
            };
        };
        let missing_codecs = get_cached_missing_codecs();
        hardware::build_hardware_profile(&ffmpeg_path, missing_codecs)
    })
    .await
    .unwrap_or_else(|_| hardware::HardwareProfile {
        gpu: "Unknown GPU".into(),
        encoder: "libx264".into(),
        hwaccel: None,
        tier: "cpu".into(),
        has_hw_encoder: false,
        hw_decode: hardware::HwDecodeSupport {
            h264: false,
            vp9: false,
            av1: false,
        },
        has_external_player: false,
        missing_codecs: Vec::new(),
    })
}

fn main() {
    velopack::VelopackApp::build()
        .set_auto_apply_on_startup(false)
        .run();

    let boot_started = std::time::Instant::now();

    if std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_err() {
        std::env::set_var(
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            "--disable-gpu-compositing",
        );
    }

    let bridge_status: SharedBridgeStatus = Arc::new(Mutex::new(BridgeStatus::default()));
    let queue_state: SharedQueue = Arc::new(QueueState {
        inner: Mutex::new(QueueInner::load_from_disk()),
        cvar: Condvar::new(),
    });
    let t_settings = std::time::Instant::now();
    let initial_settings = load_app_settings();
    let settings_ms = t_settings.elapsed().as_millis();
    let boot_theme = normalize_theme_cfg(initial_settings.theme_cfg.clone());
    let initial_autostart = initial_settings.autostart;
    let initial_autostart_min = initial_settings.autostart_minimized;
    let start_minimized = std::env::args().any(|a| {
        let low = a.to_lowercase();
        low == "--autostart" || low == "--minimized"
    });
    let app_settings: SharedAppSettings = Arc::new(Mutex::new(initial_settings));
    let exit_flag: SharedExitFlag = Arc::new(AtomicBool::new(false));
    let update_state: SharedUpdateState = Arc::new(Mutex::new(UpdateState::new()));

    let b_worker = bridge_status.clone();
    let q_worker = queue_state.clone();
    let b_bridge = bridge_status.clone();
    let q_bridge = queue_state.clone();
    let s_bridge = app_settings.clone();
    let u_setup = update_state.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .manage(bridge_status)
        .manage(queue_state)
        .manage(app_settings)
        .manage(exit_flag)
        .manage(update_state)
        .manage(BootTiming {
            started: boot_started,
            shown: AtomicBool::new(start_minimized),
        })
        .manage(StartMinimizedFlag(start_minimized))
        .setup(move |app| {
            append_log("INFO", &format!("Şipşak v{} başlatıldı.", CURRENT_VERSION));

            let boot_bg = parse_hex_color_rgba(&boot_theme.bg);
            let boot_theme_json = serde_json::to_string(&boot_theme)
                .unwrap_or_else(|_| "null".to_string());
            let boot_init_script = format!(
                "window.__SIPSAK_BOOT_THEME__ = {};\nwindow.__SIPSAK_START_IN_TRAY__ = {};\n(function(){{var t=window.__SIPSAK_BOOT_THEME__;if(t&&t.bg&&document.documentElement){{document.documentElement.style.background=t.bg;document.documentElement.style.setProperty('--bg',t.bg);}}}}());",
                boot_theme_json,
                if start_minimized { "true" } else { "false" }
            );

            let t_win = std::time::Instant::now();
            let app_icon = app.default_window_icon().cloned();
            let mut win_builder = tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::App("index.html".into()),
            )
            .title("Şipşak")
            .inner_size(1000.0, 700.0)
            .min_inner_size(860.0, 560.0)
            .resizable(true)
            .center()
            .visible(false)
            .background_color(boot_bg)
            .initialization_script(&boot_init_script);
            if let Some(icon) = app_icon {
                win_builder = win_builder.icon(icon)?;
            }
            let _main_win = win_builder.build()?;
            let win_ms = t_win.elapsed().as_millis();

            start_queue_worker(app.handle().clone(), b_worker, q_worker);
            start_local_bridge(app.handle().clone(), b_bridge, q_bridge, s_bridge);
            start_auto_update_check(app.handle().clone(), u_setup);

            if initial_autostart {
                let min_flag = initial_autostart_min;
                std::thread::spawn(move || {
                    let t_reg = std::time::Instant::now();
                    if let Err(e) = apply_autostart_registry(true, min_flag) {
                        append_log("WARN", &format!("Başlangıç kaydı yenilenemedi: {}", e));
                    } else {
                        append_log(
                            "PERF",
                            &format!("autostart registry kontrolü: {} ms", t_reg.elapsed().as_millis()),
                        );
                    }
                });
            }

            append_log(
                "PERF",
                &format!(
                    "Açılış -> settings: {} ms | pencere oluşturma: {} ms | setup ara toplam: {} ms | tray_baslangic={}",
                    settings_ms,
                    win_ms,
                    boot_started.elapsed().as_millis(),
                    start_minimized
                ),
            );

            let show_i = MenuItem::with_id(app, "show", "Göster", true, None::<&str>)?;
            let hide_i = MenuItem::with_id(app, "hide", "Tepsiye Gizle", true, None::<&str>)?;
            let dl_i = MenuItem::with_id(app, "downloads", "İndirme Klasörü", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let quit_i = MenuItem::with_id(app, "quit", "Çıkış", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_i, &hide_i, &dl_i, &sep, &quit_i])?;

            let mut tray_builder = TrayIconBuilder::with_id("main-tray")
                .menu(&menu)
                .tooltip("Şipşak")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => show_main_window(app),
                    "hide" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.hide();
                        }
                    }
                    "downloads" => {
                        let dir = downloads_dir();
                        let _ = fs::create_dir_all(&dir);
                        let _ = Command::new("explorer").arg(dir).spawn();
                    }
                    "quit" => {
                        shutdown_queue_and_processes(app);
                        if let Some(flag) = app.try_state::<SharedExitFlag>() {
                            flag.store(true, Ordering::SeqCst);
                        }
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            tray_builder.build(app)?;

            if start_minimized {
                append_log("INFO", "Uygulama başlangıçta sistem tepsisinde gizli başlatıldı.");
            } else {
                let app_fb = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    let should_show = app_fb
                        .try_state::<BootTiming>()
                        .map(|b| !b.shown.swap(true, Ordering::SeqCst))
                        .unwrap_or(false);
                    if should_show {
                        if let Some(w) = app_fb.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                        }
                        append_log(
                            "PERF",
                            "Açılış penceresi güvenlik zamanlayıcısı ile gösterildi (1500 ms).",
                        );
                    }
                });
            }

            append_log(
                "PERF",
                &format!("setup tamamlandı: {} ms", boot_started.elapsed().as_millis()),
            );

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() != "main" {
                    return;
                }
                let app = window.app_handle();
                let exiting = app
                    .try_state::<SharedExitFlag>()
                    .map(|f| f.load(Ordering::SeqCst))
                    .unwrap_or(false);
                let close_to_tray = app
                    .try_state::<SharedAppSettings>()
                    .and_then(|s| s.lock().ok().map(|g| g.close_to_tray))
                    .unwrap_or(true);
                if !exiting && close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                    append_log("INFO", "Pencere sistem tepsisine gizlendi.");
                } else {
                    shutdown_queue_and_processes(app);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            show_boot_window,
            log_boot_step,
            cancel_compress,
            get_hardware_profile,
            get_app_version,
            was_started_minimized,
            get_app_settings,
            set_close_to_tray,
            set_download_limits,
            set_notification_settings,
            send_test_notification,
            set_autostart,
            hide_to_tray,
            quit_app,
            check_local_tools,
            get_update_status,
            check_for_update,
            apply_update_and_restart,
            install_local_ytdlp,
            update_local_ytdlp,
            fetch_video_info,
            enqueue_download,
            get_queue,
            cancel_queue_item,
            remove_queue_item,
            clear_finished_queue,
            get_queue_paused,
            toggle_queue_pause,
            retry_queue_item,
            resume_queue_item,
            resume_all_interrupted,
            download_local,
            open_downloads,
            get_storage_paths,
            pick_folder_dialog,
            set_download_dir,
            set_organize_by_type,
            set_extension_dir,
            prepare_extension,
            set_ext_setup_done,
            set_app_language,
            check_media_playback_support,
            open_external_uri,
            set_button_style,
            set_theme_cfg,
            detect_installed_browsers,
            extract_extension_only,
            copy_to_clipboard,
            open_folder,
            list_library,
            get_library_item_meta,
            open_media_file,
            reveal_media_file,
            delete_media_file,
            open_browser_extensions,
            get_logs,
            open_log_file,
            clear_logs
        ])
        .build(tauri::generate_context!())
        .expect("Tauri uygulamas\u{0131} ba\u{015F}lat\u{0131}lamad\u{0131}")
        .run(|app_handle, event| {
            if matches!(event, tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit) {
                shutdown_queue_and_processes(app_handle);
            }
        });
}