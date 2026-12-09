# Contributing to PDM

Thanks for your interest. This guide keeps changes easy to review and safe to
merge.

## Before you start

- Search the existing issues and pull requests first.
- For a large change, open an issue and describe the plan before you write code.
- For a bug fix, a small reproduction helps a lot: the URL type, the server
  behavior, and what PDM did.

## Development setup

1. Install Rust (MSVC toolchain), Visual Studio Build Tools with the C++
   workload, WebView2 and Bun.
2. Run `bun install`.
3. Run `bun run tauri dev` for the full app, or `bun run dev` for the interface
   with the mock backend.

## Code style

- Rust: `cargo fmt` and `cargo clippy --workspace --all-targets`. Keep the
  engine crate free of Tauri types.
- TypeScript and Svelte: `bun run check` must pass with no errors and no
  warnings.
- Use the existing design tokens in `src/styles/tokens.css`. Do not add colors,
  radii or shadows outside the token set.
- Keep comments for decisions and constraints, not for restating code.

## Tests

- Add a unit test for new engine logic (segment planning, resume rules, header
  parsing, scheduler behavior).
- Run the full set before you push:

```bash
cargo test --workspace
cargo check --workspace --all-targets
bun run check
bun run build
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
