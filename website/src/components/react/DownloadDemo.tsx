import { useEffect, useRef, useState } from "react";

type SimStatus = "running" | "paused" | "done";
type Sim = {
  id: number;
  name: string;
  sizeMB: number;
  doneMB: number;
  speed: number;
  base: number;
  status: SimStatus;
};

const PRESETS = [
  { name: "ubuntu-24.04-desktop-amd64.iso", sizeMB: 5800, base: 118 },
  { name: "debian-12.9-amd64-netinst.iso", sizeMB: 650, base: 96 },
  { name: "video.mkv via yt-dlp", sizeMB: 2400, base: 74 },
  { name: "dataset-2026.tar.zst", sizeMB: 12000, base: 132 },
] as const;

const BROWSER_MB_S = 9;
let nextId = 1;

function makeSim(presetIndex: number): Sim {
  const preset = PRESETS[presetIndex];
  return {
    id: nextId++,
    name: preset.name,
    sizeMB: preset.sizeMB,
    doneMB: 0,
    speed: 0,
    base: preset.base,
    status: "running",
  };
}

function fmtMB(mb: number): string {
  if (mb >= 1024) return `${(mb / 1024).toFixed(2)} GB`;
  return `${Math.round(mb)} MB`;
}

function fmtTime(sec: number): string {
  const total = Math.max(0, Math.round(sec));
  const min = Math.floor(total / 60);
  return min > 0 ? `${min}m ${String(total % 60).padStart(2, "0")}s` : `${total}s`;
}

