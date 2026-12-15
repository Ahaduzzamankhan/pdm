/**
 * Landing-page behaviour, bundled by Astro (loaded as a module script):
 * 1. Theme toggle (stored choice wins, otherwise follow the OS).
 * 2. Product Hunt banner (appears after 2s, dismissible).
 * 3. OS/arch-aware download buttons driven by the latest GitHub release.
 * Element ids are part of the contract with the .astro components.
 */

const REPO = "Ahaduzzamankhan/pdm";
const RELEASES = `https://github.com/${REPO}/releases/latest`;

// ---------------------------------------------------------------- theme
const root = document.documentElement;
const moonIcon = document.getElementById("theme-icon-moon");
const sunIcon = document.getElementById("theme-icon-sun");

function applyTheme(theme: string): void {
  root.setAttribute("data-theme", theme);
  if (moonIcon) moonIcon.style.display = theme === "dark" ? "" : "none";
  if (sunIcon) sunIcon.style.display = theme === "dark" ? "none" : "";
}
// The inline head script already set data-theme before first paint.
applyTheme(root.getAttribute("data-theme") ?? "dark");

document.getElementById("theme-toggle")?.addEventListener("click", () => {
  const next = root.getAttribute("data-theme") === "dark" ? "light" : "dark";
  try {
    localStorage.setItem("pdm-theme", next);
  } catch {
    /* storage unavailable (private mode) — theme still applies */
  }
  applyTheme(next);
});

// ------------------------------------------------------- Product Hunt
// Show only after the visitor has scrolled past the hero (or after 20s) so
// it never covers the download buttons, and never again once dismissed.
const phBanner = document.getElementById("ph-banner");
const phDismissed = ((): boolean => {
  try {
    return localStorage.getItem("pdm-ph-dismissed") === "1";
  } catch {
    return false;
  }
})();
if (phBanner && !phDismissed) {
  let phShown = false;
  const showPh = (): void => {
    if (!phShown) {
      phShown = true;
      phBanner.classList.add("show");
    }
  };
  const onPhScroll = (): void => {
    if (window.scrollY > 480) {
      showPh();
      window.removeEventListener("scroll", onPhScroll);
    }
  };
  window.addEventListener("scroll", onPhScroll, { passive: true });
  window.setTimeout(showPh, 20000);
}
document.getElementById("ph-close")?.addEventListener("click", () => {
  phBanner?.classList.remove("show");
  try {
    localStorage.setItem("pdm-ph-dismissed", "1");
  } catch {
    /* storage unavailable — dismissal lasts for this view only */
  }
});

// ------------------------------------------------------------- downloads
interface ReleaseAsset {
  name: string;
  size: number;
  browser_download_url: string;
}
interface Release {
  tag_name?: string;
  prerelease?: boolean;
  assets?: ReleaseAsset[];
}

let releaseData: Release | null = null;
let arch: string | null = null;

function detectOs(): string | null {
  const ua = navigator.userAgent || "";
  const platform = (navigator.platform || "").toLowerCase();
  if (/win/i.test(platform) || /windows/i.test(ua)) return "windows";
  if (/mac/i.test(platform) || /macintosh|mac os x/i.test(ua)) return "macos";
  if (/linux/i.test(platform) || /linux/i.test(ua)) return "linux";
  return null;
}
const os = detectOs();

function fmtSize(bytes: number | undefined): string {
  if (!bytes) return "";
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let i = 0;
  while (value >= 1024 && i < units.length - 1) {
    value /= 1024;
    i++;
  }
  return ` · ${value.toFixed(value >= 100 || i === 0 ? 0 : 1)} ${units[i]}`;
}

