"use strict";
// ---- Opening files and drag and drop ----
async function showAdded({ ids, rejected }) {
  await refresh();
  if (ids.length) await open(ids[0]);
  if (rejected.length) status(rejected.join("; "), true);
}
function openFile() { invoke("open_file").then(showAdded, fail); }
$("ui-open").onclick = openFile;
for (const card of document.querySelectorAll("[data-do]")) card.onclick = () => $(card.dataset.do).click();
listen("drag", ({ payload }) => { $("ui-drop").hidden = !payload; }).catch(fail);
listen("opened", ({ payload }) => showAdded(payload).catch(fail)).catch(fail);
listen("failed", ({ payload }) => fail(payload)).catch(fail);
