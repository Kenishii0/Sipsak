$ErrorActionPreference = 'Stop'
Set-Location 'C:\video_indirici_desktop'

$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
function Read-Utf8([string]$path) { return [System.IO.File]::ReadAllText($path, $utf8NoBom) }
function Write-Utf8([string]$path, [string]$text) { [System.IO.File]::WriteAllText($path, $text, $utf8NoBom) }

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
  $depth = 0; $i = $braceIdx
  $inStr = $false; $inChar = $false; $inLineC = $false; $inBlockC = $false
  while ($i -lt $src.Length) {
    $ch = $src[$i]
    $nx = if ($i + 1 -lt $src.Length) { $src[$i + 1] } else { [char]0 }
    if ($inLineC) { if ($ch -eq "`n") { $inLineC = $false }; $i++; continue }
    if ($inBlockC) { if ($ch -eq '*' -and $nx -eq '/') { $inBlockC = $false; $i += 2; continue }; $i++; continue }
    if ($inStr) { if ($ch -eq '\') { $i += 2; continue }; if ($ch -eq '"') { $inStr = $false }; $i++; continue }
    if ($inChar) { if ($ch -eq '\') { $i += 2; continue }; if ($ch -eq "'") { $inChar = $false }; $i++; continue }
    if ($ch -eq '/' -and $nx -eq '/') { $inLineC = $true; $i += 2; continue }
    if ($ch -eq '/' -and $nx -eq '*') { $inBlockC = $true; $i += 2; continue }
    if ($ch -eq '"') { $inStr = $true; $i++; continue }
    if ($ch -eq "'" -and $nx -ne '_') {
      $c2 = if ($i + 2 -lt $src.Length) { $src[$i + 2] } else { [char]0 }
      $c3 = if ($i + 3 -lt $src.Length) { $src[$i + 3] } else { [char]0 }
      if ($nx -eq '\' -or $c2 -eq "'" -or ($c3 -eq "'" -and $nx -eq '\')) { $inChar = $true; $i++; continue }
    }
    if ($ch -eq '{') { $depth++ }
    elseif ($ch -eq '}') { $depth--; if ($depth -eq 0) { return $i } }
    $i++
  }
  return -1
}

$cargoPath = 'C:\video_indirici_desktop\Cargo.toml'
$capPath   = 'C:\video_indirici_desktop\capabilities\default.json'
$mainPath  = 'C:\video_indirici_desktop\src\main.rs'
$uiPath    = 'C:\video_indirici_desktop\ui\index.html'

$cargo = Read-Utf8 $cargoPath
$cap   = Read-Utf8 $capPath
$main  = Read-Utf8 $mainPath
$ui    = Read-Utf8 $uiPath

if ($main.Contains('set_notification_settings') -or $ui.Contains('notif-settings-panel')) {
  throw "HATA: 3. ozellik zaten uygulanmis gorunuyor. Tekrar calistirmadan once .bak_f3 yedeklerini kontrol edin."
}
if (!$main.Contains('set_download_limits') -or !$ui.Contains('dl-limits-panel')) {
  throw "HATA: 2. ozellik eksik gorunuyor. Once apply_f2.ps1 uygulanmis olmali."
}

foreach ($p in @($cargoPath, $capPath, $mainPath, $uiPath)) {
  if (!(Test-Path "$p.bak_f3")) { Copy-Item $p "$p.bak_f3" -Force }
}
Write-Host ".bak_f3 yedekleri hazir." -ForegroundColor Cyan

$cnl   = if ($cargo.Contains("`r`n")) { "`r`n" } else { "`n" }
$mnl   = if ($main.Contains("`r`n"))  { "`r`n" } else { "`n" }
$unl   = if ($ui.Contains("`r`n"))    { "`r`n" } else { "`n" }

# ==================== CARGO.TOML ====================
Write-Host "=== Cargo.toml yamalaniyor (F3) ==="
if (!$cargo.Contains('tauri-plugin-notification')) {
  Replace-Once ([ref]$cargo) 'velopack = "=1.3.39-g8d2844f"' "velopack = `"=1.3.39-g8d2844f`"${cnl}tauri-plugin-notification = `"2`"" 'Cargo.toml tauri-plugin-notification'
} else {
  Write-Host "  [SKIP] Cargo.toml zaten tauri-plugin-notification iceriyor."
}

# ==================== CAPABILITIES\DEFAULT.JSON ====================
Write-Host "=== capabilities\default.json yamalaniyor (F3) ==="
if (!$cap.Contains('notification:default')) {
  $pm = [regex]::Matches($cap, '"permissions"\s*:\s*\[\s*([^\]]*)\s*\]')
  if ($pm.Count -ne 1) { throw "HATA [capabilities permissions]: $($pm.Count) eslesme." }
  $inner = $pm[0].Groups[1].Value.Trim()
  $newInner = if ($inner.Length -gt 0) { "$inner, `"notification:default`"" } else { '"notification:default"' }
  $cap = $cap.Substring(0, $pm[0].Index) + "`"permissions`": [$newInner]" + $cap.Substring($pm[0].Index + $pm[0].Length)
  Write-Host "  [OK] capabilities/default.json notification:default"
} else {
  Write-Host "  [SKIP] capabilities/default.json zaten notification:default iceriyor."
}

# ==================== SRC\MAIN.RS ====================
Write-Host "=== src\main.rs yamalaniyor (F3) ==="

$hasItemTitle = [regex]::IsMatch($main, 'struct QueueItem \{[^}]*\btitle:\s*String\b')
Write-Host ("  [INFO] QueueItem.title bulundu: {0}" -f $hasItemTitle)

# 1) AppSettings fields
$newAppSettingsEnd = (@"
    speed_limit_mbps: f64,
    #[serde(default = "default_true")]
    notify_on_complete: bool,
    #[serde(default = "default_true")]
    notify_on_error: bool,
    #[serde(default = "default_true")]
    notify_only_background: bool,
}
"@) -replace "`r?`n", $mnl
Replace-Once ([ref]$main) 'speed_limit_mbps:\s*f64,\s*\}' $newAppSettingsEnd 'AppSettings notif fields' $true

# 2) Default for AppSettings
$newDefaultTail = (@"
max_concurrent: default_max_concurrent(),
            speed_limit_mbps: 0.0,
            notify_on_complete: true,
            notify_on_error: true,
            notify_only_background: true,
"@) -replace "`r?`n", $mnl
Replace-Once ([ref]$main) 'max_concurrent:\s*default_max_concurrent\(\),\s*speed_limit_mbps:\s*0\.0,' $newDefaultTail 'Default for AppSettings notif fields' $true

# 3) Notification helpers + commands right after set_download_limits
$dlMatch = [regex]::Matches($main, 'fn set_download_limits\(')
if ($dlMatch.Count -ne 1) { throw "HATA [set_download_limits]: $($dlMatch.Count) eslesme." }
$dlBrace = $main.IndexOf('{', $dlMatch[0].Index)
$dlEnd = Find-MatchingBrace $main $dlBrace
if ($dlEnd -lt 0) { throw "HATA [set_download_limits]: Kapanis } bulunamadi." }

$notifRust = (@"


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
"@) -replace "`r?`n", $mnl
$main = $main.Substring(0, $dlEnd + 1) + $notifRust + $main.Substring($dlEnd + 1)
Write-Host "  [OK] notification helpers + commands"

# 4) start_queue_worker: capture was_cancelled + notif_title + fire notification
$titleExpr = if ($hasItemTitle) {
  'let notif_title = q.items.iter().find(|it| it.id == job_id).map(|it| it.title.clone()).unwrap_or_default();'
} else {
  'let notif_title = String::new();'
}
$oldWorkerStart = (@"
                let (snap_end, q_len_end, still_active_id, final_res) = {
                    let mut q = match queue_w.inner.lock() {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                    let was_cancelled = q.cancel_requested_ids.remove(&job_id);
"@) -replace "`r?`n", $mnl
$newWorkerStart = (@"
                let (snap_end, q_len_end, still_active_id, was_cancelled_end, notif_title, final_res) = {
                    let mut q = match queue_w.inner.lock() {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                    let was_cancelled = q.cancel_requested_ids.remove(&job_id);
                    $titleExpr
"@) -replace "`r?`n", $mnl
Replace-Once ([ref]$main) $oldWorkerStart $newWorkerStart 'start_queue_worker notif capture'

$oldWorkerTuple = (@"
                    let q_len = q.pending.len();
                    let next_active = q.active_ids.iter().next().copied();
                    let snap = q.items.clone();
                    (snap, q_len, next_active, final_res)
                };
"@) -replace "`r?`n", $mnl
$newWorkerTuple = (@"
                    let q_len = q.pending.len();
                    let next_active = q.active_ids.iter().next().copied();
                    let snap = q.items.clone();
                    (snap, q_len, next_active, was_cancelled, notif_title, final_res)
                };
"@) -replace "`r?`n", $mnl
Replace-Once ([ref]$main) $oldWorkerTuple $newWorkerTuple 'start_queue_worker notif tuple'

$oldWorkerEmit = (@"
                persist_queue_from_state(&queue_w);
                emit_queue_snapshot(&app_w, &snap_end);
                if let Some(tx) = waiter {
                    let _ = tx.send(final_res);
                }
"@) -replace "`r?`n", $mnl
$newWorkerEmit = (@"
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
"@) -replace "`r?`n", $mnl
Replace-Once ([ref]$main) $oldWorkerEmit $newWorkerEmit 'start_queue_worker notif emit'

# 5) Register plugin
Replace-Once ([ref]$main) "tauri::Builder::default()${mnl}        .manage(bridge_status)" "tauri::Builder::default()${mnl}        .plugin(tauri_plugin_notification::init())${mnl}        .manage(bridge_status)" 'tauri::Builder notification plugin'

# 6) Register invoke_handler commands
Replace-Once ([ref]$main) '            set_download_limits,' "            set_download_limits,${mnl}            set_notification_settings,${mnl}            send_test_notification," 'invoke_handler notif commands'

# ==================== UI\INDEX.HTML ====================
Write-Host "=== ui\index.html yamalaniyor (F3) ==="

$notifPanelHtml = (@"
      <div class="panel" id="notif-settings-panel">
        <h3 id="notif-panel-title">Bildirimler</h3>
        <div style="display:flex;flex-direction:column;gap:9px;">
          <label style="display:flex;align-items:center;gap:9px;cursor:pointer;font-weight:600;font-size:13.5px;">
            <input type="checkbox" id="opt-notify-complete" checked onchange="saveNotificationSettings()" style="width:15px;height:15px;cursor:pointer;accent-color:var(--accent, #0F7B6C);" />
            <span id="opt-notify-complete-lbl">&#304;ndirme tamamlan&#305;nca Windows bildirimi g&#246;ster</span>
          </label>
          <label style="display:flex;align-items:center;gap:9px;cursor:pointer;font-weight:600;font-size:13.5px;">
            <input type="checkbox" id="opt-notify-error" checked onchange="saveNotificationSettings()" style="width:15px;height:15px;cursor:pointer;accent-color:var(--accent, #0F7B6C);" />
            <span id="opt-notify-error-lbl">&#304;ndirme hata verince Windows bildirimi g&#246;ster</span>
          </label>
          <label style="display:flex;align-items:center;gap:9px;cursor:pointer;font-size:13px;padding-left:24px;opacity:0.9;">
            <input type="checkbox" id="opt-notify-bg" checked onchange="saveNotificationSettings()" style="width:15px;height:15px;cursor:pointer;accent-color:var(--accent, #0F7B6C);" />
            <span id="opt-notify-bg-lbl">Sadece pencere arka plandayken veya tepsideyken g&#246;nder</span>
          </label>
        </div>
        <div id="notif-status" class="status">&#304;ptal edilen i&#351;ler i&#231;in hata bildirimi g&#246;nderilmez.</div>
        <div class="row">
          <button type="button" id="notif-test-btn" class="btn" onclick="sendTestNotificationUI()">Test bildirimi g&#246;nder</button>
        </div>
      </div>
"@) -replace "`r?`n", $unl
$dlClose = [regex]::Matches($ui, '<div id="dl-limits-status"[^>]*>[^<]*</div>\s*</div>')
if ($dlClose.Count -ne 1) { throw "HATA [ui notif-settings-panel]: dl-limits-status kapanisi $($dlClose.Count) kez eslesti." }
$insPos = $dlClose[0].Index + $dlClose[0].Length
$ui = $ui.Substring(0, $insPos) + "${unl}${unl}" + $notifPanelHtml + $ui.Substring($insPos)
Write-Host "  [OK] ui notif-settings-panel HTML"

# Hook applyAppLanguage
Replace-Once ([ref]$ui) "if (typeof syncDownloadLimitsI18n === 'function') syncDownloadLimitsI18n();" "if (typeof syncDownloadLimitsI18n === 'function') syncDownloadLimitsI18n();${unl}  if (typeof syncNotifSettingsI18n === 'function') syncNotifSettingsI18n();" 'ui applyAppLanguage notif hook'

# Hook loadAppSettings
Replace-Once ([ref]$ui) "if (typeof syncDownloadLimitsUI === 'function') syncDownloadLimitsUI(cfg && cfg.max_concurrent != null ? cfg.max_concurrent : 1, cfg && cfg.speed_limit_mbps != null ? cfg.speed_limit_mbps : 0);" "if (typeof syncDownloadLimitsUI === 'function') syncDownloadLimitsUI(cfg && cfg.max_concurrent != null ? cfg.max_concurrent : 1, cfg && cfg.speed_limit_mbps != null ? cfg.speed_limit_mbps : 0);${unl}    if (typeof syncNotifSettingsUI === 'function') syncNotifSettingsUI(cfg && cfg.notify_on_complete !== false, cfg && cfg.notify_on_error !== false, cfg && cfg.notify_only_background !== false);" 'ui loadAppSettings notif hook'

# Add JS helpers right before window.__dlMaxConc = 1;
$notifJs = (@"
window.__notifCfg = { complete: true, error: true, onlyBg: true };

function syncNotifSettingsI18n() {
  const en = typeof appIsEn === 'function' && appIsEn();
  const setTxt = (id, txt) => { const el = document.getElementById(id); if (el) el.textContent = txt; };
  setTxt('notif-panel-title', en ? 'Notifications' : 'Bildirimler');
  setTxt('opt-notify-complete-lbl', en ? 'Show Windows notification when download completes' : '\u0130ndirme tamamlan\u0131nca Windows bildirimi g\u00f6ster');
  setTxt('opt-notify-error-lbl', en ? 'Show Windows notification when download fails' : '\u0130ndirme hata verince Windows bildirimi g\u00f6ster');
  setTxt('opt-notify-bg-lbl', en ? 'Only notify while window is in background or tray' : 'Sadece pencere arka plandayken veya tepsideyken g\u00f6nder');
  setTxt('notif-test-btn', en ? 'Send test notification' : 'Test bildirimi g\u00f6nder');
  const st = document.getElementById('notif-status');
  if (st && !st.classList.contains('err') && !st.classList.contains('ok')) {
    st.textContent = en ? 'Cancelled jobs do not trigger error notifications.' : '\u0130ptal edilen i\u015fler i\u00e7in hata bildirimi g\u00f6nderilmez.';
  }
}

function syncNotifSettingsUI(onComplete, onError, onlyBg) {
  const c = onComplete !== false;
  const e = onError !== false;
  const b = onlyBg !== false;
  window.__notifCfg = { complete: c, error: e, onlyBg: b };
  const elC = document.getElementById('opt-notify-complete');
  const elE = document.getElementById('opt-notify-error');
  const elB = document.getElementById('opt-notify-bg');
  if (elC) elC.checked = c;
  if (elE) elE.checked = e;
  if (elB) {
    elB.checked = b;
    elB.disabled = !(c || e);
  }
  syncNotifSettingsI18n();
}

async function saveNotificationSettings() {
  const en = typeof appIsEn === 'function' && appIsEn();
  const elC = document.getElementById('opt-notify-complete');
  const elE = document.getElementById('opt-notify-error');
  const elB = document.getElementById('opt-notify-bg');
  const st = document.getElementById('notif-status');
  if (!elC || !elE || !elB) return;
  const prev = window.__notifCfg || { complete: true, error: true, onlyBg: true };
  const nextC = Boolean(elC.checked);
  const nextE = Boolean(elE.checked);
  const nextB = Boolean(elB.checked);
  elC.disabled = true; elE.disabled = true; elB.disabled = true;
  try {
    const u = await callTauri('set_notification_settings', {
      notifyOnComplete: nextC,
      notifyOnError: nextE,
      notifyOnlyBackground: nextB
    });
    syncNotifSettingsUI(
      u && u.notify_on_complete !== false,
      u && u.notify_on_error !== false,
      u && u.notify_only_background !== false
    );
    if (st) {
      st.className = 'status ok';
      st.textContent = en ? 'Saved: Notification preferences updated.' : 'Kaydedildi: Bildirim tercihleri g\u00fcncellendi.';
    }
  } catch (err) {
    syncNotifSettingsUI(prev.complete, prev.error, prev.onlyBg);
    if (st) {
      st.className = 'status err';
      st.textContent = (en ? 'Could not save notification settings: ' : 'Bildirim ayarlar\u0131 kaydedilemedi: ') + String(err);
    }
  }
  if (elC) elC.disabled = false;
  if (elE) elE.disabled = false;
  if (elB) elB.disabled = !(elC.checked || elE.checked);
}

async function sendTestNotificationUI() {
  const en = typeof appIsEn === 'function' && appIsEn();
  const btn = document.getElementById('notif-test-btn');
  const st = document.getElementById('notif-status');
  if (btn) btn.disabled = true;
  try {
    await callTauri('send_test_notification');
    if (st) {
      st.className = 'status ok';
      st.textContent = en ? 'Test notification sent.' : 'Test bildirimi g\u00f6nderildi.';
    }
  } catch (err) {
    if (st) {
      st.className = 'status err';
      st.textContent = (en ? 'Notification error: ' : 'Bildirim hatas\u0131: ') + String(err);
    }
  }
  if (btn) btn.disabled = false;
}

window.__dlMaxConc = 1;
"@) -replace "`r?`n", $unl
Replace-Once ([ref]$ui) 'window.__dlMaxConc = 1;' $notifJs 'ui notification JS'

# Write all files after checks passed
Write-Utf8 $cargoPath $cargo
Write-Utf8 $capPath   $cap
Write-Utf8 $mainPath  $main
Write-Utf8 $uiPath    $ui
Write-Host "`nTAMAMLANDI: 3. ozellik basariyla uygulandi!" -ForegroundColor Green
