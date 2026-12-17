---
id: cicd
name: CI/CD workflow security
paths:
  - ".github/workflows/**"
---

Review every workflow change for security and reliability:

- Least-privilege `permissions:` (default `contents: read`); grant
  `security-events: write` etc. only to the job that needs it.
- Never interpolate untrusted context (`github.event.*`, PR titles,
  branch names) directly into `run:` scripts — pass via `env:` instead.
  This is a critical finding class.
- Pin third-party actions to major versions (existing convention) or
  SHAs; flag new unpinned or obscure actions and justify them.
- Secrets: never echo, log, or commit. Signing keys come only from
  Actions secrets; manifest signing stays optional and never blocks a
  release on missing secrets unless explicitly gated.
- Release integrity: checksums + `update-manifest.json` generated from
  actual assets; tag version must equal workspace Cargo version;
  hyphenated tags publish as prereleases (feeds update channels).
- Reliability: concurrency groups that cancel superseded runs, sane
  `timeout-minutes`, and `--locked` cargo invocations so lockfile drift
  fails loudly instead of resolving silently.
- Fuzz job: nightly-only tooling, bounded per-target time, failing
  corpus uploaded as artifact; security job: CodeQL + secret scan must
  stay blocking on findings.
- Do not weaken existing gates (fmt, clippy `-D warnings`, cargo audit,
  version-consistency) to make a change pass.
