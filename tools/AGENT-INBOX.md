# Agent → PDM inbox dropper

PDM already has the integration point an agent needs: its service thread
watches `<data-dir>/inbox` every ~2 seconds for browser-capture JSON files
(the same pipeline the browser extension uses) and imports each one as a
full download — multi-connection, resume, queue, tray progress — with
optional `referer`/`cookies` headers. The capture file is removed first,
so a disappeared `.json` means "imported".

Data dir (inbox lives inside it):

| OS      | Path                                                       |
| ------- | ---------------------------------------------------------- |
| Windows | `%APPDATA%\app.pdm.desktop\inbox`                          |
| macOS   | `~/Library/Application Support/app.pdm.desktop/inbox`      |
| Linux   | `$XDG_DATA_HOME/app.pdm.desktop/inbox` or `~/.local/share/app.pdm.desktop/inbox` |

Capture JSON fields (all optional except `url`): `url`, `filename`,
`referer`, `cookies`, `partial_path`, `partial_bytes`.

## Workflow (agent)

1. User pastes link(s) in chat (or asks to fetch a page's files).
2. Agent runs:
   `powershell -File .\tools\agent-inbox.ps1 <url> [<url>…] [-Filename …] [-Referer …]`
   or, for bulk lists, writes a temp `.txt` (one URL per line, optional
   tab-separated filename/referer) and passes `-File`.
3. Agent polls the inbox dir until the written `.json` disappears
   (imported), then reports the filename/size from PDM. If PDM isn't
   running, the files queue and import on next launch — tell the user.
4. On capture failure PDM records it so the browser extension would
   restart the download in-browser; the agent should surface the error
   from PDM's Failed list instead of silently retrying forever.

Rules: http/https, ftp, ftps, sftp, magnet/torrent links and `.torrent`
file URLs are accepted; never scrape cookies from a browser profile —
`cookies`/`referer` only when the user provided them or the source page
requires a referer the agent legitimately knows. Verify the final file
(SHA-256 sidecar / inspector checksum) before telling the user it's good.

## Examples

```powershell
# single file
.\tools\agent-inbox.ps1 https://example.com/files/report.pdf

# named save-as + referer
.\tools\agent-inbox.ps1 https://cdn.example.com/big.iso -Filename ubuntu.iso -Referer https://example.com/

# bulk from a list file (url<TAB>filename<TAB>referer per line)
.\tools\agent-inbox.ps1 -File .\urls.txt

# preview without writing
.\tools\agent-inbox.ps1 https://example.com/a.zip -DryRun
```
