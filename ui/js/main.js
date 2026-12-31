"use strict";
// Loaded last: everything it starts is defined by now.
listen("doc-changed", async ({ payload }) => {
  await refresh().catch(fail);
  if (!current || !payload.includes(current)) return;
  // Never replace text or page edits in progress; saving will report the conflict.
  if (pdfChanged()) status("This file changed on disk.");
  else if (!editing) open(current, null, true);
  else if (!saving) status("This file changed on disk.");
}).then(refresh).catch(fail);

setTheme(store.get("theme", "auto"));
booted = true;
updateBar();

// Shortcuts are written with ⌘; show Ctrl on Windows and Linux.
if (!IS_MAC) {
  const rename = (text) => text.replaceAll("⌘", "Ctrl+");
  const fix = (node) => {
    if (node.nodeType === Node.TEXT_NODE) {
      if (node.parentElement?.closest("#ui-doc, #ui-editor")) return; // never touch documents
      if (node.data.includes("⌘")) node.data = rename(node.data);
    } else if (node.nodeType === Node.ELEMENT_NODE) {
      if (node.id === "ui-doc") return;
      for (const name of ["title", "aria-label"]) {
        const value = node.getAttribute(name);
        if (value?.includes("⌘")) node.setAttribute(name, rename(value));
      }
      for (const child of node.childNodes) fix(child);
    }
  };
  fix(document.body);
  new MutationObserver((changes) => changes.forEach((c) => c.addedNodes.forEach(fix)))
    .observe(document.body, { childList: true, subtree: true });
}