// ------------------------------------------------- all-variants download grid
// Fills the Downloads section cards from the latest release assets so every
// binary variant (installers, portable archives, raw executables for all
// platforms/architectures) is downloadable straight from the page.
function renderAllDownloads(): void {
  const host = document.getElementById("all-downloads");
  const assets = releaseData?.assets ?? [];
  if (!host || !assets.length) return;
  const isVerify = (name: string): boolean =>
    /checksums\.txt$/i.test(name) ||
    /update-manifest\.json$/i.test(name) ||
    /installer-manifest/i.test(name);
  const groupOf = (name: string): string => {
    if (/browser-extension/i.test(name) || /native-host/i.test(name))
      return "extras";
    if (/windows/i.test(name)) return "windows";
    if (/macos/i.test(name)) return "macos";
    if (/linux/i.test(name)) return "linux";
    return "extras";
  };
  const kindOf = (name: string): string => {
    if (/setup/i.test(name)) return "Setup";
    if (/\.msi$/i.test(name)) return "MSI installer";
    if (/portable.*\.zip$/i.test(name)) return "Portable zip";
    if (/\.deb$/i.test(name)) return "Debian package";
    if (/\.rpm$/i.test(name)) return "RPM";
    if (/\.appimage$/i.test(name)) return "AppImage";
    if (/\.tar\.zst$/i.test(name)) return "Portable archive";
    if (/\.dmg$/i.test(name)) return "DMG";
    if (/\.pkg$/i.test(name)) return "PKG";
    if (/\.zip$/i.test(name)) return "Zip";
    return "Binary";
  };
  const isSuggested = (name: string): boolean => {
    if (os === "windows") return /windows-x86_64-setup/i.test(name);
    if (os === "macos")
      return arch === "x86_64"
        ? /macos-x86_64.*\.dmg$/i.test(name)
        : /macos-aarch64.*\.dmg$/i.test(name);
    if (os === "linux") return /linux.*\.deb$/i.test(name);
    return false;
  };
  const groups = new Map<string, ReleaseAsset[]>();
  for (const asset of assets) {
    if (isVerify(asset.name)) continue;
    const g = groupOf(asset.name);
    const list = groups.get(g) ?? [];
    list.push(asset);
    groups.set(g, list);
  }
  host.querySelectorAll<HTMLElement>("[data-group]").forEach((box) => {
    const g = box.dataset.group ?? "";
    const list = groups.get(g) ?? [];
    box.textContent = "";
    const countEl = host.querySelector(`[data-count-for="${g}"]`);
    if (countEl) {
      countEl.textContent = `${list.length} file${list.length === 1 ? "" : "s"}`;
    }
    for (const asset of list) {
      const suggested = isSuggested(asset.name);
      const row = document.createElement("a");
      row.className = suggested ? "dl-file suggested" : "dl-file";
      row.href = asset.browser_download_url;
      const fname = document.createElement("span");
      fname.className = "fname";
      fname.textContent = asset.name;
      fname.title = asset.name;
      const kind = document.createElement("span");
      kind.className = "fkind";
      kind.textContent = kindOf(asset.name) + fmtSize(asset.size);
      const get = document.createElement("span");
      get.className = "fget";
      get.textContent = suggested ? "Recommended" : "Download";
      row.append(fname, kind, get);
      box.appendChild(row);
    }
    if (!list.length) {
      const empty = document.createElement("span");
      empty.className = "fname";
      empty.textContent = "See GitHub releases";
      box.appendChild(empty);
    }
  });
  if (os) {
    const detected = host
      .querySelector(`[data-group="${os}"]`)
      ?.closest(".dl-card");
    detected?.classList.add("detected");
  }
  const sums = assets.find((a) => /checksums\.txt$/i.test(a.name));
  const sumsLink = document.getElementById(
    "dl-checksums-link",
  ) as HTMLAnchorElement | null;
  if (sumsLink && sums) sumsLink.href = sums.browser_download_url;
}

