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
    if (!chrome.runtime.lastError && res?.online && res.data) {
      if (res.data.theme_cfg) applyThemeCfg(res.data.theme_cfg);
      if (res.data.language) applyPopupLang(res.data.language);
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
let appLang = "tr";
let connState = "checking";
let lastConnVersion = "";
let lastStatusObj = null;
let lastMsgState = null;

const POPUP_I18N = {
  tr: {
    conn_checking: "Kontrol...",
    conn_on: "Ba\u011fl\u0131",
    conn_off: "Kapal\u0131",
    url_label: "Video / GIF Linki",
    format_label: "Format",
    fmt_audio: "Ses (MP3)",
    quality_label: "Kalite / Bitrate",
    q_best: "En \u0130yi",
    q_1080_rec: "1080p (\u00d6nerilen)",
    q_original: "Orijinal",
    q_480_small: "480p (K\u00fc\u00e7\u00fck)",
    cmp_toggle: "S\u0131k\u0131\u015ft\u0131r (H.264)",
    cmp_crf23: "Hafif (CRF 23)",
    cmp_crf28: "Orta (CRF 28)",
    cmp_crf32: "G\u00fc\u00e7l\u00fc (CRF 32)",
    cmp_target_mb: "Hedef boyut (MB)",
    cmp_target: "Hedef:",
    dl_btn: "Bilgisayara \u0130ndir",
    stage_downloading: "\u0130ndiriliyor...",
    stage_processing: "\u0130\u015fleniyor...",
    speed_lbl: "H\u0131z",
    eta_lbl: "Kalan",
    buttons_summary: "\u0130ndirme Butonlar\u0131",
    btn_all: "T\u00fcm indirme butonlar\u0131",
    btn_html5: "Di\u011fer siteler (genel HTML5 video)",
    btn_enable_all: "T\u00fcm\u00fcn\u00fc A\u00e7",
    appearance_summary: "G\u00f6r\u00fcn\u00fcm & Blur Ayarlar\u0131",
    opacity_label: "Opakl\u0131k",
    color_label: "Renk",
    color_auto: "Siteye Uyumlu",
    color_black: "Siyah",
    color_white: "Beyaz",
    color_purple: "Mor",
    color_orange: "Turuncu",
    text_label: "Yaz\u0131",
    fg_auto: "Otomatik",
    fg_white: "Beyaz",
    fg_black: "Siyah",
    reset_btn: "S\u0131f\u0131rla",
    app_closed: "\u015eip\u015fak masa\u00fcst\u00fc uygulamas\u0131 kapal\u0131.",
    track_timeout: "Takip s\u00fcresi doldu. Masa\u00fcst\u00fc uygulamas\u0131ndan kontrol et.",
    conn_lost: "Uygulama ba\u011flant\u0131s\u0131 kesildi.",
    dl_done: "\u0130ndirme tamamland\u0131!",
    maybe_queued: "\u0130stek kuyru\u011fa al\u0131nm\u0131\u015f olabilir. Masa\u00fcst\u00fc uygulamas\u0131n\u0131 kontrol et.",
    invalid_url: "L\u00fctfen ge\u00e7erli bir http/https video linki gir.",
    sending: "G\u00f6nderiliyor...",
    ext_no_resp: "Eklenti yan\u0131t vermedi. Sayfay\u0131 veya eklentiyi yenile.",
    dl_started_cmp: "\u0130ndirme + s\u0131k\u0131\u015ft\u0131rma ba\u015flat\u0131ld\u0131!",
    dl_started: "\u0130ndirme ba\u015flat\u0131ld\u0131!",
    req_timeout: "\u0130stek zaman a\u015f\u0131m\u0131na u\u011frad\u0131; durum kontrol ediliyor...",
    dl_failed: "\u0130ndirme ba\u015flat\u0131lamad\u0131."
  },
  en: {
    conn_checking: "Checking...",
    conn_on: "Connected",
    conn_off: "Offline",
    url_label: "Video / GIF Link",
    format_label: "Format",
    fmt_audio: "Audio (MP3)",
    quality_label: "Quality / Bitrate",
    q_best: "Best",
    q_1080_rec: "1080p (Recommended)",
    q_original: "Original",
    q_480_small: "480p (Small)",
    cmp_toggle: "Compress (H.264)",
    cmp_crf23: "Light (CRF 23)",
    cmp_crf28: "Medium (CRF 28)",
    cmp_crf32: "Strong (CRF 32)",
    cmp_target_mb: "Target size (MB)",
    cmp_target: "Target:",
    dl_btn: "Download to PC",
    stage_downloading: "Downloading...",
    stage_processing: "Processing...",
    speed_lbl: "Speed",
    eta_lbl: "ETA",
    buttons_summary: "Download Buttons",
    btn_all: "All download buttons",
    btn_html5: "Other sites (generic HTML5 video)",
    btn_enable_all: "Enable All",
    appearance_summary: "Appearance & Blur",
    opacity_label: "Opacity",
    color_label: "Color",
    color_auto: "Match site",
    color_black: "Black",
    color_white: "White",
    color_purple: "Purple",
    color_orange: "Orange",
    text_label: "Text",
    fg_auto: "Auto",
    fg_white: "White",
    fg_black: "Black",
    reset_btn: "Reset",
    app_closed: "\u015eip\u015fak desktop app is closed.",
    track_timeout: "Tracking timed out. Check the desktop app.",
    conn_lost: "Connection to the app was lost.",
    dl_done: "Download completed!",
    maybe_queued: "Request may be queued. Check the desktop app.",
    invalid_url: "Please enter a valid http/https video link.",
    sending: "Sending...",
    ext_no_resp: "Extension did not respond. Reload the page or extension.",
    dl_started_cmp: "Download + compression started!",
    dl_started: "Download started!",
    req_timeout: "Request timed out; checking status...",
    dl_failed: "Could not start download."
  }
};

function normalizeLang(raw) {
  return String(raw || "").trim().toLowerCase() === "en" ? "en" : "tr";
}
function t(key) {
  return (POPUP_I18N[appLang] && POPUP_I18N[appLang][key] != null) ? POPUP_I18N[appLang][key] : (POPUP_I18N.tr[key] || key);
}
function localizePopupStage(rawStage) {
  const raw = String(rawStage || "").trim();
  if (!raw) return t("stage_processing");
  if (appLang !== "en") return raw;
  const s = raw.toLocaleLowerCase("tr-TR");
  if (s.includes("s\u0131k\u0131\u015ft\u0131r") || s.includes("ge\u00e7i\u015f") || s.includes("kodlan") || s.includes("encode") || s.includes("compress")) return "Compressing...";
  if (s.includes("birle\u015ftir") || s.includes("merge")) return "Merging...";
  if (s.includes("gif")) return "Creating GIF...";
  if (s.includes("d\u00f6n\u00fc\u015ft\u00fcr") || s.includes("mp3") || s.includes("convert")) return "Converting to MP3...";
  if (s.includes("haz\u0131rlan") || s.includes("prepar") || s.includes("ba\u015flat")) return "Preparing...";
  if (s.includes("indir") || s.includes("download")) return "Downloading...";
  if (s.includes("i\u015flen") || s.includes("process")) return "Processing...";
  if (s.includes("tamam") || s.includes("done") || s.includes("finish")) return "Completed";
  return raw;
}
function applyPopupLang(raw) {
  const next = normalizeLang(raw);
  appLang = next;
  document.documentElement.lang = appLang;
  document.querySelectorAll("[data-i18n]").forEach((el) => {
    const k = el.getAttribute("data-i18n");
    if (k && POPUP_I18N[appLang][k] != null) el.textContent = POPUP_I18N[appLang][k];
  });
  document.querySelectorAll("[data-i18n-title]").forEach((el) => {
    const k = el.getAttribute("data-i18n-title");
    if (k && POPUP_I18N[appLang][k] != null) el.title = POPUP_I18N[appLang][k];
  });
  if (connState === "on") {
    connPill.className = "pill on";
    connPill.textContent = `${t("conn_on")} v${lastConnVersion}`.trim();
  } else if (connState === "off") {
    connPill.className = "pill off";
    connPill.textContent = t("conn_off");
  } else {
    connPill.className = "pill";
    connPill.textContent = t("conn_checking");
  }
  fillQualityOptions(true);
  if (lastStatusObj) {
    pStage.textContent = localizePopupStage(lastStatusObj.stage);
    pSpeed.textContent = `${t("speed_lbl")}: ${lastStatusObj.speed || "-"}`;
    pEta.textContent = `${t("eta_lbl")}: ${lastStatusObj.eta || "-"}`;
  } else {
    pStage.textContent = t("stage_downloading");
    pSpeed.textContent = `${t("speed_lbl")}: -`;
    pEta.textContent = `${t("eta_lbl")}: -`;
  }
  if (lastMsgState?.key) {
    msgEl.className = "msg " + (lastMsgState.kind || "");
    msgEl.textContent = t(lastMsgState.key);
  }
}

function setMsg(text, kind = "") {
  lastMsgState = text ? { key: null, kind, text } : null;
  msgEl.className = "msg " + kind;
  msgEl.textContent = text;
}
function setMsgKey(key, kind = "") {
  lastMsgState = { key, kind, text: null };
  msgEl.className = "msg " + kind;
  msgEl.textContent = t(key);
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

function fillQualityOptions(preserveValue = false) {
  const prevVal = preserveValue ? qualitySel.value : "";
  if (formatSel.value === "audio") {
    qualitySel.innerHTML =
      '<option value="320K" selected>320 kbps</option>' +
      '<option value="192K">192 kbps</option>' +
      '<option value="128K">128 kbps</option>';
  } else if (formatSel.value === "gif") {
    qualitySel.innerHTML =
      `<option value="best" selected>${t("q_original")}</option>` +
      '<option value="720">720p</option>' +
      `<option value="480">${t("q_480_small")}</option>`;
  } else {
    qualitySel.innerHTML =
      `<option value="best">${t("q_best")}</option>` +
      '<option value="2160">4K (2160p)</option>' +
      `<option value="1080" selected>${t("q_1080_rec")}</option>` +
      '<option value="720">720p</option>' +
      '<option value="480">480p</option>';
  }
  if (preserveValue && prevVal && Array.from(qualitySel.options).some((o) => o.value === prevVal)) {
    qualitySel.value = prevVal;
  }
  syncCmpUI();
}

formatSel.addEventListener("change", () => fillQualityOptions(false));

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
      connState = "on";
      lastConnVersion = res.data?.version || "";
      stopReconnectLoop();
      connPill.className = "pill on";
      connPill.textContent = `${t("conn_on")} v${lastConnVersion}`.trim();
      dlBtn.disabled = false;
      if (wasOffline && lastMsgState?.key === "app_closed") {
        setMsg("");
      }
      syncThemeFromDesktop();
      pollStatusOnce();
    } else {
      isOnline = false;
      connState = "off";
      connPill.className = "pill off";
      connPill.textContent = t("conn_off");
      dlBtn.disabled = true;
      setMsgKey("app_closed", "err");
      startReconnectLoop();
    }
  });
}

