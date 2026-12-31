"use strict";
// Side panels and the editor/preview split: show, hide, focus and resize. Remembered on this Mac.
(() => {
  const body = document.body;
  const work = $("ui-work");
  const saved = store.get("layout", {});
  const keep = () => store.set("layout", saved);
  const clamp = (n, low, high) => Math.min(high, Math.max(low, n));
  const narrow = () => innerWidth < 1100;

  function apply() {
    const style = body.style;
    style.setProperty("--side-w", `${saved.side || 272}px`);
    style.setProperty("--info-w", `${saved.info || 232}px`);
    work.style.setProperty("--split", `${saved.split || 50}%`);
    body.classList.toggle("no-left", Boolean(saved.noLeft));
    body.classList.toggle("no-right", Boolean(saved.noRight));
    // Two panes are cramped in a small window, so it starts with the editor alone.
    work.dataset.pane = saved.pane || (narrow() ? "edit" : "split");
    for (const b of panes.children) b.classList.toggle("current", b.value === work.dataset.pane);
    left.classList.toggle("on", !saved.noLeft);
    right.classList.toggle("on", !saved.noRight);
  }
  const set = (values) => { Object.assign(saved, values); keep(); apply(); };

  const icon = (title, path, onclick) => {
    const b = el("button", { type: "button", className: "icon", title, ariaLabel: title, onclick });
    b.innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="${path}"/></svg>`; // fixed markup
    return b;
  };
  const FRAME = "M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z";
  const toggleLeft = () => set({ noLeft: !saved.noLeft });
  const toggleRight = () => set({ noRight: !saved.noRight });
  const focus = () => {
    const both = saved.noLeft && saved.noRight;
    set({ noLeft: !both, noRight: !both });
  };
  const left = icon("Show or hide the file list (⌘Q b)", `${FRAME}M9 4v16`, toggleLeft);
  const right = icon("Show or hide the info panel (⌘Q r)", `${FRAME}M15 4v16`, toggleRight);
  right.id = "ui-toggle-right";
  left.id = "ui-toggle-left";
  const zen = icon("Focus: hide both panels (⌘Q m)", "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5", focus);
  zen.id = "ui-focus";

  const panes = el("div", { id: "ui-panes", className: "seg" }, ...[["edit", "Edit"], ["split", "Split"], ["view", "Preview"]].map(([key, label]) =>
    Object.assign(button(label, () => set({ pane: key })), { value: key })));
  const cyclePane = () => set({ pane: { edit: "split", split: "view", view: "edit" }[work.dataset.pane] });

  $("ui-bar").prepend(left);
  $("ui-pin").before(panes);
  $("ui-bar").append(zen, right);

  // A handle that reports the pointer position while dragged; a double click resets.
  function handle(id, onDrag, onReset) {
    const node = el("div", { id, className: "resizer", title: "Drag to resize, double-click to reset" });
    node.onpointerdown = (e) => {
      e.preventDefault();
      node.setPointerCapture?.(e.pointerId);
      body.classList.add("resizing");
      node.onpointermove = (move) => { onDrag(move.clientX); apply(); };
      node.onpointerup = node.onpointercancel = () => {
        node.onpointermove = null;
        body.classList.remove("resizing");
        keep();
      };
    };
    node.ondblclick = () => { onReset(); keep(); apply(); };
    return node;
  }
  const room = () => Math.max(200, innerWidth * 0.4);
  body.append(
    handle("ui-size-left", (x) => { saved.side = Math.round(clamp(x, 160, room())); }, () => delete saved.side),
    handle("ui-size-right", (x) => { saved.info = Math.round(clamp(innerWidth - x, 160, room())); }, () => delete saved.info));
  $("ui-editor").after(handle("ui-size-split", (x) => {
    const box = work.getBoundingClientRect();
    saved.split = clamp(Math.round(((x - box.left) / box.width) * 1000) / 10, 20, 80);
  }, () => delete saved.split));

  LEADER.push(...[
    ["KeyB", "b", "Show or hide file list", toggleLeft],
    ["KeyR", "r", "Show or hide info panel", toggleRight],
    ["KeyM", "m", "Focus mode", focus],
    ["KeyE", "e", "Edit, split or preview", cyclePane],
  ].map(([code, show, label, run]) => ({ code, shift: false, show, label, run })));
  apply();
})();