function renderDownloads(): void {
  const assets = releaseData?.assets ?? [];
  const find = (test: (a: ReleaseAsset) => boolean): ReleaseAsset | null =>
    assets.find(test) ?? null;
  const byKey = {
    // Architecture must be part of every Windows match: the release ships
    // both x86_64 and ARM64 installers, and a bare /setup/ match returns
    // whichever the API lists first (arm64) for everyone.
    windowsSetup: find(
      (a) =>
        /windows/i.test(a.name) &&
        /x86_64/i.test(a.name) &&
        /setup/i.test(a.name),
    ),
    windowsSetupArm: find(
      (a) =>
        /windows/i.test(a.name) &&
        /arm64/i.test(a.name) &&
        /setup/i.test(a.name),
    ),
    windowsPortable: find(
      (a) =>
        /windows/i.test(a.name) &&
        /x86_64/i.test(a.name) &&
        /\.exe$/i.test(a.name) &&
        !/setup/i.test(a.name),
    ),
    windowsPortableArm: find(
      (a) =>
        /windows/i.test(a.name) &&
        /arm64/i.test(a.name) &&
        /portable/i.test(a.name),
    ),
    windowsMsi: find(
      (a) =>
        /windows/i.test(a.name) &&
        /x86_64/i.test(a.name) &&
        /\.msi$/i.test(a.name),
    ),
    windowsMsiArm: find(
      (a) =>
        /windows/i.test(a.name) &&
        /arm64/i.test(a.name) &&
        /\.msi$/i.test(a.name),
    ),
    linux:
      find((a) => /linux/i.test(a.name) && /\.deb$/i.test(a.name)) ||
      find((a) => /linux/i.test(a.name) && /x86_64/i.test(a.name)),
    macosArm:
      find(
        (a) =>
          /macos/i.test(a.name) && /aarch64/i.test(a.name) && /\.dmg$/i.test(a.name),
      ) || find((a) => /macos/i.test(a.name) && /aarch64/i.test(a.name)),
    macosIntel:
      find(
        (a) =>
          /macos/i.test(a.name) && /x86_64/i.test(a.name) && /\.dmg$/i.test(a.name),
      ) || find((a) => /macos/i.test(a.name) && /x86_64/i.test(a.name)),
  };

  const primary = document.getElementById("dl-primary") as HTMLAnchorElement | null;
  const primaryLabel = document.getElementById("dl-primary-label");
  const primarySub = document.getElementById("dl-primary-sub");
  const others = document.getElementById("dl-others");
  const othersLabel = document.getElementById("dl-other-label");
  if (!primary || !primaryLabel || !primarySub || !others || !othersLabel) return;
  others.textContent = "";

  let primaryAsset: ReleaseAsset | null = null;
  let primaryText = "Download PDM";
  let primaryDetail = "Windows · Linux · macOS";
  const otherLinks: { label: string; asset: ReleaseAsset | null }[] = [];
  const addOther = (label: string, asset: ReleaseAsset | null) =>
    otherLinks.push({ label, asset });

  if (os === "linux") {
    primaryAsset = byKey.linux;
    primaryText = "Download for Linux";
    primaryDetail =
      (primaryAsset && /\.deb$/i.test(primaryAsset.name)
        ? "Debian package · x86_64"
        : "Binary · x86_64 · chmod +x") + fmtSize(primaryAsset?.size);
    addOther("Windows installer (x86_64)", byKey.windowsSetup);
    addOther("Windows installer (ARM64)", byKey.windowsSetupArm);
    addOther("Windows portable (x86_64)", byKey.windowsPortable);
    addOther("Windows portable (ARM64)", byKey.windowsPortableArm);
    addOther("Windows MSI (x86_64)", byKey.windowsMsi);
    addOther("Windows MSI (ARM64)", byKey.windowsMsiArm);
    addOther("macOS (Apple silicon)", byKey.macosArm);
    addOther("macOS (Intel)", byKey.macosIntel);
  } else if (os === "macos") {
    const intel = arch === "x86_64";
    primaryAsset = intel
      ? byKey.macosIntel || byKey.macosArm
      : byKey.macosArm || byKey.macosIntel;
    primaryText = "Download for macOS";
    primaryDetail =
      (intel ? "Intel · x86_64" : "Apple silicon · ARM64") +
      fmtSize(primaryAsset?.size);
    addOther(
      intel ? "macOS (Apple silicon)" : "macOS (Intel)",
      intel ? byKey.macosArm : byKey.macosIntel,
    );
    addOther("Windows installer (x86_64)", byKey.windowsSetup);
    addOther("Windows installer (ARM64)", byKey.windowsSetupArm);
    addOther("Windows MSI (x86_64)", byKey.windowsMsi);
    addOther("Windows MSI (ARM64)", byKey.windowsMsiArm);
    addOther("Linux", byKey.linux);
  } else {
    // Windows, and the safe default for unknown platforms. Prefer the
    // visitor's detected architecture; default to x86_64. The label always
    // reflects the asset actually selected.
    const arm = arch === "aarch64";
    primaryAsset = arm
      ? byKey.windowsSetupArm || byKey.windowsSetup
      : byKey.windowsSetup || byKey.windowsSetupArm;
    primaryText = "Download for Windows";
    const primaryArch =
      primaryAsset && /arm64/i.test(primaryAsset.name) ? "ARM64" : "x86_64";
    primaryDetail =
      (primaryAsset && /portable/i.test(primaryAsset.name)
        ? "Portable zip"
        : "Setup installer") +
      ` · ${primaryArch}` +
      fmtSize(primaryAsset?.size);
    addOther(
      arm ? "Windows installer (x86_64)" : "Windows installer (ARM64)",
      arm ? byKey.windowsSetup : byKey.windowsSetupArm,
    );
    if (byKey.windowsPortable && byKey.windowsPortable !== primaryAsset) {
      addOther("Windows portable (x86_64)", byKey.windowsPortable);
    }
    if (byKey.windowsPortableArm && byKey.windowsPortableArm !== primaryAsset) {
      addOther("Windows portable (ARM64)", byKey.windowsPortableArm);
    }
    addOther(
      arm ? "Windows MSI (x86_64)" : "Windows MSI (ARM64)",
      arm ? byKey.windowsMsi : byKey.windowsMsiArm,
    );
    addOther("Linux", byKey.linux);
    addOther("macOS (Apple silicon)", byKey.macosArm);
    addOther("macOS (Intel)", byKey.macosIntel);
  }

  // Latest-release tag follows the primary button too.
  const tag = releaseData?.tag_name ?? "";
  if (tag && !primaryDetail.includes(tag)) primaryDetail += ` · ${tag}`;
  // Direct asset URL: clicking downloads the file in this page.
  primary.href = primaryAsset?.browser_download_url ?? RELEASES;
  primaryLabel.textContent = primaryText;
  primarySub.textContent = primaryDetail;

  const hint = document.getElementById("os-hint");
  if (hint && os) hint.textContent = `detected: ${os}${arch ? ` / ${arch}` : ""}`;

  const visible = otherLinks.filter(
    (entry): entry is { label: string; asset: ReleaseAsset } =>
      entry.asset !== null && entry.asset !== primaryAsset,
  );
  if (visible.length) {
    othersLabel.hidden = false;
    for (const entry of visible) {
      const a = document.createElement("a");
      a.href = entry.asset.browser_download_url;
      a.textContent = entry.label + fmtSize(entry.asset.size);
      others.appendChild(a);
    }
  } else {
    othersLabel.hidden = true;
  }
  renderAllDownloads();
}

