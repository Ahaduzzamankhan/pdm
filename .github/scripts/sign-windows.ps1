<#
.SYNOPSIS
    Authenticode-sign the Windows release artifacts with Microsoft signtool.exe,
    then verify every signature.

.DESCRIPTION
    Inputs come from the environment so no credential ever reaches a command
    line, a log or the repository:

        WINDOWS_SIGNING_CERTIFICATE      base64 of a password-protected PFX
        WINDOWS_SIGNING_PASSWORD         PFX password
        WINDOWS_SIGNING_TIMESTAMP_URL    RFC 3161 timestamp server (optional)

    Signing uses SHA-256 file digests and SHA-256 timestamp digests:
        signtool sign /fd SHA256 /tr <url> /td SHA256 /sha1 <thumbprint> <file>
    Verification uses:
        signtool verify /pa /v <file>

    When no certificate is configured:
      * -RequireSigning fails the run (release builds);
      * otherwise the artifacts are renamed with an -unsigned suffix and a
        signing-status.json record marks them as unsigned, so a development
        build can never be mistaken for a signed release.

.PARAMETER ArtifactDir
    Directory holding dist-assets (pdm-<version>-<suffix>.exe, setup.exe, .msi, ...).

.PARAMETER Version
    Release version without the leading "v".

.PARAMETER Suffix
    Asset suffix, e.g. windows-x86_64 or windows-arm64.

.PARAMETER RequireSigning
    Fail instead of falling back to an unsigned development artifact.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$ArtifactDir,
    [Parameter(Mandatory = $true)][string]$Version,
    [Parameter(Mandatory = $true)][string]$Suffix,
    [switch]$RequireSigning
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$ArtifactDir = (Resolve-Path -LiteralPath $ArtifactDir).Path
$timestampUrl = if ([string]::IsNullOrWhiteSpace($env:WINDOWS_SIGNING_TIMESTAMP_URL)) {
    # Microsoft's TSA (same Azure network as the GitHub runners): the DigiCert
    # endpoint took minutes per file in CI due to slow/throttled responses
    # and long WinTrust retries, ×5 artifacts sequentially.
    'http://timestamp.acs.microsoft.com'
}
else {
    $env:WINDOWS_SIGNING_TIMESTAMP_URL.Trim()
}

function Get-PdmArtifacts {
    $names = @(
        "pdm-$Version-$Suffix.exe",
        "pdm-native-host-$Suffix.exe",
        "pdm-cli-$Version-$Suffix.exe",
        "pdm-$Version-$Suffix-setup.exe",
        "pdm-$Version-$Suffix.msi"
    )
    $found = @()
    foreach ($name in $names) {
        $path = Join-Path $ArtifactDir $name
        if (Test-Path -LiteralPath $path) { $found += $path }
    }
    return $found
}

function Find-SignTool {
    $candidates = @()
    if (-not [string]::IsNullOrWhiteSpace($env:PDM_SIGNTOOL)) {
        $candidates += $env:PDM_SIGNTOOL
    }
    $onPath = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($onPath) { $candidates += $onPath.Source }
    $kitsRoot = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    if (Test-Path -LiteralPath $kitsRoot) {
        $candidates += Get-ChildItem -LiteralPath $kitsRoot -Filter signtool.exe -Recurse -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -match '\\x64\\' } |
            Sort-Object -Property FullName -Descending |
            ForEach-Object { $_.FullName }
    }
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate)) { return $candidate }
    }
    throw 'signtool.exe not found. Install the Windows SDK or set PDM_SIGNTOOL.'
}

function Write-SigningStatus {
    param(
        [bool]$Signed,
        [string]$Reason,
        [string]$Thumbprint,
        [string[]]$Files
    )
    $status = [ordered]@{
        status          = if ($Signed) { 'signed' } else { 'unsigned' }
        signed          = $Signed
        reason          = $Reason
        tool            = 'signtool.exe'
        fileDigest      = 'SHA256'
        timestampDigest = 'SHA256'
        timestampUrl    = if ($Signed) { $timestampUrl } else { $null }
        certificate     = if ($Signed) { $Thumbprint } else { $null }
        files           = $Files
        generatedAt     = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    }
    $path = Join-Path $ArtifactDir 'signing-status.json'
    $status | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $path -Encoding utf8
    Write-Host "Wrote $path"
}

$files = @(Get-PdmArtifacts)
if ($files.Count -eq 0) {
    throw "No Windows artifacts found in $ArtifactDir for version $Version ($Suffix)."
}

