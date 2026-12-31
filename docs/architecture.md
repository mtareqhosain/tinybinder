# Architecture

Three layers. All parsing, rendering, search and file access is Rust; the page only displays.

```mermaid
flowchart LR
  subgraph UI["ui/ (static HTML, CSS, JS)"]
    P[Page]
  end
  subgraph Shell["src-tauri/ (Tauri 2)"]
    C[commands]
    A[image protocol]
    W[live reload]
  end
  subgraph Core["crates/tinybinder-core (no UI dependency)"]
    H[Hub]
    L[Library]
    R[Renderer]
    S[Search index]
    F[Edit and history]
    D[Word, PDF, tables, export]
  end
  P -->|invoke| C
  C --> H
  A --> H
  W -->|doc-changed| P
  W --> H
  H --> L
  H --> R
  H --> S
  H --> F
  H --> D
  L --> Disk[(Your files)]
  F --> Disk
```

### Core: `crates/tinybinder-core/src`

| File | Does |
|---|---|
| `hub.rs` | Entry point. Ties library, renderer, search and caches together; shared behind an `Arc` |
| `library.rs` | Scans folders and single files, resolves `[[wikilinks]]`, relative links and backlinks |
| `config.rs` | Folders, opened files, ignore globs, `dollar_math` |
| `render/` | comrak to HTML; code (syntect), math (math-core), Mermaid (merman), then ammonia sanitising |
| `search.rs` | tantivy index held in memory, rebuilt at start |
| `edit.rs`, `history.rs` | Conflict-checked atomic save, new file, diff, restore; 100 versions per file |
| `office.rs` | `.docx` to Markdown; `.doc`, `.rtf`, `.odt` go through macOS `textutil` first |
| `pdf.rs` | Draws pages (hayro); builds a new file from chosen pages (lopdf) |
| `table.rs` | CSV/TSV parse, filter, sort, column summary |
| `export.rs` | Markdown, Word and HTML export |
| `watch.rs` | File watching, 300 ms debounce |
| `model.rs`, `error.rs` | Shared types and `CoreError` |

### Shell: `src-tauri/src`

| File | Does |
|---|---|
| `main.rs` | Plugins, menu, protocol, navigation guard, command list |
| `commands.rs` | Thin async wrappers over `Hub`; blocking work runs off the UI thread; native file dialogs |
| `state.rs` | Loads config, scans in the background, watches folders, copies data from earlier app names |
| `assets.rs` | `tinybinder-asset://`, serves only images inside configured folders |
| `drop.rs`, `menu.rs` | Drag and drop, app menu |
| `print.rs` | PDF export with real margins; the only `unsafe` code |

### Page: `ui`

Plain scripts in `ui/js`, loaded in the order listed in `index.html`; `main.js` is last and starts the app. No npm and no framework.

| File | Does |
|---|---|
| `app.js` | Shared helpers, opening documents, file tree, sidebar search |
| `editor.js`, `save.js`, `export.js` | Editing, history, saving, export |
| `tables.js`, `data.js`, `word.js`, `pdf.js` | CSV, JSON/YAML/text, Word and PDF views |
| `tabs.js`, `keys.js`, `open.js` | Tabs, shortcuts and leader keys, opening files |
| `find.js`, `settings.js`, `vim.js`, `layout.js` | Find, settings, Vim motions, panels |

### Flows

- **Open:** page calls `open_doc`; `Hub` reads the file, renders it, caches by content hash and returns sanitised HTML.
- **Save:** page sends the text and the hash it started from; a changed file on disk is a conflict; old and new text go into history.
- **Change on disk:** watcher fires, `Hub` rescans and re-indexes what changed, page reloads the open document unless you are editing it.
- **PDF:** page asks for one page image at a time as it scrolls into view.

### Safety rules

- No network: the CSP blocks remote content; web links open in your browser.
- Document HTML is sanitised in Rust before it reaches the page.
- Writes go to text files in your folders or files you opened, or to a file you pick in a save dialog. Exports and PDF edits never overwrite their source.
- `unsafe` is forbidden in the core; `unwrap` and `expect` are denied outside tests.

UI tests live in `uitest/`: the real page in WebKit against a fake backend.

Config: `~/Library/Application Support/io.github.mtareqhosain.tinybinder/config.toml`. `dollar_math = true` per folder enables `$...$` math.

