// PDM background worker: capture browser downloads, hand to native host
// (app.pdm.desktop) for desktop queueing.
const api = globalThis.browser || chrome;
const HOST = "app.pdm.desktop";

async function sendToPdm(payload) {
  try {
    return await api.runtime.sendNativeMessage(HOST, payload);
  } catch (err) {
    console.warn("[PDM] native host unavailable:", err && err.message ? err.message : err);
    return null;
  }
}

async function cookiesFor(url) {
  try {
    const cookies = await api.cookies.getAll({ url });
    if (!cookies || cookies.length === 0) return null;
    return cookies.map((c) => c.name + "=" + c.value).join("; ");
  } catch (e) {
    return null;
  }
}

function hostOf(url) {
  try {
    const parsed = new URL(url);
    return /^https?:$/.test(parsed.protocol) ? parsed.hostname : "";
  } catch (e) {
    return "";
  }
}

async function isSitePaused(url, referer) {
  const hosts = [hostOf(url), hostOf(referer || "")].filter(Boolean);
  if (hosts.length === 0) return false;
  try {
    const stored = await api.storage.local.get({ pausedSites: [] });
    const paused = stored.pausedSites || [];
    return hosts.some((host) => paused.includes(host));
  } catch (e) {
    return false;
  }
}

async function recordRecent(url, filename) {
  try {
    const clean = filename ? baseName(filename) : "";
    let name = clean || "";
    if (!name) {
      const parts = new URL(url).pathname.split("/").filter(Boolean);
      if (parts.length) {
        try { name = decodeURIComponent(parts[parts.length - 1]); } catch (e) { name = parts[parts.length - 1]; }
      }
    }
    const entry = { url, filename: name || url, host: hostOf(url), at: Date.now() };
    const stored = await api.storage.local.get({ recentCaptures: [] });
    const list = [entry, ...(stored.recentCaptures || [])].slice(0, 25);
    await api.storage.local.set({ recentCaptures: list });
  } catch (e) { /* recent history is best-effort */ }
}

async function bumpBadge() {
  try {
    const stored = await api.storage.local.get({ captured: 0 });
    const next = (stored.captured || 0) + 1;
    await api.storage.local.set({ captured: next });
    if (api.action && api.action.setBadgeText) {
      await api.action.setBadgeText({ text: String(next) });
    }
  } catch (e) { /* badge is cosmetic */ }
}

