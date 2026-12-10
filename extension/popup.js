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

refreshToggle();
ping();
