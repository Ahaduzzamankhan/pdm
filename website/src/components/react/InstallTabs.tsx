import { useState } from "react";

const RELEASES = "https://github.com/Ahaduzzamankhan/pdm/releases/latest";
const REPO = "https://github.com/Ahaduzzamankhan/pdm";

const TABS = [
  {
    id: "windows",
    label: "Windows",
    file: "pdm-*-windows-x86_64-setup.exe",
    note: "Setup installer for your user, no administrator rights. MSI and portable zip are on the releases page too.",
    copy: RELEASES,
    copyLabel: "Copy download link",
  },
  {
    id: "macos",
    label: "macOS",
    file: "pdm-*-macos-aarch64.dmg",
    note: "Apple silicon and Intel DMGs, plus a universal DMG/PKG. Unsigned: right-click → Open on first launch.",
    copy: RELEASES,
    copyLabel: "Copy download link",
  },
  {
    id: "linux",
    label: "Linux",
    file: "pdm-*-linux-x86_64.deb",
    note: "Also AppImage, RPM and portable tar.zst. Verify any file against checksums.txt (SHA-256).",
    copy: RELEASES,
    copyLabel: "Copy download link",
  },
  {
    id: "source",
    label: "From source",
    file: "git clone https://github.com/Ahaduzzamankhan/pdm.git",
    note: "Rust 1.100.1 or newer. See docs/BUILD_AND_RELEASE.md — CI builds are the reference artifacts.",
    copy: "git clone https://github.com/Ahaduzzamankhan/pdm.git",
    copyLabel: "Copy clone command",
  },
] as const;

export default function InstallTabs() {
  const [active, setActive] = useState<(typeof TABS)[number]["id"]>("windows");
  const [copied, setCopied] = useState(false);
  const tab = TABS.find((item) => item.id === active) ?? TABS[0];

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(tab.copy);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1200);
    } catch {
      setCopied(false);
    }
  };

  return (
    <div className="dyn-card">
      <div className="dyn-tabs" role="tablist" aria-label="Ways to install">
        {TABS.map((item) => (
          <button
            key={item.id}
            type="button"
            role="tab"
            className="dyn-chip"
            aria-selected={item.id === active}
            aria-pressed={item.id === active}
            onClick={() => {
              setActive(item.id);
              setCopied(false);
            }}
          >
            {item.label}
          </button>
        ))}
      </div>
      <div className="dyn-rowline">
        <code className="dyn-codefile">↓ {tab.file}</code>
        <span style={{ flex: 1 }} />
        <button type="button" className="dyn-btn" onClick={copy}>
          {copied ? "Copied ✓" : tab.copyLabel}
        </button>
        <a className="dyn-btn dyn-btn-primary" href={tab.id === "source" ? REPO : RELEASES}>
          {tab.id === "source" ? "Source" : "Download"}
        </a>
      </div>
      <p className="dyn-note">{tab.note}</p>
    </div>
  );
}
