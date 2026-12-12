<#
.SYNOPSIS
  Queue downloads in the running PDM app via its browser-capture inbox.

.DESCRIPTION
  PDM's service thread watches <data-dir>/inbox for capture-request JSON
  files (the same pipeline the browser extension uses) and imports each one
  as a download within ~2 seconds. This script is the agent/user entry
  point: give it URLs and it atomically drops one JSON per URL into the
  inbox. If PDM is not running, the files wait and are imported on the
  next launch.

  Data dir (mirrors crates/pdm-app/src/services/paths.rs):
    Windows : %APPDATA%\app.pdm.desktop\inbox
    macOS   : ~/Library/Application Support/app.pdm.desktop/inbox
    Linux   : $XDG_DATA_HOME/app.pdm.desktop/inbox
              or ~/.local/share/app.pdm.desktop/inbox

.PARAMETER Url
  One or more http/https URLs to queue.

.PARAMETER File
  Text file with one entry per line: "url", "url<TAB>filename", or
  "url<TAB>filename<TAB>referer". Blank lines and lines starting with # are
  ignored.

.PARAMETER Filename
  Save-as name for a single -Url request (derived from the URL when omitted).

.PARAMETER Referer
  Optional Referer header sent with the request (single-URL mode).

.PARAMETER Cookies
  Optional Cookie header sent with the request (single-URL mode). Only pass
  cookies the user provided; never scrape them from a browser profile.

.PARAMETER DataDir
  Override the PDM data directory (default: platform app-data dir above).

.PARAMETER DryRun
  Print what would be queued without writing anything.

.EXAMPLE
  .\tools\agent-inbox.ps1 https://example.com/files/report.pdf

.EXAMPLE
  .\tools\agent-inbox.ps1 -File .\urls.txt -Referer https://example.com/

.EXAMPLE
  .\tools\agent-inbox.ps1 https://cdn.example.com/big.iso -Filename ubuntu.iso -DryRun
#>
[CmdletBinding(DefaultParameterSetName = 'Urls')]
param(
    [Parameter(ParameterSetName = 'Urls', Position = 0)]
    [string[]]$Url,

    [Parameter(ParameterSetName = 'File', Mandatory = $true)]
    [string]$File,

    [string]$Filename,
    [string]$Referer,
    [string]$Cookies,
    [string]$DataDir,
    [switch]$DryRun
)

$ErrorActionPreference = 'Stop'

function Resolve-PdmDataDir {
    param([string]$Override)
    if ($Override) { return $Override }
    if ($env:APPDATA) { return (Join-Path $env:APPDATA 'app.pdm.desktop') }
    if ($env:XDG_DATA_HOME) { return (Join-Path $env:XDG_DATA_HOME 'app.pdm.desktop') }
    if ($env:HOME) {
        if ($IsMacOS) { return (Join-Path $HOME 'Library/Application Support/app.pdm.desktop') }
        return (Join-Path $HOME '.local/share/app.pdm.desktop')
    }
    throw 'Could not determine the PDM data directory; pass -DataDir explicitly.'
}

function Get-PdmRunning {
    param([string]$Dir)
    $pidFile = Join-Path $Dir 'pdm.pid'
    if (-not (Test-Path $pidFile)) { return $false }
    $pidText = (Get-Content $pidFile -Raw).Trim()
    $procId = 0
    if (-not [int]::TryParse($pidText, [ref]$procId)) { return $false }
    return $null -ne (Get-Process -Id $procId -ErrorAction SilentlyContinue)
}

function ConvertTo-SafeFileName {
    param([string]$Name)
    if ($Name) {
        $clean = ($Name -replace '[\\/:*?"<>|]', '_').Trim().TrimEnd('.')
        if ($clean) { return $clean }
    }
    return ('download-' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
}

function Get-DerivedFileName {
    param([string]$Url)
    try {
        $segment = ([Uri]$Url).Segments[-1]
        $name = [Uri]::UnescapeDataString($segment)
        if ($name) { return $Name }
    } catch { }
    return $null
}

# --- collect requests -------------------------------------------------------
$requests = New-Object System.Collections.Generic.List[object]

if ($File) {
    foreach ($line in (Get-Content $File)) {
        $trimmed = $line.Trim()
        if (-not $trimmed -or $trimmed.StartsWith('#')) { continue }
        $parts = $trimmed -split "`t"
        $requests.Add(@{
            Url      = $parts[0].Trim()
            Filename = if ($parts.Count -gt 1) { $parts[1].Trim() } else { $null }
            Referer  = if ($parts.Count -gt 2) { $parts[2].Trim() } else { $null }
        })
    }
} else {
    if (-not $Url -or $Url.Count -eq 0) {
        throw 'Give at least one URL, or use -File with a URL list.'
    }
    foreach ($u in $Url) {
        $requests.Add(@{
            Url      = $u
            Filename = if ($Url.Count -eq 1) { $Filename } else { $null }
            Referer  = if ($Url.Count -eq 1) { $Referer } else { $null }
        })
    }
}

# --- resolve inbox + PDM status --------------------------------------------
$resolvedDataDir = Resolve-PdmDataDir $DataDir
$inboxDir = Join-Path $resolvedDataDir 'inbox'
$pdmRunning = Get-PdmRunning $resolvedDataDir

if (-not $DryRun) {
    New-Item -ItemType Directory -Force -Path $inboxDir | Out-Null
}

# --- queue each request ------------------------------------------------------
$queued = 0
foreach ($req in $requests) {
    $url = $req.Url
    if ($url -notmatch '^(https?|ftps?|sftp)://') {
        if ($url -notmatch '^(magnet:|torrent:|file:)')
        {
            throw "Unsupported URL scheme: $url"
        }
    }
    $rawName = $req.Filename
    if (-not $rawName) { $rawName = Get-DerivedFileName $url }
    $name = ConvertTo-SafeFileName $rawName

    $payload = [ordered]@{ url = $url; filename = $name }
    if ($req.Referer) { $payload['referer'] = $req.Referer }
    if ($Cookies) { $payload['cookies'] = $Cookies }
    $json = $payload | ConvertTo-Json -Compress

    $fileName = ([guid]::NewGuid().ToString('N') + '.json')
    $target = Join-Path $inboxDir $fileName

    if ($DryRun) {
        Write-Host "[dry-run] $name -> $target"
        Write-Host "          $json"
    } else {
        # Atomic drop: write under a .tmp name (watcher only reads .json),
        # then rename into place so PDM never sees a partial file.
        $tmp = Join-Path $inboxDir ('.agent-' + [guid]::NewGuid().ToString('N') + '.tmp')
        [IO.File]::WriteAllText($tmp, $json)
        Move-Item -LiteralPath $tmp -Destination $target
        Write-Host "queued: $name"
        Write-Host "        $target"
    }
    $queued++
}

if ($DryRun) {
    Write-Host "dry-run: $queued request(s) would be queued in $inboxDir"
} elseif ($pdmRunning) {
    Write-Host "PDM is running - imports land within ~2 seconds."
} else {
    Write-Host "PDM is not running - files wait in the inbox and import on next launch."
}
