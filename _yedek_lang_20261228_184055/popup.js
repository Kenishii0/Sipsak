/* --- Masaustu Uygulama Tema Senkronizasyonu --- */
const THEME_PRESETS = {
  acik:     { bg: "#FFFFFF", toolbar: "#EEF0F3", side: "#F6F7F9", panel: "#FFFFFF", alt: "#F7F8FA", border: "#CFD4DA", borderSub: "#E3E7EB", activeNav: "#E4E8ED", track: "#E3E7EB", text: "#1A1E24", muted: "#5B6470", accent: "#0F7B6C", ok: "#0F7B6C" },
  koyu:     { bg: "#16191E", toolbar: "#1E2229", side: "#1A1E24", panel: "#1D2128", alt: "#22272F", border: "#343B46", borderSub: "#272D36", activeNav: "#28303B", track: "#2D3440", text: "#E6EAF0", muted: "#9AA4B2", accent: "#23A593", ok: "#34D399" },
  lacivert: { bg: "#131826", toolbar: "#181F31", side: "#161C2C", panel: "#1A2133", alt: "#20283D", border: "#303A55", borderSub: "#242D45", activeNav: "#26304A", track: "#2A344E", text: "#EEF1F8", muted: "#A9B1C6", accent: "#7AA7FF", ok: "#5FD3A3" },
  siyah:    { bg: "#0A0B0E", toolbar: "#121419", side: "#0F1116", panel: "#14161C", alt: "#191C24", border: "#272B36", borderSub: "#1E212B", activeNav: "#1F232D", track: "#232732", text: "#F4F6FB", muted: "#9AA3B2", accent: "#E5E7EB", ok: "#5FD3A3" },
  mavi:     { bg: "#0D1A2D", toolbar: "#11223B", side: "#101F36", panel: "#132642", alt: "#172E4E", border: "#23406B", borderSub: "#1B3357", activeNav: "#1B355C", track: "#1E3A64", text: "#EDF4FF", muted: "#9DB8E0", accent: "#3B82F6", ok: "#4ADE80" },
  mor:      { bg: "#161026", toolbar: "#1D1531", side: "#1A132C", panel: "#211838", alt: "#281E42", border: "#3B2B63", borderSub: "#2D204C", activeNav: "#2F2250", track: "#352759", text: "#F6F2FF", muted: "#B9AAD9", accent: "#A855F7", ok: "#5FD3A3" },
  yesil:    { bg: "#0B1D18", toolbar: "#0F2620", side: "#0E221C", panel: "#122C24", alt: "#16352C", border: "#214D40", borderSub: "#193C32", activeNav: "#193D32", track: "#1E463A", text: "#EBFDF6", muted: "#95C9B8", accent: "#22C55E", ok: "#6EE7B7" },
  turuncu:  { bg: "#1F1410", toolbar: "#281A14", side: "#241712", panel: "#2C1D17", alt: "#34221B", border: "#4D3228", borderSub: "#3B261E", activeNav: "#3D271F", track: "#442C23", text: "#FFF5EF", muted: "#D6B2A3", accent: "#F97316", ok: "#5FD3A3" }
};

function hexToRgb(hex) {
  const c = String(hex || "").replace("#", "");
  if (!/^[0-9a-fA-F]{6}$/.test(c)) return { r: 255, g: 255, b: 255 };
  return { r: parseInt(c.slice(0, 2), 16), g: parseInt(c.slice(2, 4), 16), b: parseInt(c.slice(4, 6), 16) };
}
function rgbToHex(r, g, b) {
  const cl = (n) => Math.max(0, Math.min(255, Math.round(n)));
  return "#" + [cl(r), cl(g), cl(b)].map((v) => v.toString(16).padStart(2, "0")).join("");
}
function mixHex(a, b, t) {
  const ca = hexToRgb(a), cb = hexToRgb(b);
  return rgbToHex(ca.r + (cb.r - ca.r) * t, ca.g + (cb.g - ca.g) * t, ca.b + (cb.b - ca.b) * t);
}
function luminance(hex) {
  const c = hexToRgb(hex);
  const toLin = (v) => { const s = v / 255; return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4); };
  return 0.2126 * toLin(c.r) + 0.7152 * toLin(c.g) + 0.0722 * toLin(c.b);
}
function readableTextOn(hex) { return luminance(hex) > 0.36 ? "#11161D" : "#FFFFFF"; }

