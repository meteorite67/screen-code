const { listen } = window.__TAURI__.event;

/** The first line: what was copied, and where it came from. */
function title({ copied, format, source }) {
  if (!copied) return "Could not copy";
  if (source === "PrintedText") return "Copied the printed text. Please check it.";
  if (source === "PrintedNumber") return `Copied · ${format}, from the printed number`;
  return `Copied · ${format}`;
}

listen("note", ({ payload }) => {
  // textContent only: the text comes from whatever was on the screen.
  document.getElementById("title").textContent = title(payload);
  document.getElementById("text").textContent = payload.text;
  const note = document.getElementById("note");
  note.classList.toggle("failed", !payload.copied);
  note.classList.toggle("unsure", payload.copied && payload.source === "PrintedText");
});
