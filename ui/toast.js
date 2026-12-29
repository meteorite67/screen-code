const { listen } = window.__TAURI__.event;

listen("note", ({ payload }) => {
  // textContent only: the text comes from whatever was on the screen.
  document.getElementById("title").textContent =
    `${payload.copied ? "Copied" : "Could not copy"} · ${payload.format}`;
  document.getElementById("text").textContent = payload.text;
  document.getElementById("note").classList.toggle("failed", !payload.copied);
});
