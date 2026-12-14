import test from "node:test";
import assert from "node:assert/strict";
import { getEventListeners } from "node:events";
import { loadAppearanceList } from "./appearance-list.js";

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
        request(action, args) { calls.push([action, args]); return request(); },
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
    const result = { items: [{ id: "new" }] };
    f.start(() => f.calls.length === 1 ? Promise.reject(temporary) : result, tab, 2);
    await flush();
    assert.deepEqual(f.failures, [[temporary, true]]);
    await f.advance(4_999);
    assert.equal(f.calls.length, 1);
    await f.advance(1);
    assert.deepEqual(f.calls, Array(2).fill([action, { offset: 48 }]));
    assert.deepEqual(f.results, [result]);
    f.idle();
  }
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
