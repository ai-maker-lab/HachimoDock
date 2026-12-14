// Only list reads participate. Never replay favorites, publishing, media or downloads.
const actions = new Map([
  ["browse", "appearanceBrowse"],
  ["favorites", "appearanceFavorites"],
  ["mine", "appearanceMine"],
]);
const delays = [5_000, 15_000, 45_000];

export function loadAppearanceList(tab, page, { request, onResult, onError }, browser = window) {
  const action = actions.get(tab);
  if (!action) {
    onError(new Error("未知的形象栏目"), false);
    return;
  }
  const { document, navigator, performance } = browser;
  let stopped = false;
  let retries = 0;
  let cancelWait;

  function wait(delay) {
    // Returning to the app can shorten the backoff, but repeated events share one attempt.
    const earliest = performance.now() + 3_000;
    let timer = browser.setTimeout(resume, delay);
    function cancel() {
      browser.clearTimeout(timer);
      browser.removeEventListener("online", resume);
      browser.removeEventListener("focus", resume);
      document.removeEventListener("visibilitychange", resume);
      cancelWait = undefined;
    }
    function resume() {
      if (cancelWait !== cancel || document.visibilityState === "hidden" || navigator.onLine === false) return;
      const remaining = earliest - performance.now();
      if (remaining > 0) {
        browser.clearTimeout(timer);
        timer = browser.setTimeout(resume, remaining);
        return;
      }
      cancel();
      void read();
    }
    cancelWait = cancel;
    browser.addEventListener("online", resume);
    browser.addEventListener("focus", resume);
    document.addEventListener("visibilitychange", resume);
  }

  async function read() {
    let result;
    try {
      result = await request(action, { offset: page * 24 });
    } catch (error) {
      if (stopped) return;
      const retry = error?.retryable === true && retries < delays.length;
      if (retry) wait(delays[retries++]);
      onError(error, retry);
      return;
    }
    if (!stopped) onResult(result);
  }

  void read();
  return () => {
    stopped = true;
    cancelWait?.();
  };
}
