chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (message?.type === "tibo-refresh-check") {
    fetch("http://127.0.0.1:9185/tibo-refresh", { cache: "no-store" })
      .then(async (response) => sendResponse({ token: response.ok ? await response.text() : "" }))
      .catch(() => sendResponse({ token: "" }));
    return true;
  }

  if (message?.type !== "tibo-post" || !message.post) return;
  fetch("http://127.0.0.1:9185/tibo", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(message.post),
  }).then(() => sendResponse({ ok: true }))
    .catch(() => sendResponse({ ok: false }));
  return true;
});