function applyVersion(tag: string | undefined): void {
  if (!tag) return;
  const chip = document.getElementById("version-chip");
  const foot = document.getElementById("foot-version");
  const note = document.getElementById("release-note");
  if (chip) chip.textContent = tag;
  if (foot) foot.textContent = tag;
  if (note) note.textContent = `Latest: ${tag}`;
  try {
    localStorage.setItem("pdm-latest-version", tag);
  } catch {
    /* ignore */
  }
}

// Show the last known latest version instantly (cached), then refresh
// from the GitHub API so the page always tracks the newest release.
try {
  const cachedTag = localStorage.getItem("pdm-latest-version");
  if (cachedTag) applyVersion(cachedTag);
} catch {
  /* ignore */
}

renderDownloads();

interface NavigatorUAData {
  getHighEntropyValues: (
    hints: string[],
  ) => Promise<{ architecture?: string }>;
}
const uaData = (navigator as Navigator & { userAgentData?: NavigatorUAData })
  .userAgentData;
uaData
  ?.getHighEntropyValues(["architecture"])
  .then((data) => {
    arch =
      data.architecture === "x86"
        ? "x86_64"
        : data.architecture === "arm"
          ? "aarch64"
          : null;
    renderDownloads();
  })
  .catch(() => {
    /* architecture hint unavailable */
  });

let retried = false;
function hasDesktopBinaries(release: Release): boolean {
  return (release.assets ?? []).some((a) =>
    /windows.*(setup|\.msi$|portable)/i.test(a.name),
  );
}
function fetchLatest(): void {
  const headers = { Accept: "application/vnd.github+json" };
  fetch(`https://api.github.com/repos/${REPO}/releases/latest`, { headers })
    .then((res) => {
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      return res.json() as Promise<Release>;
    })
    .then(async (release) => {
      // A non-desktop release (e.g. an Android-only release) marked
      // "Latest" must not hide the desktop binaries: fall back to the
      // newest full release that actually carries them.
      if (!hasDesktopBinaries(release)) {
        try {
          const res = await fetch(
            `https://api.github.com/repos/${REPO}/releases?per_page=30`,
            { headers },
          );
          if (res.ok) {
            const list = (await res.json()) as Release[];
            const desktop = list.find(
              (r) => !r.prerelease && hasDesktopBinaries(r),
            );
            if (desktop) release = desktop;
          }
        } catch {
          /* keep the /latest payload */
        }
      }
      releaseData = release;
      applyVersion(release.tag_name);
      renderDownloads();
    })
    .catch(() => {
      // Keep the cached version; retry once shortly (rate limits reset).
      if (!retried) {
        retried = true;
        window.setTimeout(fetchLatest, 3000);
      }
    });
}
fetchLatest();

