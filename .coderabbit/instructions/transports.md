---
id: transports
name: Networking and transports
paths:
  - "crates/pdm-transport-*/**"
  - "crates/pdm-network/**"
---

Review for network and protocol safety:

- TLS verification must never be disabled or made configurable-off;
  certificate errors fail the download, they are not bypassed.
- Redirects: bounded count, no HTTPS-to-HTTP downgrade, HTTP(S) only;
  automatic (non-user-initiated) fetches must additionally refuse
  loopback/private/link-local/cloud-metadata destinations, including
  after redirects (check the final URL, not just the first).
- Range requests: honor server capability honestly (a 200 response to a
  range request must not be treated as partial content); validate
  Content-Range/Content-Length/etag against the plan.
- Timeouts and retries: every request path has connect/read/total bounds;
  retry logic must not amplify load against a failing server.
- Response handling: cap sizes of auxiliary bodies (sidecars, manifests);
  stream file bodies to disk — never buffer whole downloads in memory.
- Header handling: never forward cookies/Authorization across origins;
  redact credentialed URLs before logging.
- FTP/FTPS/SFTP/BT adapters: password handling, host-key verification
  behavior, and passive/active mode failures must surface actionable
  errors; credentials must never appear in logs or error strings.
