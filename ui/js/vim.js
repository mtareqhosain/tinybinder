"use strict";
// Vim motions for the editor, and vim scrolling keys while reading. Off unless chosen in Settings.
(() => {
  const editor = $("ui-editor");
  const badge = el("div", { id: "ui-vim", hidden: true });
  $("ui-work").append(badge);

  let mode = "normal"; // normal, insert, visual, line or command
  let count = "";
  let pending = ""; // d, c, y or g waiting for the next key
  let command = "";
  let register = { text: "", lines: false };
  let anchor = 0; // other end of a visual selection
  let head = 0;
  let column = null; // kept while moving up and down
  // Own undo steps: WebKit merges several deletions into one of its own.
  let past = [];
  let future = [];
  const remember = () => { past.push(text()); future = []; if (past.length > 200) past.shift(); };

  const on = () => Boolean(prefs.vim);
  const visual = () => mode === "visual" || mode === "line";

  const text = () => editor.value;
  const lineStart = (at) => text().lastIndexOf("\n", at - 1) + 1;
  const lineEnd = (at) => { const i = text().indexOf("\n", at); return i < 0 ? text().length : i; };
  const firstWord = (at) => { const from = lineStart(at); return from + /^[ \t]*/.exec(text().slice(from, lineEnd(from)))[0].length; };
  const kind = (c) => (/\s/.test(c) ? 0 : /[\p{L}\p{N}_]/u.test(c) ? 1 : 2);

  function wordForward(at) {
    const t = text();
    const start = kind(t[at] || " ");
    while (start && at < t.length && kind(t[at]) === start) at++;
    while (at < t.length && !kind(t[at])) at++;
    return at;
  }
  function wordBack(at) {
    const t = text();
    at--;
    while (at > 0 && !kind(t[at])) at--;
    while (at > 0 && kind(t[at - 1]) === kind(t[at])) at--;
    return Math.max(0, at);
  }
  function wordEnd(at) {
    const t = text();
    at++;
    while (at < t.length && !kind(t[at])) at++;
    while (at + 1 < t.length && kind(t[at + 1]) === kind(t[at])) at++;
    return Math.min(at, t.length);
  }
  function vertical(at, by) {
    column ??= at - lineStart(at);
    let from = lineStart(at);
    for (let i = 0; i < Math.abs(by); i++) {
      if (by > 0 ? lineEnd(from) >= text().length : from === 0) break;
      from = by > 0 ? lineEnd(from) + 1 : lineStart(from - 1);
    }
    return Math.min(from + column, lineEnd(from));
  }
  function nthLine(n) {
    let at = 0;
    for (let i = 1; i < n && lineEnd(at) < text().length; i++) at = lineEnd(at) + 1;
    return at;
  }

  // Where a motion key leads, or null. `lines` takes whole lines; `inclusive` takes the target too.
  function motion(key, at, times, counted) {
    const repeat = (step) => { for (let i = 0; i < times; i++) at = step(at); return { to: at }; };
    switch (key) {
      case "h": case "ArrowLeft": case "Backspace": return { to: Math.max(lineStart(at), at - times) };
      case "l": case "ArrowRight": case " ": return { to: Math.min(lineEnd(at), at + times) };
      case "j": case "ArrowDown": case "Enter": return { to: vertical(at, times), lines: true };
      case "k": case "ArrowUp": return { to: vertical(at, -times), lines: true };
      case "w": return repeat(wordForward);
      case "b": return repeat(wordBack);
      case "e": return { ...repeat(wordEnd), inclusive: true };
      case "0": return { to: lineStart(at) };
      case "^": return { to: firstWord(at) };
      case "$": return { to: lineEnd(vertical(at, times - 1)) };
      case "G": return { to: counted ? nthLine(times) : lineStart(text().length), lines: true };
      case "gg": return { to: nthLine(times), lines: true };
      default: return null;
    }
  }

  // Long lines wrap, so plain j and k step over screen lines, not file lines.
  function screenLines(at, by) {
    const selection = getSelection();
    editor.setSelectionRange(at, at);
    for (let i = 0; i < Math.min(Math.abs(by), 500); i++) selection.modify("move", by > 0 ? "forward" : "backward", "line");
    return editor.selectionStart;
  }

  function scrollToCaret(at) {
    const height = parseFloat(getComputedStyle(editor).lineHeight) || 20;
    const top = (text().slice(0, at).split("\n").length - 1) * height;
    if (top < editor.scrollTop) editor.scrollTop = top;
    else if (top + 2 * height > editor.scrollTop + editor.clientHeight) editor.scrollTop = top + 2 * height - editor.clientHeight;
  }

  function moveTo(at) {
    head = Math.max(0, Math.min(at, text().length));
    if (mode === "line") {
      editor.setSelectionRange(lineStart(Math.min(anchor, head)), lineEnd(Math.max(anchor, head)));
    } else if (mode === "visual") {
      editor.setSelectionRange(Math.min(anchor, head), Math.min(text().length, Math.max(anchor, head) + 1));
    } else if (mode === "insert") editor.setSelectionRange(head, head);
    else {
      // As in Vim, the cursor sits on a character, shown by selecting it.
      if (head === lineEnd(head) && head > lineStart(head)) head--;
      editor.setSelectionRange(head, head < lineEnd(head) ? head + 1 : head);
    }
    scrollToCaret(head);
  }

  function show() {
    badge.hidden = !on() || editor.hidden;
    badge.textContent = mode === "command" ? `:${command}` : `${{ normal: "NORMAL", insert: "INSERT", visual: "VISUAL", line: "V-LINE" }[mode]}  ${count}${pending}`;
    editor.classList.toggle("vim-normal", on() && mode !== "insert");
  }
  function setMode(next) {
    mode = next;
    count = pending = command = "";
    show();
  }

  // Edits go through execCommand, so undo works and the preview updates.
  function replace(from, to, value) {
    editor.setSelectionRange(from, to);
    if (value) document.execCommand("insertText", false, value);
    else if (to > from) document.execCommand("delete");
  }
  function insertAt(at) {
    setMode("insert");
    editor.setSelectionRange(at, at);
  }

  // Puts back an earlier text, changing only the part that differs.
  function travel(from, to) {
    let next = from.pop();
    while (next !== undefined && next === text()) next = from.pop();
    if (next === undefined) return;
    to.push(text());
    const now = text();
    let start = 0;
    while (start < now.length && now[start] === next[start]) start++;
    let end = 0;
    while (end < now.length - start && end < next.length - start && now[now.length - 1 - end] === next[next.length - 1 - end]) end++;
    replace(start, now.length - end, next.slice(start, next.length - end));
    moveTo(start);
  }

  // d, c or y over a range.
  function operate(op, from, to, lines) {
    if (lines) {
      from = lineStart(from);
      to = lineEnd(to);
    }
    register = { text: text().slice(from, to), lines };
    if (op === "y") {
      navigator.clipboard.writeText(register.text).catch(() => {});
      setMode("normal");
      return moveTo(from);
    }
    // Deleting whole lines takes one line break with them.
    if (lines && op === "d") {
      if (to < text().length) to++;
      else if (from > 0) from--;
    }
    remember();
    replace(from, to, "");
    if (op === "c") return insertAt(from);
    setMode("normal");
    moveTo(lines ? firstWord(Math.min(from, text().length)) : from);
  }

  function paste(after) {
    const at = editor.selectionStart;
    const { text: value, lines } = register;
    if (!value && !lines) return;
    remember();
    if (!lines) {
      replace(after ? Math.min(at + 1, lineEnd(at)) : at, after ? Math.min(at + 1, lineEnd(at)) : at, value);
      return moveTo(editor.selectionStart - 1);
    }
    const spot = after ? lineEnd(at) : lineStart(at);
    replace(spot, spot, after ? `\n${value}` : `${value}\n`);
    moveTo(firstWord(after ? spot + 1 : spot));
  }

  function run(command) {
    if (command === "w") saveDialog();
    else if (command === "q") stopEdit();
    else if (command === "wq" || command === "x") saveDialog(true).then((saved) => saved && stopEdit());
    else status(`Not a command: ${command}`);
  }

  // f, F, t and T: to a character on this line, alone or after d, c or y.
  function find(how, char) {
    const op = pending.slice(0, -1);
    const at = visual() ? head : editor.selectionStart;
    const times = Math.min(Number(count) || 1, 1000);
    const forward = how === "f" || how === "t";
    count = pending = "";
    let to = at;
    for (let i = 0; i < times && to >= 0; i++) to = forward ? text().indexOf(char, to + 1) : to > 0 ? text().lastIndexOf(char, to - 1) : -1;
    if (char.length !== 1 || to < lineStart(at) || to > lineEnd(at) || to < 0) return show();
    if (how === "t") to--;
    if (how === "T") to++;
    if (!op) { moveTo(to); return show(); }
    return operate(op, Math.min(at, to), forward ? to + 1 : at, false);
  }

  // iw and aw.
  function word(op, around, object) {
    count = pending = "";
    const t = text();
    const at = visual() ? head : editor.selectionStart;
    if (object !== "w" || at >= lineEnd(at)) return show();
    let from = at;
    let to = at + 1;
    while (from > lineStart(at) && kind(t[from - 1]) === kind(t[at])) from--;
    while (to < lineEnd(at) && kind(t[to]) === kind(t[at])) to++;
    if (around === "a") while (to < lineEnd(at) && !kind(t[to])) to++;
    if (op !== "v") return operate(op, from, to, false);
    anchor = from; // viw and vaw select the word
    moveTo(to - 1);
    show();
  }

  function key(k) {
    if (mode === "command") {
      if (k === "Enter") { const typed = command; setMode("normal"); run(typed); }
      else if (k === "Escape" || (k === "Backspace" && !command)) setMode("normal");
      else if (k === "Backspace") { command = command.slice(0, -1); show(); }
      else if (k.length === 1) { command += k; show(); }
      return;
    }
    if (k === "Escape") {
      const at = visual() ? head : editor.selectionStart;
      setMode("normal");
      return moveTo(at);
    }
    if (/[fFtT]$/.test(pending)) return find(pending.slice(-1), k);
    if (/[dcy][ia]$/.test(pending)) return word(pending[0], pending[1], k);
    if (visual() && /^[ia]$/.test(pending)) return word("v", pending, k);
    if (visual() && !pending && (k === "i" || k === "a")) { pending = k; return show(); }
    if (/^[dcy]$/.test(pending) && (k === "i" || k === "a")) { pending += k; return show(); }
    if (/^[dcy]?$/.test(pending) && k.length === 1 && "fFtT".includes(k)) { pending += k; return show(); }
    if (/^[1-9]$/.test(k) || (k === "0" && count)) { count += k; return show(); }
    const times = Math.min(Number(count) || 1, 10000);
    const counted = Boolean(count);
    const at = visual() ? head : editor.selectionStart;
    if (!["j", "k", "ArrowUp", "ArrowDown", "Enter"].includes(k)) column = null;

    if (k === "g" && !pending.endsWith("g")) { pending += "g"; return show(); }
    const name = pending.endsWith("g") ? `g${k}` : k;
    const op = pending.replace("g", "");
    if (op && name === op) { // dd, yy, cc
      const last = vertical(at, times - 1);
      return operate(op, at, last, true);
    }
    // As in Vim, "cw" stops at the end of the word.
    const down = { j: 1, ArrowDown: 1, k: -1, ArrowUp: -1 }[name];
    if (down && !op && mode === "normal") {
      column ??= at - lineStart(at);
      count = pending = "";
      moveTo(screenLines(at, down * times));
      return show();
    }
    const found = motion(op === "c" && name === "w" ? "e" : name, at, times, counted);
    if (found) {
      count = pending = "";
      if (!op) { moveTo(found.to); return show(); }
      const from = Math.min(at, found.to);
      let to = Math.max(at, found.to) + (found.inclusive ? 1 : 0);
      if (name === "w") to = Math.min(to, lineEnd(from)); // dw on the last word keeps the line break
      return operate(op, from, to, Boolean(found.lines));
    }
    count = pending = "";
    if (op) return show(); // not a motion, so the operator is dropped

    if (visual()) {
      if (k === "v" || k === "V") return key("Escape");
      if ("dxyc".includes(k)) {
        const lines = mode === "line";
        const from = Math.min(anchor, head);
        const to = lines ? Math.max(anchor, head) : Math.max(anchor, head) + 1;
        return operate(k === "x" ? "d" : k, from, to, lines);
      }
      return show();
    }
    switch (k) {
      case "i": remember(); return insertAt(at);
      case "s": remember(); replace(at, Math.min(lineEnd(at), at + times), ""); return insertAt(at);
      case "a": remember(); return insertAt(Math.min(at + 1, lineEnd(at)));
      case "I": remember(); return insertAt(firstWord(at));
      case "A": remember(); return insertAt(lineEnd(at));
      case "o": case "O": {
        const spot = k === "o" ? lineEnd(at) : lineStart(at);
        const indent = text().slice(lineStart(at), firstWord(at));
        remember();
        setMode("insert");
        replace(spot, spot, k === "o" ? `\n${indent}` : `${indent}\n`);
        if (k === "O") editor.setSelectionRange(spot + indent.length, spot + indent.length);
        return;
      }
      case "v": case "V": anchor = at; setMode(k === "v" ? "visual" : "line"); return moveTo(at);
      case "d": case "c": case "y": pending = k; count = counted ? String(times) : ""; return show();
      case "D": return operate("d", at, lineEnd(at), false);
      case "C": return operate("c", at, lineEnd(at), false);
      case "x": return operate("d", at, Math.min(lineEnd(at), at + times), false);
      case "p": case "P": for (let i = 0; i < times; i++) paste(k === "p"); return show();
      case "u": for (let i = 0; i < times; i++) travel(past, future); return show();
      case "/": return openFind("");
      case "n": case "N": return move(k === "n" ? 1 : -1);
      case ":": setMode("command"); return;
      default: return show();
    }
  }

  editor.addEventListener("keydown", (e) => {
    if (!on() || e.metaKey || e.altKey || e.isComposing) return;
    if (e.ctrlKey) {
      if (mode !== "insert" && e.key === "r") { e.preventDefault(); travel(future, past); }
      else if (e.key === "[") { e.preventDefault(); key("Escape"); }
      return;
    }
    if (mode === "insert") {
      if (e.key !== "Escape") return;
      e.preventDefault();
      const at = editor.selectionStart;
      setMode("normal");
      return moveTo(Math.max(lineStart(at), at - 1));
    }
    if (["Shift", "Control", "Alt", "Meta", "CapsLock"].includes(e.key)) return;
    e.preventDefault();
    e.stopImmediatePropagation(); // Tab must not insert spaces outside insert mode
    key(e.key);
  }, true);

  // Reading view: j k, d u, gg G, / n N.
  let lastG = 0;
  document.addEventListener("keydown", (e) => {
    if (!on() || e.metaKey || e.altKey || e.ctrlKey || e.defaultPrevented || $("ui-dialog").open) return;
    if (e.target.closest?.("input, textarea, select, button, summary")) return;
    const pane = $("ui-scroll");
    const by = { j: 60, k: -60, d: pane.clientHeight / 2, u: -pane.clientHeight / 2 }[e.key];
    if (by) pane.scrollTop += by;
    else if (e.key === "G") pane.scrollTop = pane.scrollHeight;
    else if (e.key === "g") {
      if (Date.now() - lastG < 600) pane.scrollTop = 0;
      lastG = Date.now();
    } else if (e.key === "/") DIRECT.KeyF();
    else if (e.key === "n" || e.key === "N") move(e.key === "n" ? 1 : -1);
    else return;
    e.preventDefault();
  });

  // Every new editing session starts in normal mode.
  new MutationObserver(() => { past = []; future = []; setMode("normal"); }).observe(editor, { attributeFilter: ["hidden"] });
  window.vimChanged = () => setMode("normal");
})();
