# Ideas, ranked by value for effort

Not yet built. Effort figures are rough and the crates are unverified.

| Idea | Why | Cost to "lightweight" | Effort |
|---|---|---|---|
| Tag filter and tag list | 135 files already have frontmatter | none | small |
| Rename and move with `[[link]]` updates | Keeps links from breaking | none | medium |
| Broken-link report for a whole folder | Link targets are already parsed | none | small |
| Editor syntax colouring and `[[` completion | Nicer writing | CodeMirror would add a JS dependency | medium |
| Paste image into a note | Saves manual file handling | none | medium |
| Export to HTML or PDF | Sharing | none via the print dialog | small |
| Git view: who changed a line, diff against a commit | Folders are often repos; history here only covers saves made in the app | `gix` adds binary size | medium |
| Link graph view | Overview of connected notes | canvas drawing code | medium |
| Incremental reload of changed files only | Saving rescans every folder (about 0.3 s now) | none | medium |
| Semantic search | Finds by meaning | a local model: large download and memory | large, not recommended |
