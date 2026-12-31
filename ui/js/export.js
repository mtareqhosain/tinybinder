"use strict";
// ---- Export ----
async function exportDoc() {
  if ($("ui-export").disabled) return;
  const select = formatSelect(kindOf(current) === "word" ? ["pdf", "docx", "html", "md"] : ["pdf", "docx", "html"], "saveFormat", "pdf");
  const hint = el("p", { className: "hint-line", textContent: FORMATS[select.value][1] });
  select.onchange = () => { hint.textContent = FORMATS[select.value][1]; };
  const meta = docs.find((d) => d.id === current);
  if (!(await ask("Export", [el("p", { className: "path", textContent: meta.path }), field("Format", select), hint], [["Cancel", null], ["Export…", true, "primary"]]))) return;
  store.set("saveFormat", select.value);
  await exportAs(select.value, editing ? $("ui-editor").value : null);
}
$("ui-export").onclick = exportDoc;
