"use strict";
// ---- Tables (CSV, TSV) ----
const PAGE = 500;
const kindOf = (id) => docs.find((d) => d.id === id)?.kind;
const isTable = (id) => kindOf(id) === "table";
const TEXT_KINDS = ["markdown", "table", "json", "yaml", "text"]; // edited as they are on disk

// The document pane holds rendered text, a grid or PDF pages.
function setView(name) {
  pageWatcher?.disconnect();
  pdfView = null;
  $("ui-doc").classList.toggle("sheet", name === "sheet");
  $("ui-doc").classList.toggle("pages", name === "pages");
  $("ui-doc").classList.toggle("json", name === "json");
}

// A, B, ... Z, AA, AB as in a spreadsheet.
const letters = (i) => (i < 26 ? "" : letters(Math.floor(i / 26) - 1)) + String.fromCharCode(65 + (i % 26));

async function openTable(id, fromHistory) {
  const ticket = ++request;
  const meta = docs.find((d) => d.id === id);
  const query = { filter: "", sort: null, descending: false, offset: 0, limit: PAGE };
  const count = el("span", { className: "path" });
  const grid = el("div", { className: "grid" });
  const more = button("Load more rows", () => { query.offset += PAGE; load(true); }, "more");
  const filter = el("input", { type: "search", id: "ui-filter", placeholder: "Filter rows (⌘F): text, col=value, col>10, -not", spellcheck: false });
  const help = button("?", () => ask("Filter rows", [el("pre", { className: "diff", textContent: FILTER_HELP })], [["Close", null]]), "bordered");
  const save = button("Save filtered…", async () => {
    const own = /\.tsv$/i.test(meta.rel_path) ? "tsv" : "csv";
    const select = el("select", { id: "ui-format" }, el("option", { value: "csv", textContent: "CSV, comma separated (.csv)" }), el("option", { value: "tsv", textContent: "TSV, tab separated (.tsv)" }));
    select.value = store.get("tableFormat", own);
    if (!(await ask("Save filtered rows", [el("p", { className: "path", textContent: meta.path }), field("Format", select), el("p", { className: "hint-line", textContent: "The original file is not changed." })], [["Cancel", null], ["Save…", true, "primary"]]))) return;
    store.set("tableFormat", select.value);
    try {
      const name = `${baseName(meta)}-filtered.${select.value}`;
      if (await invoke("export_table", { id, query, name })) status("Saved.");
    } catch (e) { fail(e); }
  }, "bordered");
  let body = null;
  let loadTicket = 0;
  async function load(append) {
    const mine = ++loadTicket;
    try {
      const page = await invoke("table", { id, query });
      if (mine !== loadTicket || ticket !== request) return;
      if (!append) {
        const header = el("tr", {}, el("th"), ...page.columns.map((name, i) => {
          const arrow = query.sort === i ? (query.descending ? " ▼" : " ▲") : "";
          const th = el("th", { title: "Sort" }, el("small", { textContent: letters(i) }), name + arrow);
          // Ascending, then descending, then file order.
          th.append(el("button", { type: "button", className: "stats", textContent: "Σ", title: "Column summary",
            onclick: (e) => { e.stopPropagation(); showStats(id, query, i); } }));
          th.onclick = () => {
            if (query.sort !== i) Object.assign(query, { sort: i, descending: false });
            else if (!query.descending) query.descending = true;
            else query.sort = null;
            query.offset = 0;
            load(false);
          };
          return th;
        }));
        body = el("tbody");
        grid.replaceChildren(el("table", {}, el("thead", {}, header), body));
      }
      for (const row of page.rows) {
        body.append(el("tr", {}, el("th", { textContent: row.number }),
          ...page.columns.map((_, i) => el("td", { title: row.cells[i] ?? "" }, ...marked(row.cells[i] ?? "", page.marks, i)))));
      }
      count.classList.toggle("warning", Boolean(page.error));
      count.textContent = page.error ? page.error : `${page.matched} of ${page.total} rows · ${page.columns.length} columns${page.truncated ? " · file cut off at this row limit" : ""} · click a cell to copy`;
      more.hidden = query.offset + page.rows.length >= page.matched;
    } catch (e) { fail(e); }
  }
  grid.onclick = async (e) => {
    const cell = e.target.closest("td");
    if (!cell) return;
    await navigator.clipboard.writeText(cell.textContent);
    status("Cell copied");
  };
  let wait;
  filter.oninput = () => {
    clearTimeout(wait);
    wait = setTimeout(() => { query.filter = filter.value; query.offset = 0; load(false); }, 150);
  };
  if (!fromHistory && id !== current) visit(id);
  current = id;
  status("");
  $("ui-title").textContent = meta.title;
  setView("sheet");
  $("ui-doc").replaceChildren(el("div", { className: "sheet-bar" }, filter, help, save, count), grid, more);
  $("ui-info").replaceChildren(el("p", { className: "path", textContent: meta.path }), el("p", { textContent: `${meta.bytes} bytes` }));
  $("ui-scroll").scrollTop = 0;
  markCurrent();
  updateBar();
  await load(false);
}

const FILTER_HELP = `Every term must match. Case is ignored.

paid              any cell contains "paid"
"new york"        a phrase
-test             exclude rows containing "test"
/^ab\\d+/          regular expression

status:pai        column contains
status=paid       column equals
status!=paid      column does not equal
amount>100        also >=  <  <=
status=""         empty cells
"first name":ann  column names with spaces need quotes`;

// Cell text with the searched parts wrapped in <mark>, built as text nodes only.
function marked(text, marks, column) {
  const lower = text.toLowerCase();
  const spans = [];
  // Lowercasing can change the length of some characters; skip marking then.
  if (lower.length === text.length) {
    for (const m of marks) {
      if (m.column !== null && m.column !== column) continue;
      for (let at = lower.indexOf(m.text); at >= 0; at = lower.indexOf(m.text, at + m.text.length)) spans.push([at, at + m.text.length]);
    }
  }
  const out = [];
  let done = 0;
  for (const [from, to] of spans.sort((a, b) => a[0] - b[0])) {
    if (to <= done) continue;
    const start = Math.max(from, done);
    out.push(text.slice(done, start), el("mark", { textContent: text.slice(start, to) }));
    done = to;
  }
  out.push(text.slice(done));
  return out;
}

async function showStats(id, query, column) {
  try {
    const s = await invoke("column_stats", { id, query, column });
    const format = (n) => n.toLocaleString(undefined, { maximumFractionDigits: 4 });
    const lines = [["Rows", s.rows], ["Empty", s.empty], ["Distinct", s.distinct]];
    if (s.numbers) lines.push(["Numbers", s.numbers], ["Sum", s.sum], ["Average", s.sum / s.numbers], ["Min", s.min], ["Max", s.max]);
    const table = (rows) => el("table", { className: "summary" }, ...rows.map(([k, v]) => el("tr", {}, el("td", { textContent: k }), el("td", { textContent: typeof v === "number" ? format(v) : v }))));
    await ask(`Column: ${s.name}`, [el("p", { className: "path", textContent: "Counts cover the filtered rows." }), table(lines), el("h2", { textContent: "Most frequent" }), table(s.top)], [["Close", null]]);
  } catch (e) { fail(e); }
}
