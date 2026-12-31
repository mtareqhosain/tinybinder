"use strict";
// Find in the open document. Matches are painted with the Highlight API, so the page is not changed.
const BLOCKS = "p,li,td,th,pre,h1,h2,h3,h4,h5,h6,summary,dt,dd,div,blockquote,article";
let found = []; // Ranges in the rendered document, or [from, to] pairs in the editor
let at = -1;
let matchCase = false;

const fold = (text) => {
  const lower = matchCase ? text : text.toLowerCase();
  // Lowercasing can change the length of some characters, which would shift every offset.
  return lower.length === text.length ? lower : text;
};

function positions(text, needle) {
  const out = [];
  for (let i = text.indexOf(needle); i >= 0; i = text.indexOf(needle, i + needle.length)) out.push(i);
  return out;
}

// Text of each block, so a match can cross bold or links but not paragraphs.
function ranges(needle) {
  const blocks = new Map();
  const walker = document.createTreeWalker($("ui-doc"), NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (node.parentElement.closest(".copy")) continue;
    const block = node.parentElement.closest(BLOCKS);
    if (!blocks.has(block)) blocks.set(block, []);
    blocks.get(block).push(node);
  }
  const out = [];
  for (const nodes of blocks.values()) {
    const starts = [];
    let text = "";
    for (const node of nodes) { starts.push(text.length); text += node.data; }
    const locate = (offset, end) => {
      let i = starts.length - 1;
      while (i > 0 && (end ? starts[i] >= offset : starts[i] > offset)) i--;
      return [nodes[i], offset - starts[i]];
    };
    for (const from of positions(fold(text), needle)) {
      const range = new Range();
      range.setStart(...locate(from, false));
      range.setEnd(...locate(from + needle.length, true));
      out.push(range);
    }
  }
  return out;
}

function paint() {
  CSS.highlights.delete("find");
  CSS.highlights.delete("find-current");
  if (editing || !found.length) return;
  CSS.highlights.set("find", new Highlight(...found));
  CSS.highlights.set("find-current", new Highlight(found[at]));
}

function show() {
  $("ui-find-count").textContent = found.length ? `${at + 1} of ${found.length}` : $("ui-find").value ? "No matches" : "";
  paint();
  if (!found.length) return;
  if (editing) {
    const editor = $("ui-editor");
    const [from, to] = found[at];
    editor.setSelectionRange(from, to);
    const line = editor.value.slice(0, from).split("\n").length;
    editor.scrollTop = Math.max(0, (line - 1) * parseFloat(getComputedStyle(editor).lineHeight) - editor.clientHeight / 2);
  } else {
    found[at].startContainer.parentElement.scrollIntoView({ block: "center" });
  }
}

function search() {
  const needle = fold($("ui-find").value);
  if (!needle) found = [];
  else if (editing) found = positions(fold($("ui-editor").value), needle).map((i) => [i, i + needle.length]);
  else found = ranges(needle);
  at = found.length ? 0 : -1;
  show();
}

function move(by) {
  if (!found.length) return;
  at = (at + by + found.length) % found.length;
  show();
}

function openFind(text) {
  if (!current || (isTable(current) && !editing)) return;
  $("ui-findbar").hidden = false;
  if (typeof text === "string") $("ui-find").value = text;
  $("ui-find").select();
  search();
}

function closeFind() {
  $("ui-findbar").hidden = true;
  found = [];
  paint();
}

$("ui-find").oninput = search;
$("ui-find").onkeydown = (e) => {
  if (e.key === "Enter") { e.preventDefault(); move(e.shiftKey ? -1 : 1); }
  else if (e.key === "Escape") { e.preventDefault(); closeFind(); }
};
$("ui-find-next").onclick = () => move(1);
$("ui-find-prev").onclick = () => move(-1);
$("ui-find-close").onclick = closeFind;
$("ui-find-case").onclick = () => {
  matchCase = !matchCase;
  $("ui-find-case").classList.toggle("on", matchCase);
  search();
};

// Search again when another document or a new preview is shown.
new MutationObserver(() => {
  if ($("ui-findbar").hidden) return;
  if (!current || (isTable(current) && !editing)) closeFind();
  else search();
}).observe($("ui-doc"), { childList: true });