export default function DownloadDemo() {
  const [sims, setSims] = useState<Sim[]>(() => [makeSim(0), makeSim(2)]);
  const [activePreset, setActivePreset] = useState(0);
  const [raceSeconds, setRaceSeconds] = useState(0);
  const presetRef = useRef(activePreset);
  presetRef.current = activePreset;

  const preset = PRESETS[activePreset];
  const pdmDone = Math.min(preset.sizeMB, Math.round(preset.base * 0.97 * raceSeconds));
  const browserDone = Math.min(preset.sizeMB, BROWSER_MB_S * raceSeconds);
  const pdmFinished = pdmDone >= preset.sizeMB;
  const browserTotal = preset.sizeMB / BROWSER_MB_S;
  const totalSpeed = sims.reduce((sum, sim) => sum + (sim.status === "running" ? sim.speed : 0), 0);

  useEffect(() => {
    const timer = setInterval(() => {
      setRaceSeconds((prev) => {
        const current = PRESETS[presetRef.current];
        return current.base * 0.97 * prev >= current.sizeMB ? prev : prev + 1;
      });
      setSims((prev) => {
        if (!prev.some((sim) => sim.status === "running")) return prev;
        const now = Date.now();
        return prev.map((sim) => {
          if (sim.status !== "running") return sim;
          const wobble = 0.82 + 0.18 * Math.sin(now / 700 + sim.id * 1.7);
          const speed = sim.base * wobble;
          const doneMB = Math.min(sim.sizeMB, sim.doneMB + speed);
          const finished = doneMB >= sim.sizeMB;
          return { ...sim, doneMB, speed: finished ? 0 : speed, status: finished ? "done" : sim.status };
        });
      });
    }, 50);
    return () => clearInterval(timer);
  }, []);

  const selectPreset = (index: number) => {
    setActivePreset(index);
    setRaceSeconds(0);
  };

  const toggleSim = (id: number) => {
    setSims((prev) =>
      prev.map((sim) =>
        sim.id === id && sim.status !== "done"
          ? { ...sim, status: sim.status === "running" ? "paused" : "running" }
          : sim,
      ),
    );
  };

  const removeSim = (id: number) => setSims((prev) => prev.filter((sim) => sim.id !== id));

  return (
    <div className="dyn-card">
      <div className="dyn-rowline">
        <strong style={{ fontSize: 13 }}>Speed race</strong>
        <span className="dyn-mono">played back at 20× real speed — one tick is one simulated second</span>
        <span style={{ flex: 1 }} />
        <button type="button" className="dyn-btn" onClick={() => setRaceSeconds(0)}>
          Run again
        </button>
      </div>
      <div className="dyn-chips" role="group" aria-label="File presets">
        {PRESETS.map((item, index) => (
          <button
            key={item.name}
            type="button"
            className="dyn-chip"
            aria-pressed={index === activePreset}
            onClick={() => selectPreset(index)}
          >
            {item.name}
          </button>
        ))}
      </div>
      <div className="dyn-race">
        <span className="dyn-race-name">PDM · 32 connections</span>
        <span className="dyn-bar">
          <i style={{ width: `${(pdmDone / preset.sizeMB) * 100}%` }} />
        </span>
        <span className="dyn-mono">{pdmFinished ? fmtTime(raceSeconds) : "…"} · {fmtMB(pdmDone)}</span>
      </div>
      <div className="dyn-race">
        <span className="dyn-race-name">Browser · 1 connection</span>
        <span className="dyn-bar browser">
          <i style={{ width: `${(browserDone / preset.sizeMB) * 100}%` }} />
        </span>
        <span className="dyn-mono">~{fmtTime(browserTotal)} · {fmtMB(browserDone)}</span>
      </div>
      <p className="dyn-note">
        {pdmFinished
          ? `PDM finished in ${fmtTime(raceSeconds)} simulated time; the browser needs about ${fmtTime(browserTotal)} for the same file.`
          : "Segment stealing and 32 parallel connections, simulated live in your browser (no real download)."}
      </p>

      <div className="dyn-queue-head">
        <strong style={{ fontSize: 13 }}>Queue</strong>
        <span className="dyn-mono">{fmtMB(totalSpeed)}/s total</span>
        <span style={{ flex: 1 }} />
        <span className="dyn-mono">add:</span>
        {PRESETS.map((item, index) => (
          <button key={item.name} type="button" className="dyn-chip" onClick={() => setSims((prev) => [...prev, makeSim(index)])}>
            + {item.name.split("-")[0]}
          </button>
        ))}
      </div>
      {sims.map((sim) => {
        const pct = Math.min(100, (sim.doneMB / sim.sizeMB) * 100);
        return (
          <div key={sim.id} className="dyn-sim">
            <div className="dyn-rowline">
              <span className="dyn-rowname">{sim.name}</span>
              <span className="dyn-mono">{sim.status === "done" ? "100%" : `${Math.floor(pct)}%`}</span>
              <button
                type="button"
                className="dyn-btn"
                disabled={sim.status === "done"}
                onClick={() => toggleSim(sim.id)}
                aria-label={sim.status === "running" ? `Pause ${sim.name}` : `Resume ${sim.name}`}
              >
                {sim.status === "running" ? "Pause" : sim.status === "paused" ? "Resume" : "Done"}
              </button>
              <button type="button" className="dyn-btn" onClick={() => removeSim(sim.id)} aria-label={`Remove ${sim.name}`}>
                ×
              </button>
            </div>
            <span className="dyn-bar">
              <i style={{ width: `${pct}%` }} />
            </span>
            <div className="dyn-rowline">
              <span className="dyn-mono">
                {sim.status === "done"
                  ? `complete · ${fmtMB(sim.sizeMB)}`
                  : sim.status === "paused"
                    ? `paused · ${fmtMB(sim.doneMB)} / ${fmtMB(sim.sizeMB)}`
                    : `${fmtMB(sim.speed)}/s · ${fmtMB(sim.doneMB)} / ${fmtMB(sim.sizeMB)} · ETA ${fmtTime((sim.sizeMB - sim.doneMB) / Math.max(1, sim.speed))}`}
              </span>
            </div>
          </div>
        );
      })}
      {sims.length === 0 && <p className="dyn-note">Queue is empty — add a preset above.</p>}
    </div>
  );
}