function applyThemeCfg(raw) {
  if (!raw || typeof raw !== "object" || !raw.bg || !raw.panel || !raw.accent) return;
  const cfg = {
    preset: String(raw.preset || "acik").toLowerCase(),
    bg: String(raw.bg),
    panel: String(raw.panel),
    accent: String(raw.accent),
  };
  const preset = THEME_PRESETS[cfg.preset];
  const isExact = preset
    && preset.bg.toLowerCase() === cfg.bg.toLowerCase()
    && preset.panel.toLowerCase() === cfg.panel.toLowerCase()
    && preset.accent.toLowerCase() === cfg.accent.toLowerCase();
  const isLight = luminance(cfg.bg) > 0.45;
  const text = isExact ? preset.text : (isLight ? "#1A1E24" : "#E6EAF0");
  const muted = isExact ? preset.muted : (isLight ? "#5B6470" : mixHex(text, cfg.bg, 0.34));
  const toolbar = isExact ? preset.toolbar : (isLight ? mixHex(cfg.bg, "#111827", 0.07) : mixHex(cfg.panel, "#FFFFFF", 0.04));
  const side = isExact ? preset.side : (isLight ? mixHex(cfg.bg, "#111827", 0.035) : mixHex(cfg.bg, "#FFFFFF", 0.025));
  const alt = isExact ? preset.alt : (isLight ? mixHex(cfg.bg, "#111827", 0.03) : mixHex(cfg.panel, "#FFFFFF", 0.05));
  const border = isExact ? preset.border : (isLight ? mixHex(cfg.bg, "#111827", 0.19) : mixHex(cfg.panel, "#FFFFFF", 0.15));
  const borderSub = isExact ? preset.borderSub : (isLight ? mixHex(cfg.bg, "#111827", 0.11) : mixHex(cfg.panel, "#FFFFFF", 0.08));
  const activeNav = isExact ? preset.activeNav : (isLight ? mixHex(cfg.bg, "#111827", 0.11) : mixHex(cfg.panel, "#FFFFFF", 0.09));
  const track = isExact ? preset.track : (isLight ? "#E3E7EB" : mixHex(cfg.panel, "#FFFFFF", 0.12));
  const accentFg = readableTextOn(cfg.accent);
  const accentHover = luminance(cfg.accent) > 0.48 ? mixHex(cfg.accent, "#000000", 0.12) : mixHex(cfg.accent, "#000000", 0.16);
  const ac = hexToRgb(cfg.accent);
  const ok = isExact ? preset.ok : (isLight ? "#0F7B6C" : "#34D399");
  const err = isLight ? "#B91C1C" : "#F87171";
  const warn = isLight ? "#9A5B00" : "#FBBF24";
  const chevColor = muted.replace("#", "%23");

  const r = document.documentElement.style;
  r.setProperty("color-scheme", isLight ? "light" : "dark");
  r.setProperty("--bg", cfg.bg);
  r.setProperty("--toolbar", toolbar);
  r.setProperty("--side", side);
  r.setProperty("--panel", cfg.panel);
  r.setProperty("--surface-alt", alt);
  r.setProperty("--input", isLight ? "#FFFFFF" : mixHex(cfg.bg, "#000000", 0.12));
  r.setProperty("--border", border);
  r.setProperty("--border-subtle", borderSub);
  r.setProperty("--active-nav", activeNav);
  r.setProperty("--track", track);
  r.setProperty("--text", text);
  r.setProperty("--muted", muted);
  r.setProperty("--accent", cfg.accent);
  r.setProperty("--accent-hover", accentHover);
  r.setProperty("--accent-fg", accentFg);
  r.setProperty("--accent-soft", `rgba(${ac.r}, ${ac.g}, ${ac.b}, ${isLight ? "0.12" : "0.18"})`);
  r.setProperty("--ok", ok);
  r.setProperty("--err", err);
  r.setProperty("--err-soft", isLight ? "rgba(185, 28, 28, 0.10)" : "rgba(248, 113, 113, 0.14)");
  r.setProperty("--warn", warn);
  r.setProperty("--warn-soft", isLight ? "rgba(154, 91, 0, 0.12)" : "rgba(251, 191, 36, 0.14)");
  r.setProperty("--select-chevron", `url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='12' height='12' viewBox='0 0 12 12'%3E%3Cpath d='M2.5 4.25L6 7.75L9.5 4.25' fill='none' stroke='${chevColor}' stroke-width='1.5' stroke-linecap='round' stroke-linejoin='round'/%3E%3C/svg%3E")`);
}

