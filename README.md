# TinyBinder

A small, offline desktop app to read, edit and search local Markdown, JSON, YAML, CSV and text files, with a Word viewer and a PDF page editor. Rust core, Tauri 2 shell, static page. No network requests.

## Features

- Open a single file (⌘O) or drag files and folders onto the window
- Settings (⌘,): theme, text size, width, PDF margin, tab restore, `$` math per folder; shortcuts list and About
- JSON, JSON Lines and YAML: tree, table (lists of objects), formatted and raw views; contents are not searched
- Formatter for pasted JSON or YAML (⌘Q j); formatted YAML does not keep comments
- Find in the open document or editor (⌘F)
- Optional Vim motions (Settings)
- Edit Markdown, JSON, YAML, CSV/TSV and plain text (txt, log, sql, toml, ini, conf, cfg, xml, sh, py), with version history
- Resizable panels, focus mode, and Edit / Split / Preview layouts while editing
- Search matches partial words while typing
- PDF with 19 mm margins
- Folder tree, pins, recent files, back/forward, quick open (⌘P), full-text search (⌘K)
- GitHub-style Markdown, code highlighting, Mermaid, math, `[[wikilinks]]`, backlinks
- Save and export dialogs with a format dropdown (Markdown, Word, HTML, PDF; CSV or TSV for tables) that remembers the last choice
- Editor with live preview (⌘E), new file (⌘N), save (⌘S) as overwrite or new file, draft recovery
- Version history with date and time, line diff and restore (100 versions per file, saves made in the app only)
- Export to PDF (print dialog), Word (diagrams and formulas as source text) or HTML (local images not included)
- CSV/TSV: sort, filter (`col=value`, `col>10`, `-not`, `/regex/`), match highlighting, column summary, save filtered rows, copy a cell. Only the file name is in the global search
- Word (`.docx`, `.doc`, `.rtf`, `.odt`): read-only view; "Edit a copy" saves Markdown, which can be exported back to Word. Images, page layout and comments are not carried over. Only `.docx` text is searchable
- PDF: view and zoom; turn, move and remove pages, then save as a new PDF. No text editing, text selection or search
- Tabs and keys as in Rex: `⌘Q` then `p` palette, `c` new tab, `⇧C` close, `[` `]` switch, `1`–`9` jump, `←` `→` move, `⇧T` rename, `q` quit

## Install

Download from the repository's Releases page:

| System | File |
|---|---|
| macOS, Apple silicon / Intel | `.dmg` (`aarch64` / `x64`) |
| Windows 10 or later | `-setup.exe` |
| Debian, Ubuntu | `.deb` |
| Fedora, openSUSE | `.rpm` |

Builds are not signed by a developer account, so macOS and Windows warn on first start. On Windows and Linux, `⌘` shortcuts use Ctrl, and only `.docx` Word files open.

Or build it on a Mac:

```sh
cargo install tauri-cli just
just release
cp -R target/release/bundle/macos/TinyBinder.app ~/Applications/
```

To update, quit the app and replace it; settings and history are kept.

Settings and saved versions live in `~/Library/Application Support/io.github.mtareqhosain.tinybinder/`.

## Development

See [CONTRIBUTING.md](CONTRIBUTING.md), [docs/architecture.md](docs/architecture.md), [docs/roadmap.md](docs/roadmap.md) and [RELEASING.md](RELEASING.md).
