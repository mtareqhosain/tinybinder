"use strict";
// ---- Editing, history, navigation ----
let roots = [];
let booted = false; // no theme message at start
let docs = [];
let editing = false;
let saving = false;
let base = null; // hash of the text the editor started from
let original = "";
let crlf = false; // textareas only hold "\n", so line endings are restored on save
const forDisk = (text) => (crlf ? text.replaceAll("\n", "\r\n") : text);
const visited = [];
let position = -1;

const store = {
  get(key, fallback) { try { return JSON.parse(localStorage.getItem(key)) ?? fallback; } catch { return fallback; } },
  set(key, value) { try { localStorage.setItem(key, JSON.stringify(value)); } catch { /* optional */ } },
  drop(key) { try { localStorage.removeItem(key); } catch { /* optional */ } },
};

const dirty = () => editing && $("ui-editor").value !== original;
const button = (textContent, onclick, className = "") => el("button", { type: "button", textContent, onclick, className });

// A modal with buttons; resolves to the chosen value, or null on Escape.
function ask(title, body, choices, kind = "") {
  const dialog = $("ui-dialog");
  return new Promise((resolve) => {
    const done = (value) => { dialog.close(); resolve(value); };
    const actions = el("div", { className: "row end" }, ...choices.map(([label, value, kind]) => button(label, () => done(value), kind || "")));
    dialog.className = kind;
    dialog.replaceChildren(el("h3", { textContent: title }), ...body, actions);
    dialog.oncancel = () => resolve(null); // Escape
    dialog.showModal();
  });
}

function showWelcome() {
  $("ui-welcome").hidden = Boolean(current);
  $("ui-doc").hidden = !current;
}

function updateBar() {
  syncTab();
  showTabs();
  showWelcome();
  const meta = docs.find((d) => d.id === current);
  $("ui-crumb").textContent = meta ? meta.path.split(SLASH).slice(-3, -1).join(" / ") : "";
  $("ui-pin").disabled = !current;
  const kind = current ? kindOf(current) : "";
  $("ui-edit").disabled = !TEXT_KINDS.includes(kind) && kind !== "word";
  $("ui-history").disabled = !TEXT_KINDS.includes(kind);
  $("ui-export").disabled = kind !== "markdown" && kind !== "word";
  $("ui-save").hidden = !editing;
  $("ui-edit").querySelector("span").textContent = editing ? "Done" : kind === "word" ? "Edit a copy" : "Edit";
  $("ui-back").disabled = position <= 0;
  $("ui-forward").disabled = position >= visited.length - 1;
  $("ui-pin").classList.toggle("on", store.get("pins", []).includes(current));
}

function visit(id) {
  visited.splice(position + 1);
  visited.push(id);
  position = visited.length - 1;
  store.set("recent", [id, ...store.get("recent", []).filter((x) => x !== id)].slice(0, 8));
  showShortcuts();
}

function step(by) {
  const id = visited[position + by];
  if (!id) return;
  position += by;
  open(id, null, false, true);
}

function showShortcuts() {
  const byId = new Map(docs.map((d) => [d.id, d]));
  const group = (title, ids) => {
    const items = ids.map((id) => byId.get(id)).filter(Boolean);
    return items.length ? [el("h2", { textContent: title }), ...items.map((d) => button(d.title, () => open(d.id), "doc"))] : [];
  };
  $("ui-shortcuts").replaceChildren(...group("Pinned", store.get("pins", [])), ...group("Recent", store.get("recent", []).slice(0, 5)));
}

function decorate() {
  for (const pre of $("ui-doc").querySelectorAll("pre.code")) {
    const copy = button("Copy", async () => {
      await navigator.clipboard.writeText(pre.querySelector("code").textContent);
      copy.textContent = "Copied";
      setTimeout(() => { copy.textContent = "Copy"; }, 1200);
    }, "copy");
    pre.append(copy);
  }
}

