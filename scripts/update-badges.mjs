// Live badge generator: refreshes dynamic SVGs from the GitHub API.
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO = process.env.GITHUB_REPOSITORY || 'Ahaduzzamankhan/pdm';
const OUT =
  process.env.BADGE_OUT_DIR ||
  join(dirname(fileURLToPath(import.meta.url)), '..', 'assets', 'badges');
const HEADERS = {
  Accept: 'application/vnd.github+json',
  'User-Agent': 'pdm-badge-generator',
};
if (process.env.GH_TOKEN) HEADERS.Authorization = `Bearer ${process.env.GH_TOKEN}`;

async function api(path) {
  const res = await fetch(`https://api.github.com${path}`, {
    headers: HEADERS,
    signal: AbortSignal.timeout(30000),
  });
  if (!res.ok) throw new Error(`GitHub API ${res.status} for ${path}`);
  return res.json();
}

// Approximate width of 11.5px semibold sans text in pixels.
function textWidth(text) {
  let width = 0;
  for (const ch of text) {
    if (ch === ' ') width += 3.4;
    else if ('iljtf.,:;\'|'.includes(ch)) width += 3.6;
    else if ('mwMW@'.includes(ch)) width += 9.8;
    else if (ch >= 'A' && ch <= 'Z') width += 7.6;
    else if (ch >= '0' && ch <= '9') width += 6.6;
    else width += 6.2;
  }
  return width + text.length * 0.2;
}

function esc(text) {
  return text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
}

const ICONS = {
  ci: '<circle cx="7" cy="7" r="5.4"/><path d="M4.7 7.4l1.6 1.6 3.1-3.4"/>',
  release:
    '<path d="M2.6 2.6h4.9l4 4-4.9 4.9-4-4z"/><circle cx="5" cy="5" r="1" fill="#D7DEE8" stroke="none"/>',
  downloads:
    '<path d="M7 1.8v7.2"/><path d="M4.2 6.2L7 9l2.8-2.8"/><path d="M2.2 9.6v2.2a2 2 0 0 0 2 2h5.6a2 2 0 0 0 2-2V9.6"/>',
};

function badge({ label, labelWidth, value, color, icon, mono }) {
  const measured = mono ? value.length * 6.9 : textWidth(value);
  const valueWidth = Math.max(48, Math.ceil(measured + 24));
  const total = labelWidth + valueWidth;
  const valueX = labelWidth + valueWidth / 2;
  const font = mono
    ? "'Space Mono', ui-monospace, 'SF Mono', monospace"
    : "Inter, 'Segoe UI', system-ui, sans-serif";
  const weight = mono ? 700 : 650;
  const spacing = mono ? '' : ' letter-spacing="0.2"';
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${total}" height="28" viewBox="0 0 ${total} 28" role="img" aria-label="${esc(label)}: ${esc(value)}">
  <title>${esc(label)}: ${esc(value)}</title>
  <defs>
    <linearGradient id="sheen" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#FFFFFF" stop-opacity="0.07"/>
      <stop offset="0.5" stop-color="#FFFFFF" stop-opacity="0"/>
      <stop offset="1" stop-color="#000000" stop-opacity="0.10"/>
    </linearGradient>
    <clipPath id="clip"><rect width="${total}" height="28" rx="6"/></clipPath>
  </defs>
  <g clip-path="url(#clip)">
    <rect width="${total}" height="28" fill="${color}"/>
    <rect width="${labelWidth}" height="28" fill="#151922"/>
    <rect width="${total}" height="28" fill="url(#sheen)"/>
  </g>
  <rect x="0.5" y="0.5" width="${total - 1}" height="27" rx="5.5" fill="none" stroke="#FFFFFF" stroke-opacity="0.14"/>
  <g transform="translate(10 7)" fill="none" stroke="#D7DEE8" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
    ${icon}
  </g>
  <text x="30" y="14" dominant-baseline="central" font-family="Inter, 'Segoe UI', system-ui, sans-serif" font-size="10.5" font-weight="600" letter-spacing="1.1" fill="#A7B0BE">${esc(label)}</text>
  <text x="${valueX}" y="14" dominant-baseline="central" text-anchor="middle" font-family="${font}" font-size="11.5" font-weight="${weight}"${spacing} fill="#FFFFFF">${esc(value)}</text>
</svg>
`;
}

async function ciStatus() {
  const data = await api(`/repos/${REPO}/actions/workflows/ci.yml/runs?branch=main&per_page=1`);
  const run = data.workflow_runs?.[0];
  if (!run) throw new Error('no CI runs found');
  if (run.status !== 'completed') return { value: 'running', color: '#D29922' };
  return run.conclusion === 'success'
    ? { value: 'passing', color: '#149B6B' }
    : { value: 'failing', color: '#D64545' };
}

async function totalDownloads() {
  let total = 0;
  for (let page = 1; ; page++) {
    const releases = await api(`/repos/${REPO}/releases?per_page=100&page=${page}`);
    if (!Array.isArray(releases) || releases.length === 0) break;
    for (const release of releases) {
      for (const asset of release.assets || []) total += asset.download_count || 0;
    }
    if (releases.length < 100) break;
  }
  return total;
}

async function update(file, make) {
  try {
    writeFileSync(join(OUT, file), await make());
    console.log(`updated ${file}`);
  } catch (err) {
    console.warn(`skipped ${file}: ${err.message}`);
  }
}

mkdirSync(OUT, { recursive: true });
await update('ci.svg', async () => {
  const status = await ciStatus();
  return badge({ label: 'CI', labelWidth: 56, value: status.value, color: status.color, icon: ICONS.ci, mono: false });
});
await update('release.svg', async () => {
  const latest = await api(`/repos/${REPO}/releases/latest`);
  return badge({ label: 'RELEASE', labelWidth: 96, value: latest.tag_name, color: '#3B82F6', icon: ICONS.release, mono: true });
});
await update('downloads.svg', async () => {
  const total = await totalDownloads();
  return badge({ label: 'DOWNLOADS', labelWidth: 112, value: total.toLocaleString('en-US'), color: '#149B6B', icon: ICONS.downloads, mono: true });
});