async function capture(url, filename, referer, partialBytes) {
  if (!url || !/^https?:\/\//i.test(url)) return false;
  const payload = {
    type: "capture",
    url: url,
    // Chrome filename is full local path; PDM needs final component or
    // paths mangle into names.
    filename: filename ? baseName(filename) : null,
    referer: referer || null,
    cookies: await cookiesFor(url),
    // Browser partial file to resume from (.crdownload/.part), when present.
    partial_path: isPartialFilename(filename) ? filename : null,
    partial_bytes: isPartialFilename(filename) ? partialBytes || null : null,
  };
  const response = await sendToPdm(payload);
  if (response && response.ok) {
    await recordRecent(url, filename || null);
    await bumpBadge();
    return true;
  }
  return false;
}

// Capture baseline: only downloads started after session began
// auto-capture; guards Chrome restore re-fires. 30s grace keeps waking
// download capturable.
async function initCaptureBaseline() {
  try {
    if (!api.storage.session) return;
    const stored = await api.storage.session.get({ pdmBaselineAt: 0 });
    if (!stored.pdmBaselineAt) {
      await api.storage.session.set({ pdmBaselineAt: Date.now() - 30000 });
    }
  } catch (e) { /* session storage unavailable; guard disabled */ }
}
initCaptureBaseline();

async function startedBeforeBaseline(item) {
  try {
    if (!api.storage.session) return false;
    const stored = await api.storage.session.get({ pdmBaselineAt: 0 });
    if (!stored.pdmBaselineAt) return false;
    const started = item.startTime ? Date.parse(item.startTime) : NaN;
    return !Number.isNaN(started) && started < stored.pdmBaselineAt;
  } catch (e) {
    return false;
  }
}

// Downloads restarted by the fallback below must not be re-captured.
async function isFallbackDownload(url) {
  try {
    const stored = await api.storage.local.get({ fallbackUrls: [] });
    const now = Date.now();
    return (stored.fallbackUrls || []).some(
      (entry) => entry.url === url && now - entry.at < 600000
    );
  } catch (e) {
    return false;
  }
}

async function markFallbackDownload(url) {
  try {
    const stored = await api.storage.local.get({ fallbackUrls: [] });
    const now = Date.now();
    const list = (stored.fallbackUrls || []).filter((entry) => now - entry.at < 600000);
    list.push({ url, at: now });
    await api.storage.local.set({ fallbackUrls: list });
  } catch (e) { /* storage unavailable; worst case the download is re-captured */ }
}

function baseName(path) {
  const parts = String(path).split(/[\\/]/).filter(Boolean);
  return parts.length ? parts[parts.length - 1] : undefined;
}

function isPartialFilename(name) {
  return !!name && /\.(crdownload|part|download)$/i.test(name);
}

// Legacy fallback: captured downloads that PDM failed to deliver are
// restarted as ordinary browser downloads.
async function pollFailures() {
  const response = await sendToPdm({ type: "failures" });
  const failures = (response && response.failures) || [];
  for (const failure of failures) {
    const url = (failure && failure.url) || "";
    if (!/^https?:\/\//i.test(url)) continue;
    await markFallbackDownload(url);
    try {
      const options = { url, saveAs: false };
      const filename = failure.filename ? baseName(failure.filename) : undefined;
      if (filename) options.filename = filename;
      await api.downloads.download(options);
    } catch (e) {
      console.warn("[PDM] fallback restart failed:", e && e.message ? e.message : e);
    }
  }
}

try {
  if (api.alarms) {
    api.alarms.create("pdm-failure-poll", { periodInMinutes: 0.5 });
    api.alarms.onAlarm.addListener(async (alarm) => {
      if (alarm.name === "pdm-failure-poll") await pollFailures();
    });
  }
} catch (e) { /* alarms unavailable; fallback polling disabled */ }

// Auto-capture: hand to PDM; cancel browser copy only after PDM
// accepts. Unreachable PDM leaves browser download continuing.
api.downloads.onCreated.addListener(async (item) => {
  try {
    const stored = await api.storage.local.get({ autoCapture: true });
    if (!stored.autoCapture) return;
    const url = item.url || "";
    if (!/^https?:\/\//i.test(url)) return;
    if (await isSitePaused(url, item.referrer || null)) return;
    if (await isFallbackDownload(url)) return;
    if (await startedBeforeBaseline(item)) return; // restored/pre-existing download
    const referer = item.referrer || null;
    const captured = await capture(url, item.filename || null, referer, item.bytesReceived || null);
    if (!captured) return; // leave the browser download running
    try {
      await api.downloads.cancel(item.id);
      // Keep partial files (.crdownload/.part) on disk: PDM resumes from
      // them. Erasing here would delete the bytes PDM needs.
      if (!isPartialFilename(item.filename)) {
        await api.downloads.erase({ id: item.id });
      }
    } catch (e) { /* already finished/removed */ }
  } catch (e) {
    console.warn("[PDM] capture failed:", e);
  }
});

// Right-click menus: send a specific link/media to PDM on demand.
api.runtime.onInstalled.addListener(() => {
  api.contextMenus.create({
    id: "pdm-link",
    title: "Download with PDM",
    contexts: ["link"],
  });
  api.contextMenus.create({
    id: "pdm-media",
    title: "Download with PDM",
    contexts: ["video", "audio", "image"],
  });
  api.contextMenus.create({
    id: "pdm-page-media",
    title: "Download all media with PDM",
    contexts: ["page"],
  });
});

// Shared with popup.js (keep identical): classify hits, carry filename
// hint + page referer for capture.
function collectMedia() {
  var out = [];
  var seen = {};
  var VIDEO = /\.(mp4|mkv|webm|mov|avi|m4v|wmv|flv|ts)(\?.*)?$/i;
  var AUDIO = /\.(mp3|wav|flac|aac|ogg|m4a|opus)(\?.*)?$/i;
  var IMAGE = /\.(jpg|jpeg|png|gif|webp|svg|bmp|ico|avif)(\?.*)?$/i;
  var FILE = /\.(zip|rar|7z|tar|gz|xz|zst|exe|msi|dmg|pkg|deb|rpm|iso|img|pdf|doc|docx|xls|xlsx|ppt|pptx|txt|csv|json|apk)(\?.*)?$/i;
  function kindFor(url, fallback) {
    var path = url.split(/[?#]/)[0];
    if (VIDEO.test(path)) return "video";
    if (AUDIO.test(path)) return "audio";
    if (IMAGE.test(path)) return "image";
    if (FILE.test(path)) return "file";
    return fallback;
  }
  function nameFor(url) {
    var path = url.split(/[?#]/)[0];
    var parts = path.split("/").filter(Boolean);
    if (!parts.length) return null;
    try { return decodeURIComponent(parts[parts.length - 1]); } catch (e) { return parts[parts.length - 1]; }
  }
  function add(raw, fallback) {
    if (out.length >= 50) return;
    try {
      var u = new URL(raw, location.href);
      if (!/^https?:$/.test(u.protocol) || seen[u.href]) return;
      seen[u.href] = 1;
      out.push({ url: u.href, kind: kindFor(u.href, fallback), filename: nameFor(u.href), referer: location.href });
    } catch (e) {}
  }
  document.querySelectorAll("video[src], audio[src], source[src]").forEach(function (el) {
    var tag = (el.tagName || "").toLowerCase();
    add(el.src || el.currentSrc, tag === "audio" ? "audio" : "video");
  });
  document.querySelectorAll("img[src]").forEach(function (el) {
    if ((el.naturalWidth || 0) >= 120 || (el.naturalHeight || 0) >= 80) add(el.src, "image");
  });
  document.querySelectorAll("a[href]").forEach(function (el) {
    var href = el.getAttribute("href") || "";
    if (el.hasAttribute("download") || FILE.test(href) || VIDEO.test(href) || AUDIO.test(href)) add(el.href, "file");
  });
  return out;
}

async function captureMediaFromTab(tabId, referer) {
  let results;
  try {
    results = await api.scripting.executeScript({ target: { tabId }, func: collectMedia });
  } catch (e) {
    console.warn("[PDM] could not scan page media:", e && e.message ? e.message : e);
    return 0;
  }
  const items = (results && results[0] && results[0].result) || [];
  let sent = 0;
  for (const item of items) {
    if (await capture(item.url, item.filename || null, item.referer || referer || null)) sent += 1;
  }
  return sent;
}

api.contextMenus.onClicked.addListener(async (info) => {
  if (info.menuItemId === "pdm-page-media") {
    await captureMediaFromTab(info.tabId, info.pageUrl || null);
    return;
  }
  const url = info.linkUrl || info.srcUrl || null;
  await capture(url, null, info.pageUrl || null);
});
