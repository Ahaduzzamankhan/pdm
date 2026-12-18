# Security Policy

## Supported versions

| Version | Supported |
| ------- | --------- |
| Latest release | Yes |
| Older releases | No |

Only the latest release gets fixes.

## Reporting a vulnerability

Do not open a public issue for a security problem.

Use GitHub private vulnerability reporting:

1. Open <https://github.com/Ahaduzzamankhan/pdm/security/advisories/new>.
2. Describe the problem, the version, and the steps to reproduce it.
3. Include a proof of concept if you have one.

You can expect an initial reply within 7 days. Please give the maintainer time to
ship a fix before you publish details.

## Scope

In scope:

- Path traversal or unsafe file writes from a server-controlled file name
- Overwriting files that PDM did not create
- Command injection through URLs, file names or paths
- Unsafe handling of redirects, headers or partial content
- Leaks of local paths or credentials in logs

Out of scope:

- Denial of service from a malicious server against your own machine
- Problems in third-party dependencies that are already public (report them
  upstream, and tell us if PDM is affected)
- Social engineering

## Release integrity

Release binaries are unsigned by owner decision. Windows SmartScreen and
macOS Gatekeeper may warn on first launch — verify downloads against
`checksums.txt` (SHA-256) from the same release. The in-app updater
always verifies checksums and never installs without confirmation.
