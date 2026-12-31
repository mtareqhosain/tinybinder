# Contributing

## Set up

macOS on Apple silicon. The Rust version is pinned in `rust-toolchain.toml`.

```sh
cargo install tauri-cli just cargo-deny cargo-audit
just dev      # run the app
just check    # everything CI runs, plus the UI tests
```

## Layout

| Path | What lives there |
|---|---|
| `crates/tinybinder-core` | All reading, parsing, search and writing. No UI dependency. |
| `src-tauri` | Thin desktop shell: commands, menu, drag and drop, printing. |
| `ui` | Static page. Plain HTML, CSS and JavaScript, no build step. Display only. |
| `uitest` | Runs the page in WebKit against a fake backend. |
| `docs` | Design notes and roadmap. |

## Rules

- File logic belongs in the core, not in the page.
- No `unsafe`, no `unwrap` or `expect` outside tests.
- The app makes no network requests. Keep it that way.
- Add a test with each change: `cargo test` for the core, `uitest/mock.js` for the page.
- Use made-up data in tests and examples.

## Pull requests

Keep each one to a single change and add a line under "Unreleased" in `CHANGELOG.md`.
