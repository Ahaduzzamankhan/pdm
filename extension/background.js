// PDM background worker: capture browser downloads and hand them to the
// PDM native host (app.pdm.desktop), which queues them in the desktop app.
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

async function capture(url, filename, referer) {
  if (!url || !/^https?:\/\//i.test(url)) return false;
  const payload = {
    type: "capture",
    url: url,
    filename: filename || null,
    referer: referer || null,
    cookies: await cookiesFor(url),
  };
  const response = await sendToPdm(payload);
  if (response && response.ok) {
    await bumpBadge();
    return true;
  }
  return false;
}

// Auto-capture: cancel the browser download and give it to PDM instead.
api.downloads.onCreated.addListener(async (item) => {
  try {
    const stored = await api.storage.local.get({ autoCapture: true });
    if (!stored.autoCapture) return;
    const url = item.url || "";
    if (!/^https?:\/\//i.test(url)) return;
    const referer = item.referrer || null;
    try {
      await api.downloads.cancel(item.id);
      await api.downloads.erase({ id: item.id });
    } catch (e) { /* already finished/removed */ }
    await capture(url, item.filename || null, referer);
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
});

api.contextMenus.onClicked.addListener(async (info) => {
  const url = info.linkUrl || info.srcUrl || null;
  await capture(url, null, info.pageUrl || null);
});
