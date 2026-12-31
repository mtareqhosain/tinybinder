"use strict";
// ---- Tabs, as in Rex ----
let tabs = store.get("tabs", []);
if (!tabs.length) tabs = [{ id: null }];
let active = Math.min(store.get("active", 0), tabs.length - 1);
let restored = false;

// The open document always belongs to the active tab.
function syncTab() {
  if (!current) return;
  const found = tabs.findIndex((t) => t.id === current);
  if (found >= 0) active = found;
  else if (tabs[active] && !tabs[active].id) tabs[active] = { id: current };
  else active = tabs.push({ id: current }) - 1;
}

const tabName = (tab) => {
  const doc = docs.find((d) => d.id === tab.id);
  return tab.name || (doc ? doc.rel_path.split("/").pop() : tab.id ? "…" : "New tab");
};

function showTabs() {
  store.set("tabs", tabs);
  store.set("active", active);
  $("ui-tabs").replaceChildren(...tabs.map((tab, i) => {
    const close = el("span", { className: "close", textContent: "×", title: "Close tab (⌘W)" });
    close.onclick = (e) => { e.stopPropagation(); closeTab(i); };
    const node = el("button", { type: "button", role: "tab", className: i === active ? "tab current" : "tab", title: docs.find((d) => d.id === tab.id)?.path || "" },
      el("small", { textContent: i < 9 ? i + 1 : "" }), el("span", { textContent: tabName(tab) }), close);
    node.onclick = () => activate(i);
    node.onauxclick = (e) => { if (e.button === 1) closeTab(i); };
    return node;
  }), button("+", newTab, "add"));
  $("ui-tabs").querySelector(".current")?.scrollIntoView({ block: "nearest", inline: "nearest" });
}

async function activate(i) {
  if (!tabs[i] || !(await leaveEditor())) return;
  active = i;
  const { id } = tabs[i];
  if (id) return open(id);
  request++; // drop a document still loading
  setView("");
  current = null;
  $("ui-title").textContent = "";
  $("ui-doc").replaceChildren();
  $("ui-info").replaceChildren();
  markCurrent();
  updateBar();
}

async function newTab() {
  if (!(await leaveEditor())) return;
  tabs.push({ id: null });
  await activate(tabs.length - 1);
}

async function closeTab(i = active) {
  if (!tabs[i] || (i === active && !(await leaveEditor()))) return;
  const wasActive = i === active;
  tabs.splice(i, 1);
  if (!tabs.length) tabs.push({ id: null });
  if (i < active) active--;
  active = Math.min(active, tabs.length - 1);
  if (wasActive) await activate(active);
  else showTabs();
}

const cycle = (by) => activate((active + by + tabs.length) % tabs.length);

function moveTab(by) {
  const to = active + by;
  if (to < 0 || to >= tabs.length) return;
  [tabs[active], tabs[to]] = [tabs[to], tabs[active]];
  active = to;
  showTabs();
}

async function renameTab() {
  const tab = tabs[active];
  const input = el("input", { type: "text", value: tabName(tab) });
  const ok = await ask("Rename tab", [el("p", { className: "path", textContent: "Only the tab label changes, not the file." }), input], [["Cancel", null], ["Rename", true, "primary"]]);
  if (ok) { tab.name = input.value.trim() || undefined; showTabs(); }
}
