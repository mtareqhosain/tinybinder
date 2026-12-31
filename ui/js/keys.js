"use strict";
// ---- Keys: the same leader and letters as the Rex config ----
const toggle = (name) => document.body.classList.toggle(name);
const quit = async () => { if (await leaveEditor()) invoke("quit").catch(fail); };
// [key code, shift, shown as, label, action]; no label keeps it out of the lists.
const LEADER = [
  ["KeyP", false, "p", "Command palette", () => quickOpen(true)],
  ["KeyG", false, "g", "Go to document", () => quickOpen()],
  ["KeyK", false, "k", "Search", searchPopup],
  ["KeyC", false, "c", "New tab", newTab],
  ["KeyC", true, "⇧C", "Close tab", () => closeTab()],
  ["KeyX", false, "x", "", () => closeTab()],
  ["BracketLeft", false, "[", "Previous tab", () => cycle(-1)],
  ["BracketRight", false, "]", "Next tab", () => cycle(1)],
  ["ArrowLeft", false, "←", "Move tab left", () => moveTab(-1)],
  ["ArrowRight", false, "→", "Move tab right", () => moveTab(1)],
  ["KeyT", true, "⇧T", "Rename tab", renameTab],
  ["Comma", false, ",", "Back", () => step(-1)],
  ["Period", false, ".", "Forward", () => step(1)],
  ["KeyJ", false, "j", "Format JSON or YAML", formatter],
  ["KeyN", false, "n", "New file", () => $("ui-new").click()],
  ["KeyO", false, "o", "Open file", () => openFile()],
  ["KeyD", false, "d", "Add folder", () => $("ui-add").click()],
  ["KeyV", false, "v", "Edit with preview", () => (editing ? stopEdit() : startEdit())],
  ["KeyF", false, "f", "Find in document", () => DIRECT.KeyF()],
  ["KeyA", false, "a", "Show or hide sidebars", () => toggle("no-side")],
  ["KeyZ", false, "z", "Zoom the document", () => toggle("zoom")],
  ["KeyS", false, "s", "Settings", () => openSettings("preferences")],
  ["Slash", false, "/", "Keyboard shortcuts", () => openSettings("shortcuts")],
  ["KeyI", false, "i", "About TinyBinder", () => openSettings("about")],
  ["KeyQ", false, "q", "Quit TinyBinder", quit],
].map(([code, shift, show, label, run]) => ({ code, shift, show, label, run }));

let leading = false;
function setLeader(on) {
  leading = on;
  $("ui-leader").hidden = !on;
  if (!on) return;
  $("ui-leader").replaceChildren(el("b", { textContent: "⌘Q" }),
    ...LEADER.filter((c) => c.label).map((c) => {
      const item = button("", () => { setLeader(false); c.run(); });
      item.append(el("kbd", { textContent: c.show }), c.label);
      return item;
    }),
    el("span", {}, el("kbd", { textContent: "1–9" }), "Go to tab"), el("span", {}, el("kbd", { textContent: "esc" }), "Cancel"));
}

const DIRECT = {
  Comma: () => openSettings("preferences"),
  Slash: () => openSettings("shortcuts"),
  KeyF: () => {
    if (kindOf(current) === "pdf") status("Find does not work in PDF files.");
    else if (current && isTable(current) && !editing) $("ui-filter")?.select();
    else openFind();
  },
  KeyK: searchPopup,
  KeyP: () => quickOpen(),
  KeyO: () => openFile(),
  KeyN: () => $("ui-new").click(),
  KeyE: () => (editing ? stopEdit() : startEdit()),
  KeyS: () => editing && saveDialog(),
  KeyT: newTab,
  KeyW: () => closeTab(),
  BracketLeft: () => step(-1),
  BracketRight: () => step(1),
};

// Captured first, so the editor never receives the key after the leader.
document.addEventListener("keydown", (e) => {
  if ($("ui-dialog").open) return;
  const swallow = () => { e.preventDefault(); e.stopPropagation(); };
  if (leading) {
    if (["Meta", "Shift", "Control", "Alt"].includes(e.key)) return;
    swallow();
    setLeader(false);
    const digit = /^Digit([1-9])$/.exec(e.code);
    if (digit) activate(Number(digit[1]) - 1);
    else LEADER.find((c) => c.code === e.code && c.shift === e.shiftKey)?.run();
  } else if (command(e) && e.code === "KeyQ") {
    swallow();
    setLeader(true);
  } else if (command(e) && !e.shiftKey && !e.altKey && DIRECT[e.code]) {
    swallow();
    DIRECT[e.code]();
  }
}, true);
