# Contributing to PDM

Thanks for your interest. This guide keeps changes easy to review and safe to
merge.

## Before you start

- Search the existing issues and pull requests first.
- For a large change, open an issue and describe the plan before you write code.
- For a bug fix, a small reproduction helps a lot: the URL type, the server
  behavior, and what PDM did.

## Development setup

1. Install Rust 1.100.1 or newer (MSVC toolchain on Windows) and, on Linux,
   the GPUI system dependencies listed in the README.
2. Run `cargo run -p pdm-app`.

## Code style

- Rust: `cargo fmt` and `cargo clippy --workspace --all-targets`. Keep the
  engine crate free of GPUI/UI types.
- Use the semantic theme palette (`Palette` in `crates/pdm-app/src/app.rs`)
  rather than ad-hoc colors, so light and dark modes stay consistent.
- Keep comments for decisions and constraints, not for restating code.

## Tests

- Add a unit test for new engine logic (segment planning, resume rules, header
  parsing, scheduler behavior).
- Run the full set before you push:

```bash
cargo test --workspace
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```

## Commits

- Write short messages in the imperative mood: "Fix resume after a changed
  ETag", not "Fixed" or "Fixes".
- Keep one logical change per commit.
- Do not commit build output, databases, logs or editor settings.

## Pull requests

- Describe what changed and why.
- List the checks you ran.
- Link the issue the change closes, if there is one.
- Keep the diff focused. Unrelated refactors belong in a separate pull request.

## Reporting bugs and asking for features

Use the issue templates. Include the PDM version, Windows version, and the steps
to reproduce the problem. Do not paste private URLs or credentials.

## License

By contributing, you agree that your contribution is licensed under the MIT
License of this project.
