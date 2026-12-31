"use strict";
// ---- JSON and YAML ----
const JSON_PAGE = 500;
const jsonBranch = (n) => n.t === "o" || n.t === "a";

async function openJson(id, keepScroll, fromHistory) {
  const ticket = ++request;
  const meta = docs.find((d) => d.id === id);
  const top = keepScroll ? $("ui-scroll").scrollTop : 0;
  try {
    const doc = await invoke("json", { id });
    if (ticket !== request) return;
    if (!fromHistory && id !== current) visit(id);
    current = id;
    status("");
    $("ui-title").textContent = meta.title;
    setView("json");
    drawJson(doc);
    $("ui-info").replaceChildren(el("p", { className: "path", textContent: meta.path }), el("p", { textContent: `${meta.bytes} bytes` }));
    $("ui-scroll").scrollTop = top;
    markCurrent();
    updateBar();
  } catch (e) { if (ticket === request) fail(e); }
}

function drawJson(doc) {
  const root = doc.tree;
  const rows = root?.t === "a" && root.c?.some((n) => n.t === "o");
  const views = root ? [["tree", "Tree"], ...(rows ? [["table", "Table"]] : []), ...(doc.formatted ? [["formatted", "Formatted"]] : []), ["raw", "Raw"]] : [["raw", "Raw"]];
  const wanted = store.get("jsonView", "tree");
  let view = views.some(([key]) => key === wanted) ? wanted : views[0][0];
  const body = el("div", { className: "json-body" });
  const tabs = el("div", { className: "seg" }, ...views.map(([key, label]) => Object.assign(button(label, () => { view = key; store.set("jsonView", key); show(); }), { value: key })));
  const all = (open) => button(open ? "Expand all" : "Collapse all", () => expandJson(body, open), "bordered");
  const folds = [all(true), all(false)];
  const copy = button("Copy", async () => {
    await navigator.clipboard.writeText(view === "raw" || !doc.formatted ? doc.raw : doc.formatted);
    status("Copied");
  }, "bordered");
  function show() {
    for (const b of tabs.children) b.classList.toggle("current", b.value === view);
    for (const b of folds) b.hidden = view !== "tree";
    if (view === "tree") {
      const top = jsonNode(root, "root", "$");
      if (jsonBranch(root)) top.open = true;
      body.replaceChildren(top);
    } else if (view === "table") body.replaceChildren(...jsonTable(root.c));
    else body.replaceChildren(el("pre", { textContent: view === "raw" ? doc.raw : doc.formatted }));
  }
  const problem = doc.error ? [el("div", { className: "banner", textContent: `Not valid: ${doc.error}` })] : [];
  // A warning sign in the toolbar, so the note takes no height.
  const note = doc.note ? [Object.assign(button("⚠", () => status(doc.note), "json-note"), { title: doc.note, ariaLabel: doc.note })] : [];
  $("ui-doc").replaceChildren(...problem, el("div", { className: "sheet-bar json-bar" }, tabs, el("span", { className: "grow" }), ...note, ...folds, copy), body);
  show();
}

// A value on one line, or a node that builds its members when first opened.
function jsonNode(node, label, path) {
  const name = el("span", { className: "json-key", textContent: label });
  if (!jsonBranch(node)) {
    const text = node.t === "s" ? JSON.stringify(node.v) : node.v;
    const value = el("span", { className: `json-${node.t}`, textContent: text, title: `${path} · click to copy` });
    value.onclick = async () => { await navigator.clipboard.writeText(node.v); status("Value copied"); };
    return el("div", { className: "json-leaf" }, name, ": ", value);
  }
  const members = node.c || [];
  const size = node.t === "o" ? `{ ${members.length} }` : `[ ${members.length} ]`;
  const box = el("details", {}, el("summary", { title: path }, name, el("span", { className: "path", textContent: size })));
  let done = 0;
  const more = button("Show more", () => box.fill(), "more");
  box.fill = () => {
    more.remove();
    const from = done;
    done = Math.min(members.length, done + JSON_PAGE);
    box.append(...members.slice(from, done).map((child, i) => {
      const key = node.t === "o" ? child.k : String(from + i);
      const step = node.t === "a" ? `[${key}]` : /^[A-Za-z_]\w*$/.test(key) ? `.${key}` : `[${JSON.stringify(key)}]`;
      return jsonNode(child, key, path + step);
    }));
    if (done < members.length) box.append(more);
  };
  box.addEventListener("toggle", () => { if (box.open && !done) box.fill(); });
  return box;
}

// Stops after a few thousand nodes, so a large file cannot freeze the page.
function expandJson(body, open) {
  let left = 3000;
  const queue = [...body.querySelectorAll(":scope > details")];
  for (let i = 0; i < queue.length && left > 0; i++) {
    const box = queue[i];
    box.open = open || i === 0;
    if (box.open && box.children.length === 1) box.fill();
    left -= box.children.length;
    queue.push(...box.querySelectorAll(":scope > details"));
  }
  if (open && left <= 0) status("Large file: only the first levels were expanded.");
}

