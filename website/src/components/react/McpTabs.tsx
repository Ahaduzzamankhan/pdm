import { useState } from "react";

const CLIENTS = [
  {
    id: "opencode",
    label: "OpenCode",
    snippet: `{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "servers": {
      "pdm": {
        "type": "local",
        "command": ["C:\\\\Users\\\\you\\\\AppData\\\\Local\\\\Programs\\\\PDM\\\\pdm-cli.exe", "mcp"],
        "protocol": "legacy"
      }
    }
  }
}`,
  },
  {
    id: "claude-code",
    label: "Claude Code",
    snippet: `# Windows — user scope (all projects)
claude mcp add --scope user pdm -- "C:\\Users\\you\\AppData\\Local\\Programs\\PDM\\pdm-cli.exe" mcp
# macOS / Linux (pdm-cli on PATH)
claude mcp add --scope user pdm -- pdm-cli mcp
claude mcp list`,
  },
  {
    id: "codex",
    label: "Codex",
    snippet: `# CLI
codex mcp add pdm -- "C:\\Users\\you\\AppData\\Local\\Programs\\PDM\\pdm-cli.exe" mcp
codex mcp list

# Or ~/.codex/config.toml
[mcp_servers.pdm]
command = "C:/Users/you/AppData/Local/Programs/PDM/pdm-cli.exe"
args = ["mcp"]`,
  },
  {
    id: "antigravity",
    label: "Antigravity",
    snippet: `{
  "mcpServers": {
    "pdm": {
      "command": "C:\\\\Users\\\\you\\\\AppData\\\\Local\\\\Programs\\\\PDM\\\\pdm-cli.exe",
      "args": ["mcp"]
    }
  }
}`,
  },
] as const;

type ClientId = (typeof CLIENTS)[number]["id"];

export default function McpTabs() {
  const [active, setActive] = useState<ClientId>("opencode");
  const [copied, setCopied] = useState(false);
  const client = CLIENTS.find((item) => item.id === active) ?? CLIENTS[0];

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(client.snippet);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1200);
    } catch {
      setCopied(false);
    }
  };

  return (
    <div className="dyn-card">
      <div className="dyn-tabs" role="tablist" aria-label="MCP clients">
        {CLIENTS.map((item) => (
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
        <span style={{ flex: 1 }} />
        <button type="button" className="dyn-btn" onClick={copy}>
          {copied ? "Copied ✓" : "Copy config"}
        </button>
      </div>
      <pre className="code dyn-pre">
        <code>{client.snippet}</code>
      </pre>
      <p className="dyn-note">
        Tools: <span className="dyn-mono">pdm_add · pdm_list · pdm_status · pdm_pause · pdm_resume · pdm_cancel · pdm_remove · pdm_open · pdm_reveal · pdm_history · pdm_settings</span>
      </p>
    </div>
  );
}
