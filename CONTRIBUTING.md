# Contributing to PDM

Thanks for your interest. This guide keeps changes easy to review and safe to
merge.

## Before you start

- Search the existing issues and pull requests first.
- For a large change, open an issue and describe the plan before you write code.
- For a bug fix, a small reproduction helps a lot: the URL type, the server
  behavior, and what PDM did.

## Development setup

PDM is built only by CI. Do not run `cargo build`, `cargo check`, `cargo test`,
`cargo clippy` or any packaging command on your machine: the GPUI UI crates and
the Android app are validated on GitHub Actions runners, which is the only
source of build artifacts and releases.

1. Install Rust 1.100.1 or newer for `cargo fmt` and editor support.
2. Edit the code, then push a branch and let `ci.yml` validate it.
3. Download the result with `gh run download <run-id> -n pdm-windows-x86_64`.

See [docs/BUILD_AND_RELEASE.md](docs/BUILD_AND_RELEASE.md) for the workflow map,
artifact names, signing and release steps.

## Code style

- Rust: `cargo fmt --all` locally. Clippy runs in CI
  (`cargo clippy --workspace --all-targets -- -D warnings`).
- Keep the engine crate free of GPUI/UI types.
- Animation values come from `pdm_ui::motion`; every transition must respect
  the reduced-motion setting.
- Use the semantic theme palette (`Palette` in `crates/pdm-app/src/app.rs`)
  rather than ad-hoc colors, so light and dark modes stay consistent.
- Keep comments for decisions and constraints, not for restating code.

## Tests

- Add a unit test for new engine logic (segment planning, resume rules, header
  parsing, scheduler behavior, motion tokens).
- CI runs `cargo check`, `cargo test` and `cargo clippy -D warnings` on Linux,
  Windows and macOS. Read the failing job with `gh run view --log-failed`
  instead of building locally.

## Commits

- Write short messages in the imperative mood: "Fix resume after a changed
  ETag", not "Fixed" or "Fixes".
- Keep one logical change per commit.
- Do not commit build output, databases, logs or editor settings.

## Pull requests

- Describe what changed and why.
- Link the CI run that validated it (`checks you ran` means the CI jobs).
- Link the issue the change closes, if there is one.
- Keep the diff focused. Unrelated refactors belong in a separate pull request.

## Reporting bugs and asking for features

Use the issue templates. Include the PDM version, Windows version, and the steps
to reproduce the problem. Do not paste private URLs or credentials.

## License

By contributing, you agree that your contribution is licensed under the MIT
License of this project.
