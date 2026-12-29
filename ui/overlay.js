const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const outlines = document.getElementById("outlines");
const hint = document.getElementById("hint");
let busy = false;
let slow;

function say(text, miss = false) {
  hint.textContent = text;
  hint.classList.toggle("miss", miss);
}

function reset() {
  busy = false;
  clearTimeout(slow);
  document.body.classList.remove("reading");
  outlines.replaceChildren();
  say("Click a code to copy it. Esc to cancel.");
}

/** Resolves once the page has really been redrawn. */
const redrawn = () =>
  new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));

listen("start", reset);

listen("codes", ({ payload }) => {
  outlines.replaceChildren(
    ...payload.map((corners) => {
      const shape = document.createElementNS("http://www.w3.org/2000/svg", "polygon");
      shape.setAttribute("points", corners.map((corner) => corner.join(",")).join(" "));
      return shape;
    }),
  );
});

// The picture is taken, so our own drawings can no longer cover a code. Most
// codes are read at once; only mention it when one takes longer.
listen("captured", () => {
  document.body.classList.remove("reading");
  clearTimeout(slow);
  if (busy) slow = setTimeout(() => say("Reading…"), 250);
});

document.addEventListener("mousedown", async (event) => {
  event.preventDefault();
  if (event.button !== 0) return invoke("cancel");
  if (busy) return;
  busy = true;
  document.body.classList.add("reading");
  await redrawn();
  const found = await invoke("pick", {
    x: event.clientX / window.innerWidth,
    y: event.clientY / window.innerHeight,
  }).catch(() => false);
  busy = false;
  clearTimeout(slow);
  document.body.classList.remove("reading");
  if (!found) say("No code read there. If it is small or blurry, press Esc, zoom in on it and try again.", true);
});

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") invoke("cancel");
});
document.addEventListener("mouseenter", () => invoke("focus"));
document.addEventListener("contextmenu", (event) => event.preventDefault());

reset();
