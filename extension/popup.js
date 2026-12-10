const api = globalThis.browser || chrome;
const HOST = "app.pdm.desktop";

const toggle = document.getElementById("auto-capture");
const box = document.getElementById("auto-box");
const status = document.getElementById("status");

async function refreshToggle() {
  const stored = await api.storage.local.get({ autoCapture: true });
  toggle.checked = !!stored.autoCapture;
  box.classList.toggle("on", toggle.checked);
  box.textContent = toggle.checked ? "✓" : "";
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

function collectMedia() {
  var out = [];
  var seen = {};
  var FILE_EXT = /\.(zip|rar|7z|tar|gz|xz|zst|exe|msi|dmg|pkg|deb|rpm|iso|img|pdf|doc|docx|xls|xlsx|ppt|pptx|mp3|wav|flac|aac|ogg|m4a|mp4|mkv|webm|mov|avi|jpg|jpeg|png|gif|webp|svg|txt|csv|json|apk)(\?.*)?$/i;
  function add(raw, kind) {
    if (out.length >= 50) return;
    try {
      var u = new URL(raw, location.href);
      if (!/^https?:$/.test(u.protocol) || seen[u.href]) return;
      seen[u.href] = 1;
      out.push({ url: u.href, kind: kind });
    } catch (e) {}
  }
  document.querySelectorAll('video[src], audio[src], source[src]').forEach(function (el) { add(el.src, 'media'); });
  document.querySelectorAll('img[src]').forEach(function (el) {
    if ((el.naturalWidth || 0) >= 120 || (el.naturalHeight || 0) >= 80) add(el.src, 'image');
  });
  document.querySelectorAll('a[href]').forEach(function (el) {
    if (el.hasAttribute('download') || FILE_EXT.test(el.getAttribute('href') || '')) add(el.href, 'link');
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

document.getElementById("grab-all").addEventListener("click", async () => {
  try {
    const [tab] = await api.tabs.query({ active: true, currentWindow: true });
    if (!tab || !tab.id) throw new Error("no active tab");
    const results = await api.scripting.executeScript({ target: { tabId: tab.id }, func: collectMedia });
    const items = (results && results[0] && results[0].result) || [];
    let sent = 0;
    for (const item of items) {
      const response = await api.runtime.sendNativeMessage(HOST, {
        type: "capture",
        url: item.url,
        filename: null,
        referer: tab.url || null,
        cookies: await cookiesForUrl(item.url),
      });
      if (response && response.ok) sent += 1;
    }
    status.innerHTML = '<span class="ok">●</span> Sent ' + sent + " item(s) to PDM";
  } catch (e) {
    status.innerHTML = '<span class="bad">●</span> Could not scan this page for media';
  }
});

refreshToggle();
ping();
