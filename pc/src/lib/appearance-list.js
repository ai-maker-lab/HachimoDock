// Only list reads participate. Never replay favorites, publishing, media or downloads.
const actions = new Map([
  ["browse", "appearanceBrowse"],
  ["favorites", "appearanceFavorites"],
  ["mine", "appearanceMine"],
]);
const delays = [5_000, 15_000, 45_000];
const apiPageSize = 24;
const browsePageSize = 100;

async function readBrowsePage(request, page, isStopped) {
  const start = page * browsePageSize;
  let offset = start;
  const items = [];
  // The appearance endpoint serves up to 24 records and also accepts an exact offset.
  for (let batch = 0; batch < Math.ceil(browsePageSize / apiPageSize); batch++) {
    const result = await request("appearanceBrowse", { offset });
    if (isStopped()) return;
    if (!Array.isArray(result?.items) || result.items.length > apiPageSize) {
      throw new Error("社区形象分页响应格式有误");
    }
    if (result.nextOffset != null && (result.items.length !== apiPageSize || result.nextOffset !== offset + apiPageSize)) {
      throw new Error("社区形象分页响应格式有误");
    }
    const remaining = browsePageSize - items.length;
    items.push(...result.items.slice(0, remaining));
    if (items.length === browsePageSize || result.nextOffset == null) {
      const hasNext = result.items.length > remaining || result.nextOffset != null;
      return { items, nextOffset: hasNext ? start + browsePageSize : null };
    }
    offset = result.nextOffset;
  }
  return { items, nextOffset: null };
}

export function appearanceBrowsePageNumbers(page, hasNext) {
  const pages = page >= 3 ? [0, "ellipsis", page - 1, page] : Array.from({ length: page + 1 }, (_, i) => i);
  if (hasNext) pages.push(page + 1);
  return pages;
}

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
      result = tab === "browse"
        ? await readBrowsePage(request, page, () => stopped)
        : await request(action, { offset: page * apiPageSize });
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