function syncThemeFromDesktop() {
  chrome.runtime.sendMessage({ type: "SETTINGS" }, (res) => {
    if (!chrome.runtime.lastError && res?.online && res.data?.theme_cfg) {
      applyThemeCfg(res.data.theme_cfg);
    }
  });
}

chrome.storage.local.get(["bdv_theme_cfg"], (r) => {
  if (chrome.runtime.lastError) return;
  if (r?.bdv_theme_cfg) applyThemeCfg(r.bdv_theme_cfg);
});

/* --- Popup Ana Mantigi --- */
const connPill = document.getElementById("conn-pill");
const urlInput = document.getElementById("url");
const formatSel = document.getElementById("format");
const qualitySel = document.getElementById("quality");
const dlBtn = document.getElementById("dl-btn");
const msgEl = document.getElementById("msg");
const progEl = document.getElementById("prog");
const pStage = document.getElementById("p-stage");
const pPct = document.getElementById("p-pct");
const pFill = document.getElementById("p-fill");
const pSpeed = document.getElementById("p-speed");
const pEta = document.getElementById("p-eta");

const pCmpBox = document.getElementById("p-cmp-box");
const pCmpEnabled = document.getElementById("p-cmp-enabled");
const pCmpOpts = document.getElementById("p-cmp-opts");
const pCmpPreset = document.getElementById("p-cmp-preset");
const pCmpMbWrap = document.getElementById("p-cmp-mb-wrap");
const pCmpMb = document.getElementById("p-cmp-mb");

let pollTimer = null;
let reconnectTimer = null;
let isOnline = false;

function setMsg(text, kind = "") {
  msgEl.className = "msg " + kind;
  msgEl.textContent = text;
}

function parsePct(val) {
  const n = parseFloat(String(val ?? 0).replace(",", ".").replace("%", ""));
  if (!Number.isFinite(n)) return 0;
  return Math.max(0, Math.min(100, n));
}

function isValidHttpUrl(raw) {
  try {
    const u = new URL(raw);
    return u.protocol === "http:" || u.protocol === "https:";
  } catch {
    return false;
  }
}

function clampTargetMb(val) {
  const n = Math.round(Number(val));
  if (!Number.isFinite(n) || n < 2) return 50;
  return Math.min(10240, n);
}

let popupCmp = { enabled: false, preset: "crf28", target_mb: 50 };

function normalizePopupCmp(raw) {
  const src = raw && typeof raw === "object" ? raw : {};
  const allowed = new Set(["crf23", "crf28", "crf32", "target_mb"]);
  return {
    enabled: Boolean(src.enabled),
    preset: allowed.has(src.preset) ? src.preset : "crf28",
    target_mb: clampTargetMb(src.target_mb),
  };
}

