"use strict";
// Preferences, shortcuts and About, in one dialog. Display preferences stay in this viewer.
const DEFAULTS = { theme: "auto", textSize: 14.5, width: 860, editorSize: 13, margin: 54, restoreTabs: true, vim: false };
const prefs = { ...DEFAULTS, ...store.get("prefs", {}), theme: store.get("theme", "auto") };

function applyPrefs() {
  const root = document.documentElement.style;
  root.setProperty("--doc-size", `${prefs.textSize}px`);
  root.setProperty("--doc-width", prefs.width ? `${prefs.width}px` : "none");
  root.setProperty("--editor-size", `${prefs.editorSize}px`);
}

function setPref(key, value) {
  prefs[key] = value;
  store.set("prefs", prefs);
  if (key === "theme") setTheme(value);
  applyPrefs();
}

const choose = (key, options) => {
  const select = el("select", {}, ...options.map(([value, label]) => el("option", { value: String(value), textContent: label })));
  select.value = String(prefs[key]);
  select.onchange = () => setPref(key, typeof DEFAULTS[key] === "number" ? Number(select.value) : select.value);
  return select;
};
const tick = (checked, onchange) => {
  const box = el("input", { type: "checkbox", checked });
  box.onchange = () => onchange(box.checked);
  return box;
};
const row = (label, control, hint) => el("label", { className: "setting" },
  el("span", {}, label, ...(hint ? [el("small", { textContent: hint })] : [])), control);

function preferencesPanel(info) {
  prefs.theme = store.get("theme", "auto");
  return [
    el("h2", { textContent: "Appearance" }),
    row("Theme", choose("theme", [["auto", "Follow the system"], ["light", "Light"], ["dark", "Dark"]])),
    row("Reading text size", choose("textSize", [[13, "Small"], [14.5, "Medium"], [16, "Large"], [18, "Extra large"]])),
    row("Reading width", choose("width", [[720, "Narrow"], [860, "Normal"], [1100, "Wide"], [0, "Full"]])),
    row("Editor text size", choose("editorSize", [[12, "Small"], [13, "Medium"], [15, "Large"]])),
    el("h2", { textContent: "Behaviour" }),
    row("Reopen tabs at start", tick(prefs.restoreTabs, (on) => setPref("restoreTabs", on))),
    row("Vim motions", tick(prefs.vim, (on) => { setPref("vim", on); window.vimChanged(); }), "In the editor, and j k d u gg G / while reading"),
    row("PDF page margin", choose("margin", [[28, "Narrow (10 mm)"], [54, "Normal (19 mm)"], [72, "Wide (25 mm)"]])),
    el("h2", { textContent: "Folders" }),
    ...info.folders.map((folder, index) => row(folder.path.split(SLASH).pop(),
      tick(folder.dollar_math, (enabled) => invoke("set_dollar_math", { index, enabled }).then(() => current && !editing && open(current, null, true), fail)),
      `Treat $…$ as math · ${folder.path}`)),
    button("Clear recent and pinned lists", () => { store.drop("recent"); store.drop("pins"); showShortcuts(); updateBar(); status("Lists cleared."); }, "bordered"),
  ];
}

function shortcutsPanel() {
  const table = (rows) => el("table", { className: "summary" }, ...rows.map(([keys, what]) =>
    el("tr", {}, el("td", { textContent: what }), el("td", {}, el("kbd", { textContent: keys })))));
  return [
    el("h2", { textContent: "Direct" }),
    table([["⌘K", "Search all documents"], ["⌘F", "Find in this document or filter a table"], ["⌘P", "Quick open"], ["⌘T  ⌘W", "New tab, close tab"],
      ["⌘O  ⌘N", "Open file, new file"], ["⌘E  ⌘S", "Edit, save"], ["⌘[  ⌘]", "Back, forward"], ["⌘,  ⌘/", "Settings, shortcuts"]]),
    el("h2", { textContent: "Vim motions (turn on in Preferences)" }),
    table([["h j k l  w b e", "Move"], ["0 ^ $  gg G", "Line and file ends"], ["i a I A o O", "Insert"], ["x dd yy cc p P", "Delete, copy, change, paste"],
      ["f t F T  iw aw", "Find on the line, word objects"], ["d c y + motion", "Operate on a range"], ["v V", "Select"], ["u  ⌃R", "Undo, redo"], ["/ n N", "Find"], [":w :q :wq", "Save, close editor, both"]]),
    el("h2", { textContent: "Leader: press ⌘Q, then" }),
    table([...LEADER.filter((c) => c.label).map((c) => [c.show, c.label]), ["1–9", "Go to tab"]]),
  ];
}

function aboutPanel(info) {
  return [
    el("div", { className: "about" },
      el("b", { textContent: "TinyBinder" }),
      el("p", { textContent: `Version ${info.version}` }),
      el("p", { textContent: "A local viewer, editor and search for Markdown, with CSV, Word and PDF viewing and PDF page editing. Rust core and a Tauri window." }),
      el("p", { textContent: "Your files stay on this Mac. The app makes no network requests; web links open in your browser." })),
    el("table", { className: "summary" }, ...[["Documents", String(info.documents)], ["Settings file", info.config], ["Saved versions", info.history]]
      .map(([k, v]) => el("tr", {}, el("td", { textContent: k }), el("td", { textContent: v })))),
  ];
}

async function openSettings(section) {
  const dialog = $("ui-dialog");
  if (dialog.open) return;
  try {
    const info = await invoke("app_info");
    const body = el("div", { className: "panel" });
    const names = [["preferences", "Preferences", () => preferencesPanel(info)], ["shortcuts", "Shortcuts", shortcutsPanel], ["about", "About", () => aboutPanel(info)]];
    const nav = el("div", { className: "row segments" }, ...names.map(([key, label, build]) => {
      const b = button(label, () => show(key));
      b.dataset.key = key;
      return b;
    }));
    const show = (key) => {
      for (const b of nav.children) b.classList.toggle("current", b.dataset.key === key);
      body.replaceChildren(...names.find((n) => n[0] === key)[2]());
    };
    show(section);
    await ask("Settings", [nav, body], [["Done", null, "primary"]]);
  } catch (e) { fail(e); }
}

$("ui-settings").onclick = () => openSettings("preferences");
listen("menu", ({ payload }) => openSettings(payload).catch(fail)).catch(fail);
applyPrefs();