$certificate = $env:WINDOWS_SIGNING_CERTIFICATE
if ([string]::IsNullOrWhiteSpace($certificate)) {
    if ($RequireSigning) {
        throw 'WINDOWS_SIGNING_CERTIFICATE is not configured; this release requires Authenticode signing.'
    }

    $unsigned = @()
    foreach ($file in $files) {
        $directory = Split-Path -Parent $file
        $name = [System.IO.Path]::GetFileNameWithoutExtension($file)
        $extension = [System.IO.Path]::GetExtension($file)
        $target = Join-Path $directory "$name-unsigned$extension"
        Move-Item -LiteralPath $file -Destination $target -Force
        $unsigned += (Split-Path -Leaf $target)
    }
    foreach ($archive in @(Get-ChildItem -LiteralPath $ArtifactDir -Filter 'pdm-*.zip' -File)) {
        $target = Join-Path $ArtifactDir ("$($archive.BaseName)-unsigned$($archive.Extension)")
        Move-Item -LiteralPath $archive.FullName -Destination $target -Force
        $unsigned += (Split-Path -Leaf $target)
    }

    Write-SigningStatus -Signed $false -Reason 'No Authenticode certificate configured (development build).' -Thumbprint '' -Files $unsigned
    Write-Warning 'Windows artifacts are UNSIGNED development builds.'
    return
}

if ([string]::IsNullOrWhiteSpace($env:WINDOWS_SIGNING_PASSWORD)) {
    throw 'WINDOWS_SIGNING_PASSWORD is required when a signing certificate is configured.'
}

$signtool = Find-SignTool
$pfxPath = Join-Path $env:RUNNER_TEMP 'pdm-signing.pfx'
$thumbprint = $null
$isSelfSigned = $false
$testRootImported = $false

try {
    [System.IO.File]::WriteAllBytes($pfxPath, [Convert]::FromBase64String(($certificate -replace '\s', '')))
    $password = ConvertTo-SecureString -String $env:WINDOWS_SIGNING_PASSWORD -AsPlainText -Force
    $imported = Import-PfxCertificate -FilePath $pfxPath -CertStoreLocation 'Cert:\CurrentUser\My' -Password $password
    $thumbprint = $imported.Thumbprint
    Write-Host "Imported signing certificate $thumbprint"

    # A self-signed TEST certificate cannot chain to a trusted root, so
    # `signtool verify /pa` would always fail. Trust it only inside this
    # ephemeral runner (per-user Root store, removed in finally) so the
    # signature itself is still cryptographically verified. Other machines
    # will NOT trust it — signing-status.json says so explicitly.
    $isSelfSigned = ($imported.Subject -eq $imported.Issuer)
    if ($isSelfSigned) {
        $cerPath = Join-Path $env:RUNNER_TEMP 'pdm-signing-test.cer'
        Export-Certificate -Cert $imported -FilePath $cerPath | Out-Null
        Import-Certificate -FilePath $cerPath -CertStoreLocation 'Cert:\CurrentUser\Root' | Out-Null
        $testRootImported = $true
        Write-Warning 'Self-signed TEST certificate detected: trusted only on this runner for verification; end-user machines will not trust signatures from it.'
    }

    foreach ($file in $files) {
        Write-Host "Signing $(Split-Path -Leaf $file)"
        & $signtool sign /fd SHA256 /tr $timestampUrl /td SHA256 /sha1 $thumbprint /v $file
        if ($LASTEXITCODE -ne 0) {
            throw "signtool sign failed (exit $LASTEXITCODE) for $file"
        }
        & $signtool verify /pa /v $file
        if ($LASTEXITCODE -ne 0) {
            throw "signtool verify failed (exit $LASTEXITCODE) for $file"
        }
    }

    $reason = if ($isSelfSigned) {
        'Authenticode signed with a SELF-SIGNED TEST certificate and verified (chain trusted locally on the build runner only; other machines will not trust it).'
    }
    else {
        'Authenticode signed and verified with signtool.'
    }
    Write-SigningStatus -Signed $true -Reason $reason -Thumbprint $thumbprint -Files @($files | ForEach-Object { Split-Path -Leaf $_ })
    Write-Host "Signed and verified $($files.Count) Windows artifacts."
}
finally {
    if (Test-Path -LiteralPath $pfxPath) {
        Remove-Item -LiteralPath $pfxPath -Force
    }
    $cerCleanup = Join-Path $env:RUNNER_TEMP 'pdm-signing-test.cer'
    if (Test-Path -LiteralPath $cerCleanup) {
        Remove-Item -LiteralPath $cerCleanup -Force
    }
    if ($thumbprint -and (Test-Path -LiteralPath "Cert:\CurrentUser\My\$thumbprint")) {
        Remove-Item -LiteralPath "Cert:\CurrentUser\My\$thumbprint" -Force
    }
    if ($testRootImported -and $thumbprint -and (Test-Path -LiteralPath "Cert:\CurrentUser\Root\$thumbprint")) {
        Remove-Item -LiteralPath "Cert:\CurrentUser\Root\$thumbprint" -Force
    }
}