function syncCmpUI() {
  const isVideo = formatSel.value === "video";
  pCmpBox.style.display = isVideo ? "flex" : "none";
  pCmpEnabled.checked = popupCmp.enabled;
  pCmpPreset.value = popupCmp.preset;
  if (document.activeElement !== pCmpMb) {
    pCmpMb.value = String(popupCmp.target_mb);
  }
  pCmpOpts.style.display = isVideo && popupCmp.enabled ? "flex" : "none";
  pCmpMbWrap.style.display = isVideo && popupCmp.enabled && popupCmp.preset === "target_mb" ? "flex" : "none";
}

function savePopupCmp() {
  chrome.storage.local.set({ bdv_popup_cmp: popupCmp });
}

chrome.storage.local.get(["bdv_popup_cmp"], (r) => {
  if (chrome.runtime.lastError) return;
  popupCmp = normalizePopupCmp(r?.bdv_popup_cmp);
  syncCmpUI();
});

pCmpEnabled.addEventListener("change", () => {
  popupCmp.enabled = pCmpEnabled.checked;
  syncCmpUI();
  savePopupCmp();
});

pCmpPreset.addEventListener("change", () => {
  popupCmp.preset = pCmpPreset.value;
  syncCmpUI();
  savePopupCmp();
});

pCmpMb.addEventListener("input", () => {
  const v = Math.round(Number(pCmpMb.value));
  if (Number.isFinite(v) && v >= 2) {
    popupCmp.target_mb = Math.min(10240, v);
    savePopupCmp();
  }
});

function normalizePopupMbInput() {
  popupCmp.target_mb = clampTargetMb(pCmpMb.value);
  pCmpMb.value = String(popupCmp.target_mb);
  savePopupCmp();
}
pCmpMb.addEventListener("change", normalizePopupMbInput);
pCmpMb.addEventListener("blur", normalizePopupMbInput);

function fillQualityOptions() {
  if (formatSel.value === "audio") {
    qualitySel.innerHTML =
      '<option value="320K" selected>320 kbps</option>' +
      '<option value="192K">192 kbps</option>' +
      '<option value="128K">128 kbps</option>';
  } else if (formatSel.value === "gif") {
    qualitySel.innerHTML =
      '<option value="best" selected>Orijinal</option>' +
      '<option value="720">720p</option>' +
      '<option value="480">480p (Küçük)</option>';
  } else {
    qualitySel.innerHTML =
      '<option value="best">En İyi</option>' +
      '<option value="2160">4K (2160p)</option>' +
      '<option value="1080" selected>1080p (Önerilen)</option>' +
      '<option value="720">720p</option>' +
      '<option value="480">480p</option>';
  }
  syncCmpUI();
}

formatSel.addEventListener("change", fillQualityOptions);

chrome.tabs.query({ active: true, currentWindow: true }, (tabs) => {
  if (chrome.runtime.lastError) return;
  const u = tabs?.[0]?.url || "";
  if (isValidHttpUrl(u)) urlInput.value = u;
});

function getStatusSnapshot() {
  return new Promise((resolve) => {
    chrome.runtime.sendMessage({ type: "STATUS" }, (res) => {
      if (chrome.runtime.lastError || !res?.online || !res.data) {
        resolve(null);
        return;
      }
      if (res.data.theme_cfg) applyThemeCfg(res.data.theme_cfg);
      resolve({
        last_ok: Boolean(res.data.last_ok),
        last_msg: res.data.last_msg || "",
        last_error: res.data.last_error || "",
        job_id: res.data.job_id ?? null,
      });
    });
  });
}

function stopReconnectLoop() {
  clearInterval(reconnectTimer);
  reconnectTimer = null;
}

function startReconnectLoop() {
  if (reconnectTimer) return;
  reconnectTimer = setInterval(checkConn, 3000);
}

