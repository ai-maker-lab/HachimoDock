import test from "node:test";
import assert from "node:assert/strict";
import {
  SIDEBAR_COLLAPSED_STORAGE_KEY,
  createSidebarBreakpointTracker,
  initialSidebarCollapsed,
  isSidebarToggleShortcut,
  loadSidebarChoice,
  saveSidebarChoice,
} from "./sidebar-collapse.js";

function memoryStorage() {
  const map = new Map();
  return { getItem: (k) => (map.has(k) ? map.get(k) : null), setItem: (k, v) => map.set(k, String(v)), map };
}

test("the saved choice survives a restart and wins over the window width", () => {
  const storage = memoryStorage();
  assert.equal(loadSidebarChoice(storage), null);
  assert.equal(initialSidebarCollapsed(null, true), true);
  assert.equal(initialSidebarCollapsed(null, false), false);
  saveSidebarChoice(true, storage);
  assert.equal(storage.map.get(SIDEBAR_COLLAPSED_STORAGE_KEY), "1");
  assert.equal(initialSidebarCollapsed(loadSidebarChoice(storage), false), true);
  saveSidebarChoice(false, storage);
  assert.equal(initialSidebarCollapsed(loadSidebarChoice(storage), true), false);
  assert.equal(loadSidebarChoice({ getItem() { throw new Error("blocked"); } }), null);
});

test("widening restores the state the sidebar had before it narrowed", () => {
  const track = createSidebarBreakpointTracker(false, null);
  let collapsed = false;
  const drag = (isNarrow) => {
    const next = track(isNarrow, collapsed);
    if (next !== null) collapsed = next;
  };
  // Repeated drags back and forth always end expanded (the reported every-other-time bug).
  for (let i = 0; i < 5; i += 1) {
    drag(true);
    assert.equal(collapsed, true);
    drag(true); // more narrow events without crossing change nothing
    drag(false);
    assert.equal(collapsed, false, `round ${i}`);
    drag(false);
    assert.equal(collapsed, false);
  }
  // Collapsed by hand before narrowing: stays collapsed after widening.
  collapsed = true;
  drag(true);
  drag(false);
  assert.equal(collapsed, true);
});

test("a window that starts narrow restores the saved choice when widened", () => {
  assert.equal(createSidebarBreakpointTracker(true, null)(false, true), false);
  assert.equal(createSidebarBreakpointTracker(true, false)(false, true), false);
  assert.equal(createSidebarBreakpointTracker(true, true)(false, true), true);
  assert.equal(createSidebarBreakpointTracker(false, null)(false, false), null);
});

test("the toggle shortcut is Cmd+\\ on macOS and Ctrl+\\ elsewhere, never while typing", () => {
  const key = (extra) => ({ key: "\\", code: "Backslash", target: { tagName: "BODY" }, ...extra });
  assert.equal(isSidebarToggleShortcut(key({ metaKey: true }), true), true);
  assert.equal(isSidebarToggleShortcut(key({ ctrlKey: true }), true), false);
  assert.equal(isSidebarToggleShortcut(key({ ctrlKey: true }), false), true);
  assert.equal(isSidebarToggleShortcut(key({ metaKey: true }), false), false);
  assert.equal(isSidebarToggleShortcut(key({ metaKey: true, shiftKey: true }), true), false);
  assert.equal(isSidebarToggleShortcut(key({ metaKey: true, repeat: true }), true), false);
  assert.equal(isSidebarToggleShortcut(key({ metaKey: true, isComposing: true }), true), false);
  assert.equal(isSidebarToggleShortcut(key({ metaKey: true, target: { tagName: "INPUT" } }), true), false);
  assert.equal(isSidebarToggleShortcut(key({ metaKey: true, target: { tagName: "DIV", isContentEditable: true } }), true), false);
  assert.equal(isSidebarToggleShortcut({ key: "a", metaKey: true, target: { tagName: "BODY" } }, true), false);
});
