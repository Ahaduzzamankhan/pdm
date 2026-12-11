const api = globalThis.browser || chrome;
const HOST = "app.pdm.desktop";

const toggle = document.getElementById("auto-capture");
const box = document.getElementById("auto-box");
const status = document.getElementById("status");
const panel = document.getElementById("media-panel");
const chipsBox = document.getElementById("filter-chips");
const listBox = document.getElementById("media-list");
const sendBtn = document.getElementById("send-btn");
const countEl = document.getElementById("sel-count");

let mediaItems = [];
let activeFilter = "all";
const selected = new Set();
const sentIdx = new Set();

async function refreshToggle() {
  const stored = await api.storage.local.get({ autoCapture: true });
  toggle.checked = !!stored.autoCapture;
  box.classList.toggle("on", toggle.checked);
  box.textContent = toggle.checked ? "✓" : "";
}

async function clearBadge() {
  try {
    await api.storage.local.set({ captured: 0 });
    if (api.action && api.action.setBadgeText) {
      await api.action.setBadgeText({ text: "" });
    }
  } catch (e) { /* cosmetic */ }
}

async function ping() {
  try {
    const response = await api.runtime.sendNativeMessage(HOST, { type: "ping" });
    if (response && response.ok) {
      status.innerHTML = '<span class="ok">●</span> PDM connected';
      return;
    }
    throw new Error("bad response");
  } catch (e) {
    status.innerHTML = '<span class="bad">●</span> PDM not connected — open PDM → Settings → Browser → Install browser host';
  }
}

document.querySelector(".toggle-row").addEventListener("click", async (event) => {
  event.preventDefault();
  const next = !toggle.checked;
  toggle.checked = next;
  box.classList.toggle("on", next);
  box.textContent = next ? "✓" : "";
  await api.storage.local.set({ autoCapture: next });
});

document.getElementById("open-pdm").addEventListener("click", async () => {
  try {
    await api.runtime.sendNativeMessage(HOST, { type: "open" });
    status.innerHTML = '<span class="ok">●</span> PDM opening…';
  } catch (e) {
    status.innerHTML = '<span class="bad">●</span> PDM not connected — see setup tip below';
  }
});

// Shared with background.js (context-menu "download all media"): keep the
// two copies identical. Classifies each hit (video/audio/image/file) and
// carries a filename hint + page referer for the capture payload.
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

async function cookiesForUrl(url) {
  try {
    const cookies = await api.cookies.getAll({ url });
    if (!cookies || cookies.length === 0) return null;
    return cookies.map((c) => c.name + "=" + c.value).join("; ");
  } catch (e) {
    return null;
  }
}

const FILTERS = [
  ["all", "All"],
  ["video", "Video"],
  ["audio", "Audio"],
  ["image", "Images"],
  ["file", "Files"],
];

function hostOf(url) {
  try { return new URL(url).hostname; } catch (e) { return ""; }
}

function renderChips() {
  chipsBox.textContent = "";
  for (const [key, label] of FILTERS) {
    const n = key === "all" ? mediaItems.length : mediaItems.filter((i) => i.kind === key).length;
    const chip = document.createElement("button");
    chip.className = "chip" + (activeFilter === key ? " on" : "");
    chip.textContent = label + " (" + n + ")";
    chip.addEventListener("click", () => {
      activeFilter = key;
      renderChips();
      renderList();
    });
    chipsBox.appendChild(chip);
  }
}

function visibleIndexes() {
  const out = [];
  mediaItems.forEach((item, i) => {
    if (activeFilter === "all" || item.kind === activeFilter) out.push(i);
  });
  return out;
}