// A list of objects as rows; the columns are every key, in the order first seen.
function jsonTable(items) {
  const columns = [...new Set(items.flatMap((item) => (item.t === "o" ? (item.c || []).map((n) => n.k) : [])))].slice(0, 200);
  const compact = (n) => {
    if (n.t === "s") return JSON.stringify(n.v);
    if (!jsonBranch(n)) return n.v;
    const inner = (n.c || []).map((c) => (n.t === "o" ? `${JSON.stringify(c.k)}:` : "") + compact(c)).join(",");
    return n.t === "o" ? `{${inner}}` : `[${inner}]`;
  };
  const rows = el("tbody");
  let done = 0;
  const more = button("Load more rows", () => fill(), "more");
  function fill() {
    const from = done;
    done = Math.min(items.length, done + JSON_PAGE);
    rows.append(...items.slice(from, done).map((item, i) => {
      const cells = new Map(item.t === "o" ? (item.c || []).map((n) => [n.k, n]) : []);
      return el("tr", {}, el("th", { textContent: from + i }), ...columns.map((key) => {
        const cell = cells.get(key);
        const text = !cell ? "" : cell.t === "s" ? cell.v : compact(cell);
        return el("td", { textContent: text, title: text });
      }));
    }));
    more.hidden = done >= items.length;
  }
  fill();
  const head = el("tr", {}, el("th"), ...columns.map((key) => el("th", { textContent: key })));
  const grid = el("div", { className: "grid" }, el("table", {}, el("thead", {}, head), rows));
  grid.onclick = async (e) => {
    const cell = e.target.closest("td");
    if (!cell) return;
    await navigator.clipboard.writeText(cell.textContent);
    status("Cell copied");
  };
  return [grid, more];
}

// Formats pasted text; no file is read or written.
function formatter() {
  let kind = store.get("formatterKind", "auto");
  const input = el("textarea", { placeholder: "Paste JSON or YAML here", spellcheck: false });
  const output = el("pre");
  const note = el("p", { className: "format-status", textContent: "Waiting for input" });
  const say = (text, state = "") => { note.textContent = text; note.dataset.state = state; };
  const copy = button("Copy", async () => {
    await navigator.clipboard.writeText(output.textContent);
    copy.textContent = "Copied";
    setTimeout(() => { copy.textContent = "Copy"; }, 1200);
  }, "bordered");
  let wait;
  let ticket = 0;
  const run = () => {
    clearTimeout(wait);
    copy.disabled = true; // never copy the result of older input
    wait = setTimeout(async () => {
      const mine = ++ticket;
      const text = input.value.trim();
      const yaml = kind === "yaml" || (kind === "auto" && !/^[[{]/.test(text));
      try {
        const doc = text ? await invoke("format_text", { text: input.value, yaml }) : null;
        if (mine !== ticket) return;
        output.textContent = doc?.formatted || "";
        const name = yaml ? "YAML" : "JSON";
        if (!doc) say("Waiting for input");
        else if (doc.error) say(`Not valid ${name}: ${doc.error}`, "bad");
        else say(doc.note || `Valid ${name}`, doc.note ? "warn" : "good");
        copy.disabled = !output.textContent;
      } catch (e) { say(e.message || String(e), "bad"); }
    }, 200);
  };
  const kinds = el("div", { className: "seg" }, ...[["auto", "Auto"], ["json", "JSON"], ["yaml", "YAML"]].map(([key, label]) => Object.assign(button(label, () => {
    kind = key;
    store.set("formatterKind", key);
    mark();
    run();
  }), { value: key })));
  const mark = () => { for (const b of kinds.children) b.classList.toggle("current", b.value === kind); };
  mark();
  copy.disabled = true;
  input.oninput = run;
  const pane = (title, action, body) => el("section", {}, el("header", {}, el("b", { textContent: title }), ...action), body);
  ask("Format JSON or YAML", [kinds, el("div", { className: "formatter" }, pane("Input", [], input), pane("Result", [copy], output)), note], [["Close", null]], "formatter-dialog");
  input.focus();
}
$("ui-format-tool").onclick = formatter;

// ---- Plain text ----
async function openText(id, keepScroll, fromHistory) {
  const ticket = ++request;
  const meta = docs.find((d) => d.id === id);
  const top = keepScroll ? $("ui-scroll").scrollTop : 0;
  try {
    const source = await invoke("source", { id });
    if (ticket !== request) return;
    if (!fromHistory && id !== current) visit(id);
    current = id;
    status("");
    $("ui-title").textContent = meta.title;
    setView("json");
    $("ui-doc").replaceChildren(el("div", { className: "json-body" }, el("pre", { textContent: source.text })));
    $("ui-info").replaceChildren(el("p", { className: "path", textContent: meta.path }), el("p", { textContent: `${meta.bytes} bytes` }));
    $("ui-scroll").scrollTop = top;
    markCurrent();
    updateBar();
  } catch (e) { if (ticket === request) fail(e); }
}
