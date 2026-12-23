# Contributing to Déjà Queue

Thanks for helping. The rules are short.

## The short version

1. **Fork, then branch.** Work in your own fork, on a branch. Do not push branches to this
   repository: only the maintainer and Dependabot do.
2. **One change per pull request.** The title says what it does and starts with `feat:`, `fix:`,
   `docs:`, `test:` or `chore:`. Write commit messages and pull requests in English. The subject
   of a `feat:` or `fix:` commit becomes a line of the next release page's “What's new”, so write
   it for the people who use the app, not for the code review.
3. **CI must be green.** Two checks run on every pull request in parallel, `Frontend (npm)` and
   `Core (cargo)`.
4. **The maintainer reviews and squash-merges.** Only the maintainer can approve or merge. A first
   pull request from a new contributor waits for the maintainer to let its workflow run — that is
   GitHub's rule for public repositories, not a rejection.

## What belongs in the repository

The repository is a clean package for building the program: sources, build configuration, tests,
translations, the licence and this documentation. Leave out everything else:

- **No working files** — notes, plans, scratch scripts, editor settings, export files.
- **No build output** — executables, zips, `target/`, `dist/`.
- **Nothing private** — your database or its exports, screenshots of your own games, other
  players' names, League client credentials, API keys. Test fixtures carry invented data only.

## If you change the interface

- **Screenshots are made for you.** The README and every release page show the screens of the
  newest release: the release workflow starts the built program in the demo mode
  (`scripts/release-shots.mjs`) and attaches four screenshots to the release, so there is nothing
  to update by hand. Look at your change in the demo mode (`npm run demo`) all the same, and say
  in the pull request what you looked at.
- **Every text goes through the translation files**, `src/i18n/pl.json` and `src/i18n/en.json`, in
  both languages. Add keys with `npm run i18n`; `npm run check` verifies that nothing is missing.
- **Match the existing screens**: compact, without explanatory paragraphs, with the same cards,
  badges and spacing.

## Working with the League client

- The app only **reads** the client's local API (GET requests and one WebSocket subscription).
  Never add anything that writes to the client, changes its settings or starts a game.
- **Every loop that sends requests to the client** has a hard limit on the number of requests and a
  pause between them. One careless loop once sent thousands of requests in a few minutes.
- **Never log or store the client's credentials.**

## Development

You need Node.js 24 or newer with npm, Rust (the MSVC toolchain) and the Visual Studio Build Tools
with the C++ workload.

| Command | What it does |
|---|---|
| `npm install` | installs the dependencies |
| `npm run demo` | the demo mode: a scripted game instead of the League client |
| `npm run tauri dev` | a development run against the real client |
| `npm test` | interface tests (Vitest) |
| `npm run check` | type check and translation check |
| `npm run build` | builds the interface |
| `cargo fmt --manifest-path src-tauri/Cargo.toml --check` | formatting of the core |
| `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` | static analysis of the core |
| `cargo test --manifest-path src-tauri/Cargo.toml` | core tests |
| `npx tauri build --no-bundle` | the portable program in `src-tauri/target/release/` |

The layout: `src/` is the interface (React, TypeScript; `src/i18n/` holds the texts), `src-tauri/src/`
is the core (Rust: the League client connection in `lcu/`, the game state machine in `flow/`, the
SQLite database in `db/`), `src-tauri/tests/` has the integration tests with anonymised samples of
client responses.

## Tests

Add or adjust a test for every fix and feature; the two CI checks have to pass. Layout is checked
in the running app, so say in the pull request what you looked at in the demo mode.

## Issues and security

Report a bug as an issue with the version, your Windows version and the steps to reproduce. For a
security problem use **Security → Report a vulnerability** in this repository instead of a public
issue.

## Licence

The project is under the MIT licence (see `LICENSE`). By contributing you agree that your
contributions are licensed under it as well.