function renderList() {
  listBox.textContent = "";
  const visible = visibleIndexes();
  if (!visible.length) {
    const empty = document.createElement("div");
    empty.className = "media-empty";
    empty.textContent = mediaItems.length ? "Nothing in this category." : "No media or files found on this page.";
    listBox.appendChild(empty);
  }
  for (const i of visible) {
    const item = mediaItems[i];
    const row = document.createElement("label");
    row.className = "media-row" + (sentIdx.has(i) ? " sent" : "");
    row.title = item.url;

    const check = document.createElement("input");
    check.type = "checkbox";
    check.checked = selected.has(i);
    check.disabled = sentIdx.has(i);
    check.addEventListener("change", () => {
      if (check.checked) selected.add(i);
      else selected.delete(i);
      updateSendState();
    });

    const dot = document.createElement("span");
    dot.className = "dot " + item.kind;

    const fname = document.createElement("span");
    fname.className = "fname";
    fname.textContent = item.filename || item.url;

    const host = document.createElement("span");
    host.className = "fhost";
    host.textContent = hostOf(item.url);

    row.append(check, dot, fname, host);
    listBox.appendChild(row);
  }
  updateSendState();
}

function updateSendState() {
  const n = selected.size;
  sendBtn.disabled = n === 0;
  sendBtn.textContent = n === 0 ? "Send to PDM" : "Send " + n + " to PDM";
  countEl.textContent = n === 0 ? "" : n + " selected";
}

document.getElementById("select-all").addEventListener("click", () => {
  for (const i of visibleIndexes()) {
    if (!sentIdx.has(i)) selected.add(i);
  }
  renderList();
});

document.getElementById("select-none").addEventListener("click", () => {
  selected.clear();
  renderList();
});

document.getElementById("scan-btn").addEventListener("click", async () => {
  const btn = document.getElementById("scan-btn");
  btn.disabled = true;
  const original = btn.textContent;
  btn.textContent = "Scanning…";
  try {
    const [tab] = await api.tabs.query({ active: true, currentWindow: true });
    if (!tab || !tab.id) throw new Error("no active tab");
    const results = await api.scripting.executeScript({ target: { tabId: tab.id }, func: collectMedia });
    mediaItems = (results && results[0] && results[0].result) || [];
    selected.clear();
    sentIdx.clear();
    activeFilter = "all";
    // Preselect everything unsent so "Send" works in one click; the user
    // can untick freely before sending.
    mediaItems.forEach((_, i) => selected.add(i));
    panel.hidden = false;
    renderChips();
    renderList();
    status.innerHTML =
      '<span class="ok">●</span> Found ' + mediaItems.length + " item(s) on this page";
  } catch (e) {
    panel.hidden = false;
    mediaItems = [];
    renderChips();
    renderList();
    status.innerHTML = '<span class="bad">●</span> Could not scan this page (browser/extension pages are off-limits)';
  } finally {
    btn.disabled = false;
    btn.textContent = original;
  }
});

sendBtn.addEventListener("click", async () => {
  if (selected.size === 0) return;
  sendBtn.disabled = true;
  const targets = Array.from(selected);
  let sent = 0;
  for (const i of targets) {
    const item = mediaItems[i];
    if (!item) continue;
    try {
      const response = await api.runtime.sendNativeMessage(HOST, {
        type: "capture",
        url: item.url,
        filename: item.filename || null,
        referer: item.referer || null,
        cookies: await cookiesForUrl(item.url),
      });
      if (response && response.ok) {
        sent += 1;
        sentIdx.add(i);
        selected.delete(i);
      }
    } catch (e) { /* counted below via sent */ }
    renderList();
  }
  status.innerHTML =
    (sent > 0 ? '<span class="ok">●</span> Sent ' : '<span class="bad">●</span> Sent 0 — ') +
    sent + " item(s) to PDM";
  if (sent > 0) {
    try {
      const stored = await api.storage.local.get({ captured: 0 });
      await api.storage.local.set({ captured: (stored.captured || 0) + sent });
    } catch (e) { /* cosmetic */ }
  }
  renderList();
});

refreshToggle();
ping();
clearBadge();
