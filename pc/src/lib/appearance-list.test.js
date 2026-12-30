import test from "node:test";
import assert from "node:assert/strict";
import { getEventListeners } from "node:events";
import { appearanceBrowsePageNumbers, loadAppearanceList } from "./appearance-list.js";

const temporary = { message: "temporary", retryable: true };
const flush = () => new Promise(resolve => setImmediate(resolve));

function fixture() {
  let now = 0;
  const timers = new Map();
  const browser = Object.assign(new EventTarget(), {
    document: Object.assign(new EventTarget(), { visibilityState: "visible" }),
    navigator: { onLine: true },
    performance: { now: () => now },
    setTimeout(fn, delay) { timers.set(fn, now + delay); return fn; },
    clearTimeout(fn) { timers.delete(fn); },
  });
  const calls = [], results = [], failures = [];
  return {
    browser, calls, results, failures,
    start(request, tab = "browse", page = 0) {
      return loadAppearanceList(tab, page, {
        request(action, args) { calls.push([action, args]); return request(action, args); },
        onResult(value) { results.push(value); },
        onError(error, retrying) { failures.push([error, retrying]); },
      }, browser);
    },
    async advance(ms) {
      now += ms;
      for (const [fn, due] of timers) {
        if (due <= now) { timers.delete(fn); fn(); }
      }
      await flush();
    },
    idle() {
      assert.equal(timers.size, 0);
      assert.equal(getEventListeners(browser, "online").length, 0);
      assert.equal(getEventListeners(browser, "focus").length, 0);
      assert.equal(getEventListeners(browser.document, "visibilitychange").length, 0);
    },
  };
}

test("retry only the same list page, stop on recovery and preserve the result", async () => {
  for (const [tab, action] of [["browse", "appearanceBrowse"], ["mine", "appearanceMine"], ["favorites", "appearanceFavorites"]]) {
    const f = fixture();
    const result = { items: [{ id: "new" }], nextOffset: null };
    f.start(() => f.calls.length === 1 ? Promise.reject(temporary) : result, tab, 2);
    await flush();
    assert.deepEqual(f.failures, [[temporary, true]]);
    await f.advance(4_999);
    assert.equal(f.calls.length, 1);
    await f.advance(1);
    assert.deepEqual(f.calls, Array(2).fill([action, { offset: tab === "browse" ? 200 : 48 }]));
    assert.deepEqual(f.results, [result]);
    f.idle();
  }
});

function browsePayload(items, offset) {
  return { items: items.slice(offset, offset + 24), nextOffset: offset + 24 < items.length ? offset + 24 : null };
}

test("public gallery preserves server ordering across exactly 100 records per client page", async () => {
  const ordered = Array.from({ length: 217 }, (_, index) => ({ id: `server-ranked-${217 - index}` }));
  for (const [page, offsets, nextOffset] of [
    [0, [0, 24, 48, 72, 96], 100],
    [1, [100, 124, 148, 172, 196], 200],
    [2, [200], null],
  ]) {
    const f = fixture();
    f.start((_, { offset }) => browsePayload(ordered, offset), "browse", page);
    await flush();
    assert.deepEqual(f.calls, offsets.map(offset => ["appearanceBrowse", { offset }]));
    assert.deepEqual(f.results, [{ items: ordered.slice(page * 100, (page + 1) * 100), nextOffset }]);
    f.idle();
  }
});

test("a gallery with zero, a few, or exactly 100 appearances has no next page", async () => {
  for (const count of [0, 17, 96, 100]) {
    const f = fixture();
    const items = Array.from({ length: count }, (_, id) => ({ id }));
    f.start((_, { offset }) => browsePayload(items, offset));
    await flush();
    assert.deepEqual(f.results, [{ items, nextOffset: null }]);
    assert.equal(f.calls.length, Math.max(1, Math.ceil(count / 24)));
  }
});

