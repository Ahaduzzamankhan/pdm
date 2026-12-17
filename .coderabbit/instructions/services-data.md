---
id: services-data
name: Services, filesystem, and database
paths:
  - "crates/pdm-app/src/services/**"
  - "crates/pdm-app/src/database/**"
---

Review for filesystem safety, data integrity, and subprocess hygiene:

- SQL: parameterized queries only (binds/QueryBuilder). Any string-built
  SQL is critical. Schema changes must be additive/`IF NOT EXISTS`-safe
  and preserve existing user rows on upgrade and downgrade.
- File placement: destinations derived from network input must pass
  `sanitize_file_name`/`unique_destination`; never overwrite existing
  user files; archive extraction must validate member paths and reject
  symlink/hardlink members.
- Inbox/command protocols: consume files before parsing (no retry loops
  on poison files), atomic tmp-write-then-rename on the producing side,
  delete-before-execute on the consuming side, bounded sizes.
- Subprocesses (yt-dlp, ffmpeg, shell open/reveal, Defender scan): argument
  arrays only, `--` before untrusted URLs, `CREATE_NO_WINDOW` on Windows,
  quoted/escaped values in any generated script text.
- Temp files: unpredictable names, user-private directories, cleanup on
  failure; never write executables to world-writable locations.
- Settings persistence goes through `AppSettings::apply`/`normalize`;
  flag settings written bypassing normalization (clamps are security
  relevant for connection limits and schedules).
- Media validation: completed video/file downloads are verified
  (non-empty + container sniff) before success is reported.
