/** Blog posts, newest first. Each block is a paragraph ("p") or heading ("h"). */

export interface BlogBlock {
  type: "p" | "h";
  text: string;
}

export interface BlogPost {
  slug: string;
  title: string;
  date: string;
  summary: string;
  blocks: BlogBlock[];
}

export const POSTS: BlogPost[] = [
  {
    slug: "pdm-0-2-5",
    title: "PDM 0.2.5 is out",
    date: "2026-12-12",
    summary:
      "Small fixes that remove daily annoyances: open folder, input focus, video quality, and quit from the tray.",
    blocks: [
      {
        type: "p",
        text: "Version 0.2.5 fixes the small things you hit every day. It is on the releases page now, for Windows, Linux and macOS.",
      },
      { type: "h", text: "Open folder and open file" },
      {
        type: "p",
        text: "Open folder now shows the file in its own folder, also when the saved path is old. Open file looks for the file in the current download folder and repairs the saved path before it opens it.",
      },
      { type: "h", text: "Input boxes" },
      {
        type: "p",
        text: "A click on an input box now puts the cursor in the field again. The text sits in the centre of the box, not on its lower edge.",
      },
      { type: "h", text: "Video downloads" },
      {
        type: "p",
        text: "YouTube downloads use a bundled Deno runtime, so the full format list is available. The probe shows the best quality and the approximate size, and the picker offers 1080p, 1440p and 2160p. The real size, speed and time left now show while the download runs.",
      },
      { type: "h", text: "Quit" },
      {
        type: "p",
        text: "Quit from the system tray now closes PDM fully. You do not get a copy that keeps running in the background.",
      },
    ],
  },
  {
    slug: "why-many-connections",
    title: "Why PDM opens many connections for one file",
    date: "2026-12-11",
    summary:
      "One file can come down over many connections. Here is what PDM does with them, and when it does not help.",
    blocks: [
      {
        type: "p",
        text: "A browser usually downloads a file over one connection. PDM splits the file into small parts and gives each part to a worker. You can use up to 32 connections for one file, and 64 in total.",
      },
      { type: "h", text: "Workers steal from slow parts" },
      {
        type: "p",
        text: "Workers claim parts as they become free. When one part slows down, a free worker takes the rest of it. The download does not wait at the end for one slow part.",
      },
      { type: "h", text: "A stall does not stop the file" },
      {
        type: "p",
        text: "If a connection is silent for 10 seconds, PDM drops it and tries the rest again. If you added mirror URLs, the retry can go to another server.",
      },
      { type: "h", text: "When it cannot help" },
      {
        type: "p",
        text: "More connections cannot make your internet line faster. They help when a server limits the speed of each connection, when a part stalls, or when the same file is on more than one server. PDM says this on its own site, because it is true.",
      },
    ],
  },
  {
    slug: "browser-downloads",
    title: "Send browser downloads to PDM",
    date: "2026-12-10",
    summary:
      "The bundled extension takes a download from Chrome, Edge, Brave or Firefox and gives it to PDM.",
    blocks: [
      {
        type: "p",
        text: "PDM ships with a browser extension. When it is loaded, a download in the browser can go to PDM instead, or you can right-click a link and pick “Download with PDM”.",
      },
      { type: "h", text: "Load it" },
      {
        type: "p",
        text: "Open Settings → Browser in PDM. PDM copies the folder path and opens the extensions page of your browser. In Chrome, Edge or Brave, turn on Developer mode, pick Load unpacked, and choose the folder. In Firefox, open about:debugging, pick Load Temporary Add-on, and choose manifest.json.",
      },
      { type: "h", text: "If PDM cannot take it" },
      {
        type: "p",
        text: "Your browser keeps the download when PDM cannot take it. If a captured download fails in PDM, the extension starts it again in the browser. A failed download does not leave you with nothing.",
      },
    ],
  },
];
