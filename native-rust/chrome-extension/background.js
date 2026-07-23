chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (message?.type !== "tibo-post" || !message.post) return;
  fetch("http://127.0.0.1:9185/tibo", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(message.post),
  }).then(() => sendResponse({ ok: true }))
    .catch(() => sendResponse({ ok: false }));
  return true;
});