// ------------------------------------------- development-build warning
// PDM is pre-1.0, so every app download (primary button, other-platform
// links, and the all-variants grid) first shows a warning popup. Proceed
// replays the original click; Cancel / Esc / overlay dismisses it.
const DEV_WARN_SELECTOR = "#dl-primary, #dl-others a, .dl-file";
let devWarnOverlay: HTMLDivElement | null = null;
let devWarnAnchor: HTMLAnchorElement | null = null;

function closeDevWarn(): void {
  devWarnOverlay?.classList.remove("show");
  document.body.classList.remove("dev-warn-open");
  const anchor = devWarnAnchor;
  devWarnAnchor = null;
  anchor?.focus({ preventScroll: true });
}

function proceedDevWarn(): void {
  const anchor = devWarnAnchor;
  if (!anchor) {
    closeDevWarn();
    return;
  }
  closeDevWarn();
  // Replay the click; the interceptor below lets this one through.
  anchor.dataset.devWarnPassed = "1";
  anchor.click();
}

function buildDevWarn(): HTMLDivElement {
  const overlay = document.createElement("div");
  overlay.className = "dev-warn-overlay";
  overlay.innerHTML = `
    <div class="dev-warn" role="dialog" aria-modal="true"
         aria-labelledby="dev-warn-title" aria-describedby="dev-warn-desc">
      <div class="dev-warn-icon" aria-hidden="true">
        <svg width="20" height="20" viewBox="0 0 24 24" fill="none"
             stroke="currentColor" stroke-width="2" stroke-linecap="round"
             stroke-linejoin="round">
          <path d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z"/>
          <path d="M12 9v4M12 17h.01"/>
        </svg>
      </div>
      <h2 id="dev-warn-title">Development build</h2>
      <p id="dev-warn-desc">
        PDM is still in development. You're about to download a pre-1.0
        development build — it may contain bugs, rough edges, and unsigned
        binaries. Proceed only if you want to try or test it.
      </p>
      <div class="dev-warn-file" id="dev-warn-file" hidden>
        <span id="dev-warn-filename"></span>
      </div>
      <div class="dev-warn-actions">
        <button type="button" class="dl-btn ghost" id="dev-warn-cancel">Cancel</button>
        <button type="button" class="dl-btn primary" id="dev-warn-proceed">Proceed</button>
      </div>
    </div>`;
  const cancelBtn = overlay.querySelector<HTMLButtonElement>("#dev-warn-cancel");
  const proceedBtn = overlay.querySelector<HTMLButtonElement>("#dev-warn-proceed");
  cancelBtn?.addEventListener("click", closeDevWarn);
  proceedBtn?.addEventListener("click", proceedDevWarn);
  overlay.addEventListener("click", (event) => {
    if (event.target === overlay) closeDevWarn();
  });
  overlay.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      closeDevWarn();
      return;
    }
    if (event.key === "Tab" && cancelBtn && proceedBtn) {
      // Keep focus inside the popup (only two buttons).
      if (event.shiftKey && document.activeElement === cancelBtn) {
        event.preventDefault();
        proceedBtn.focus();
      } else if (!event.shiftKey && document.activeElement === proceedBtn) {
        event.preventDefault();
        cancelBtn.focus();
      }
    }
  });
  document.body.appendChild(overlay);
  return overlay;
}

function openDevWarn(anchor: HTMLAnchorElement): void {
  if (!devWarnOverlay) devWarnOverlay = buildDevWarn();
  devWarnAnchor = anchor;
  const rawSegment = anchor.href.split("/").pop()?.split("?")[0] ?? "";
  let name = rawSegment;
  try {
    name = decodeURIComponent(rawSegment);
  } catch {
    /* keep the raw segment */
  }
  const fileBox = devWarnOverlay.querySelector<HTMLElement>("#dev-warn-file");
  const fileName = devWarnOverlay.querySelector<HTMLElement>("#dev-warn-filename");
  if (fileBox && fileName) {
    const showFile = name.includes(".");
    fileBox.hidden = !showFile;
    if (showFile) fileName.textContent = name;
  }
  document.body.classList.add("dev-warn-open");
  devWarnOverlay.classList.add("show");
  // Focus Cancel first: the safe choice gets initial focus.
  devWarnOverlay.querySelector<HTMLButtonElement>("#dev-warn-cancel")?.focus();
}

