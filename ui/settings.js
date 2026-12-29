const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

let settings;
let recording = false;

const MODIFIERS = [
  // [event property, name the app uses, Mac symbol, Windows name]
  ["ctrlKey", "Control", "⌃", "Ctrl"],
  ["altKey", "Alt", "⌥", "Alt"],
  ["shiftKey", "Shift", "⇧", "Shift"],
  ["metaKey", "Super", "⌘", "Win"],
];

function pretty(shortcut) {
  const parts = shortcut.split("+").map((part) => {
    const modifier = MODIFIERS.find(([, name]) => name === part);
    if (modifier) return settings.mac ? modifier[2] : modifier[3];
    return part.replace(/^(Key|Digit)/, "");
  });
  return parts.join(settings.mac ? " " : " + ");
}

function complain(text) {
  $("problem").textContent = text ?? "";
  $("problem").hidden = !text;
}

function draw() {
  $("permission").hidden = settings.may_capture;
  $("shortcut").textContent = recording ? "Press the new keys…" : pretty(settings.shortcut);
  $("shortcut").classList.toggle("recording", recording);
  $("autostart-label").textContent = settings.mac ? "Open at login" : "Start with Windows";
  $("autostart").checked = settings.autostart;
  $("version").textContent = `Version ${settings.version}`;
}

async function refresh() {
  settings = await invoke("get_settings");
  if (settings.problem) complain(settings.problem);
  draw();
}

async function record(on) {
  if (recording === on) return;
  recording = on;
  draw();
  await invoke("set_recording", { recording: on });
}

$("shortcut").addEventListener("click", () => {
  complain();
  record(!recording);
});
$("shortcut").addEventListener("blur", () => record(false));

document.addEventListener("keydown", async (event) => {
  if (!recording) return;
  event.preventDefault();
  if (event.key === "Escape") return record(false);
  if (["Control", "Alt", "Shift", "Meta", "AltGraph"].includes(event.key)) return;

  const held = MODIFIERS.filter(([property]) => event[property]).map(([, name]) => name);
  const functionKey = /^F\d+$/.test(event.code);
  if (!functionKey && !held.some((name) => name !== "Shift")) {
    return complain(`Add ${settings.mac ? "⌃, ⌥ or ⌘" : "Ctrl, Alt or Win"} so it does not clash with typing.`);
  }

  recording = false;
  const problem = await invoke("set_shortcut", { shortcut: [...held, event.code].join("+") }).then(
    () => null,
    (error) => String(error),
  );
  complain(problem);
  await refresh();
});

$("autostart").addEventListener("change", async (event) => {
  await invoke("set_autostart", { on: event.target.checked }).catch((error) => complain(String(error)));
  refresh();
});
$("allow").addEventListener("click", () => invoke("allow_screen"));

// The permission may have been changed in System Settings meanwhile.
window.addEventListener("focus", () => recording || refresh());
refresh();
