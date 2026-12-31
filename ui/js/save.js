"use strict";
// ---- Save and export ----
const FORMATS = {
  own: ["Same as the file", "The text is saved as it is."],
  md: ["Markdown (.md)", "The document itself."],
  docx: ["Word (.docx)", "Diagrams and formulas appear as their source text."],
  html: ["Web page (.html)", "One file. Local images are not included."],
  pdf: ["PDF (.pdf)", "Opens the print dialog; choose “Save as PDF”."],
};
// "notes/a.json" -> "notes/a-copy.json"; anything else becomes a Markdown copy.
const copyName = (meta, path) => (meta.kind === "word" ? path.replace(/\.[^./]+$/, "-copy.md") : path.replace(/(\.[^./]+)?$/, "-copy$1"));
const baseName = (meta) => meta.rel_path.split("/").pop().replace(/\.[^.]+$/, "");
const field = (label, control) => el("label", { className: "field" }, el("span", { textContent: label }), control);
const option = (value, checked, title, hint) => {
  const radio = el("input", { type: "radio", name: "save-mode", value, checked });
  return el("label", { className: "choice-card" }, radio, el("span", {}, el("b", { textContent: title }), el("small", { textContent: hint })));
};

// Format dropdown that starts on the last choice, or the file's own format.
function formatSelect(keys, key, fallback) {
  const last = store.get(key, fallback);
  const select = el("select", { id: "ui-format" }, ...keys.map((k) => el("option", { value: k, textContent: FORMATS[k][0] })));
  select.value = keys.includes(last) ? last : fallback;
  return select;
}

// Writes `text` (unsaved editor content) or the file on disk in another format.
async function exportAs(format, text) {
  try {
    if (format === "pdf") {
      // The preview is what gets printed, so bring it up to date first.
      if (text !== null) {
        clearTimeout(previewTimer);
        $("ui-doc").innerHTML = await invoke("preview", { id: current, text }); // sanitized by the core
      } else await open(current, null, true);
      await invoke("print_page", { margin: prefs.margin });
      return;
    }
    const meta = docs.find((d) => d.id === current);
    if (await invoke("export", { id: current, format, name: baseName(meta), text })) status("Exported.");
  } catch (e) { fail(e); }
}

// True only when the Markdown is safely on disk. `markdownOnly` is used before leaving the editor.
async function saveDialog(markdownOnly) {
  if (!dirty() && markdownOnly === true) return true;
  const meta = docs.find((d) => d.id === current);
  const plain = meta.kind !== "markdown";
  const exports = Object.keys(FORMATS).filter((k) => k !== "own");
  const select = plain ? formatSelect(["own"], "saveFormat", "own") : formatSelect(markdownOnly === true ? ["md"] : exports, "saveFormat", "md");
  const folder = el("select", {}, ...roots.map((r, i) => el("option", { value: i, textContent: r })));
  folder.value = meta.root < roots.length ? meta.root : 0;
  const single = meta.root >= roots.length;
  const name = el("input", { type: "text", value: copyName(meta, single ? meta.rel_path.split("/").pop() : meta.rel_path) });
  const fresh = el("div", { className: "fields" }, field("Folder", folder), field("File name", name));
  const modes = el("div", { className: "choices" },
    option("over", true, "Overwrite current file", "The previous text stays in History."),
    ...(roots.length ? [option("new", false, "Save as a new file", "The current file is left unchanged.")] : []));
  const hint = el("p", { className: "hint-line" });
  const error = el("p", { className: "warning" });
  const mode = () => modes.querySelector("input:checked").value;
  const sync = () => {
    const markdown = select.value === "md" || select.value === "own";
    modes.hidden = !markdown;
    fresh.hidden = !markdown || mode() !== "new";
    hint.textContent = markdown ? "" : `${FORMATS[select.value][1]} Your Markdown file is not changed, and unsaved text stays in the editor.`;
    const primary = $("ui-dialog").querySelector("button.primary");
    if (primary) primary.textContent = markdown ? (mode() === "new" ? "Create file" : "Save") : "Export…";
  };
  select.onchange = sync;
  modes.onchange = sync;
  for (;;) {
    const answer = ask("Save", [el("p", { className: "path", textContent: meta.path }), field("Format", select), modes, fresh, hint, error], [["Cancel", null], ["Save", true, "primary"]]);
    sync();
    if (!(await answer)) return false;
    const format = select.value;
    if (markdownOnly !== true && !plain) store.set("saveFormat", format);
    if (format !== "md" && format !== "own") {
      await exportAs(format, $("ui-editor").value);
      return false;
    }
    if (mode() === "over") return dirty() ? overwrite(false) : (status("No changes to save."), true);
    try {
      const text = forDisk($("ui-editor").value);
      const id = await invoke("create", { root: Number(folder.value), path: name.value, text });
      store.drop(`draft:${current}`);
      original = $("ui-editor").value;
      await leaveEditor();
      await refresh();
      await open(id);
      return true;
    } catch (e) { error.textContent = e.message || String(e); }
  }
}

