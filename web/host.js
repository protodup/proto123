// Thin host (AGENTS rule 11): initialise WASM, forward raw events, run the effects the core
// asks for, and update the live region. The core decides what each effect means.
const grid = document.getElementById("grid");
const live = document.getElementById("live");

// One dispatcher for every effect. Each kind is added with the story that queues it, and an
// effect with no handler fails loudly rather than being dropped.
const handlers = {};

// Save as a download: the browser receives the package and saves it under the suggested name
// (FR-015). The hidden anchor is part of the page; the object URL is released after the click.
const downloadLink = document.getElementById("download");
handlers.download = (effect) => {
  const url = URL.createObjectURL(new Blob([effect.bytes()], { type: effect.mime() }));
  const link = downloadLink;
  link.href = url;
  link.download = effect.name();
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 0);
};

// Open a file. The picker is clicked inside the same user event that queued the pick, so the
// browser allows it. A chosen file over the core's limit is refused without being read (host-io
// §2); otherwise its bytes go back to the core. Closing the picker reports cancellation.
const picker = document.getElementById("picker");
let pendingPick = null;
handlers.pick = (effect) => {
  pendingPick = { token: effect.token(), maxBytes: effect.max_bytes() };
  picker.accept = effect.accept();
  picker.value = "";
  picker.click();
};
picker.addEventListener("change", async () => {
  const chosen = pendingPick;
  pendingPick = null;
  const file = picker.files[0];
  if (!chosen || !file) return;
  const app = window.wasmBindings;
  if (file.size > chosen.maxBytes) {
    run(app.io_failed(chosen.token, "too_large", 0, Date.now()));
    return;
  }
  const bytes = new Uint8Array(await file.arrayBuffer());
  run(app.io_loaded(chosen.token, file.name, bytes, Date.now()));
});
picker.addEventListener("cancel", () => {
  const chosen = pendingPick;
  pendingPick = null;
  if (chosen) run(window.wasmBindings.io_picker_cancelled(chosen.token, Date.now()));
});

function runEffect(effect) {
  const kind = effect.kind();
  const handler = handlers[kind];
  if (!handler) throw new Error(`proto123: no handler for effect "${kind}"`);
  handler(effect);
}

// Shows the reply's announcement, runs its effects in order, and reports whether the core consumed
// the event (FR-042). Frees the wasm objects once read.
function run(reply) {
  const announcement = reply.announce();
  const consumed = reply.consumed();
  const effects = reply.effects();
  reply.free();
  if (announcement) live.textContent = announcement;
  for (const effect of effects) {
    runEffect(effect);
    effect.free();
  }
  return consumed;
}

function gridBox() {
  const r = grid.getBoundingClientRect();
  return [Math.floor(r.width), Math.floor(r.height), window.devicePixelRatio || 1];
}

function modBits(e) {
  return (e.shiftKey ? 1 : 0) | (e.ctrlKey ? 2 : 0) | (e.altKey ? 4 : 0) | (e.metaKey ? 8 : 0);
}

window.addEventListener("TrunkApplicationStarted", () => {
  const app = window.wasmBindings;
  const [w, h, dpr] = gridBox();
  run(app.start("grid", w, h, dpr, Date.now()));

  grid.addEventListener("keydown", (e) => {
    const consumed = run(app.on_key(e.key, e.shiftKey, e.ctrlKey, e.altKey, e.metaKey, e.timeStamp, Date.now()));
    if (consumed) e.preventDefault();
  });

  const forwardPointer = (kind, e) => {
    const r = grid.getBoundingClientRect();
    const input = new app.PointerInput(kind, e.clientX - r.left, e.clientY - r.top, e.button, e.buttons, modBits(e), e.timeStamp);
    run(app.on_pointer(input, Date.now()));
    input.free();
  };

  grid.addEventListener("pointerdown", (e) => {
    grid.focus();
    if (grid.setPointerCapture) grid.setPointerCapture(e.pointerId);
    forwardPointer(0, e);
  });
  grid.addEventListener("pointermove", (e) => forwardPointer(1, e));
  grid.addEventListener("pointerup", (e) => forwardPointer(2, e));
  grid.addEventListener("pointerleave", (e) => forwardPointer(3, e));
  grid.addEventListener("wheel", (e) => {
    e.preventDefault();
    run(app.on_wheel(e.deltaX, e.deltaY, modBits(e), e.timeStamp, Date.now()));
  }, { passive: false });

  const resized = () => {
    const [cw, ch, cdpr] = gridBox();
    run(app.on_resize(cw, ch, cdpr, performance.now(), Date.now()));
  };
  new ResizeObserver(resized).observe(grid);
  window.addEventListener("resize", resized);

  grid.focus();
});
