import assert from "node:assert/strict";
import test from "node:test";
import { RAIL_KEY, sidebarCollapsed, saveSidebarCollapsed, sidebarShortcut } from "./sidebar-collapse.js";

test("sidebar choice survives a restart without touching any other preference", () => {
  const values = new Map([["theme", "pine"]]);
  const host = { localStorage: { getItem: key => values.get(key), setItem: (key, value) => values.set(key, value) } };
  assert.equal(sidebarCollapsed(host), false);
  for (const collapsed of [true, false]) {
    saveSidebarCollapsed(collapsed, host);
    assert.equal(sidebarCollapsed(host), collapsed);
  }
  assert.deepEqual([...values], [["theme", "pine"], [RAIL_KEY, "0"]]);
  values.set(RAIL_KEY, "invalid");
  assert.equal(sidebarCollapsed(host), false);
  const unavailable = { get localStorage() { throw Error("storage disabled"); } };
  assert.equal(sidebarCollapsed(unavailable), false);
  assert.doesNotThrow(() => saveSidebarCollapsed(true, unavailable));
});

test("sidebar shortcut cedes editing, composition, modifier combos and repeated keys", () => {
  const ctrl = { key: "\\", ctrlKey: true };
  assert.equal(sidebarShortcut(ctrl), true);
  assert.equal(sidebarShortcut({ metaKey: true, code: "Backslash", key: "、" }), true);
  for (const fields of [{ ctrlKey: false }, { metaKey: true }, { altKey: true }, { shiftKey: true },
    { isComposing: true }, { keyCode: 229 }, { key: "F" }, { repeat: true }, { defaultPrevented: true },
    { target: { isContentEditable: true } }, { target: { closest: selector => selector.includes("textarea") } }]) {
    assert.equal(sidebarShortcut({ ...ctrl, ...fields }), false);
  }
});
