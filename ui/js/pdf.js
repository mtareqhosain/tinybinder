"use strict";
// ---- PDF pages ----
let pdfView = null; // { id, picks, zoom }
let pageWatcher;
const pdfChanged = () => Boolean(pdfView && (pdfView.picks.length !== pdfView.count || pdfView.picks.some((p, i) => p.page !== i || p.rotate)));

async function openPdf(id, fromHistory) {
  const ticket = ++request;
  const meta = docs.find((d) => d.id === id);
  if (!fromHistory && id !== current) visit(id);
  current = id;
  status("");
  setView("pages");
  $("ui-title").textContent = meta.title;
  $("ui-doc").replaceChildren(el("p", { className: "hint", textContent: "Opening…" }));
  $("ui-info").replaceChildren(el("p", { className: "path", textContent: meta.path }), el("p", { textContent: `${meta.bytes} bytes` }));
  $("ui-scroll").scrollTop = 0;
  markCurrent();
  updateBar();
  try {
    const sizes = await invoke("pdf_pages", { id });
    if (ticket !== request) return;
    pdfView = { id, count: sizes.length, zoom: 1, picks: sizes.map((size, page) => ({ page, rotate: 0, size, src: "", width: 0 })) };
    drawPdf();
  } catch (e) {
    if (ticket !== request) return;
    $("ui-doc").replaceChildren();
    fail(e);
  }
}

function drawPdf() {
  const view = pdfView;
  pageWatcher?.disconnect();
  const zoom = (by) => { view.zoom = Math.max(0.4, Math.min(2.5, by ? view.zoom * by : 1)); drawPdf(); };
  const tool = (text, title, onclick, disabled = false) => Object.assign(button(text, onclick, "bordered"), { title, disabled });
  const bar = el("div", { className: "sheet-bar pdf-bar" },
    tool("−", "Zoom out", () => zoom(0.8)), el("span", { className: "path", textContent: `${Math.round(view.zoom * 100)}%` }), tool("+", "Zoom in", () => zoom(1.25)),
    el("span", { className: "path grow", textContent: `${view.picks.length} of ${view.count} pages` }),
    tool("Reset", "Undo all page changes", () => {
      view.picks.sort((a, b) => a.page - b.page);
      openPdf(view.id, true);
    }, !pdfChanged()),
    Object.assign(tool("Save as new PDF…", "The original file is not changed", savePdf, !pdfChanged()), { id: "ui-pdf-save" }));

  pageWatcher = new IntersectionObserver((entries) => {
    for (const e of entries) if (e.isIntersecting) loadPage(e.target);
  }, { root: $("ui-scroll"), rootMargin: "600px 0px" });

  const move = (i, by) => { [view.picks[i], view.picks[i + by]] = [view.picks[i + by], view.picks[i]]; drawPdf(); };
  const nodes = view.picks.map((pick, i) => {
    const turned = pick.rotate % 180 !== 0;
    const { width, height } = pick.size;
    const [w, h] = turned ? [height, width] : [width, height];
    const img = el("img", { alt: `Page ${pick.page + 1}`, src: pick.src || "data:," });
    img.style.width = turned ? `${(width / height) * 100}%` : "100%";
    img.style.transform = `translate(-50%, -50%) rotate(${pick.rotate}deg)`;
    const sheet = el("div", { className: "sheet-page" }, img);
    sheet.style.aspectRatio = `${w} / ${h}`;
    sheet.pick = pick;
    pageWatcher.observe(sheet);
    const turn = (by) => { pick.rotate = (pick.rotate + by + 360) % 360; drawPdf(); };
    const figure = el("figure", {},
      el("figcaption", {}, el("span", { textContent: `Page ${pick.page + 1}` }),
        tool("⟲", "Turn left", () => turn(-90)), tool("⟳", "Turn right", () => turn(90)),
        tool("↑", "Move up", () => move(i, -1), i === 0), tool("↓", "Move down", () => move(i, 1), i === view.picks.length - 1),
        tool("✕", "Remove page", () => { view.picks.splice(i, 1); drawPdf(); }, view.picks.length === 1)),
      sheet);
    figure.style.width = `${Math.round(Math.min(760, w * 1.33) * view.zoom)}px`;
    return figure;
  });
  const top = $("ui-scroll").scrollTop;
  $("ui-doc").replaceChildren(bar, ...nodes);
  $("ui-scroll").scrollTop = top;
}

// Pages are drawn by the core only when they come near the screen.
async function loadPage(sheet) {
  const view = pdfView;
  const pick = sheet.pick;
  const turned = pick.rotate % 180 !== 0;
  const shown = turned ? sheet.clientHeight : sheet.clientWidth;
  const width = Math.min(2400, Math.round((shown || 600) * (window.devicePixelRatio || 1)));
  if (pick.width >= width) return;
  pick.width = width;
  try {
    pick.src = await invoke("pdf_page", { id: view.id, page: pick.page, width });
    if (view === pdfView && sheet.isConnected) sheet.firstChild.src = pick.src;
  } catch (e) { pick.width = 0; fail(e); }
}

async function savePdf() {
  const view = pdfView;
  const meta = docs.find((d) => d.id === view.id);
  try {
    const added = await invoke("pdf_save", { id: view.id, pages: view.picks.map(({ page, rotate }) => ({ page, rotate })), name: `${baseName(meta)}-edited.pdf` });
    if (!added) return;
    pdfView = null;
    await showAdded(added);
    status("Saved.");
  } catch (e) { fail(e); }
}
