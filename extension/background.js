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
          sendResponse({ online: true, data: { ...r.data, button_style: st } });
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
        if (r.ok && r.data && typeof r.data === "object" && r.data.button_style) {
          syncButtonStyleStorage(r.data.button_style);
        }
        sendResponse({ online: r.ok, data: r.data && typeof r.data === "object" ? r.data : null });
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