function checkConn() {
  chrome.runtime.sendMessage({ type: "PING" }, (res) => {
    if (!chrome.runtime.lastError && res?.online) {
      const wasOffline = !isOnline;
      isOnline = true;
      stopReconnectLoop();
      connPill.className = "pill on";
      connPill.textContent = `Bağlı v${res.data?.version || ""}`.trim();
      dlBtn.disabled = false;
      if (wasOffline && msgEl.textContent === "Şipşak masaüstü uygulaması kapalı.") {
        setMsg("");
      }
      syncThemeFromDesktop();
      pollStatusOnce();
    } else {
      isOnline = false;
      connPill.className = "pill off";
      connPill.textContent = "Kapalı";
      dlBtn.disabled = true;
      setMsg("Şipşak masaüstü uygulaması kapalı.", "err");
      startReconnectLoop();
    }
  });
}

function renderStatus(s) {
  if (!s) return;
  if (s.theme_cfg) applyThemeCfg(s.theme_cfg);
  const pct = parsePct(s.percent);
  if (s.active || pct > 0) {
    progEl.style.display = "block";
    pStage.textContent = s.stage || "İşleniyor...";
    pPct.textContent = `${pct.toFixed(0)}%`;
    pFill.style.width = `${pct}%`;
    pSpeed.textContent = `Hız: ${s.speed || "-"}`;
    pEta.textContent = `Kalan: ${s.eta || "-"}`;
  }
}

function pollStatusOnce() {
  chrome.runtime.sendMessage({ type: "STATUS" }, (res) => {
    if (!chrome.runtime.lastError && res?.online && res.data) {
      if (res.data.theme_cfg) applyThemeCfg(res.data.theme_cfg);
      if (res.data.active) {
        renderStatus(res.data);
        pollStatus(null, true);
      }
    }
  });
}

function pollStatus(baseline = null, initiallyActive = false) {
  clearInterval(pollTimer);
  let sawActive = Boolean(initiallyActive);
  let ticks = 0;
  let offlineHits = 0;

  pollTimer = setInterval(() => {
    ticks += 1;
    if (ticks > 3600) {
      clearInterval(pollTimer);
      setMsg("Takip süresi doldu. Masaüstü uygulamasından kontrol et.", "err");
      return;
    }
    chrome.runtime.sendMessage({ type: "STATUS" }, (res) => {
      if (chrome.runtime.lastError || !res?.online || !res.data) {
        offlineHits += 1;
        if (offlineHits >= 5) {
          clearInterval(pollTimer);
          isOnline = false;
          connPill.className = "pill off";
          connPill.textContent = "Kapalı";
          dlBtn.disabled = true;
          setMsg("Uygulama bağlantısı kesildi.", "err");
          startReconnectLoop();
        }
        return;
      }
      offlineHits = 0;
      const s = res.data;
      if (s.theme_cfg) applyThemeCfg(s.theme_cfg);
      if (s.active) {
        sawActive = true;
        renderStatus(s);
        return;
      }

      const jobChanged = baseline && s.job_id != null && s.job_id !== baseline.job_id;
      const msgChanged = baseline && Boolean(s.last_msg) && s.last_msg !== baseline.last_msg;
      const errChanged = baseline && Boolean(s.last_error) && s.last_error !== baseline.last_error;
      const okFlipped = baseline && Boolean(s.last_ok) && !baseline.last_ok;
      const errFlipped = baseline && Boolean(s.last_error) && !baseline.last_error;
      const hasNewOutcome = sawActive || jobChanged || msgChanged || errChanged || okFlipped || errFlipped || (!baseline && ticks >= 12);

      if (hasNewOutcome && s.last_ok) {
        renderStatus({ ...s, percent: 100 });
        clearInterval(pollTimer);
        setMsg(s.last_msg || "İndirme tamamlandı!", "ok");
      } else if (hasNewOutcome && s.last_error) {
        clearInterval(pollTimer);
        setMsg(s.last_error, "err");
      } else if (!sawActive && ticks >= 20) {
        clearInterval(pollTimer);
        setMsg("İstek kuyruğa alınmış olabilir. Masaüstü uygulamasını kontrol et.");
      }
    });
  }, 600);
}

