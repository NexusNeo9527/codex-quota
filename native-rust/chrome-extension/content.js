(() => {
  const handle = "/thsottiaux";
  let lastSignature = "";
  let refreshToken = null;

  function profileAvatar() {
    const profileImage = document.querySelector('a[href="/thsottiaux/photo"] img[src*="pbs.twimg.com/profile_images/"]');
    if (profileImage?.src) return profileImage.src;

    for (const article of document.querySelectorAll("article")) {
      const authorImage = article.querySelector(`a[href="${handle}"] img[src*="pbs.twimg.com/profile_images/"]`);
      if (authorImage?.src) return authorImage.src;
    }
    return "";
  }

  function latestPosts() {
    const posts = [];
    for (const article of document.querySelectorAll("article")) {
      if (!article.querySelector(`a[href="${handle}"]`)) continue;
      const time = article.querySelector("time");
      const href = time?.parentElement?.getAttribute("href") || "";
      const id = href.split("/status/")[1]?.split("/")[0] || "";
      const text = article.querySelector('[data-testid="tweetText"]')?.innerText?.trim() || "";
      if (!id || !text) continue;
      posts.push({
        id,
        text,
        created_at: time?.getAttribute("datetime") || "",
        media: article.querySelector('img[src*="pbs.twimg.com/media/"]')?.src || "",
      });
      if (posts.length === 3) break;
    }
    return posts;
  }

  function sync() {
    const posts = latestPosts();
    const avatar = profileAvatar();
    const signature = `${posts.map((post) => `${post.id}:${post.media}`).join(",")}|${avatar}`;
    if (!signature || signature === lastSignature) return;
    lastSignature = signature;
    chrome.runtime.sendMessage({ type: "tibo-post", post: { posts, avatar } });
  }

  function checkManualRefresh() {
    chrome.runtime.sendMessage({ type: "tibo-refresh-check" }, (response) => {
      const token = response?.token || "";
      if (!token) return;
      if (refreshToken === null) {
        refreshToken = token;
        return;
      }
      if (token !== refreshToken) {
        refreshToken = token;
        window.location.reload();
      }
    });
  }

  new MutationObserver(sync).observe(document.documentElement, { childList: true, subtree: true });
  setInterval(sync, 20_000);
  setInterval(checkManualRefresh, 2_500);
  sync();
  checkManualRefresh();
})();
