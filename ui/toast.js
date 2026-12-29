const { listen } = window.__TAURI__.event;

listen("note", ({ payload }) => {
  // textContent only: the text comes from whatever was on the screen.
  const source = payload.printed ? `${payload.format}, from the printed number` : payload.format;
  document.getElementById("title").textContent =
    `${payload.copied ? "Copied" : "Could not copy"} · ${source}`;
  document.getElementById("text").textContent = payload.text;
  document.getElementById("note").classList.toggle("failed", !payload.copied);
});
