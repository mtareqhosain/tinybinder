"use strict";
// Display only: scanning, rendering and search all happen in Rust.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const SLASH = /[\\/]/; // full paths use "\\" on Windows
const IS_MAC = navigator.platform.startsWith("Mac");
const command = (e) => (IS_MAC ? e.metaKey : e.ctrlKey); // ⌘ on macOS, Ctrl elsewhere
const el = (tag, props = {}, ...children) => {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
};

let current = null;
let request = 0;
let hits = [];
let selected = 0;

let statusTimer;
// A short message that fades; `keep` leaves it until replaced.
function status(text, keep) {
  clearTimeout(statusTimer);
  $("ui-status").textContent = text || "";
  if (text && !keep) statusTimer = setTimeout(() => { $("ui-status").textContent = ""; }, 4000);
}
const fail = (e) => status(e.message || String(e), true);

function scrollToAnchor(anchor) {
  const target = anchor && document.getElementById(anchor);
  if (target) target.scrollIntoView();
}

async function open(id, anchor, keepScroll, fromHistory) {
  if (editing && id === current && !keepScroll) return;
  if (id !== current && !(await leaveEditor())) return;
  if (isTable(id)) return openTable(id, fromHistory);
  if (kindOf(id) === "pdf") return openPdf(id, fromHistory);
  if (kindOf(id) === "text") return openText(id, keepScroll, fromHistory);
  if (kindOf(id) === "json" || kindOf(id) === "yaml") return openJson(id, keepScroll, fromHistory);
  setView("");
  const ticket = ++request;
  const top = keepScroll ? $("ui-scroll").scrollTop : 0;
  try {
    const doc = await invoke("open_doc", { id });
    if (ticket !== request) return;
    if (!fromHistory && id !== current) visit(id);
    current = id;
    status("");
    $("ui-title").textContent = doc.meta.title;
    $("ui-doc").innerHTML = doc.html; // sanitized by the core
    decorate();
    if (kindOf(id) === "word") $("ui-doc").prepend(el("div", { className: "banner" },
      el("span", { textContent: "Read-only. Images and page layout are not shown." }),
      button("Edit a copy", editCopy, "bordered")));
    $("ui-scroll").scrollTop = top;
    scrollToAnchor(anchor);
    showInfo(doc);
    markCurrent();
    updateBar();
  } catch (e) {
    if (ticket !== request) return;
    current = null;
    $("ui-title").textContent = "";
    $("ui-doc").replaceChildren();
    $("ui-info").replaceChildren();
    fail(e);
  }
}

function showInfo(doc) {
  const info = $("ui-info");
  info.replaceChildren(el("p", { className: "path", textContent: doc.meta.path }));
  if (doc.meta.tags.length) info.append(el("p", { textContent: doc.meta.tags.join(", ") }));
  const section = (title, items) => {
    if (items.length) info.append(el("h2", { textContent: title }), ...items);
  };
  const button = (text, className, onclick) => el("button", { type: "button", className, textContent: text, onclick });
  const words = $("ui-doc").textContent.split(/\s+/).filter(Boolean).length;
  info.append(el("p", { className: "path", textContent: `${words} words · ${Math.max(1, Math.round(words / 220))} min read` }));
  section("Contents", doc.toc.map((h) => button(h.text, `level-${h.level}`, () => scrollToAnchor(h.anchor))));
  section("Linked from", doc.backlinks.map((b) => button(b.title, "", () => open(b.id))));
  section("Problems", doc.warnings.map((w) => el("p", {
    className: "warning",
    textContent: w.kind === "broken_link" ? `Broken link: ${w.target}` : `${w.kind}, line ${w.line}: ${w.msg}`,
  })));
}

function markCurrent() {
  for (const b of $("ui-tree").querySelectorAll("button.doc")) {
    b.classList.toggle("current", b.dataset.id === current);
    if (b.dataset.id === current) {
      for (let p = b.parentElement; p; p = p.parentElement) if (p.tagName === "DETAILS") p.open = true;
    }
  }
}

