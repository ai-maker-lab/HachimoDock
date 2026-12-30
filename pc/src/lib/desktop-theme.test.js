import assert from "node:assert/strict";
import test from "node:test";
import {
  DESKTOP_THEME_KEY,
  DESKTOP_THEMES,
  desktopThemeUnsaved,
  getDesktopTheme,
  subscribeDesktopTheme,
  rememberDesktopThemeIntro,
  restoreDesktopTheme,
  savedDesktopTheme,
  selectDesktopTheme,
} from "./desktop-theme.js";

function webview(values = new Map()) {
  return {
    document: { documentElement: { dataset: {} } },
    localStorage: {
      getItem: key => values.get(key) ?? null,
      setItem: (key, value) => values.set(key, value),
    },
  };
}

test("new and unrecognized desktop preferences use New Year without rewriting storage", () => {
  for (const value of [null, "", "system", "constructor"]) {
    const values = new Map(value === null ? [] : [[DESKTOP_THEME_KEY, value]]);
    const initial = new Map(values);
    const host = webview(values);
    restoreDesktopTheme(host);
    assert.equal(getDesktopTheme(host), "strawberry");
    assert.equal(savedDesktopTheme(host), undefined);
    assert.deepEqual(values, initial);
  }
});

test("New Year upgrades show the introduction once and leave the previous choice untouched", () => {
  const oldKey = "pet-manager.desktop-theme.v2";
  for (const previous of [null, "classic", "pine", "apricot", "strawberry"]) {
    const values = new Map(previous ? [[oldKey, previous]] : []);
    const host = webview(values);
    restoreDesktopTheme(host);
    assert.equal(getDesktopTheme(host), "strawberry");
    assert.equal(savedDesktopTheme(host), undefined);
    rememberDesktopThemeIntro(host);
    const next = webview(values);
    restoreDesktopTheme(next);
    assert.equal(savedDesktopTheme(next), "strawberry");
    assert.equal(selectDesktopTheme("pine", next), true);
    rememberDesktopThemeIntro(host); // A late effect must not override a newer choice.
    assert.equal(savedDesktopTheme(webview(values)), "pine");
    assert.equal(next.localStorage.getItem(oldKey), previous);
  }
});

test("pre-Christmas choices never skip the introduction or overwrite a new selection", () => {
  const legacy = "pet-manager.desktop-theme";
  for (const id of ["classic", "pine", "apricot"]) {
    const values = new Map([[legacy, id]]);
    const host = webview(values);
    restoreDesktopTheme(host);
    assert.equal(getDesktopTheme(host), "strawberry");
    assert.equal(savedDesktopTheme(host), undefined);
    assert.deepEqual(values, new Map([[legacy, id]]));
    const next = webview(values);
    restoreDesktopTheme(next);
    assert.equal(savedDesktopTheme(next), undefined);
    assert.equal(selectDesktopTheme("classic", next), true);
    assert.equal(values.get(legacy), id);
    values.set(legacy, "apricot");
    const restarted = webview(values);
    restoreDesktopTheme(restarted);
    assert.equal(getDesktopTheme(restarted), "classic");
    assert.equal(savedDesktopTheme(restarted), "classic");
    assert.equal(desktopThemeUnsaved(restarted), false);
  }
});

test("each appearance applies immediately and survives the next desktop launch", () => {
  assert.deepEqual(DESKTOP_THEMES.map(({ id, name }) => [id, name]), [
    ["strawberry", "欢乐元旦"], ["apricot", "杏酪暖阳"], ["pine", "松枝圣诞"], ["classic", "经典简洁"],
  ]);
  const values = new Map([["other", "keep"]]);
  const host = webview(values);
  for (const { id } of DESKTOP_THEMES) {
    assert.equal(selectDesktopTheme(id, host), true);
    assert.equal(host.document.documentElement.dataset.desktopTheme, id);
    assert.deepEqual(values, new Map([["other", "keep"], [DESKTOP_THEME_KEY, id]]));
    const next = webview(values);
    restoreDesktopTheme(next);
    assert.equal(next.document.documentElement.dataset.desktopTheme, id);
  }
});

test("blocked storage does not prevent startup or switching in the current window", () => {
  const host = webview();
  Object.defineProperty(host, "localStorage", { get() { throw new Error("blocked"); } });
  restoreDesktopTheme(host);
  assert.equal(getDesktopTheme(host), "strawberry");
  assert.equal(savedDesktopTheme(host), undefined);
  assert.doesNotThrow(() => rememberDesktopThemeIntro(host));
  assert.equal(selectDesktopTheme("classic", host), false);
  assert.equal(host.document.documentElement.dataset.desktopTheme, "classic");
});

test("quota failure leaves the saved value intact and permits another choice", () => {
  const values = new Map([[DESKTOP_THEME_KEY, "pine"]]);
  const host = webview(values);
  const save = host.localStorage.setItem;
  host.localStorage.setItem = () => { throw new Error("quota"); };
  assert.equal(selectDesktopTheme("apricot", host), false);
  assert.equal(host.document.documentElement.dataset.desktopTheme, "apricot");
  assert.equal(values.get(DESKTOP_THEME_KEY), "pine");
  assert.equal(savedDesktopTheme(host), "pine");
  host.localStorage.setItem = save;
  assert.equal(selectDesktopTheme("classic", host), true);
  assert.equal(values.get(DESKTOP_THEME_KEY), "classic");
});

test("sidebar and settings observe the same selection and save status, then unsubscribe independently", () => {
  const host = webview();
  const sidebar = [];
  const settings = [];
  const watch = log => subscribeDesktopTheme(() => log.push([getDesktopTheme(host), desktopThemeUnsaved(host)]));
  const detachSidebar = watch(sidebar);
  const detachSettings = watch(settings);
  const save = host.localStorage.setItem;
  try {
    host.localStorage.setItem = () => { throw new Error("quota"); };
    selectDesktopTheme("pine", host);
    host.localStorage.setItem = save;
    selectDesktopTheme("apricot", host);
    assert.deepEqual(sidebar, [["pine", true], ["apricot", false]]);
    assert.deepEqual(settings, sidebar);
    detachSidebar();
    selectDesktopTheme("unknown", host);
    assert.equal(sidebar.length, 2);
    assert.deepEqual(settings.at(-1), ["strawberry", false]);
    assert.equal(host.localStorage.getItem(DESKTOP_THEME_KEY), "strawberry");
  } finally {
    detachSettings();
    detachSidebar();
  }
});
