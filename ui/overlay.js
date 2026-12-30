const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

/** In points: moving less than this while pressing is still a click. */
const CLICK = 8;
/** Half the size of the frame around a click. */
const FRAME = 70;

const codes = document.getElementById("codes");
/** The box being drawn, or around the place that is searched. */
const frame = document.getElementById("frame");
const hint = document.getElementById("hint");

/** Counts the searches. Anything that belongs to an earlier one is ignored. */
let search = 0;
/** Where the running search began, or null. */
let searching = null;
/** Where the button went down, while it is down. */
let pressed = null;
let slow;

function say(text, miss = false) {
  hint.textContent = text;
  hint.classList.toggle("miss", miss);
}

const welcome = () => say("Click a code to copy it, or drag a box around it. Esc to cancel.");

const far = (a, b) => Math.hypot(a.x - b.x, a.y - b.y) > CLICK;

/** A spot in points as fractions of the screen. */
const fractions = ({ x, y }) => [x / window.innerWidth, y / window.innerHeight];

function draw(shape, corners) {
  shape.setAttribute("points", corners.map((corner) => corner.join(",")).join(" "));
}

function drawFrame(a, b) {
  const [[left, top], [right, bottom]] = [fractions(a), fractions(b)];
  draw(frame, [[left, top], [right, top], [right, bottom], [left, bottom]]);
}

/** Frames the outlined code at a click, or else the area around it. */
function frameClick(spot) {
  const code = document.elementFromPoint(spot.x, spot.y)?.closest("#codes polygon");
  if (code) {
    const { left, top, right, bottom } = code.getBoundingClientRect();
    drawFrame({ x: left, y: top }, { x: right, y: bottom });
  } else {
    drawFrame({ x: spot.x - FRAME, y: spot.y - FRAME }, { x: spot.x + FRAME, y: spot.y + FRAME });
  }
}

function endSearch() {
  search += 1;
  searching = null;
  clearTimeout(slow);
  frame.removeAttribute("points");
  document.body.classList.remove("reading", "searching");
}

/** Resolves once the page has really been redrawn. */
const redrawn = () =>
  new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));

/** Looks at one spot, or in a box if there is a `to`. Drops an earlier search. */
async function pick(from, to) {
  endSearch();
  const mine = search;
  searching = from;
  if (to) drawFrame(from, to);
  else frameClick(from);
  welcome();
  document.body.classList.add("reading", "searching");
  await redrawn();
  if (mine !== search) return;
  const answer = await invoke("pick", {
    click: mine,
    from: fractions(from),
    to: to && fractions(to),
  }).catch(() => "nothing");
  if (mine !== search) return;
  endSearch();
  if (answer === "nothing") {
    say("No code could be read there. Drag a box around it, or press Esc and zoom in on it first.", true);
  } else {
    welcome();
  }
}

listen("start", () => {
  endSearch();
  pressed = null;
  codes.replaceChildren();
  welcome();
});

listen("codes", ({ payload }) => {
  codes.replaceChildren(
    ...payload.map(({ corners, read }) => {
      const shape = document.createElementNS("http://www.w3.org/2000/svg", "polygon");
      shape.classList.toggle("unread", !read);
      draw(shape, corners);
      return shape;
    }),
  );
});

// The picture is taken, so our own drawings can no longer cover a code. Most
// codes are read at once; only mention it when one takes longer.
listen("captured", ({ payload }) => {
  if (payload !== search) return;
  document.body.classList.remove("reading");
  slow = setTimeout(() => say("Looking closer… Esc to stop."), 250);
});

document.addEventListener("pointerdown", (event) => {
  event.preventDefault();
  if (event.button !== 0) return invoke("cancel");
  pressed = { x: event.clientX, y: event.clientY };
  // So that a box can be drawn right up to the edge of the screen.
  document.documentElement.setPointerCapture(event.pointerId);
});

document.addEventListener("pointermove", (event) => {
  const spot = { x: event.clientX, y: event.clientY };
  if (pressed && far(pressed, spot)) drawFrame(pressed, spot);
});

document.addEventListener("pointerup", (event) => {
  if (event.button !== 0 || !pressed) return;
  const from = pressed;
  const to = { x: event.clientX, y: event.clientY };
  pressed = null;
  if (far(from, to)) return pick(from, to);
  // A second click at the same place would only start the same search again.
  if (searching && !far(searching, from)) return;
  pick(from, null);
});

document.addEventListener("pointercancel", () => {
  pressed = null;
  if (!searching) frame.removeAttribute("points");
});

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") invoke("cancel");
});
document.addEventListener("mouseenter", () => invoke("focus"));
document.addEventListener("contextmenu", (event) => event.preventDefault());

welcome();