document.addEventListener("click", (event) => {
  const target = event.target as Element | null;
  const anchor = target?.closest?.(DEV_WARN_SELECTOR) as HTMLAnchorElement | null;
  if (!anchor) return;
  // Modified clicks (new tab/window) and already-confirmed replays pass.
  if (
    event.defaultPrevented ||
    event.button !== 0 ||
    event.metaKey ||
    event.ctrlKey ||
    event.shiftKey ||
    event.altKey
  ) {
    return;
  }
  if (anchor.dataset.devWarnPassed === "1") {
    anchor.dataset.devWarnPassed = "";
    return;
  }
  event.preventDefault();
  openDevWarn(anchor);
});

// ------------------------------------------------------ scroll reveal
// .reveal elements fade/slide in once when they enter the viewport.
// (CSS hides them only under .js, set pre-paint in the head.)
const revealEls = document.querySelectorAll<HTMLElement>(".reveal");
if ("IntersectionObserver" in window) {
  // Stagger: reveal queued elements one by one (cascade effect) instead of
  // all at once, so grids like the ten feature cards appear sequentially.
  const queue: HTMLElement[] = [];
  let timer: number | undefined;
  const flush = () => {
    timer = undefined;
    const next = queue.shift();
    if (!next) return;
    next.classList.add("in");
    if (queue.length) timer = window.setTimeout(flush, 110);
  };
  const observer = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (entry.isIntersecting) {
          queue.push(entry.target as HTMLElement);
          observer.unobserve(entry.target);
        }
      }
      if (queue.length && timer === undefined) {
        timer = window.setTimeout(flush, 30);
      }
    },
    { threshold: 0.12 },
  );
  for (const el of revealEls) observer.observe(el);
} else {
  for (const el of revealEls) el.classList.add("in");
}

// ------------------------------------------------- feature showcase
// Scroll-driven pinned sequence: the sticky stage shows one primary card
// at a time; scroll progress interpolates opacity / translateY / scale
// between neighbouring cards — smooth in both directions, tied to scroll
// position (no slideshow timing). Skipped under reduced-motion, where the
// section falls back to a plain stacked list (see global.css).
const showcase = document.getElementById("feat-showcase");
if (
  showcase &&
  !window.matchMedia("(prefers-reduced-motion: reduce)").matches &&
  window.matchMedia("(min-width: 761px)").matches &&
  window.matchMedia("(min-height: 561px)").matches
) {
  const track = showcase.querySelector<HTMLElement>(".feat-track");
  const slides = Array.from(
    showcase.querySelectorAll<HTMLElement>(".feat-slide"),
  );
  const dots = Array.from(
    showcase.querySelectorAll<HTMLButtonElement>(".feat-dot"),
  );
  if (track && slides.length > 1) {
    showcase.classList.add("on");
    const clamp01 = (v: number) => Math.min(1, Math.max(0, v));
    let ticking = false;
    let activeDot = -1;
    const render = () => {
      ticking = false;
      const total = track.offsetHeight - window.innerHeight;
      const p =
        total > 0
          ? clamp01(-track.getBoundingClientRect().top / total)
          : 0;
      const seg = p * (slides.length - 1);
      slides.forEach((slide, i) => {
        // Sharpened proximity: full opacity near the segment centre, short
        // crossfade right at each boundary (less ghost overlap).
        const near = clamp01((1 - Math.abs(seg - i) - 0.12) / 0.76);
        const eased = near * near * (3 - 2 * near);
        const ty = Math.max(-1, Math.min(1, seg - i)) * -26;
        slide.style.opacity = String(eased);
        slide.style.transform = `translateY(${ty.toFixed(1)}px) scale(${(0.965 + 0.035 * eased).toFixed(3)})`;
        slide.style.visibility = eased > 0.02 ? "visible" : "hidden";
      });
      const idx = Math.round(seg);
      if (idx !== activeDot) {
        activeDot = idx;
        dots.forEach((dot, i) => dot.classList.toggle("active", i === idx));
      }
    };
    const onScroll = () => {
      if (!ticking) {
        ticking = true;
        requestAnimationFrame(render);
      }
    };
    window.addEventListener("scroll", onScroll, { passive: true });
    window.addEventListener("resize", onScroll);
    for (const dot of dots) {
      dot.addEventListener("click", () => {
        const i = Number(dot.dataset.index ?? 0);
        const total = track.offsetHeight - window.innerHeight;
        const trackTop = track.getBoundingClientRect().top + window.scrollY;
        const y = trackTop + (total * i) / (slides.length - 1);
        window.scrollTo({ top: y, behavior: "smooth" });
      });
    }
    render();
  }
}