async function showHistory() {
  if (!current || !(await leaveEditor())) return;
  const id = current;
  try {
    const versions = await invoke("versions", { id });
    if (!versions.length) { status("No saved versions yet. A version is kept each time you save here."); return; }
    const view = el("pre", { className: "diff", textContent: "Select a version to compare it with the current file." });
    let chosen = null;
    const list = el("div", { className: "versions" }, ...versions.map((v) => {
      const b = button("", async () => {
        chosen = v.at;
        for (const other of list.children) other.classList.toggle("current", other === b);
        const lines = await invoke("diff", { id, at: v.at });
        view.replaceChildren(...lines.map((l) => el("div", { textContent: l.text, className: l.hit ? (l.text.startsWith("+") ? "add" : "del") : "" })));
      });
      const at = new Date(v.at);
      b.append(el("b", { textContent: at.toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" }) }),
        el("small", { textContent: `${at.toLocaleTimeString()} · ${v.bytes} B` }));
      return b;
    }));
    const restore = await ask("Version history", [el("p", { className: "path", textContent: "Red lines are in the old version only; green lines are in the current file only." }), el("div", { className: "history" }, list, view)], [["Close", null], ["Restore selected", true, "primary"]]);
    if (restore && chosen !== null) {
      await invoke("restore", { id, at: chosen });
      await open(id, null, true);
      status("Restored. The replaced text is in History.");
    }
  } catch (e) { fail(e); }
}

// Full-text search in a popup; the sidebar box stays for keeping results in view.
function searchPopup() {
  const dialog = $("ui-dialog");
  if (dialog.open) return;
  const input = el("input", { type: "text", placeholder: "Search inside all documents", spellcheck: false, autocomplete: "off" });
  const icon = el("span", { className: "search-icon" });
  icon.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM16 16l4 4"/></svg>'; // fixed markup
  const list = el("div", { className: "search-results" });
  const total = el("span", { className: "grow" });
  const keys = (key, what) => el("span", {}, el("kbd", { textContent: key }), ` ${what}`);
  const foot = el("div", { className: "search-foot" }, total, keys("↑↓", "move"), keys("↵", "open"), keys("esc", "close"));
  let found = [];
  let at = 0;
  let wait;
  let ticket = 0;
  const pick = (hit) => { dialog.close(); openHit(hit.id, input.value); };
  const render = () => {
    const typed = input.value.trim();
    list.replaceChildren(...found.map((hit, i) => {
      const b = button("", () => pick(hit), i === at ? "found current" : "found");
      const type = hit.path.split(".").pop().toLowerCase().slice(0, 4);
      b.append(el("span", { className: "found-type", textContent: type }),
        el("strong", { textContent: hit.title }),
        el("span", { className: "found-path", textContent: hit.path.split(SLASH).slice(-3, -1).join(" / "), title: hit.path }),
        el("span", { className: "found-text" }, ...hit.snippet.map((s) => (s.hit ? el("mark", { textContent: s.text }) : s.text))));
      return b;
    }));
    if (!found.length) list.append(el("p", { className: "search-empty", textContent: typed ? `No results for “${typed}”` : "Type to search titles, headings and text." }));
    total.textContent = found.length ? `${found.length} result${found.length === 1 ? "" : "s"}` : "";
    list.querySelector(".current")?.scrollIntoView({ block: "nearest" });
  };
  input.oninput = () => {
    clearTimeout(wait);
    wait = setTimeout(async () => {
      const mine = ++ticket;
      try {
        const results = input.value.trim() ? await invoke("search", { query: input.value }) : [];
        if (mine !== ticket) return;
        found = results;
        at = 0;
        render();
      } catch (e) { fail(e); }
    }, 120);
  };
  input.onkeydown = (e) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      at = Math.max(0, Math.min(found.length - 1, at + (e.key === "ArrowDown" ? 1 : -1)));
      render();
    } else if (e.key === "Enter" && found[at]) {
      e.preventDefault();
      pick(found[at]);
    } else if (e.key === "Escape") {
      e.preventDefault();
      dialog.close();
    }
  };
  render();
  ask("Search", [el("div", { className: "search-head" }, icon, input), list, foot], [["Close", null]], "palette search-popup");
  dialog.onclick = (e) => { if (e.target === dialog) dialog.close(); }; // a click outside
  dialog.addEventListener("close", () => { dialog.onclick = null; }, { once: true });
  input.focus();
}