dlBtn.addEventListener("click", async () => {
  const url = urlInput.value.trim();
  if (!url || !isValidHttpUrl(url)) {
    setMsg("Lütfen geçerli bir http/https video linki gir.", "err");
    return;
  }
  if (!isOnline) {
    setMsg("Şipşak masaüstü uygulaması kapalı.", "err");
    checkConn();
    return;
  }

  const isVideo = formatSel.value === "video";
  const isAudio = formatSel.value === "audio";
  if (isVideo) normalizePopupMbInput();

  dlBtn.disabled = true;
  setMsg("Gönderiliyor...");

  const baseline = await getStatusSnapshot();
  const payload = {
    url,
    format: formatSel.value,
    quality: isAudio ? "best" : qualitySel.value,
    fps: "best",
    bitrate: isAudio ? qualitySel.value : "320K",
    compress_enabled: isVideo && popupCmp.enabled,
    compress_preset: isVideo ? popupCmp.preset : "crf28",
    compress_target_mb: isVideo ? popupCmp.target_mb : 50,
    source: "popup",
  };

  chrome.runtime.sendMessage({ type: "DOWNLOAD", payload }, (res) => {
    dlBtn.disabled = !isOnline;
    if (chrome.runtime.lastError) {
      setMsg("Eklenti yanıt vermedi. Sayfayı veya eklentiyi yenile.", "err");
      return;
    }
    if (res?.ok) {
      setMsg(payload.compress_enabled ? "İndirme + sıkıştırma başlatıldı!" : "İndirme başlatıldı!", "ok");
      pollStatus(baseline, false);
    } else if (res?.timeout) {
      setMsg(res.error || "İstek zaman aşımına uğradı; durum kontrol ediliyor...");
      pollStatus(baseline, false);
    } else {
      if (res?.offline) checkConn();
      setMsg(res?.error || "İndirme başlatılamadı.", "err");
    }
  });
});

checkConn();

const SITE_KEYS = ["instagram", "x", "reddit", "rule34", "pornhub", "youtube", "tiktok", "spotify", "apple_music"];

function normalizeBtnCfg(raw) {
  const src = raw && typeof raw === "object" ? raw : {};
  const srcSites = src.sites && typeof src.sites === "object" ? src.sites : {};
  const sites = {};
  for (const k of SITE_KEYS) {
    sites[k] = srcSites[k] !== false;
  }
  return {
    enabled: src.enabled !== false,
    html5: src.html5 !== false,
    sites,
  };
}

const bEnabled = document.getElementById("b-enabled");
const bHtml5 = document.getElementById("b-html5");
const bSubGroup = document.getElementById("b-sub-group");
const bReset = document.getElementById("b-reset");
const bSiteInputs = {};
for (const k of SITE_KEYS) {
  bSiteInputs[k] = document.getElementById(`b-site-${k}`);
}

let btnCfg = normalizeBtnCfg(null);

function syncBtnCfgUI() {
  bEnabled.checked = btnCfg.enabled;
  bHtml5.checked = btnCfg.html5;
  bHtml5.disabled = !btnCfg.enabled;
  bSubGroup.classList.toggle("dim", !btnCfg.enabled);
  bReset.disabled = !btnCfg.enabled;
  for (const k of SITE_KEYS) {
    if (bSiteInputs[k]) {
      bSiteInputs[k].checked = btnCfg.sites[k];
      bSiteInputs[k].disabled = !btnCfg.enabled;
    }
  }
}

function saveBtnCfg() {
  chrome.storage.local.set({ bdv_btn_cfg: btnCfg });
}

