// Generates the PDM icon set (PNG + ICO) without any image dependencies.
// Usage: bun scripts/make-icons.mjs
import { deflateSync } from "node:zlib";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const OUT = join(import.meta.dir, "..", "src-tauri", "icons");
mkdirSync(OUT, { recursive: true });

const ACCENT = [0x25, 0x63, 0xeb];
const WHITE = [0xff, 0xff, 0xff];

function crc32(buf) {
  let crc = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    crc ^= buf[i];
    for (let bit = 0; bit < 8; bit++) {
      crc = crc & 1 ? (crc >>> 1) ^ 0xedb88320 : crc >>> 1;
    }
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function chunk(type, data) {
  const length = Buffer.alloc(4);
  length.writeUInt32BE(data.length, 0);
  const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body), 0);
  return Buffer.concat([length, body, crc]);
}

function encodePng(size, pixels) {
  const raw = Buffer.alloc((size * 4 + 1) * size);
  for (let y = 0; y < size; y++) {
    raw[y * (size * 4 + 1)] = 0; // filter: none
    pixels.copy(raw, y * (size * 4 + 1) + 1, y * size * 4, (y + 1) * size * 4);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(raw, { level: 9 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

// Geometry in unit space (0..1).
function inRoundedSquare(x, y, radius) {
  const dx = Math.max(radius - x, 0, x - (1 - radius));
  const dy = Math.max(radius - y, 0, y - (1 - radius));
  return dx * dx + dy * dy <= radius * radius;
}

function inArrow(x, y) {
  // Shaft
  if (x >= 0.455 && x <= 0.545 && y >= 0.2 && y <= 0.52) return true;
  // Head
  if (y >= 0.46 && y <= 0.69) {
    const t = (y - 0.46) / 0.23;
    const half = 0.2 * (1 - t);
    if (Math.abs(x - 0.5) <= half) return true;
  }
  // Tray
  if (y >= 0.755 && y <= 0.805 && x >= 0.27 && x <= 0.73) return true;
  return false;
}

function render(size) {
  const pixels = Buffer.alloc(size * size * 4);
  const ss = 4;
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let bgHits = 0;
      let fgHits = 0;
      for (let sy = 0; sy < ss; sy++) {
        for (let sx = 0; sx < ss; sx++) {
          const ux = (x + (sx + 0.5) / ss) / size;
          const uy = (y + (sy + 0.5) / ss) / size;
          if (inRoundedSquare(ux, uy, 0.22)) {
            bgHits++;
            if (inArrow(ux, uy)) fgHits++;
          }
        }
      }
      const total = ss * ss;
      const offset = (y * size + x) * 4;
      if (bgHits === 0) {
        pixels[offset + 3] = 0;
        continue;
      }
      const bgAlpha = bgHits / total;
      const fgAlpha = fgHits / total;
      const color = [0, 1, 2].map((index) =>
        Math.round(ACCENT[index] * (1 - fgAlpha) + WHITE[index] * fgAlpha),
      );
      pixels[offset] = color[0];
      pixels[offset + 1] = color[1];
      pixels[offset + 2] = color[2];
      pixels[offset + 3] = Math.round(bgAlpha * 255);
    }
  }
  return pixels;
}

const pngs = new Map();
function pngFor(size) {
  if (!pngs.has(size)) {
    pngs.set(size, encodePng(size, render(size)));
  }
  return pngs.get(size);
}
for (const size of [16, 24, 32, 48, 64, 128, 256, 512, 1024]) {
  pngFor(size);
}

const write = (name, data) => writeFileSync(join(OUT, name), data);

write("32x32.png", pngFor(32));
write("128x128.png", pngFor(128));
write("128x128@2x.png", pngFor(256));
write("icon.png", pngFor(512));
write("Square30x30Logo.png", pngFor(32));
write("Square44x44Logo.png", pngFor(48));
write("Square71x71Logo.png", pngFor(64));
write("Square89x89Logo.png", pngFor(88));
write("Square107x107Logo.png", pngFor(107));
write("Square142x142Logo.png", pngFor(142));
write("Square150x150Logo.png", pngFor(150));
write("Square284x284Logo.png", pngFor(284));
write("Square310x310Logo.png", pngFor(310));
write("StoreLogo.png", pngFor(50));

// ICO container with PNG-compressed entries (supported since Windows Vista).
const icoSizes = [16, 24, 32, 48, 64, 256];
const entries = icoSizes.map((size) => ({ size, png: pngFor(size) }));
const header = Buffer.alloc(6);
header.writeUInt16LE(0, 0);
header.writeUInt16LE(1, 2);
header.writeUInt16LE(entries.length, 4);
let offset = 6 + entries.length * 16;
const directory = Buffer.alloc(entries.length * 16);
entries.forEach((entry, index) => {
  const base = index * 16;
  directory[base] = entry.size >= 256 ? 0 : entry.size;
  directory[base + 1] = entry.size >= 256 ? 0 : entry.size;
  directory[base + 2] = 0;
  directory[base + 3] = 0;
  directory.writeUInt16LE(1, base + 4);
  directory.writeUInt16LE(32, base + 6);
  directory.writeUInt32LE(entry.png.length, base + 8);
  directory.writeUInt32LE(offset, base + 12);
  offset += entry.png.length;
});
write(
  "icon.ico",
  Buffer.concat([header, directory, ...entries.map((entry) => entry.png)]),
);

console.log(`icons written to ${dirname(join(OUT, "icon.ico"))}`);