// Quick open for documents; the palette lists commands and their keys first.
async function quickOpen(withCommands) {
  const input = el("input", { type: "text", placeholder: withCommands === true ? "Type a command or file name" : "Type part of a file name or title" });
  const list = el("div", { className: "versions" });
  const commands = withCommands === true ? LEADER.filter((c) => c.label).map((c) => ({ text: c.label, keys: `⌘Q ${c.show}`, run: c.run })) : [];
  // Every typed character must appear in order.
  const fits = (query, text) => { let i = 0; for (const c of text) if (c === query[i]) i++; return i === query.length; };
  let matches = [];
  const pick = (m) => { $("ui-dialog").close(); m.run(); };
  const render = () => {
    const q = input.value.toLowerCase().replaceAll(" ", "");
    matches = [...commands, ...docs.map((d) => ({ text: `${d.title} — ${d.rel_path}`, keys: "", run: () => open(d.id) }))]
      .filter((m) => fits(q, m.text.toLowerCase())).slice(0, 14);
    list.replaceChildren(...matches.map((m) => {
      const b = button("", () => pick(m), "choice");
      b.append(el("span", { textContent: m.text }), el("kbd", { textContent: m.keys, hidden: !m.keys }));
      return b;
    }));
  };
  input.oninput = render;
  input.onkeydown = (e) => { if (e.key === "Enter" && matches[0]) { e.preventDefault(); pick(matches[0]); } };
  render();
  ask(withCommands === true ? "Command palette" : "Quick open", [input, list], [["Close", null]], "palette");
  input.focus();
}

let previewTimer;
let previewTicket = 0;
function preview() {
  clearTimeout(previewTimer);
  if (kindOf(current) !== "markdown") return;
  previewTimer = setTimeout(async () => {
    const ticket = ++previewTicket;
    const id = current;
    try {
      const html = await invoke("preview", { id, text: $("ui-editor").value });
      if (ticket !== previewTicket || id !== current || !editing) return;
      $("ui-doc").innerHTML = html; // sanitized by the core
      decorate();
    } catch (e) { fail(e); }
  }, 250);
}

$("ui-editor").addEventListener("input", () => {
  if (dirty()) store.set(`draft:${current}`, $("ui-editor").value); else store.drop(`draft:${current}`);
  preview();
});
$("ui-editor").addEventListener("keydown", (e) => {
  if (e.key !== "Tab" || e.shiftKey) return;
  e.preventDefault();
  document.execCommand("insertText", false, "  "); // keeps undo working
});

$("ui-edit").onclick = () => (editing ? stopEdit() : startEdit());
$("ui-save").onclick = saveDialog;
$("ui-history").onclick = showHistory;
$("ui-back").onclick = () => step(-1);
$("ui-forward").onclick = () => step(1);
$("ui-pin").onclick = () => {
  const pins = store.get("pins", []);
  store.set("pins", pins.includes(current) ? pins.filter((x) => x !== current) : [...pins, current]);
  updateBar();
  showShortcuts();
};
$("ui-new").onclick = async () => {
  if (!(await leaveEditor())) return;
  const meta = docs.find((d) => d.id === current);
  const id = await newFile("New file", "untitled.md", meta ? meta.root : 0, "# Untitled\n\n");
  if (!id) return;
  await refresh();
  await open(id);
  startEdit();
};

const themes = ["auto", "light", "dark"];
function setTheme(theme) {
  if (theme === "auto") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
  $("ui-theme").title = `Theme: ${theme} (click to change)`;
  status(booted ? `Theme: ${theme}` : "");
  store.set("theme", theme);
}
$("ui-theme").onclick = () => setTheme(themes[(themes.indexOf(store.get("theme", "auto")) + 1) % themes.length]);