chrome.storage.local.get(["bdv_btn_cfg"], (r) => {
  if (chrome.runtime.lastError) return;
  btnCfg = normalizeBtnCfg(r?.bdv_btn_cfg);
  syncBtnCfgUI();
});

bEnabled.addEventListener("change", () => {
  btnCfg.enabled = bEnabled.checked;
  syncBtnCfgUI();
  saveBtnCfg();
});

bHtml5.addEventListener("change", () => {
  btnCfg.html5 = bHtml5.checked;
  saveBtnCfg();
});

for (const k of SITE_KEYS) {
  if (bSiteInputs[k]) {
    bSiteInputs[k].addEventListener("change", () => {
      btnCfg.sites[k] = bSiteInputs[k].checked;
      saveBtnCfg();
    });
  }
}

bReset.addEventListener("click", () => {
  btnCfg = normalizeBtnCfg(null);
  syncBtnCfgUI();
  saveBtnCfg();
});

const cBlur = document.getElementById("c-blur");
const cBlurV = document.getElementById("c-blur-v");
const cOp = document.getElementById("c-op");
const cOpV = document.getElementById("c-op-v");
const cBg = document.getElementById("c-bg");
const cFg = document.getElementById("c-fg");
const cReset = document.getElementById("c-reset");

let uiCfg = { blur: 10, opacity: 86, bg: "", fg: "auto" };

function syncCfgInputs() {
  cBlur.value = uiCfg.blur;
  cBlurV.textContent = `${uiCfg.blur}px`;
  cOp.value = uiCfg.opacity;
  cOpV.textContent = `${uiCfg.opacity}%`;
  if (uiCfg.bg) cBg.value = uiCfg.bg;
  cFg.value = uiCfg.fg || "auto";
}

function saveCfg() {
  chrome.storage.local.set({ bdv_ui_cfg: uiCfg });
}

chrome.storage.local.get(["bdv_ui_cfg"], (r) => {
  if (chrome.runtime.lastError) return;
  if (r?.bdv_ui_cfg) uiCfg = { ...uiCfg, ...r.bdv_ui_cfg };
  syncCfgInputs();
});

chrome.storage.onChanged.addListener((changes, area) => {
  if (area !== "local") return;
  if (changes.bdv_theme_cfg?.newValue) {
    applyThemeCfg(changes.bdv_theme_cfg.newValue);
  }
  if (changes.bdv_btn_cfg) {
    btnCfg = normalizeBtnCfg(changes.bdv_btn_cfg.newValue);
    syncBtnCfgUI();
  }
  if (changes.bdv_ui_cfg?.newValue) {
    uiCfg = { ...uiCfg, ...changes.bdv_ui_cfg.newValue };
    syncCfgInputs();
  }
  if (changes.bdv_popup_cmp) {
    popupCmp = normalizePopupCmp(changes.bdv_popup_cmp.newValue);
    syncCmpUI();
  }
});

cBlur.addEventListener("input", () => {
  uiCfg.blur = Number(cBlur.value);
  cBlurV.textContent = `${uiCfg.blur}px`;
  saveCfg();
});
cOp.addEventListener("input", () => {
  uiCfg.opacity = Number(cOp.value);
  cOpV.textContent = `${uiCfg.opacity}%`;
  saveCfg();
});
cBg.addEventListener("input", () => {
  uiCfg.bg = cBg.value;
  saveCfg();
});
document.querySelectorAll(".chip[data-bg]").forEach((ch) => {
  ch.addEventListener("click", () => {
    uiCfg.bg = ch.dataset.bg;
    if (uiCfg.bg) cBg.value = uiCfg.bg;
    saveCfg();
  });
});
cFg.addEventListener("change", () => {
  uiCfg.fg = cFg.value;
  saveCfg();
});
cReset.addEventListener("click", () => {
  uiCfg = { blur: 10, opacity: 86, bg: "", fg: "auto" };
  syncCfgInputs();
  saveCfg();
});