function renderStatus(s) {
  if (!s) return;
  lastStatusObj = s;
  if (s.theme_cfg) applyThemeCfg(s.theme_cfg);
  if (s.language) applyPopupLang(s.language);
  const pct = parsePct(s.percent);
  if (s.active || pct > 0) {
    progEl.style.display = "block";
    pStage.textContent = localizePopupStage(s.stage);
    pPct.textContent = `${pct.toFixed(0)}%`;
    pFill.style.width = `${pct}%`;
    pSpeed.textContent = `${t("speed_lbl")}: ${s.speed || "-"}`;
    pEta.textContent = `${t("eta_lbl")}: ${s.eta || "-"}`;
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
      setMsgKey("track_timeout", "err");
      return;
    }
    chrome.runtime.sendMessage({ type: "STATUS" }, (res) => {
      if (chrome.runtime.lastError || !res?.online || !res.data) {
        offlineHits += 1;
        if (offlineHits >= 5) {
          clearInterval(pollTimer);
          isOnline = false;
          connState = "off";
          connPill.className = "pill off";
          connPill.textContent = t("conn_off");
          dlBtn.disabled = true;
          setMsgKey("conn_lost", "err");
          startReconnectLoop();
        }
        return;
      }
      offlineHits = 0;
      const s = res.data;
      if (s.theme_cfg) applyThemeCfg(s.theme_cfg);
      if (s.language) applyPopupLang(s.language);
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
        if (!s.last_msg || (appLang === "en" && /tamamland|indirildi/i.test(s.last_msg))) {
          setMsgKey("dl_done", "ok");
        } else {
          setMsg(s.last_msg, "ok");
        }
      } else if (hasNewOutcome && s.last_error) {
        clearInterval(pollTimer);
        setMsg(s.last_error, "err");
      } else if (!sawActive && ticks >= 20) {
        clearInterval(pollTimer);
        setMsgKey("maybe_queued");
      }
    });
  }, 600);
}