test("changing columns or refreshing drops the previous gallery request and issues only the new query", async () => {
  const f = fixture();
  let complete;
  const stop = f.start(() => new Promise(resolve => { complete = resolve; }), "browse", 2);
  stop();
  const items = Array.from({ length: 25 }, (_, id) => ({ id }));
  f.start((_, { offset }) => browsePayload(items, offset), "favorites", 0);
  complete({ items: items.slice(0, 24), nextOffset: 224 });
  await flush();
  assert.deepEqual(f.calls, [["appearanceBrowse", { offset: 200 }], ["appearanceFavorites", { offset: 0 }]]);
  assert.deepEqual(f.results, [browsePayload(items, 0)]);
});

test("public gallery numbers include verified neighbors and keep a bounded navigation strip", () => {
  assert.deepEqual(appearanceBrowsePageNumbers(0, false), [0]);
  assert.deepEqual(appearanceBrowsePageNumbers(0, true), [0, 1]);
  assert.deepEqual(appearanceBrowsePageNumbers(2, false), [0, 1, 2]);
  assert.deepEqual(appearanceBrowsePageNumbers(15, true), [0, "ellipsis", 14, 15, 16]);
});

test("a persistent outage is bounded and focus cannot restart exhausted retries", async () => {
  const f = fixture();
  f.start(() => Promise.reject(temporary));
  await flush();
  for (const delay of [5_000, 15_000, 45_000]) {
    const previous = f.calls.length;
    await f.advance(delay - 1);
    assert.equal(f.calls.length, previous);
    await f.advance(1);
    assert.equal(f.calls.length, previous + 1);
  }
  f.browser.dispatchEvent(new Event("focus"));
  await f.advance(90_000);
  assert.deepEqual(f.failures.map(([, retry]) => retry), [true, true, true, false]);
  f.idle();
});

test("online, visible and focus recoveries share a cooldown and never overlap", async () => {
  const f = fixture();
  const { browser } = f;
  f.start(() => Promise.reject(temporary));
  await flush();
  browser.dispatchEvent(new Event("focus"));
  browser.dispatchEvent(new Event("online"));
  await f.advance(2_999);
  assert.equal(f.calls.length, 1);
  await f.advance(1);
  assert.equal(f.calls.length, 2);
  browser.document.visibilityState = "hidden";
  await f.advance(15_000);
  browser.dispatchEvent(new Event("focus"));
  assert.equal(f.calls.length, 2);
  browser.document.visibilityState = "visible";
  browser.document.dispatchEvent(new Event("visibilitychange"));
  browser.dispatchEvent(new Event("focus"));
  await flush();
  assert.equal(f.calls.length, 3);
  browser.navigator.onLine = false;
  await f.advance(45_000);
  assert.equal(f.calls.length, 3);
  browser.navigator.onLine = true;
  browser.dispatchEvent(new Event("online"));
  await flush();
  assert.equal(f.calls.length, 4);
  f.idle();
});

test("no replay for non-list actions, ordinary messages, certificate errors or auth", async () => {
  const f = fixture();
  for (const action of ["appearanceFavorite", "appearanceUpload", "appearanceSubmit", "appearanceMedia"]) {
    f.start(() => Promise.reject(temporary), action);
  }
  assert.equal(f.calls.length, 0);
  for (const error of ["temporary", { message: "certificate", retryable: false }, new Error("407")]) {
    f.start(() => Promise.reject(error));
    await flush();
    assert.deepEqual(f.failures.at(-1), [error, false]);
    f.idle();
  }
});

test("manual refresh, page change or unmount cancel scheduled reads and discard late completions", async () => {
  const f = fixture();
  const stop = f.start(() => Promise.reject(temporary));
  await flush();
  stop();
  f.idle();
  let complete, fail;
  const old = f.start(() => new Promise(resolve => { complete = resolve; }));
  old();
  const stale = f.start(() => new Promise((_, reject) => { fail = reject; }));
  stale();
  f.start(() => "fresh", "mine", 1);
  await flush();
  complete("stale");
  fail(temporary);
  await f.advance(60_000);
  assert.deepEqual(f.results, ["fresh"]);
  assert.deepEqual(f.failures, [[temporary, true]]);
  assert.equal(f.calls.length, 4);
  f.idle();
});
