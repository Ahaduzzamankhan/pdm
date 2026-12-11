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
const phBanner = document.getElementById("ph-banner");
window.setTimeout(() => phBanner?.classList.add("show"), 2000);
document
  .getElementById("ph-close")
  ?.addEventListener("click", () => phBanner?.classList.remove("show"));

// ------------------------------------------------------------- downloads
interface ReleaseAsset {
  name: string;
  size: number;
  browser_download_url: string;
}
interface Release {
  tag_name?: string;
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
function fetchLatest(): void {
  fetch(`https://api.github.com/repos/${REPO}/releases/latest`, {
    headers: { Accept: "application/vnd.github+json" },
  })
    .then((res) => {
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      return res.json() as Promise<Release>;
    })
    .then((release) => {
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
  !window.matchMedia("(prefers-reduced-motion: reduce)").matches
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

// ------------------------------------------------- hero stream canvas (3D)
// Lightweight 2D-canvas visualisation behind the hero: 32 streams feed a
// wireframe file block split into 8 segments. One segment periodically
// stalls; donor streams split off to steal its remaining work, then it
// catches up. DPR capped at 1.5, paused while off-screen, and rendered as
// a single static frame under reduced-motion. No dependencies.
const heroCanvas = document.getElementById(
  "hero-canvas",
) as HTMLCanvasElement | null;
if (heroCanvas && heroCanvas.parentElement) {
  const ctx = heroCanvas.getContext("2d");
  const hero = heroCanvas.parentElement;
  if (ctx) {
    interface HeroPalette {
      stream: string;
      streamDim: string;
      blue: string;
      edge: string;
      faceTop: string;
      faceSide: string;
      grid: string;
    }
    const withAlpha = (hex: string, alpha: number): string => {
      const m = /^#([0-9a-f]{6})$/i.exec(hex.trim());
      if (!m) return hex;
      const n = parseInt(m[1], 16);
      return `rgba(${(n >> 16) & 255},${(n >> 8) & 255},${n & 255},${alpha})`;
    };
    const readPalette = (): HeroPalette => {
      const dark =
        document.documentElement.getAttribute("data-theme") !== "light";
      const primary =
        getComputedStyle(document.documentElement)
          .getPropertyValue("--primary")
          .trim() || "#2563eb";
      return dark
        ? {
            stream: "rgba(148,163,184,0.15)",
            streamDim: "rgba(148,163,184,0.05)",
            blue: primary,
            edge: "rgba(148,163,184,0.55)",
            faceTop: "rgba(148,163,184,0.10)",
            faceSide: "rgba(13,14,17,0.85)",
            grid: "rgba(148,163,184,0.32)",
          }
        : {
            stream: "rgba(100,116,139,0.16)",
            streamDim: "rgba(100,116,139,0.07)",
            blue: primary,
            edge: "rgba(100,116,139,0.55)",
            faceTop: "rgba(100,116,139,0.10)",
            faceSide: "rgba(243,244,246,0.88)",
            grid: "rgba(100,116,139,0.32)",
          };
    };
    let pal = readPalette();
    new MutationObserver(() => {
      pal = readPalette();
    }).observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme"],
    });
    const rand = (i: number, salt: number): number => {
      const x = Math.sin(i * 127.1 + salt * 311.7) * 43758.5453;
      return x - Math.floor(x);
    };
    interface Pt {
      x: number;
      y: number;
    }
    const SEG_COLS = 4;
    const SEG_ROWS = 2;
    const SEGMENTS = SEG_COLS * SEG_ROWS;
    const STREAMS = 32;
    let W = 0;
    let H = 0;
    let block = { x: 0, y: 0, w: 0, h: 0, ox: 0, oy: 0 };
    let sources: Pt[] = [];
    let targets: Pt[] = [];
    let segs: { x: number; y: number; w: number; h: number; cx: number; cy: number }[] = [];
    const progress: number[] = new Array(SEGMENTS).fill(0);
    const rates: number[] = Array.from(
      { length: SEGMENTS },
      (_, i) => 0.05 + rand(i, 7) * 0.045,
    );
    let stalled = -1;
    let stealUntil = 0;
    let stealFrom: number[] = [];
    let nextStallAt = performance.now() + 3200;
    let doneAt = 0;
    const bendOf = (i: number): number => (rand(i, 3) - 0.5) * 34;
    const bez = (p0: Pt, p1: Pt, t: number, bend: number): Pt => {
      const cxp = p0.x + (p1.x - p0.x) * 0.45;
      const cyp = p0.y + (p1.y - p0.y) * 0.45 + bend;
      const u = 1 - t;
      return {
        x: u * u * p0.x + 2 * u * t * cxp + t * t * p1.x,
        y: u * u * p0.y + 2 * u * t * cyp + t * t * p1.y,
      };
    };
    const layout = (): void => {
      W = hero.clientWidth;
      H = hero.clientHeight;
      const dpr = Math.min(window.devicePixelRatio || 1, 1.5);
      heroCanvas.width = Math.max(1, Math.round(W * dpr));
      heroCanvas.height = Math.max(1, Math.round(H * dpr));
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      const bw = Math.min(Math.max(W * 0.2, 140), 200);
      const bh = bw * 0.6;
      const maxBlockX = W - bw * 0.8 - 20;
      block = {
        x: Math.max(bw * 0.62, Math.min(W * 0.72, maxBlockX)),
        y: H * 0.46,
        w: bw,
        h: bh,
        ox: bw * 0.3,
        oy: -bh * 0.46,
      };
      const fx = block.x - bw / 2;
      const fy = block.y - bh / 2;
      segs = [];
      for (let r = 0; r < SEG_ROWS; r++) {
        for (let c = 0; c < SEG_COLS; c++) {
          segs.push({
            x: fx + (c * bw) / SEG_COLS,
            y: fy + (r * bh) / SEG_ROWS,
            w: bw / SEG_COLS,
            h: bh / SEG_ROWS,
            cx: fx + ((c + 0.5) * bw) / SEG_COLS,
            cy: fy + ((r + 0.5) * bh) / SEG_ROWS,
          });
        }
      }
      sources = Array.from({ length: STREAMS }, (_, i) => ({
        x: -16,
        y: H * 0.1 + (i / (STREAMS - 1)) * H * 0.8,
      }));
      targets = Array.from({ length: STREAMS }, (_, i) => {
        const s = segs[i % SEGMENTS];
        return {
          x: s.x + 3 + rand(i, 1) * Math.max(1, s.w - 6),
          y: s.cy + (rand(i, 2) - 0.5) * s.h * 0.6,
        };
      });
    };
    const poly = (pts: Pt[], fill: string): void => {
      ctx.beginPath();
      pts.forEach((p, i) => {
        if (i === 0) ctx.moveTo(p.x, p.y);
        else ctx.lineTo(p.x, p.y);
      });
      ctx.closePath();
      ctx.fillStyle = fill;
      ctx.fill();
      ctx.strokeStyle = pal.edge;
      ctx.lineWidth = 1;
      ctx.stroke();
    };
    const drawBlock = (): void => {
      const { x, y, w: bw, h: bh, ox, oy } = block;
      const fx = x - bw / 2;
      const fy = y - bh / 2;
      const fl: Pt = { x: fx, y: fy };
      const fr: Pt = { x: fx + bw, y: fy };
      const fbr: Pt = { x: fx + bw, y: fy + bh };
      const fbl: Pt = { x: fx, y: fy + bh };
      const bl: Pt = { x: fl.x + ox, y: fl.y + oy };
      const br: Pt = { x: fr.x + ox, y: fr.y + oy };
      const bbr: Pt = { x: fbr.x + ox, y: fbr.y + oy };
      const tbl: Pt = { x: fbl.x + ox, y: fbl.y + oy };
      poly([fl, bl, br, fr], pal.faceTop);
      poly([fl, fbl, tbl, bl], pal.faceSide);
      for (let i = 0; i < SEGMENTS; i++) {
        const s = segs[i];
        ctx.fillStyle = "rgba(148,163,184,0.05)";
        ctx.fillRect(s.x, s.y, s.w, s.h);
        if (progress[i] > 0) {
          ctx.fillStyle =
            i === stalled ? "rgba(148,163,184,0.22)" : withAlpha(pal.blue, 0.26);
          ctx.fillRect(s.x, s.y, Math.max(2, s.w * progress[i]), s.h);
        }
        ctx.strokeStyle = pal.grid;
        ctx.lineWidth = 1;
        ctx.strokeRect(s.x + 0.5, s.y + 0.5, s.w - 1, s.h - 1);
      }
      ctx.strokeStyle = pal.edge;
      ctx.beginPath();
      ctx.moveTo(fl.x, fl.y);
      ctx.lineTo(fr.x, fr.y);
      ctx.lineTo(fbr.x, fbr.y);
      ctx.lineTo(fbl.x, fbl.y);
      ctx.closePath();
      ctx.stroke();
      ctx.beginPath();
      ctx.moveTo(fr.x, fr.y);
      ctx.lineTo(br.x, br.y);
      ctx.lineTo(bbr.x, bbr.y);
      ctx.moveTo(fl.x, fl.y);
      ctx.lineTo(bl.x, bl.y);
      ctx.stroke();
    };
    const curvePath = (p0: Pt, p1: Pt, bend: number): void => {
      ctx.beginPath();
      for (let s = 0; s <= 20; s++) {
        const pt = bez(p0, p1, s / 20, bend);
        if (s === 0) ctx.moveTo(pt.x, pt.y);
        else ctx.lineTo(pt.x, pt.y);
      }
    };
    const drawStreams = (now: number): void => {
      const stealing = stalled >= 0 && now < stealUntil;
      for (let i = 0; i < STREAMS; i++) {
        const isStalled = i % SEGMENTS === stalled;
        const p0 = sources[i];
        const p1 = targets[i];
        const bend = bendOf(i);
        curvePath(p0, p1, bend);
        ctx.strokeStyle = isStalled ? pal.streamDim : pal.stream;
        ctx.lineWidth = 1;
        ctx.stroke();
        const speed = (0.22 + rand(i, 5) * 0.2) * (isStalled ? 0.12 : 1);
        for (let k = 0; k < 3; k++) {
          const t = ((now / 1000) * speed + k / 3 + rand(i, 6)) % 1;
          const pt = bez(p0, p1, t, bend);
          ctx.beginPath();
          ctx.arc(pt.x, pt.y, 1.5, 0, Math.PI * 2);
          ctx.fillStyle = isStalled
            ? "rgba(148,163,184,0.35)"
            : withAlpha(pal.blue, 0.6);
          ctx.fill();
        }
      }
      if (stealing) {
        const end: Pt = { x: segs[stalled].cx, y: segs[stalled].cy };
        for (const di of stealFrom) {
          const mid = bez(sources[di], targets[di], 0.55, bendOf(di));
          const bend = bendOf(di) * -0.5;
          curvePath(mid, end, bend);
          ctx.strokeStyle = withAlpha(pal.blue, 0.55);
          ctx.lineWidth = 1.4;
          ctx.stroke();
          for (let k = 0; k < 2; k++) {
            const t = ((now / 1000) * 0.55 + k / 2 + rand(di, 9)) % 1;
            const pt = bez(mid, end, t, bend);
            ctx.beginPath();
            ctx.arc(pt.x, pt.y, 2, 0, Math.PI * 2);
            ctx.fillStyle = withAlpha(pal.blue, 0.9);
            ctx.fill();
          }
        }
      }
    };
    const step = (now: number, dt: number): void => {
      for (let i = 0; i < SEGMENTS; i++) {
        if (i === stalled) {
          if (now < stealUntil) progress[i] = Math.min(1, progress[i] + dt * 0.3);
        } else {
          progress[i] = Math.min(1, progress[i] + dt * rates[i]);
        }
      }
      if (stalled >= 0 && now >= stealUntil) {
        stalled = -1;
        stealFrom = [];
        nextStallAt = now + 3200 + Math.random() * 2800;
      }
      if (stalled < 0 && now >= nextStallAt) {
        let cand = -1;
        let min = 2;
        for (let i = 0; i < SEGMENTS; i++) {
          if (progress[i] < 0.92 && progress[i] < min) {
            min = progress[i];
            cand = i;
          }
        }
        if (cand >= 0) {
          stalled = cand;
          const donors = [...Array(SEGMENTS).keys()]
            .filter((s) => s !== cand)
            .sort((a, b) => progress[b] - progress[a])
            .slice(0, 2);
          stealFrom = [];
          for (const s of donors) {
            for (let i = 0; i < STREAMS; i++) {
              if (i % SEGMENTS === s) {
                stealFrom.push(i);
                break;
              }
            }
          }
          stealUntil = now + 2000;
        }
      }
      if (progress.every((p) => p >= 1)) {
        if (!doneAt) doneAt = now;
        if (now - doneAt > 1400) {
          progress.fill(0);
          doneAt = 0;
          stalled = -1;
          stealFrom = [];
          nextStallAt = now + 2800;
        }
      } else {
        doneAt = 0;
      }
    };
    const drawFrame = (now: number): void => {
      ctx.clearRect(0, 0, W, H);
      drawStreams(now);
      drawBlock();
    };
    const reducedMotion = window.matchMedia(
      "(prefers-reduced-motion: reduce)",
    ).matches;
    layout();
    if (reducedMotion) {
      for (let i = 0; i < SEGMENTS; i++) progress[i] = 0.35 + i * 0.06;
      drawFrame(1200);
    } else {
      let raf = 0;
      let last = performance.now();
      let running = false;
      const frame = (now: number): void => {
        if (!running) {
          raf = 0;
          return;
        }
        raf = requestAnimationFrame(frame);
        const dt = Math.min(0.05, Math.max(0.001, (now - last) / 1000));
        last = now;
        step(now, dt);
        drawFrame(now);
      };
      const start = (): void => {
        if (!raf) {
          last = performance.now();
          raf = requestAnimationFrame(frame);
        }
      };
      new IntersectionObserver(
        (entries) => {
          running = entries.some((e) => e.isIntersecting);
          if (running) start();
        },
        { threshold: 0.02 },
      ).observe(hero);
      let resizeTimer: number | undefined;
      new ResizeObserver(() => {
        window.clearTimeout(resizeTimer);
        resizeTimer = window.setTimeout(layout, 120);
      }).observe(hero);
    }
  }
}

// ------------------------------------------------------------- 3D tilt cards
// Pointer-tracked rotateX/rotateY (rAF-throttled) for .tilt elements inside
// perspective containers; resets cleanly on leave. Skipped for touch and
// reduced-motion users.
const tiltFine =
  window.matchMedia("(hover: hover) and (pointer: fine)").matches &&
  !window.matchMedia("(prefers-reduced-motion: reduce)").matches;
function bindTilt(scope: ParentNode): void {
  if (!tiltFine) return;
  scope
    .querySelectorAll<HTMLElement>(".tilt:not([data-tilt-bound])")
    .forEach((el) => {
      el.dataset.tiltBound = "1";
    const max = Number(el.dataset.tilt || 6);
    let raf = 0;
    let rx = 0;
    let ry = 0;
    const apply = (): void => {
      raf = 0;
      el.style.transform = `rotateX(${rx.toFixed(2)}deg) rotateY(${ry.toFixed(2)}deg)`;
    };
    el.addEventListener("pointermove", (e) => {
      const r = el.getBoundingClientRect();
      if (r.width === 0 || r.height === 0) return;
      const px = (e.clientX - r.left) / r.width - 0.5;
      const py = (e.clientY - r.top) / r.height - 0.5;
      ry = px * 2 * max;
      rx = -py * 2 * max;
      el.style.transition = "transform .12s ease-out";
      if (!raf) raf = requestAnimationFrame(apply);
    });
    el.addEventListener("pointerleave", () => {
      el.style.transition = "transform .45s cubic-bezier(.22,.61,.36,1)";
      rx = 0;
      ry = 0;
      if (!raf) raf = requestAnimationFrame(apply);
      window.setTimeout(() => {
        el.style.transform = "";
        el.style.transition = "";
      }, 480);
    });
    });
}
bindTilt(document);