dlBtn.addEventListener("click", async () => {
  const url = urlInput.value.trim();
  if (!url || !isValidHttpUrl(url)) {
    setMsgKey("invalid_url", "err");
    return;
  }
  if (!isOnline) {
    setMsgKey("app_closed", "err");
    checkConn();
    return;
  }

  const isVideo = formatSel.value === "video";
  const isAudio = formatSel.value === "audio";
  if (isVideo) normalizePopupMbInput();

  dlBtn.disabled = true;
  setMsgKey("sending");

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
      setMsgKey("ext_no_resp", "err");
      return;
    }
    if (res?.ok) {
      setMsgKey(payload.compress_enabled ? "dl_started_cmp" : "dl_started", "ok");
      pollStatus(baseline, false);
    } else if (res?.timeout) {
      if (res.error) setMsg(res.error);
      else setMsgKey("req_timeout");
      pollStatus(baseline, false);
    } else {
      if (res?.offline) checkConn();
      if (res?.error) setMsg(res.error, "err");
      else setMsgKey("dl_failed", "err");
    }
  });
});

chrome.storage.local.get(["bdv_lang"], (r) => {
  if (chrome.runtime.lastError) return;
  if (r?.bdv_lang) applyPopupLang(r.bdv_lang);
});
setInterval(() => {
  if (isOnline) syncThemeFromDesktop();
}, 2500);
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
  if (changes.bdv_lang?.newValue) {
    applyPopupLang(changes.bdv_lang.newValue);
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