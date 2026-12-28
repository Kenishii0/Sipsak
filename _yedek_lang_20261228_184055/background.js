const LOCAL_API = "http://127.0.0.1:45820";

async function fetchJson(url, opts = {}, timeoutMs = 4000) {
  const ctrl = new AbortController();
  const t = setTimeout(() => ctrl.abort(), timeoutMs);
  try {
    const res = await fetch(url, { ...opts, signal: ctrl.signal });
    const text = await res.text();
    let data = null;
    if (text) {
      try {
        data = JSON.parse(text);
      } catch {
        data = { raw: text };
      }
    }
    return { ok: res.ok, status: res.status, data };
  } finally {
    clearTimeout(t);
  }
}

let _lastSyncedButtonStyle = null;
function syncButtonStyleStorage(style) {
  const norm = style === "sliding" ? "sliding" : "classic";
  if (_lastSyncedButtonStyle === norm) return;
  _lastSyncedButtonStyle = norm;
  try {
    chrome.storage.local.set({ bdv_button_style: norm });
  } catch {}
}

const ALLOWED_THEME_PRESETS = new Set([
  "acik", "koyu", "lacivert", "siyah", "mavi", "mor", "yesil", "turuncu", "ozel"
]);

function normalizeHexColor(raw, fallback) {
  const s = String(raw || "").trim();
  const hex = s.startsWith("#") ? s.slice(1) : s;
  return /^[0-9a-fA-F]{6}$/.test(hex) ? `#${hex.toUpperCase()}` : fallback;
}

function normalizeThemeCfg(raw) {
  if (!raw || typeof raw !== "object") return null;
  const presetRaw = String(raw.preset || "").trim().toLowerCase();
  const preset = ALLOWED_THEME_PRESETS.has(presetRaw) ? presetRaw : "acik";
  return {
    preset,
    bg: normalizeHexColor(raw.bg, "#FFFFFF"),
    panel: normalizeHexColor(raw.panel, "#FFFFFF"),
    accent: normalizeHexColor(raw.accent, "#0F7B6C"),
  };
}

let _lastSyncedThemeKey = null;
function syncThemeCfgStorage(raw) {
  const norm = normalizeThemeCfg(raw);
  if (!norm) return null;
  const key = `${norm.preset}|${norm.bg}|${norm.panel}|${norm.accent}`;
  if (_lastSyncedThemeKey === key) return norm;
  _lastSyncedThemeKey = key;
  try {
    chrome.storage.local.set({ bdv_theme_cfg: norm });
  } catch {}
  return norm;
}

function isAbortErr(err) {
  return err?.name === "AbortError";
}

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (!msg || !msg.type) return false;

  if (msg.type === "PING") {
    fetchJson(`${LOCAL_API}/ping`, {}, 2500)
      .then((r) => sendResponse({ online: r.ok, data: r.data && typeof r.data === "object" ? r.data : {} }))
      .catch((err) => sendResponse({ online: false, timeout: isAbortErr(err) }));
    return true;
  }

  if (msg.type === "SETTINGS") {
    fetchJson(`${LOCAL_API}/api/settings`, {}, 3000)
      .then((r) => {
        if (r.ok && r.data && typeof r.data === "object") {
          const st = r.data.button_style === "sliding" ? "sliding" : "classic";
          syncButtonStyleStorage(st);
          const normTheme = syncThemeCfgStorage(r.data.theme_cfg);
          const payload = normTheme
            ? { ...r.data, button_style: st, theme_cfg: normTheme }
            : { ...r.data, button_style: st };
          sendResponse({ online: true, data: payload });
        } else {
          sendResponse({ online: false });
        }
      })
      .catch((err) => sendResponse({ online: false, timeout: isAbortErr(err) }));
    return true;
  }

  if (msg.type === "QUALITIES") {
    const encoded = encodeURIComponent(String(msg.url || ""));
    fetchJson(`${LOCAL_API}/api/qualities?url=${encoded}`, {}, 25000)
      .then((r) => {
        if (r.ok && r.data?.ok) {
          sendResponse({ ok: true, data: r.data });
        } else {
          sendResponse({ ok: false, error: r.data?.error || `HTTP ${r.status}` });
        }
      })
      .catch((err) => {
        if (isAbortErr(err)) {
          sendResponse({ ok: false, timeout: true, error: "Kalite sorgusu zaman aşımına uğradı." });
        } else {
          sendResponse({ ok: false, offline: true });
        }
      });
    return true;
  }

  if (msg.type === "STATUS") {
    fetchJson(`${LOCAL_API}/api/status`, {}, 3000)
      .then((r) => {
        let data = r.data && typeof r.data === "object" ? r.data : null;
        if (r.ok && data) {
          if (data.button_style) {
            syncButtonStyleStorage(data.button_style);
          }
          const normTheme = syncThemeCfgStorage(data.theme_cfg);
          if (normTheme) {
            data = { ...data, theme_cfg: normTheme };
          }
        }
        sendResponse({ online: r.ok, data });
      })
      .catch((err) => sendResponse({ online: false, timeout: isAbortErr(err) }));
    return true;
  }

  if (msg.type === "DOWNLOAD") {
    if (!msg.payload || typeof msg.payload !== "object") {
      sendResponse({ ok: false, offline: false, error: "Geçersiz indirme isteği." });
      return false;
    }
    fetchJson(
      `${LOCAL_API}/api/download`,
      {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(msg.payload),
      },
      15000
    )
      .then((r) => {
        if (r.ok && r.data?.ok !== false) {
          sendResponse({ ok: true, data: r.data });
        } else {
          sendResponse({
            ok: false,
            offline: false,
            error: r.data?.error || r.data?.raw || `HTTP ${r.status}`,
          });
        }
      })
      .catch((err) => {
        if (isAbortErr(err)) {
          sendResponse({
            ok: false,
            offline: false,
            timeout: true,
            error: "İstek zaman aşımına uğradı; indirme başlamış olabilir.",
          });
        } else {
          sendResponse({
            ok: false,
            offline: true,
            error: "Şipşak masaüstü uygulaması kapalı.",
          });
        }
      });
    return true;
  }

  return false;
});