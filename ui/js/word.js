"use strict";
// ---- Word documents ----
async function editCopy() {
  const meta = docs.find((d) => d.id === current);
  try {
    const added = await invoke("edit_copy", { id: current, name: `${baseName(meta)}.md` });
    if (!added) return;
    await showAdded(added);
    startEdit();
  } catch (e) { fail(e); }
}