async function startEdit() {
  if (!current || editing) return;
  if (kindOf(current) === "word") return editCopy();
  if (!TEXT_KINDS.includes(kindOf(current))) return;
  try {
    const source = await invoke("source", { id: current });
    crlf = source.text.includes("\r\n");
    original = source.text.replaceAll("\r\n", "\n");
    base = source.hash;
    const draft = store.get(`draft:${current}`, null);
    let text = original;
    if (draft !== null && draft !== text) {
      const use = await ask("Unsaved draft found", [el("p", { textContent: "Recover the text you had not saved?" })], [["Discard", false], ["Recover", true, "primary"]]);
      if (use) text = draft; else store.drop(`draft:${current}`);
    }
    editing = true;
    $("ui-editor").value = text;
    $("ui-editor").hidden = false;
    $("ui-work").classList.add("split");
    // Only Markdown has a preview; other files get the editor alone.
    $("ui-work").classList.toggle("plain", kindOf(current) !== "markdown");
    $("ui-editor").focus();
    updateBar();
  } catch (e) { fail(e); }
}

// True when it is safe to move away from the editor.
async function leaveEditor() {
  if (pdfChanged()) {
    if (!(await ask("Discard page changes?", [el("p", { textContent: "The pages you turned, moved or removed have not been saved." })], [["Keep editing", null], ["Discard", true, "danger"]]))) return false;
    pdfView = null;
  }
  if (!editing) return true;
  if (dirty()) {
    const choice = await ask("Unsaved changes", [el("p", { textContent: "Your edits have not been saved to the file." })], [["Keep editing", null], ["Discard", "discard", "danger"], ["Save…", "save", "primary"]]);
    if (!choice) return false;
    if (choice === "save" && !(await saveDialog(true))) return false;
  }
  if (!editing) return true;
  store.drop(`draft:${current}`);
  editing = false;
  clearTimeout(previewTimer);
  $("ui-editor").hidden = true;
  $("ui-work").classList.remove("split", "plain");
  updateBar();
  return true;
}

async function stopEdit() {
  if (await leaveEditor()) open(current, null, true);
}

async function overwrite(force) {
  const text = $("ui-editor").value;
  saving = true;
  try {
    base = await invoke("save", { id: current, text: forDisk(text), base: force ? null : base });
    original = text;
    store.drop(`draft:${current}`);
    status(`Saved ${new Date().toLocaleTimeString()}`);
    await refresh();
    return true;
  } catch (e) {
    if (e.kind !== "conflict") { fail(e); return false; }
    const choice = await ask("File changed on disk", [el("p", { textContent: "Someone else edited this file. Overwriting keeps their text in History." })], [["Cancel", null], ["Save as new file", "new"], ["Overwrite", "force", "danger"]]);
    if (choice === "force") return overwrite(true);
    return choice === "new" ? saveAsNew() : false;
  } finally { saving = false; }
}

// Asks for folder and name; returns the new id, or null.
async function newFile(title, suggestion, rootIndex, text) {
  if (!roots.length) { status("Add a folder first."); return null; }
  const folder = el("select", {}, ...roots.map((r, i) => el("option", { value: i, textContent: r })));
  folder.value = rootIndex;
  const name = el("input", { type: "text", value: suggestion, placeholder: "folder/name.md" });
  let error = "";
  for (;;) {
    const ok = await ask(title, [folder, name, el("p", { className: "warning", textContent: error })], [["Cancel", null], ["Create", true, "primary"]]);
    if (!ok) return null;
    try {
      return await invoke("create", { root: Number(folder.value), path: name.value, text });
    } catch (e) { error = e.message || String(e); }
  }
}

async function saveAsNew() {
  const meta = docs.find((d) => d.id === current);
  const suggestion = copyName(meta, meta.rel_path);
  const text = $("ui-editor").value;
  const id = await newFile("Save as new file", suggestion, meta.root, forDisk(text));
  if (!id) return false;
  store.drop(`draft:${current}`);
  original = text;
  await leaveEditor();
  await refresh();
  await open(id);
  return true;
}
