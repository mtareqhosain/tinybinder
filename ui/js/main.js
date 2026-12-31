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