async function refresh() {
  const listing = await invoke("list_docs");
  roots = listing.roots;
  docs = listing.docs;
  showShortcuts();
  const openFolders = new Set([...$("ui-tree").querySelectorAll("details[open]")].map((d) => d.dataset.key));
  const tree = $("ui-tree");
  tree.replaceChildren();
  const folders = new Map();
  const folder = (key, label, parent) => {
    if (!folders.has(key)) {
      const node = el("details", {}, el("summary", { textContent: label }));
      node.dataset.key = key;
      node.open = openFolders.has(key);
      parent.append(node);
      folders.set(key, node);
    }
    return folders.get(key);
  };
  const singles = listing.docs.filter((d) => d.root >= listing.roots.length);
  if (singles.length) {
    const box = folder(String(listing.roots.length), "Opened files", tree);
    box.open = true;
  }
  listing.roots.forEach((root, i) => {
    const node = folder(String(i), root.split(SLASH).pop() || root, tree);
    node.title = root;
    const remove = el("button", { type: "button", className: "remove", textContent: "×", title: "Remove folder" });
    remove.onclick = (e) => { e.preventDefault(); invoke("remove_root", { index: i }).then(refresh, fail); };
    node.firstChild.append(remove);
  });
  for (const doc of listing.docs) {
    const single = doc.root >= listing.roots.length;
    const parts = doc.rel_path.split("/");
    const file = parts.pop();
    let parent = folders.get(String(doc.root));
    let key = String(doc.root);
    for (const part of parts) {
      key += `/${part}`;
      parent = folder(key, part, parent);
    }
    const b = el("button", { type: "button", className: "doc", textContent: file, title: doc.title });
    b.dataset.id = doc.id;
    b.onclick = () => open(doc.id);
    b.dataset.type = { markdown: "md", table: "csv", word: "doc", pdf: "pdf", json: "json", yaml: "yaml", text: "txt" }[doc.kind] || "md";
    if (single) {
      const forget = el("span", { className: "forget", textContent: "×", title: "Remove from list (the file is kept)" });
      forget.onclick = (e) => { e.stopPropagation(); invoke("remove_file", { path: doc.path }).then(refresh, fail); };
      b.append(forget);
    }
    parent.append(b);
  }
  markCurrent();
  showTabs();
  if (!restored && docs.length && store.get("prefs", {}).restoreTabs !== false) {
    restored = true;
    const last = tabs[active]?.id;
    if (!current && docs.some((d) => d.id === last)) open(last);
  }
  if (listing.problem) status(listing.problem);
  else if (!current && listing.issues.length) status(`${listing.issues.length} files could not be read: ${listing.issues.slice(0, 3).map((i) => `${i.path}: ${i.msg}`).join("; ")}`);
  showWelcome();
}

function showResults() {
  const box = $("ui-results");
  const active = $("ui-search").value.trim() !== "";
  box.hidden = !active;
  $("ui-scrollside").hidden = active;
  if (!active) return;
  box.replaceChildren(...hits.map((hit, i) => {
    const snippet = el("span", { className: "snippet" }, ...hit.snippet.map((s) => (s.hit ? el("mark", { textContent: s.text }) : s.text)));
    const extra = hit.duplicates.length ? ` (+${hit.duplicates.length} identical)` : "";
    const b = el("button", { type: "button", className: i === selected ? "hit current" : "hit", title: hit.path },
      el("strong", { textContent: hit.title + extra }),
      el("span", { className: "path", textContent: hit.path.split(SLASH).slice(-3).join("/") }),
      snippet);
    b.onclick = () => { selected = i; openHit(hit.id); showResults(); };
    return b;
  }));
  if (!hits.length) box.append(el("p", { textContent: "No results." }));
}

// Opens a result and marks what was searched for, when the text contains it.
async function openHit(id, typed = $("ui-search").value) {
  await open(id);
  const query = typed.trim().replaceAll('"', "");
  if (current !== id || isTable(id) || kindOf(id) === "pdf" || !query) return;
  const text = $("ui-doc").textContent.toLowerCase();
  const term = [query, ...query.split(/\s+/)].find((t) => text.includes(t.toLowerCase()));
  if (term) openFind(term);
}

let timer;
let searchTicket = 0;
$("ui-search").addEventListener("input", () => {
  clearTimeout(timer);
  timer = setTimeout(async () => {
    const ticket = ++searchTicket;
    try {
      const found = await invoke("search", { query: $("ui-search").value });
      if (ticket !== searchTicket) return;
      hits = found;
      selected = 0;
      showResults();
    } catch (e) { fail(e); }
  }, 120);
});

$("ui-search").addEventListener("keydown", (e) => {
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    selected = Math.max(0, Math.min(hits.length - 1, selected + (e.key === "ArrowDown" ? 1 : -1)));
    showResults();
    $("ui-results").querySelector(".current")?.scrollIntoView({ block: "nearest" });
  } else if (e.key === "Enter" && hits[selected]) {
    openHit(hits[selected].id);
  } else if (e.key === "Escape") {
    $("ui-search").value = "";
    showResults();
  }
});

// No link ever navigates the window itself.
for (const type of ["click", "auxclick"]) {
  $("ui-doc").addEventListener(type, (e) => {
    const link = e.target.closest("a, area");
    if (!link) return;
    e.preventDefault();
    const href = link.getAttribute("href") || "";
    if (href.startsWith("#doc/")) {
      const [, id, anchor] = href.split("/");
      open(id, anchor);
    } else if (href.startsWith("#")) {
      scrollToAnchor(href.slice(1));
    } else {
      invoke("open_external", { url: href }).catch(fail);
    }
  });
}

$("ui-add").onclick = () => invoke("add_root").then(refresh, fail);
