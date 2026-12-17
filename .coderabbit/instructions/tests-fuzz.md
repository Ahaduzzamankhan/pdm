---
id: tests-fuzz
name: Tests and fuzz targets
paths:
  - "**/*test*.rs"
  - "fuzz/**"
---

Review tests and fuzz targets for regression value:

- Bug fixes need regression tests that fail before the fix and pass
  after. Name tests by behavior (`list_result_structured_content_is_object`),
  not by implementation detail.
- Tests must be deterministic: no network, no wall-clock timing races, no
  dependence on host user directories. Temp state goes in unique temp
  dirs and is cleaned up. Watchdog/chaos-style timing tests must use
  generous bounds — flake history exists here.
- Edge cases mandatory on untrusted-input paths: empty, oversized,
  malformed UTF-8, traversal sequences, extreme numeric values
  (`u64::MAX` byte totals), and boundary connection counts.
- Fuzz targets assert invariants, not just "does not crash": sanitized
  names stay clean, segment plans cover contiguously, validated
  manifests only contain safe paths. Inputs are arbitrary bytes;
  allocations must stay bounded (cap derived counts before use).
- Never weaken an assertion to make a test pass; if behavior changed
  intentionally, the test update must reference the driving change.
- GPUI crate tests (`pdm-app`, `pdm-ui`) run in CI only — do not ask for
  local verification runs of those crates.
